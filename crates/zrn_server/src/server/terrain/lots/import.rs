//! Compile independent LOTP columns from an authenticated source snapshot.
//! Workers return recipes, not live cells. The owner decides publication
//! order and attaches room geometry, cross-page topology and fixtures.
use super::*;
use crate::chunk_record::{MAX_COMPRESSED_LEN, MAX_STATE_LEN};
use std::thread;

type Page = (Coord, Arc<Recipe>);
struct Source<'a> {
    header: &'a Header,
    cell: Coord,
    region: Arc<regions::Region>,
    pager: &'a Pager,
    bytes: &'a [u8],
    starts: [usize; 1025],
}
impl Source<'_> {
    fn compile(&self, range: std::ops::Range<usize>) -> io::Result<Vec<Page>> {
        let mut pages = Vec::with_capacity(range.len());
        for i in range {
            let offset = self.starts[i];
            let bytes = &self.bytes[offset..self.starts[i + 1]];
            let Some(page) = self.header.page(i, bytes)? else {
                continue;
            };
            if page.bytes.len() > MAX_COMPRESSED_LEN as usize
                || page.state.len() > MAX_STATE_LEN as usize
            {
                return Err(bad());
            }
            // IsoLot indexes the local X column first, unlike square bits.
            let coord = (
                self.cell.0 * 32 + i as i32 / 32,
                self.cell.1 * 32 + i as i32 % 32,
            );
            let recipe = Recipe {
                levels: page.levels,
                landings: page.landings,
                climbing: page.climbing,
                region: self.region.clone(),
                index: i,
                walls: page.walls,
                source: self.pager.page(offset, bytes),
                len: page.bytes.len(),
                state_len: page.state.len(),
                fixtures: page.fixtures,
                walk: page.walk,
                crc: page.crc,
            };
            pages.push((coord, Arc::new(recipe)));
        }
        Ok(pages)
    }
}

pub(super) fn compile(
    header: &Header,
    cell: Coord,
    region: Arc<regions::Region>,
    pager: &Pager,
    bytes: &[u8],
) -> io::Result<Vec<Page>> {
    let mut index = bytes
        .strip_prefix(b"LOTP\x01\0\0\0\0\x04\0\0")
        .ok_or_else(bad)?;
    let mut starts = [0; 1025];
    for start in &mut starts[..1024] {
        *start = number(&mut index)? as usize;
        if number(&mut index)? != 0 {
            return Err(bad());
        }
    }
    starts[1024] = bytes.len();
    if starts[0] != 8204
        || starts
            .windows(2)
            .any(|pair| pair[0] >= pair[1] || pair[1] - pair[0] > 256 * 1024)
    {
        return Err(bad());
    }
    let source = &Source {
        header,
        cell,
        region,
        pager,
        bytes,
        starts,
    };
    let lanes = thread::available_parallelism().map_or(1, |n| n.get().min(4));
    if lanes == 1 {
        return source.compile(0..1024);
    }
    thread::scope(|scope| {
        let mut workers = Vec::with_capacity(lanes);
        for lane in 0..lanes {
            let range = lane * 1024 / lanes..(lane + 1) * 1024 / lanes;
            workers.push(
                thread::Builder::new()
                    .name(format!("lot-compile-{lane}"))
                    .spawn_scoped(scope, move || source.compile(range))?,
            );
        }
        // Join every worker, including after a malformed column. Never
        // retain a partial cell or publish according to completion order.
        let results: Vec<_> = workers.into_iter().map(|worker| worker.join()).collect();
        let mut pages = Vec::with_capacity(1024);
        for result in results {
            pages.extend(result.map_err(|_| io::Error::other("LOTP compiler stopped"))??);
        }
        Ok(pages)
    })
}
