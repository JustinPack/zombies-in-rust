//! Personal ISHandcraftAction transactions. Only the admission that selected
//! the physical inputs can finish the work. A receipt remains after all the
//! products have been moved, used or consumed in another recipe.
use super::*;
use recipes::Plan;
mod receipt;
mod wire;
pub(super) use receipt::{restore, restore_opened_jars, validate_origins};

#[derive(Clone, PartialEq, Eq)]
struct Request {
    tx: u8,
    full: String,
    ids: Vec<i32>,
    sizes: Vec<u8>,
    reference: Option<i32>,
    eat: u8,
}
#[derive(PartialEq, Eq)]
struct Binding {
    admission: Admission,
    plan: Plan,
    revisions: Vec<i64>,
}
struct Pending {
    request: Request,
    binding: Binding,
    duration: u64,
    due: Option<u64>,
    expires: u64,
}

#[derive(Default)]
pub(in crate::server) struct Handcraft {
    pending: Option<Pending>,
    recent: VecDeque<(Request, bool)>,
}
impl Handcraft {
    pub(in crate::server) fn handcraft_effort(&self) -> Option<survival::Exertion> {
        let task = self.pending.as_ref()?;
        let (target, action) = task.binding.plan.effort?;
        let heat = survival::met::VALUES.iter().find(|(name, _)| *name == target)?.1;
        Some(survival::Exertion::handcraft(task.due?, task.duration, heat, action))
    }
    pub(in crate::server) fn script_pending(&self)->Option<(i8,u64)> {
        let action=self.pending.as_ref()?;
        Some((action.request.tx as i8,action.duration))
    }
}
impl Handcraft {
    pub(in crate::server) fn in_progress(&self) -> bool {
        self.pending.as_ref().is_some_and(|w| w.due.is_some())
    }
    fn remember(&mut self, r: Request, done: bool) {
        if self.recent.len() == 32 {
            self.recent.pop_front();
        }
        self.recent.push_back((r, done));
    }
    pub(in crate::server) fn queued(&mut self, f: &[u8], ms: u64) {
        if let Some(work) = &mut self.pending
            && work.due.is_none()
            && f.starts_with(&[134, 0, 122, work.request.tx, 2])
            && f.get(7..) == Some(work.duration.to_be_bytes().as_slice())
        {
            let due = ms.saturating_add(work.duration);
            work.due = Some(due);
            work.expires = due.saturating_add(MAX_WAIT);
        }
    }
}
impl Peer {
    pub(in crate::server) fn cancel_handcraft(&mut self, notify: bool) {
        if let Some(work) = self.handcraft.pending.take() {
            let tx = work.request.tx;
            self.out.retain(|f| !f.starts_with(&[134, 0, 122, tx, 2]));
            self.handcraft.remember(work.request, false);
            if notify && let Some(who) = self.active() {
                self.notify(wire::reply(tx, who.online(), 0, 0));
            }
        }
    }
}
pub(super) struct Changes {
    pub(super) products: Vec<(i32, Stored)>,
    pub(super) edits: Vec<(Control, i64)>,
    pub(super) hands: hands::Hands,
    pub(super) inventory: Carried,
}

fn registry(item: &Stored) -> u16 {
    u16::from_be_bytes([item.group[8], item.group[9]])
}

fn opening_word(recipe: i32, next: i32) -> i64 {
    (i64::from(recipe) << 32) | i64::from(next)
}

fn unseal(defs: &Definitions, item: &mut Stored, style: recipes::BottleOpening) -> Option<()> {
    let state = defs.describe(&item.group[8..])?;
    style.sealed(&state)?;
    state.open_bottle(&mut item.group)?;
    let after = defs.describe(&item.group[8..])?;
    if !after.fluid?.opened || after.fluid?.pour_ml()? == 0
        || after.fluid?.liquid != state.fluid?.liquid || after.fluid?.amount != state.fluid?.amount
        || after.weight != state.weight || after.condition != state.condition
        || after.custom_name != state.custom_name || after.favorite != state.favorite { return None; }
    Some(())
}

// C128 stores the next allocatable ID at the moment of opening. Wine
// issues the cork at that boundary. Beer allocates nothing, so the
// boundary may later be used by a different craft or remain free.
pub(super) fn restore_openings(storage: &mut Storage, defs: &Definitions, c: &Controls) -> io::Result<()> {
    let mut used = BTreeSet::new();
    let limit = storage.available_ids(c).next().unwrap_or(factory::END_CREATED);
    for (Control(tag, bottle, opener), record) in c.entries() {
        if tag != 128 { continue; }
        let recipe = (record >> 32) as i32;
        let next = record as i32;
        let style = defs.bottle_opening(recipe).ok_or_else(invalid)?;
        if !used.insert(bottle) || next > limit || storage.source_ids.contains(&next)
            || c.get(Control(45, bottle, 0)).is_some()
            || c.get(Control(45, opener, 0)).is_some_and(|word| (word as i32) < next)
        { return Err(invalid()); }
        let before = |id| {
            let item = storage.materials.get(&id)?;
            let reg = registry(item);
            if c.get(item.control).is_none() || item.bag.is_some()
                || id >= next && c.get(Control(25, id, i32::from(reg))).is_some() { return None; }
            Some(reg)
        };
        let kept = [before(opener).ok_or_else(invalid)?, before(bottle).ok_or_else(invalid)?];
        let mut produced = Vec::new();
        if style == recipes::BottleOpening::Wine {
            if c.get(Control(46, next, 0)) != Some(receipt::pack(next, 0))
                || c.get(Control(47, next, 0)) != Some(i64::from(recipe))
                || c.get(Control(51, next, opener)) != Some(1)
                || c.get(Control(51, next, bottle)) != Some(2)
            { return Err(invalid()); }
            produced.push(registry(storage.materials.get(&next).ok_or_else(invalid)?));
        }
        if !defs.validate_handcraft_with_kept(recipe, &[], &kept, &produced, None) { return Err(invalid()); }
        unseal(defs, storage.materials.get_mut(&bottle).ok_or_else(invalid)?, style).ok_or_else(invalid)?;
    }
    Ok(())
}

// EmptySack is mode:destroy. Retain any C33 partial fill as input
// history. C34 must stay absent because the recipe issues the bag.
pub(super) fn sack_discard(defs: &Definitions, c: &Controls, id: i32) -> bool {
    c.get(Control(45, id, 0))
        .and_then(|word| c.get(Control(47, word as i32, 0)))
        .and_then(|recipe| i32::try_from(recipe).ok())
        .is_some_and(|recipe| !defs.sewing_recipe(recipe) && defs.sack_recipe(recipe).is_some())
}

// ModData changes the offset at which the bag's child list begins.
// Reparse the empty container before any child or capacity edit can use it.
fn stamp_sack(defs: &Definitions, recipe: i32, consumed: &[u16], item: &mut Stored) -> Option<()> {
    let id = item.control.1;
    if defs.sack_recipe(recipe)? != registry(item) || item.bag.as_ref()?.contents().next().is_some() {
        return None;
    }
    defs.stamp_handcraft(recipe, consumed, &mut item.group)?;
    let (updated, children) = bags::decode(defs, id, &item.group[8..])?;
    if !children.is_empty() || updated.control != item.control { return None; }
    *item = updated;
    Some(())
}

impl WorldHost<'_> {
    fn craft_image(&self, who: Identity, plan: &Plan) -> Option<Changes> {
        if let Some(milk) = plan.powder {
            return water::mix_milk(self, who, plan, milk);
        }
        if plan.cell_ejection.is_some() {
            return radios::battery::exchange(self, who, plan);
        }
        let defs = &self.pack.items;
        let mut inventory = issued(self, who.owner);
        let mut hands = materials::held(&self.controls, who.owner);
        let prior_hands=hands;
        if plan.announcement.is_some() {
            // Playing a card or rolling a die keeps the original.
            // No physical creation, ID or receipt is needed. The
            // craft history and any XP still commit together.
            let [id] = plan.kept.as_slice() else { return None };
            if !plan.outputs.is_empty() || !plan.consume.is_empty()
                || !self.storage.equippable(&self.controls,who.owner,*id) {
                return None;
            }
            return Some(Changes { products: Vec::new(), edits: Vec::new(), inventory, hands });
        }
        let count = self
            .controls
            .carried(who.owner.0 as i32)
            .count()
            .checked_sub(plan.consume.len())?;
        if count + plan.outputs.len() > materials::MAX_CARRIED {
            return None;
        }
        let mut products = Vec::new();
        let mut edits = Vec::new();
        let mut ids = self.storage.available_ids(&self.controls);
        let first = ids.next()?;
        let mut ids = std::iter::once(first).chain(ids);
        let mut consumed = Vec::new();
        let mut opening = Vec::new();
        let mut retained = None;
        let mut changed_spool = None;
        let scoop = defs.measured_recipe(plan.recipe) == Some(recipes::MeasuredRecipe::Scoop);
        let mut serving_source = None;
        if let Some(style) = plan.unseal {
            let &[opener, bottle] = plan.kept.as_slice() else { return None; };
            if !plan.consume.is_empty() || plan.outputs.len() != usize::from(style == recipes::BottleOpening::Wine)
                || self.controls.get(Control(128, bottle, opener)).is_some() { return None; }
            let mut item = self.storage.materials.get(&bottle)?.clone();
            unseal(defs, &mut item, style)?;
            let (id, image) = inventory.get_mut(&item.token)?;
            if *id != bottle { return None; }
            image.clone_from(&item.group);
            edits.push((Control(128, bottle, opener), opening_word(plan.recipe, first)));
            products.push((bottle, item));
        }
        if !plan.outputs.is_empty() { edits.push((Control(47, first, 0), i64::from(plan.recipe))); }
        // A kept tool can participate in many crafts and can itself be a
        // later ingredient. Its current location is never changed here.
        for (ordinal, &id) in plan.kept.iter().enumerate() {
            if !self.storage.equippable(&self.controls,who.owner,id) {
                return None;
            }
            if !plan.outputs.is_empty() { edits.push((Control(51, first, id), ordinal as i64 + 1)); }
        }
        for (ordinal, &id) in plan.consume.iter().enumerate() {
            let item = self.storage.materials.get(&id)?;
            if plan.spool == Some(id) {
                let state = defs.describe(item.group.get(8..)?)?;
                let before = state.uses;
                let key = Control(33, id, 0);
                let step = i32::try_from(self.controls.revision(key).checked_add(1)?).ok()?;
                let history = Control(131, first, id);
                if ordinal != 1 || plan.outputs.len() != 1 || !defs.sewing_recipe(plan.recipe)
                    || !(1..=state.definition.drain?.max_uses()).contains(&before)
                    || self.controls.get(history).is_some() || self.controls.get(item.control) != Some(who.owner.0 as i64)
                    || inventory.remove(&item.token)? != (id, item.group.clone()) { return None; }
                let mut updated = item.clone();
                let left = before - 1;
                let value = drain::rewrite(defs, &mut updated, left, false)?;
                let after = defs.describe(updated.group.get(8..)?)?;
                if value != i64::from(left) || after.custom_tint != state.custom_tint { return None; }
                edits.push((key, value));
                edits.push((history, (i64::from(step) << 32) | i64::from(before)));
                consumed.push(registry(item));
                if left == 0 {
                    edits.push((item.control, 0));
                } else {
                    if count + plan.outputs.len() >= materials::MAX_CARRIED
                        || inventory.insert(updated.token, (id, updated.group.clone())).is_some() { return None; }
                    retained = Some(id);
                    changed_spool = Some((id, updated));
                }
                continue;
            }
            if plan.measured == Some(id) {
                let mix = defs.measured_recipe(plan.recipe)?;
                let state = defs.describe(&item.group[8..])?;
                let (meal, _) = self.storage.observed_food(self, None, state.food?);
                let step = self.controls.revision(Control(28, id, 0)).checked_add(1)?;
                if ordinal != 1 || !(1..=16384).contains(&step)
                    || meal.frozen && !scoop || meal.burnt || meal.stage() == 2
                    || !mix.source(&state) || meal.cookable || !meal.thermal
                    || self.controls.get(item.control) != Some(who.owner.0 as i64)
                    || inventory.remove(&item.token)? != (id, item.group.clone()) { return None; }
                let remainder = meal.measured_remainder(mix.uses())?;
                if scoop {
                    edits.push((Control(127, first, 0), cold::words(id, meal)[0].1));
                    serving_source = Some(meal);
                }
                edits.push((Control(127, first, id), (step << 32) | i64::from(meal.hunger.to_bits())));
                edits.extend(portions::portion_edits(id, remainder));
                edits.extend(cold::words(id, meal));
                consumed.push(registry(item));
                if let Some(left) = remainder {
                    if count + plan.outputs.len() >= materials::MAX_CARRIED { return None; }
                    let mut updated = item.clone();
                    updated.portion(&state, left)?;
                    // C23 retains the original kind. Only the carried token and
                    // serialized portion reflect the lighter box.
                    let after = defs.describe(&updated.group[8..])?;
                    if after.food?.portion() != left.portion() || after.weight != left.mass(state.definition.weight)
                        || inventory.insert(updated.token, (id, updated.group.clone())).is_some() { return None; }
                    retained = Some(id);
                    opening.push((id, updated, left));
                } else {
                    edits.push((item.control, 0));
                }
                continue;
            }
            if plan.collect_seeds || plan.seed_pack.is_some() {
                let state = defs.describe(&item.group[8..])?;
                if self.controls.get(Control(28, id, 0)).is_some() { return None; }
                if let Some(prior) = state.food {
                    let (meal, _) = self.storage.observed_food(self, None, prior);
                    defs.check_seed_input(plan.recipe, ordinal, item.group[15], &state, Some(meal))?;
                    if meal.thermal {
                        edits.extend(cold::words(id, meal));
                        let mut closed = item.clone();
                        closed.portion(&state, meal)?;
                        opening.push((id, closed, meal));
                    }
                }
            }
            if plan.open_jar || plan.empty_tray || plan.inherit_age || plan.food_pack.is_some()
                || plan.serve_beans && ordinal == 1 || scoop && ordinal == 0 {
                let state = defs.describe(&item.group[8..])?;
                let prior = state.food?;
                let (meal, _) = self.storage.observed_food(self, None, prior);
                if plan.open_jar && (meal.frozen || !meal.preserves)
                    || scoop && (meal.stage() == 2 || meal.burnt)
                    || plan.empty_tray && meal.frozen
                    || plan.food_pack.is_some_and(|p| !p.allows(meal))
                    || self.controls.get(Control(28, id, 0)).is_some() { return None; }
                edits.extend(heater::progress(self, id, prior, meal));
                edits.extend(cold::words(id, meal));
                let mut closed = item.clone();
                closed.portion(&state, meal)?;
                opening.push((id, closed, meal));
            }
            inventory.remove(&item.token)?;
            consumed.push(registry(item));
            edits.push((item.control, 0));
            edits.push((Control(45, id, 0), receipt::pack(first, ordinal)));
        }
        // A consumed hand clears unless its first output inherits it.
        // Stage a single C24 value per slot, including two-handed holds.
        for (slot,hand) in hands.iter_mut().enumerate() {
            if let Some(id)=*hand {
                if plan.inherit_hand==Some(id) { *hand=Some(first); }
                else if plan.consume.contains(&id) && retained != Some(id) { *hand=None; }
            }
            if *hand!=prior_hands[slot] {
                edits.push((Control(24,who.owner.0 as i32,slot as i32),i64::from(hand.unwrap_or(0))));
            }
        }
        for (ordinal, &reg) in plan.outputs.iter().enumerate() {
            let id = ids.next()?;
            let requested = *plan.conditions.get(ordinal)?;
            let (mut item, condition) = if plan.unstack && defs.loot_definition(reg)?.dirty_strip() {
                treatment::dressing_output(defs, reg, id).filter(|(_, maximum)| *maximum == requested)?
            } else if let Some(case) = plan.drink_case.filter(|case| !case.packing()) {
                let fill = case.origin(&defs.loot_definition(reg)?.name)?;
                let opened = factory::instantiate_rolled(
                    defs, reg, id, requested, 0., 0., None, Some(fill), false, None, None, None, None, None,
                )?;
                case.check_drink(&defs.describe(&opened.0.group[8..])?)?;
                edits.push((Control(53, id, 0), fill));
                opened
            } else if plan.water_ration
                || defs.cake_recipe(plan.recipe) && ordinal == 1
                || plan.jar_pack && matches!(defs.loot_definition(reg)?.name.as_str(), "EmptyJar" | "JarCrafted")
            {
                let mut empty = factory::instantiate_rolled(
                    defs, reg, id, requested, 0., 0., None, Some(0), false, None, None, None, None, None,
                )?;
                if plan.water_ration { water::open_ration(defs, &mut empty.0)?; }
                edits.push((Control(53, id, 0), 0));
                empty
            } else {
                factory::instantiate(defs, reg, id, Some(requested), self.clock.food_time().1, 0.)?
            };
            if item.bag.is_some() != (plan.sack == Some(reg)) || item.control.2 < definitions::ORDINARY
                && !(plan.unpack_box && matches!(item.control.2, materials::BATTERY | materials::BULB))
            {
                return None;
            }
            if item.control.2 >= food::FOOD {
                let meal = defs.describe(&item.group[8..])?.food?;
                if !(meal.empty_tin && plan.outputs.len() == 1 || plan.unpack_box && meal.whole_medicine()
                    || plan.inherit_age && plan.outputs.len() == 1 && !meal.cant_eat && meal.empty_vessel().is_none()
                    || scoop && plan.outputs.len() == 1 && meal.melt == Some("Base.ConeIcecreamMelted")
                    || (plan.serve_beans || plan.measured.is_some()) && plan.outputs.len() == 1 && meal.empty_vessel() == Some("Base.Bowl")
                    || defs.cake_recipe(plan.recipe) && ordinal == 0 && plan.outputs.len() == 2 && meal.name_cake
                    || plan.open_jar && ordinal == 0 && meal.empty_jar && plan.outputs.len() == 2
                    || plan.food_pack.is_some() && !meal.cant_eat && !meal.unserved()
                    || plan.collect_seeds && meal.planting_seed()
                    || plan.seed_pack == Some(false) && ordinal < 5 && meal.planting_seed()
                    || plan.carton == Some(false) && meal.packaged && meal.cant_eat && plan.outputs.len() == 6)
                {
                    return None;
                }
                edits.push((Control(29, id, 0), i64::from(meal.last.to_bits())));
            }
            if plan.sack == Some(reg) {
                if ordinal + 1 != plan.outputs.len() || item.bag.as_ref()?.contents().next().is_some() {
                    return None;
                }
                if plan.outputs.len() == 1 { stamp_sack(defs, plan.recipe, &consumed, &mut item)?; }
                edits.push((bags::marker(id), 1));
            } else if let Some(source) = serving_source {
                defs.stamp_handcraft(plan.recipe, &consumed, &mut item.group)?;
                let state = defs.describe(&item.group[8..])?;
                let food = state.food?.scooped(source)?;
                item.portion(&state, food)?;
                if defs.kind(&item.group[8..]) != Some(item.control.2) { return None; }
                edits.extend(cold::words(id, food));
            } else if plan.inherit_age {
                let [(_, _, a), (_, _, b)] = opening.as_slice() else { return None; };
                defs.stamp_handcraft(plan.recipe, &consumed, &mut item.group)?;
                let state = defs.describe(&item.group[8..])?;
                let food = state.food?.combined_age([*a, *b])?;
                item.portion(&state, food)?;
                if defs.kind(&item.group[8..]) != Some(item.control.2) { return None; }
                edits.extend(cold::words(id, food));
            } else if plan.serve_beans {
                let [(_, _, source)] = opening.as_slice() else { return None; };
                defs.stamp_handcraft(plan.recipe, &consumed, &mut item.group)?;
                let state = defs.describe(&item.group[8..])?;
                let fresh = state.food?;
                let food = fresh.served_beans(*source)?;
                item.portion(&state, food)?;
                if defs.kind(&item.group[8..]) != Some(item.control.2) { return None; }
                edits.extend(heater::progress(self, id, fresh, food));
                edits.extend(cold::words(id, food));
            } else if plan.food_pack == Some(recipes::FoodPack::Baked) && ordinal == 6 {
                // The empty metal tray has no food clocks or cooking progress.
                if plan.outputs.len() != 7 || defs.describe(&item.group[8..])?.food.is_some() {
                    return None;
                }
            } else if let Some(kind) = plan.food_pack {
                let [(_, _, source)] = opening.as_slice() else { return None; };
                let state = defs.describe(&item.group[8..])?;
                let food = kind.serving(*source, state.food?, ordinal)?;
                item.portion(&state, food)?;
                if defs.kind(&item.group[8..]) != Some(item.control.2) { return None; }
                edits.extend(cold::words(id, food));
            } else if plan.open_jar && ordinal == 0 {
                let [(_, _, source)] = opening.as_slice() else { return None; };
                let food = defs.stamp_open_jar(plan.recipe, *consumed.first()?, *source, &mut item.group)?;
                if defs.kind(&item.group[8..]) != Some(item.control.2) { return None; }
                edits.extend(cold::words(id, food));
            } else if defs.knit_recipe(plan.recipe) {
                let [yarn] = plan.consume.as_slice() else { return None; };
                let source = self.storage.materials.get(yarn)?;
                defs.stamp_doily(plan.recipe, source.group.get(8..)?, &mut item.group)?;
                if defs.kind(&item.group[8..]) != Some(item.control.2) { return None; }
            } else if plan.outputs.len() == 1 && !plan.water_ration && plan.unseal.is_none() {
                defs.stamp_handcraft(plan.recipe, &consumed, &mut item.group)?;
                if defs.kind(&item.group[8..]) != Some(item.control.2) {
                    return None;
                }
            }
            if plan.inherit_favorite {
                fields::inherit_favorite(defs,&mut item,&mut edits)?;
            }
            if inventory
                .insert(item.token, (id, item.group.clone()))
                .is_some()
            {
                return None;
            }
            edits.extend([
                (Control(25, id, i32::from(reg)), i64::from(condition)),
                (Control(46, id, 0), receipt::pack(first, ordinal)),
                (item.control, who.owner.0 as i64),
            ]);
            products.push((id, item));
        }
            products.extend(changed_spool);
            for (id, closed, _) in opening { products.push((id, closed)); }
        let profile = self.records.get(&who.owner)?.profile.as_ref()?;
        can_receive(&profile.body, &inventory, hands, true)?;
        Some(Changes {
            products,
            edits,
            hands,
            inventory,
        })
    }
}
impl Host<'_> {
    // The magazine is a reference, never a consumed ingredient or a grant
    // of knowledge. A copied recipe ID alone is not evidence of possession.
    fn recipe_reference(
        &self,
        p: &Peer,
        who: Identity,
        body: &[u8],
        id: i32,
        name: &str,
        meta: Option<&str>,
    ) -> Option<[i64; 4]> {
        let w = &self.world;
        let item = w.storage.materials.get(&id)?;
        if !p.known_keys.contains(&id)
            || w.storage.parents.contains_key(&id)
            || w.controls.get(item.control) != Some(who.owner.0 as i64)
        {
            return None;
        }
        let state = reading::readable(item, &w.pack.items)?;
        let book = state.book?;
        if book.pages != -1
            || !book
                .recipes
                .as_ref()?
                .iter()
                .any(|key| key == name || Some(key.as_str()) == meta)
        {
            return None;
        }
        let pictures = state
            .definition
            .tags
            .iter()
            .any(|tag| tag == "base:picturebook");
        // tooDarkToRead is a local-player predicate. The server checks
        // literacy against the same profile used to gate recipe knowledge.
        self.survival.reading_position(
            who.owner,
            p.link,
            body,
            &format!("Base.{}", state.definition.name),
            &book,
            pictures,
        )?;
        Some(
            [
                item.control,
                Control(27, id, 0),
                Control(30, id, 0),
                Control(35, id, 0),
            ]
            .map(|key| w.controls.revision(key)),
        )
    }

    fn craft_binding(&self, i: usize, r: &Request) -> Option<Binding> {
        let w = &self.world;
        let p = &self.live[i];
        let Phase::Active { admission, .. } = p.phase else {
            return None;
        };
        let who = p.active()?;
        if p.overflow
            || w.inventory.is_some()
            || self.trade.active_for(p.link)
            || self.fleet.occupied(p.link).is_some()
            || p.transactions.busy()
            || !meals::delivered(p)
        {
            return None;
        }
        let body = &w.records.get(&who.owner)?.profile.as_ref()?.body;
        let name = r.full.strip_prefix("Base.")?;
        let measured = recipes::MeasuredRecipe::from_name(name).is_some();
        let meta = w.pack.items.craft_meta(&r.full);
        let knows = |key: &str| self.survival.knows_handcraft(who.owner, p.link, body, key);
        let learned = knows(name)?
            || match meta {
                Some(key) => knows(key)?,
                None => false,
            };
        let mut revisions = Vec::with_capacity(2 + r.ids.len() * 2);
        if let Some(id) = r.reference {
            revisions.extend(self.recipe_reference(p, who, body, id, name, meta)?);
        }
        for slot in 0..2 {
            revisions.push(w.controls.revision(Control(24, who.owner.0 as i32, slot)));
        }
        let plan = w.pack.items.plan_handcraft(
            &r.full,
            &r.ids,
            |id| {
                let item = w.storage.materials.get(&id)?;
                if !p.known_keys.contains(&id)
                    || w.storage.parents.contains_key(&id)
                    || w.controls.get(item.control) != Some(who.owner.0 as i64)
                    || item.bag.is_some()
                    || item.control.2 < definitions::ORDINARY
                        && !(item.control.2 == materials::BATTERY && r.full == "Base.InsertBattery")
                    || w.controls.get(Control(28, id, 0)).is_some()
                        && !(measured && r.ids.last() == Some(&id))
                    || w.controls.get(Control(45, id, 0)).is_some()
                {
                    return None;
                }
                revisions.push(w.controls.revision(item.control));
                revisions.push(w.controls.revision(Control(27, id, 0)));
                revisions.push(w.controls.revision(Control(33, id, 0)));
                revisions.push(w.controls.revision(Control(104, id, 0)));
                revisions.push(w.controls.revision(Control(105, id, 0)));
                if measured {
                    for tag in [28, 62, 63] { revisions.push(w.controls.revision(Control(tag, id, 0))); }
                }
                if measured || recipes::PowderMilk::from_name(name).is_some() || matches!(name, "PutJarsInBox" | "MakeBowlOfBeans") {
                    let state = w.pack.items.describe(item.group.get(8..)?)?;
                    if state.fluid.is_some() {
                        revisions.push(w.controls.revision(Control(54, id, 0)));
                        revisions.push(state.refill_slots().try_fold(
                            w.controls.revision(Control(54, id, 1)), |total, slot| {
                                total.checked_add(w.controls.revision(Control(54, id, i32::from(slot))))
                            }
                        )?);
                    }
                }
                Some(&item.group[8..])
            },
            |name| {
                self.survival
                    .skills(who.owner)?
                    .find_map(|(skill, _, level)| (skill == name).then_some(level))
            },
            learned,
            r.reference.is_some(),
        )?;
        if !r.sizes.is_empty() && r.sizes != plan.sizes || r.eat != 0 && !plan.open_and_eat {
            return None;
        }
        Some(Binding {
            admission,
            plan,
            revisions,
        })
    }

    pub(in crate::server) fn handcraft_request(
        &mut self,
        i: usize,
        f: &[u8],
        ms: u64,
    ) -> io::Result<bool> {
        let Some(who) = self.live[i].active() else {
            return Ok(false);
        };
        let online = who.online();
        if let [134, 0, 121 | 122, tx, 0, 0, 0] = f
            && self.live[i]
                .handcraft
                .pending
                .as_ref()
                .is_some_and(|w| w.request.tx == *tx)
        {
            self.live[i].cancel_handcraft(false);
            return Ok(true);
        }
        let [134, 0, 122, tx, 1, 0, 0, tail @ ..] = f else {
            return Ok(false);
        };
        let mut b = tail;
        if stock::text(&mut b, 64) != Some(b"ISHandcraftAction") {
            return Ok(false);
        }
        let p = &mut self.live[i];
        let Some(r) = wire::parse(*tx, online, b) else {
            p.notify(wire::reply(*tx, online, 0, 0));
            return Ok(true);
        };
        if let Some((old, done)) = p.handcraft.recent.iter().find(|(old, _)| old.tx == r.tx) {
            let state = if *done && old == &r { 3 } else { 0 };
            p.notify(wire::reply(*tx, online, state, 0));
            return Ok(true);
        }
        if let Some(work) = &p.handcraft.pending
            && work.request.tx == r.tx
        {
            if work.request != r {
                p.cancel_handcraft(true);
            }
            return Ok(true);
        }
        if p.out.len() < 64 && self.craft_binding(i, &r).is_some() {
            self.interrupt_meal(i, ms, true)?;
        }
        let pending = self.craft_binding(i, &r).and_then(|binding| {
            if self.live[i].out.len() >= 64 {
                return None;
            }
            let duration = self
                .survival
                .meal_duration(who.owner, u64::from(binding.plan.duration) * 20)?;
            if duration == 0 {
                return None;
            }
            self.world.craft_image(who, &binding.plan)?;
            Some(Pending {
                request: r.clone(),
                binding,
                duration,
                due: None,
                expires: ms.saturating_add(MAX_WAIT),
            })
        });
        let p = &mut self.live[i];
        if let Some(work) = pending {
            p.cancel_clothing();
            p.cancel_action(true);
            p.cancel_reading(true);
            p.cancel_consolidation(true);
            p.cancel_handcraft(true);
            p.climb = None;
            p.notify(wire::reply(*tx, online, 2, work.duration));
            p.handcraft.pending = Some(work);
        } else {
            p.handcraft.remember(r, false);
            p.notify(wire::reply(*tx, online, 0, 0));
        }
        Ok(true)
    }
    pub(in crate::server) fn advance_handcraft(&mut self, ms: u64) -> io::Result<()> {
        for i in 0..self.live.len() {
            let p = &self.live[i];
            let Some(work) = p.handcraft.pending.as_ref() else {
                continue;
            };
            if p.active().is_none() || p.overflow || ms >= work.expires {
                self.live[i].cancel_handcraft(true);
                continue;
            }
            if work.due.is_none_or(|due| ms < due)
                || p.out.len()+8+work.binding.plan.kept.len()>MAX_NOTIFICATIONS {
                continue;
            }
            if self.craft_binding(i, &work.request).as_ref() != Some(&work.binding)
                || !self.commit_handcraft(i)?
            {
                self.live[i].cancel_handcraft(true);
            }
        }
        Ok(())
    }
    fn commit_handcraft(&mut self, i: usize) -> io::Result<bool> {
        let p = &mut self.live[i];
        let who = p.active().ok_or_else(invalid)?;
        let work = p.handcraft.pending.as_ref().ok_or_else(invalid)?;
        let plan = &work.binding.plan;
        let w = &mut self.world;
        let mut rng = loot::Random::new();
        let mut drawn;
        let plan = if plan.mystery.is_empty() { plan } else {
            let index = rng.below(plan.mystery.len() as u32)? as usize;
            let selected = plan.mystery[index];
            let Some(d) = w.pack.items.loot_definition(selected) else { return Ok(false); };
            drawn = plan.clone();
            drawn.outputs = vec![selected];
            drawn.conditions = vec![d.maximum];
            &drawn
        };
        let Some(mut change) = w.craft_image(who, plan) else {
            return Ok(false);
        };
        // Opening and other retained-tool rolls happen once after the final
        // admission. Stage the item fields in the same transaction as outputs.
        for &(id, chance) in &plan.wear {
            if rng.below(chance)? != 0 { continue; }
            let Some(mut tool) = w.storage.materials.get(&id).cloned() else { return Ok(false); };
            if fields::wear_tool(&w.pack.items, &w.controls, &mut tool, &mut change.edits).is_none() {
                return Ok(false);
            }
            let Some((key, bytes)) = change.inventory.get_mut(&tool.token) else { return Ok(false); };
            if *key != id { return Ok(false); }
            bytes.clone_from(&tool.group);
            change.products.push((id, tool));
        }
        let announcement = plan.announcement.as_ref().map(|kind| {
            wire::say_text(who.online(), kind, w.pack.assets.settings.translations.as_deref())
        }).transpose()?;
        let followup = if !plan.mystery.is_empty() {
            let Some((id, _)) = change.products.first().filter(|_| plan.outputs.len() == 1) else {
                return Ok(false);
            };
            Some(wire::open_mystery_can(*id))
        } else if work.request.eat != 0 && self.survival.can_eat(who.owner, p.link) {
            let Some((id, _)) = change.products.first().filter(|_| plan.outputs.len() == 1) else {
                return Ok(false);
            };
            Some(wire::open_and_eat(who.online(), *id, work.request.eat))
        } else {
            None
        };
        let hands_changed = materials::held(&w.controls, who.owner) != change.hands
            || change.products.iter().any(|(id, _)| {
                change.hands.contains(&Some(*id))
                    && (plan.measured == Some(*id) || plan.spool == Some(*id) || plan.powder.is_some()
                        || plan.unseal.is_some() && plan.kept.get(1) == Some(id)
                        || plan.wear.iter().any(|(tool, _)| tool == id))
            });
        // Re-admission has already compared both hand revisions,
        // the holder, preference overlays and drain receipts.
        // Build the packet bodies before changing the profile.
        let mut tool_fields=Vec::with_capacity(plan.kept.len());
        // An existing item keeps its ID and hand slot. The membership delta
        // carries only additions and removals, so publish the remainder too.
        if let Some(id) = plan.measured
            && let Some((_, item)) = change.products.iter().find(|(key, _)| *key == id)
        {
            let Some(state) = w.pack.items.describe(&item.group[8..]) else { return Ok(false); };
            let Some(meal) = state.food else { return Ok(false); };
            let Some(frame) = fields::serving_frame(who.online(), id, &state) else { return Ok(false); };
            tool_fields.push(frame);
            tool_fields.push(portions::food_stats(who.online(), id, &state, meal));
        }
        if let Some(id) = plan.spool.or_else(|| plan.powder.and_then(|_| plan.consume.first().copied()))
            && let Some((_, item)) = change.products.iter().find(|(key, _)| *key == id)
        {
            let Some(state) = w.pack.items.describe(&item.group[8..]) else { return Ok(false); };
            let Some(frame) = drain::stats(who.online(), id, &state) else { return Ok(false); };
            tool_fields.push(frame);
        }
        let mut equipped=Vec::new();
        for &id in &plan.kept {
            let Some(item) = change.products.iter().find_map(|(key, record)| (*key == id).then_some(record))
                .or_else(|| w.storage.materials.get(&id)) else { return Ok(false); };
            let Some(state)=w.pack.items.describe(&item.group[8..]) else {return Ok(false);};
            let Some(frame) = (if plan.cell_ejection.is_some() {
                drain::stats(who.online(), id, &state)
            } else {
                fields::serving_frame(who.online(), id, &state)
            }) else { return Ok(false); };
            tool_fields.push(frame);
            if change.hands.contains(&Some(id)) && state.definition.drain.is_some_and(|d|d.switch) {
                equipped.push(drain::activation(who.online(),id,state.activated,state.uses));
            }
        }
        let profile = w
            .records
            .get_mut(&who.owner)
            .and_then(|r| r.profile.as_mut())
            .ok_or_else(invalid)?;
        let Some((body, publish)) = self.survival.prepare_handcraft_xp(
            who,
            &profile.body,
            &work.request.full,
            &plan.xp,
            &self.rates,
            &w.pack.items,
        ) else {
            return Ok(false);
        };
        let awards = !plan.xp.is_empty();
        if can_receive(&body, &change.inventory, change.hands, true).is_none()
            || !w.controls.try_set_with_character(
                w.app.store(),
                &change.edits,
                Some((who.owner, profile.body.as_slice(), body.as_slice())),
            )?
        {
            return Ok(false);
        }
        profile.body = body;
        w.storage.materials.extend(change.products);
        w.sync_issued(p);
        for frame in tool_fields {p.notify(frame);}
        publish(p);
        if let Some(command) = followup {
            p.notify(command);
        }
        let work = p.handcraft.pending.take().ok_or_else(invalid)?;
        p.notify(wire::reply(work.request.tx, who.online(), 3, 0));
        p.handcraft.remember(work.request, true);
        if hands_changed {
            w.publish_hands(who, &mut self.live);
        }
        for frame in equipped {self.publish_activation(i,frame);}
        if awards && let Some(frame) = self.survival.perks(who) {
            self.broadcast(i, &frame);
        }
        if let Some(message) = announcement
            && let Some((_, position, _)) = self.world.viewer(&self.live[i])
        {
            self.send_to_clients(None, Some(position), &message);
        }
        Ok(true)
    }
}
