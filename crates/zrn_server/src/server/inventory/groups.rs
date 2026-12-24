//! CompressIdenticalItems for already validated singleton v251 records.
//! Only group by type where no saved indices refer to the original order.
//! Identity is the entire serialized value except for its four-byte ID.
use std::collections::HashMap;

// Charge the expanded size even if every record happens to be identical.
// An equip, removal or later field edit can split a run. The uncompressed
// packet 220 and a fully expanded profile must still fit their envelopes.
pub(in crate::server) const PROFILE_BYTES: usize = 1 << 16;
pub(super) const MIN_GROUP: usize = 8 + 8; // count, size, registry, class, ID, flags

const BLOCK_BYTES: usize = 1024;

fn buffer_size(required: usize) -> Option<usize> {
    required.checked_next_multiple_of(BLOCK_BYTES)
}

// The wire format charges the bytes actually used. Round only the
// allocation. Never increase the uncompressed projection budget.
fn ensure_capacity(out: &mut Vec<u8>, required: usize) -> Option<()> {
    if out.capacity() < required {
        let size = buffer_size(required)?;
        out.try_reserve_exact(size.checked_sub(out.len())?).ok()?;
    }
    Some(())
}

fn grow_group(out: &mut Vec<u8>, bytes: usize) -> Option<()> {
    let required = out.len().checked_add(bytes)?;
    if required > out.capacity() {
        let next = out.len().checked_add(BLOCK_BYTES)?;
        ensure_capacity(out, next.max(required))?;
    }
    Some(())
}

// Compare the sized record on both sides of its ID. This has the
// same identity as serializing with ID zero, without a write to the
// item or a second copy of a large document or nested inventory.
#[derive(Clone, Copy, PartialEq, Eq)]
struct CompareItem<'a> {
    header: &'a [u8],
    payload: &'a [u8],
}
fn compare_item(group: &[u8]) -> CompareItem<'_> {
    CompareItem { header: &group[4..11], payload: &group[15..] }
}
fn matching(first: CompareItem<'_>, other: &[u8]) -> bool {
    first == compare_item(other)
}

// A profile already has three kit records. Hand and worn indices refer to
// expanded positions, while the container prefix counts compressed groups.
// Preserve the caller's order and leave every equipped record a singleton.
pub(in crate::server) struct Projection {
    pub bytes: Vec<u8>,
    pub groups: u16,
    pub members: u16,
    pub hands: [u16; 2],
}
pub(in crate::server) fn profile<'a>(
    items: impl Iterator<Item = (i32, &'a [u8])>,
    hands: [Option<i32>; 2],
    bags: &[(&str, u16)],
    mut budget: usize,
) -> Option<Projection> {
    let mut out = Projection {
        bytes: Vec::new(),
        groups: 3,
        members: 3,
        hands: [u16::MAX; 2],
    };
    // Even in a single run, each extra member contributes its ID.
    // Reject an impossible expanded profile before reserving space.
    let minimum = items.size_hint().0;
    if minimum > budget / MIN_GROUP {
        return None;
    }
    ensure_capacity(&mut out.bytes, minimum.checked_mul(4)?)?;
    let mut run: Option<(CompareItem<'_>, usize, u32)> = None;
    for (id, group) in items {
        budget = budget.checked_sub(group.len())?;
        if group.len() < MIN_GROUP
            || group[..4] != 1u32.to_be_bytes()
            || group[4..8] != ((group.len() - 8) as u32).to_be_bytes()
            || group[11..15] != id.to_be_bytes()
        {
            return None;
        }
        let index = out.members;
        out.members = out.members.checked_add(1)?;
        let mut equipped = bags.iter().any(|&(_, at)| at == index);
        for (slot, held) in hands.iter().enumerate() {
            if *held == Some(id) {
                out.hands[slot] = index;
                equipped = true;
            }
        }
        if !equipped
            && let Some((first, at, count)) = run.as_mut()
            && matching(*first, group)
        {
            *count += 1;
            out.bytes[*at..*at + 4].copy_from_slice(&count.to_be_bytes());
            grow_group(&mut out.bytes, 4)?;
            out.bytes.extend_from_slice(&group[11..15]);
            continue;
        }
        run = (!equipped).then_some((compare_item(group), out.bytes.len(), 1));
        grow_group(&mut out.bytes, group.len())?;
        out.bytes.extend_from_slice(group);
        out.groups = out.groups.checked_add(1)?;
    }
    for (slot, held) in hands.iter().enumerate() {
        if held.is_some() && out.hands[slot] == u16::MAX {
            return None;
        }
    }
    Some(out)
}

// Keep the source bytes borrowed only for this call. The per-thread
// workspace holds registry IDs and row numbers, never a saved item or
// a reference into a peer's inventory.
#[derive(Default)]
struct SaveWorkspace {
    slots: HashMap<u16, usize>,
    lists: Vec<Vec<usize>>,
}
std::thread_local! {
    static SAVE_WORKSPACE: std::cell::RefCell<Option<SaveWorkspace>> =
        const { std::cell::RefCell::new(None) };
}
impl SaveWorkspace {
    fn acquire() -> Self {
        SAVE_WORKSPACE.with(|slot| slot.take()).unwrap_or_default()
    }
    fn item_list(&mut self, registry: u16) -> &mut Vec<usize> {
        let next = self.slots.len();
        let index = *self.slots.entry(registry).or_insert(next);
        if index == self.lists.len() {
            self.lists.push(Vec::new());
        }
        &mut self.lists[index]
    }
    fn recycle(mut self) {
        // Larger sites can still serialize, but cannot pin unbounded
        // scratch capacity after a player leaves the area.
        let limit = PROFILE_BYTES / MIN_GROUP;
        if self.lists.len() > limit || self.lists.iter().map(Vec::capacity).sum::<usize>() > limit * 2 {
            return;
        }
        for bucket in self.lists.iter_mut().take(self.slots.len()) {
            bucket.clear();
        }
        self.slots.clear();
        SAVE_WORKSPACE.with(|slot| *slot.borrow_mut() = Some(self));
    }
}

// Parse the entire compressed span before exposing even the first ID.
// Consumers decide which bodies can be expanded. Unknown bodies still
// occupy their original slots, including the IDs stored after the record.
pub(super) struct SavedRun<'a> {
    pub(super) body: &'a [u8],
    first: i32,
    extra: &'a [[u8; 4]],
}
impl SavedRun<'_> {
    pub(super) fn count(&self) -> usize { 1 + self.extra.len() }
    pub(super) fn ids(&self) -> impl Iterator<Item = i32> + '_ {
        std::iter::once(self.first).chain(self.extra.iter().copied().map(i32::from_be_bytes))
    }
    pub(super) fn expanded_bytes(&self) -> Option<usize> {
        let size = self.count().checked_mul(self.body.len().checked_add(8)?)?;
        (size <= 64 << 20).then_some(size)
    }
}
// Frame one v251 body without asking a subclass decoder to find
// its end. Even an unknown type leaves the next record aligned.
pub(super) fn read_sized<'a>(cursor: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (length, input) = cursor.split_first_chunk::<4>()?;
    let size = usize::try_from(i32::from_be_bytes(*length)).ok()?;
    if size < MIN_GROUP - 8 { return None; }
    let (body, rest) = input.split_at_checked(size)?;
    *cursor = rest;
    Some(body)
}

pub(super) fn write_sized(out: &mut Vec<u8>, body: &[u8]) {
    let length = i32::try_from(body.len()).expect("bounded v251 item");
    out.extend(length.to_be_bytes());
    out.extend_from_slice(body);
}

pub(super) fn read_run<'a>(cursor: &mut &'a [u8], limit: usize) -> Option<SavedRun<'a>> {
    let (header, mut rest) = cursor.split_first_chunk::<4>()?;
    let count = u32::from_be_bytes(*header) as usize;
    if !(1..=limit).contains(&count) { return None; }
    let body = read_sized(&mut rest)?;
    let (ids, rest) = rest.split_at_checked((count - 1).checked_mul(4)?)?;
    let first = i32::from_be_bytes(body[3..7].try_into().ok()?);
    let extra = ids.as_chunks::<4>().0;
    *cursor = rest;
    Some(SavedRun { body, first, extra })
}

fn save_one(out: &mut Vec<u8>, group: Option<&[u8]>) {
    if let Some(group) = group {
        out.extend(1u16.to_be_bytes());
        out.extend(1u32.to_be_bytes());
        write_sized(out, &group[8..]);
    } else {
        out.extend(0u16.to_be_bytes());
    }
}

pub(super) fn encode<'a>(out: &mut Vec<u8>, items: impl IntoIterator<Item = &'a [u8]>) {
    let mut iter = items.into_iter();
    let Some(first) = iter.next() else { return save_one(out, None) };
    let Some(second) = iter.next() else { return save_one(out, Some(first)) };
    let items: Vec<_> = [first, second].into_iter().chain(iter).collect();
    let mut work = SaveWorkspace::acquire();
    for (index, group) in items.iter().enumerate() {
        let registry = u16::from_be_bytes([group[8], group[9]]);
        work.item_list(registry).push(index);
    }
    let count_at = out.len();
    out.extend([0; 2]);
    let mut count = 0u16;
    for bucket in work.lists.iter().take(work.slots.len()) {
        let mut rest = bucket.as_slice();
        while let Some((&start, tail)) = rest.split_first() {
            let first = items[start];
            let reference = compare_item(first);
            let identical = tail.iter().take_while(|&&i| matching(reference, items[i])).count();
            out.extend(((1 + identical) as u32).to_be_bytes());
            write_sized(out, &first[8..]);
            for &i in &tail[..identical] {
                out.extend(&items[i][11..15]);
            }
            count += 1;
            rest = &tail[identical..];
        }
    }
    out[count_at..count_at + 2].copy_from_slice(&count.to_be_bytes());
    work.recycle();
}
