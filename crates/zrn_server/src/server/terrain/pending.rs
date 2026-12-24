//! Waiting for relevance is distinct from waiting for a generation. Neither
//! can grant visibility, block other requests or interrupt an accepted split.
use super::{Downloads, Map, VecDeque};

const HELD: usize = 1024;
const RANGE_MS: u64 = 5_000;
const GENERATION_MS: u64 = 30_000;

#[derive(Default)]
pub(super) struct Waiting {
    pub(super) held: VecDeque<(u32, u64)>,
    pub(super) changed: bool,
}
impl Downloads {
    pub(in crate::server) fn receive(
        &mut self,
        body: &[u8],
        map: &Map,
        ms: u64,
    ) -> Option<Vec<u32>> {
        let start = self.queue.len();
        let refused = self.request(body)?;
        for id in self.queue.split_off(start) {
            let req = self.ids[&id];
            if req.expired && map.0.contains_key(&req.coord) {
                if self.pending.held.len() == HELD {
                    let (oldest, _) = self.pending.held.pop_front().unwrap();
                    self.queue.push_back(oldest); // expired: reply with ChunkNotReady
                }
                self.pending.held.push_back((id, ms));
            } else {
                self.queue.push_back(id);
            }
            self.pending.changed = true;
        }
        Some(refused)
    }
    pub(in crate::server) fn prioritize(&mut self, ms: u64) {
        let Some(view) = self.view else {
            return;
        };
        if self.pending.changed
            || self
                .pending
                .held
                .front()
                .is_some_and(|&(_, at)| ms.saturating_sub(at) > RANGE_MS)
        {
            self.pending.held.retain(|&(id, at)| {
                let req = self.ids.get_mut(&id).unwrap();
                if view.permits(req.coord) {
                    // A held request was never offered. This is not a revival
                    // of a previously visible and subsequently evicted view.
                    req.expired = false;
                } else if ms.saturating_sub(at) <= RANGE_MS {
                    return true;
                }
                self.queue.push_back(id);
                false
            });
            let fixed = usize::from(self.offset != 0);
            self.queue.make_contiguous()[fixed..].sort_by_key(|id| {
                let req = self.ids[id];
                if req.expired {
                    u32::MAX
                } else {
                    view.distance(req.coord)
                }
            });
            self.pending.changed = false;
        }
    }
    pub(in crate::server) fn expire_faults(&mut self, ms: u64) {
        // CPU/disk wait only. Network backpressure, ready results and queued
        // pages outside the bounded lookahead are not generation timeouts.
        for (&coord, ticket) in &self.reads {
            if ticket
                .waiting_since()
                .is_some_and(|at| ms.saturating_sub(at) > GENERATION_MS)
            {
                for &id in self.queue.iter().skip(usize::from(self.offset != 0)) {
                    let req = self.ids.get_mut(&id).unwrap();
                    if req.coord == coord {
                        req.expired = true;
                    }
                }
            }
        }
    }
}
