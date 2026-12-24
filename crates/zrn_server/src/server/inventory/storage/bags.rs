//! Carried container trees. A child location names a physical parent, never
//! a player as well. Only the root changes location on a trade or deposit.
use super::*;

// Furniture addresses occupy at most 45 bits. No overlap with holders or zero.
pub(super) const PARENT: i64 = 1 << 48;
pub(super) const DEPTH: usize = 16;
const MAX_BODY: usize = 16384;
// Reserve a physical record for every descendant, including inner bags.
// Depth remains separately bounded for the recursive class loader.
pub(super) const MAX_TREE: usize = MAX_BODY / groups::MIN_GROUP;
// Also bound expansion of repeated large records. This is the former
// worst-case allocation for one fully decoded tree, including prefixes.
const TREE_BYTES: usize = 128 * (MAX_BODY + 8);

#[derive(Clone)]
pub(super) struct Bag {
    // Singleton group prefix through the type string, before explored.
    pub(super) start: usize,
    // Checked for an ancestor collision only. The carried item's own ID,
    // never this separately saved ItemContainer ID, names a destination.
    container_id: i32,
    capacity: u32,
    // Nominal thousandths or the exact retained load when an organized
    // character filled the bag above nominal capacity. Never serialized
    // as a larger ItemContainer.capacity in a client save.
    limit: u32,
    size: u32,
    reduction: u8,
    acceptance: definitions::Acceptance,
    children: BTreeSet<i32>,
    // A newly filled inventory is explored, but no one has looted it.
    pristine: bool,
    preserve_flags: bool,
}
impl Bag {
    pub(super) fn contents(&self) -> impl Iterator<Item = i32> + '_ {
        self.children.iter().copied()
    }
    pub(super) fn pace_load(&self, items: &BTreeMap<i32, Stored>, organizing: i8) -> Option<f32> {
        let mass = self.children.iter().map(|id| Some(items.get(id)?.weight()))
            .collect::<Option<Vec<_>>>()?;
        let weight = self.check(mass.into_iter())?;
        let capacity = capacity::adjusted(self.capacity as u16, organizing);
        (capacity > 0).then(|| weight as f32 / capacity as f32)
    }
    pub(super) fn keyring_contents(&self) -> impl Iterator<Item = i32> + '_ {
        self.children
            .iter()
            .copied()
            .filter(|_| self.acceptance == definitions::Acceptance::KeyRing)
    }
    fn check(&self, items: impl Iterator<Item = u64>) -> Option<u32> {
        let mut weight = 0;
        for w in items {
            if self.size != 0 && w > self.size.into() {
                return None;
            }
            weight += w;
        }
        (weight <= u64::from(self.limit) && self.children.len() <= BAG_SLOTS)
            .then_some(weight as u32)
    }
}
fn byte(input: &mut &[u8]) -> Option<u8> {
    let (&v, b) = input.split_first()?;
    *input = b;
    Some(v)
}
fn short(input: &mut &[u8]) -> Option<u16> {
    Some(u16::from_be_bytes([byte(input)?, byte(input)?]))
}

// Decode in isolation. An unsupported member makes the entire original bag
// opaque. Never register a prefix of the inner inventory in the world index.
pub(super) fn decode(
    defs: &Definitions,
    id: i32,
    data: &[u8],
) -> Option<(Stored, BTreeMap<i32, Stored>)> {
    let mut nested = BTreeMap::new();
    let mut ids = BTreeSet::from([id]);
    let mut remaining = TREE_BYTES.checked_sub(data.len() + 8)?;
    let root = read_bag(defs, id, data, 1, &mut ids, &mut nested, &mut remaining)?;
    Some((root, nested))
}
fn read_bag(
    defs: &Definitions,
    id: i32,
    data: &[u8],
    depth: usize,
    ids: &mut BTreeSet<i32>,
    nested: &mut BTreeMap<i32, Stored>,
    remaining: &mut usize,
) -> Option<Stored> {
    if depth > DEPTH || data.len() > MAX_BODY {
        return None;
    }
    let state = defs.describe(data)?;
    let spec = state.definition.bag?;
    if spec.restricted || state.base_end > 512 {
        return None;
    }
    let mut b = data.get(state.base_end..)?;
    let container_id = stock::int(&mut b)? as i32;
    let reduction = stock::int(&mut b)?;
    if reduction > 100 || stock::text(&mut b, 256)? != state.definition.name.as_bytes() {
        return None;
    }
    let start = 8 + data.len() - b.len();
    if byte(&mut b)? > 1 {
        return None;
    }
    let count = usize::from(short(&mut b)?);
    if count > BAG_SLOTS {
        return None;
    }
    let mut children = BTreeSet::new();
    for _ in 0..count {
        let limit = (BAG_SLOTS - children.len()).min(MAX_TREE.checked_sub(ids.len())?);
        let run = groups::read_run(&mut b, limit)?;
        let n = run.count();
        let body = run.body;
        *remaining = remaining.checked_sub(run.expanded_bytes()?)?;
        if !defs.accepts(spec.acceptance, body) {
            return None;
        }
        let kind = materials::material(body).or_else(|| defs.kind(body));
        for child in run.ids() {
            if !materials::source_id(child) || !ids.insert(child) || ids.len() > MAX_TREE {
                return None;
            }
            let item = if let Some(kind) = kind {
                materials::stored(child, kind, body)
            } else {
                let item = read_bag(defs, child, body, depth + 1, ids, nested, remaining)?;
                if n != 1 && !item.bag.as_ref()?.children.is_empty() {
                    return None;
                }
                item
            };
            children.insert(child);
            nested.insert(child, item);
        }
    }
    if byte(&mut b)? > 1 {
        return None;
    }
    let capacity = stock::int(&mut b)?;
    if capacity == 0 || capacity > spec.capacity.min(50) || !b.is_empty() {
        return None;
    }
    let bag = Bag {
        start,
        container_id,
        capacity,
        limit: capacity * 1000,
        size: spec.size,
        reduction: reduction as u8,
        acceptance: spec.acceptance,
        children,
        pristine: false,
        preserve_flags: false,
    };
    let contents = bag.check(bag.children.iter().map(|key| nested[key].weight()))?;
    let kind = definitions::ORDINARY + state.weight as i32;
    let mut stored = materials::stored(id, kind, data);
    stored.token = Issued::Bag(id, kind, contents, bag.reduction);
    stored.bag = Some(bag);
    Some(stored)
}

pub(super) fn marker(id: i32) -> Control {
    Control(26, id, 0)
}

fn excess(id: i32) -> Control {
    Control(85, id, 0)
}

fn capacity_changes<'a>(
    storage: &'a Storage,
    changed: &'a BTreeMap<i32, Stored>,
) -> impl Iterator<Item = (Control, i64)> + 'a {
    changed.iter().filter_map(|(&id, record)| {
        let bag = record.bag.as_ref()?;
        let prior = storage.materials.get(&id)?.bag.as_ref()?;
        (bag.limit != prior.limit).then(|| {
            (
                excess(id),
                i64::from(bag.limit.saturating_sub(bag.capacity * 1000)),
            )
        })
    })
}

impl Stored {
    pub(super) fn bag_table(&self, picker: &loot::Picker, defs: &Definitions) -> Option<u16> {
        self.bag.as_ref()?;
        let registry = u16::from_be_bytes(self.group.get(8..10)?.try_into().ok()?);
        picker.fills_bag(defs, registry).then_some(registry)
    }
    pub(super) fn original_bag(
        &self,
        w: &WorldHost<'_>,
        registry: u16,
    ) -> Option<loot::OriginalBag> {
        let id = self.control.1;
        let bag = self.bag.as_ref()?;
        let (occupied, limit) = w.storage.fill(id)?;
        let mut maps = 0;
        let mut remaining_tree = MAX_TREE - 1;
        let mut pending: Vec<_> = bag.contents().collect();
        while let Some(child) = pending.pop() {
            remaining_tree = remaining_tree.checked_sub(1)?;
            let item = w.storage.materials.get(&child)?;
            if let Some(inner) = &item.bag {
                pending.extend(inner.contents());
            } else if bag.children.contains(&child)
                && w.pack
                    .items
                    .describe(&item.group[8..])
                    .is_some_and(|s| s.definition.family == "map")
            {
                maps += 1;
            }
        }
        Some(loot::OriginalBag {
            id,
            registry,
            slots: BAG_SLOTS.checked_sub(bag.children.len())?,
            room: limit.checked_sub(occupied)?,
            maps,
            max_size: if bag.size == 0 {
                u64::MAX
            } else {
                bag.size.into()
            },
            acceptance: bag.acceptance,
            remaining_tree,
        })
    }
}

// Creation order is parent first. The receipt covers the entire allocation
// range, but the site projection exposes only the roots of this forest.
pub(super) fn prepare_loot_bags(
    defs: &Definitions,
    items: &mut BTreeMap<i32, Stored>,
    parents: &BTreeMap<i32, i32>,
    site: &BoxSite,
    materials: &BTreeMap<i32, Stored>,
    edits: &mut Vec<(Control, i64)>,
) -> Option<BTreeMap<i32, Stored>> {
    let mut changed = BTreeMap::new();
    let mut originals = BTreeSet::new();
    for (&id, item) in items.iter() {
        let location = if let Some(&parent) = parents.get(&id) {
            let key = if items.contains_key(&parent) {
                Control(32, id, 0)
            } else {
                if originals.insert(parent) {
                    let mut old = site.items.get(&parent)?.clone();
                    let bag = old.bag.as_mut()?;
                    bag.pristine = true;
                    bag.preserve_flags = true;
                    changed.insert(parent, old);
                    edits.push((marker(parent), 2));
                }
                Control(72, id, 0)
            };
            let record: &mut Stored = changed.get_mut(&parent)?;
            let bag = record.bag.as_mut()?;
            if !defs.accepts(bag.acceptance, &item.group[8..]) || !bag.children.insert(id) {
                return None;
            }
            edits.push((key, i64::from(parent)));
            PARENT + i64::from(parent)
        } else {
            site.location()
        };
        edits.push((item.control, -location));
        if item.bag.is_some() {
            let mut record = item.clone();
            record.bag.as_mut()?.pristine = true;
            changed.insert(id, record);
            edits.push((marker(id), 2));
        }
    }
    let mut roots = BTreeMap::new();
    for (&id, item) in items.iter() {
        if parents.contains_key(&id) {
            continue;
        }
        if item.bag.is_some() {
            compose(id, items, &mut changed, &mut BTreeSet::new(), 1)?;
        }
        roots.insert(id, changed.get(&id).unwrap_or(item).clone());
    }
    if roots.len() + parents.len() != items.len() {
        return None;
    }
    for parent in &originals {
        compose_from(
            *parent,
            &|id| items.get(id).or_else(|| materials.get(id)),
            &mut changed,
            &mut BTreeSet::new(),
            1,
        )?;
    }
    for (&id, old) in &site.items {
        let record = if originals.contains(&id) {
            changed.remove(&id)?
        } else {
            old.clone()
        };
        if roots.insert(id, record).is_some() {
            return None;
        }
    }
    items.extend(changed);
    Some(roots)
}

// Re-encode bottom up from validated child locations. The same routine runs
// during planning and recovery. Retain original bytes of untouched nodes.
fn compose(
    id: i32,
    base: &BTreeMap<i32, Stored>,
    changed: &mut BTreeMap<i32, Stored>,
    seen: &mut BTreeSet<i32>,
    depth: usize,
) -> Option<()> {
    compose_from(id, &|key| base.get(key), changed, seen, depth)
}
fn compose_from<'a>(
    id: i32,
    base: &impl Fn(&i32) -> Option<&'a Stored>,
    changed: &mut BTreeMap<i32, Stored>,
    seen: &mut BTreeSet<i32>,
    depth: usize,
) -> Option<()> {
    if !seen.insert(id) || seen.len() > MAX_TREE {
        return None;
    }
    let mut item = changed.remove(&id);
    // A field-only edit already has its final body; there are no location
    // changes beneath it. Splice the new record into its ancestors only.
    let prior = base(&id)?;
    if item.as_ref().is_some_and(|v| v.group != prior.group) {
        changed.insert(id, item?);
        return Some(());
    }
    let current = item.as_ref().unwrap_or(prior);
    let Some(bag) = current.bag.as_ref() else {
        return Some(());
    };
    if depth > DEPTH {
        return None;
    }
    for &child in &bag.children {
        compose_from(child, base, changed, seen, depth + 1)?;
    }
    let Some(mut record) = item.take() else {
        return Some(());
    };
    let bag = record.bag.as_ref()?;
    let children = bag
        .children
        .iter()
        .map(|k| changed.get(k).or_else(|| base(k)))
        .collect::<Option<Vec<_>>>()?;
    let weight = bag.check(children.iter().map(|item| item.weight()))?;
    let group = &mut record.group;
    let (explored, looted) = if bag.pristine && bag.preserve_flags {
        (group[bag.start], group[group.len() - 5])
    } else {
        (1, u8::from(!bag.pristine))
    };
    group.truncate(bag.start);
    group.push(explored);
    groups::encode(group, children.into_iter().map(|s| s.group.as_slice()));
    group.push(looted);
    group.extend(bag.capacity.to_be_bytes());
    let len = group.len() - 8;
    if len > MAX_BODY {
        return None;
    }
    group[4..8].copy_from_slice(&(len as u32).to_be_bytes());
    record.token = Issued::Bag(id, record.control.2, weight, bag.reduction);
    // Never retain unspent trait capacity after committing the transfer.
    let retained = weight.max(bag.capacity * 1000);
    record.bag.as_mut()?.limit = retained;
    changed.insert(id, record);
    if depth == 1 && seen.len() > 128 {
        seen.iter().try_fold(TREE_BYTES, |remaining, key| {
            let entry = changed.get(key).or_else(|| base(key))?;
            remaining.checked_sub(entry.group.len())
        })?;
    }
    Some(())
}

impl Storage {
    // Reparent the direct contents of an issued bag. The source record
    // survives as an empty retired bag so any immutable original members
    // can be reconciled from their new explicit locations on restart.
    pub(super) fn switch_bag(
        &self,
        source: &Stored,
        mut target: Stored,
        edits: &mut Vec<(Control, i64)>,
    ) -> Option<BTreeMap<i32, Stored>> {
        let (old, new) = (source.control.1, target.control.1);
        let mut retired = source.clone();
        let before = retired.bag.as_mut()?;
        let after = target.bag.as_mut()?;
        if before.capacity != after.capacity
            || before.reduction != after.reduction
            || before.acceptance != after.acceptance
            || before.size != after.size
            || !after.children.is_empty()
        {
            return None;
        }
        before.pristine = false;
        after.children = std::mem::take(&mut before.children);
        after.limit = before.limit;
        let retained = before.limit.checked_sub(before.capacity * 1000)?;
        if retained != 0 {
            edits.extend([(excess(old), 0), (excess(new), i64::from(retained))]);
        }
        for &child in &after.children {
            let item = self.materials.get(&child)?;
            if self.parents.get(&child) != Some(&old) || item.control.0 != 23 {
                return None;
            }
            edits.push((item.control, -PARENT - i64::from(new)));
        }
        edits.extend([(marker(old), 1), (marker(new), 1)]);
        let mut records = BTreeMap::from([(old, retired), (new, target.clone())]);
        compose(old, &self.materials, &mut records, &mut BTreeSet::new(), 1)?;
        compose_from(
            new,
            &|k| {
                if *k == new {
                    Some(&target)
                } else {
                    self.materials.get(k)
                }
            },
            &mut records,
            &mut BTreeSet::new(),
            1,
        )?;
        Some(records)
    }

    pub(super) fn repack_clocks(
        &self,
        root: i32,
        changed: &mut BTreeMap<i32, Stored>,
    ) -> Option<()> {
        let timed = changed.keys().copied().collect::<Vec<_>>();
        for id in timed {
            let mut cursor = id;
            for _ in 0..DEPTH {
                let parent = *self.parents.get(&cursor)?;
                if !changed.contains_key(&parent) {
                    let original = self.materials.get(&parent)?;
                    original.bag.as_ref()?;
                    changed.insert(parent, original.clone());
                }
                cursor = parent;
                if cursor == root { break; }
            }
            if cursor != root { return None; }
        }
        compose(root, &self.materials, changed, &mut BTreeSet::new(), 1)?;
        if capacity_changes(self, changed).next().is_some() { return None; }
        // Alarm and drying clock changes can split a compressed run
        // without changing its total weight or physical identity.
        let original = self.materials.get(&root)?;
        (changed.get(&root)?.token == original.token).then_some(())
    }

    pub(super) fn edit_path(
        &self,
        mut item: Stored,
        edits: &mut Vec<(Control, i64)>,
    ) -> Option<(i32, BTreeMap<i32, Stored>)> {
        let mut id = item.control.1;
        if let Some(bag) = item.bag.as_mut() {
            let old = self.materials.get(&id)?.group.len();
            bag.start = (bag.start + item.group.len()).checked_sub(old)?;
        }
        let mut records = BTreeMap::from([(id, item)]);
        while let Some(&parent) = self.parents.get(&id) {
            let mut record = self.materials.get(&parent)?.clone();
            record.bag.as_mut()?.pristine = false;
            if records.insert(parent, record).is_some() {
                return None;
            }
            edits.push((marker(parent), 1));
            id = parent;
        }
        compose(id, &self.materials, &mut records, &mut BTreeSet::new(), 1)?;
        edits.extend(capacity_changes(self, &records));
        Some((id, records))
    }
    pub(super) fn fill(&self, id: i32) -> Option<(u64, u64)> {
        let item = self.materials.get(&id)?;
        let Issued::Bag(_, _, weight, _) = item.token else {
            return None;
        };
        Some((
            u64::from(weight),
            u64::from(item.bag.as_ref()?.capacity) * 1000,
        ))
    }
    pub(super) fn restore_bags(
        &mut self,
        defs: &Definitions,
        c: &Controls,
        interiors: &spoilage::Interiors,
    ) -> io::Result<()> {
        let mut changed = BTreeMap::new();
        let old_bags: BTreeSet<_> = c
            .entries()
            .filter_map(|(key, parent)| (key.0 == 72).then_some(parent as i32))
            .collect();
        for (Control(k, id, slot), v) in c.entries() {
            if k != 26 {
                continue;
            }
            let item = self
                .materials
                .get(&id)
                .filter(|m| m.bag.is_some())
                .ok_or_else(invalid)?;
            if slot != 0 || !matches!(v, 1 | 2) {
                return Err(invalid());
            }
            let mut record = item.clone();
            if v == 2 {
                if c.revision(marker(id)) != 1
                    || !old_bags.contains(&id)
                        && !(factory::FIRST_CREATED..factory::END_CREATED).contains(&id)
                {
                    return Err(invalid());
                }
                let bag = record.bag.as_mut().ok_or_else(invalid)?;
                bag.pristine = true;
                bag.preserve_flags = old_bags.contains(&id);
            } else if old_bags.contains(&id)
                && (c.revision(marker(id)) < 2
                    || c.get(item.control).is_none() && !interiors.implicit.contains_key(&id))
            {
                // Before withdrawal the only subsequent changes possible
                // inside a human inventory are authenticated food expiries.
                return Err(invalid());
            }
            changed.insert(id, record);
        }
        for (key @ Control(k, id, slot), value) in c.entries() {
            if k != 85 {
                continue;
            }
            let bag = changed
                .get_mut(&id)
                .and_then(|m| m.bag.as_mut())
                .ok_or_else(invalid)?;
            let n = u32::try_from(value).map_err(|_| invalid())?;
            if slot != 0
                || bag.pristine
                || c.revision(key) > c.revision(marker(id))
                || n == 0 && c.revision(key) < 2
            {
                return Err(invalid());
            }
            bag.limit = (bag.capacity * 1000).checked_add(n).ok_or_else(invalid)?;
            if bag.limit > capacity::adjusted(bag.capacity as u16, 1) {
                return Err(invalid());
            }
        }
        // An original child with an explicit location is no longer implicit.
        for (&id, item) in &self.materials {
            let Some(bag) = &item.bag else {
                continue;
            };
            for &child in &bag.children {
                if c.get(self.materials[&child].control).is_some() {
                    if c.get(marker(id)) == Some(2) {
                        return Err(invalid());
                    }
                    changed
                        .get_mut(&id)
                        .and_then(|m| m.bag.as_mut())
                        .ok_or_else(invalid)?
                        .children
                        .remove(&child);
                } else if self.parents.insert(child, id).is_some() {
                    return Err(invalid());
                }
            }
        }
        for (Control(k, id, _), v) in c.entries() {
            if matches!(k, 32 | 72) {
                let parent = i32::try_from(v).map_err(|_| invalid())?;
                let child = self.materials.get(&id).ok_or_else(invalid)?;
                if c.get(marker(parent)) == Some(2)
                    && (c.revision(child.control) != 1 || c.get(child.control) != Some(-PARENT - v))
                {
                    return Err(invalid());
                }
                continue;
            }
            if k != 23 || v > -PARENT {
                continue;
            }
            let parent = v
                .checked_neg()
                .and_then(|a| i32::try_from(a - PARENT).ok())
                .ok_or_else(invalid)?;
            let bag = changed
                .get_mut(&parent)
                .and_then(|m| m.bag.as_mut())
                .ok_or_else(invalid)?;
            let parent_key = if bag.preserve_flags { 72 } else { 32 };
            if bag.pristine && c.get(Control(parent_key, id, 0)) != Some(i64::from(parent))
                || !defs.accepts(bag.acceptance, &self.materials[&id].group[8..])
                || !bag.children.insert(id)
                || self.parents.insert(id, parent).is_some()
            {
                return Err(invalid());
            }
        }
        // A parked bed or a floor can contain an initially implicit root
        // whose direct children moved while the root stayed in place.
        let implicit: BTreeSet<_> = self
            .compartments
            .values()
            .filter_map(|key| self.site(*key))
            .flat_map(|site| site.items.keys().copied())
            .chain(self.ground.original_bags())
            .chain(old_bags)
            .chain(interiors.implicit.keys().copied())
            .collect();
        let mut roots = BTreeSet::new();
        for &id in changed.keys() {
            let mut root = id;
            for _ in 0..DEPTH {
                let Some(&next) = self.parents.get(&root) else {
                    break;
                };
                if !changed.contains_key(&next) {
                    return Err(invalid());
                }
                root = next;
            }
            if self.parents.contains_key(&root)
                || c.get(self.materials[&root].control).is_none() && !implicit.contains(&root)
            {
                return Err(invalid());
            }
            roots.insert(root);
        }
        for root in roots {
            compose(root, &self.materials, &mut changed, &mut BTreeSet::new(), 1)
                .ok_or_else(invalid)?;
        }
        for (&id, record) in &changed {
            let bag = record.bag.as_ref().ok_or_else(invalid)?;
            if i64::from(bag.limit - bag.capacity * 1000) != c.get(excess(id)).unwrap_or(0) {
                return Err(invalid());
            }
        }
        self.materials.extend(changed);
        for &key in self.corpses.values() {
            let site = &mut self.sites[usize::from(key - FIRST)];
            let mut filled = false;
            for (&id, item) in &mut site.items {
                if item.bag.is_some() && c.get(marker(id)) == Some(2) {
                    *item = self.materials.get(&id).ok_or_else(invalid)?.clone();
                    filled = true;
                }
            }
            if filled && (!site.rolled || !site.fits(0)) {
                return Err(invalid());
            }
        }
        Ok(())
    }
    pub(in crate::server::inventory) fn snapshot_item<'a>(
        &self,
        defs: &'a Definitions,
        data: &[u8],
        parent: Option<i32>,
        out: &mut Vec<OwnedItem<'a>>,
    ) -> Option<()> {
        let id = i32::from_be_bytes(data.get(3..7)?.try_into().ok()?);
        let registry = u16::from_be_bytes(data.get(..2)?.try_into().ok()?);
        let item = self
            .materials
            .get(&id)
            .filter(|i| i.group.get(8..) == Some(data));
        let bag = item.and_then(|v| v.bag.as_ref());
        let detail = if let (
            Some(bag),
            Some(Stored {
                token: Issued::Bag(_, _, weight, _),
                ..
            }),
        ) = (bag, item)
        {
            Some(BagView {
                capacity: bag.capacity,
                reduction: bag.reduction,
                contents: *weight,
                size: bag.size,
                explored: *data.get(bag.start.checked_sub(8)?)? != 0,
                looted: *data.get(data.len().checked_sub(5)?)? != 0,
            })
        } else {
            None
        };
        out.push(OwnedItem {
            id,
            registry,
            visual: definitions::Visual::read(data),
            state: defs.describe(data),
            parent,
            bag: detail,
        });
        if let Some(bag) = bag {
            for &child in &bag.children {
                self.snapshot_item(
                    defs,
                    self.materials.get(&child)?.group.get(8..)?,
                    Some(id),
                    out,
                )?;
            }
        }
        Some(())
    }
}

#[derive(Default)]
pub(super) struct Plan {
    changed: BTreeMap<i32, Stored>,
    roots: BTreeSet<i32>,
    world: BTreeMap<i32, Tile>,
    vehicles: BTreeMap<i32, u16>,
    parents: BTreeMap<i32, Option<i32>>,
    removed: BTreeMap<i32, Vec<i32>>,
    added: BTreeMap<i32, Vec<i32>>,
}
impl Plan {
    // Replace or retire a descendant in one operation. The new identity
    // lives only in this plan until the same commit as the ancestor marks.
    pub(super) fn expire(
        w: &WorldHost<'_>,
        root: i32,
        parent: i32,
        old: i32,
        replacement: Option<&(i32, Stored)>,
        edits: &mut Vec<(Control, i64)>,
    ) -> Option<(Self, Stored)> {
        let s = &w.storage;
        let mut plan = Self::default();
        let mut id = parent;
        loop {
            let mut item = s.materials.get(&id)?.clone();
            item.bag.as_mut()?.pristine = false;
            if plan.changed.insert(id, item).is_some() || plan.changed.len() > DEPTH {
                return None;
            }
            edits.push((marker(id), 1));
            if id == root {
                break;
            }
            id = *s.parents.get(&id)?;
        }
        plan.take(s, parent, old)?;
        if let Some((_, new)) = replacement {
            plan.put(&w.pack.items, parent, new)?;
        }
        let read = |k: &i32| match replacement {
            Some((id, new)) if k == id => Some(new),
            _ => s.materials.get(k),
        };
        compose_from(root, &read, &mut plan.changed, &mut BTreeSet::new(), 1)?;
        edits.extend(capacity_changes(s, &plan.changed));
        let image = plan.changed.get(&root)?.clone();
        if let Some((id, new)) = replacement {
            plan.changed.insert(*id, new.clone());
        }
        Some((plan, image))
    }
    // A vehicle bag address identifies the first level only. If a deeper
    // bag changed, reissue that direct child with its replacement subtree.
    pub(super) fn expire_cargo(
        &mut self,
        storage: &Storage,
        key: u16,
        root: i32,
        mut parent: i32,
    ) -> Option<()> {
        let slot = storage.site(key)?;
        slot.vehicle.as_ref()?;
        slot.items.get(&root)?.bag.as_ref()?;
        self.vehicles.insert(root, key);
        if parent == root {
            return Some(());
        }
        for _ in 0..DEPTH {
            let &ancestor = storage.parents.get(&parent)?;
            if ancestor == root {
                self.changed.get(&parent)?.bag.as_ref()?;
                self.removed = BTreeMap::from([(root, vec![parent])]);
                self.added = self.removed.clone();
                return Some(());
            }
            parent = ancestor;
        }
        None
    }
    // A complete bag can cross the boundary without moving any individual
    // child. Stage only changed paths and preserve generated pristine markers.
    pub(super) fn temperature(
        &mut self,
        w: &WorldHost<'_>,
        root: i32,
        item: &mut Stored,
        prior: Option<&cold::Unit>,
        edits: &mut BTreeMap<Control, i64>,
        q: &mut transfer::Quote,
    ) -> Option<()> {
        if item.bag.is_none() {
            if cold::transition(w, item, prior, edits, q)?
                && self.changed.insert(root, item.clone()).is_some()
            {
                return None;
            }
            return Some(());
        }
        let base = &w.storage.materials;
        let mut pending = vec![root];
        let mut seen = BTreeSet::new();
        let mut images = BTreeMap::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) || seen.len() > MAX_TREE || self.changed.contains_key(&id) {
                return None;
            }
            let mut child = base.get(&id)?.clone();
            if let Some(bag) = &child.bag {
                for member in bag.contents() {
                    if w.storage.parents.get(&member) != Some(&id) {
                        return None;
                    }
                    pending.push(member);
                }
                continue;
            }
            if !cold::transition(w, &mut child, prior, edits, q)? {
                continue;
            }
            images.insert(id, child);
            let mut cursor = id;
            while cursor != root {
                cursor = *w.storage.parents.get(&cursor)?;
                if images.contains_key(&cursor) {
                    break;
                }
                let key = marker(cursor);
                q.stamps.push(Stamp::Issued(key, w.controls.revision(key)));
                if w.controls.get(key).is_none() && edits.insert(key, 1).is_some() {
                    return None;
                }
                images.insert(cursor, base.get(&cursor)?.clone());
            }
        }
        if !images.is_empty() {
            compose(root, base, &mut images, &mut BTreeSet::new(), 1)?;
            *item = images.get(&root)?.clone();
            self.changed.extend(images);
        }
        Some(())
    }
    fn accepts_chain(storage: &Storage, mut bag: i32, item: i32) -> Option<()> {
        let mut seen = BTreeSet::new();
        loop {
            if bag == item
                || !seen.insert(bag)
                || seen.len() > DEPTH
                || storage.materials.get(&bag)?.bag.as_ref()?.container_id == item
            {
                return None;
            }
            let Some(&parent) = storage.parents.get(&bag) else {
                return Some(());
            };
            bag = parent;
        }
    }
    pub(super) fn bind(
        &mut self,
        w: &WorldHost<'_>,
        p: &Peer,
        r: &Batch,
        edits: &mut BTreeMap<Control, i64>,
        q: &mut transfer::Quote,
    ) -> Option<()> {
        let storage = &w.storage;
        let owner = p.active()?.owner.0 as i64;
        let moved: BTreeSet<_> = r.legs.iter().map(|l| l.item).collect();
        for leg in &r.legs {
            if let Some(destination) = leg.dest_bag {
                Self::accepts_chain(storage, destination, leg.item)?;
            }
        }
        for (id, key) in r
            .legs
            .iter()
            .flat_map(|l| [(l.source_bag, l.from), (l.dest_bag, l.to)])
        {
            let (Some(id), Some(key)) = (id, key) else {
                continue;
            };
            let site = storage.site(key)?;
            site.vehicle.as_ref()?;
            let root = site.items.get(&id)?;
            root.bag.as_ref()?;
            if storage.parents.contains_key(&id)
                || w.controls
                    .get(root.control)
                    .is_some_and(|n| n != -site.location())
                || self
                    .vehicles
                    .insert(id, key)
                    .is_some_and(|prior| prior != key)
            {
                return None;
            }
        }
        for (id, tile, key) in r.legs.iter().flat_map(|l| {
            [
                (l.source_bag, l.source_world, l.from),
                (l.dest_bag, l.dest_world, l.to),
            ]
        }) {
            let Some(mut id) = id else { continue };
            loop {
                // Endpoints must survive the operation. Children cannot carry
                // their ancestors and cannot address other principals' bags.
                // Check the address on every path, even if an earlier leg
                // already visited the root through a different endpoint.
                if moved.contains(&id)
                    || q.world_bags.get(&id).copied() != tile
                    || self.vehicles.get(&id).copied() != key
                {
                    return None;
                }
                if self.changed.contains_key(&id) {
                    break;
                }
                let item = storage.materials.get(&id)?;
                let mut record = item.clone();
                record.bag.as_mut()?.pristine = false;
                self.changed.insert(id, record);
                edits.insert(marker(id), 1);
                for key in [marker(id), item.control] {
                    q.stamps.push(Stamp::Issued(key, w.controls.revision(key)));
                }
                if let Some(&parent) = storage.parents.get(&id) {
                    if tile.is_some() || key.is_some() {
                        return None;
                    }
                    id = parent;
                } else {
                    if let Some(tile) = tile {
                        self.world.insert(id, tile);
                    } else if key.is_none()
                        && (w.controls.get(item.control) != Some(owner)
                            || !p.known_keys.contains(&id))
                    {
                        return None;
                    }
                    self.roots.insert(id);
                    break;
                }
            }
        }
        Some(())
    }
    pub(super) fn take(&mut self, storage: &Storage, id: i32, child: i32) -> Option<Stored> {
        if storage.parents.get(&child) != Some(&id)
            || !self
                .changed
                .get_mut(&id)?
                .bag
                .as_mut()?
                .children
                .remove(&child)
        {
            return None;
        }
        self.removed.entry(id).or_default().push(child);
        self.parents.insert(child, None);
        storage.materials.get(&child).cloned()
    }
    pub(super) fn put(&mut self, defs: &Definitions, id: i32, item: &Stored) -> Option<i64> {
        if item.control.0 != 23 {
            return None;
        }
        let child = item.control.1;
        let bag = self.changed.get_mut(&id)?.bag.as_mut()?;
        if !defs.accepts(bag.acceptance, &item.group[8..]) || !bag.children.insert(child) {
            return None;
        }
        self.added.entry(id).or_default().push(child);
        self.parents.insert(child, Some(id));
        Some(PARENT + i64::from(id))
    }
    pub(super) fn finish(
        &mut self,
        storage: &Storage,
        personal: &mut Personal,
        ground: &mut floor::Plan,
        sites: &mut BTreeMap<u16, BTreeMap<i32, Stored>>,
        organizing: i8,
        edits: &mut BTreeMap<Control, i64>,
    ) -> Option<()> {
        // A destination must survive the move, so all of its ancestors
        // are still on the path authenticated in bind. A withdrawal-only
        // path keeps its previous limit until recomposition reduces it.
        for &target in self.added.keys() {
            let mut id = target;
            loop {
                let bag = self.changed.get_mut(&id)?.bag.as_mut()?;
                bag.limit = capacity::adjusted(bag.capacity as u16, organizing);
                let Some(&next) = storage.parents.get(&id) else {
                    break;
                };
                id = next;
            }
        }
        for &root in &self.roots {
            compose(
                root,
                &storage.materials,
                &mut self.changed,
                &mut BTreeSet::new(),
                1,
            )?;
            let item = &self.changed[&root];
            if let Some(&tile) = self.world.get(&root) {
                ground.replace_bag(tile, root, item)?;
            } else if let Some(key) = self.vehicles.get(&root) {
                *sites.get_mut(key)?.get_mut(&root)? = item.clone();
            } else {
                personal.remove(&storage.materials[&root].token)?;
                personal.insert(item.token, (root, item.group.clone()));
            }
        }
        edits.extend(capacity_changes(storage, &self.changed));
        Some(())
    }
    pub(super) fn updates_hands(&self, held: hands::Hands) -> bool {
        held.into_iter()
            .flatten()
            .any(|id| self.roots.contains(&id))
    }
    pub(super) fn apply(&mut self, storage: &mut Storage) {
        storage.materials.extend(std::mem::take(&mut self.changed));
        for (&id, &parent) in &self.parents {
            if let Some(p) = parent {
                storage.parents.insert(id, p);
            } else {
                storage.parents.remove(&id);
            }
        }
    }
    fn address(
        &self,
        p: &Peer,
        s: &Storage,
        bag: i32,
        online: Option<i16>,
    ) -> Option<Address<'static>> {
        if self.world.contains_key(&bag) {
            return None;
        }
        match (self.vehicles.get(&bag), online) {
            (Some(&key), None) if p.cars.contains(&s.site(key)?.vehicle.as_ref()?.id) => {
                s.vehicle_bag(key, bag)
            }
            (None, Some(player)) => Some(Address::Bag(player, bag)),
            _ => None,
        }
    }
    pub(super) fn removals(&self, p: &mut Peer, online: Option<i16>, s: &Storage) {
        for (&bag, ids) in &self.removed {
            let Some(address) = self.address(p, s, bag, online) else {
                continue;
            };
            let mut frame = crate::server::network_frame::PacketKind::RemoveInventoryItemFromContainer.start_packet();
            address.write(&mut frame).expect("bound bag");
            frame.extend((ids.len() as u16).to_be_bytes());
            for id in ids {
                frame.extend(id.to_be_bytes());
            }
            p.notify(frame);
        }
    }
    pub(super) fn additions(&self, p: &mut Peer, online: Option<i16>, s: &Storage) {
        for (&bag, ids) in &self.added {
            let Some(address) = self.address(p, s, bag, online) else {
                continue;
            };
            let mut frame = crate::server::network_frame::PacketKind::AddInventoryItemToContainer.start_packet();
            address.write(&mut frame).expect("bound bag");
            groups::encode(
                &mut frame,
                ids.iter().map(|id| s.materials[id].group.as_slice()),
            );
            p.notify(frame);
        }
    }
}
