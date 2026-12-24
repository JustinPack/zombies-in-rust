//! One consumed packaged food and at most one retained ordinary opener.
//! The selected output must be explicit in the bound stock declaration.
use super::*;

#[derive(Default)]
pub(super) struct Opening {
    output_line: Option<String>,
    results: Vec<u16>,
    input_map: Option<String>,
    output_map: Option<String>,
    mapper: Option<String>,
    direct: Option<u16>,
    mapped: BTreeMap<u16, u16>,
}

fn item(defs: &Definitions, name: &str) -> Option<u16> {
    let key = name.strip_prefix("Base.")?;
    let (id, d) = defs.loot_item(name)?;
    (d.name == key && d.simple && !d.hidden && d.food?.canned).then_some(id)
}

// The sealed fruit beverage has no OpeningRecipe field. Both its
// membership in OpenCannedFood and its exact mapped result are explicit.
fn sealed(defs: &Definitions, id: u16, recipe: &str) -> Option<bool> {
    let d = defs.loot_definition(id)?;
    let food = d.food?;
    Some(food.opening_recipe == Some(recipe)
        || defs.stock_loot && recipe == "OpenUnlabeledCan"
            && d.name == "MysteryCan" && food.unopened_can()
        || defs.stock_loot && recipe == "OpenWaterRationCan"
            && d.name == "WaterRationCan" && food.unopened_can()
        || defs.stock_loot && recipe == "OpenCannedFood"
            && d.name == "CannedFruitBeverage" && food.unopened_can())
}

impl Opening {
    pub(super) fn inputs(
        &mut self,
        recipe: &mut Recipe,
        data: &mut &str,
        defs: &Definitions,
        name: &str,
    ) -> Option<()> {
        if !recipe.inputs.is_empty() || self.output_map.is_some() || self.direct.is_some() {
            return None;
        }
        loop {
            let (line, end) = token(data)?;
            if (line, end) == ("", b'}') {
                return (!recipe.inputs.is_empty()).then_some(());
            }
            let mut words = line.split_ascii_whitespace();
            if end != b','
                || words.next()? != "item"
                || words.next()? != "1"
                || recipe.inputs.len() >= 2
            {
                return None;
            }
            let list = words.next()?;
            let mut keep = None;
            let mut mapper = None;
            let mut count = false;
            let mut wear = 0;
            let mut hand_prop = false;
            for word in words {
                match word {
                    "mode:keep" if keep.is_none() => keep = Some(true),
                    "mode:destroy" | "mode:use" if keep.is_none() => keep = Some(false),
                    "flags[ItemCount]" if !count => count = true,
                    "flags[MayDegradeLight]" if wear == 0 => wear = 3,
                    "flags[Prop2;DontPutBack]" if !hand_prop => hand_prop = true,
                    _ if mapper.is_none() => {
                        let id = word.strip_prefix("mappers[")?.strip_suffix(']')?;
                        if !identifier(id) {
                            return None;
                        }
                        mapper = Some(id.to_owned());
                    }
                    _ => return None,
                }
            }
            let keep = keep.unwrap_or(false);
            if recipe.inputs.iter().any(|s| s.keep == keep)
                || keep && hand_prop || !keep && wear != 0
            {
                return None;
            }
            let mut choices = Vec::new();
            if keep {
                if mapper.is_some() || !matches!(list, "[Base.TinOpener]" | "tags[base:canopener]")
                {
                    return None;
                }
                let id = registry(defs, "Base.TinOpener")?;
                if !defs
                    .loot_definition(id)?
                    .tags
                    .iter()
                    .any(|tag| tag == "base:canopener")
                {
                    return None;
                }
                choices.push(id);
                if list == "tags[base:canopener]" && defs.stock_loot {
                    // A compact can opener is another stock Cooking tool.
                    // Retain the actual item ID and its own condition.
                    for (reg, tool) in defs.scripts() {
                        if reg != id && tool.category == "Cooking" && tool.family == "normal"
                            && tool.tags.iter().any(|t| t == "base:canopener")
                            && registry(defs, &format!("Base.{}", tool.name)) == Some(reg)
                        { choices.push(reg); }
                    }
                    choices[1..].sort_unstable();
                }
            } else {
                let raw = list.strip_prefix('[')?.strip_suffix(']')?;
                for ty in raw.split(';') {
                    let id = item(defs, ty)?;
                    if choices.len() >= 32
                        || choices.contains(&id)
                        || !sealed(defs, id, name)?
                    {
                        return None;
                    }
                    choices.push(id);
                }
                self.input_map = mapper;
            }
            recipe.push_line(defs, line, 1, true, choices.iter().copied())?;
            recipe.inputs.push(Slot {
                choices: choices.into(),
                keep,
                damaged: None,
                allow_favorite: keep,
                allow_destroyed: false,
                wear,
                same_kind: false,
            });
            recipe.sizes.push(1);
        }
    }

    pub(super) fn outputs(&mut self, data: &mut &str, defs: &Definitions) -> Option<()> {
        if self.output_map.is_some() || self.direct.is_some() {
            return None;
        }
        let (line, b',') = token(data)? else {
            return None;
        };
        let mut words = line.split_ascii_whitespace();
        if words.next()? != "item" || words.next()? != "1" {
            return None;
        }
        let output = words.next()?;
        self.output_line = Some(line.to_owned());
        if let Some(key) = output.strip_prefix("mapper:") {
            if !identifier(key) {
                return None;
            }
            self.output_map = Some(key.to_owned());
        } else {
            self.direct = Some(item(defs, output)?);
        }
        (words.next().is_none() && token(data)? == ("", b'}')).then_some(())
    }

    pub(super) fn mapper(
        &mut self,
        header: &str,
        data: &mut &str,
        defs: &Definitions,
    ) -> Option<()> {
        let key = header.strip_prefix("itemMapper ")?.trim();
        if self.mapper.is_some() || !identifier(key) {
            return None;
        }
        self.mapper = Some(key.to_owned());
        loop {
            let (line, end) = token(data)?;
            if (line, end) == ("", b'}') {
                return (!self.mapped.is_empty()).then_some(());
            }
            let (result, input) = line.split_once('=')?;
            let input = input.trim();
            let source = item(defs, input.strip_prefix("item$").unwrap_or(input))?;
            let target = item(defs, result.trim())?;
            if end != b','
                || self.mapped.len() >= 32
                || self.mapped.insert(source, target).is_some()
            {
                return None;
            }
            if !self.results.contains(&target) {
                self.results.push(target);
            }
        }
    }

    pub(super) fn finish(
        mut self,
        recipe: &mut Recipe,
        defs: &Definitions,
        name: &str,
    ) -> Option<()> {
        let choices = &recipe.inputs.iter().find(|s| !s.keep)?.choices;
        if self.input_map != self.mapper || self.output_map != self.mapper {
            return None;
        }
        // These products are added by the callback and have no output line.
        // Keep the physical candidates in the signed recipe for receipt replay.
        if matches!(name, "OpenWaterRationCan" | "OpenUnlabeledCan") {
            let [source] = choices.as_ref() else { return None; };
            if !sealed(defs, *source, name)? || recipe.time != 80
                || recipe.action.map(|v| v.name) != Some("OpenTinCan")
                || recipe.inputs.len() != 2 || !recipe.inputs[0].keep || recipe.inputs[0].wear != 3
                || self.mapper.is_some() || self.direct.is_some() || self.output_line.is_some()
            { return None; }
            if name == "OpenUnlabeledCan" {
                for key in [
                    "Base.CannedBologneseOpen", "Base.CannedCarrotsOpen", "Base.CannedChiliOpen",
                    "Base.CannedCornOpen", "Base.CannedFruitCocktailOpen", "Base.CannedPeachesOpen",
                    "Base.CannedPeasOpen", "Base.CannedPineappleOpen", "Base.CannedPotatoOpen",
                    "Base.CannedTomatoOpen", "Base.DogfoodOpen", "Base.OpenBeans",
                ] {
                    let id = item(defs, key)?;
                    let result = defs.loot_definition(id)?;
                    if !result.food?.empty_tin || result.weight != defs.loot_definition(*source)?.weight
                        || recipe.mystery.contains(&id)
                    { return None; }
                    recipe.mystery.push(id);
                }
                // One stable representative for admission. Draw only after the
                // server has revalidated the completed timed action.
                recipe.outputs.push(Product::Fixed(*recipe.mystery.first()?));
                return Some(());
            }
            let (target, d) = defs.loot_item("Base.WaterRationCanEmpty")?;
            if !recipe.water_ration || d.hidden || d.name != "WaterRationCanEmpty" || d.family != "normal" {
                return None;
            }
            let body = defs.fluid_data(target, 1, d.maximum, 0, false, None)?;
            let contents = defs.describe(&body)?.fluid?;
            if contents.capacity != 0.3 || contents.pour_ml()? != 0 { return None; }
            recipe.outputs.push(Product::Fixed(target));
            return Some(());
        }
        if let Some(result) = self.direct {
            let [source] = choices.as_ref() else {
                return None;
            };
            self.mapped.insert(*source, result);
            self.results.push(result);
        }
        if self.mapped.len() != choices.len() {
            return None;
        }
        for source in choices.iter() {
            let before = defs.loot_definition(*source)?;
            let after = defs.loot_definition(*self.mapped.get(source)?)?;
            if !sealed(defs, *source, name)?
                || before.name == "CannedFruitBeverage" && after.name != "CannedFruitBeverageOpen"
                || !after.food?.empty_tin
                || before.weight != after.weight
                || before.food?.nutrients != after.food?.nutrients
            {
                return None;
            }
        }
        recipe.opened = self.mapped;
        recipe.push_line(defs, &self.output_line?, 1, false, self.results)?;
        Some(())
    }
}
