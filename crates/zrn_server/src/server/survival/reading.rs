//! Character page counts follow the full script type. The physical copy's
//! own bookmark is never evidence of this player's progress or XP.
use super::*;
use inventory::Book;

struct Training<'a> {
    perk: &'a str,
    ordinal: u8,
    low: u8,
    high: u8,
    maximum: f32,
}

fn training(book: &Book) -> Option<Training<'_>> {
    // XPSystem_SkillBook maps display skills to actual perk IDs. Packet 20
    // uses PerkFactory.Perks registration order, not the XP save's strings.
    let skill = match book.skill.as_str() {
        "Carpentry" => "Woodwork",
        "FirstAid" => "Doctor",
        "Foraging" => "PlantScavenging",
        other => other,
    };
    let ordinal = progression::PERK_IDS.iter().position(|&id| id == skill)? as u8;
    if !matches!(ordinal, 2 | 13..=16 | 18..=19 | 22..=26 | 28 | 30 | 32 | 35..=43) {
        return None;
    }
    let low = u8::try_from(book.level).ok()?;
    let high = u8::try_from(book.level.checked_add(book.levels)?.checked_sub(1)?).ok()?;
    if high < low || high > 10 || !matches!(low, 1 | 3 | 5 | 7 | 9) {
        return None;
    }
    let scale = if matches!(ordinal, 14 | 15 | 32) {
        0.5
    } else {
        1.
    };
    Some(Training {
        perk: skill,
        ordinal,
        low,
        high,
        maximum: [3., 5., 8., 12., 16.][usize::from(low / 2)] * scale,
    })
}

fn bookmark(body: &[u8], layout: &Layout, name: &str) -> Option<(i32, Option<usize>)> {
    let mut b = body.get(layout.pages.clone())?;
    let count = stock::int(&mut b)?;
    let mut found = None;
    for _ in 0..count {
        let key = stock::text(&mut b, 128)?;
        let at = layout.pages.end - b.len();
        let read = stock::int(&mut b)? as i32;
        if key == name.as_bytes() && found.replace((read, Some(at))).is_some() {
            return None;
        }
    }
    Some(found.unwrap_or((0, None)))
}

fn set_pages(body: &mut Vec<u8>, layout: &Layout, name: &str, pages: i32) -> Option<()> {
    let (_, at) = bookmark(body, layout, name)?;
    if let Some(at) = at {
        body[at..at + 4].copy_from_slice(&pages.to_be_bytes());
    } else {
        let n = stock::int(&mut &body[layout.pages.clone()])?;
        if n >= 512 || name.len() > 128 {
            return None;
        }
        let mut entry = Vec::new();
        stock::utf(&mut entry, name.as_bytes());
        entry.extend(pages.to_be_bytes());
        body[layout.pages.start..layout.pages.start + 4].copy_from_slice(&(n + 1).to_be_bytes());
        body.splice(layout.pages.end..layout.pages.end, entry);
    }
    Some(())
}

pub(super) fn script_bookmarks(
    body: &mut Vec<u8>, layout: &Layout, changes: &[(String, i32)],
) -> Option<()> {
    for (name, pages) in changes {
        // Script edits are restricted to the player's existing rows.
        bookmark(body, layout, name)?.1?;
        set_pages(body, layout, name, *pages)?;
    }
    Some(())
}
pub(in crate::server) struct StudyBook {
    pub id: i32,
    pub name: String,
    pub skill: String,
    pub low: u8,
    pub high: u8,
    pub maximum: f32,
    pub personal: i32,
    pub pages: i32,
    current: i32,
}
impl StudyBook {
    pub(super) fn authorize(books: &mut [Self], change: &progression::CharacterChange) -> bool {
        match change {
            progression::CharacterChange::Bookmark(id, name, pages) => {
                if !books.iter().any(|b| b.id == *id && &b.name == name && (0..=b.personal).contains(pages)) {
                    return false;
                }
                for book in books.iter_mut().filter(|b| &b.name == name) {
                    book.current = *pages;
                }
                true
            }
            progression::CharacterChange::Study(id, skill, amount, low, high) => {
                books.iter().any(|b| {
                    let cap = study_value(b.maximum, b.current, b.pages);
                    b.id == *id && &b.skill == skill && b.low == *low && b.high == *high
                        && (0.0..=cap).contains(amount)
                })
            }
            _ => true,
        }
    }
}
fn study_value(maximum: f32, current: i32, pages: i32) -> f32 {
    let tenths = i64::from(current) * 10 / i64::from(pages);
    maximum * tenths as f32 / 10.
}
impl Simulation {
    pub(in crate::server) fn study_books(
        &self, owner: OwnerId, body: &[u8], items: &inventory::InventoryView<'_>,
    ) -> Option<Vec<StudyBook>> {
        let life = self.lives.get(&owner)?;
        let progress = &life.layout.progress;
        let mut books = Vec::new();
        if life.pose.asleep() || life.vitals.overall() <= 0. || progress.has_trait("illiterate") {
            return Some(books);
        }
        for item in &items.items {
            let Some(state) = &item.state else { continue };
            let Some(book) = &state.book else { continue };
            if book.pages <= 0 || book.writable || state.definition.tags.iter().any(|tag| tag == "base:uninteresting") {
                continue;
            }
            let Some(t) = training(book) else { continue };
            let name = crate::server::strings::qualify("Base", &state.definition.name);
            // A borrowed copy identifies the volume, never its owner's
            // progress. Only native reading advances the personal ceiling.
            let Some((personal, _)) = bookmark(body, &life.layout, &name) else { continue };
            if !(1..=book.pages).contains(&personal) { continue }
            let level = progress.level(t.perk) + 1;
            books.push(StudyBook {
                id: item.id, name, skill: t.perk.to_owned(), low: t.low, high: t.high,
                maximum: if (t.low..=t.high).contains(&level) { t.maximum } else { 0. },
                personal, pages: book.pages, current: personal,
            });
        }
        Some(books)
    }
}
fn learn_recipes(
    body: &mut Vec<u8>,
    layout: &Layout,
    registry: u16,
    full: &str,
    recipes: &[String],
    online: i16,
) -> Option<Vec<u8>> {
    // Splice from back to front. The character's string list is followed
    // much later by the player's separate list of registry IDs.
    let ids = body.get(layout.magazines.start + 2..layout.magazines.end)?;
    let id = registry.to_be_bytes();
    if !ids.chunks_exact(2).any(|v| v == id) {
        let n = i16::try_from(ids.len() / 2).ok()?.checked_add(1)?;
        body[layout.magazines.start..layout.magazines.start + 2].copy_from_slice(&n.to_be_bytes());
        body.splice(layout.magazines.end..layout.magazines.end, id);
    }
    let mut b = body.get(layout.recipes.clone())?;
    let mut n = stock::int(&mut b)?;
    let mut known = std::collections::HashSet::new();
    for _ in 0..n {
        known.insert(stock::text(&mut b, 128)?);
    }
    let mut added = Vec::new();
    for recipe in recipes {
        if recipe.is_empty() || recipe.len() > 128 || recipe.chars().any(char::is_control) {
            return None;
        }
        if known.insert(recipe.as_bytes()) {
            stock::utf(&mut added, recipe.as_bytes());
            n += 1;
        }
    }
    if n > 4096 {
        return None;
    }
    body[layout.recipes.start..layout.recipes.start + 4].copy_from_slice(&n.to_be_bytes());
    body.splice(layout.recipes.end..layout.recipes.end, added);
    // SyncPlayerFields merges both lists; traits are unchanged.
    let mut frame = crate::server::network_frame::PacketKind::SyncPlayerFields.start_packet();
    frame.extend(online.to_be_bytes());
    frame.push(1 | 4);
    frame.extend((recipes.len() as u32).to_be_bytes());
    for recipe in recipes {
        stock::utf(&mut frame, recipe.as_bytes());
    }
    frame.extend(1u32.to_be_bytes());
    stock::utf(&mut frame, full.as_bytes());
    Some(frame)
}

impl Simulation {
    // Borrow only the two validated slices. A script edits a private copy,
    // never the saved character or the server's crafting authorizations.
    pub(in crate::server) fn reading_records<'a>(
        &self,
        owner: OwnerId,
        body: &'a [u8],
    ) -> Option<(Vec<&'a str>, Vec<(&'a str, i32)>)> {
        let layout = &self.lives.get(&owner)?.layout;
        let mut recipes = body.get(layout.recipes.clone())?;
        let mut books = body.get(layout.pages.clone())?;
        let nr = stock::int(&mut recipes)?;
        let nb = stock::int(&mut books)?;
        if nr > 4096 || nb > 512 {
            return None;
        }
        let mut names = Vec::with_capacity(nr as usize);
        let mut pages = Vec::with_capacity(nb as usize);
        for _ in 0..nr {
            names.push(std::str::from_utf8(stock::text(&mut recipes, 128)?).ok()?);
        }
        for _ in 0..nb {
            let name = std::str::from_utf8(stock::text(&mut books, 128)?).ok()?;
            pages.push((name, i32::try_from(stock::int(&mut books)?).ok()?));
        }
        (recipes.is_empty() && books.is_empty()).then_some((names, pages))
    }

    pub(in crate::server) fn reading_time(
        &self,
        owner: OwnerId,
        book: &Book,
        fast: bool,
        rates: &progression::Rates,
    ) -> Option<(u64, u64)> {
        let pages = if book.pages > 0 { book.pages as u64 } else { 5 };
        let mut ticks = if fast {
            50.
        } else {
            let minutes = rates.minutes_per_page.unwrap_or(2.);
            pages as f64 * minutes * self.rules.minutes * 2.
        };
        let life = self.lives.get(&owner)?;
        let progress = &life.layout.progress;
        if progress.has_trait("fastreader") {
            ticks *= 0.7;
        }
        if progress.has_trait("slowreader") {
            ticks *= 1.3;
        }
        if life.pose == Pose::Ground {
            ticks *= 0.9;
        }
        let ticks = ticks.max(1.);
        // The action ignores hand wounds. Mood and thermal penalties affect
        // the adjusted duration but not the server animation event cadence.
        let duration = self.meal_duration(owner, (ticks * 20.) as u64)?;
        let cadence = (ticks * 8. / pages as f64) as u64;
        Some((duration, cadence.max(1)))
    }
    pub(in crate::server) fn reading_position(
        &self,
        owner: OwnerId,
        link: Connection,
        body: &[u8],
        full: &str,
        book: &Book,
        pictures: bool,
    ) -> Option<(i32, bool)> {
        let life = self.lives.get(&owner)?;
        if life.link != link || life.vitals.overall() <= 0. {
            return None;
        }
        let illiterate = life.layout.progress.has_trait("illiterate");
        if book.pages == -1 {
            if illiterate && !pictures {
                return None;
            }
            return Some((0, true));
        }
        let t = training(book)?;
        let level = life.layout.progress.level(t.perk) + 1;
        let (start, _) = bookmark(body, &life.layout, full)?;
        (0..=book.pages)
            .contains(&start)
            .then_some((start, !illiterate && (t.low..=t.high).contains(&level)))
    }

    // The caller holds this publication closure until both the item control
    // and the variable-sized profile have committed against their old images.
    pub(in crate::server) fn prepare_reading<'a>(
        &'a mut self,
        id: Identity,
        next: &mut Vec<u8>,
        registry: u16,
        full: &str,
        book: &Book,
        print: Option<PrintRead<'_>>,
        physical: i32,
    ) -> Option<impl FnOnce(&mut Peer) + use<'a>> {
        let life = self.lives.get_mut(&id.owner)?;
        let layout = &life.layout;
        let mut frames = Vec::new();
        if book.pages > 0 {
            set_pages(next, layout, full, book.read)?;
            let t = training(book)?;
            let mut progress = layout.progress.clone();
            let value = study_value(t.maximum, book.read, book.pages);
            if progress.study(t.perk, value, t.low, t.high)? {
                next.splice(layout.xp.clone(), progress.encode());
                let mut f = crate::server::network_frame::PacketKind::AddXPMultiplier.start_packet();
                f.extend(id.online().to_be_bytes());
                f.push(t.ordinal);
                f.extend(value.to_be_bytes());
                f.extend(i32::from(t.low).to_be_bytes());
                f.extend(i32::from(t.high).to_be_bytes());
                frames.push(f);
            }
        } else {
            // Reparse after either variable-length history table grows.
            // A duplicate title leaves the original expiry alone.
            let apply = match print {
                Some(issue) => issue.stage(layout, next)?,
                None if full == "Base.Photo_Hass" && book.pages == -1
                    && book.style.as_deref() == Some("photo") && book.recipes.is_none() =>
                {
                    // An untitled photograph affects the reader's
                    // mood without acquiring a learned recipe.
                    true
                }
                None if book.recipes.is_none() && book.pages == -1
                    && matches!(full, "Base.MagazineCrossword" | "Base.MagazineWordsearch") =>
                {
                    // Storage consumes this signed copy in the
                    // same commit as the reading stat changes.
                    true
                }
                None => {
                    frames.push(learn_recipes(
                        next,
                        layout,
                        registry,
                        full,
                        book.recipes.as_ref()?,
                        id.online(),
                    )?);
                    true
                }
            };
            if apply {
                let mut vitals = life.vitals.clone();
                for (at, change, max) in [
                    (1, book.boredom, 100.),
                    (17, book.stress, 1.),
                    (20, book.unhappy, 100.),
                ] {
                    vitals.stats[at] = (vitals.stats[at] + change).clamp(0., max);
                }
                Layout::parse(next)?.project(next, &vitals);
                frames.push(read_command(physical, id.online()));
            }
        }
        if next.len() > 65536 {
            return None;
        }
        let (layout, mut vitals) = load(next).ok()?;
        vitals.keep_precision(&life.vitals);
        if book.pages == -1 {
            frames.push(layout.stats_frame(next, id.online()));
        }
        Some(move |p: &mut Peer| {
            life.layout = layout;
            life.vitals = vitals;
            for f in frames {
                p.notify(f);
            }
        })
    }
}

// ServerCommands.lua consumes exactly two numeric arguments. Publish
// before the authoritative stats replacement and only after durable CAS.
fn read_command(item: i32, online: i16) -> Vec<u8> {
    let mut frame = crate::server::network_frame::PacketKind::ClientCommand.start_packet();
    stock::utf(&mut frame, b"literature");
    stock::utf(&mut frame, b"readLiterature");
    frame.push(1);
    frame.extend(2u32.to_be_bytes());
    for (field, n) in [("itemId", item), ("playerOnlineId", i32::from(online))] {
        frame.push(0);
        stock::utf(&mut frame, field.as_bytes());
        frame.push(1);
        frame.extend(f64::from(n).to_be_bytes());
    }
    frame
}
