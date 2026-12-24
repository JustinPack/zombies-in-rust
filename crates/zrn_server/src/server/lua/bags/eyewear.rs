//! Cosmetic glasses use Clothing body locations. The container-specific
//! canBeEquipped getter must not report them as wearable bags.
use super::*;

const METHODS: &str = r#"
local function yes() return true end
local function none() return nil end
local function location() return ItemBodyLocation.EYES end
local function category(self) return self.mainCategory or 'Clothing' end
local function worn(self) return self[20]==true and self.worn=='base:eyes' end
return function(row, chance)
    row.IsClothing=yes
    row.isCosmetic=yes
    row.canBeEquipped=none
    row.getBodyLocation=location
    row.getCategory=category
    row.getChanceToFall=function() return chance end
    row.isWorn=worn
end
"#;

pub(super) fn attach(
    lua: &Lua,
    api: &Table,
    rows: &Table,
    glasses: Vec<(usize, i32, u8)>,
) -> mlua::Result<()> {
    if glasses.is_empty() {
        return Ok(());
    }
    let method = match api.raw_get::<Option<Function>>("cosmeticEyewear")? {
        Some(method) => method,
        None => {
            let method = lua
                .load(METHODS)
                .set_mode(ChunkMode::Text)
                .eval::<Function>()?;
            api.raw_set("cosmeticEyewear", method.clone())?;
            method
        }
    };
    for (i, id, chance) in glasses {
        let row = rows.raw_get::<Table>(i)?;
        if row.raw_get::<i32>(1)? != id {
            return Err(bad());
        }
        method.call::<()>((row, chance))?;
    }
    Ok(())
}
