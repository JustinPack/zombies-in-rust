//! Persist just the editable part of a document, not its item save. Rebind
//! annotations to the authenticated subclass and page limits during recovery.
use super::*;
use documents::PaperMap;

const LIMIT: usize = documents::MAX_CONTENT;
fn key(id: i32, slot: i32) -> Control {
    Control(30, id, slot)
}
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Edit {
    Pages(Vec<String>, Option<u32>),
    Map(PaperMap),
}
impl Edit {
    pub(super) fn proposal(
        state: &definitions::ItemState<'_>,
        notes: Vec<String>,
        map: Option<PaperMap>,
    ) -> Option<Option<Self>> {
        if let Some(map) = map {
            let prior = state.map.as_ref()?;
            if map.id != prior.id || !notes.is_empty() {
                return None;
            }
            return Some((prior != &map).then_some(Self::Map(map)));
        }
        if state.map.is_some() {
            return None;
        }
        if let Some(book) = &state.book {
            // Literature.getCustomPages lazily inserts a blank page even on
            // non-writable books. It is not a newly authored document.
            if book.notes == notes
                || book.notes.is_empty() && matches!(notes.as_slice(),[s] if s.is_empty())
            {
                return Some(None);
            }
            if !book.writable || notes.len() > usize::from(book.limit) {
                return None;
            }
            return Some(Some(Self::Pages(notes, None)));
        }
        notes.is_empty().then_some(None)
    }
    pub(super) fn append(
        &self,
        state: &definitions::ItemState<'_>,
        out: &mut Vec<u8>,
    ) -> Option<()> {
        match self {
            Self::Map(map) if state.map.as_ref()?.id == map.id => out.extend_from_slice(&map.data),
            Self::Pages(notes, seal) => {
                let mut book = state.book.clone()?;
                if !book.writable || notes.len() > usize::from(book.limit) {
                    return None;
                }
                if let Some(value) = seal {
                    if book.locked_by.is_some()
                        || *value >= 1_000_000
                        || !state
                            .definition
                            .tags
                            .iter()
                            .any(|s| s == "base:lockonwrite")
                    {
                        return None;
                    }
                    book.locked_by = Some(value.to_string());
                }
                book.notes.clone_from(notes);
                book.encode(out);
            }
            _ => return None,
        }
        Some(())
    }
    pub(super) fn save(
        &self,
        id: i32,
        c: &Controls,
        edits: &mut Vec<(Control, i64)>,
    ) -> Option<()> {
        let mut bytes = Vec::new();
        match self {
            Self::Map(map) => bytes.extend_from_slice(&map.data),
            Self::Pages(notes, seal) => {
                if let Some(value) = seal {
                    if c.get(Control(52, id, 0)).is_some() {
                        return None;
                    }
                    edits.push((Control(52, id, 0), i64::from(*value)));
                }
                bytes.push(notes.len() as u8);
                for page in notes {
                    stock::utf(&mut bytes, page.as_bytes());
                }
            }
        }
        if bytes.len() > LIMIT {
            return None;
        }
        edits.push((key(id, 0), bytes.len() as i64));
        // Clear the old final word and any surplus on shortening. No
        // unused pages are allocated for a one-line note.
        let prior = usize::try_from(c.get(key(id, 0)).unwrap_or_default()).ok()?;
        if prior > LIMIT {
            return None;
        }
        bytes.resize(prior.max(bytes.len()).next_multiple_of(8), 0);
        for (n, word) in bytes.as_chunks::<8>().0.iter().enumerate() {
            let k = key(id, n as i32 + 1);
            let value = i64::from_be_bytes(*word);
            if c.get(k).unwrap_or_default() != value {
                edits.push((k, value));
            }
        }
        Some(())
    }
    pub(super) fn load(id: i32, state: &definitions::ItemState<'_>, c: &Controls) -> Option<Self> {
        let n = usize::try_from(c.get(key(id, 0))?).ok()?;
        if !(1..=LIMIT).contains(&n) {
            return None;
        }
        let mut bytes = Vec::with_capacity(n.next_multiple_of(8));
        for slot in 1..=n.div_ceil(8) as i32 {
            bytes.extend(c.get(key(id, slot)).unwrap_or_default().to_be_bytes());
        }
        if bytes.get(n..)?.iter().any(|&b| b != 0) {
            return None;
        }
        bytes.truncate(n);
        let seal = c
            .get(Control(52, id, 0))
            .map(u32::try_from)
            .transpose()
            .ok()?;
        if seal.is_none() && state.map.is_some() {
            return Some(Self::Map(PaperMap::decode_edit(&bytes)?));
        }
        let (&count, mut b) = bytes.split_first()?;
        let pages = documents::notes(&mut b, count)?;
        b.is_empty().then_some(Self::Pages(pages, seal))
    }
}
