//! Namespaced keys used by the stock script registries. Store values
//! separately so editing a token cannot retarget an existing reference.
use super::*;

fn string_hash(value: &str) -> i32 {
    value.encode_utf16().fold(0_i32, |sum, unit| {
        sum.wrapping_mul(31).wrapping_add(i32::from(unit))
    })
}
fn location(
    _: &Lua,
    (first, second): (String, Option<String>),
) -> mlua::Result<(String, String, String, i32)> {
    let (space, path) = match second.as_deref() {
        Some(path) => (first.as_str(), path),
        None => first.split_once(':').unwrap_or(("base", first.as_str())),
    };
    if space.is_empty() || path.is_empty() {
        return Err(bad());
    }
    let space = space.to_lowercase();
    let path = path.to_lowercase();
    let id = format!("{space}:{path}");
    let hash = 31_i32
        .wrapping_add(string_hash(&space))
        .wrapping_mul(31)
        .wrapping_add(string_hash(&path));
    Ok((space, path, id, hash))
}

const METHODS: &str = r#"
local parse = ...
local attach = setmetatable
local values = attach({},{__mode='k'})
local methods = {}
function methods:getNamespace() return values[self][1] end
function methods:getPath() return values[self][2] end
function methods:toString() return values[self][3] end
function methods:hashCode() return values[self][4] end
function methods:equals(other)
    local a,b=values[self],values[other]
    return b~=nil and a[1]==b[1] and a[2]==b[2]
end
local mt = {__index=methods,__metatable=false,__eq=methods.equals,__tostring=methods.toString}
local function wrap(...)
    local key=attach({},mt)
    values[key]={parse(...)}
    return key
end
ResourceLocation={
    DEFAULT_NAMESPACE='base',
    of=function(id) return wrap(id) end,
    new=function(space,path) assert(path) return wrap(space,path) end
}
return function(key)
    local value=values[key]
    if value then return value[3] end
end
"#;

pub(super) fn install(lua: &Lua) -> mlua::Result<Function> {
    let parse = lua.create_function(location)?;
    lua.load(METHODS).set_mode(ChunkMode::Text).call(parse)
}
