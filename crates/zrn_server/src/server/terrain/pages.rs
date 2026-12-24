//! Immutable compressed chunks are addressed by their verified byte range.
//! The original file handle prevents path substitution. Each cache miss is
//! authenticated again because an open file can still be changed in place.
use ring::digest::{SHA256, digest};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};

const MAX_PAGES: usize = 128;
const MAX_BYTES: usize = 4 << 20;

#[derive(Clone)]
pub(super) struct Pager(Arc<Mutex<Cache>>);
struct Cache {
    file: File,
    bytes: usize,
    // One cache per verified file, one distinct range per record. Most
    // accesses are to the front (the next fragment of the same chunk).
    recent: VecDeque<(u64, Arc<[u8]>)>,
}
#[derive(Clone)]
pub(super) enum Data {
    Generated(Arc<super::lots::Recipe>),
    Cold(Arc<super::Cold>),
    Resident(Arc<[u8]>),
    Page {
        pager: Pager,
        offset: u64,
        len: usize,
        hash: [u8; 32],
    },
}
impl Pager {
    pub fn new(file: File) -> Self {
        Self(Arc::new(Mutex::new(Cache {
            file,
            bytes: 0,
            recent: VecDeque::new(),
        })))
    }
    pub fn page(&self, offset: usize, bytes: &[u8]) -> Data {
        Data::Page {
            pager: self.clone(),
            offset: offset as u64,
            len: bytes.len(),
            hash: digest(&SHA256, bytes).as_ref().try_into().unwrap(),
        }
    }
    pub(super) fn clear(&self) {
        if let Ok(mut cache) = self.0.lock() {
            cache.recent = VecDeque::new();
            cache.bytes = 0;
        }
    }
    // Simulation-side eviction must never wait behind a worker's disk read.
    pub(super) fn trim(&self) {
        if let Ok(mut cache) = self.0.try_lock()
            && !cache.recent.is_empty()
        {
            cache.recent = VecDeque::new();
            cache.bytes = 0;
        }
    }
    fn read(&self, offset: u64, len: usize, hash: &[u8; 32]) -> io::Result<Arc<[u8]>> {
        let mut cache = self
            .0
            .lock()
            .map_err(|_| io::Error::other("terrain cache unavailable"))?;
        if let Some(i) = cache.recent.iter().position(|(at, _)| *at == offset) {
            let hit = cache.recent.remove(i).unwrap();
            cache.recent.push_front(hit);
            return Ok(cache.recent[0].1.clone());
        }
        if len > MAX_BYTES {
            return Err(io::Error::other("oversized terrain page"));
        }
        cache.file.seek(SeekFrom::Start(offset))?;
        let mut bytes = vec![0; len];
        cache.file.read_exact(&mut bytes)?;
        if digest(&SHA256, &bytes).as_ref() != hash {
            return Err(io::Error::other("terrain changed since verification"));
        }
        while cache.bytes + len > MAX_BYTES || cache.recent.len() >= MAX_PAGES {
            cache.bytes -= cache.recent.pop_back().unwrap().1.len();
        }
        cache.bytes += len;
        let bytes: Arc<[u8]> = bytes.into();
        cache.recent.push_front((offset, bytes.clone()));
        Ok(bytes)
    }
}
impl Data {
    pub fn len(&self) -> usize {
        match self {
            Self::Cold(c) => c.budget(),
            Self::Generated(recipe) => recipe.len,
            Self::Resident(b) => b.len(),
            Self::Page { len, .. } => *len,
        }
    }
    pub fn load(&self) -> io::Result<Arc<[u8]>> {
        match self {
            Self::Cold(c) => Ok(c.restore()?.current),
            Self::Generated(recipe) => recipe.load(),
            Self::Resident(b) => Ok(b.clone()),
            Self::Page {
                pager,
                offset,
                len,
                hash,
            } => pager.read(*offset, *len, hash),
        }
    }
}
