
"""Apply runtime/perf changes to the split workspace. Idempotent-ish: asserts anchors first."""
import os, re, json, collections
ROOT='work/build/zomboid-rust-native/'
def rd(p): return open(ROOT+p,encoding='utf-8').read()
def wr(p,s): os.makedirs(os.path.dirname(ROOT+p) or '.',exist_ok=True); open(ROOT+p,'w',encoding='utf-8').write(s)
log=[]
# ---------- 1. SQLite durability: WAL + synchronous=NORMAL (opt-out) ----------
P='crates/zrn_application/src/persistence.rs'; s=rd(P)
OLD='"PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;",\n        )\n        .map_err(StoreError::Sql)?;'
assert s.count(OLD)==2 or 'fn apply_durability' in s, s.count(OLD)
NEW='"PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;",\n        )\n        .map_err(StoreError::Sql)?;\n        apply_durability(&conn).map_err(StoreError::Sql)?;'
if 'fn apply_durability' not in s:
  s=s.replace(OLD,NEW)
  s=s.rstrip('\n')+r"""

/// Journal and sync policy, applied before any transaction on every open.
///
/// Default: `journal_mode=WAL` + `synchronous=NORMAL`. Commits no longer wait
/// for a disk sync, which keeps SQLite off the 25 ms tick's critical path.
/// The database cannot be corrupted by a crash or power loss, but a power loss
/// (not a process crash) may drop the last few commits.
///
/// Set `ZRN_SQLITE_DURABILITY=full` to restore `synchronous=FULL` (every commit
/// synced). A file already in WAL mode stays in WAL mode; WAL + FULL is fully
/// durable.
fn apply_durability(conn: &Connection) -> rusqlite::Result<()> {
    let full = std::env::var("ZRN_SQLITE_DURABILITY")
        .is_ok_and(|v| v.eq_ignore_ascii_case("full"));
    if full {
        return conn.execute_batch("PRAGMA synchronous=FULL;");
    }
    let mode: String =
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        // e.g. an in-memory or read-only database; keep the strict setting.
        return conn.execute_batch("PRAGMA synchronous=FULL;");
    }
    conn.execute_batch("PRAGMA synchronous=NORMAL;")
}
"""
s=s.replace('//! Transaction and pragma discipline follows the read-only baseline\'s\n//! `src/application/store.rs` (`synchronous=FULL`,',
            '//! Transaction and pragma discipline follows the read-only baseline\'s\n//! `src/application/store.rs` (`synchronous` per `apply_durability`, default WAL+NORMAL,')
wr(P,s); log.append('persistence.rs: WAL+NORMAL via apply_durability() at both open paths')

# ---------- 2. Tick timing ----------
T='crates/zrn_transport/src/transport.rs'; t=rd(T)
assert 'struct TickStats' not in t
assert t.count('            host.advance(ms)?;')==1 and t.count('    let mut stopping = false;')==1
assert t.count('        if maintain {\n')==1 and t.count('            net.tick_outbound(64, 96 << 10, 32, 48 << 10).await?;\n        }\n    }\n}')==1
uses=re.findall(r'^use [^;]+;',t,re.M)
if not any('Instant' in u for u in uses) or not any('Duration' in u for u in uses):
    t='use std::time::{Duration, Instant};\n'+t if not any('Duration' in u or 'Instant' in u for u in uses) else t
t=t.replace('    let mut stopping = false;','    let mut stopping = false;\n    let mut advance_stats = TickStats::new("advance");\n    let mut pass_stats = TickStats::new("maintenance pass");')
t=t.replace('        if maintain {\n','        if maintain {\n            let pass_started = Instant::now();\n',1)
t=t.replace('            host.advance(ms)?;','            let advance_started = Instant::now();\n            host.advance(ms)?;\n            advance_stats.record(advance_started.elapsed());')
t=t.replace('            net.tick_outbound(64, 96 << 10, 32, 48 << 10).await?;\n        }\n    }\n}',
            '            net.tick_outbound(64, 96 << 10, 32, 48 << 10).await?;\n            pass_stats.record(pass_started.elapsed());\n        }\n    }\n}')
t=t.rstrip('\n')+r"""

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
"""
wr(T,t); log.append('transport.rs: TickStats around host.advance and the whole maintenance pass')

# ---------- 3. Threading scaffold (pipeline module) ----------
L='crates/zrn_transport/src/lib.rs'; l=rd(L)
if 'pub mod pipeline;' not in l:
    l=l.rstrip('\n')+'\n\n// Level-1 threading building blocks (not yet wired in; see THREADING.md).\npub mod pipeline;\n'
    wr(L,l)
PIPE=r"""//! Level-1 threading building blocks: one thread owns the game state and
//! everything else feeds it over **bounded** channels.
//!
//! Std-only on purpose, so it builds and tests independently of the server.
//! Not wired into `drive` yet; `THREADING.md` lists the migration steps.

use std::sync::mpsc::{self, Receiver, SyncSender, TryIter, TryRecvError, TrySendError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Bounded channel: a full queue pushes back on the sender instead of growing.
pub fn bounded<T>(capacity: usize) -> (SyncSender<T>, Receiver<T>) {
    mpsc::sync_channel(capacity)
}

/// Move up to `max` queued messages into `out` without blocking.
/// Returns `false` once every sender has gone away.
pub fn drain<T>(rx: &Receiver<T>, max: usize, out: &mut Vec<T>) -> bool {
    for _ in 0..max {
        match rx.try_recv() {
            Ok(v) => out.push(v),
            Err(TryRecvError::Empty) => return true,
            Err(TryRecvError::Disconnected) => return false,
        }
    }
    true
}

/// What the game thread wants after a tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Continue,
    Stop,
}

/// Fixed-step loop on a dedicated OS thread. Missed ticks are skipped (same
/// behaviour as `MissedTickBehavior::Skip`), so an overrun never causes a burst.
pub struct GameLoop {
    pub name: String,
    pub period: Duration,
}

impl GameLoop {
    /// `tick` receives milliseconds since start. The thread owns everything the
    /// closure captures; nothing else touches it, so no locks are needed.
    pub fn spawn<F>(self, mut tick: F) -> std::io::Result<JoinHandle<()>>
    where
        F: FnMut(u64) -> Step + Send + 'static,
    {
        let GameLoop { name, period } = self;
        let period = period.max(Duration::from_millis(1));
        thread::Builder::new().name(name).spawn(move || {
            let start = Instant::now();
            let mut next = start + period;
            loop {
                let ms = start.elapsed().as_millis() as u64;
                if tick(ms) == Step::Stop {
                    break;
                }
                let now = Instant::now();
                if next > now {
                    thread::sleep(next - now);
                    next += period;
                } else {
                    let behind = (now - next).as_nanos() / period.as_nanos();
                    next += period * (behind as u32 + 1);
                }
            }
        })
    }
}

/// The resource that performs saves, owned by the save thread (for example a
/// wrapper around the `rusqlite::Connection`).
pub trait SaveSink: Send + 'static {
    type Job: Send + 'static;
    type Error: std::fmt::Display;
    /// Apply the whole batch atomically (one transaction), in order.
    fn apply(&mut self, batch: &[Self::Job]) -> Result<(), Self::Error>;
}

/// What to do when a batch fails.
#[derive(Clone, Copy, Debug)]
pub enum OnFailure {
    /// Stop at the first failure. Later jobs are never applied.
    Halt,
    /// Retry with linear backoff, then stop.
    Retry { attempts: u32, backoff: Duration },
}

/// Outcome reported back to the game thread. `through` is the highest job
/// sequence number covered by this report.
#[derive(Debug, PartialEq, Eq)]
pub enum SaveReport {
    Saved { through: u64 },
    Failed { through: u64, error: String },
}

/// A dedicated save thread fed by a bounded queue. Jobs that queue up while a
/// batch is being written are merged into the next batch (one transaction).
pub struct SaveWorker<J> {
    tx: SyncSender<(u64, J)>,
    reports: Receiver<SaveReport>,
    handle: JoinHandle<()>,
    next: u64,
}

impl<J: Send + 'static> SaveWorker<J> {
    pub fn spawn<S>(mut sink: S, capacity: usize, batch_max: usize, policy: OnFailure) -> std::io::Result<Self>
    where
        S: SaveSink<Job = J>,
    {
        let (tx, rx) = bounded::<(u64, J)>(capacity.max(1));
        // Reports are tiny and at most one per batch; unbounded so the save
        // thread can never block on a game thread that is busy.
        let (report_tx, reports) = mpsc::channel::<SaveReport>();
        let batch_max = batch_max.max(1);
        let handle = thread::Builder::new().name("save".into()).spawn(move || {
            while let Ok((first, job)) = rx.recv() {
                let mut through = first;
                let mut jobs = Vec::with_capacity(batch_max);
                jobs.push(job);
                while jobs.len() < batch_max {
                    match rx.try_recv() {
                        Ok((seq, job)) => {
                            through = seq;
                            jobs.push(job);
                        }
                        Err(_) => break,
                    }
                }
                let mut attempt = 0;
                let report = loop {
                    match sink.apply(&jobs) {
                        Ok(()) => break SaveReport::Saved { through },
                        Err(error) => match policy {
                            OnFailure::Retry { attempts, backoff } if attempt < attempts => {
                                attempt += 1;
                                thread::sleep(backoff * attempt);
                            }
                            _ => break SaveReport::Failed { through, error: error.to_string() },
                        },
                    }
                };
                let failed = matches!(report, SaveReport::Failed { .. });
                if report_tx.send(report).is_err() || failed {
                    break;
                }
            }
        })?;
        Ok(Self { tx, reports, handle, next: 0 })
    }

    /// Queue a job without blocking. Gives the job back if the queue is full
    /// (back-pressure) or the worker has stopped.
    pub fn try_submit(&mut self, job: J) -> Result<u64, J> {
        let seq = self.next + 1;
        match self.tx.try_send((seq, job)) {
            Ok(()) => {
                self.next = seq;
                Ok(seq)
            }
            Err(TrySendError::Full((_, job)) | TrySendError::Disconnected((_, job))) => Err(job),
        }
    }

    /// Queue a job, waiting for space. Gives the job back if the worker stopped.
    pub fn submit(&mut self, job: J) -> Result<u64, J> {
        let seq = self.next + 1;
        match self.tx.send((seq, job)) {
            Ok(()) => {
                self.next = seq;
                Ok(seq)
            }
            Err(mpsc::SendError((_, job))) => Err(job),
        }
    }

    /// Reports that arrived since the last call. Drain this every tick.
    pub fn reports(&self) -> TryIter<'_, SaveReport> {
        self.reports.try_iter()
    }

    /// Highest sequence number handed out so far.
    pub fn last_submitted(&self) -> u64 {
        self.next
    }

    /// Close the queue, wait for every queued job, return the remaining reports.
    pub fn finish(self) -> Vec<SaveReport> {
        let SaveWorker { tx, reports, handle, .. } = self;
        drop(tx);
        let _ = handle.join();
        reports.try_iter().collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct Mem {
        rows: Arc<Mutex<Vec<u32>>>,
        fail_first: u32,
    }

    impl SaveSink for Mem {
        type Job = u32;
        type Error = String;
        fn apply(&mut self, batch: &[u32]) -> Result<(), String> {
            if self.fail_first > 0 {
                self.fail_first -= 1;
                return Err("disk full".into());
            }
            self.rows.lock().unwrap().extend_from_slice(batch);
            Ok(())
        }
    }

    fn worker(fail_first: u32, policy: OnFailure) -> (SaveWorker<u32>, Arc<Mutex<Vec<u32>>>) {
        let rows = Arc::new(Mutex::new(Vec::new()));
        let sink = Mem { rows: Arc::clone(&rows), fail_first };
        (SaveWorker::spawn(sink, 64, 16, policy).unwrap(), rows)
    }

    #[test]
    fn saves_in_order() {
        let (mut w, rows) = worker(0, OnFailure::Halt);
        for i in 1..=100 {
            assert_eq!(w.submit(i).unwrap(), u64::from(i));
        }
        let reports = w.finish();
        assert_eq!(*rows.lock().unwrap(), (1..=100).collect::<Vec<_>>());
        assert!(matches!(reports.last(), Some(SaveReport::Saved { through: 100 })));
    }

    #[test]
    fn retries_then_succeeds() {
        let policy = OnFailure::Retry { attempts: 3, backoff: Duration::from_millis(1) };
        let (mut w, rows) = worker(2, policy);
        w.submit(7).unwrap();
        let reports = w.finish();
        assert_eq!(*rows.lock().unwrap(), vec![7]);
        assert_eq!(reports, vec![SaveReport::Saved { through: 1 }]);
    }

    #[test]
    fn halts_on_failure() {
        let (mut w, rows) = worker(1, OnFailure::Halt);
        w.submit(1).unwrap();
        let reports = w.finish();
        assert!(rows.lock().unwrap().is_empty());
        assert!(matches!(reports.first(), Some(SaveReport::Failed { through: 1, .. })));
    }

    #[test]
    fn game_loop_stops() {
        let (tx, rx) = bounded(8);
        let mut n = 0;
        let handle = GameLoop { name: "test-game".into(), period: Duration::from_millis(1) }
            .spawn(move |_tick| {
                n += 1;
                tx.send(n).unwrap();
                if n == 3 { Step::Stop } else { Step::Continue }
            })
            .unwrap();
        handle.join().unwrap();
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), vec![1, 2, 3]);
    }
}
"""
wr('crates/zrn_transport/src/pipeline.rs',PIPE); log.append('zrn_transport: new pipeline.rs (GameLoop, SaveWorker, bounded/drain) + 4 unit tests')
open('work/apply_log.json','w').write(json.dumps(log))
print('\n'.join(log))
