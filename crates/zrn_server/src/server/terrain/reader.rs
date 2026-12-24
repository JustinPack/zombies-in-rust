//! Shared, generation-bound terrain faults. Workers see immutable sources,
//! never peers, subscriptions, request numbers or the live simulation.
use super::{Cold, Coord, Data, Downloads, Loaded, Map};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, OnceLock, Weak, mpsc};
use std::thread;

const LOOKAHEAD: usize = 32;
const BYTE_LIMIT: usize = crate::chunk_record::MAX_COMPRESSED_LEN as usize;
const JOBS: usize = LOOKAHEAD * crate::transport::CAPACITY;
const LANES: usize = 2;
type Bytes = Arc<[u8]>;

// Queued jobs and the directory are weak. Cancelling the last request
// releases the recipe and any completed bytes without waiting for the disk.
struct Fault {
    started: u64,
    source: Data,
    result: OnceLock<io::Result<Loaded>>,
}
impl Fault {
    fn read(&self) -> io::Result<Loaded> {
        match &self.source {
            Data::Cold(cold) => cold.restore(),
            data => data.load().map(|b| Loaded {
                rendered_crc: None,
                current: b.clone(),
                original: b,
                state: Box::default(),
            }),
        }
    }
    fn matches(&self, data: &Data) -> bool {
        // Page ranges and generated recipes are immutable for the lifetime
        // of this map. Cold changes use Arc::make_mut to fork the generation.
        match (&self.source, data) {
            (Data::Cold(a), Data::Cold(b)) => Arc::ptr_eq(a, b),
            (Data::Generated(a), Data::Generated(b)) => Arc::ptr_eq(a, b),
            (
                Data::Page {
                    offset: a, hash: x, ..
                },
                Data::Page {
                    offset: b, hash: y, ..
                },
            ) => a == b && x == y,
            _ => false,
        }
    }
}

pub(in crate::server) struct Reader {
    directory: RefCell<HashMap<Coord, Weak<Fault>>>,
    next: Cell<usize>,
    jobs: Vec<mpsc::SyncSender<Weak<Fault>>>,
    workers: Vec<thread::JoinHandle<()>>,
}
impl Reader {
    pub(in crate::server) fn start() -> io::Result<Self> {
        let mut reader = Self {
            directory: RefCell::default(),
            next: Cell::new(0),
            jobs: Vec::new(),
            workers: Vec::new(),
        };
        for lane in 0..LANES {
            let (tx, rx) = mpsc::sync_channel::<Weak<Fault>>(JOBS / LANES);
            let worker = thread::Builder::new()
                .name(format!("terrain-reader-{lane}"))
                .spawn(move || {
                    while let Ok(job) = rx.recv() {
                        if let Some(fault) = job.upgrade() {
                            fault.result.get_or_init(|| fault.read());
                        }
                    }
                })?;
            reader.jobs.push(tx);
            reader.workers.push(worker);
        }
        Ok(reader)
    }
    fn submit(&self, coord: Coord, data: &Data, ms: u64) -> io::Result<Option<Ticket>> {
        let mut directory = self.directory.borrow_mut();
        if let Some(fault) = directory.get(&coord).and_then(Weak::upgrade)
            && fault.matches(data)
        {
            return Ok(Some(Ticket(fault)));
        }
        // Bound dead coordinate keys too, including after long journeys.
        if directory.len() >= JOBS {
            directory.retain(|_, weak| weak.strong_count() != 0);
        }
        let fault = Arc::new(Fault {
            started: ms,
            source: data.clone(),
            result: OnceLock::new(),
        });
        for i in 0..LANES {
            let lane = (self.next.get() + i) % LANES;
            match self.jobs[lane].try_send(Arc::downgrade(&fault)) {
                Ok(()) => {
                    self.next.set((lane + 1) % LANES);
                    directory.insert(coord, Arc::downgrade(&fault));
                    return Ok(Some(Ticket(fault)));
                }
                Err(mpsc::TrySendError::Full(_)) => (),
                Err(mpsc::TrySendError::Disconnected(_)) => return Err(stopped()),
            }
        }
        Ok(None)
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        self.jobs.clear();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}
fn stopped() -> io::Error {
    io::Error::other("terrain reader stopped")
}

pub(super) struct Ticket(Arc<Fault>);
impl Ticket {
    fn ready(source: Data, loaded: Loaded) -> Self {
        Self(Arc::new(Fault {
            started: 0,
            source,
            result: OnceLock::from(Ok(loaded)),
        }))
    }
    pub(super) fn immediate(cold: &Arc<Cold>) -> io::Result<Self> {
        Ok(Self::ready(Data::Cold(cold.clone()), cold.restore()?))
    }
    pub(super) fn matches(&self, data: &Data) -> bool {
        self.0.matches(data)
    }
    pub(super) fn waiting_since(&self) -> Option<u64> {
        self.0.result.get().is_none().then_some(self.0.started)
    }
    pub(super) fn poll(&self) -> io::Result<Option<Bytes>> {
        match self.0.result.get() {
            None => Ok(None),
            Some(Ok(loaded)) => Ok(Some(loaded.current.clone())),
            Some(Err(e)) => Err(io::Error::new(e.kind(), e.to_string())),
        }
    }
    fn take(self) -> Loaded {
        match Arc::try_unwrap(self.0) {
            Ok(fault) => fault.result.into_inner().unwrap().unwrap(),
            // Exactly one accepted offer promotes a cold generation. Only
            // the sparse bytes need copying when another viewer holds it.
            Err(fault) => fault.result.get().unwrap().as_ref().unwrap().clone(),
        }
    }
}
impl Downloads {
    // Only a transport-accepted offer is allowed to change world residency.
    pub(in crate::server) fn promote(&mut self, map: &mut Map) {
        let id = self.queue[0];
        if self.split.is_some() || self.control(map, id).is_some() {
            return;
        }
        let coord = self.ids[&id].coord;
        let chunk = map.0.get_mut(&coord).unwrap();
        if matches!(chunk.data, Data::Cold(_)) {
            let ticket = self.reads.remove(&coord).expect("accepted cold offer");
            assert!(ticket.matches(&chunk.data));
            let loaded = ticket.take();
            let keep = (!chunk.mutable()).then(|| loaded.current.clone());
            chunk.activate(loaded);
            if let Some(bytes) = keep {
                self.reads.insert(
                    coord,
                    Ticket::ready(
                        chunk.data.clone(),
                        Loaded {
                            rendered_crc: None,
                            current: bytes.clone(),
                            original: bytes,
                            state: Box::default(),
                        },
                    ),
                );
            }
            map.2.hot.push(coord);
            map.2.load_revision=map.2.load_revision.wrapping_add(1);
            map.2.hot_revision.insert(coord,map.2.load_revision);
        }
    }
    /// Skip a slow fault when other pages are ready. Never rotate a partial
    /// stream or acknowledge a request until its offered bytes are accepted.
    pub(super) fn select_ready(&mut self, map: &Map) {
        if self.offset != 0 || self.queue.len() < 2 {
            return;
        }
        let ready = self.queue.iter().take(LOOKAHEAD).position(|&id| {
            if self.control(map, id).is_some() {
                return true;
            }
            let coord = self.ids[&id].coord;
            let data = &map.0[&coord].data;
            matches!(data, Data::Resident(_))
                || self
                    .reads
                    .get(&coord)
                    .is_some_and(|t| t.matches(data) && t.0.result.get().is_some())
        });
        if let Some(i) = ready.filter(|&i| i > 0) {
            let id = self.queue.remove(i).unwrap();
            self.queue.push_front(id);
        }
    }
    pub(in crate::server) fn schedule(
        &mut self,
        map: &Map,
        reader: &Reader,
        ms: u64,
    ) -> io::Result<()> {
        self.prioritize(ms);
        if self.queue.is_empty() {
            self.reads.clear();
            return Ok(());
        }
        if reader.workers.iter().any(thread::JoinHandle::is_finished) {
            return Err(stopped());
        }
        let mut next = HashMap::with_capacity(LOOKAHEAD.min(self.queue.len()));
        let mut remaining = BYTE_LIMIT;
        let mut remaining_state = crate::chunk_record::MAX_STATE_LEN as usize;
        let mut remaining_original = BYTE_LIMIT;
        for &id in self.queue.iter().take(LOOKAHEAD) {
            if self.control(map, id).is_some() {
                continue;
            }
            let coord = self.ids[&id].coord;
            let data = &map.0[&coord].data;
            if matches!(data, Data::Resident(_)) || next.contains_key(&coord) {
                continue;
            }
            let Some(left) = remaining.checked_sub(data.len()) else {
                break;
            };
            if let Data::Cold(c) = data {
                let state_len = match &c.original {
                    Data::Generated(recipe) => recipe.state_len,
                    _ => c.state.as_ref().map_or(0, Data::len),
                };
                let Some(s) = remaining_state.checked_sub(state_len) else {
                    break;
                };
                let Some(o) = remaining_original.checked_sub(c.original.len()) else {
                    break;
                };
                remaining_state = s;
                remaining_original = o;
            }
            let ticket = match self.reads.remove(&coord).filter(|t| t.matches(data)) {
                Some(ticket) => ticket,
                None => match reader.submit(coord, data, ms)? {
                    Some(ticket) => ticket,
                    None => break,
                },
            };
            next.insert(coord, ticket);
            remaining = left;
        }
        self.reads = next;
        self.expire_faults(ms);
        Ok(())
    }
}
