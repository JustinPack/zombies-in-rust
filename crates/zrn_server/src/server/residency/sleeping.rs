//! Idle admission remains under the same transport owner. Only the bound
//! store and a read-only prepared snapshot travel to the recovery worker.
use super::*;
use std::thread::{self, JoinHandle};

struct Recovery(Option<JoinHandle<io::Result<Box<Host<'static>>>>>);
impl Recovery {
    fn start(pack: Prepared, store: CheckpointStore) -> io::Result<Self> {
        let job = thread::Builder::new()
            .name("world-recovery".into())
            .spawn(move || {
                let mut host = Box::new(Host::restore(std::borrow::Cow::Owned(pack), store)?);
                // Run the potentially large cold sweep here too, not on the UDP thread.
                host.unload();
                host.reader = Some(terrain::Reader::start()?);
                Ok(host)
            })?;
        Ok(Self(Some(job)))
    }
    fn join(&mut self) -> io::Result<Box<Host<'static>>> {
        self.0
            .take()
            .ok_or_else(failed)?
            .join()
            .map_err(|_| failed())?
    }
}
impl Drop for Recovery {
    fn drop(&mut self) {
        // Even a cancelled serving future must not orphan the exclusive DB claim.
        if let Some(worker) = self.0.take() {
            let _ = worker.join();
        }
    }
}
fn failed() -> io::Error {
    io::Error::other("world recovery worker stopped")
}

enum Source {
    Stored(CheckpointStore),
    Loading(Recovery),
    Failed,
}
pub(super) struct Sleeping {
    source: Source,
    speed:u8,
    peers: Vec<Peer>,
    logins: Logins,
    scripts: Option<lua::Engine>,
}
impl Sleeping {
    pub(super) fn new(host: Host<'_>) -> Self {
        let Host {
            world,
            reader,
            logins,
            scripts,
            ..
        } = host;
        drop(reader);
        world.pack.lots.discard_cached_sources();
        Self {
            speed:world.clock.speed(),
            source: Source::Stored(world.app.into_idle_store()),
            peers: Vec::new(),
            logins,
            scripts,
        }
    }
    pub(super) fn joined(&mut self, link: Connection) {
        self.peers.retain(|p| p.link.addr != link.addr);
        self.peers.push(Peer::new(link));
    }
    pub(super) fn left(&mut self, link: Connection) {
        self.peers.retain(|p| p.link != link);
    }
    pub(super) fn frame(&mut self, link: Connection, frame: &[u8], ms: u64) {
        let Some(p) = self.peers.iter_mut().find(|p| p.link == link) else {
            return;
        };
        match p.phase {
            Phase::Login => self.logins.start(p, frame, ms),
            Phase::Closing(_) => (),
            // The lobby has not been offered yet. Don't retain arbitrary
            // pipelined packets or give a slot to a recycled address.
            _ => p.refuse(ms),
        }
    }
    pub(super) fn flush(
        &mut self,
        link: Connection,
        ms: u64,
        send: &mut dyn FnMut(Lane, &[u8]) -> NativeSend,
    ) -> bool {
        let Some(p) = self.peers.iter_mut().find(|p| p.link == link) else {
            return false;
        };
        if matches!(p.phase,Phase::Closing(until) if ms>=until) {
            return false;
        }
        while let Some(frame) = p.out.front() {
            match send(Lane::Ordered, frame) {
                NativeSend::Enqueued => {
                    p.out.pop_front();
                }
                NativeSend::Deferred => break,
                _ => return false,
            }
        }
        true
    }
    pub(super) fn recovering(&self) -> bool {
        matches!(self.source, Source::Loading(_))
    }
    pub(super) fn poll(
        &mut self,
        pack: &Prepared,
        ms: u64,
        command: bool,
    ) -> io::Result<Option<Box<Host<'static>>>> {
        self.logins.poll(&mut self.peers, ms, |_, _| {});
        if matches!(self.source, Source::Stored(_))
            && (command || self.peers.iter().any(|p| p.id.is_some()))
        {
            let Source::Stored(store) = std::mem::replace(&mut self.source, Source::Failed) else {
                unreachable!()
            };
            self.source = Source::Loading(Recovery::start(pack.clone(), store)?);
        }
        let Source::Loading(job) = &mut self.source else {
            return Ok(None);
        };
        if !job.0.as_ref().is_some_and(|j| j.is_finished()) {
            return Ok(None);
        }
        let Source::Loading(mut recovery) = std::mem::replace(&mut self.source, Source::Failed)
        else {
            unreachable!()
        };
        let mut host = recovery.join()?;
        // No profile or actor has been admitted. The worker rebuilt all
        // durable records under the retained lease. Check the directory
        // before transferring even a still-running verification request.
        if !self.logins.matches(&host.world.records) {
            return Err(io::Error::other("enrollment changed during idle recovery"));
        }
        host.elapsed = ms;
        host.world.clock.set_speed(self.speed);
        host.scripts = self.scripts.take();
        std::mem::swap(&mut host.logins, &mut self.logins);
        host.live = std::mem::take(&mut self.peers);
        let initial=if host.live.iter().any(|p|p.id.is_some()) {
            host.initial_global_objects()
        } else {None};
        for p in &mut host.live {
            if let Some(id) = p.id {
                p.respawn=host.world.respawn_destination(id.owner);
                p.out = pack.assets.bootstrap(id.slot, &host.world.clock,initial.as_deref(),p.respawn.map(|r|r.coords()),&mut p.lobby_data);
            }
        }
        Ok(Some(host))
    }
    pub(super) fn finish(&mut self) -> io::Result<()> {
        if let Source::Loading(job) = &mut self.source {
            let mut host = job.join()?;
            host.save_world()?;
            self.source = Source::Stored(host.world.app.into_idle_store());
        }
        Ok(())
    }
}
