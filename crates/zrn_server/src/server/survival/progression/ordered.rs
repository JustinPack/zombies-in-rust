//! The level list has a visible order. Preserve incoming order for all
//! three collections, including unknown keys, when one perk changes.
use std::collections::{BTreeMap, btree_map::Entry};

pub(super) const MAX_SKILLS: usize = 512;

#[derive(Clone)]
pub(super) struct Skills<T> {
    entries: BTreeMap<String, (usize, T)>,
    next: usize,
}

impl<T> Skills<T> {
    pub(super) fn empty() -> Self {
        Self {
            entries: BTreeMap::new(),
            next: 0,
        }
    }
    pub(super) fn get(&self, name: &str) -> Option<&T> {
        self.entries.get(name).map(|(_, value)| value)
    }
    pub(super) fn can_store(&self, name: &str) -> bool {
        self.len() < MAX_SKILLS || self.entries.contains_key(name)
    }
    pub(super) fn insert(&mut self, name: String, value: T) -> Option<T> {
        match self.entries.entry(name) {
            Entry::Occupied(mut entry) => Some(std::mem::replace(&mut entry.get_mut().1, value)),
            Entry::Vacant(entry) => {
                entry.insert((self.next, value));
                self.next += 1;
                None
            }
        }
    }
    pub(super) fn remove(&mut self, name: &str) {
        self.entries.remove(name);
    }
    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
    pub(super) fn saved_order(&self) -> impl Iterator<Item = (&str, &T)> {
        let mut rows = self.entries.iter().collect::<Vec<_>>();
        rows.sort_unstable_by_key(|(_, (position, _))| *position);
        rows.into_iter()
            .map(|(name, (_, value))| (name.as_str(), value))
    }
}
