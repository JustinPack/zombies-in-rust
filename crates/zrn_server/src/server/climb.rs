//! Intact windows, tall walls and low fences. State packets are evidence of intent,
//! not authority to move, instantiate a state class or execute a saved table.
use super::*;
use crate::persistence::objects::DoorState;
use crate::player::SillStep;

const STATE: &[u8] = b"zombie.ai.states.ClimbThroughWindowState";
const WALL: &[u8] = b"zombie.ai.states.ClimbOverWallState";
const FENCE: &[u8] = b"zombie.ai.states.ClimbOverFenceState";
const GROUND: &[u8] = b"zombie.ai.states.PlayerSitOnGroundState";
const FITNESS: &[u8] = b"zombie.ai.states.FitnessState";
// Host pacing policy, not a claim about animation duration.
const MIN_MS: u64 = 350;
const MAX_MS: u64 = 4000;

struct Input<'a>(&'a [u8]);
impl<'a> Input<'a> {
    fn read<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (a, b) = self.0.split_at_checked(N)?;
        self.0 = b;
        a.try_into().ok()
    }
    fn byte(&mut self) -> Option<u8> {
        Some(self.read::<1>()?[0])
    }
    fn int(&mut self) -> Option<i32> {
        Some(i32::from_be_bytes(self.read()?))
    }
    fn xy(&mut self) -> Option<(i32, i32)> {
        Some((self.int()?, self.int()?))
    }
    fn player(&mut self, who: i16) -> Option<()> {
        (i16::from_be_bytes(self.read()?) == who && self.byte()? == 1).then_some(())
    }
    fn text(&mut self) -> Option<&'a [u8]> {
        let n = usize::from(u16::from_be_bytes(self.read()?));
        if n > 128 {
            return None;
        }
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
}
// StatePacket is an animation observation. Its position can lag behind a
// movement correction. Check the common envelope before any pose changes.
// Only the individual action parsers may interpret the table or events.
pub(super) fn state_near(frame: &[u8], who: i16, pos: Position) -> Option<bool> {
    if frame.len() > 512 {
        return None;
    }
    let mut b = Input(frame);
    let x = f32::from_be_bytes(b.read()?);
    let y = f32::from_be_bytes(b.read()?);
    let z = f32::from_be_bytes(b.read()?);
    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
        return None;
    }
    b.player(who)?;
    if b.text()?.is_empty() || b.byte()? > 1 {
        return None;
    }
    // At minimum, two collection counts and the final Enter/Execute/Exit ordinal.
    let (data, stage) = b.0.split_last_chunk::<4>()?;
    if data.len() < 8 || !(0..=2).contains(&i32::from_be_bytes(*stage)) {
        return None;
    }
    Some(
        (z - pos.z).abs() < 1.0
            && (x - f32::from(pos.x)).abs() < 2.0
            && (y - f32::from(pos.y)).abs() < 2.0,
    )
}

// The stock sit-on-ground state carries local animation timing and nearby
// fire hints. Neither may grant warmth, affect elapsed time or be relayed.
pub(super) fn ground(frame: &[u8], who: i16, pos: Position) -> Option<bool> {
    let mut b = Input(frame);
    for c in [pos.x, pos.y] {
        if f32::from_be_bytes(b.read()?).floor() != f32::from(c) {
            return None;
        }
    }
    if pos.z.fract() != 0. || f32::from_be_bytes(b.read()?) != pos.z {
        return None;
    }
    b.player(who)?;
    if b.text()? != GROUND || b.byte()? != 0 {
        return None;
    }
    let count = b.int()?;
    if !(1..=4).contains(&count) {
        return None;
    }
    let mut seen = 0;
    for _ in 0..count {
        if b.byte()? != 1 {
            return None;
        }
        let key = match (b.text()?, b.byte()?) {
            (b"fire", 5) if b.byte()? <= 1 => 1,
            (b"sitgroundanim", 1) => { b.text()?; 2 }
            (b"check_fire", 29) => { b.read::<8>()?; 4 }
            (b"change_anim", 29) => { b.read::<8>()?; 8 }
            _ => return None,
        };
        if seen & key != 0 {
            return None;
        }
        seen |= key;
    }
    let events = b.int()?;
    if seen & 1 == 0 || !(0..=8).contains(&events) {
        return None;
    }
    for _ in 0..events {
        b.text()?;
        b.text()?;
    }
    let stage = b.int()?;
    (b.0.is_empty() && matches!(stage, 0 | 2)).then_some(stage == 0)
}
pub(super) fn seated(who: i16, pos: Position, entering: bool) -> Vec<u8> {
    let mut frame = crate::server::network_frame::PacketKind::State.start_packet();
    for value in pos.center() {
        frame.extend(value.to_be_bytes());
    }
    frame.extend(who.to_be_bytes());
    frame.push(1);
    stock::utf(&mut frame, GROUND);
    frame.push(0);
    frame.extend(2i32.to_be_bytes());
    frame.push(1);
    stock::utf(&mut frame, b"fire");
    frame.extend([5, 0, 1]);
    stock::utf(&mut frame, b"sitgroundanim");
    frame.push(1);
    stock::utf(&mut frame, b"Idle");
    frame.extend(i32::from(entering).to_be_bytes());
    if entering {
        stock::utf(&mut frame, b"EventSitOnGround");
        stock::utf(&mut frame, b"");
    }
    frame.extend((if entering { 0i32 } else { 2 }).to_be_bytes());
    frame
}

// FitnessState.stage is an observation, never the exercise repetition
// clock. In particular, a stream of Execute packets has zero XP value.
// The reported tile may lag the authoritative tile by one step (the
// client exits the animation as it starts walking away, before the
// server commits the move), so accept a one-tile tolerance; the
// exercise/state checks in `exercise_state` decide what the report
// may change.
pub(super) fn fitness_stage(frame: &[u8], who: i16, pos: Position) -> Option<(survival::Exercise, u32)> {
    let mut b = Input(frame);
    for c in [pos.x, pos.y] {
        if (f32::from_be_bytes(b.read()?).floor() - f32::from(c)).abs() > 1. {
            return None;
        }
    }
    if pos.z.fract() != 0. || f32::from_be_bytes(b.read()?) != pos.z { return None; }
    b.player(who)?;
    if b.text()? != FITNESS || b.byte()? != 0 { return None; }
    let n = b.int()?;
    if !(4..=6).contains(&n) { return None; }
    let mut exercise = None;
    let mut seen = 0;
    for _ in 0..n {
        if b.byte()? != 1 { return None; }
        let mask = match (b.text()?, b.byte()?) {
            (b"fitness_finished", 5) if b.byte()? <= 1 => 1,
            (b"exercise_ended", 5) if b.byte()? <= 1 => 2,
            (b"exercise_type", 1) => {
                exercise = Some(survival::Exercise::parse(b.text()?)?);
                4
            }
            (b"exercise_hand", 1) => { b.text()?; 8 }
            (b"fitness_speed", 28) if f32::from_be_bytes(b.read()?).is_finite() => 16,
            (b"fitness_struggle", 5) if b.byte()? <= 1 => 32,
            _ => return None,
        };
        if seen & mask != 0 { return None; }
        seen |= mask;
    }
    let n = b.int()?;
    if !(0..=8).contains(&n) { return None; }
    for _ in 0..n {
        b.text()?;
        b.text()?;
    }
    let stage = b.int()?;
    (b.0.is_empty() && (0..=2).contains(&stage)).then_some((exercise?, stage as u32))
}
pub(super) fn fitness_image(
    who: i16, pos: Position, exercise: survival::Exercise, speed: f32, struggle: bool, enter: bool,
) -> Vec<u8> {
    let mut frame = crate::server::network_frame::PacketKind::State.start_packet();
    for value in pos.center() {
        frame.extend(value.to_be_bytes());
    }
    frame.extend(who.to_be_bytes());
    frame.push(1);
    stock::utf(&mut frame, FITNESS);
    frame.push(0);
    frame.extend(6i32.to_be_bytes());
    let field = |b: &mut Vec<u8>, key: &[u8], tag: u8| {
        b.push(1);
        stock::utf(b, key);
        b.push(tag);
    };
    field(&mut frame, b"fitness_finished", 5);
    frame.push(u8::from(!enter));
    field(&mut frame, b"exercise_ended", 5);
    frame.push(u8::from(!enter));
    field(&mut frame, b"exercise_type", 1);
    stock::utf(&mut frame, exercise.key().as_bytes());
    field(&mut frame, b"exercise_hand", 1);
    stock::utf(&mut frame, b"");
    field(&mut frame, b"fitness_speed", 28);
    frame.extend(speed.to_be_bytes());
    field(&mut frame, b"fitness_struggle", 5);
    frame.push(u8::from(enter && struggle));
    frame.extend((if enter { 2i32 } else { 0 }).to_be_bytes());
    if enter {
        for event in [b"EventFitness".as_slice(), b"EventUpdateFitness"] {
            stock::utf(&mut frame, event);
            stock::utf(&mut frame, b"");
        }
    }
    frame.extend((if enter { 0i32 } else { 2 }).to_be_bytes());
    frame
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Site {
    Window { xy: (i32, i32), slot: u8 },
    Wall { struggle: bool },
    Fence { run: bool, sprint: bool },
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Binding {
    Opening(DoorState),
    Wall,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Intent {
    site: Site,
    step: SillStep,
}
fn direction(from: (i32, i32), to: (i32, i32)) -> Option<u8> {
    match (to.0.checked_sub(from.0)?, to.1.checked_sub(from.1)?) {
        (0, -1) => Some(0),
        (-1, 0) => Some(2),
        (0, 1) => Some(4),
        (1, 0) => Some(6),
        _ => None,
    }
}
impl Intent {
    fn params(input: &mut Input<'_>, who: i16, from: (i32, i32), z: i32) -> Option<Self> {
        if input.xy()? != from {
            return None;
        }
        let to = input.xy()?;
        if input.byte()? != z as u8 || input.xy()? != to {
            return None;
        }
        let dir = direction(from, to)?;
        if input.byte()? != dir {
            return None;
        }
        input.player(who)?;
        if input.byte()? != 1 {
            return None;
        }
        let slot = u8::try_from(i16::from_be_bytes(input.read()?)).ok()?;
        let window = input.xy()?;
        // Same floor; canClimb + solid landing. No counter, broken
        // glass, rope or fall outcomes until their behavior is supported.
        if input.read::<2>()? != [z as u8, 9] {
            return None;
        }
        Some(Self {
            site: Site::Window { xy: window, slot },
            step: SillStep { from, to, z },
        })
    }
    // State.Param names and PZNetKahluaTableImpl tags. Order is not
    // significant. An unsuccessful climb cannot authorize any movement.
    fn edge(b: &mut Input<'_>, from: (i32, i32), z: i32, tall: bool) -> Option<Self> {
        let count = b.int()?;
        let range = if tall { 8..=9 } else { 15..=16 };
        if !range.contains(&count) {
            return None;
        }
        let mut fields = 0;
        let mut to = (0, 0);
        let mut dir = -1;
        let mut struggle = false;
        let mut run = false;
        let mut sprint = false;
        for _ in 0..count {
            if b.byte()? != 1 {
                return None;
            }
            let bit = match (b.text()?, b.byte()?) {
                (b"start_x", 0) if b.int()? == from.0 => 1,
                (b"start_y", 0) if b.int()? == from.1 => 2,
                (b"z", 0) if b.int()? == z => 4,
                (b"end_x", 0) => {
                    to.0 = b.int()?;
                    8
                }
                (b"end_y", 0) => {
                    to.1 = b.int()?;
                    16
                }
                (b"dir", 32) => {
                    dir = b.int()?;
                    32
                }
                (b"success", 5) if tall && b.byte()? == 1 => 64,
                (b"struggle", 5) if tall => {
                    struggle = match b.byte()? {
                        0 => false,
                        1 => true,
                        _ => return None,
                    };
                    128
                }
                (b"strain", 28) if tall && f32::from_be_bytes(b.read()?) == 0.0 => 256,
                (b"outcome", 1) if !tall && b.text()? == b"success" => 64,
                (b"solid_floor", 5) if !tall && b.byte()? == 1 => 128,
                (b"counter", 5) if !tall && b.byte()? == 0 => 256,
                (b"sheet_rope", 5) if !tall && b.byte()? == 0 => 512,
                (b"scratch", 5) if !tall && b.byte()? == 0 => 1024,
                (b"zombie_on_floor", 5) if !tall && b.byte()? == 0 => 2048,
                (b"collidable", 5) if !tall && b.byte()? == 0 => 4096,
                (key @ (b"run" | b"sprint"), 5) if !tall => {
                    let value = match b.byte()? {
                        0 => false,
                        1 => true,
                        _ => return None,
                    };
                    if key == b"run" {
                        run = value;
                        8192
                    } else {
                        sprint = value;
                        16384
                    }
                }
                (b"prev_state", 33) if !tall => {
                    b.text()?;
                    32768
                }
                _ => return None,
            };
            if fields & bit != 0 {
                return None;
            }
            fields |= bit;
        }
        let required = if tall { 255 } else { 32767 };
        if fields & required != required || dir != i32::from(direction(from, to)?) {
            return None;
        }
        Some(Self {
            step: SillStep { from, to, z },
            site: if tall {
                Site::Wall { struggle }
            } else {
                Site::Fence { run, sprint }
            },
        })
    }
    fn parse(frame: &[u8], who: i16, pos: Position) -> Option<Self> {
        let from = (i32::from(pos.x), i32::from(pos.y));
        let mut b = Input(frame);
        for c in [pos.x, pos.y] {
            if f32::from_be_bytes(b.read()?).floor() != f32::from(c) {
                return None;
            }
        }
        if pos.z.fract() != 0. || f32::from_be_bytes(b.read()?) != pos.z {
            return None;
        }
        b.player(who)?;
        let state = b.text()?;
        if b.byte()? != 0 {
            return None;
        }
        let intent = match state {
            WALL => Self::edge(&mut b, from, pos.z as i32, true)?,
            FENCE => Self::edge(&mut b, from, pos.z as i32, false)?,
            STATE => Self::window(&mut b, who, from, pos.z as i32)?,
            _ => return None,
        };
        // Consume, never dispatch, attached event names and values.
        let events = b.int()?;
        if !(0..=8).contains(&events) {
            return None;
        }
        for _ in 0..events {
            b.text()?;
            b.text()?;
        }
        (b.int()? == 0 && b.0.is_empty()).then_some(intent)
    }
    fn window(b: &mut Input<'_>, who: i16, from: (i32, i32), z: i32) -> Option<Self> {
        let count = b.int()?;
        if !(1..=5).contains(&count) {
            return None;
        }
        let mut fields = 0;
        let mut intent = None;
        for _ in 0..count {
            if b.byte()? != 1 {
                return None;
            }
            let bit = match (b.text()?, b.byte()?) {
                (b"params", 34) => {
                    intent = Some(Self::params(b, who, from, z)?);
                    1
                }
                (b"outcome", 1) if b.text()? == b"success" => 2,
                (b"prev_state", 33) => {
                    b.text()?;
                    4
                }
                (b"scratched", 5) if b.byte()? == 0 => 8,
                (b"zombie_on_floor", 5) if b.byte()? == 0 => 16,
                _ => return None,
            };
            if fields & bit != 0 {
                return None;
            }
            fields |= bit;
        }
        intent
    }
    fn resolve(self, doors: &doors::Doors, view: &Downloads) -> Option<Binding> {
        match self.site {
            Site::Wall { .. } | Site::Fence { .. } => doors
                .climbable_edge(self.step, view, matches!(self.site, Site::Wall { .. }))
                .then_some(Binding::Wall),
            Site::Window { xy, slot } => {
                let (state, step) = doors.sill(xy, slot, self.step.from, self.step.z, view)?;
                (step == self.step).then_some(Binding::Opening(state))
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Climb {
    intent: Intent,
    state: Binding,
    started: u64,
}
impl Climb {
    // A resolved state can change energy use only until it is consumed,
    // cancelled or expires. A tall wall is distinct from a low fence.
    pub(super) fn exertion_span(self) -> (u64, u64, bool) {
        let boosted = matches!(self.intent.site, Site::Window { .. } | Site::Fence { .. });
        (self.started, self.started.saturating_add(MAX_MS), boosted)
    }
    pub(super) fn touches(self, tiles: &[(i32, i32, i32)]) -> bool {
        let s = self.intent.step;
        [s.from, s.to]
            .iter()
            .any(|&(x, y)| tiles.contains(&(x, y, s.z)))
    }
    pub(super) fn uses(self, site: i32) -> bool {
        matches!(self.state,Binding::Opening(s) if s.key==site)
    }
    pub(super) fn begin(
        peer: &mut Peer,
        doors: &doors::Doors,
        body: &[u8],
        pos: Position,
        ms: u64,
    ) {
        let previous = peer.climb.take();
        let Some(id) = peer.active() else { return };
        let Some(intent) = Intent::parse(body, id.online(), pos) else {
            return;
        };
        let Some(state) = intent.resolve(doors, &peer.downloads) else {
            return;
        };
        if let Some(p) = previous
            && p.intent == intent
            && p.state == state
            && ms.saturating_sub(p.started) <= MAX_MS
        {
            peer.climb = Some(p);
            return;
        }
        peer.cancel_transfer(true);
        peer.climb = Some(Self {
            intent,
            state,
            started: ms,
        });
    }
    /// Rebuild only the supported state on a committed crossing. Never relay
    /// client-provided event names, prior state classes, or arbitrary tables.
    pub(super) fn observed(
        self,
        doors: &doors::Doors,
        viewer: &Downloads,
        ms: u64,
        who: i16,
        previous: Position,
        now: Position,
    ) -> Option<Vec<u8>> {
        let step = self.ready(doors, viewer, ms)?;
        let xy = |p: Position| (i32::from(p.x), i32::from(p.y));
        if step.from != xy(previous)
            || step.to != xy(now)
            || previous.z != step.z as f32
            || now.z != previous.z
        {
            return None;
        }
        fn text(b: &mut Vec<u8>, s: &[u8]) {
            b.extend((s.len() as u16).to_be_bytes());
            b.extend(s);
        }
        fn player(b: &mut Vec<u8>, who: i16) {
            b.extend(who.to_be_bytes());
            b.push(1);
        }
        fn tile(b: &mut Vec<u8>, (x, y): (i32, i32)) {
            b.extend(x.to_be_bytes());
            b.extend(y.to_be_bytes());
        }
        let mut b = crate::server::network_frame::PacketKind::State.start_packet();
        for value in previous.center() {
            b.extend(value.to_be_bytes());
        }
        player(&mut b, who);
        let (window, slot) = match self.intent.site {
            Site::Window { xy, slot } => (xy, slot),
            site @ (Site::Wall { .. } | Site::Fence { .. }) => {
                let tall = matches!(site, Site::Wall { .. });
                text(&mut b, if tall { WALL } else { FENCE });
                b.push(0);
                b.extend(if tall { 9i32 } else { 15 }.to_be_bytes());
                for (name, value) in [
                    ("start_x", step.from.0),
                    ("start_y", step.from.1),
                    ("z", step.z),
                    ("end_x", step.to.0),
                    ("end_y", step.to.1),
                    ("dir", i32::from(direction(step.from, step.to)?)),
                    ("strain", 0),
                ]
                .into_iter()
                .take(if tall { 7 } else { 6 })
                {
                    b.push(1);
                    text(&mut b, name.as_bytes());
                    b.push(match name {
                        "dir" => 32,
                        "strain" => 28,
                        _ => 0,
                    });
                    b.extend(value.to_be_bytes());
                }
                let mut flag = |name: &str, value: bool| {
                    b.push(1);
                    text(&mut b, name.as_bytes());
                    b.extend([5, value.into()]);
                };
                match site {
                    Site::Wall { struggle } => {
                        flag("success", true);
                        flag("struggle", struggle);
                    }
                    Site::Fence { run, sprint } => {
                        for name in [
                            "counter",
                            "scratch",
                            "sheet_rope",
                            "zombie_on_floor",
                            "collidable",
                        ] {
                            flag(name, false);
                        }
                        flag("solid_floor", true);
                        flag("run", run);
                        flag("sprint", sprint);
                        b.push(1);
                        text(&mut b, b"outcome");
                        b.push(1);
                        text(&mut b, b"success");
                    }
                    _ => unreachable!(),
                }
                b.extend(1i32.to_be_bytes());
                text(
                    &mut b,
                    if tall {
                        b"EventClimbWall"
                    } else {
                        b"EventClimbFence"
                    },
                );
                text(&mut b, b"");
                b.extend(0i32.to_be_bytes());
                return Some(b);
            }
        };
        text(&mut b, STATE);
        b.push(0);
        b.extend(4i32.to_be_bytes());
        b.push(1);
        text(&mut b, b"params");
        b.push(34);
        tile(&mut b, step.from);
        tile(&mut b, step.to);
        b.push(step.z as u8);
        tile(&mut b, step.to);
        b.push(direction(step.from, step.to)?);
        player(&mut b, who);
        b.extend([1, 0, slot]);
        tile(&mut b, window);
        b.extend([step.z as u8, 9]);
        b.push(1);
        text(&mut b, b"outcome");
        b.push(1);
        text(&mut b, b"success");
        for name in [b"scratched".as_slice(), b"zombie_on_floor"] {
            b.push(1);
            text(&mut b, name);
            b.extend([5, 0]);
        }
        b.extend(1i32.to_be_bytes());
        text(&mut b, b"EventClimbWindow");
        text(&mut b, b"");
        b.extend(0i32.to_be_bytes());
        Some(b)
    }
    pub(super) fn ready(self, doors: &doors::Doors, view: &Downloads, ms: u64) -> Option<SillStep> {
        let min = match self.intent.site {
            Site::Wall { struggle: true } => 1200,
            Site::Wall { .. } => 800,
            Site::Fence { run: true, .. } | Site::Fence { sprint: true, .. } => 240,
            Site::Window { .. } | Site::Fence { .. } => MIN_MS,
        };
        if !(min..=MAX_MS).contains(&ms.checked_sub(self.started)?)
            || self.intent.resolve(doors, view)? != self.state
        {
            return None;
        }
        Some(self.intent.step)
    }
}
