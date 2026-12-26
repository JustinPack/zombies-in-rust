//! Fast regression harness for the actual loading queue implementation.
//! World/climate and peer I/O are test doubles; this is not a live-client test.
//! Run: rustc --edition=2024 --test tools/tests/loading_queue_harness.rs -o target/tmp/loading-queue-tests.exe
#![allow(dead_code)]
use std::marker::PhantomData;

#[path = "../../crates/zrn_server/src/server/login_queue.rs"]
mod login_queue;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Connection(u64);
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase { Lobby, Loading, Active {}, Closing }
struct Transfer;
impl Transfer { fn expired(&self, _: u64) -> bool { false } }
struct Peer {
    link: Connection, id: Option<u64>, slots: u8, phase: Phase,
    overflow: bool, done: bool, lobby_data: Transfer, out: Vec<Vec<u8>>,
}
impl Peer {
    fn new(generation: u64) -> Self {
        Self { link: Connection(generation), id: Some(generation), slots: 1,
            phase: Phase::Lobby, overflow: false, done: false,
            lobby_data: Transfer, out: Vec::new() }
    }
    fn notify(&mut self, packet: Vec<u8>) { self.out.push(packet); }
    fn refuse(&mut self, _: u64) { self.phase = Phase::Closing; self.id = None; self.out.clear(); }
}
struct Settings { capacity: usize, login_queue: bool, loading_timeout: u32 }
struct Assets { settings: Settings }
struct Pack { assets: Assets }
struct Clock;
impl Clock {
    fn queue_date(&self) -> [u8; 6] { [0; 6] }
    fn civil_day(&self) -> i64 { 0 }
}
struct World { pack: Pack, clock: Clock }
struct Population;
impl Population { fn occupied_tiles(&self) -> std::iter::Empty<()> { std::iter::empty() } }
struct Climate { script: Vec<(&'static str, f32)> }
struct Seasons;
struct Season { period: u8 }
impl Climate { fn seasons(&self) -> Option<Seasons> { None } }
impl Seasons { fn at_day(&self, _: i64) -> Option<Season> { None } }
struct Host<'a> {
    loading: login_queue::LoadingQueue, live: Vec<Peer>, world: World,
    population: Population, climate: Climate, marker: PhantomData<&'a ()>,
}
impl Host<'_> {
    fn release(&mut self, _: usize) {}
    fn fixture() -> Self {
        Self { loading: Default::default(), live: vec![Peer::new(1), Peer::new(2)],
            world: World { pack: Pack { assets: Assets { settings: Settings {
                capacity: 2, login_queue: true, loading_timeout: 1,
            }}}, clock: Clock }, population: Population,
            climate: Climate { script: vec![] }, marker: PhantomData }
    }
}

#[test]
fn timely_completion_advances_once_and_late_duplicate_does_not_expire_successor() {
    let mut host = Host::fixture();
    assert!(host.request_loading(0, 0));
    assert!(host.request_loading(1, 0));
    assert_eq!(host.live[1].phase, Phase::Lobby);
    assert!(host.finish_loading(0, 999));
    assert_eq!(host.live[1].phase, Phase::Loading);
    assert!(!host.finish_loading(0, 1500));
    assert!(host.finish_loading(1, 1998));
}

#[test]
fn completion_at_deadline_revokes_expired_peer_before_next_turn() {
    let mut host = Host::fixture();
    host.request_loading(0, 0);
    host.request_loading(1, 0);
    assert!(!host.finish_loading(0, 1000));
    assert_eq!(host.live[0].phase, Phase::Closing);
    assert!(!host.live[0].done);
    assert_eq!(host.live[1].phase, Phase::Loading);
    assert!(host.finish_loading(1, 1001));
}

#[test]
fn maintenance_expiry_cannot_leave_old_peer_able_to_finish() {
    let mut host = Host::fixture();
    host.request_loading(0, 0);
    host.request_loading(1, 0);
    host.advance_loading(1000);
    assert_eq!(host.live[0].phase, Phase::Closing);
    assert_eq!(host.live[1].phase, Phase::Loading);
    assert!(!host.finish_loading(0, 1001));
    assert!(host.finish_loading(1, 1002));
}

#[test]
fn obsolete_generation_cannot_remove_replacement_turn() {
    let mut host = Host::fixture();
    host.request_loading(0, 0);
    host.forget_loader(Connection(99), 0);
    assert!(host.finish_loading(0, 1));
}

#[test]
fn queue_disabled_does_not_require_a_turn() {
    let mut host = Host::fixture();
    host.world.pack.assets.settings.login_queue = false;
    assert!(host.request_loading(0, 0));
    assert!(host.request_loading(1, 0));
    assert!(host.finish_loading(0, 2000));
    assert!(host.finish_loading(1, 2000));
}
