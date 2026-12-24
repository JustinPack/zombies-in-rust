//! Project a bound catalogue into each server Lua VM. These tables are
//! never used for resolving requests, quantities, learning or XP.
use super::*;
mod bindings;
mod entities;
pub(super) mod lines;
mod ranks;
use mlua::{ChunkMode, Lua, Table};
fn legacy_source(lua: &Lua, source: &legacy::Source) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.raw_set("keep", source.keep)?;
    t.raw_set("destroy", source.destroy)?;
    t.raw_set("count", source.count)?;
    t.raw_set("uses", source.uses)?;
    t.raw_set(
        "original",
        lua.create_sequence_from(source.names.iter().map(|n| n.0.as_str()))?,
    )?;
    t.raw_set(
        "items",
        lua.create_sequence_from(source.names.iter().map(|n| n.1.as_str()))?,
    )?;
    Ok(t)
}
fn append_source(lua: &Lua, s: String) -> mlua::Result<Table> {
    let text = (s.len() <= 4096)
        .then_some(s)
        .ok_or_else(|| mlua::Error::runtime("recipe source too long"))?;
    let source = legacy::Source::parse_source(&text, true, |name| Some(name.to_owned()))
        .ok_or_else(|| mlua::Error::runtime("invalid recipe source"))?;
    legacy_source(lua, &source)
}
fn append_result(lua: &Lua, s: String) -> mlua::Result<Table> {
    let r = (s.len() <= 256)
        .then(|| legacy::ResultSpec::parse_result(&s))
        .flatten()
        .ok_or_else(|| mlua::Error::runtime("invalid recipe result"))?;
    let t = lua.create_table()?;
    t.raw_set("module", r.module)?;
    t.raw_set("name", r.name)?;
    t.raw_set("count", r.count)?;
    t.raw_set("drain", r.drain_count)?;
    Ok(t)
}
fn legacy_rows(lua: &Lua, entries: &[legacy::Legacy]) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    for (i, r) in entries.iter().enumerate() {
        let row = lua.create_table()?;
        row.raw_set("name", r.name.as_str())?;
        let sources = lua.create_table()?;
        for (j, s) in r.sources.iter().enumerate() {
            sources.raw_set(j + 1, legacy_source(lua, s)?)?;
        }
        row.raw_set("sources", sources)?;
        row.raw_set("needed", r.needed())?;
        out.raw_set(i + 1, row)?;
    }
    Ok(out)
}
fn perks(lua: &Lua, pairs: &[(String, u32)]) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    for (i, (key, amount)) in pairs.iter().enumerate() {
        let entry = lua.create_table()?;
        entry.raw_set(1, key.as_str())?;
        entry.raw_set(2, *amount)?;
        out.raw_set(i + 1, entry)?;
    }
    Ok(out)
}
fn craft_rows(lua: &Lua, catalog: &Catalog) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    let mut rows = Vec::with_capacity(catalog.entries.len() + catalog.entities.len());
    for (name, &index) in &catalog.names {
        let r = catalog
            .recipe(index)
            .ok_or_else(|| mlua::Error::runtime("invalid recipe index"))?;
        rows.push((index as usize, name, r, false));
    }
    for (i, (name, r)) in catalog.entities.iter().enumerate() {
        rows.push((catalog.entries.len() + i + 1, name, r, true));
    }
    for (index, name, r, component) in rows {
        let row = lua.create_table()?;
        row.raw_set("component", component)?;
        if let Some(action) = r.action {
            row.raw_set("boundAction", action.name)?;
            row.raw_set("boundActionBody", action.body)?;
        }
        row.raw_set("tableAction", if r.cell_ejection == Some(false) {
            Some("RecipeCodeOnCreate.torchBatteryInsert")
        } else if r.unpack_box {
            Some("RecipeCodeOnCreate.unpackBox")
        } else if r.fixed_pack == Some(FixedPack::Jars) {
            Some("RecipeCodeOnCreate.unpackItemTypeFromBox")
        } else if r.pack_jars {
            Some("RecipeCodeOnCreate.placeItemTypeInBox")
        } else if r.jar_lid.is_some() {
            Some("RecipeCodeOnCreate.applyLidCondition")
        } else if r.food_pack == Some(FoodPack::Pasta) {
            Some("RecipeCodeOnCreate.openMacAndCheese")
        } else if r.muffins {
            // The preview callback names extra-ingredient muffins. Signed
            // physical trays have no extraItems and retain the script name.
            Some("RecipeCodeOnCreate.name_muffins")
        } else if r.powder.is_some() {
            Some("RecipeCodeOnCreate.makeMilkFromPowder")
        } else if r.water_ration {
            Some("RecipeCodeOnCreate.openWaterCan")
        } else if !r.mystery.is_empty() {
            Some("RecipeCodeOnCreate.openMysteryCan")
        } else { r.table_action.map(TableAction::callback) })?;
        row.raw_set("name", name.as_str())?;
        row.raw_set("icon", r.icon.as_deref())?;
        row.raw_set("animation", r.animation.as_deref())?;
        row.raw_set("category", r.category.as_deref().unwrap_or("Miscellaneous"))?;
        row.raw_set("recipeGroup", r.group)?;
        row.raw_set("tooltip", r.tooltip.as_deref())?;
        row.raw_set("batch", r.batch.unwrap_or(true))?;
        row.raw_set("walk", r.can_walk)?;
        row.raw_set("time", r.time)?;
        row.raw_set("learn", r.learned)?;
        row.raw_set("meta", r.meta.as_deref())?;
        row.raw_set("inputs", r.sizes.len())?;
        row.raw_set("outputs", r.output_lines)?;
        row.raw_set(
            "tags",
            lua.create_sequence_from(r.tags.iter().map(String::as_str))?,
        )?;
        row.raw_set("required", perks(lua, &r.required)?)?;
        row.raw_set("any", perks(lua, &r.any)?)?;
        row.raw_set("all", perks(lua, &r.all)?)?;
        row.raw_set("research", r.research_level.unwrap_or(-1))?;
        if !r.research_all.is_empty() {
            row.raw_set(
                "researchAll",
                lua.create_sequence_from(r.research_all.iter().map(String::as_str))?,
            )?;
        }
        if !r.research_any.is_empty() {
            row.raw_set(
                "researchAny",
                lua.create_sequence_from(r.research_any.iter().map(String::as_str))?,
            )?;
        }
        row.raw_set("xp", perks(lua, &r.xp)?)?;
        out.raw_set(index, row)?;
    }
    Ok(out)
}
impl Definitions {
    pub(in crate::server) fn install_recipes(&self, lua: &Lua, api: &mlua::Table) -> mlua::Result<()> {
        // Even without a bound catalog the VM can define its own
        // recipes. The authoritative craft index stays empty.
        let old = legacy_rows(lua, &self.recipes.legacy)?;
        let modern = craft_rows(lua, &self.recipes)?;
        let io = lines::loader(lua, &self.recipes)?;
        lua.load(bindings::METHODS)
            .set_mode(ChunkMode::Text)
            .call::<()>((
                old,
                modern,
                lua.create_function(append_source)?,
                lua.create_function(append_result)?,
                io,
                lua.load(ranks::RANKS)
                    .set_mode(ChunkMode::Text)
                    .into_function()?,
                lua.load(entities::ENTITIES)
                    .set_mode(ChunkMode::Text)
                    .into_function()?,
                api.clone(),
            ))
    }
}
