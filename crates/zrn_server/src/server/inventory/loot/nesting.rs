//! Draw a bounded physical tree before allocating IDs or changing a page.
//! The capacity ceiling of each child includes every containing inventory.
use super::*;

pub(super) struct Attempt<'a> {
    picker: &'a Picker,
    defs: &'a Definitions,
    home_tapes: &'a std::collections::BTreeSet<i16>,
    limit: usize,
    budget: usize,
    laundry: bool,
    region: Option<&'a str>,
    time: f32,
    age: f32,
    clock: &'a clock::Clock,
    climate: Option<food::Climate>,
    pub(super) rng: Random,
    pub(super) result: Draw,
}

pub(super) struct Target {
    parent: Option<Parent>,
    depth: usize,
    slots: usize,
    maps: usize,
    ceiling: u64,
    max_size: u64,
    acceptance: definitions::Acceptance,
}
impl Target {
    pub(super) fn site(capacity: u64, slots: usize) -> Self {
        Self {
            parent: None,
            depth: 0,
            slots,
            maps: 0,
            ceiling: capacity,
            max_size: u64::MAX,
            acceptance: definitions::Acceptance::Any,
        }
    }
    fn inner(&self, spec: definitions::BagSpec, index: usize, before: u64, weight: u64) -> Self {
        Self {
            parent: Some(Parent::Generated(index)),
            depth: self.depth + 1,
            slots: storage::BAG_SLOTS,
            maps: 0,
            ceiling: self
                .ceiling
                .min(before.saturating_add(self.max_size))
                .min(weight + u64::from(spec.capacity) * 1000),
            max_size: if spec.size == 0 {
                u64::MAX
            } else {
                u64::from(spec.size)
            },
            acceptance: spec.acceptance,
        }
    }
}

pub(super) struct Context {
    pub(super) shop: bool,
    pub(super) clear_bags: bool,
    pub(super) fill: bool,
    pub(super) density: f32,
}
impl Context {
    // Fresh inventory containers have no source grid. They don't inherit
    // the furniture's zombie intensity or distribution's shop status.
    const INSIDE: Self = Self {
        shop: false,
        clear_bags: false,
        fill: true,
        density: 0.,
    };
}

impl Picker {
    pub(in crate::server::inventory) fn admits_issue(&self, site: Site, number: i64) -> bool {
        if definitions::book_receipt(number) { return true; }
        let Ok(number) = u8::try_from(number) else {
            return false;
        };
        if number > definitions::Edition::FIXED_BASE {
            // Exact publication and issue are checked against the creation ID.
            return number <= 38;
        }
        self.geography.region(site.tile).is_some_and(|region| {
            definitions::Edition::regional(region)
                .iter()
                .any(|edition| edition.range().contains(&number))
        })
    }
}

fn regional_issue(region: &str, latest: bool, rng: &mut Random) -> io::Result<u8> {
    let papers = definitions::Edition::regional(region);
    let issues = rng.choose_from(papers)?.range();
    let drawn = issues.start + rng.below(issues.len() as u32)? as u8;
    Ok(if latest { issues.end - 1 } else { drawn })
}

pub(in crate::server::inventory) fn fixed_issue(
    edition: definitions::Edition, rng: &mut Random,
) -> io::Result<u8> {
    let issues = edition.range();
    Ok(definitions::Edition::FIXED_BASE + issues.start + rng.below(issues.len() as u32)? as u8)
}

impl<'a> Attempt<'a> {
    pub(super) fn new(picker: &'a Picker, w: &'a WorldHost<'_>, limit: usize, site: Site) -> Self {
        Self {
            picker,
            defs: &w.pack.items,
            home_tapes: &w.storage.home_tapes,
            limit,
            // Bound aggregate work even if a chain of never-empty inventories
            // continually drops all its children and frees its slots.
            budget: 4_000_000,
            laundry: matches!(site.kind, "clothingwasher" | "clothingdryer"),
            region: picker.geography.region(site.tile),
            time: picker.rules.diminished(w.clock.age_seconds()),
            age: w.clock.ambient_food_age(),
            clock: &w.clock,
            climate: w.storage.loot_climate(w, site),
            rng: Random::new(),
            result: Draw::default(),
        }
    }
    pub(super) fn run(
        &mut self,
        roll: &Roll,
        target: &mut Target,
        context: Context,
    ) -> io::Result<()> {
        // The top-level picker retains the Empty suffix flag for the rest
        // of this invocation. The nested picker resets it for each entry.
        let mut empty = false;
        for _ in 0..roll.count {
            for item in &roll.items {
                empty = item.empty_alias || target.parent.is_none() && empty;
                if target.slots == 0 || self.result.items.len() == self.limit || self.budget == 0 {
                    return Ok(());
                }
                self.budget -= 1;
                let chance = item.threshold + if item.density { context.density } else { 0. };
                if self.rng.below(10000)? as f32 >= chance * self.time {
                    continue;
                }
                let before = self.result.weight;
                let d = self
                    .defs
                    .loot_definition(item.registry)
                    .ok_or_else(invalid)?;
                // The wallet and keyring predicates consume just the registry.
                if before + item.capacity > target.ceiling
                    || item.capacity > target.max_size
                    || d.bag.is_some() && target.depth >= 16
                    || !self
                        .defs
                        .accepts(target.acceptance, &item.registry.to_be_bytes())
                {
                    return Ok(());
                }
                if d.family == "map" && target.parent.is_some() {
                    if roll.max_map > 0 && target.maps >= roll.max_map {
                        if roll.only_one {
                            return Ok(());
                        }
                        continue;
                    }
                    target.maps += 1;
                }
                let age = match (self.climate, d.food) {
                    (Some(unit), Some(meal)) => meal.auto_cold(self.clock, unit).age,
                    _ => self.age,
                };
                let mut spawn = roll.spawn(
                    item,
                    d,
                    target.parent,
                    context.shop,
                    self.laundry,
                    age,
                    &mut self.rng,
                )?;
                let mut end_roll = roll.only_one;
                if d.home_video() {
                    let home = self.defs.draw_home(&mut self.rng)?.filter(|index| {
                        !self.home_tapes.contains(index)
                            && !self
                                .result
                                .items
                                .iter()
                                .any(|s| s.recording == Some(*index))
                    });
                    if let Some(index) = home {
                        spawn.recording = Some(index);
                    } else {
                        // The stock picker makes one attempt at a unique
                        // tape. A miss replaces it and ends only this roll.
                        let (registry, retail) =
                            self.defs.loot_item("Base.VHS_Retail").ok_or_else(invalid)?;
                        if !self
                            .defs
                            .accepts(target.acceptance, &registry.to_be_bytes())
                        {
                            return Ok(());
                        }
                        spawn.registry = registry;
                        spawn.recording = Some(self.defs.draw_recording(retail, &mut self.rng)?);
                        end_roll = true;
                    }
                } else if d.media_category.is_some() {
                    spawn.recording = Some(self.defs.draw_recording(d, &mut self.rng)?);
                } else if self.defs.has_volumes(item.registry) {
                    spawn.issue=Some(self.defs.draw_volume(item.registry,&mut self.rng)?);
                } else if d.loot.newspaper {
                    // The creation callback precedes the regional override.
                    spawn.issue = self.defs.initial_issue(d, &mut self.rng)?.map(i64::from);
                    if d.tagged("base:regional") {
                        let Some(region) = self.region else { continue };
                        spawn.issue = Some(i64::from(regional_issue(
                            region,
                            d.tagged("base:newspaper_new"),
                            &mut self.rng,
                        )?));
                    }
                }
                let mass = if let Some(spec) = &d.fluid {
                    let fill = spec.draw(empty, &mut self.rng)?;
                    spawn.fluid = Some(fill);
                    spec.initial_mass(fill,d.weight).ok_or_else(invalid)?
                } else {
                    match (d.drain, spawn.uses, spawn.remaining) {
                        (Some(drain), Some(n), _) => drain.mass(d.weight, n),
                        (_, _, Some(f)) => f.mass(d.weight),
                        _ => d.weight,
                    }
                };
                if before + u64::from(mass) > target.ceiling || u64::from(mass) > target.max_size {
                    return Ok(());
                }
                let index = self.result.items.len();
                self.result.weight += u64::from(mass);
                self.result.items.push(spawn);
                target.slots -= 1;
                if let Some(spec) = d.bag
                    && (!context.clear_bags || d.tagged("base:alwayshasstuff"))
                {
                    let mut inner = target.inner(spec, index, before, self.result.weight);
                    let events = self.result.bag_fills.len();
                    // A site can hold several full trees. Every descendant
                    // consumes room in this bag and all its containing bags.
                    let limit = self.limit;
                    self.limit = limit.min(index + 1 + storage::BAG_SLOTS);
                    let keep = self.fill_bag(&mut inner, item.registry, d, roll, &context)?;
                    self.limit = limit;
                    if !keep {
                        self.result.items.truncate(index);
                        self.result.bag_fills.truncate(events);
                        self.result.weight = before;
                        target.slots += 1;
                    }
                }
                if end_roll {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
    // The pass over a body's existing bags calls the internal non-junk
    // roll directly. Its additions count against both the old bag's free
    // space and the body's remaining capacity before the next bag rolls.
    pub(super) fn original_bag(&mut self, bag: &OriginalBag, capacity: u64) -> io::Result<()> {
        let custom = self.picker.corpse_bag_override(self.defs, bag.registry);
        let roll = if let Some(override_roll) = custom.as_deref() {
            override_roll
        } else {
            let dist = self.picker.bags.get(&bag.registry).ok_or_else(invalid)?;
            if !self.rng.one_in(dist.fill_rand as i32)? {
                return Ok(());
            }
            &dist.regular
        };
        let parent = Parent::Original(bag.id);
        let mut target = Target {
            parent: Some(parent),
            depth: 1,
            slots: bag.slots,
            maps: bag.maps,
            ceiling: capacity.min(self.result.weight + bag.room),
            max_size: bag.max_size,
            acceptance: bag.acceptance,
        };
        let limit = self.limit;
        self.limit = limit.min(self.result.items.len() + bag.remaining_tree);
        self.run(roll, &mut target, Context::INSIDE)?;
        self.limit = limit;
        self.result.bag_fills.push((parent, custom));
        Ok(())
    }
    fn named(&mut self, dist: &Distribution, target: &mut Target) -> io::Result<()> {
        // Bag distributions use the reverse order to furniture.
        self.run(&dist.regular, target, Context::INSIDE)?;
        if let Some(junk) = &dist.junk {
            self.run(junk, target, Context::INSIDE)?;
        }
        self.result
            .bag_fills
            .push((target.parent.ok_or_else(invalid)?, None));
        Ok(())
    }
    fn fill_bag(
        &mut self,
        target: &mut Target,
        registry: u16,
        d: &definitions::Definition,
        roll: &Roll,
        context: &Context,
    ) -> io::Result<bool> {
        let Parent::Generated(index) = target.parent.ok_or_else(invalid)? else {
            return Err(invalid());
        };
        let named = self.picker.bags.get(&registry);
        // ItemSpawner first fills a created bag by type. The picker can then
        // append a distribution override or perform another named fill.
        if let Some(dist) = named {
            self.named(dist, target)?;
        }
        if context.shop {
            return Ok(true);
        }
        if let Some(custom) = &roll.bags
            && !d.tagged("base:bagsfillexception")
        {
            self.run(custom, target, Context::INSIDE)?;
            // This overload dispatches the override distribution,
            // not the child's inventory. Roll back both event types
            // together if the enclosing candidate is rejected.
            self.result.bag_fills.push((
                Parent::Generated(index),
                Some(std::sync::Arc::clone(custom)),
            ));
        } else if let Some(dist) = named
            && context.fill
            && (target.depth > 1 || self.rng.one_in(dist.fill_rand as i32)?)
        {
            self.named(dist, target)?;
            if d.tagged("base:neverempty") && self.result.items.len() == index + 1 {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
