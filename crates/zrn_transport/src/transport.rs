//! One serialized owner for the pinned low-level RakNet v6 API. No address-only
//! work crosses an await point. Each endpoint owns an independent lease.
use crate::outbox::NativeSend;
use raknet_rust::low_level::transport::{
    InboundProxyRoute, ProxyRouter, QueueDispatchResult, SessionTunables, TransportEvent,
    TransportServer,
};
use raknet_rust::{RakPriority, Reliability, TransportConfig};
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

const IDLE_MS: u64 = 15_000;
// Bounded by the durable enrollment namespace, not the stock protocol's
// larger theoretical ceiling. A local player owns four online ID positions.
pub const CAPACITY: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Connection {
    pub addr: SocketAddr,
    generation: u64,
}



#[derive(Clone, Copy)]
pub enum Lane {
    Ordered,
    Chunk,
}

pub trait Protocol {
    fn joined(&mut self, link: Connection);
    fn left(&mut self, link: Connection);
    fn frame(&mut self, link: Connection, frame: &[u8], ms: u64) -> io::Result<()>;
    fn advance(&mut self, ms: u64) -> io::Result<()>;
    /// Called only for an orderly stop, with admissions still live. Replies
    /// are best-effort reliable notices, never proof of client receipt.
    fn shutdown(&mut self, _ms: u64) -> io::Result<Vec<(Connection, Vec<u8>)>> {
        Ok(Vec::new())
    }
    /// The callback can only queue on this link during this synchronous call.
    /// Return false to retire the link immediately.
    fn flush(
        &mut self,
        link: Connection,
        ms: u64,
        send: &mut dyn FnMut(Lane, &[u8]) -> NativeSend,
    ) -> bool;
}

struct Lease {
    link: Connection,
    expires: u64,
}
#[derive(Default)]
struct Owner {
    live: Vec<Lease>,
    last: u64,
}

impl Owner {
    fn retire(&mut self, host: &mut impl Protocol, addr: SocketAddr) -> bool {
        let Some(index) = self.live.iter().position(|c| c.link.addr == addr) else {
            return false;
        };
        host.left(self.live.remove(index).link);
        true
    }

    fn expire(
        &mut self,
        host: &mut impl Protocol,
        ms: u64,
        replacement: Option<SocketAddr>,
        mut close: impl FnMut(SocketAddr),
    ) {
        self.live.retain(|c| {
            if c.expires > ms || replacement == Some(c.link.addr) {
                return true;
            }
            host.left(c.link);
            close(c.link.addr);
            false
        });
    }

    // 0.2.0 can close a session during a tick or receive without a
    // PeerDisconnected event. Its close counter has no address. Probe live
    // leases with an ordinary unreliable connected ping on counter changes;
    // only terminal queue results identify a lost session, not a deferral.
    fn reconcile(
        &mut self,
        host: &mut impl Protocol,
        mut ping: impl FnMut(SocketAddr) -> QueueDispatchResult,
    ) {
        self.live.retain(|c| {
            if matches!(
                ping(c.link.addr),
                QueueDispatchResult::MissingSession | QueueDispatchResult::Disconnected
            ) {
                host.left(c.link);
                false
            } else {
                true
            }
        });
    }

    fn event(
        &mut self,
        host: &mut impl Protocol,
        event: TransportEvent,
        ms: u64,
    ) -> io::Result<()> {
        match event {
            TransportEvent::ConnectedFrames {
                addr,
                client_guid,
                frames,
                ..
            } => {
                // Presence signals a *transition*, not an identity. Even the same
                // GUID and address must retire all previous work before frame 0.
                if client_guid.is_some() {
                    self.retire(host, addr);
                    self.last = self
                        .last
                        .checked_add(1)
                        .ok_or_else(|| io::Error::other("connection generation exhausted"))?;
                    let link = Connection {
                        addr,
                        generation: self.last,
                    };
                    self.live.push(Lease { link, expires: ms });
                    host.joined(link);
                }
                if let Some(c) = self.live.iter_mut().find(|c| c.link.addr == addr) {
                    c.expires = ms.saturating_add(IDLE_MS);
                    for frame in frames {
                        host.frame(c.link, &frame.payload, ms)?;
                    }
                }
            }
            TransportEvent::PeerDisconnected { addr, .. }
            | TransportEvent::ConnectedDatagramDroppedNoSession { addr } => {
                self.retire(host, addr);
            }
            _ => {}
        }
        Ok(())
    }
}

fn config(port: u16) -> TransportConfig {
    TransportConfig {
        bind_addr: (Ipv4Addr::LOCALHOST, port).into(),
        reuse_port: false,
        supported_protocols: vec![6],
        send_cookie: false,
        server_guid: RandomState::new().hash_one("native-rust non-steam"),
        max_sessions: CAPACITY,
        session_idle_timeout: Duration::from_secs(30),
        session_keepalive_interval: Duration::from_secs(3),
        advertisement: "Local Rust 42.22.2 (experimental)".into(),
        unhandled_queue_max_frames: 16,
        unhandled_queue_max_bytes: 32 * 1024,
        session_tunables: SessionTunables {
            max_concurrent_splits: 4,
            max_split_parts: 64,
            max_ordered_pending_per_channel: 64,
            outgoing_queue_max_frames: 256,
            outgoing_queue_max_bytes: 512 * 1024,
            best_effort_zeroize_dropped_payloads: true,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn delivery(lane: Lane) -> (Reliability, u8, RakPriority) {
    match lane {
        Lane::Ordered => (Reliability::ReliableOrdered, 0, RakPriority::High),
        Lane::Chunk => (Reliability::Reliable, 1, RakPriority::Normal),
    }
}

fn queue(net: &mut TransportServer, link: Connection, lane: Lane, bytes: &[u8]) -> NativeSend {
    let (mode, channel, priority) = delivery(lane);
    match net.queue_payload(link.addr, bytes.to_vec().into(), mode, channel, priority) {
        QueueDispatchResult::Enqueued { .. } => NativeSend::Enqueued,
        QueueDispatchResult::Deferred => NativeSend::Deferred,
        QueueDispatchResult::Dropped => NativeSend::Dropped,
        QueueDispatchResult::MissingSession => NativeSend::MissingSession,
        QueueDispatchResult::Disconnected => NativeSend::Disconnected,
    }
}

// 0.2.0 calls this synchronously after recv_from and before any other
// await. Once a datagram was consumed, cancelling recv_and_process could
// lose its lifecycle event during an internal UDP send. Finish it instead.
#[derive(Clone)]
pub struct Access {
    bind: Ipv4Addr,
    peers: Vec<Ipv4Addr>,
}
impl Default for Access {
    fn default() -> Self {
        Self { bind: Ipv4Addr::LOCALHOST, peers: Vec::new() }
    }
}
impl Access {
    pub fn new(bind: Ipv4Addr, mut peers: Vec<Ipv4Addr>) -> io::Result<Self> {
        if bind == Ipv4Addr::LOCALHOST && peers.is_empty() {
            return Ok(Self::default());
        }
        peers.sort_unstable();
        if !bind.is_private() || peers.is_empty() || peers.len() > CAPACITY
            || peers.iter().any(|ip| !ip.is_private()) || peers.windows(2).any(|pair| pair[0] == pair[1])
        {
            return Err(io::Error::other("private BindAddress requires 1-64 distinct RFC1918 AllowedIPs"));
        }
        Ok(Self { bind, peers })
    }
    fn permits(&self, src: SocketAddr) -> bool {
        let SocketAddr::V4(src) = src else { return false; };
        if self.bind.is_loopback() {
            src.ip().is_loopback()
        } else {
            self.peers.binary_search(src.ip()).is_ok()
        }
    }
}
#[derive(Default)]
struct Received(AtomicBool, Access);
impl ProxyRouter for Received {
    fn route_inbound(&self, addr: SocketAddr, _: SocketAddr) -> InboundProxyRoute {
        self.0.store(true, Ordering::Relaxed);
        if !self.1.permits(addr) {
            return InboundProxyRoute::Drop;
        }
        InboundProxyRoute::Local { session_addr: addr }
    }
}

// Windows may report an asynchronous UDP error from a peer that has
// already closed. Before the socket returned a datagram there is no event
// or route to invalidate. Never suppress an error after processing began:
// it may have interrupted a lifecycle transition.
fn received_event(
    result: io::Result<TransportEvent>,
    started: bool,
) -> io::Result<Option<TransportEvent>> {
    match result {
        Err(e)
            if !started
                && matches!(
                    e.kind(),
                    io::ErrorKind::ConnectionReset | io::ErrorKind::Interrupted
                ) =>
        {
            Ok(None)
        }
        other => other.map(Some),
    }
}

pub async fn run(
    host: &mut impl Protocol,
    port: u16,
    shutdown: oneshot::Receiver<()>,
) -> io::Result<()> {
    run_configured(host, port, shutdown, 2, "Local Rust 42.22.2", Access::default()).await
}

pub async fn run_configured(
    host: &mut impl Protocol,
    port: u16,
    shutdown: oneshot::Receiver<()>,
    capacity: usize,
    name: &str,
    access: Access,
) -> io::Result<()> {
    if !(1..=CAPACITY).contains(&capacity) {
        return Err(io::Error::other("invalid transport capacity"));
    }
    let mut settings = config(port);
    settings.bind_addr = (access.bind, port).into();
    if !access.bind.is_loopback() {
        eprintln!("Private network mode: stock UDP is not encrypted. Use only on a trusted isolated network.");
    }
    settings.max_sessions = capacity;
    settings.advertisement = name.into();
    let mut net = TransportServer::bind(settings).await?;
    let received = Arc::new(Received(AtomicBool::new(false), access));
    net.set_proxy_router(received.clone());
    let mut owner = Owner::default();
    println!(
        "Experimental non-Steam server: {} ({capacity} slots; type quit to stop)",
        net.local_addr()?
    );
    let result = drive(host, shutdown, &mut owner, &mut net, &received).await;
    // Receive, application, save and outbound errors all retire the same
    // generations as a normal quit. No early `?` may skip disconnect saves.
    for lease in owner.live {
        host.left(lease.link);
    }
    result
}

async fn drive(
    host: &mut impl Protocol,
    mut shutdown: oneshot::Receiver<()>,
    owner: &mut Owner,
    net: &mut TransportServer,
    received: &Received,
) -> io::Result<()> {
    let mut closed = 0;
    let start = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(25));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut stopping = false;
    let mut advance_stats = TickStats::new("advance");
    let mut pass_stats = TickStats::new("maintenance pass");
    loop {
        let (event, maintain) = {
            received.0.store(false, Ordering::Relaxed);
            let mut recv = std::pin::pin!(net.recv_and_process());
            tokio::select! {
                biased;
                _ = &mut shutdown => {
                    // Finish an already consumed datagram. Its session may
                    // have replaced a connection on the very same address.
                    stopping = true;
                    let pending = if received.0.load(Ordering::Relaxed) { Some(recv.await?) } else { None };
                    (pending, false)
                }
                _ = tick.tick() => {
                    let pending = if received.0.load(Ordering::Relaxed) { Some(recv.await?) } else { None };
                    (pending, true)
                }
                result = &mut recv => (received_event(result,received.0.load(Ordering::Relaxed))?, false),
            }
        };
        let ms = start.elapsed().as_millis() as u64;
        // A transition supersedes any expired address, even if the new
        // link uses the same port. Never disconnect the replacement.
        let replacement = match &event {
            Some(TransportEvent::ConnectedFrames {
                addr,
                client_guid: Some(_),
                ..
            }) => Some(*addr),
            _ => None,
        };
        owner.expire(host, ms, replacement, |addr| {
            net.disconnect_peer(addr);
        });
        if let Some(event) = event {
            // Never carry a binding over a new offline handshake, even a rejected retry.
            if let TransportEvent::OfflinePacket { addr, packet } = &event
                && matches!(packet.id(), 5 | 7)
                && owner.retire(host, *addr)
            {
                net.disconnect_peer(*addr);
            }
            owner.event(host, event, ms)?;
        }
        if stopping {
            let notices = host.shutdown(ms)?;
            if !notices.is_empty() {
                let mut retry = Vec::new();
                for (link, bytes) in notices {
                    if !owner.live.iter().any(|lease| lease.link == link) {
                        continue;
                    }
                    let sent = net.queue_payload(
                        link.addr,
                        bytes.clone().into(),
                        Reliability::Reliable,
                        0,
                        RakPriority::Immediate,
                    );
                    if matches!(sent, QueueDispatchResult::Deferred) {
                        retry.push((link, bytes));
                    }
                }
                net.tick_outbound(64, 96 << 10, 32, 48 << 10).await?;
                if !retry.is_empty() {
                    // No new receives after the final generation check.
                    for (link, bytes) in retry {
                        let _ = net.queue_payload(
                            link.addr,
                            bytes.into(),
                            Reliability::Reliable,
                            0,
                            RakPriority::Immediate,
                        );
                    }
                    net.tick_outbound(64, 96 << 10, 32, 48 << 10).await?;
                }
            }
            return Ok(());
        }
        if maintain {
            let pass_started = Instant::now();
            let count = net.metrics_snapshot().sessions_closed_total;
            if count != closed {
                closed = count;
                let mut ping = vec![raknet_rust::low_level::protocol::connected::ID_CONNECTED_PING];
                ping.extend((ms as i64).to_be_bytes());
                owner.reconcile(host, |addr| {
                    net.queue_payload(
                        addr,
                        ping.clone().into(),
                        Reliability::Unreliable,
                        0,
                        RakPriority::Low,
                    )
                });
            }
            let advance_started = Instant::now();
            host.advance(ms)?;
            advance_stats.record(advance_started.elapsed());
            // Rotate first service so the same slow link never monopolizes
            // the front of every maintenance pass during simultaneous joins.
            if !owner.live.is_empty() {
                owner.live.rotate_left(1);
            }
            owner.live.retain(|lease| {
                let link = lease.link;
                let mut lost = false;
                let keep = host.flush(link, ms, &mut |lane, bytes| {
                    if lost {
                        return NativeSend::MissingSession;
                    }
                    let result = queue(net, link, lane, bytes);
                    lost = matches!(
                        result,
                        NativeSend::Disconnected | NativeSend::MissingSession
                    );
                    result
                });
                if !keep || lost {
                    host.left(link);
                    net.disconnect_peer(link.addr);
                    return false;
                }
                true
            });
            net.tick_outbound(64, 96 << 10, 32, 48 << 10).await?;
            pass_stats.record(pass_started.elapsed());
        }
    }
}

/// Rolling tick timing. Every 60 s it prints count, average, p50/p99/worst
/// and how many ticks exceeded the 25 ms budget. It stays quiet when nothing
/// overran, unless `ZRN_TICK_STATS` is set.
struct TickStats {
    label: &'static str,
    samples: Vec<Duration>,
    over: u64,
    since: Instant,
}

impl TickStats {
    const BUDGET: Duration = Duration::from_millis(25);
    const REPORT: Duration = Duration::from_secs(60);

    fn new(label: &'static str) -> Self {
        Self { label, samples: Vec::with_capacity(2_400), over: 0, since: Instant::now() }
    }

    fn record(&mut self, took: Duration) {
        if took > Self::BUDGET {
            self.over += 1;
        }
        self.samples.push(took);
        if self.since.elapsed() < Self::REPORT {
            return;
        }
        if self.over > 0 || std::env::var_os("ZRN_TICK_STATS").is_some() {
            self.samples.sort_unstable();
            let n = self.samples.len();
            let at = |q: usize| self.samples[(n * q / 100).min(n - 1)];
            let total: Duration = self.samples.iter().sum();
            eprintln!(
                "tick {}: {n} samples, {} over {:?}, avg {:?}, p50 {:?}, p99 {:?}, worst {:?}",
                self.label,
                self.over,
                Self::BUDGET,
                total / n as u32,
                at(50),
                at(99),
                self.samples[n - 1],
            );
        }
        self.samples.clear();
        self.over = 0;
        self.since = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host { left: Vec<Connection>, joined: Vec<Connection> }
    impl Protocol for Host {
        fn joined(&mut self, link: Connection) { self.joined.push(link); }
        fn left(&mut self, link: Connection) { self.left.push(link); }
        fn frame(&mut self, _: Connection, _: &[u8], _: u64) -> io::Result<()> { Ok(()) }
        fn advance(&mut self, _: u64) -> io::Result<()> { Ok(()) }
        fn flush(&mut self, _: Connection, _: u64,
                 _: &mut dyn FnMut(Lane, &[u8]) -> NativeSend) -> bool { true }
    }
    fn link(port: u16, generation: u64) -> Connection {
        Connection { addr: (Ipv4Addr::LOCALHOST, port).into(), generation }
    }

    fn connected(addr: SocketAddr, guid: Option<u64>) -> TransportEvent {
        TransportEvent::ConnectedFrames {
            addr, client_guid: guid, frames: Vec::new(), frame_count: 0,
            receipts: Default::default(),
        }
    }

    #[test]
    fn reconnect_replaces_generation_even_with_same_guid_and_address() {
        let addr = link(12345, 1).addr;
        let mut owner = Owner::default();
        let mut host = Host::default();
        owner.event(&mut host, connected(addr, Some(7)), 0).unwrap();
        let old = host.joined[0];
        owner.event(&mut host, connected(addr, Some(7)), 10).unwrap();
        assert_eq!(host.left, [old]);
        assert_eq!(host.joined.len(), 2);
        assert_ne!(old, host.joined[1]);
        assert_eq!(owner.live.len(), 1);
        assert_eq!(owner.live[0].link, host.joined[1]);
    }

    #[test]
    fn control_only_event_refreshes_existing_lease_without_creating_one() {
        let addr = link(12345, 1).addr;
        let mut owner = Owner::default();
        let mut host = Host::default();
        owner.event(&mut host, connected(addr, None), 0).unwrap();
        assert!(owner.live.is_empty());
        owner.event(&mut host, connected(addr, Some(7)), 0).unwrap();
        owner.event(&mut host, connected(addr, None), IDLE_MS - 1).unwrap();
        owner.expire(&mut host, IDLE_MS, None, |_| panic!("live lease expired"));
        assert!(host.left.is_empty());
        assert_eq!(host.joined.len(), 1);
    }

    #[test]
    fn replacement_is_not_expired_before_its_transition() {
        let old = link(12345, 1);
        let other = link(12346, 2);
        let mut owner = Owner { live: vec![Lease { link: old, expires: 100 },
                                          Lease { link: other, expires: 100 }], last: 2 };
        let mut host = Host::default();
        let mut closed = Vec::new();
        owner.expire(&mut host, 100, Some(old.addr), |addr| closed.push(addr));
        assert_eq!(host.left, [other]);
        assert_eq!(closed, [other.addr]);
        assert_eq!(owner.live[0].link, old);
        assert!(owner.retire(&mut host, old.addr));
        assert!(!owner.retire(&mut host, old.addr));
        assert_eq!(host.left, [other, old]);
    }

    #[test]
    fn backpressure_does_not_retire_a_live_connection() {
        let first = link(12345, 1);
        let second = link(12346, 2);
        let mut owner = Owner { live: vec![Lease { link: first, expires: 100 },
                                          Lease { link: second, expires: 100 }], last: 2 };
        let mut host = Host::default();
        owner.reconcile(&mut host, |addr| if addr == first.addr {
            QueueDispatchResult::Deferred
        } else { QueueDispatchResult::MissingSession });
        assert_eq!(host.left, [second]);
        assert_eq!(owner.live.len(), 1);
        assert_eq!(owner.live[0].link, first);
    }

    #[test]
    fn only_pre_receive_transient_errors_are_ignored() {
        for kind in [io::ErrorKind::ConnectionReset, io::ErrorKind::Interrupted] {
            assert!(received_event(Err(io::Error::from(kind)), false).unwrap().is_none());
            assert!(received_event(Err(io::Error::from(kind)), true).is_err());
        }
        assert!(received_event(Err(io::Error::from(io::ErrorKind::PermissionDenied)), false).is_err());
    }
}
