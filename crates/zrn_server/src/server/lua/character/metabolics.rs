//! Metabolic units used by exercise metadata and thermal targets.
//! Script targets never schedule work or consume inventory.
use super::*;
use crate::server::survival::met;

const METHODS: &str = r#"
local perArea, watts, btu = ...
local data, methods = {}, {}
local labels,positions,values={},{},{}
function methods:name() return labels[self] end
function methods:ordinal() return positions[self] end
methods.toString=methods.name
local mt = {__index=methods, __metatable=false,__tostring=methods.name}
local catalog = { MetToWm2=perArea, MetToW=watts, MetToBtuHr=btu }
function methods:getClass() return catalog end
function catalog.valueOf(name)
    local entry=catalog[name]
    assert(labels[entry]~=nil,'unknown metabolic rate')
    return entry
end
function catalog.values()
    local result=ArrayList.new()
    for i=1,#values do result:add(values[i]) end
    return result
end
function methods:getMet() return data[self] end
function methods:getWm2() return perArea(data[self]) end
function methods:getW() return watts(data[self]) end
function methods:getBtuHr() return btu(data[self]) end
Metabolics = catalog
return function(name, met)
    local key = setmetatable({}, mt)
    labels[key],positions[key],values[#values+1]=name,#values,key
    data[key], catalog[name] = met, key
end
"#;

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    let area = lua.create_function(|_, n: f32| Ok(met::watts_per_area(n)))?;
    let watts = lua.create_function(|_, n: f32| Ok(met::watts(n)))?;
    let btu = lua.create_function(|_, n: f32| Ok(met::btu_per_hour(n)))?;
    let entry = lua
        .load(METHODS)
        .set_mode(ChunkMode::Text)
        .call::<Function>((area, watts, btu))?;
    for pair in met::VALUES {
        entry.call::<()>(pair)?;
    }
    Ok(())
}
