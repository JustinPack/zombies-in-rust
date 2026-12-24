//! A recipe pins the source identity, not a decoded 256x256 cell. Terrain
//! workers reacquire the tile table and reverse room buckets on a cold miss.
//! Cross-border rectangles are captured in owner order at import, so a cold
//! page never has to open or load a second cell to resolve one room.
use super::*;
use ring::digest::digest;
use std::collections::VecDeque;
use std::fs::File;
use std::io::Seek;
use std::sync::Mutex;

const CELLS: usize = 4;
const DECODED_BYTES: usize = 32 << 20;
struct Entry {
    coord: Coord,
    header: Arc<Header>,
    bytes: usize,
}
#[derive(Default)]
pub(super) struct Cache(Mutex<VecDeque<Entry>>);
impl Cache {
    fn get(&self, coord: Coord) -> io::Result<Option<Arc<Header>>> {
        let mut q = self.0.lock().map_err(|_| bad())?;
        let Some(i) = q.iter().position(|e| e.coord == coord) else {
            return Ok(None);
        };
        if i != 0 {
            let hit = q.remove(i).unwrap();
            q.push_front(hit);
        }
        Ok(Some(q[0].header.clone()))
    }
    fn install(&self, coord: Coord, header: Header) -> io::Result<Arc<Header>> {
        let bytes = header.tiles.capacity() * size_of::<Option<u32>>()
            + header.cell.as_ref().map_or(0, buildings::Cell::cost);
        let header = Arc::new(header);
        // Oversized cells can still be served but aren't cached. An in-flight
        // read owns its own immutable reference across a view transition.
        if bytes > DECODED_BYTES {
            return Ok(header);
        }
        let mut q = self.0.lock().map_err(|_| bad())?;
        if let Some(e) = q.iter().find(|e| e.coord == coord) {
            return Ok(e.header.clone());
        }
        let mut total = bytes + q.iter().map(|e| e.bytes).sum::<usize>();
        while q.len() >= CELLS || total > DECODED_BYTES {
            total -= q.pop_back().unwrap().bytes;
        }
        q.push_front(Entry {
            coord,
            header: header.clone(),
            bytes,
        });
        Ok(header)
    }
    pub(super) fn trim(&self, centers: &[Coord]) {
        if let Ok(mut q) = self.0.try_lock() {
            q.retain(|e| near(e.coord, centers));
        }
    }
}
// Cover both the largest negotiated view and its prefetch halo. Do not
// discard one region while a second active player is using it.
pub(super) fn near((cx, cy): Coord, centers: &[Coord]) -> bool {
    centers
        .iter()
        .any(|&(x, y)| (-96..352).contains(&(x - cx * 256)) && (-96..352).contains(&(y - cy * 256)))
}
pub(super) struct Region {
    coord: Coord,
    file: Mutex<File>,
    len: usize,
    hash: [u8; 32],
    foreign: Box<[buildings::Rect]>,
    definitions: Option<Arc<buildings::Definitions>>,
    cache: Arc<Cache>,
}
impl Region {
    pub(super) fn new(
        coord: Coord,
        file: File,
        bytes: &[u8],
        rectangles: &[buildings::Rect],
        definitions: Option<Arc<buildings::Definitions>>,
        cache: Arc<Cache>,
    ) -> Self {
        let foreign = rectangles
            .iter()
            .copied()
            .filter(|r| r.owner() != coord && r.overlaps(coord))
            .collect();
        Self {
            coord,
            file: Mutex::new(file),
            len: bytes.len(),
            hash: digest(&SHA256, bytes).as_ref().try_into().unwrap(),
            foreign,
            definitions,
            cache,
        }
    }
    pub(super) fn header(&self) -> io::Result<Arc<Header>> {
        if let Some(h) = self.cache.get(self.coord)? {
            return Ok(h);
        }
        // Never hold the shared cache lock over file I/O or parsing. Keep
        // the original handle and check the entire header, including tail.
        // Coalesce adjacent page misses in the same region. This guard
        // covers only this source, not any other cell or the shared LRU.
        let mut file = self.file.lock().map_err(|_| bad())?;
        if let Some(h) = self.cache.get(self.coord)? {
            return Ok(h);
        }
        if file.metadata()?.len() != self.len as u64 {
            return Err(bad());
        }
        let mut bytes = vec![0; self.len];
        file.rewind()?;
        file.read_exact(&mut bytes)?;
        if digest(&SHA256, &bytes).as_ref() != self.hash {
            return Err(io::Error::other("lot header changed since verification"));
        }
        let mut header = Header::parse(&bytes)?;
        if let Some(defs) = &self.definitions {
            let (mut cell, local) = buildings::Cell::parse(&bytes, defs, self.coord)?;
            let split = self.foreign.partition_point(|r| r.owner() < self.coord);
            let mut budget = 1 << 20;
            for rects in [&self.foreign[..split], &local[..], &self.foreign[split..]] {
                cell.index_rooms(self.coord, rects, &mut budget)?;
            }
            header.cell = Some(cell);
        }
        self.cache.install(self.coord, header)
    }
}
