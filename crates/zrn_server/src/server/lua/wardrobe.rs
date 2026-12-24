//! Attach clothing methods only to matching owner rows. A script receives
//! scalar snapshots, with no handles into the player's saved item images.
use super::*;

const METHODS: &str = r#"
local function clothing() return true end
local function category() return 'Clothing' end
local function noOverride() return 0 end
local function standard() return 1 end
return function(row, name, location, wet, weight, insulation, wind, water, run)
    row[3],row[4],row[8] = name,'Clothing',1
    row.IsClothing = clothing
    row.getCategory = category
    row.getBodyLocation = function() return ItemBodyLocation.get(location) or location end
    row.getWetness = function() return wet end
    row.getWeight = function() return weight end
    row.getWeightWet = noOverride
    row.getInsulation = function() return insulation end
    row.getWindresistance = function() return wind end
    row.getWaterResistance = function() return water end
    row.getRunSpeedModifier = function() return run end
    row.getCombatSpeedModifier = standard
end
"#;

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let apply = lua
        .load(METHODS)
        .set_mode(ChunkMode::Text)
        .eval::<Function>()?;
    api.raw_set("garment", apply)
}

pub(super) fn expose(api: &Table, items: &Table, body: &[u8]) -> mlua::Result<()> {
    let Some(kit) = starter::Garments::from_kit(body) else {
        return Ok(());
    };
    let apply = api.raw_get::<Function>("garment")?;
    for (index, layer) in starter::Garments::LAYERS.iter().enumerate() {
        let (id, name, slot) = kit.identity(index);
        let row = items.raw_get::<Table>(index + 1)?;
        if row.raw_get::<i32>(1)? != id {
            return Err(bad());
        }
        apply.call::<()>((
            row,
            name,
            slot,
            kit.wet[index],
            kit.display_weight(index),
            layer.insulation,
            layer.wind,
            1. - layer.absorption,
            layer.running,
        ))?;
    }
    Ok(())
}
