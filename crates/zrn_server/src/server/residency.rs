//! The listener, prepared inputs and SQLite lease outlive an idle simulation.
//! No peer, admission, collision page, actor, edit overlay or worker crosses
//! this boundary. A bounded login gate and the server script environment
//! survive sleep. Recovery runs only after authentication or an operator command.
mod sleeping;
use super::*;
use sleeping::Sleeping;
use std::sync::mpsc::Receiver;
const IDLE_MS: u64 = 30_000;

pub(super) struct LoginJob {
    pub(super) link: Connection,
    pub(super) owner: OwnerId,
    pub(super) rx: oneshot::Receiver<bool>,
}
pub(super) struct Logins {
    pub(super) accounts: HashMap<OwnerId, Arc<accounts::Account>>,
    pub(super) next: [u64; CAPACITY + 1],
    pub(super) jobs: Vec<LoginJob>,
    pub(super) verifiers: Arc<tokio::sync::Semaphore>,
    pub(super) capacity: usize,
}
pub(crate) fn free_login_slot(occupied: u64, capacity: usize) -> Option<u8> {
    let slot = occupied.trailing_ones() as u8;
    (usize::from(slot) < capacity && slot < 64).then_some(slot)
}
impl Logins {
    pub(super) fn new(records: &HashMap<OwnerId, Record>, capacity: usize) -> Self {
        Self {
            accounts: records
                .iter()
                .map(|(&owner, r)| (owner, r.account.clone()))
                .collect(),
            next: [0; CAPACITY + 1],
            jobs: Vec::new(),
            verifiers: Arc::new(tokio::sync::Semaphore::new(capacity.min(4))),
            capacity,
        }
    }
    fn matches(&self, records: &HashMap<OwnerId, Record>) -> bool {
        records.len() == self.accounts.len()
            && self.accounts.iter().all(|(owner, old)| {
                records
                    .get(owner)
                    .is_some_and(|r| old.same_enrollment(&r.account))
            })
    }
}
impl Host<'_> {
    fn save_world(&mut self) -> io::Result<()> {
        // Object, inventory and position writes commit on mutation. Flush the
        // remaining sub-second character time and the matching world clock.
        self.save_lives()?;
        self.world.clock.save(self.world.app.store())
    }
}
enum State<'a> {
    Running(Box<Host<'a>>),
    Idle(Box<Sleeping>),
    Failed,
}
pub(super) struct Listener<'a> {
    pack: &'a Prepared,
    commands: Receiver<String>,
    state: State<'a>,
    idle_since: Option<u64>,
    command: Option<String>,
    last_save: u64,
}
fn running(mut host: Host<'_>, ms: u64) -> io::Result<State<'_>> {
    host.elapsed = ms;
    host.reader = Some(terrain::Reader::start()?);
    host.unload();
    Ok(State::Running(Box::new(host)))
}
impl<'a> Listener<'a> {
    pub(super) fn open(
        pack: &'a Prepared,
        db: &Path,
        commands: Receiver<String>,
    ) -> io::Result<Self> {
        Ok(Self {
            pack,
            commands,
            state: running(Host::open(pack, db)?, 0)?,
            idle_since: None,
            command: None,
            last_save: 0,
        })
    }

    pub(super) fn save(&mut self) -> io::Result<()> {
        match &mut self.state {
            State::Running(h) => h.save_world(),
            State::Idle(idle) => idle.finish(),
            State::Failed => Err(io::Error::other("world not available")),
        }
    }
    fn sleep(&mut self) -> io::Result<()> {
        self.save()?;
        let State::Running(h) = std::mem::replace(&mut self.state, State::Failed) else {
            unreachable!()
        };
        self.state = State::Idle(Box::new(Sleeping::new(*h)));
        Ok(())
    }
}
impl Protocol for Listener<'_> {
    fn joined(&mut self, link: Connection) {
        if let State::Running(host) = &mut self.state {
            host.joined(link);
            self.idle_since = None;
        } else if let State::Idle(idle) = &mut self.state {
            idle.joined(link);
        }
    }
    fn left(&mut self, link: Connection) {
        if let State::Running(host) = &mut self.state {
            host.left(link);
        } else if let State::Idle(idle) = &mut self.state {
            idle.left(link);
        }
    }
    fn frame(&mut self, link: Connection, frame: &[u8], ms: u64) -> io::Result<()> {
        match &mut self.state {
            State::Running(h) => h.frame(link, frame, ms),
            State::Idle(idle) => {
                idle.frame(link, frame, ms);
                Ok(())
            }
            State::Failed => Err(io::Error::other("world not available")),
        }
    }
    fn advance(&mut self, ms: u64) -> io::Result<()> {
        if self.command.is_none() {
            self.command = self.commands.try_recv().ok();
        }
        let manual = self.command.as_deref().is_some_and(|s| s.trim() == "save");
        if let State::Idle(idle) = &mut self.state {
            if manual && !idle.recovering() {
                // Sleep already committed all authoritative state. A save
                // request should not allocate an otherwise idle simulation.
                self.command = None;
                self.last_save = ms;
                eprintln!("idle world already checkpointed");
            }
            let Some(host) = idle.poll(self.pack, ms, self.command.is_some())? else {
                return Ok(());
            };
            self.state = State::Running(host);
            self.idle_since = None;
        }
        if let State::Running(h) = &mut self.state {
            h.advance(ms)?;
            let due = self
                .pack
                .assets
                .settings
                .save_interval_ms
                .is_some_and(|interval| ms.saturating_sub(self.last_save) >= interval);
            if let Some(line) = self.command.take() {
                self.idle_since = None;
                if !manual {
                    if h.command(&line)? {
                        eprintln!("local world control accepted");
                    } else {
                        eprintln!("local world control rejected");
                    }
                }
            }
            if due || manual {
                h.save_world()?;
                self.last_save = ms;
                if manual {
                    eprintln!("world checkpoint committed");
                }
            }
            if !h.live.is_empty() || !h.logins.jobs.is_empty() {
                self.idle_since = None;
            } else if ms.saturating_sub(*self.idle_since.get_or_insert(ms)) >= IDLE_MS {
                self.sleep()?;
            }
        }
        Ok(())
    }
    fn shutdown(&mut self, ms: u64) -> io::Result<Vec<(Connection, Vec<u8>)>> {
        let State::Running(h) = &mut self.state else {
            self.save()?;
            return Ok(Vec::new());
        };
        h.advance(ms)?;
        h.save_world()?;
        // Packet 108 is an empty ServerQuit. It explicitly tells the
        // client that the save succeeded, so never send it on an error.
        Ok(h.live
            .iter()
            .filter(|peer| peer.id.is_some() && !matches!(peer.phase, Phase::Closing(_)))
            .map(|peer| (peer.link,crate::server::network_frame::PacketKind::record_server_quit()))
            .collect())
    }
    fn flush(
        &mut self,
        link: Connection,
        ms: u64,
        send: &mut dyn FnMut(Lane, &[u8]) -> NativeSend,
    ) -> bool {
        match &mut self.state {
            State::Running(host) => host.flush(link, ms, send),
            State::Idle(idle) => idle.flush(link, ms, send),
            State::Failed => false,
        }
    }
}
