//! Per-connection chunk subscriptions. A completed download is distinct from
//! the server's cell-readiness map and from having a request in flight.
use super::{Coord, Downloads, Map, Projection};
use crate::server::Position;



#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct View {
    center: Coord,
    radius: u32,
}
impl View {
    fn new(pos: Position, width: u8) -> Self {
        let chunk = |n: i16| i32::from(n).div_euclid(8);
        Self {
            center: (chunk(pos.x), chunk(pos.y)),
            radius: u32::from(width / 2),
        }
    }
    pub(super) fn distance(self, coord: Coord) -> u32 {
        self.center
            .0
            .abs_diff(coord.0)
            .max(self.center.1.abs_diff(coord.1))
    }
    pub(super) fn contains(self, coord: Coord) -> bool {
        self.distance(coord) <= self.radius
    }
    // Stock may request the leading strip before its movement report arrives.
    pub(super) fn permits(self, coord: Coord) -> bool {
        self.distance(coord) <= self.radius + 1
    }
}

pub(super) struct Staged {
    crc: u32,
    projection: Projection,
}

impl Downloads {
    pub(in crate::server) fn loading(&mut self, pos: Position) {
        // The actual grid width is not available until PlayerConnect.
        self.view = Some(View::new(pos, 19));
    }
    pub(in crate::server) fn loading_center(&self) -> Option<Coord> {
        self.view.map(|v| (v.center.0 * 8 + 4, v.center.1 * 8 + 4))
    }
    pub(in crate::server) fn received_chunk(&self, coord: Coord) -> bool {
        self.received.contains_key(&coord)
    }
    pub(in crate::server) fn has_center(&self) -> bool {
        self.view
            .is_some_and(|v| self.received.contains_key(&v.center))
    }
    /// Called only on entry or after a committed move. Returns true if a
    /// completed prefetch became visible and may need authoritative deltas.
    pub(in crate::server) fn recenter(&mut self, map: &Map, pos: Position, width: u8) -> bool {
        let next = View::new(pos, width);
        let old = self.view.replace(next);
        if old == Some(next) {
            return false;
        }
        self.pending.changed = true;
        // Don't let cancellation restore an evicted view, or let the final
        // part of a stale refresh silently reinstate interaction rights.
        for request in self.ids.values_mut() {
            let coord = request.coord;
            request.expired |= !next.permits(coord)
                || (old.is_some_and(|v| v.contains(coord)) && !next.contains(coord));
        }
        if self.queue.front().is_some_and(|id| self.ids[id].expired) {
            self.split = None;
            self.offset = 0;
        }
        let evicted: Vec<_> = self
            .received
            .keys()
            .copied()
            .filter(|&c| !next.contains(c))
            .collect();
        for coord in evicted {
            self.received.remove(&coord);
            if let Some(overlay) = &map.0[&coord].overlay {
                overlay.projection.withdraw(self);
            }
        }
        self.staged.retain(|&coord, _| next.permits(coord));
        self.object_requests.retain(|&coord|next.permits(coord)
            && (!old.is_some_and(|v|v.contains(coord)) || next.contains(coord)));
        let incoming: Vec<_> = self
            .staged
            .keys()
            .copied()
            .filter(|&c| next.contains(c))
            .collect();
        let promoted = !incoming.is_empty();
        for coord in incoming {
            let snapshot = self.staged.remove(&coord).unwrap();
            self.received.insert(coord, snapshot.crc);
            if self.refreshing(coord) {
                // A newer copy is already in flight. Publishing the staged
                // projection now could queue duplicate deltas behind it.
                self.split.as_mut().unwrap().cancelled = snapshot.projection;
            } else {
                snapshot.projection.install(self);
            }
        }
        promoted
    }
    pub(super) fn install(&mut self, coord: Coord, crc: u32, projection: Option<Projection>) {
        let view = self.view.expect("no terrain before verified loading");
        if view.contains(coord) {
            self.received.insert(coord, crc);
            if let Some(snapshot) = projection {
                snapshot.install(self);
            }
        } else if view.permits(coord) {
            self.staged.insert(
                coord,
                Staged {
                    crc,
                    projection: projection.unwrap_or_default(),
                },
            );
        }
    }
}
