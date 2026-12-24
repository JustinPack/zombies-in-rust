//! Only rows with a decoded Key suffix receive subclass category behavior.
//! In particular, a zero serial is a valid explicit item value.
use super::*;

fn category(lua: &Lua, row: Table) -> mlua::Result<mlua::String> {
    match row.raw_get::<Option<mlua::String>>("mainCategory")? {
        Some(value) => Ok(value),
        None => lua.create_string("Key"),
    }
}

pub(super) fn attach(lua: &Lua, api: &Table, rows: &Table) -> mlua::Result<()> {
    let mut method = api.raw_get::<Option<Function>>("keyCategory")?;
    for i in 1..=rows.raw_len() {
        let row = rows.raw_get::<Table>(i)?;
        if row.raw_get::<Option<i32>>("keyCode")?.is_none() {
            continue;
        }
        if method.is_none() {
            let f = lua.create_function(category)?;
            api.raw_set("keyCategory", f.clone())?;
            method = Some(f);
        }
        row.raw_set("getCategory", method.as_ref().ok_or_else(bad)?.clone())?;
    }
    Ok(())
}
