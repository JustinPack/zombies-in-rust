//! Typed component templates for bound items and detached script copies.
//! No component write here issues a physical item or changes a saved record.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let single = lua.create_function(|_, n: f64| Ok(n as f32))?;
    let integer = lua.create_function(|_, n: f64| Ok(n as f32 as i32))?;
    use super::entity_arrays::long_value;
    let parse = lua.create_function(|lua, (kind, text): (String, String)| {
        let value = match kind.as_str() {
            "Float" | "Double" => crate::server::strings::floating(&text, kind == "Float"),
            "Byte" => text.parse::<i8>().ok().map(f64::from),
            "Short" => text.parse::<i16>().ok().map(f64::from),
            "Int" => crate::server::strings::integer(&text).map(f64::from),
            "Long" => return match text.parse::<i64>() {
                Ok(n) => long_value(lua,n),
                Err(_) => Ok(mlua::Value::Nil),
            },
            _ => None,
        };
        Ok(value.filter(|n| n.is_finite()).map_or(mlua::Value::Nil, mlua::Value::Number))
    })?;
    let as_long = lua.create_function(|lua, value: f32| long_value(lua, value as i64))?;
    let display = lua.create_function(|_, (n, double): (f64, bool)| {
        let text = if double { format!("{n:?}") } else { format!("{:?}", n as f32) };
        Ok(text.replace('e', "E"))
    })?;
    let sanitize = lua.create_function(|_, s: String| Ok(crate::server::strings::remove_whitespace(&s)))?;
    let sets = lua.load(SETS).set_mode(ChunkMode::Text).call::<Table>(())?;
    let types = lua.load(TYPES).set_mode(ChunkMode::Text)
        .call::<Table>((single.clone(), integer, parse, display, as_long, sanitize, sets))?;
    let new_container = lua.load(CONTAINERS).set_mode(ChunkMode::Text)
        .call::<mlua::Function>(types)?;
    lua.load(COMPONENTS).set_mode(ChunkMode::Text).call::<()>((api, new_container, single))?;
    install_item_attribute_reads(lua, api)
}

// These reads are scoped to one callback and one detached item projection.
// Repeated calls resolve the live virtual method. A returned table stays
// rooted for the duration of that read, including nested component calls.
const ITEM_CONDITION_METHODS: &str = r#"
local api,methods,ops=...
-- Only VM-owned previews can receive a write. Methods with an item argument
-- may copy state out of a snapshot but never change that source.
local function writable(item)
    return api.editablePreview(item) and not (api.inResource and api.inResource(item))
        and not (api.hasCraftReservations and api.hasCraftReservations(item))
end
local function update(fn)
    return function(self,...)
        if writable(self) then return fn(self,...) end
    end
end
local function check(a,b,c,d,e)
    return function(self,...)
        if not writable(self) then return false end
        local n=select('#',...)
        if n==0 then return a(self) end
        if n==1 then return b(self,...) end
        if n==2 then return c(self,...) end
        if n==3 then return d(self,...) end
        if n==4 then return e(self,...) end
        error('unsupported condition overload')
    end
end
function methods:copyTimesHeadRepairedTo(other)
    if writable(other) then return ops.copyTimesHeadRepairedTo(self,other) end
end
methods.applyMaxSharpness=update(ops.applyMaxSharpness)
methods.copyTimesHeadRepairedFrom=update(ops.copyTimesHeadRepairedFrom)
methods.getSharpness=ops.getSharpness
methods.headConditionCheck=check(ops.headConditionCheck0,ops.headConditionCheck1,ops.headConditionCheck2,ops.headConditionCheck3,ops.headConditionCheck4)
methods.isDull=ops.isDull
methods.isSharpenable=ops.isSharpenable
methods.randomizeHeadCondition=update(ops.randomizeHeadCondition)
methods.randomizeSharpness=update(ops.randomizeSharpness)
methods.reduceHeadCondition=update(ops.reduceHeadCondition)
methods.setConditionFromHeadCondition=update(ops.setConditionFromHeadCondition)
methods.setHeadCondition=update(ops.setHeadCondition)
methods.setHeadConditionFromCondition=update(ops.setHeadConditionFromCondition)
methods.setSharpness=update(ops.setSharpness)
methods.setSharpnessFrom=update(ops.setSharpnessFrom)
methods.setTimesHeadRepaired=update(ops.setTimesHeadRepaired)
methods.sharpnessCheck=check(ops.sharpnessCheck0,ops.sharpnessCheck1,ops.sharpnessCheck2,ops.sharpnessCheck3,ops.sharpnessCheck4)
"#;

fn install_item_attribute_reads(lua: &Lua, api: &Table) -> mlua::Result<()> {
    use mlua::ObjectLike;
    struct ItemRead(Vec<Table>);
    impl ItemRead {
        fn hold(&mut self, value: Option<Table>) -> Option<usize> {
            let value = value?;
            if let Some(index) = self.0.iter().position(|v| v.to_pointer() == value.to_pointer()) {
                return Some(index);
            }
            let index = self.0.len();
            self.0.push(value);
            Some(index)
        }
        fn table(&self, index: Option<usize>) -> mlua::Result<&Table> {
            index.and_then(|i| self.0.get(i))
                .ok_or_else(|| mlua::Error::runtime("missing item attribute receiver"))
        }
        fn attributes(&mut self, receiver: Option<usize>) -> mlua::Result<Option<usize>> {
            let fields = self.table(receiver)?.call_method::<Option<Table>>("attrib", ())?;
            Ok(self.hold(fields))
        }
        fn instance(&mut self, container: Option<usize>, key: Option<usize>) -> mlua::Result<Option<usize>> {
            let value = self.table(container)?.call_method::<Option<Table>>("getAttribute", self.table(key)?.clone())?;
            Ok(self.hold(value))
        }
        fn contains(&mut self, container: Option<usize>, key: Option<usize>) -> mlua::Result<bool> {
            self.table(container)?.call_method("contains", self.table(key)?.clone())
        }
        fn integer(&mut self, container: Option<usize>, key: Option<usize>) -> mlua::Result<i32> {
            self.table(container)?.call_method("get", self.table(key)?.clone())
        }
        fn script(&mut self, receiver: Option<usize>) -> mlua::Result<Option<usize>> {
            let script = self.table(receiver)?.call_method::<Option<Table>>("getScriptItem", ())?;
            Ok(self.hold(script))
        }
    }
    let items = api.raw_get::<Table>("itemMethods")?;
    let types = lua.globals().raw_get::<Table>("Attribute")?;
    let key0 = types.raw_get::<Table>("HeadCondition")?;
    items.raw_set("getHeadCondition", lua.create_function(move |_, item: Table| {
        crate::native_methods::migrated_67fe230329e861ee5fce(&mut ItemRead(vec![item]), 0,
            |s, r| s.table(r)?.call_method::<bool>("hasHeadCondition", ()),
            ItemRead::attributes,
            |s| Ok(s.hold(Some(key0.clone()))),
            ItemRead::instance,
            |s, r| s.table(r)?.call_method::<i32>("getIntValue", ()),
        )
    })?)?;
    items.raw_set("getHeadConditionLowerChance", lua.create_function(move |_, item: Table| {
        crate::native_methods::migrated_d0c9dffff670d98be602(&mut ItemRead(vec![item]), 0,
            |s, r| s.table(r)?.call_method::<i32>("getConditionLowerChance", ()),
            |s, r| s.table(r)?.call_method::<f32>("getHeadConditionLowerChanceMultiplier", ()),
        )
    })?)?;
    items.raw_set("getHeadConditionLowerChanceMultiplier", lua.create_function(move |_, item: Table| {
        crate::native_methods::migrated_06564fb40f643c244b89(&mut ItemRead(vec![item]), 0,
            ItemRead::script,
            |s, r| s.table(r)?.call_method::<f32>("getHeadConditionLowerChanceMultiplier", ()),
        )
    })?)?;
    let key0 = types.raw_get::<Table>("HeadConditionMax")?;
    items.raw_set("getHeadConditionMax", lua.create_function(move |_, item: Table| {
        crate::native_methods::migrated_5034fe1ca6b005f85ca5(&mut ItemRead(vec![item]), 0,
            |s, r| s.table(r)?.call_method::<bool>("hasHeadCondition", ()),
            ItemRead::attributes,
            |s, r| s.table(r)?.call_method::<i32>("getConditionMax", ()),
            |s| Ok(s.hold(Some(key0.clone()))),
            ItemRead::instance,
            ItemRead::integer,
        )
    })?)?;
    items.raw_set("getMaxSharpness", lua.create_function(move |_, item: Table| {
        crate::native_methods::migrated_ff10cd181c1f95355a0d(&mut ItemRead(vec![item]), 0,
            |s, r| s.table(r)?.call_method::<bool>("hasSharpness", ()),
            |s, r| s.table(r)?.call_method::<bool>("hasHeadCondition", ()),
            |s, r| s.table(r)?.call_method::<i32>("getCondition", ()),
            |s, r| s.table(r)?.call_method::<i32>("getConditionMax", ()),
            |s, r| s.table(r)?.call_method::<i32>("getHeadCondition", ()),
            |s, r| s.table(r)?.call_method::<i32>("getHeadConditionMax", ()),
        )
    })?)?;
    items.raw_set("getSharpnessIncrement", lua.create_function(move |_, item: Table| {
        crate::native_methods::migrated_163afd07b159faa7f1ab(&mut ItemRead(vec![item]), 0,
            |s, r| s.table(r)?.call_method::<bool>("hasSharpness", ()),
            |s, r| s.table(r)?.call_method::<i32>("getConditionMax", ()),
        )
    })?)?;
    let key0 = types.raw_get::<Table>("Sharpness")?;
    items.raw_set("getSharpnessMultiplier", lua.create_function(move |_, item: Table| {
        crate::native_methods::migrated_9285c78f45cd6cbd7242(&mut ItemRead(vec![item]), 0,
            |s, r| s.table(r)?.call_method::<bool>("hasSharpness", ()),
            ItemRead::attributes,
            |s| Ok(s.hold(Some(key0.clone()))),
            ItemRead::instance,
            |s, r| s.table(r)?.call_method::<f32>("getFloatValue", ()),
        )
    })?)?;
    let key0 = types.raw_get::<Table>("TimesHeadRepaired")?;
    items.raw_set("getTimesHeadRepaired", lua.create_function(move |_, item: Table| {
        crate::native_methods::migrated_11f7906c721e9e612eaa(&mut ItemRead(vec![item]), 0,
            ItemRead::attributes,
            |s, r| s.table(r)?.raw_get::<i32>("repairs"),
            |s| Ok(s.hold(Some(key0.clone()))),
            ItemRead::contains,
            ItemRead::integer,
        )
    })?)?;
    let key0 = types.raw_get::<Table>("HeadCondition")?;
    items.raw_set("hasHeadCondition", lua.create_function(move |_, item: Table| {
        crate::native_methods::migrated_412a708d0c99a96746e6(&mut ItemRead(vec![item]), 0,
            ItemRead::attributes,
            |s| Ok(s.hold(Some(key0.clone()))),
            ItemRead::instance,
        )
    })?)?;
    let key0 = types.raw_get::<Table>("Sharpness")?;
    items.raw_set("hasSharpness", lua.create_function(move |_, item: Table| {
        crate::native_methods::migrated_61b186f5e07058e83319(&mut ItemRead(vec![item]), 0,
            ItemRead::attributes,
            |s| Ok(s.hold(Some(key0.clone()))),
            ItemRead::instance,
        )
    })?)?;
    let key0 = types.raw_get::<Table>("TimesHeadRepaired")?;
    items.raw_set("hasTimesHeadRepaired", lua.create_function(move |_, item: Table| {
        crate::native_methods::migrated_d9e37e4f96f4540d948b(&mut ItemRead(vec![item]), 0,
            ItemRead::attributes,
            |s| Ok(s.hold(Some(key0.clone()))),
            ItemRead::contains,
        )
    })?)?;
    // HandWeapon sound and noise accessors delegate to the script Item.
    // The VM owns the detached script rows; only the receiver and its
    // script Item stay rooted for the duration of the read.
    struct WeaponTextRead { tables: Vec<Table>, texts: Vec<Option<String>> }
    impl WeaponTextRead {
        fn table(&self, index: Option<usize>) -> mlua::Result<&Table> {
            index.and_then(|i| self.tables.get(i))
                .ok_or_else(|| mlua::Error::runtime("missing weapon text receiver"))
        }
        fn hold_table(&mut self, value: Option<Table>) -> Option<usize> {
            let value = value?;
            if let Some(index) = self.tables.iter().position(|v| v.to_pointer() == value.to_pointer()) {
                return Some(index);
            }
            let index = self.tables.len();
            self.tables.push(value);
            Some(index)
        }
        fn hold_text(&mut self, value: Option<String>) -> Option<usize> {
            if let Some(index) = self.texts.iter().position(|v| *v == value) {
                return Some(index);
            }
            let index = self.texts.len();
            self.texts.push(value);
            Some(index)
        }
    }
    items.raw_set("getEjectAmmoSound", lua.create_function(move |_, item: Table| {
        let mut frame = WeaponTextRead { tables: vec![item], texts: Vec::new() };
        let index = crate::native_methods::migrated_b7090e33839990e7a3b9(&mut frame, 0,
            |s, h| Ok(s.hold_table(s.table(Some(h))?.call_method::<Option<Table>>("getScriptItem", ())?)),
            |s, h| Ok(s.hold_text(s.table(Some(h))?.call_method::<Option<String>>("getEjectAmmoSound", ())?)),
        ).map_err(|fault| match fault { zrn_native_methods::native_methods::Fault::Access(e) => e, other => mlua::Error::runtime(format!("{:?}", other)) })?;
        Ok(index.and_then(|i| frame.texts[i].clone()))
    })?)?;
    items.raw_set("getEjectAmmoStartSound", lua.create_function(move |_, item: Table| {
        let mut frame = WeaponTextRead { tables: vec![item], texts: Vec::new() };
        let index = crate::native_methods::migrated_4efdc244eee335c79796(&mut frame, 0,
            |s, h| Ok(s.hold_table(s.table(Some(h))?.call_method::<Option<Table>>("getScriptItem", ())?)),
            |s, h| Ok(s.hold_text(s.table(Some(h))?.call_method::<Option<String>>("getEjectAmmoStartSound", ())?)),
        ).map_err(|fault| match fault { zrn_native_methods::native_methods::Fault::Access(e) => e, other => mlua::Error::runtime(format!("{:?}", other)) })?;
        Ok(index.and_then(|i| frame.texts[i].clone()))
    })?)?;
    items.raw_set("getEjectAmmoStopSound", lua.create_function(move |_, item: Table| {
        let mut frame = WeaponTextRead { tables: vec![item], texts: Vec::new() };
        let index = crate::native_methods::migrated_690bc3631417ea586170(&mut frame, 0,
            |s, h| Ok(s.hold_table(s.table(Some(h))?.call_method::<Option<Table>>("getScriptItem", ())?)),
            |s, h| Ok(s.hold_text(s.table(Some(h))?.call_method::<Option<String>>("getEjectAmmoStopSound", ())?)),
        ).map_err(|fault| match fault { zrn_native_methods::native_methods::Fault::Access(e) => e, other => mlua::Error::runtime(format!("{:?}", other)) })?;
        Ok(index.and_then(|i| frame.texts[i].clone()))
    })?)?;
    items.raw_set("getInsertAmmoSound", lua.create_function(move |_, item: Table| {
        let mut frame = WeaponTextRead { tables: vec![item], texts: Vec::new() };
        let index = crate::native_methods::migrated_45406b742294c40e9a4b(&mut frame, 0,
            |s, h| Ok(s.hold_table(s.table(Some(h))?.call_method::<Option<Table>>("getScriptItem", ())?)),
            |s, h| Ok(s.hold_text(s.table(Some(h))?.call_method::<Option<String>>("getInsertAmmoSound", ())?)),
        ).map_err(|fault| match fault { zrn_native_methods::native_methods::Fault::Access(e) => e, other => mlua::Error::runtime(format!("{:?}", other)) })?;
        Ok(index.and_then(|i| frame.texts[i].clone()))
    })?)?;
    items.raw_set("getInsertAmmoStartSound", lua.create_function(move |_, item: Table| {
        let mut frame = WeaponTextRead { tables: vec![item], texts: Vec::new() };
        let index = crate::native_methods::migrated_052f27e1463c1e5f987e(&mut frame, 0,
            |s, h| Ok(s.hold_table(s.table(Some(h))?.call_method::<Option<Table>>("getScriptItem", ())?)),
            |s, h| Ok(s.hold_text(s.table(Some(h))?.call_method::<Option<String>>("getInsertAmmoStartSound", ())?)),
        ).map_err(|fault| match fault { zrn_native_methods::native_methods::Fault::Access(e) => e, other => mlua::Error::runtime(format!("{:?}", other)) })?;
        Ok(index.and_then(|i| frame.texts[i].clone()))
    })?)?;
    items.raw_set("getInsertAmmoStopSound", lua.create_function(move |_, item: Table| {
        let mut frame = WeaponTextRead { tables: vec![item], texts: Vec::new() };
        let index = crate::native_methods::migrated_fd972eea7281dc6d99a8(&mut frame, 0,
            |s, h| Ok(s.hold_table(s.table(Some(h))?.call_method::<Option<Table>>("getScriptItem", ())?)),
            |s, h| Ok(s.hold_text(s.table(Some(h))?.call_method::<Option<String>>("getInsertAmmoStopSound", ())?)),
        ).map_err(|fault| match fault { zrn_native_methods::native_methods::Fault::Access(e) => e, other => mlua::Error::runtime(format!("{:?}", other)) })?;
        Ok(index.and_then(|i| frame.texts[i].clone()))
    })?)?;
    items.raw_set("getNoiseDuration", lua.create_function(move |_, item: Table| {
        crate::native_methods::migrated_7211af6c56530e9a4e5a(&mut ItemRead(vec![item]), 0,
            |s, h| Ok(s.hold(s.table(Some(h))?.call_method::<Option<Table>>("getScriptItem", ())?)),
            |s, h| s.table(Some(h))?.call_method::<i32>("getNoiseDuration", ()),
        ).map_err(|fault| match fault { zrn_native_methods::native_methods::Fault::Access(e) => e, other => mlua::Error::runtime(format!("{:?}", other)) })
    })?)?;
    items.raw_set("isManuallyRemoveSpentRounds", lua.create_function(move |_, item: Table| {
        crate::native_methods::migrated_ed1944c8500c91e93ecd(&mut ItemRead(vec![item]), 0,
            |s, h| Ok(s.hold(s.table(Some(h))?.call_method::<Option<Table>>("getScriptItem", ())?)),
            |s, h| s.table(Some(h))?.call_method::<bool>("isManuallyRemoveSpentRounds", ()),
        ).map_err(|fault| match fault { zrn_native_methods::native_methods::Fault::Access(e) => e, other => mlua::Error::runtime(format!("{:?}", other)) })
    })?)?;
    // Keep all direct and indirect handles local to the ItemRead frame.
    let calls = lua.create_table()?;
    calls.raw_set("reduceSharpness", lua.create_function(move |_, owner: Table| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_0cc1ec5e030fb80d298d(&mut frame, 0,
            |s, h| s.table(h)?.call_method::<bool>("hasSharpness", ()),
            |s, h| s.table(h)?.call_method::<f32>("getSharpness", ()),
            |s, h| s.table(h)?.call_method::<f32>("getSharpnessIncrement", ()),
            |s, h, v0| s.table(h)?.call_method::<()>("setSharpness", (v0,)),
            |s, h| s.table(h)?.call_method::<bool>("hasHeadCondition", ()),
            |s, h| s.table(h)?.call_method::<()>("reduceCondition", ()),
            |s, h| s.table(h)?.call_method::<()>("reduceHeadCondition", ()),
        )
    })?)?;
    calls.raw_set("applyMaxSharpness", lua.create_function(move |_, owner: Table| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_c7049139c7410daf1dc7(&mut frame, 0,
            |s, h| s.table(h)?.call_method::<bool>("hasSharpness", ()),
            |s, h| s.table(h)?.call_method::<f32>("getMaxSharpness", ()),
            |s, h, v0| s.table(h)?.call_method::<()>("setSharpness", (v0,)),
        )
    })?)?;
    calls.raw_set("copyTimesHeadRepairedFrom", lua.create_function(move |_, (owner, a0): (Table, Option<Table>)| {
        let mut frame = ItemRead(vec![owner]);
        let a0 = frame.hold(a0);
        crate::native_methods::migrated_fc5e686651411243221a(&mut frame, 0, a0,
            |s, h| s.table(h)?.call_method::<i32>("getTimesHeadRepaired", ()),
            |s, h, v0| s.table(h)?.call_method::<()>("setTimesHeadRepaired", (v0,)),
        )
    })?)?;
    calls.raw_set("copyTimesHeadRepairedTo", lua.create_function(move |_, (owner, a0): (Table, Option<Table>)| {
        let mut frame = ItemRead(vec![owner]);
        let a0 = frame.hold(a0);
        crate::native_methods::migrated_6811ac361ee05645cfcc(&mut frame, 0, a0,
            |s, h| s.table(h)?.call_method::<i32>("getTimesHeadRepaired", ()),
            |s, h, v0| s.table(h)?.call_method::<()>("setTimesHeadRepaired", (v0,)),
        )
    })?)?;
    let token = types.raw_get::<Table>("Sharpness")?;
    calls.raw_set("getSharpness", lua.create_function(move |_, owner: Table| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_08b87fe2cbce8b620ca6(&mut frame, 0,
            |s, h| s.table(h)?.call_method::<bool>("hasSharpness", ()),
            ItemRead::attributes,
            |s| Ok(s.hold(Some(token.clone()))),
            ItemRead::instance,
            |s, h| s.table(h)?.call_method::<f32>("getFloatValue", ()),
            |s, h| s.table(h)?.call_method::<f32>("getMaxSharpness", ()),
            |s, h| s.table(h)?.call_method::<()>("applyMaxSharpness", ()),
        )
    })?)?;
    let draw = lua.globals().raw_get::<Table>("Rand")?.raw_get::<mlua::Function>("NextBool")?;
    calls.raw_set("headConditionCheck5", lua.create_function(move |_, (owner, a0, a1, a2, a3, a4): (Table, i32, f32, bool, bool, Option<Table>)| {
        let mut frame = ItemRead(vec![owner]);
        let a4 = frame.hold(a4);
        crate::native_methods::migrated_012ac0aef6d3e8deacc0(&mut frame, 0, a0, a1, a2, a3, a4,
            |s, h| s.table(h)?.call_method::<bool>("hasHeadCondition", ()),
            |_, x, y| Ok(if x.is_nan() { x } else if x == 0.0 && y == 0.0 { 0.0 } else { x.max(y) }),
            |s, h| s.table(h)?.call_method::<i32>("getHeadConditionLowerChance", ()),
            |_, n| draw.call::<bool>(n),
            |s, h| s.table(h)?.call_method::<()>("reduceHeadCondition", ()),
            |s, h, v0, v1| s.table(h)?.call_method::<i32>("getMaintenanceMod", (v0, v1.map(|k| s.table(Some(k)).cloned()).transpose()?)),
        )
    })?)?;
    let internal = calls.raw_get::<mlua::Function>("headConditionCheck5")?;
    calls.raw_set("headConditionCheck4", lua.create_function(move |_, (owner, a0, a1, a2, a3): (Table, i32, f32, bool, bool)| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_dc409a1de06b6a22779c(&mut frame, 0, a0, a1, a2, a3,
            |s, h, v0, v1, v2, v3, v4| internal.call::<bool>((s.table(h)?.clone(), v0, v1, v2, v3, v4.map(|k| s.table(Some(k)).cloned()).transpose()?)),
        )
    })?)?;
    calls.raw_set("headConditionCheck3", lua.create_function(move |_, (owner, a0, a1, a2): (Table, i32, f32, bool)| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_868e1ba6e971e877eab1(&mut frame, 0, a0, a1, a2,
            |s, h, v0, v1, v2, v3| s.table(h)?.call_method::<bool>("headConditionCheck", (v0, v1, v2, v3)),
        )
    })?)?;
    calls.raw_set("headConditionCheck2", lua.create_function(move |_, (owner, a0, a1): (Table, i32, f32)| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_5c7cb588897546c66a18(&mut frame, 0, a0, a1,
            |s, h, v0, v1, v2| s.table(h)?.call_method::<bool>("headConditionCheck", (v0, v1, v2)),
        )
    })?)?;
    calls.raw_set("headConditionCheck1", lua.create_function(move |_, (owner, a0): (Table, i32)| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_cdc07ca6b5483c717401(&mut frame, 0, a0,
            |s, h, v0, v1| s.table(h)?.call_method::<bool>("headConditionCheck", (v0, v1)),
        )
    })?)?;
    calls.raw_set("headConditionCheck0", lua.create_function(move |_, owner: Table| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_868363154331fb2bbfcb(&mut frame, 0,
            |s, h, v0, v1| s.table(h)?.call_method::<bool>("headConditionCheck", (v0, v1)),
        )
    })?)?;
    calls.raw_set("isDull", lua.create_function(move |_, owner: Table| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_6726de76adf12c6a20dd(&mut frame, 0,
            |s, h| s.table(h)?.call_method::<bool>("hasSharpness", ()),
            |s, h| s.table(h)?.call_method::<f32>("getSharpness", ()),
            |s, h| s.table(h)?.call_method::<f32>("getMaxSharpness", ()),
        )
    })?)?;
    let token = lua.globals().raw_get::<Table>("ItemTag")?.raw_get::<Table>("SHARPENABLE")?;
    calls.raw_set("isSharpenable", lua.create_function(move |_, owner: Table| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_76fcbaa313a6adf740bf(&mut frame, 0,
            |s| Ok(s.hold(Some(token.clone()))),
            |s, h, v0| s.table(h)?.call_method::<bool>("hasTag", (v0.map(|k| s.table(Some(k)).cloned()).transpose()?,)),
            |s, h| s.table(h)?.call_method::<bool>("hasSharpness", ()),
            |s, h| s.table(h)?.call_method::<f32>("getSharpness", ()),
            |s, h| s.table(h)?.call_method::<f32>("getMaxSharpness", ()),
        )
    })?)?;
    let draw = lua.globals().raw_get::<Table>("Rand")?.raw_get::<mlua::Function>("Next")?;
    calls.raw_set("randomizeHeadCondition", lua.create_function(move |_, owner: Table| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_719ba1cbfc974d3b3c3f(&mut frame, 0,
            |s, h| s.table(h)?.call_method::<bool>("hasHeadCondition", ()),
            |s, h| s.table(h)?.call_method::<i32>("getConditionMax", ()),
            |_, n| draw.call::<i32>(n),
            |s, h, v0, v1| s.table(h)?.call_method::<()>("setCondition", (v0, v1)),
        )
    })?)?;
    let draw = lua.globals().raw_get::<mlua::Function>("ZombRandFloat")?;
    calls.raw_set("randomizeSharpness", lua.create_function(move |_, owner: Table| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_2ea5a80816842d827e57(&mut frame, 0,
            |s, h| s.table(h)?.call_method::<bool>("hasSharpness", ()),
            |s, h| s.table(h)?.call_method::<f32>("getMaxSharpness", ()),
            |_, a, b| draw.call::<f32>((a, b)),
            |s, h, v0| s.table(h)?.call_method::<()>("setSharpness", (v0,)),
        )
    })?)?;
    calls.raw_set("reduceHeadCondition", lua.create_function(move |_, owner: Table| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_02fed1518df3f1162eac(&mut frame, 0,
            |s, h| s.table(h)?.call_method::<bool>("hasHeadCondition", ()),
            |s, h| s.table(h)?.call_method::<i32>("getHeadCondition", ()),
            |s, h, v0| s.table(h)?.call_method::<()>("setHeadCondition", (v0,)),
        )
    })?)?;
    calls.raw_set("setConditionFromHeadCondition", lua.create_function(move |_, (owner, a0): (Table, Option<Table>)| {
        let mut frame = ItemRead(vec![owner]);
        let a0 = frame.hold(a0);
        crate::native_methods::migrated_65dddc5854ad194d14fd(&mut frame, 0, a0,
            |s, h| s.table(h)?.call_method::<bool>("hasHeadCondition", ()),
            |s, h| s.table(h)?.call_method::<i32>("getConditionMax", ()),
            |s, h| s.table(h)?.call_method::<i32>("getHeadConditionMax", ()),
            |s, h| s.table(h)?.call_method::<i32>("getHeadCondition", ()),
            |s, h, v0| s.table(h)?.call_method::<()>("setConditionNoSound", (v0,)),
            |s, h| s.table(h)?.call_method::<bool>("hasSharpness", ()),
            |s, h| s.table(h)?.call_method::<f32>("getSharpness", ()),
            |s, h, v0| s.table(h)?.call_method::<()>("setSharpness", (v0,)),
        )
    })?)?;
    let token = types.raw_get::<Table>("HeadCondition")?;
    calls.raw_set("setHeadCondition", lua.create_function(move |_, (owner, a0): (Table, i32)| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_dc602b23866e4a266606(&mut frame, 0, a0,
            |s, h| s.table(h)?.call_method::<bool>("hasHeadCondition", ()),
            |s, h| s.table(h)?.call_method::<i32>("getHeadConditionMax", ()),
            ItemRead::attributes,
            |s| Ok(s.hold(Some(token.clone()))),
            |s, h, v0, v1| s.table(h)?.call_method::<()>("set", (v0.map(|k| s.table(Some(k)).cloned()).transpose()?, v1)),
            |s, h| s.table(h)?.call_method::<i32>("getHeadCondition", ()),
            |s, h, v0| s.table(h)?.call_method::<()>("setCondition", (v0,)),
        )
    })?)?;
    calls.raw_set("setHeadConditionFromCondition", lua.create_function(move |_, (owner, a0): (Table, Option<Table>)| {
        let mut frame = ItemRead(vec![owner]);
        let a0 = frame.hold(a0);
        crate::native_methods::migrated_cea8303f267a23c4a56b(&mut frame, 0, a0,
            |s, h| s.table(h)?.call_method::<bool>("hasHeadCondition", ()),
            |s, h| s.table(h)?.call_method::<i32>("getHeadConditionMax", ()),
            |s, h| s.table(h)?.call_method::<i32>("getConditionMax", ()),
            |s, h| s.table(h)?.call_method::<i32>("getCondition", ()),
            |s, h, v0| s.table(h)?.call_method::<()>("setHeadCondition", (v0,)),
            |s, h| s.table(h)?.call_method::<bool>("hasSharpness", ()),
            |s, h| s.table(h)?.call_method::<f32>("getSharpness", ()),
            |s, h, v0| s.table(h)?.call_method::<()>("setSharpness", (v0,)),
        )
    })?)?;
    let token = types.raw_get::<Table>("Sharpness")?;
    calls.raw_set("setSharpness", lua.create_function(move |_, (owner, a0): (Table, f32)| {
        let text = std::cell::Cell::new(None::<f32>);
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_1b70770968dea0db8e55(&mut frame, 0, a0,
            |s, h| s.table(h)?.call_method::<bool>("hasSharpness", ()),
            |s, h| s.table(h)?.call_method::<f32>("getMaxSharpness", ()),
            |_, v| { text.set(Some(v)); Ok(Some(usize::MAX)) },
            ItemRead::attributes,
            |s| Ok(s.hold(Some(token.clone()))),
            ItemRead::instance,
            |s, h, id| {
                    let n = text.take().filter(|_| id==Some(usize::MAX)).ok_or_else(super::bad)?;
                    s.table(h)?.call_method::<bool>("setValueFromScriptString", format!("{n:?}"))
                },
        )
    })?)?;
    calls.raw_set("setSharpnessFrom", lua.create_function(move |_, (owner, a0): (Table, Option<Table>)| {
        let mut frame = ItemRead(vec![owner]);
        let a0 = frame.hold(a0);
        crate::native_methods::migrated_16133f0cdbff597d6297(&mut frame, 0, a0,
            |s, h| s.table(h)?.call_method::<bool>("hasSharpness", ()),
            |s, h| s.table(h)?.call_method::<f32>("getSharpness", ()),
            |s, h, v0| s.table(h)?.call_method::<()>("setSharpness", (v0,)),
        )
    })?)?;
    let token = types.raw_get::<Table>("TimesHeadRepaired")?;
    calls.raw_set("setTimesHeadRepaired", lua.create_function(move |_, (owner, a0): (Table, i32)| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_4ba52a0f68a435717d9d(&mut frame, 0, a0,
            ItemRead::attributes,
            |s, h, v| s.table(h)?.raw_set("repairs", v),
            |s| Ok(s.hold(Some(token.clone()))),
            ItemRead::contains,
            |s, h, v0, v1| s.table(h)?.call_method::<()>("set", (v0.map(|k| s.table(Some(k)).cloned()).transpose()?, v1)),
        )
    })?)?;
    let draw = lua.globals().raw_get::<Table>("Rand")?.raw_get::<mlua::Function>("NextBool")?;
    let internal = calls.raw_get::<mlua::Function>("reduceSharpness")?;
    calls.raw_set("sharpnessCheck5", lua.create_function(move |_, (owner, a0, a1, a2, a3, a4): (Table, i32, f32, bool, bool, Option<Table>)| {
        let mut frame = ItemRead(vec![owner]);
        let a4 = frame.hold(a4);
        crate::native_methods::migrated_f62545ef7966d5e8fe79(&mut frame, 0, a0, a1, a2, a3, a4,
            |s, h| s.table(h)?.call_method::<bool>("hasSharpness", ()),
            |_, x, y| Ok(if x.is_nan() { x } else if x == 0.0 && y == 0.0 { 0.0 } else { x.max(y) }),
            |s, h| s.table(h)?.call_method::<i32>("getConditionLowerChance", ()),
            |_, n| draw.call::<bool>(n),
            |s, h| internal.call::<()>((s.table(h)?.clone(),)),
            |s, h, v0, v1| s.table(h)?.call_method::<i32>("getMaintenanceMod", (v0, v1.map(|k| s.table(Some(k)).cloned()).transpose()?)),
        )
    })?)?;
    let internal = calls.raw_get::<mlua::Function>("sharpnessCheck5")?;
    calls.raw_set("sharpnessCheck4", lua.create_function(move |_, (owner, a0, a1, a2, a3): (Table, i32, f32, bool, bool)| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_4fd969d8408d2897f3a0(&mut frame, 0, a0, a1, a2, a3,
            |s, h, v0, v1, v2, v3, v4| internal.call::<bool>((s.table(h)?.clone(), v0, v1, v2, v3, v4.map(|k| s.table(Some(k)).cloned()).transpose()?)),
        )
    })?)?;
    calls.raw_set("sharpnessCheck3", lua.create_function(move |_, (owner, a0, a1, a2): (Table, i32, f32, bool)| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_4845519c45348880ef65(&mut frame, 0, a0, a1, a2,
            |s, h, v0, v1, v2, v3| s.table(h)?.call_method::<bool>("sharpnessCheck", (v0, v1, v2, v3)),
        )
    })?)?;
    calls.raw_set("sharpnessCheck2", lua.create_function(move |_, (owner, a0, a1): (Table, i32, f32)| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_c9a0cd94552bb6d4081b(&mut frame, 0, a0, a1,
            |s, h, v0, v1, v2| s.table(h)?.call_method::<bool>("sharpnessCheck", (v0, v1, v2)),
        )
    })?)?;
    calls.raw_set("sharpnessCheck1", lua.create_function(move |_, (owner, a0): (Table, i32)| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_3529c5ebbec02ac0a310(&mut frame, 0, a0,
            |s, h, v0, v1| s.table(h)?.call_method::<bool>("sharpnessCheck", (v0, v1)),
        )
    })?)?;
    calls.raw_set("sharpnessCheck0", lua.create_function(move |_, owner: Table| {
        let mut frame = ItemRead(vec![owner]);
        crate::native_methods::migrated_d6711edc0218865b91d3(&mut frame, 0,
            |s, h, v0| s.table(h)?.call_method::<bool>("sharpnessCheck", (v0,)),
        )
    })?)?;
    lua.load(ITEM_CONDITION_METHODS).set_mode(ChunkMode::Text).call::<()>((api,items,calls))
}

const SETS: &str = r#"
-- Preserve enum declaration order for iteration and the separate
-- string list order for serialization. Only explicit IOEnum ids are valid.
local members,pair={},{}
members.__index=members
pair.__index=pair
local function membership(class)
    assert(class and class.values,'enum class required')
    return setmetatable({class=class,values={},count=0},members)
end
function members:add(v)
    assert(v and v.getClass and v:getClass()==self.class and v.getByteId,'incompatible attribute enum')
    if self.values[v] then return false end
    self.values[v]=true
    self.count=self.count+1
    return true
end
function members:contains(v) return self.values[v]==true end
function members:remove(v)
    if not self.values[v] then return false end
    self.values[v]=nil
    self.count=self.count-1
    return true
end
function members:clear() self.values,self.count={},0 end
function members:size() return self.count end
function members:isEmpty() return self.count==0 end
function members:iterator()
    local out=ArrayList.new()
    for _,v in ipairs(self.class.values()) do if self.values[v] then out:add(v) end end
    return out:iterator()
end
function members:addAll(other)
    local it=other:iterator()
    while it:hasNext() do self:add(it:next()) end
end
function members:copy()
    local result=membership(self.class)
    result:addAll(self)
    return result
end
function members:equals(other)
    if not other or self:size()~=other:size() then return false end
    for k in pairs(self.values) do if not other:contains(k) then return false end end
    return true
end
function members:toString()
    local t,it={},self:iterator()
    while it:hasNext() do t[#t+1]=tostring(it:next()) end
    return '['..table.concat(t,', ')..']'
end
members.__tostring=members.toString
local function sorted(list)
    local a={}
    for i=0,list:size()-1 do a[i+1]=list:get(i) end
    table.sort(a)
    for i,v in ipairs(a) do list:set(i-1,v) end
    return a
end
local function combined(class)
    local v=setmetatable({strings=ArrayList.new()},pair)
    v:initialize(class)
    return v
end
function pair:initialize(class) self.enums=membership(class) end
function pair:getEnumValues() return self.enums end
function pair:getStringValues() return self.strings end
function pair:sizeEnums() return self.enums:size() end
function pair:sizeStrings() return self.strings:size() end
function pair:size() return self:sizeEnums()+self:sizeStrings() end
function pair:isEmpty() return self:size()==0 end
function pair:removeAllEnums() self.enums:clear() end
function pair:removeAllStrings() self.strings:clear() end
function pair:clear()
    self:removeAllEnums()
    self:removeAllStrings()
    self.dirty=true
end
function pair:reset() self:clear(); self.enums=nil end
function pair:add(value)
    if type(value)=='string' then
        assert(self:sizeStrings()<127,'attribute string limit')
        if not self.strings:contains(value) then self.strings:add(value); self.dirty=true end
    elseif value~=nil then self.enums:add(value) end
end
function pair:remove(value)
    if type(value)=='string' then self.dirty=true; return self.strings:remove(value) end
    return self.enums:remove(value)
end
function pair:contains(value)
    if type(value)=='string' then return self.strings:contains(value) end
    return self.enums:contains(value)
end
function pair:addAll(clear,other)
    if other==nil then other,clear=clear,false end
    if clear then self:clear() end
    assert(self:sizeStrings()+other:sizeStrings()<=127,'attribute string limit')
    self.dirty=true
    self.strings:addAll(other.strings)
    self.enums:addAll(other.enums)
end
function pair:copy()
    local result=combined(self.enums.class)
    result:addAll(self)
    return result
end
function pair:sort()
    if self.dirty then sorted(self.strings); self.dirty=false end
end
function pair:getSortedNames(list)
    list:clear()
    list:addAll(self.strings)
    local it=self.enums:iterator()
    while it:hasNext() do list:add(tostring(it:next())) end
    sorted(list)
end
function pair:equals(other)
    if self==other then return true end
    if type(other)~='table' or not other.enums or not self.enums:equals(other.enums)
        or self:sizeStrings()~=other:sizeStrings() then return false end
    self:sort()
    other:sort()
    for i=0,self:sizeStrings()-1 do if self.strings:get(i)~=other.strings:get(i) then return false end end
    return true
end
function pair:toString()
    self:sort()
    local names={}
    for i=0,self:sizeStrings()-1 do names[i+1]=self.strings:get(i) end
    return 'E'..self.enums:toString()..' S['..table.concat(names,',')..']'
end
pair.__tostring=pair.toString
return {members=membership,combined=combined}
"#;

const TYPES: &str = r#"
local float,int,parse,display,asLong,sanitize,sets=...
local enum=AttributeValueType
local values=enum.values()
local names={}
for i,v in ipairs(values) do
    names[v:name():lower()]=v
    v.getByteIndex=v.ordinal
end
function enum.fromByteIndex(id) local entry=values[id+1]; assert(entry); return entry end
function enum.valueOfIgnoreCase(name) if name then return names[name:lower()] end end
function enum.IsNumeric(v) return v~=nil and v:ordinal()>=2 and v:ordinal()<=7 end
function enum.IsDecimal(v) return v==enum.Float or v==enum.Double end

local all,symbols,ids,types={}, {}, {}, setmetatable({},{__mode='k'})
local t,inst={},{}
local typeMT={__index=t,__metatable=false,__tostring=function(self) return self:getName() end}
local instanceMT={__index=inst,__metatable=false,__tostring=function(self) return self:toString() end}
local function ui(names)
    local class,values={},{}
    local meta={__metatable=false,__tostring=function(v) return v:name() end}
    meta.__index=meta
    function meta:name() return self.symbol end
    meta.toString=meta.name
    function meta:ordinal() return self.number end
    function meta:getClass() return class end
    for word in names:gmatch('%S+') do
        local v=setmetatable({number=#values,symbol=word},meta)
        class[word],values[#values+1]=v,v
    end
    function class.values()
        local copy={}
        for i,v in ipairs(values) do copy[i]=v end
        return copy
    end
    function class.valueOf(name) return assert(class[name],'unknown display mode') end
    return class
end
local visibility,bars=ui('Visible Hidden'),ui('Default ForceIfBounds Never')
Attribute={UI={Display=visibility,DisplayAsBar=bars}}
AttributeType={}
local ranges={
    Byte={-128,127},Short={-32768,32767},Int={-2147483648,2147483647},
    Long={'-9223372036854775808','9223372036854775807'},
    Float={2^-149,3.4028234663852886e38},Double={2^-1074,1.7976931348623157e308}
}
local function longText(n)
    if type(n)=='string' then return n end
    return string.format('%.0f',n)
end
local function lt(a,b)
    if type(a)=='number' and type(b)=='number' then return a<b end
    local x,y=longText(a),longText(b)
    local neg=x:sub(1,1)=='-'
    if neg~=(y:sub(1,1)=='-') then return neg end
    if #x~=#y then return (#x<#y)~=neg end
    if neg then return x>y end
    return x<y
end
local function cast(kind,value)
    if kind==enum.Boolean then assert(type(value)=='boolean'); return value end
    if kind==enum.String then assert(type(value)=='string'); return value end
    if kind==enum.Long and type(value)=='string' then return assert(parse('Long',value)) end
    if kind==enum.Long then assert(math.abs(value)<2^53,'use decimal text for large longs') end
    if not enum.IsNumeric(kind) then return value end
    assert(type(value)=='number' and math.abs(value)<math.huge,'invalid component value')
    if kind==enum.Double then return value end
    if kind==enum.Float then assert(math.abs(value)<=ranges.Float[2]); return float(value) end
    local limits=ranges[kind:name()]
    assert(value%1==0 and not lt(value,limits[1]) and not lt(limits[2],value),'invalid integer')
    return value
end
function t:id() return types[self].id end
function t:getName() return types[self].name end
t.toString=t.getName
function t:getTranslateKey() return 'Attribute_Type_'..self:getName() end
local function translation(key)
    if not key or not getText then return end
    local result=getText(key)
    if result and result~=key then return result end
end
function t:getTranslatedName() return translation(self:getTranslateKey()) or self:getName() end
function t:getNameUI() return translation(types[self].tooltip) or self:getTranslatedName() end
function t:isHiddenUI() return types[self].hidden end
function t:getDisplayAsBar() return types[self].bar end
function t:isReadOnly() return types[self].readOnly end
function t:getInitialValue() return types[self].initial end
function t:getValueType() return types[self].number end
function t:isDecimal() return enum.IsDecimal(self:getValueType()) end
function t:isNumeric() return enum.IsNumeric(self:getValueType()) end
function t:getVars()
    local b=types[self].bounds
    if b then return {min=b.min,max=b.max} end
end
function t:hasBounds() return types[self].bounds~=nil end
t.isRequiresValidation=t.hasBounds
function t:getMin()
    local bounds=self:getVars()
    return bounds and bounds.min or ranges[self:getValueType():name()][1]
end
function t:getMax()
    local bounds=self:getVars()
    return bounds and bounds.max or ranges[self:getValueType():name()][2]
end
function t:withinBounds(value)
    local b=self:getVars()
    return not b or not (lt(value,b.min) or lt(b.max,value))
end
function t:setBounds(low,high)
    local spec=types[self]
    assert(self:isNumeric() and not spec.frozen,'immutable attribute')
    low,high=cast(spec.number,low),cast(spec.number,high)
    assert(not lt(low,0) and lt(low,high) and lt(0,high),'invalid attribute range')
    if not spec.bounds then
        local v=spec.initial
        assert(not lt(v,low) and not lt(high,v),'attribute default outside bounds')
        spec.bounds={min=low,max=high}
    end
    return self
end
function t:validate(value)
    local v=cast(self:getValueType(),value)
    local bounds=self:getVars()
    if bounds then
        if lt(v,bounds.min) then return bounds.min end
        if lt(bounds.max,v) then return bounds.max end
    end
    return v
end
function t:getEnumClass() return types[self].class end
function t:enumValueFromByteID(id)
    for _,v in ipairs(self:getEnumClass().values()) do
        if v:getByteId()==id then return v end
    end
end
function t:enumValueFromString(s) return AttributeUtil.enumValueFromScriptString(self:getEnumClass(),s) end
local function constructor(kind)
    return function(id,name,initial,readOnly,display,bar,tooltip)
        assert(type(id)=='number' and id%1==0 and id>=0 and id<=8128,'invalid attribute id')
        assert(type(name)=='string','invalid attribute name')
        if not enum.IsNumeric(kind) then tooltip,bar=bar,bars.Never end
        local class
        if kind==enum.Enum then
            class=initial:getClass()
        elseif kind==enum.EnumSet then
            class,initial=initial,sets.members(initial)
        elseif kind==enum.EnumStringSet then
            class,initial=initial,sets.combined(initial)
        end
        if class then
            local seen={}
            for _,v in ipairs(class.values()) do
                assert(v.getByteId,'IOEnum required')
                local n=v:getByteId()
                assert(n%1==0 and n>=-128 and n<=127 and not seen[n],'invalid IOEnum id')
                seen[n]=true
            end
        end
        local key=setmetatable({},typeMT)
        types[key]={id=id,name=sanitize(name),number=kind,class=class,initial=cast(kind,initial),
            readOnly=readOnly==true,hidden=display==visibility.Hidden,bar=bar or bars.Default,tooltip=tooltip}
        return key
    end
end
for _,v in ipairs(values) do
    AttributeType[v==enum.Boolean and 'Bool' or v:name()]={new=constructor(v)}
end
local function define(id,name,kind,initial,limit)
    local key=constructor(kind)(id,name,initial,false,visibility.Hidden,bars.Never)
    if limit then key:setBounds(0,limit) end
    types[key].frozen=true
    Attribute[name],symbols[name:lower()],ids[id],all[#all+1]=key,key,key,key
end
define(0,'Sharpness',enum.Float,1,1)
define(1,'HeadCondition',enum.Int,10,1000)
define(2,'HeadConditionMax',enum.Int,10,1000)
define(4,'TimesHeadRepaired',enum.Int,0,1000)
define(3,'Quality',enum.Int,50,100)
define(5,'OriginX',enum.Int,0)
define(6,'OriginY',enum.Int,0)
define(7,'OriginZ',enum.Int,0)
local keys=ArrayList.new()
for _,v in ipairs(all) do keys:add(v) end
function Attribute.GetAllTypes() return keys end
function Attribute.TypeFromId(id) return ids[id] end
function Attribute.TypeFromName(name) return symbols[name:lower()] end
local factory,pools={},{}
AttributeFactory=factory
local dataFor=setmetatable({},{__mode='k'})
local function isSet(kind) return kind==enum.EnumSet or kind==enum.EnumStringSet end
local function allocate(kind)
    local pool=pools[kind]
    if not pool then pool={}; pools[kind]=pool end
    local instance=setmetatable({},instanceMT)
    dataFor[instance]=table.remove(pool) or {}
    dataFor[instance].kind=kind
    return instance
end
function inst:setType(key)
    assert(not dataFor[self].key,'attribute already has a type')
    local kind=key:getValueType()
    assert(kind==dataFor[self].kind,'wrong attribute instance type')
    local value=key:getInitialValue()
    dataFor[self].key=key
    if isSet(kind) then value=value:copy() end
    dataFor[self].value=value
end
local function make(key)
    assert(types[key],'unknown attribute')
    local value=allocate(key:getValueType())
    value:setType(key)
    return value
end
factory.Create,factory.CreateTyped=make,make
function inst:getType() return dataFor[self].key end
function inst:getValueType() return self:getType():getValueType() end
function inst:getValue() return dataFor[self].value end
function inst:getNameUI() return self:getType():getNameUI() end
function inst:isHiddenUI() return self:getType():isHiddenUI() end
function inst:isReadOnly() return self:getType():isReadOnly() end
function inst:canSetValue() return not self:isReadOnly() end
function inst:isRequiresValidation() return self:getType():hasBounds() end
function inst:isDisplayAsBar() return self:getType():getDisplayAsBar()~=bars.Never and self:isRequiresValidation() end
function inst:getDisplayAsBarUnit()
    local key=self:getType()
    if not key:hasBounds() then return 0 end
    local min,max=float(tonumber(key:getMin())),float(tonumber(key:getMax()))
    return float(float(self:floatValue()-min)/float(max-min))
end
function inst:floatValue()
    if not self:getType():isNumeric() then return 0 end
    return float(tonumber(self:getValue()))
end
inst.getFloatValue=inst.floatValue
function inst:getIntValue() return int(self:floatValue()) end
function inst:setValue(v)
    if not self:canSetValue() then return end
    local key,kind=self:getType(),self:getValueType()
    if kind==enum.EnumStringSet then
        if v~=dataFor[self].value then dataFor[self].value:addAll(true,v) end
    elseif kind==enum.EnumSet then
        assert(v.class==key:getEnumClass())
        dataFor[self].value=v
    elseif kind==enum.Enum then
        assert(v:getClass()==key:getEnumClass())
        dataFor[self].value=v
    else dataFor[self].value=key:validate(v) end
end
function inst:fromFloat(v)
    local kind=self:getValueType()
    if enum.IsDecimal(kind) then self:setValue(float(v))
    elseif kind==enum.Long then self:setValue(asLong(v))
    elseif kind==enum.Byte then self:setValue((int(v)+128)%256-128)
    elseif kind==enum.Short then self:setValue((int(v)+32768)%65536-32768)
    else assert(kind==enum.Int); self:setValue(int(v)) end
end
function inst:stringValue()
    local kind=self:getValueType()
    if enum.IsDecimal(kind) then return display(self:getValue(),kind==enum.Double) end
    if kind==enum.Long then return longText(self:getValue()) end
    return tostring(self:getValue())
end
function inst:toString()
    return 'Attribute.'..self:getType():getName()..' [value = '..self:stringValue()..', valueType = '..
        tostring(self:getValueType())..', hidden = '..tostring(self:isHiddenUI())..
        ', req_val = '..tostring(self:isRequiresValidation())..', read-only = '..tostring(self:isReadOnly())..']'
end
function inst:addValueFromString(s) self:getValue():add(assert(self:getType():enumValueFromString(s))) end
function inst:removeValueFromString(s) return self:getValue():remove(assert(self:getType():enumValueFromString(s))) end
inst.addEnumValueFromString=inst.addValueFromString
inst.removeEnumValueFromString=inst.removeValueFromString
function inst:addStringValue(s) self:getValue():add(s) end
function inst:removeStringValue(s) return self:getValue():remove(s) end
function inst:clear() self:getValue():clear() end
function inst:setValueFromScriptString(text)
    local key,kind=self:getType(),self:getValueType()
    if kind==enum.Boolean then dataFor[self].value=type(text)=='string' and text:lower()=='true'
    elseif kind==enum.String then dataFor[self].value=text
    elseif kind==enum.Enum then dataFor[self].value=key:enumValueFromString(text) or key:getInitialValue()
    elseif isSet(kind) then
        self:clear()
        if type(text)~='string' then return false end
        local words=text:gsub(';+$','')
        if words=='' and text~='' then return true end
        for word in (words..';'):gmatch('(.-);') do
            if kind==enum.EnumStringSet and not AttributeUtil.isEnumString(word) then
                if self:getValue():sizeStrings()>=127 then return false end
                self:addStringValue(word)
            else
                local choice=key:enumValueFromString(word)
                if not choice then return false end
                self:getValue():add(choice)
            end
        end
    else
        local value=parse(kind:name(),text)
        dataFor[self].value=value and key:validate(value) or key:getInitialValue()
        return value~=nil
    end
    return true
end
function inst:equalTo(other)
    local a,b=dataFor[self],dataFor[other]
    assert(a and b and a.kind==b.kind,'incompatible attribute instances')
    if self:getType()~=other:getType() then return true end
    if isSet(self:getValueType()) then return self:getValue():equals(other:getValue()) end
    return self:getValue()==other:getValue()
end
function inst:copy()
    local other=make(self:getType())
    if isSet(self:getValueType()) then other:getValue():addAll(self:getValue())
    else dataFor[other].value=self:getValue() end
    return other
end
function inst:reset()
    local data=assert(dataFor[self],'released attribute')
    assert(not data.bound,'attribute belongs to a container')
    if data.key and data.key:getValueType()==enum.EnumStringSet then data.value:reset() end
    data.key,data.value=nil,nil
end
function inst:release()
    local pool=pools[self:getValueType()]
    self:reset()
    if #pool<64 then pool[#pool+1]=dataFor[self] end
    dataFor[self]=nil
end
local function writeEnums(output,values)
    assert(values:size()<=127,'attribute enum limit')
    output:put(values:size())
    local it=values:iterator()
    while it:hasNext() do output:put(it:next():getByteId()) end
end
function inst:save(output)
    local kind,v=self:getValueType(),self:getValue()
    if kind==enum.Boolean then output:put(v and 1 or 0)
    elseif kind==enum.String then GameWindow.WriteString(output,v)
    elseif kind==enum.Enum then output:put(v:getByteId())
    elseif kind==enum.EnumSet then writeEnums(output,v)
    elseif kind==enum.EnumStringSet then
        writeEnums(output,v:getEnumValues())
        local strings=v:getStringValues()
        assert(strings:size()<=127)
        output:put(strings:size())
        for i=0,strings:size()-1 do GameWindow.WriteString(output,strings:get(i)) end
    elseif kind==enum.Byte then output:put(v)
    else output['put'..kind:name()](output,v) end
end
function inst:load(input)
    local key,kind=self:getType(),self:getValueType()
    local v
    if kind==enum.Boolean then v=input:get()~=0
    elseif kind==enum.String then v=GameWindow.ReadString(input)
    elseif kind==enum.Enum then v=key:enumValueFromByteID(input:get()) or key:getInitialValue()
    elseif isSet(kind) then
        if kind==enum.EnumSet then v=sets.members(key:getEnumClass()) else v=sets.combined(key:getEnumClass()) end
        local count=input:get()
        assert(count>=0,'invalid enum count')
        for i=1,count do
            local option=key:enumValueFromByteID(input:get())
            if option then v:add(option) end
        end
        if kind==enum.EnumStringSet then
            count=input:get()
            assert(count>=0,'invalid string count')
            for i=1,count do v:add(GameWindow.ReadString(input)) end
        end
    elseif kind==enum.Byte then v=input:get()
    else v=input['get'..kind:name()](input) end
    dataFor[self].value=cast(kind,v)
end
return {make=make,ids=ids,types=types,float=float,dataFor=dataFor}
"#;

const CONTAINERS: &str = r#"
local catalog=...
local m={}
local state=setmetatable({},{__mode='k'})
local mt={__index=m,__metatable=false,__tostring=function(self) return self:toString() end}
local function create(schema)
    local self=setmetatable({},mt)
    state[self]={max=-1,schema=schema or catalog.ids}
    return self
end
local function recalculate(s)
    s.max=-1
    for _,key in ipairs(s) do s.max=math.max(s.max,key:id()) end
end
local function insert(self,inst)
    local s,key=state[self],inst:getType()
    assert(s.schema[key:id()]==key,'attribute outside container schema')
    local data=catalog.dataFor[inst]
    assert(data and not data.bound and not s[key],'attribute already attached')
    data.bound=true
    s[key]=inst
    s[#s+1]=key
    s.max=math.max(s.max,key:id())
    return inst
end
local function requireValue(self,key)
    local inst=state[self][key]
    assert(catalog.types[key] and inst,'missing attribute')
    return inst
end
local function ensure(self,key)
    assert(catalog.types[key] and state[self].schema[key:id()]==key,'unknown attribute')
    return state[self][key] or insert(self,catalog.make(key))
end
local function discard(instance)
    catalog.dataFor[instance].bound=nil
    instance:release()
end
function m:clear()
    local s=state[self]
    for _,key in ipairs(s) do discard(s[key]) end
    state[self]={max=-1,schema=s.schema}
end
function m:size() return #state[self] end
function m:getKey(i)
    local s=state[self]
    assert(i>=0 and i<#s and i%1==0,'invalid attribute index')
    return s[i+1]
end
function m:getAttribute(key)
    if type(key)=='number' then key=self:getKey(key) end
    if catalog.types[key] then return state[self][key] end
end
function m:contains(key) return catalog.types[key]~=nil and state[self][key]~=nil end
function m:add(key)
    ensure(self,key)
    -- The public method returns false on both insertion and duplicate.
    return false
end
local function removeAndRelease(self,key)
    local s=state[self]
    if not self:contains(key) then return end
    for i,k in ipairs(s) do
        if k==key then
            local old=s[key]
            table.remove(s,i)
            s[key]=nil
            if s.max==key:id() then recalculate(s) end
            discard(old)
            return old
        end
    end
end
function m:remove(key) removeAndRelease(self,key) end
function m:forEach(fn)
    local s=state[self]
    for _,k in ipairs(s) do fn(k,s[k]) end
end
function m:toString()
    local labels={}
    for i,k in ipairs(state[self]) do labels[i]=k:getName()..';' end
    return 'AttributeContainer [owner = null, iso = false, attributes = '..table.concat(labels)..']'
end
function m:putFromScript(key,text) return ensure(self,key):setValueFromScriptString(text) end
function m:put(key,value) ensure(self,key):setValue(value) end
function m:set(key,value) requireValue(self,key):setValue(value) end
function m:get(key,...)
    if select('#',...)>0 and not self:contains(key) then return (...) end
    return requireValue(self,key):getValue()
end
function m:putFloatValue(key,value) ensure(self,key):fromFloat(value) end
function m:setFloatValue(key,value) requireValue(self,key):fromFloat(value) end
function m:getFloatValue(key,fallback)
    if fallback~=nil and not self:contains(key) then return catalog.float(fallback) end
    return requireValue(self,key):floatValue()
end
AttributeContainer={STORAGE_SIZE=64}
-- A caller-owned schema never changes a bound id or joins an entity.
function AttributeContainer.new(keys)
    if not keys then return create() end
    local schema={}
    for i=0,keys:size()-1 do
        local key=keys:get(i)
        assert(catalog.types[key] and schema[key:id()]==nil,'invalid schema')
        schema[key:id()]=key
        catalog.types[key].frozen=true
    end
    return create(schema)
end
local function compatible(source,target)
    local from,to=state[source],state[target]
    for _,k in ipairs(from) do
        assert(to.schema[k:id()]==k,'incompatible attribute schemas')
    end
end
function AttributeContainer.Merge(source,target)
    if source==target then return end
    compatible(source,target)
    source:forEach(function(key,inst)
        target:remove(key)
        insert(target,inst:copy())
    end)
    state[target].max=math.max(state[source].max,state[target].max)
end
function AttributeContainer.Copy(source,target)
    if source==target then return end
    compatible(source,target)
    target:clear()
    AttributeContainer.Merge(source,target)
end
function m:copy()
    local other=create(state[self].schema)
    AttributeContainer.Copy(self,other)
    return other
end
function m:isIdenticalTo(other)
    if self:size()~=other:size() then return false end
    for _,k in ipairs(state[self]) do
        if not other:contains(k) or not state[self][k]:equalTo(state[other][k]) then return false end
    end
    return true
end
local function preflight(self)
    local s=assert(state[self],'invalid attribute container')
    for _,key in ipairs(s) do
        local data=catalog.dataFor[s[key]]
        assert(data and data.bound and data.key==key and s.schema[key:id()]==key,
            'attribute no longer matches its slot')
    end
    return s
end
function m:save(output)
    local s=preflight(self)
    if s.max<0 then output:put(0); return end
    local width=s.max>127 and 16 or 8
    local words=1+math.floor(s.max/64)
    if words<=127 and #s*width+16>words*64 then
        -- Write each 64-bit mask as eight bytes to keep bits 53..63 exact.
        -- Slots within each word are read in ascending id order.
        output:put(1)
        output:put(words)
        local headers,sorted={},{}
        for i,k in ipairs(s) do
            local id=k:id()
            local pos=8*math.floor(id/64)+8-math.floor(id%64/8)
            headers[pos]=(headers[pos] or 0)+2^(id%8)
            sorted[i]=k
        end
        for i=1,words*8 do
            local value=headers[i] or 0
            output:put(value>127 and value-256 or value)
        end
        table.sort(sorted,function(a,b) return a:id()<b:id() end)
        for _,k in ipairs(sorted) do s[k]:save(output) end
    else
        output:put(width)
        output:putShort(#s)
        for _,k in ipairs(s) do
            if width==8 then output:put(k:id()) else output:putShort(k:id()) end
            s[k]:save(output)
        end
    end
end
function m:load(input,version)
    local schema=state[self].schema
    local temp=create(schema)
    local function read(id)
        local key=assert(schema[id],'unbound attribute id')
        assert(not temp:contains(key),'duplicate attribute')
        ensure(temp,key):load(input)
    end
    local mode=input:get()
    if mode==1 then
        local words=input:get()
        assert(words>=0 and words<=127,'unbound attribute range')
        local headers={}
        for i=1,words*8 do headers[i]=input:get()%256 end
        for word=0,words-1 do
            for byte=0,7 do
                local bits=headers[word*8+8-byte]
                local id=word*64+byte*8
                while bits>0 do
                    if bits%2==1 then read(id) end
                    bits=math.floor(bits/2)
                    id=id+1
                end
            end
        end
    elseif mode==8 or mode==16 then
        local count=input:getShort()
        assert(count>=0 and count<=8129,'invalid attribute count')
        for i=1,count do read(mode==8 and input:get() or input:getShort()) end
    else assert(mode==0,'invalid attribute mode') end
    self:clear()
    state[self],state[temp]=state[temp],nil
end
function m:reset() self:clear() end
function m:saveSyncData(output) self:save(output) end
function m:loadSyncData(input) self:load(input,251) end
function m:readFromScript(script)
    local template=script:getTemplateContainer()
    if template then AttributeContainer.Copy(template,self) end
end
return function(operation,object)
    if operation=='methods' then return m end
    if operation=='isInstance' then return state[object]~=nil and state[object].schema==catalog.ids end
    if operation=='preflight' then
        assert(preflight(object).schema==catalog.ids,'custom attributes cannot be saved on an entity')
        return true
    end
    return create()
end
"#;

// Stable script class identities for the registered, zero-argument
// component constructors. No class lookup ever leaves the interpreter.
pub(super) fn install_factories(lua: &Lua, api: &Table) -> mlua::Result<()> {
    lua.load(FACTORIES).set_mode(ChunkMode::Text).call::<()>(api)
}

const FACTORIES: &str = r#"
local api=...
local descriptors={
    {ComponentType.Attributes,{'zombie.entity.components.attributes.AttributeContainer',false},{'zombie.scripting.entity.components.attributes.AttributesScript',false}},
    {ComponentType.FluidContainer,{'zombie.entity.components.fluids.FluidContainer',false},{'zombie.scripting.entity.components.fluids.FluidContainerScript',false}},
    {ComponentType.SpriteConfig,{'zombie.entity.components.spriteconfig.SpriteConfig',false},{'zombie.scripting.entity.components.spriteconfig.SpriteConfigScript',false}},
    {ComponentType.Lua,{'zombie.entity.components.lua.LuaComponent',false},{'zombie.scripting.entity.components.lua.LuaComponentScript',false}},
    {ComponentType.Parts,{'zombie.entity.components.parts.Parts',false},{'zombie.scripting.entity.components.parts.PartsScript',false}},
    {ComponentType.Signals,{'zombie.entity.components.signals.Signals',false},{'zombie.scripting.entity.components.signals.SignalsScript',false}},
    {ComponentType.Script,{'zombie.entity.components.script.EntityScriptInfo',false},nil},
    {ComponentType.UiConfig,{'zombie.entity.components.ui.UiConfig',false},{'zombie.scripting.entity.components.ui.UiConfigScript',false}},
    {ComponentType.CraftLogic,{'zombie.entity.components.crafting.CraftLogic',false},{'zombie.scripting.entity.components.crafting.CraftLogicScript',false}},
    {ComponentType.FurnaceLogic,{'zombie.entity.components.crafting.FurnaceLogic',false},{'zombie.scripting.entity.components.crafting.FurnaceLogicScript',false}},
    {ComponentType.MashingLogic,{'zombie.entity.components.crafting.MashingLogic',false},{'zombie.scripting.entity.components.crafting.MashingLogicScript',false}},
    {ComponentType.DryingLogic,{'zombie.entity.components.crafting.DryingLogic',false},{'zombie.scripting.entity.components.crafting.DryingLogicScript',false}},
    {ComponentType.MetaTag,{'zombie.entity.meta.MetaTagComponent',false},nil},
    {ComponentType.Resources,{'zombie.entity.components.resources.Resources',false},{'zombie.scripting.entity.components.resources.ResourcesScript',false}},
    {ComponentType.CraftBench,{'zombie.entity.components.crafting.CraftBench',false},{'zombie.scripting.entity.components.crafting.CraftBenchScript',false}},
    {ComponentType.CraftRecipe,{'zombie.entity.components.crafting.CraftRecipeComponent',false},{'zombie.scripting.entity.components.crafting.CraftRecipeComponentScript',false}},
    {ComponentType.DryingCraftLogic,{'zombie.entity.components.crafting.DryingCraftLogic',false},{'zombie.scripting.entity.components.crafting.DryingCraftLogicScript',false}},
    {ComponentType.ContextMenuConfig,{'zombie.entity.components.contextmenuconfig.ContextMenuConfig',false},{'zombie.scripting.entity.components.contextmenuconfig.ContextMenuConfigScript',false}},
    {ComponentType.SpriteOverlayConfig,{'zombie.entity.components.spriteconfig.SpriteOverlayConfig',false},{'zombie.scripting.entity.components.spriteconfig.SpriteOverlayConfigScript',false}},
    {ComponentType.CraftBenchSounds,{'zombie.entity.components.sounds.CraftBenchSounds',false},{'zombie.scripting.entity.components.sound.CraftBenchSoundsScript',false}},
    {ComponentType.WallCoveringConfig,{'zombie.entity.components.crafting.WallCoveringConfig',false},{'zombie.scripting.entity.components.crafting.WallCoveringConfigScript',false}},
}
local types,known,constructors={},{},{}
local klass,constructor={},{}
local classMT={__index=klass,__metatable=false}
local constructorMT={__index=constructor,__metatable=false}
function klass:getSimpleName() return known[self].short end
function klass:getName() return known[self].path end
function klass:isInstance(v)
    return types[self]~=nil and api.localComponentType(v)==types[self]
end
function constructor:getDeclaringClass() return self.class end
function constructor:getParameterTypes() return {} end
function constructor:isAccessible() return self.access end
function constructor:setAccessible(access) self.access=access==true end
function constructor:newInstance(...)
    local class=self:getDeclaringClass()
    local meta=assert(known[class],'unregistered component constructor')
    assert(select('#',...)==#self:getParameterTypes(),'unexpected constructor arguments')
    assert(meta.public or self:isAccessible(),'inaccessible component constructor')
    local value=meta.allocate(meta.kind)
    assert(value,'component constructor returned no object for '..meta.path)
    return value
end
local function describe(kind,row,allocate)
    local value=setmetatable({},classMT)
    known[value]={kind=kind,short=row[1]:match('([^.]+)$'),path=row[1],public=row[2],allocate=allocate}
    return value
end
local function lookup(class,declared,parameters)
    local meta=known[class]
    if not meta or not meta.allocate or parameters and #parameters>0 then return nil end
    if not declared and not meta.public then return nil end
    return setmetatable({class=class,access=false},constructorMT)
end
local function findConstructor(class)
    local ctor=lookup(class,false,nil)
    if not ctor then
        ctor=assert(lookup(class,true,nil),'missing no-argument constructor for '..class:getName())
        ctor:setAccessible(true)
    end
    return ctor
end
local scripts={}
local function createScript(class)
    local ctor=constructors[class]
    if not ctor then
        ctor=findConstructor(class)
        constructors[class]=ctor
    end
    return ctor:newInstance()
end
-- Reuse private allocation records, never a public handle. A released
-- wrapper may still be referenced by a script after its owner is gone.
local function newFactory(initial,maximum)
    return {pools={},initial=initial or 1024,maximum=maximum or 2147483647}
end
local factory=newFactory()
local pools,live=factory.pools,setmetatable({},{__mode='k'})
local released=setmetatable({},{__mode='k'})
local function newPool(class,capacity,maximum)
    local ctor=findConstructor(class)
    return api.entityPool(function() return {ctor=ctor} end,capacity or 16,maximum)
end
local function poolFor(class)
    if not pools[class] then pools[class]=newPool(class,factory.initial,factory.maximum) end
    return pools[class]
end
local function alloc(class)
    local pool=poolFor(class)
    local record=pool:obtain()
    local value=record.ctor:newInstance()
    assert(not value.entity and not live[value] and not released[value] and class:isInstance(value),
           'invalid component constructor result')
    live[value]=record
    return value
end
function api.componentReleased(value) return released[value]==true end
function api.retireComponent(value)
    local record=live[value]
    released[value]=true
    if record then
        live[value]=nil
        pools[record.ctor:getDeclaringClass()]:free(record)
    end
end
function ComponentType.ReleaseComponent(part)
    assert(part,'component required')
    if not live[part] or released[part] or api.hasCraftReservations(part) then return false end
    local owner=part.entity
    if owner then
        if not api.editablePreview(owner) and not api.fluidObjectSet[owner] then return false end
        if owner:getComponent(part:getComponentType())~=part then return false end
        return owner:releaseComponent(part)
    end
    -- World vessels are deliberately unparented for the water API.
    if api.isFluidPreview(part) then
        for obj in pairs(api.fluidObjectSet) do if obj.fluid==part then return false end end
        if api.isUnloadedVessel(part) then return false end
    end
    if not api.localComponentType(part) then return false end
    api.disposeComponent(part)
    return true
end
function ComponentType.FromClass(class) return types[class] or ComponentType.Undefined end
local function register(kind,part,script)
    if not kind then return end
    local class=describe(kind,part,kind.CreateComponent)
    types[class]=kind
    function kind:GetComponentClass() return class end
    if kind.CreateComponent then
        function kind:CreateComponent() return alloc(class) end
    end
    if script and kind.CreateComponentScript then
        scripts[kind]=describe(kind,script,kind.CreateComponentScript)
        function kind:CreateComponentScript() return createScript(scripts[self]) end
    end
end
for _,row in ipairs(descriptors) do register(row[1],row[2],row[3]) end
function ComponentType.Undefined:GetComponentClass() return nil end
"#;

const COMPONENTS: &str = r#"
local api,create,float=...
local script,item=api.scriptMethods,api.itemMethods
local function weak() return setmetatable({},{__mode='k'}) end
-- Store the attached component on the owner. Lua 5.1 weak-key
-- maps retain a key when the mapped value refers back to it.
local components,attached,templates=weak(),{},weak()
local attributes=ComponentType.Attributes
local fluid=ComponentType.FluidContainer
local function methods(m,kind)
    function m:getComponentType() return kind end
    function m:getClass() return kind:GetComponentClass() end
    function m:toString() return '[component: '..kind:name()..']' end
    function m:getOwner() return self.entity end
    m.getGameEntity=m.getOwner
    function m:isAddedToEngine()
        return self.entity~=nil and self.entity:isValidEngineEntity()
    end
    function m:getComponent(key)
        if self.entity then return self.entity:getComponent(key) end
    end
    function m:getUsingPlayer()
        if self.entity then return self.entity:getUsingPlayer() end
    end
    function m:isUsingPlayer(p) return self.entity~=nil and self.entity:isUsingPlayer(p) end
    function m:isRunningInMeta() return self.entity~=nil and self.entity:isMeta() end
    if not m.isQualifiesForMetaStorage then
        function m:isQualifiesForMetaStorage() return true end
    end
    function m:isValidOwnerType(t) return kind:isValidGameEntityType(t) end
    function m:isValid()
        return self.entity~=nil and self:isValidOwnerType(self.entity:getGameEntityType())
    end
    function m:isRenderLast() return kind:isRenderLast() end
    function m:getRenderLastPriority() return 1000 end
    function m:sendComponentEvent(kind) api.dispatchComponent(self,kind) end
end
methods(create('methods'),attributes)
methods(api.fluidMethods,fluid)
local origin,scriptKind,info,instances={},ComponentType.Script,{},weak()
local infoMT={__index=info,__metatable=false}
methods(info,scriptKind)
-- Extra component kinds share the same owner, bitsets, and transfer rules.
-- Storage is kept on each detached item so cycles can be collected.
local extra,byKind,extensions={},{},{}
function api.registerComponentKind(kind,mt,construct,check,dispose)
    assert(kind and ComponentType.FromId(kind:GetID())==kind,'unknown component type')
    assert(kind~=attributes and kind~=scriptKind and kind~=fluid and not byKind[kind],'duplicate component')
    local entry={kind=kind,check=check,dispose=dispose}
    byKind[kind]=entry
    extensions[#extensions+1]=entry
    local defaults={}
    methods(defaults,kind)
    for k,v in pairs(defaults) do if mt[k]==nil then mt[k]=v end end
    function kind:CreateComponent()
        local value=construct()
        assert(value and check(value) and not value.entity,'invalid component constructor')
        return value
    end
    if mt.readFromScript then
        function kind:CreateComponentFromScript(script)
            if not script or script.type~=self then return nil end
            local value=self:CreateComponent()
            value:readFromScript(script)
            return value
        end
    end
end
if api.registerResourceKind then api.registerResourceKind() end
local function extraCount(obj)
    return obj[extra] and #obj[extra] or 0
end
local function extraComponent(obj,kind)
    local list=obj[extra]
    if list then
        for i,part in ipairs(list) do
            if part:getComponentType()==kind then return part,i end
        end
    end
end
function scriptKind:CreateComponent()
    local part=setmetatable({},infoMT)
    instances[part]=true
    return part
end
function info:setOriginalScript(def)
    self.fullType=def:getScriptObjectFullType()
    self.originalItem=getScriptManager():getItem(self.fullType)==def
    self.script=def
end
function info:isOriginalIsItem() return self.originalItem==true end
function info:getOriginalScript() return self.fullType end
function info:getScript() return self.script end
function info:save(out)
    out:put(self.originalItem and 1 or 0)
    out:put(self.fullType and 1 or 0)
    if self.fullType then GameWindow.WriteString(out,self.fullType) end
end
function info:load(input,version)
    local isItem,name,def=input:get()~=0
    if input:get()~=0 then
        name=GameWindow.ReadString(input)
        local manager=getScriptManager()
        if isItem then def=manager:getItem(name)
        elseif manager.getGameEntityScript then
            def=manager:getGameEntityScript(name)
            if not def and api.findScript then def=api.findScript(ScriptType.Entity,name) end
        end
    end
    self.originalItem,self.fullType,self.script=isItem,name,def
end
info.saveSyncData=info.save
function info:loadSyncData(input) self:load(input,251) end
local function remember(owner,def)
    if owner[origin]~=nil then return end
    local ref=scriptKind:CreateComponent()
    ref:setOriginalScript(def)
    ref.entity=owner
    owner[origin]=ref
end
function attributes:CreateComponent() return create() end
local parts={}
local partMT={__index=parts,__metatable=false}
function attributes:CreateComponentScript()
    local part=api.baseScriptObject(ScriptType.EntityComponent,setmetatable({values={},type=attributes},partMT))
    part:InitLoadPP(attributes:name())
    return part
end
function parts:PreReload() self.values={}; self.template=nil end
function parts:getName()
    local parent=self:getParent()
    return parent and parent:getScriptObjectName() or 'UnknownScriptName'
end
local function putAttribute(self,id,value)
    local values=self.values
    self.template=nil
    for i=1,#values,2 do
        if values[i]==id then values[i+1]=value return end
    end
    values[#values+1],values[#values+2]=id,value
end
function parts:parseKeyValue(name,value)
    local key=Attribute.TypeFromName(name:match('^%s*(.-)%s*$'))
    if not key then return false end
    putAttribute(self,key:id(),value)
    return true
end
function parts:load(block)
    for i=0,block.values:size()-1 do
        local pair=block.values:get(i)
        self:parseKeyValue(pair:getKey(),pair:getValue():match('^%s*(.-)%s*$'))
    end
end
function parts:copyFrom(other)
    assert(other.type==attributes,'invalid attribute script')
    for i=1,#other.values,2 do putAttribute(self,other.values[i],other.values[i+1]) end
end
function parts:OnScriptsLoaded(mode)
    self:getTemplateContainer()
end
function parts:getTemplateContainer()
    if not self.template and #self.values>0 then
        local result=create()
        for i=1,#self.values,2 do
            local key=Attribute.TypeFromId(self.values[i])
            result:putFromScript(key,self.values[i+1])
        end
        self.template=result
        templates[result]=true
    end
    return self.template
end
function attributes:CreateComponentFromScript(part)
    local result=self:CreateComponent()
    result:readFromScript(part)
    return result
end
local function component(def,force)
    if components[def] then return components[def] end
    local values=def[16] and def[16].attributes
    if not values and not force then return nil end
    local result=attributes:CreateComponentScript()
    if values then
        for i=1,#values,2 do putAttribute(result,values[i],values[i+1]) end
    end
    result:setParent(def)
    result:InitLoadPP(def:getScriptObjectName())
    components[def]=result
    return result
end
function script:LoadAttribute(name,value)
    local key=Attribute.TypeFromName(name:match('^%s*(.-)%s*$'))
    if not key then return false end
    putAttribute(component(self,true),key:id(),value)
    return true
end
local vesselScripts=weak()
local function fluidComponent(def)
    if not def[16] or not def[16].fluidScript then return nil end
    if not vesselScripts[def] then vesselScripts[def]=api.fluidTemplate(def,def[16]) end
    return vesselScripts[def]
end
function script:getComponentScriptFor(key)
    if key==attributes then return component(self,false) end
    if key==fluid then return fluidComponent(self) end
end
function script:containsComponent(key) return self:getComponentScriptFor(key)~=nil end
function script:hasComponents() return component(self,false)~=nil or fluidComponent(self)~=nil end
function script:getComponentScripts()
    local list=ArrayList.new()
    local part=component(self,false)
    if part then list:add(part) end
    local vessel=fluidComponent(self)
    if vessel then list:add(vessel) end
    return list
end
-- Instance templates are detached from both the script and other items.
-- A new native snapshot supersedes edits to this view.
function item:getAttributes()
    if self[attached]==false then return nil end
    if self[attached] then return self[attached] end
    local def=self:getScriptItem()
    if not def then return nil end
    local part=def:getComponentScriptFor(attributes)
    if not part then return nil end
    local result=attributes:CreateComponentFromScript(part)
    result.entity=self
    self[attached]=result
    remember(self,def)
    return result
end
item.attrib=item.getAttributes
function item:getComponent(key)
    if key==attributes then return self:attrib() end
    if key==ComponentType.FluidContainer then return self:getFluidContainer() end
    if key==scriptKind then
        if self[origin]==nil then self:attrib() end
        return self[origin] or nil
    end
    if byKind[key] then return (extraComponent(self,key)) end
end
function item:hasComponents()
    return self:attrib()~=nil or self:getFluidContainer()~=nil or not not self[origin] or extraCount(self)>0
end
function item:componentSize()
    return (self:attrib() and 1 or 0)+(self:getFluidContainer() and 1 or 0)+(self[origin] and 1 or 0)+extraCount(self)
end
function item:hasComponent(key) return self:getComponent(key)~=nil end
function item:getComponentForIndex(i)
    local first=self:attrib()
    if first then
        if i==0 then return first end
        i=i-1
    end
    local vessel=self:getFluidContainer()
    if vessel then
        if i==0 then return vessel end
        i=i-1
    end
    if self[origin] then
        if i==0 then return self[origin] end
        i=i-1
    end
    if self[extra] then return self[extra][i+1] end
end
function item:getComponentFromID(id) return self:getComponent(ComponentType.FromId(id)) end
function item:containsComponent(value)
    if not value then return false end
    if self:attrib()==value or self:getFluidContainer()==value or self[origin]==value then return true end
    for i=1,extraCount(self) do if self[extra][i]==value then return true end end
    return false
end
function item:getComponentAny(...)
    for i=1,select('#',...) do
        local value=self:getComponent((select(i,...)))
        if value then return value end
    end
end
function item:hasComponentAny(...) return self:getComponentAny(...)~=nil end
function item:getUsingPlayer() return self.usingPlayer end
function item:setUsingPlayer(player) self.usingPlayer=player end
function item:isUsingPlayer(player) return player~=nil and self.usingPlayer==player end
function item:isMeta() return self:getGameEntityType()==GameEntityType.MetaEntity end
function item:getExceptionCompatibleString()
    local def=self:getScriptItem()
    if not def then return 'ENTITY[anonymous]' end
    return 'ITEM_ENTITY[id='..self:getRegistry_id()..', name='..def:getName()..
        ', type='..def:getScriptObjectFullType()..', vanilla='..tostring(self:isVanilla())..']'
end
function item:getSpriteConfig() return self:getComponent(ComponentType.SpriteConfig) end
function item:getEntityScript()
    local info=self:getComponent(ComponentType.Script)
    if info then return info:getScript() end
end
function item:getEntityFullTypeDebug()
    local info=self:getComponent(ComponentType.Script)
    return info and info:getOriginalScript() or '<anonymous>'
end
-- Pools are confined to this VM. No wrapper ever goes back into a
-- pool with references to an owner, a staged component or an event.
local pool={}
local poolMT={__index=pool,__metatable=false}
function api.entityPool(construct,initial,maximum)
    assert(type(construct)=='function','missing pool constructor')
    local capacity,limit=initial or 16,maximum or 2147483647
    assert(capacity>=0 and limit>=0 and capacity%1==0 and limit%1==0,'invalid pool capacity')
    return setmetatable({make=construct,freeObjects=Array.new(false,capacity),peak=0,max=limit},poolMT)
end
function pool:newObject() return self.make() end
function pool:obtain()
    if self:getFree()==0 then return self:newObject() end
    return self.freeObjects:pop()
end
function pool:reset(v) if v.reset then v:reset() end end
function pool:discard(v) self:reset(v) end
function pool:getFree() return self.freeObjects.size end
function pool:free(v)
    assert(v,'nil pooled object')
    if self:getFree()>=self.max then self:discard(v) return end
    self:reset(v)
    self.freeObjects:add(v)
    self.peak=math.max(self.peak,self:getFree())
end
function pool:fill(n)
    for i=1,math.min(n,self.max-self:getFree()) do self.freeObjects:add(self:newObject()) end
    self.peak=math.max(self.peak,self:getFree())
end
function pool:freeAll(values)
    assert(values and values~=self.freeObjects,'invalid pool batch')
    for i=0,values.size-1 do
        local v=values:get(i)
        if v then self:free(v) end
    end
end
function pool:clear()
    for i=0,self:getFree()-1 do self:discard(self.freeObjects:get(i)) end
    self.freeObjects:clear()
end

-- Dedicated slots remain the serialization order. Build an index over
-- those slots so an item keeps its own bitsets across reallocation.
local recordSlot,container={},{}
local containerMT={__index=container,__metatable=false}
local containers=api.entityPool(function()
    return setmetatable({bits=BitSet.new(),buckets=BitSet.new(),slots={},parts=Array.new(false,8),
                         renderers=0},containerMT)
end,8,256)
function container:size() return self.parts.size end
function container:isEmpty() return self:size()==0 end
function container:getCapacity() return ComponentType.MAX_ID_INDEX end
function container:getComponentBits() return self.bits end
function container:getBucketBits() return self.buckets end
function container:getComponentOperationHandler() return self.handler end
function container:setComponentOperationHandler(value) self.handler=value end
function container:isIdenticalTo(other)
    return other~=nil and (other==self or self.bits:equals(other.bits))
end
function container:get(kind)
    return kind and self.slots[kind:GetID()] or nil
end
function container:getForIndex(i)
    if i>=0 and i<self:size() then return self.parts:get(i) end
end
function container:contains(part)
    if not part then return false end
    local kind=part.getComponentType and part:getComponentType() or part
    return self:get(kind)~=nil
end
function container:removeIndex(i)
    local part=self:getForIndex(i)
    if not part then return end
    local id=part:getComponentType():GetID()
    self.slots[id]=nil
    self.parts:removeIndex(i)
    self.bits:clear(id)
    if part:isRenderLast() then self.renderers=self.renderers-1 end
    return part
end
function container:remove(kind)
    local part=self:get(kind)
    if part then return self:removeIndex(self.parts:indexOf(part,true)) end
end
function container:removeComponent(part)
    if not part or self:get(part:getComponentType())~=part then return false end
    return self:remove(part:getComponentType())==part
end
function container:add(part)
    local kind=part:getComponentType()
    local id=kind:GetID()
    assert(id>=0 and id<self:getCapacity(),'component type out of bounds')
    if self:get(kind)==part then return end
    self:remove(kind)
    self.slots[id]=part
    self.parts:add(part)
    self.bits:set(id)
    if part:isRenderLast() then self.renderers=self.renderers+1 end
end
function container:hasRenderers() return self.renderers>0 end
function container:reset()
    while not self:isEmpty() do self:removeIndex(self:size()-1) end
    self.bits:clear()
    self.buckets:clear()
    -- Both bitsets can outlive the original item in a script.
    self.bits,self.buckets=BitSet.new(),BitSet.new()
    self.handler,self.entity=nil,nil
    self.renderers=0
end
local function unbind(entry)
    assert(entry:isEmpty() and not entry.entity,'releasing attached component index')
    containers:free(entry)
end
function container:release()
    local owner=self.entity
    assert(owner and not owner:isAddedOrScheduledForEngine() and not owner:isScheduledForEngineRemoval(),
           'entity still registered')
    assert(self.buckets:length()==0 and self:isEmpty(),'nonempty component index')
    owner[recordSlot],self.entity=nil,nil
    unbind(self)
end
local function ensureComponents(owner)
    local entry=owner[recordSlot]
    if not entry or entry.entity~=owner then
        entry=containers:obtain()
        owner[recordSlot],entry.entity=entry,owner
    end
    local count=owner:componentSize()
    local same=entry:size()==count
    if same then
        for i=0,count-1 do
            if owner:getComponentForIndex(i)~=entry:getForIndex(i) then same=false break end
        end
    end
    if not same then
        while not entry:isEmpty() do entry:removeIndex(entry:size()-1) end
        for i=0,count-1 do entry:add(owner:getComponentForIndex(i)) end
    end
    return entry
end
function item:hasRenderers()
    if api.editablePreview(self) then return ensureComponents(self):hasRenderers() end
    for i=0,self:componentSize()-1 do
        if self:getComponentForIndex(i):isRenderLast() then return true end
    end
    return false
end
function item:getComponentBits()
    if self[recordSlot] or self:hasComponents() then return ensureComponents(self):getComponentBits() end
end
function item:getBucketBits()
    if self[recordSlot] or self:hasComponents() then return ensureComponents(self):getBucketBits() end
    return api.emptyBucketBits()
end
function item:getComponentOperationHandler()
    if self[recordSlot] then return ensureComponents(self):getComponentOperationHandler() end
end
function item:setComponentOperationHandler(handler)
    if self[recordSlot] or self:hasComponents() then ensureComponents(self):setComponentOperationHandler(handler) end
end
-- Only detached factory instances can change their component graph.
-- Never transfer a component out of a delivered inventory or a template.
local function componentType(value)
    if api.componentReleased and api.componentReleased(value) then return end
    if create('isInstance',value) and not templates[value] then return attributes end
    if api.isFluidPreview(value) then return fluid end
    if instances[value] then return scriptKind end
    for _,entry in ipairs(extensions) do
        if entry.check(value) then return entry.kind end
    end
end
api.localComponentType=componentType
local function reservedComponent(owner,part)
    return api.hasCraftReservations(part) or api.hasCraftReservations(owner:getComponent(ComponentType.Resources))
end
function item:removeComponent(value)
    if not api.canChangeComponents() then return nil end
    if not api.editablePreview(self) or value==nil then return nil end
    local kind=componentType(value) or value
    local old=self:getComponent(kind)
    if not old or old.entity~=self or value~=kind and value~=old then return nil end
    if reservedComponent(self,old) then return nil end
    local record=ensureComponents(self)
    if kind==attributes then self[attached]=false
    elseif kind==scriptKind then self[origin]=false
    elseif byKind[kind] then
        local _,index=extraComponent(self,kind)
        table.remove(self[extra],index)
    else self.fluid=nil end
    assert(record:removeComponent(old),'component was not indexed')
    old.entity=nil
    api.componentChange(self,true)
    return old
end
function api.disposeComponent(old)
    assert(old and not old.entity,'component still attached')
    if create('isInstance',old) then old:reset()
    elseif instances[old] then
        old.originalItem,old.fullType,old.script=nil,nil,nil
        instances[old]=nil
    elseif api.isFluidPreview(old) then FluidContainer.DisposeContainer(old)
    else
        local entry=byKind[old:getComponentType()]
        if entry and entry.dispose then entry.dispose(old) end
    end
    if api.retireComponent then api.retireComponent(old) end
end
function item:releaseComponent(value)
    local old=self:removeComponent(value)
    if not old then return false end
    api.disposeComponent(old)
    return true
end
function api.canReleaseItemParts(obj)
    if not api.editablePreview(obj) then return false end
    local index=ensureComponents(obj)
    if index:size()~=item.componentSize(obj) then return false end
    for i=0,index:size()-1 do
        local part=index:getForIndex(i)
        local kind=componentType(part)
        if not kind or not index:contains(kind) or not index:contains(part)
            or part.entity~=obj or reservedComponent(obj,part) then
            return false
        end
        if part:getComponentType()==ComponentType.Resources then
            for n=0,part.entries:size()-1 do
                local entry=part.entries:get(n)
                if not entry:isEmpty() or api.hasCraftReservations(entry) then return false end
            end
        end
    end
    return true
end
function api.releaseItemParts(obj)
    assert(api.canReleaseItemParts(obj),'invalid or reserved component')
    for i=item.componentSize(obj)-1,0,-1 do
        local part=item.getComponentForIndex(obj,i)
        assert(item.releaseComponent(obj,part),'unable to release component')
    end
    obj[attached],obj[origin],obj[extra]=false,false,nil
    ensureComponents(obj):release()
end
function item:addComponent(value)
    if not api.canChangeComponents() then return false end
    if not api.editablePreview(self) or value==nil or self:componentSize()>=127 then return false end
    if reservedComponent(self,value) then return false end
    local kind=componentType(value)
    if not kind or self:hasComponent(kind) then return false end
    if byKind[kind] and not kind:isValidGameEntityType(self:getGameEntityType()) then return false end
    if value.entity and value.entity:removeComponent(value)~=value then return false end
    local record=ensureComponents(self)
    if kind==attributes then self[attached]=value
    elseif kind==scriptKind then self[origin]=value
    elseif byKind[kind] then
        local list=self[extra] or {}
        list[#list+1]=value
        self[extra]=list
    else self.fluid=value end
    value.entity=self
    record:add(value)
    api.componentChange(self)
    return true
end
item.requiresEntitySave=item.hasComponents
local factory={}
GameEntityFactory=factory
GameEntityUtil={getCloseWindowDistance=function() return 10 end}
function api.createFromDefinition(owner,def,first)
    if not api.canChangeComponents() then return false end
    if not api.editablePreview(owner) or not def or not def:hasComponents() then return false end
    if owner[attached] or owner[origin] or extraCount(owner)>0 then return false end
    local part=def:getComponentScriptFor(attributes)
    local template=def:getComponentScriptFor(fluid)
    if not part and not template then return false end
    local fields=part and attributes:CreateComponentFromScript(part)
    local vessel=template and not owner:getFluidContainer() and fluid:CreateComponentFromScript(template)
    if fields then fields.entity=owner end
    if vessel then vessel.entity,owner.fluid=owner,vessel end
    owner[attached],owner[origin]=fields,nil
    remember(owner,def)
    if owner[recordSlot] then ensureComponents(owner) end
    api.componentChange(owner)
    api.connectComponents(owner,first)
    return true
end
function factory.CreateInventoryItemEntity(owner,def,first)
    if not api.editablePreview(owner) or owner:getFluidContainer() then return end
    api.createFromDefinition(owner,def,first)
end
local function canEdit(owner)
    return api.editablePreview(owner) or api.fluidObjectSet and api.fluidObjectSet[owner]
end
local function applyParts(owner,remove,...)
    if not canEdit(owner) then return end
    local replace,start=true,1
    if not remove and type((...))=='boolean' then replace,start=(...),2 end
    local function apply(value)
        if value==nil then return end
        local kind=componentType(value)
        if not api.editablePreview(owner) and not byKind[kind or value] then return end
        if remove then
            if kind and owner:containsComponent(value) or not kind and owner:hasComponent(value) then
                owner:releaseComponent(value)
            end
        elseif kind then
            if byKind[kind] and not kind:isValidGameEntityType(owner:getGameEntityType()) then return end
            if reservedComponent(owner,value) then return end
            if value.entity then
                if value.entity==owner or not canEdit(value.entity) or
                    value.entity:getComponent(kind)~=value or reservedComponent(value.entity,value) then return end
            end
            if owner:hasComponent(kind) and (not replace or not owner:releaseComponent(kind)) then return end
            owner:addComponent(value)
        end
    end
    local n=select('#',...)
    if n<start then return end
    local one=select(start,...)
    if n==start and type(one)=='table' and not componentType(one) and not one.GetID then
        if one.iterator then
            local it=one:iterator()
            while it:hasNext() do apply(it:next()) end
        elseif one.size and one.get then
            for i=0,one:size()-1 do apply(one:get(i)) end
        else
            for i=1,#one do apply(one[i]) end
        end
    else
        for i=start,n do apply((select(i,...))) end
    end
    api.connectComponents(owner,false)
end
function factory.AddComponents(owner,...) applyParts(owner,false,...) end
factory.AddComponent=factory.AddComponents
function factory.RemoveComponents(owner,...) applyParts(owner,true,...) end
factory.RemoveComponent=factory.RemoveComponents
factory.RemoveComponentTypes=factory.RemoveComponents
factory.RemoveComponentType=factory.RemoveComponents
function factory.TransferComponent(source,target,kind)
    if source==target or not canEdit(source) or not canEdit(target) then return end
    local part=source:getComponent(kind)
    if part and part.entity==source then applyParts(target,false,part) end
end
function factory.TransferComponents(source,target)
    if source==target or not canEdit(source) or not canEdit(target) then return end
    if not source:hasComponents() then return end
    local config=source:getSpriteConfig()
    if config and config:isValidMultiSquare() then return end
    local grid=source.getSpriteGrid and source:getSpriteGrid()
    if grid and (grid:getWidth()>1 or grid:getHeight()>1) then return end
    local parts={}
    for i=0,source:componentSize()-1 do
        local part=source:getComponentForIndex(i)
        if part.entity~=source or not componentType(part) then return end
        parts[#parts+1]=part
    end
    applyParts(target,false,parts)
end
function item:saveEntity(out)
    local fields=self:getComponent(attributes)
    if fields then create('preflight',fields) end
    local vessel=self:getFluidContainer()
    if vessel then api.checkFluidFrame(vessel) end
    for i=1,extraCount(self) do
        local part=self[extra][i]
        assert(part.save and part.load,'component payload requires a registered codec')
        api.preflightScriptComponent(part)
    end
    local count=self:componentSize()
    assert(count<=127,'too many components')
    out:put(count)
    for i=0,count-1 do
        local part=self:getComponentForIndex(i)
        local header=out:position()
        out:putInt(0)
        local start=out:position()
        out:putShort(part:getComponentType():GetID())
        part:save(out)
        local finish=out:position()
        out:position(header)
        out:putInt(finish-start)
        out:position(finish)
    end
end
-- Decode into an independent vessel. Keep existing references alive
-- when scripts reload a component without detaching the owner.
local function customDefinition(owner)
    local p=owner:getProperties()
    if not p or not p:has('IsMoveAble') or not p:has('CustomItem') then return end
    local name=p:get('CustomItem')
    local manager=getScriptManager()
    local def=name and manager:FindItem(name)
    if def and manager:getItem(def:getScriptObjectFullType())==def then return def end
end
local function installVessel(owner,incoming,inventory)
    local live=owner:getFluidContainer()
    if live then
        for _,p in ipairs(live.portions or {}) do p:setParent(nil) FluidInstance.Release(p) end
        for _,field in ipairs({'type','amount','capacity','color','customColor','portions','whitelist',
            'blacklist','name','rain','locked','opened','hidden'}) do
            live[field]=incoming[field]
        end
        incoming.portions=nil
        for _,p in ipairs(live.portions or {}) do p:setParent(live) end
        FluidContainer.DisposeContainer(incoming)
        return live
    end
    owner.fluid=incoming
    if inventory then incoming.entity=owner end
    return incoming
end
function api.installSyncedVessel(owner,incoming)
    assert(api.fluidObjectSet[owner] and api.scratchSquare(owner:getSquare())
        and api.isFluidPreview(incoming) and not incoming.entity,'private fluid object required')
    assert(api.canChangeComponents() and not reservedComponent(owner,nil),'component is busy')
    local previous=owner:getFluidContainer()
    assert(owner.fluid==previous and (not previous or api.writableFluid(previous)
        and not previous.entity and previous~=incoming),'invalid fluid owner')
    api.checkFluidFrame(incoming)
    local result=installVessel(owner,incoming,false)
    api.componentChange(owner)
    api.connectComponents(owner,false)
    return result
end
-- Decode the entire record before replacing components. Unknown blocks
-- are skipped using the signed frame length, never an inferred payload size.
local function loadParts(self,input,version,loaded,inventory,staged)
    assert(api.canChangeComponents(),'component load during bucket update')
    assert(not reservedComponent(self,nil),'active item reservations')
    local shape
    if inventory and staged then
        shape={bits=BitSet.new()}
        for i=0,self:componentSize()-1 do
            shape.bits:set(self:getComponentForIndex(i):getComponentType():GetID())
        end
    end
    local count=input:get()
    assert(count>=0 and count<=127,'invalid component count')
    local incoming,seen={},{}
    local total=self:componentSize()
    local queue,resources
    for i=1,count do
        local length=input:getInt()
        assert(length>=2 and length<=1048576,'invalid component length')
        local finish=input:position()+length
        local id=input:getShort()
        local kind=ComponentType.FromId(id)
        if kind==fluid or kind==attributes or kind==scriptKind
            or byKind[kind] and kind:isValidGameEntityType(self:getGameEntityType()) then
            assert(not seen[kind],'duplicate component')
            seen[kind]=true
            local current=self:getComponent(kind)
            if not current then
                total=total+1
                assert(total<=127,'too many components')
            elseif kind==fluid then
                if inventory then
                    assert(api.isFluidPreview(current) and current.entity==self,'invalid fluid owner')
                else
                    assert(self.fluid==current,'invalid fluid owner')
                end
            else
                assert(current.entity==self and componentType(current)==kind,'component owner mismatch')
                assert(not reservedComponent(self,current),'active item reservations')
            end
            local part=kind:CreateComponent()
            assert(part.load and part.save,'component payload requires a registered codec')
            if api.loadEntityPart then
                local reserve=api.loadEntityPart(part,input,version)
                if reserve then
                    assert(not queue,'multiple processors competing for one resource snapshot')
                    queue=reserve
                end
            else part:load(input,version) end
            if kind==ComponentType.Resources then resources=part end
            if not inventory and kind==scriptKind then
                local script=assert(part:getScript(),'unknown IsoObject script')
                if part:isOriginalIsItem() then
                    assert(getScriptManager():getItem(part:getOriginalScript())==script and
                        (api.isMetaEntity(self) or customDefinition(self)==script),'unexpected custom item script')
                end
            end
            assert(input:position()<=finish,'component exceeds block')
            incoming[#incoming+1]={kind=kind,part=part,previous=current}
        end
        if staged then
            assert(kind and seen[kind] and input:position()==finish,'unsupported item component')
        end
        input:position(finish)
    end
    -- Script identity and fluid frames can arrive in either order.
    local def=inventory and self:getScriptItem() or nil
    local vessel
    for _,entry in ipairs(incoming) do
        if entry.kind==scriptKind then def=entry.part:getScript()
        elseif entry.kind==fluid then vessel=entry.part end
    end
    if vessel and def then
        local template=def:getComponentScriptFor(fluid)
        if template then
            vessel.sound,vessel.clean=template:getCustomDrinkSound(),template:isFilledWithCleanWater()
            vessel.rate=template:getTransferRate()
        end
    end
    -- Processor payloads may precede the resources they refer to.
    -- Bind against the freshly decoded store only, never the live one.
    local claim=queue and queue(assert(resources,'missing craft store in entity snapshot'))
    local function apply()
        if shape then
            assert(ensureComponents(self):isIdenticalTo(shape),'item components changed during load')
        end
    if loaded then loaded:clear() end
    for _,entry in ipairs(incoming) do
        local kind,part,previous=entry.kind,entry.part,entry.previous
        if kind==fluid then
            part=installVessel(self,part,inventory)
        elseif byKind[kind] then
            local list=self[extra] or {}
            self[extra]=list
            if previous then
                local _,slot=extraComponent(self,kind)
                previous.entity=nil
                    api.disposeComponent(previous)
                list[slot]=part
            else list[#list+1]=part end
            part.entity=self
        else
            if previous then
                if kind==attributes then AttributeContainer.Copy(part,previous)
                else previous.originalItem,previous.fullType,previous.script=part.originalItem,part.fullType,part.script end
                part=previous
            end
            self[kind==attributes and attached or origin]=part
            part.entity=self
        end
        if loaded then loaded:add(part) end
    end
        if inventory and self[recordSlot] then ensureComponents(self) end
        if claim then claim() end
    api.componentChange(self)
    api.connectComponents(self,false)
    end
    if staged then
        if staged=='world-inventory' then return apply,seen end
        return apply
    end
    apply()
end
function api.stageItemComponents(self,input,version)
    return loadParts(self,input,version,nil,true,true)
end
function api.stageObjectComponents(self,input,version)
    assert(api.fluidObjectSet[self],'detached entity required')
    return loadParts(self,input,version,nil,false,true)
end
function api.stageDropComponents(self,input,version)
    assert(api.fluidObjectSet[self],'detached entity required')
    return loadParts(self,input,version,nil,false,'world-inventory')
end
function item:loadEntity(input,version,loaded)
    assert(api.editablePreview(self),'detached inventory required')
    loadParts(self,input,version,loaded,true)
end
-- A local IsoObject may own entity components in addition to its vessel.
-- Water and world drops keep their existing, separate ownership rules.
-- Transfer the existing component instances, including reserved resources.
-- Every owner changes before a connect callback can observe the new entity.
function api.moveMetaParts(from,to,marker)
    assert(api.isMetaEntity(from)~=api.isMetaEntity(to),'invalid meta transfer')
    local parts=from[extra]
    to.fluid,to[extra],to[origin],to[attached]=from.fluid,parts,from[origin],from[attached]
    from.fluid,from[extra],from[origin],from[attached]=nil,nil,nil,nil
    if to[attached] then to[attached].entity=to end
    if to[origin] then to[origin].entity=to end
    for _,part in ipairs(parts or {}) do part.entity=to end
    if marker then
        from[extra]={marker}
        marker.entity=from
    end
end
function api.stageMetaComponents(self,input,version)
    assert(api.isMetaEntity(self),'private meta entity required')
    return loadParts(self,input,version,nil,false,true)
end
function api.bindExtraComponents(m,objects)
    local current,worldFluid=m.getComponent,m.getFluidContainer
    local function fluidAt(owner)
        if api.isMetaEntity(owner) then return owner.fluid end
        return worldFluid(owner)
    end
    function m:getComponent(kind)
        if byKind[kind] then return (extraComponent(self,kind)) end
        if kind==attributes then return self[attached] end
        if kind==scriptKind then return self[origin] end
        return current(self,kind)
    end
    function m:componentSize()
        return (fluidAt(self) and 1 or 0)+extraCount(self)+(self[attached] and 1 or 0)+(self[origin] and 1 or 0)
    end
    function m:hasComponents() return self:componentSize()>0 end
    function m:getComponentForIndex(i)
        local vessel=fluidAt(self)
        if vessel then
            if i==0 then return vessel end
            i=i-1
        end
        if self[attached] then
            if i==0 then return self[attached] end
            i=i-1
        end
        if self[origin] and i==extraCount(self) then return self[origin] end
        if self[extra] then return self[extra][i+1] end
    end
    function m:containsComponent(value)
        if not value then return false end
        if fluidAt(self)==value or self[attached]==value or self[origin]==value then return true end
        for i=1,extraCount(self) do if self[extra][i]==value then return true end end
        return false
    end
    function m:getResources() return self:getComponent(ComponentType.Resources) end
    function m:attrib() return self[attached] end
    api.installCraftAccessors(m)
    -- Construct and validate every part before assigning any owner.
    -- A multi-tile slave only receives its tile config and script.
    function api.prepareObjectEntity(owner,definition,first)
        if not objects[owner] or owner:hasComponents() or not definition then return nil end
        if type(definition)=='string' then definition=api.objectDefinition(definition) end
        if not definition or not definition.getScriptObjectFullType or not definition.getComponentScripts then return nil end
        local name=definition:getScriptObjectFullType()
        local custom=customDefinition(owner)==definition
        if not name or not custom and not api.isEntityDefinition(definition)
            and api.objectDefinition(name)~=definition then return nil end
        local parts=definition:getComponentScripts()
        if not parts or parts:size()>126 then return nil end
        local list,seen,fields,vessel={},{}
        local sprite=definition:getComponentScriptFor(ComponentType.SpriteConfig)
        local master=true
        if sprite then
            local part=ComponentType.SpriteConfig:CreateComponentFromScript(sprite)
            if not part then return nil end
            part.entity=owner
            if not part:isValid() then part.entity=nil return nil end
            master=part:isMultiSquareMaster()
            part.entity=nil
            list[1]=part
        end
        for i=0,parts:size()-1 do
            local script=parts:get(i)
            local kind=script and script.type
            if not kind or seen[kind] or definition:getComponentScriptFor(kind)~=script then return nil end
            seen[kind]=true
            if script~=sprite and master then
                if kind~=attributes and kind~=fluid and not byKind[kind] or not kind.CreateComponentFromScript
                    or not kind:isValidGameEntityType(owner:getGameEntityType()) then return nil end
                local part=kind:CreateComponentFromScript(script)
                if not part or part.entity or componentType(part)~=kind then return nil end
                if kind==attributes then fields=part
                elseif kind==fluid then vessel=part else list[#list+1]=part end
            end
        end
        local info=scriptKind:CreateComponent()
        info:setOriginalScript(definition)
        if info:isOriginalIsItem()~=custom then return nil end
        return function()
            if not api.canChangeComponents() then return false end
            if not objects[owner] or owner:hasComponents() then return false end
            if custom and customDefinition(owner)~=definition then return false end
            if fields then owner[attached]=fields fields.entity=owner end
            if vessel then owner.fluid=vessel end
            for _,part in ipairs(list) do part.entity=owner end
            owner[extra],owner[origin],info.entity=list,info,owner
            api.componentChange(owner)
            api.connectComponents(owner,first==true)
            return true
        end
    end
    function api.createLoadedEntity(owner)
        if not objects[owner] or not api.scratchSquare(owner:getSquare()) then return false end
        local p=owner:getProperties()
        if not p then return true end
        if p:has('IsMoveAble') and p:has('CustomItem') then
            local apply=api.prepareObjectEntity(owner,customDefinition(owner),true)
            return apply and apply() or false
        end
        if not p:has(IsoFlagType.EntityScript) then return true end
        local name=p:get('EntityScriptName')
        local apply=name and api.prepareObjectEntity(owner,name,true)
        return apply and apply() or false
    end
    function factory.CreateIsoEntityFromCellLoading(owner)
        api.createLoadedEntity(owner)
    end
    function factory.CreateIsoObjectEntity(owner,definition,first)
        local apply=api.prepareObjectEntity(owner,definition,first)
        if apply then apply() end
    end
    function m:addComponent(value)
        if not api.canChangeComponents() then return false end
        if not objects[self] or not value or self:componentSize()>=127 then return false end
        if api.hasCraftReservations(value) or api.hasCraftReservations(self:getResources()) then return false end
        local kind=componentType(value)
        if not byKind[kind] or self:hasComponent(kind) or not kind:isValidGameEntityType(self:getGameEntityType()) then return false end
        if value.entity and (not objects[value.entity] or value.entity:removeComponent(value)~=value) then return false end
        local list=self[extra] or {}
        list[#list+1],self[extra],value.entity=value,list,self
        api.componentChange(self)
        return true
    end
    function m:removeComponent(value)
        if not api.canChangeComponents() then return nil end
        if not objects[self] or not value then return nil end
        local kind=componentType(value) or value
        if kind==scriptKind or kind==attributes then
            local key=kind==attributes and attached or origin
            local part=self[key]
            if not part or part.entity~=self or value~=part and value~=kind
                or reservedComponent(self,part) then return nil end
            self[key],part.entity=nil,nil
            api.componentChange(self,true)
            return part
        end
        if not byKind[kind] then return nil end
        local part,index=extraComponent(self,kind)
        if reservedComponent(self,part) then return nil end
        if not part or part.entity~=self or (value~=part and value~=kind) then return nil end
        table.remove(self[extra],index)
        part.entity=nil
        api.componentChange(self,true)
        return part
    end
    function m:releaseComponent(value)
        local old=self:removeComponent(value)
        if not old then return false end
        api.disposeComponent(old)
        return true
    end
    m.requiresEntitySave=m.hasComponents
    m.saveEntity=item.saveEntity
    m.connectComponents=item.connectComponents
    m.sendComponentEvent=item.sendComponentEvent
    function m:loadEntity(input,version,loaded)
        assert(objects[self],'detached entity required')
        loadParts(self,input,version,loaded,false)
    end
end
local X,Y,Z=Attribute.OriginX,Attribute.OriginY,Attribute.OriginZ
function item:canHaveOrigin()
    local fields=self:attrib()
    return fields~=nil and fields:contains(X) and fields:contains(Y)
end
function item:hasOrigin()
    return self:canHaveOrigin() and (self:attrib():getAttribute(X):getIntValue()~=0
        or self:attrib():getAttribute(Y):getIntValue()~=0)
end
local function coordinates(axis,key)
    item['getOrigin'..axis]=function(self)
        if self:hasOrigin() then
            local a=self:attrib():getAttribute(key)
            if a then return a:getIntValue() end
        end
        return 0
    end
    item['setOrigin'..axis]=function(self,value)
        if self:canHaveOrigin() and self:attrib():contains(key) then self:attrib():set(key,value) end
    end
end
coordinates('X',X)
coordinates('Y',Y)
coordinates('Z',Z)
function item:setOrigin(x,y,z)
    if not self:canHaveOrigin() or x==nil then return false end
    if type(x)=='table' then x,y,z=x:getX(),x:getY(),x:getZ() end
    self:setOriginX(x)
    self:setOriginY(y)
    self:setOriginZ(z or 0)
    return true
end
local util={}
AttributeUtil=util
function util.isEnumString(text) return api.textStarts(text,'enum.') end
function util.getSanitizedEnumString(text)
    assert(type(text)=='string' and util.isEnumString(text),'expected enum. prefix')
    return text:sub(6)
end
function util.tryEnumValueFromScriptString(class,text)
    if type(text)~='string' or not util.isEnumString(text) then return end
    local name=util.getSanitizedEnumString(text)
    for _,member in ipairs(class.values()) do
        if member:name()==name then return member end
    end
end
util.enumValueFromScriptString=util.tryEnumValueFromScriptString
local function pool()
    local available={}
    local function allocate()
        if #available>0 then return table.remove(available,1) end
        return ArrayList.new()
    end
    local function release(list)
        for _,entry in ipairs(available) do assert(entry~=list,'already released') end
        list:clear()
        available[#available+1]=list
    end
    return allocate,release
end
util.allocItemList,util.releaseItemList=pool()
util.allocDoubleList,util.releaseDoubleList=pool()
function util.getItemsFromList(name,sources,out)
    local full=name:find('.',1,true)
    for i=0,sources:size()-1 do
        local v=sources:get(i)
        local id=full and v:getFullType() or v:getType()
        if id and api.textEqual(id,name) then out:add(v) end
    end
    return out
end
function util.getAttributeAverage(items,key)
    if not key:isNumeric() then return 0 end
    local sum=0
    for i=0,items:size()-1 do
        local set=items:get(i):getAttributes()
        if not set or not set:contains(key) then return sum end
        sum=float(sum+set:getFloatValue(key))
    end
    return float(sum/items:size())
end
function util.convertAttributeToUnit(value,key)
    local set=value:getAttributes()
    if set and key:hasBounds() and set:contains(key) then
        return set:getAttribute(key):getDisplayAsBarUnit()
    end
    return 0
end
function util.convertAttributeToRange(value,key,low,high)
    local unit=util.convertAttributeToUnit(value,key)
    return float(low+float(float(high-low)*unit))
end
function util.convertAttribute(value,key,target)
    if not target:hasBounds() then return 0 end
    return util.convertAttributeToRange(value,key,target:getMin(),target:getMax())
end
"#;
