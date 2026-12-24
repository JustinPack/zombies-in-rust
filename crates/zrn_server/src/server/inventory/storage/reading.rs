//! ISReadABook has no client-authoritative page, multiplier or recipe fields.
//! Resume from the character's full-type bookmark, even on a different copy.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Activity {
    Read,
    Write,
    Map,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct RequestBook {
    tx: u8,
    id: i32,
    kind: Activity,
}
const MODAL_LIMIT: u64 = 1_800_000;

fn reading_flag(online: i16, value: bool) -> Vec<u8> {
    let mut f = crate::server::network_frame::PacketKind::SyncPlayerFields.start_packet();
    f.extend(online.to_be_bytes());
    f.extend([16, u8::from(value)]);
    f
}
#[derive(Clone, Copy)]
struct Work {
    request: RequestBook,
    admission: Admission,
    revisions: [i64; 4],
    start_page: i32,
    committed: i32,
    duration: u64,
    cadence: u64,
    started: Option<u64>,
    next_event: u64,
    expires: u64,
}
#[derive(Default)]
pub(in crate::server) struct Reading {
    pending: Option<Work>,
    history: VecDeque<(RequestBook, bool)>,
}
impl Reading {
    pub(in crate::server) fn script_pending(&self)->Option<(i8,u64)> {
        let action=self.pending.as_ref()?;
        Some((action.request.tx as i8,action.duration))
    }
}
fn reply(tx: u8, online: i16, state: u8, duration: u64) -> Vec<u8> {
    let mut f = crate::server::network_frame::PacketKind::NetTimedAction.start_packet();
    f.extend([tx, state]);
    f.extend(online.to_be_bytes());
    if state == ACCEPT {
        f.extend(duration.to_be_bytes());
    }
    f
}
fn parse_book(tx: u8, online: i16, mut b: &[u8], kind: Activity) -> Option<RequestBook> {
    if tx == 0 || b.len() > 256 {
        return None;
    }
    stock::text(&mut b, 128)?;
    b = b
        .strip_prefix(b"\0\0\0\x02\x01\0\x09character\x08")?
        .strip_prefix(&online.to_be_bytes())?
        .strip_prefix(b"\0\x01\0\x04item\x06\x07\0\0")?;
    let id = i32::try_from(stock::int(&mut b)?).ok()?;
    (id > 0 && b.is_empty()).then_some(RequestBook { tx, id, kind })
}
fn page_key(id: i32) -> Control {
    Control(35, id, 0)
}
fn single_use_puzzle(state: &definitions::ItemState<'_>) -> bool {
    let d = state.definition;
    matches!(d.name.as_str(), "MagazineCrossword" | "MagazineWordsearch")
        && d.tags.iter().any(|t| t == "base:consumeonread")
        && state.model_index.is_some()
        && state.book.as_ref().is_some_and(|book| {
            book.pages == -1 && !book.writable && book.skill.is_empty()
                && book.recipes.is_none() && book.notes.is_empty()
        })
}

// Untitled picture mementos use the fast reading action. This
// single signed script has no recipe, cooldown key or consumption.
fn picture_memento(state: &definitions::ItemState<'_>) -> bool {
    let d = state.definition;
    d.simple && d.name == "Photo_Hass" && d.category == "Memento"
        && ["base:picture", "base:fastread", "base:ismemento"]
            .into_iter().all(|required| d.tags.iter().any(|t| t == required))
        && state.book.as_ref().is_some_and(|book| {
            book.pages == -1 && book.style.as_deref() == Some("photo")
                && book.recipes.is_none() && book.notes.is_empty()
                && book.locked_by.is_none() && !book.writable
        })
}

fn created_memento(item: &Stored, c: &Controls) -> bool {
    let registry = u16::from_be_bytes([item.group[8], item.group[9]]);
    let creation = Control(25, item.control.1, i32::from(registry));
    c.revision(creation) == 1 && c.get(creation).is_some()
}

// Only a generated physical copy, with its original model draw,
// can grant the one-time reading effect and leave a tombstone.
fn puzzle_origin(item: &Stored, state: &definitions::ItemState<'_>, c: &Controls) -> bool {
    let id = item.control.1;
    let registry = u16::from_be_bytes([item.group[8], item.group[9]]);
    let choice = Control(120, id, 0);
    c.get(Control(25, id, i32::from(registry))).is_some()
        && c.revision(choice) == 1
        && c.get(choice) == state.model_index.map(|n| i64::from(n) + 1)
        && [33, 45, 48, 95, 102, 108, 113].into_iter()
            .all(|kind| c.get(Control(kind, id, 0)).is_none())
}

pub(super) fn readable<'a>(
    item: &Stored,
    defs: &'a Definitions,
) -> Option<definitions::ItemState<'a>> {
    let state = defs.describe(item.group.get(8..)?)?;
    let book = state.book.as_ref()?;
    let d = state.definition;
    let printed = state.print_keys.is_some() && defs.printable_paper(d);
    let volume=state.print_title.is_some() && state.recipe_title.is_some()
        && state.print_keys.is_none() && matches!(d.loot.publication,
            Some("onCreateSubjectBook" | "onCreateSubjectMagazine" | "onCreateTVMagazine"
                | "onCreateComicBook" | "onCreateComicBookRetail" | "onCreateCatalogue" | "onCreateRpgManual"));
    let puzzle = defs.stock_loot && single_use_puzzle(&state);
    let photo = defs.stock_loot && picture_memento(&state);
    if !(d.simple || printed || volume)
        || d.hidden
        || state.print_title.is_some() != (printed || volume)
        || book.writable
        || state.uses != 1
        || !puzzle && d.tags.iter().any(|t| t == "base:consumeonread")
    {
        return None;
    }
    let recipes = book.recipes.as_ref().is_some_and(|v| !v.is_empty());
    match book.pages {
        1..=32767 if !printed && !recipes && !book.skill.is_empty() => (),
        -1 if (recipes != printed || puzzle || photo || volume) && book.skill.is_empty() => (),
        _ => return None,
    }
    // A portable record may have an opaque or noncanonical suffix. Avoid
    // rewriting one unless all its original literature data round-trips.
    let mut suffix = Vec::new();
    book.encode(&mut suffix);
    (item.group.get(8 + state.base_end..)? == suffix).then_some(state)
}
fn set_bookmark(item: &mut Stored, defs: &Definitions, read: i32) -> Option<()> {
    let state = readable(item, defs)?;
    if state.print_title.is_some() && read != -1 {
        return None;
    }
    let mut book = state.book?;
    if !(book.pages == -1 && read == -1 || book.pages > 0 && (0..=book.pages).contains(&read)) {
        return None;
    }
    book.read = read;
    item.group.truncate(8 + state.base_end);
    book.encode(&mut item.group);
    let len = item.group.len() - 8;
    if len
        > if state.print_title.is_some() {
            documents::MAX_BODY
        } else {
            512
        }
    {
        return None;
    }
    item.group[4..8].copy_from_slice(&(len as u32).to_be_bytes());
    (defs.describe(&item.group[8..])?.book?.read == read).then_some(())
}
impl Storage {
    pub(super) fn restore_reading(
        &mut self,
        defs: &Definitions,
        controls: &Controls,
    ) -> io::Result<()> {
        for (Control(k, id, slot), value) in controls.entries() {
            if k != 35 {
                continue;
            }
            let item = self.materials.get_mut(&id).ok_or_else(invalid)?;
            if slot != 0 {
                return Err(invalid());
            }
            let prior = readable(item, defs).ok_or_else(invalid)?;
            if picture_memento(&prior) && !created_memento(item, controls) {
                return Err(invalid());
            }
            if single_use_puzzle(&prior) {
                if value != -1 || controls.revision(page_key(id)) != 1
                    || controls.get(item.control) != Some(0)
                    || controls.revision(item.control) < 2
                    || !puzzle_origin(item, &prior, controls)
                {
                    return Err(invalid());
                }
            } else if controls.get(item.control).unwrap_or_default() == 0 {
                return Err(invalid());
            }
            let pages = i32::try_from(value).map_err(|_| invalid())?;
            set_bookmark(item, defs, pages).ok_or_else(invalid)?;
        }
        Ok(())
    }
}
impl Work {
    fn quoted_duration(&self) -> u64 {
        if self.request.kind == Activity::Write {
            u64::MAX
        } else {
            self.duration
        }
    }
}
impl Reading {
    pub(in crate::server) fn read_effort(&self) -> Option<survival::Exertion> {
        let work = self.pending?;
        let calories = match work.request.kind {
            Activity::Read => 0.5,
            Activity::Write => 1.,
            Activity::Map => 8.,
        };
        Some(survival::Exertion::literature(work.started?, work.duration, calories))
    }
    pub(in crate::server) fn in_progress(&self) -> bool {
        self.pending.as_ref().is_some_and(|w| w.started.is_some())
    }
    pub(in crate::server) fn queued(&mut self, f: &[u8], ms: u64) {
        if let Some(work) = &mut self.pending
            && work.started.is_none()
            && f.starts_with(&[134, 0, 122, work.request.tx, ACCEPT])
            && f.get(7..) == Some(work.quoted_duration().to_be_bytes().as_slice())
        {
            work.started = Some(ms);
            work.next_event = ms.saturating_add(work.cadence);
            work.expires = ms.saturating_add(work.duration + MAX_WAIT);
        }
    }
    fn remember(&mut self, request: RequestBook, done: bool) {
        if self.history.len() == 32 {
            self.history.pop_front();
        }
        self.history.push_back((request, done));
    }
}
impl Peer {
    pub(in crate::server) fn cancel_reading(&mut self, notify: bool) {
        if let Some(work) = self.reading.pending.take() {
            let tx = work.request.tx;
            self.out
                .retain(|f| !f.starts_with(&[134, 0, 122, tx, ACCEPT]));
            self.reading.remember(work.request, false);
            if work.request.kind == Activity::Write
                && let Some(who) = self.active()
            {
                self.notify(reading_flag(who.online(), false));
            }
            if notify && let Some(who) = self.active() {
                self.notify(reply(tx, who.online(), REJECTED, 0));
            }
        }
    }
}
enum Material {
    Literature {
        full: String,
        book: Book,
        fast: bool,
        valid_level: bool,
    },
    Map(String),
}
struct Bound {
    admission: Admission,
    material: Material,
    page: i32,
    revisions: [i64; 4],
}
impl Host<'_> {
    fn bind_reading(&self, i: usize, id: i32, kind: Activity) -> Option<Bound> {
        let p = &self.live[i];
        let who = p.active()?;
        let Phase::Active { admission, .. } = p.phase else {
            return None;
        };
        let w = &self.world;
        if p.overflow
            || self.survival.sleeping(who.owner)
            || w.inventory.is_some()
            || self.trade.active_for(p.link)
            || self.fleet.occupied(p.link).is_some()
            || !p.known_keys.contains(&id)
            || w.storage.parents.contains_key(&id)
        {
            return None;
        }
        let item = w.storage.materials.get(&id)?;
        if w.controls.get(item.control) != Some(who.owner.0 as i64) {
            return None;
        }
        let revisions = [
            item.control,
            Control(27, id, 0),
            Control(30, id, 0),
            page_key(id),
        ]
        .map(|key| w.controls.revision(key));
        if kind == Activity::Map {
            let state = w.pack.items.describe(item.group.get(8..)?)?;
            // ISReadMapItem.complete also activates annotated building
            // stashes. Decline those until that world change can commit.
            if !state.definition.simple
                || state.definition.hidden
                || state.uses != 1
                || state.flags & 32768 != 0
                || !self
                    .survival
                    .summary(who.owner)
                    .is_some_and(|(_, hp)| hp > 0.)
            {
                return None;
            }
            return Some(Bound {
                admission,
                revisions,
                material: Material::Map(state.map_media?),
                page: 0,
            });
        }
        let writing = kind == Activity::Write;
        let state = if writing {
            let state = w.pack.items.describe(item.group.get(8..)?)?;
            if !state.definition.simple
                || state.definition.hidden
                || !state.book.as_ref()?.writable
                || !self
                    .survival
                    .summary(who.owner)
                    .is_some_and(|(_, hp)| hp > 0.)
            {
                return None;
            }
            state
        } else {
            readable(item, &w.pack.items)?
        };
        if picture_memento(&state) && !created_memento(item, &w.controls) {
            return None;
        }
        if single_use_puzzle(&state)
            && (w.controls.get(page_key(id)).is_some()
                || !puzzle_origin(item, &state, &w.controls))
        {
            return None;
        }
        if !writing
            && state
                .definition
                .tags
                .iter()
                .any(|t| t == "base:uninteresting")
        {
            return None;
        }
        let full = crate::server::strings::qualify("Base", &state.definition.name);
        let fast = state
            .definition
            .tags
            .iter()
            .any(|tag| tag == "base:fastread");
        let pictures = state
            .definition
            .tags
            .iter()
            .any(|tag| matches!(tag.as_str(), "base:picturebook" | "base:picture"));
        let book = state.book?;
        let body = &w.records.get(&who.owner)?.profile.as_ref()?.body;
        let (page, valid_level) = if writing {
            (book.read, true)
        } else {
            self.survival
                .reading_position(who.owner, p.link, body, &full, &book, pictures)?
        };
        Some(Bound {
            admission,
            material: Material::Literature {
                full,
                book,
                fast,
                valid_level,
            },
            page,
            revisions,
        })
    }
    // Apply the journal edit against the exact copy that opened the UI.
    // Other preference packets still use the ordinary authenticated path.
    pub(super) fn journal_current(&self, i: usize, id: i32, ms: u64) -> Option<bool> {
        let pending = self.live[i].reading.pending?;
        if pending.request.kind != Activity::Write || pending.request.id != id {
            return None;
        }
        Some(
            pending.started.is_some()
                && ms < pending.expires
                && self
                    .bind_reading(i, id, Activity::Write)
                    .is_some_and(|now| {
                        now.admission == pending.admission && now.revisions == pending.revisions
                    }),
        )
    }
    pub(in crate::server) fn reading_request(
        &mut self,
        i: usize,
        frame: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let Some(who) = self.live[i].active() else {
            return Ok(false);
        };
        if let [134, 0, 121 | 122, tx, 0, 0, 0] = frame
            && self.live[i]
                .reading
                .pending
                .is_some_and(|w| w.request.tx == *tx)
        {
            self.interrupt_reading(i, ms, false)?;
            return Ok(true);
        }
        let [134, 0, 122, tx, 1, 0, 0, tail @ ..] = frame else {
            return Ok(false);
        };
        let mut b = tail;
        let kind = match stock::text(&mut b, 64) {
            Some(b"ISReadABook") => Activity::Read,
            Some(b"ISWriteSomething") => Activity::Write,
            Some(b"ISReadMapItem") => Activity::Map,
            _ => return Ok(false),
        };
        let online = who.online();
        let Some(r) = parse_book(*tx, online, b, kind) else {
            self.live[i].notify(reply(*tx, online, REJECTED, 0));
            return Ok(true);
        };
        let p = &mut self.live[i];
        if let Some((old, done)) = p.reading.history.iter().find(|(old, _)| old.tx == *tx) {
            let state = if *old == r && *done { DONE } else { REJECTED };
            p.notify(reply(*tx, online, state, 0));
            return Ok(true);
        }
        if let Some(work) = p.reading.pending
            && work.request.tx == *tx
        {
            if work.request != r {
                p.cancel_reading(true);
            }
            return Ok(true);
        }
        let bound = if p.out.len() < 64 && meals::delivered(p) {
            self.bind_reading(i, r.id, kind)
        } else {
            None
        };
        if bound.is_some() {
            self.interrupt_meal(i, ms, true)?;
        }
        let plan = bound.and_then(|bound| {
            let (duration, cadence) = match &bound.material {
                Material::Map(_) => {
                    let body = &self.world.records.get(&who.owner)?.profile.as_ref()?.body;
                    let duration = self.survival.treatment_time(who, body, 30 * 20)?;
                    (duration, duration)
                }
                Material::Literature { .. } if kind == Activity::Write => (MODAL_LIMIT, 1000),
                Material::Literature { book, fast, .. } => {
                    self.survival
                        .reading_time(who.owner, book, *fast, &self.rates)?
                }
            };
            Some(Work {
                request: r,
                admission: bound.admission,
                revisions: bound.revisions,
                start_page: bound.page,
                committed: bound.page,
                duration,
                cadence,
                started: None,
                next_event: 0,
                expires: ms.saturating_add(MAX_WAIT),
            })
        });
        let p = &mut self.live[i];
        if let Some(work) = plan {
            p.cancel_transfer(true);
            p.cancel_clothing();
            p.cancel_consolidation(true);
            p.cancel_action(true);
            p.cancel_reading(true);
            p.climb = None;
            p.reading.pending = Some(work);
            if kind == Activity::Write {
                p.notify(reading_flag(online, true));
            }
            p.notify(reply(*tx, online, ACCEPT, work.quoted_duration()));
        } else {
            p.reading.remember(r, false);
            p.notify(reply(*tx, online, REJECTED, 0));
        }
        Ok(true)
    }
    pub(in crate::server) fn advance_reading(&mut self, ms: u64) -> io::Result<()> {
        for i in 0..self.live.len() {
            self.reading_tick(i, ms)?;
        }
        Ok(())
    }
    pub(in crate::server) fn interrupt_reading(
        &mut self,
        i: usize,
        ms: u64,
        notify: bool,
    ) -> io::Result<()> {
        // Settle only a due event on a still-valid item. A sleep request
        // cannot force a page, magazine or map to finish early.
        self.reading_tick(i, ms)?;
        self.live[i].cancel_reading(notify);
        Ok(())
    }
    fn reading_tick(&mut self, i: usize, ms: u64) -> io::Result<()> {
        let p = &mut self.live[i];
        let Some(mut work) = p.reading.pending else {
            return Ok(());
        };
        if ms >= work.expires || p.overflow || p.active().is_none() || p.transactions.busy() {
            p.cancel_reading(true);
            return Ok(());
        }
        let Some(start) = work.started else {
            return Ok(());
        };
        let elapsed = ms.saturating_sub(start);
        if p.out.len() + 5 > MAX_NOTIFICATIONS || (elapsed < work.duration && ms < work.next_event)
        {
            return Ok(());
        }
        let Some(bound) = self
            .bind_reading(i, work.request.id, work.request.kind)
            .filter(|b| {
                b.admission == work.admission
                    && b.page == work.committed
                    && b.revisions == work.revisions
            })
        else {
            self.live[i].cancel_reading(true);
            return Ok(());
        };
        if work.request.kind == Activity::Write {
            let p = &mut self.live[i];
            if elapsed >= work.duration {
                let online = p.active().ok_or_else(invalid)?.online();
                p.reading.pending = None;
                p.reading.remember(work.request, true);
                p.notify(reading_flag(online, false));
                p.notify(reply(work.request.tx, online, DONE, 0));
            } else {
                work.next_event = ms.saturating_add(work.cadence);
                p.reading.pending = Some(work);
            }
            return Ok(());
        }
        let (full, pages, valid_level) = match bound.material {
            Material::Map(media) => {
                if elapsed >= work.duration && self.commit_map_read(i, &media)? {
                    let p = &mut self.live[i];
                    p.reading.pending = None;
                    p.reading.remember(work.request, true);
                    p.notify(reply(
                        work.request.tx,
                        p.active().ok_or_else(invalid)?.online(),
                        DONE,
                        0,
                    ));
                } else {
                    self.live[i].cancel_reading(true);
                }
                return Ok(());
            }
            Material::Literature {
                full,
                book,
                valid_level,
                ..
            } => (full, book.pages, valid_level),
        };
        let page = if !valid_level {
            0
        } else if elapsed >= work.duration {
            pages
        } else if pages > 0 {
            let earned = elapsed * pages as u64 / work.duration;
            (work.start_page + earned as i32).min(pages)
        } else {
            0
        };
        let done = !valid_level || page == pages;
        work.next_event = ms.saturating_add(work.cadence);
        if page != work.committed || done {
            if !self.commit_reading(i, work.request.id, &full, page)? {
                self.live[i].cancel_reading(true);
                return Ok(());
            }
            work.committed = page;
            work.revisions[3] = self.world.controls.revision(page_key(work.request.id));
        }
        let p = &mut self.live[i];
        if done {
            p.reading.pending = None;
            p.reading.remember(work.request, true);
            p.notify(reply(
                work.request.tx,
                p.active().unwrap().online(),
                DONE,
                0,
            ));
        } else {
            p.reading.pending = Some(work);
        }
        Ok(())
    }
    fn commit_map_read(&mut self, i: usize, media: &str) -> io::Result<bool> {
        let p = &self.live[i];
        let who = p.active().ok_or_else(invalid)?;
        let w = &mut self.world;
        let inventory = issued(w, who.owner);
        let held = materials::held(&w.controls, who.owner);
        let profile = w
            .records
            .get_mut(&who.owner)
            .and_then(|r| r.profile.as_mut())
            .ok_or_else(invalid)?;
        let mut next = profile.body.clone();
        let Some(publish) = self
            .survival
            .prepare_map_read(who, p.link, &mut next, media)
        else {
            return Ok(false);
        };
        if next != profile.body {
            if can_receive(&next, &inventory, held, false).is_none() {
                return Ok(false);
            }
            w.app
                .store()
                .update_characters([(who.owner, profile.body.as_slice(), next.as_slice())])
                .map_err(io::Error::other)?;
            profile.body = next;
            publish();
        }
        Ok(true)
    }
    fn commit_reading(&mut self, i: usize, id: i32, full: &str, page: i32) -> io::Result<bool> {
        let peer = &mut self.live[i];
        let who = peer.active().ok_or_else(invalid)?;
        let w = &mut self.world;
        let mut item = w.storage.materials[&id].clone();
        if set_bookmark(&mut item, &w.pack.items, page).is_none() {
            return Ok(false);
        }
        let state = w
            .pack
            .items
            .describe(&item.group[8..])
            .ok_or_else(invalid)?;
        let consume = single_use_puzzle(&state);
        let fields = if consume {
            if page != -1 || w.controls.get(page_key(id)).is_some()
                || !puzzle_origin(&item, &state, &w.controls)
            {
                return Ok(false);
            }
            None
        } else {
            let Some(frame) = fields::serving_frame(who.online(), id, &state) else {
                return Ok(false);
            };
            Some(frame)
        };
        let book = state.book.as_ref().ok_or_else(invalid)?;
        let print = if state.print_title.is_some() {
            let (title,media)=match state.print_keys {
                Some((title,media,_)) => (title,Some(media)),
                None => (state.recipe_title.as_deref().ok_or_else(invalid)?,None),
            };
            let Some(cooldown) = literature_cooldown(w.pack.assets.sandbox()) else {
                return Ok(false);
            };
            Some(survival::PrintRead {
                title,
                media,
                day: w.clock.nights_survived(),
                cooldown,
            })
        } else {
            None
        };
        let registry = u16::from_be_bytes([item.group[8], item.group[9]]);
        let mut inventory = issued(w, who.owner);
        let held = materials::held(&w.controls, who.owner);
        let mut edits = vec![(page_key(id), i64::from(page))];
        let final_hands = if consume {
            if inventory.remove(&item.token).is_none() {
                return Ok(false);
            }
            edits.push((item.control, 0));
            w.release_supplies(who.owner, &mut edits);
            held.map(|slot| slot.filter(|&v| v != id))
        } else {
            let Some((_, group)) = inventory.get_mut(&item.token) else {
                return Ok(false);
            };
            group.clone_from(&item.group);
            held
        };
        let profile = w
            .records
            .get_mut(&who.owner)
            .and_then(|r| r.profile.as_mut())
            .ok_or_else(invalid)?;
        let mut next = profile.body.clone();
        let Some(publish) = self
            .survival
            .prepare_reading(who, &mut next, registry, full, book, print, id)
        else {
            return Ok(false);
        };
        if can_receive(&next, &inventory, final_hands, false).is_none()
            || !w.controls.try_set_with_character(
                w.app.store(),
                &edits,
                Some((who.owner, &profile.body, &next)),
            )?
        {
            return Ok(false);
        }
        profile.body = next;
        w.storage.materials.insert(id, item);
        publish(peer);
        if let Some(frame) = fields {
            peer.notify(frame);
            if held.contains(&Some(id)) {
                let equipment = w.material_equipment(who);
                self.broadcast(i, &equipment);
            }
        } else {
            // The stock read command resolves the ID before
            // the authoritative inventory removal arrives.
            w.sync_issued(peer);
            if held != final_hands {
                w.publish_hands(who, &mut self.live);
            }
        }
        Ok(true)
    }
}
