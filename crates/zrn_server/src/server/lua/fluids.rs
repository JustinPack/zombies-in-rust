//! Script fields that are restored from the pinned item definition even
//! when the component's persisted state contains only the fluid image.
use super::*;

const METHODS: &str = r#"
local function rate(self) return self.rate end
local function sound(self) return self.sound end
local function clean(self) return self.clean end
local function hidden(self) return self.hidden end
local function perceived(self) return not self:isEmpty() end
return function(fluid, r, s, c, h)
    fluid.rate,fluid.sound,fluid.clean,fluid.hidden=r,s,c,h
    fluid.getTransferRate=rate
    fluid.getCustomDrinkSound=sound
    fluid.isFilledWithCleanWater=clean
    fluid.isHiddenAmount=hidden
    fluid.isPerceivedFluidToPlayer=perceived
end
"#;

pub(super) fn collect_metadata(
    view: &inventory::InventoryView<'_>,
) -> Vec<(usize, i32, f32, String, bool, bool)> {
    view.items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let f = item.state.as_ref()?.fluid?;
            Some((
                i + 1,
                item.id,
                f.transfer_rate,
                f.drink_sound.clone(),
                f.clean_water,
                f.hidden_amount,
            ))
        })
        .collect()
}

pub(super) fn attach(
    lua: &Lua,
    api: &Table,
    rows: &Table,
    fields: Vec<(usize, i32, f32, String, bool, bool)>,
) -> mlua::Result<()> {
    if fields.is_empty() {
        return Ok(());
    }
    let apply = match api.raw_get::<Option<Function>>("fluidDetails")? {
        Some(f) => f,
        None => {
            let f = lua
                .load(METHODS)
                .set_mode(ChunkMode::Text)
                .eval::<Function>()?;
            api.raw_set("fluidDetails", f.clone())?;
            f
        }
    };
    for (i, id, rate, sound, clean, hidden) in fields {
        let row = rows.raw_get::<Table>(i)?;
        if row.raw_get::<i32>(1)? != id {
            return Err(bad());
        }
        let fluid = row.raw_get::<Table>("fluid")?;
        apply.call::<()>((fluid, rate, sound, clean, hidden))?;
    }
    Ok(())
}
