//! Private v251 exchange image. The host still atomically checkpoints the
//! complete script root, including the separate global-object archive.
use super::{Lua,Table,Value,ChunkMode,stock,codec,bad};

fn valid_tag(name:&str)->bool {
    !name.is_empty() && name.len()<=8192 && !name.chars().any(char::is_control)
}

fn encode_mod_data(lua:&Lua, root:Table)->mlua::Result<mlua::String> {
    // Apply the aggregate checkpoint entry, nesting and size limits too.
    codec::encode(&root)?;
    let mut entries=std::collections::BTreeMap::new();
    for row in root.pairs::<Value,Value>() {
        let (Value::String(tag),Value::Table(table))=row? else {return Err(bad())};
        let tag=tag.to_str()?.to_string();
        if !valid_tag(&tag) {return Err(bad())}
        entries.insert(tag,table);
    }
    let mut out=Vec::new();
    out.extend(251_i32.to_be_bytes());
    out.extend((entries.len() as i32).to_be_bytes());
    for (name,table) in entries {
        let record=codec::encode(&table)?;
        out.extend(((2+name.len()+record.len()) as i32).to_be_bytes());
        stock::utf(&mut out,name.as_bytes());
        out.extend(record);
    }
    lua.create_string(out)
}

fn decode_mod_data(lua:&Lua, image:mlua::String)->mlua::Result<Table> {
    let bytes=image.as_bytes();
    let mut data:&[u8]=bytes.as_ref();
    if data.len()>1_048_576 || stock::int(&mut data)!=Some(251) {return Err(bad())}
    let count=stock::int(&mut data).filter(|&n|n<=4096).ok_or_else(bad)?;
    let staged=lua.create_table()?;
    for _ in 0..count {
        let len=stock::int(&mut data).ok_or_else(bad)? as usize;
        let (mut record,rest)=data.split_at_checked(len).ok_or_else(bad)?;
        let name=std::str::from_utf8(stock::text(&mut record,8192).ok_or_else(bad)?)
            .map_err(|_|bad())?;
        if !valid_tag(name) || !staged.raw_get::<Value>(name)?.is_nil() {return Err(bad())}
        staged.raw_set(name,codec::decode(lua,record)?)?;
        data=rest;
    }
    if !data.is_empty() {return Err(bad())}
    codec::encode(&staged)?;
    Ok(staged)
}

pub(super) fn install(lua:&Lua,api:&Table,fresh:bool)->mlua::Result<()> {
    lua.load(GLOBAL_DATA).set_mode(ChunkMode::Text)
        .call::<()>((api.clone(),fresh,lua.create_function(encode_mod_data)?,lua.create_function(decode_mod_data)?))
}

const GLOBAL_DATA:&str=r#"
local api,fresh,encode,decode=...
local world=WorldDictionary
local newGame=fresh
function world.isIsNewGame() return newGame end
function world.setIsNewGame(value) newGame=value==true end

local state=setmetatable({},{__mode='k'})
local methods={}
local proto={__index=methods,__metatable=false}
local function bind(root)
    local store=setmetatable({},proto)
    state[store]=root
    return store
end
local function replace(store,staged)
    local root=state[store]
    for name in pairs(root) do root[name]=nil end
    if staged then for name,value in pairs(staged) do root[name]=value end end
end
local function canSave() return not (getCore().isNoSave and getCore():isNoSave()) end
local function readImage()
    local bytes=canSave() and api.modDataImage()
    if bytes then return decode(bytes) end
end
local uuid=getRandomUUID
function methods:collectTableNames(list)
    list:clear()
    for key in pairs(state[self]) do list:add(key) end
end
function methods:get(tag) return state[self][tag] end
function methods:exists(tag) return self:get(tag)~=nil end
function methods:create(...)
    local tag=...
    if select('#',...)==0 then
        repeat tag=uuid() until not self:exists(tag)
        self:create(tag)
        return tag
    end
    if self:exists(tag) then return nil end
    local data={}
    state[self][tag]=data
    return data
end
function methods:getOrCreate(tag) return self:get(tag) or self:create(tag) end
function methods:add(tag,data)
    assert(type(data)=='table','expected mod data table')
    state[self][tag]=data
end
function methods:remove(tag)
    local data=self:get(tag)
    state[self][tag]=nil
    return data
end
function methods:transmit(tag)
    local data=self:get(tag)
    if data then api.emitGlobalObject(api.captureGlobalData(tag,data)) end
end
function methods:request(tag)
    DebugLog.log('Only a client can request global mod data')
end
function methods:reset() replace(self,nil) end
function methods:save()
    if canSave() then api.modDataImage(encode(state[self])) end
end
function methods:load()
    local staged=readImage()
    if staged then replace(self,staged) end
end
function methods:init()
    replace(self,readImage())
    api.fire('OnInitGlobalModData',world.isIsNewGame())
end
-- Only the shared instance participates in the persistent host checkpoint.
-- Other stores require an explicit private save, load or transmission.
local singleton=bind(api.db)
GlobalModData={instance=singleton,SAVE_EXT='.bin',SAVE_FILE='global_mod_data'}
function GlobalModData.new() return bind({}) end
function ModData.request(tag) singleton:request(tag) end
"#;
