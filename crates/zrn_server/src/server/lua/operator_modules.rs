use super::{Lua,Table,ChunkMode,Function,bad};
use std::collections::BTreeMap;

const MAGIC:&[u8]=b"PZ-LUA-BUNDLE-1\0";
fn signed_chunks(mut bytes:&[u8])->Option<BTreeMap<String,&str>> {
    let mut chunks=BTreeMap::new();
    let (n,rest)=bytes.split_first_chunk::<2>()?;
    bytes=rest;
    let count=u16::from_be_bytes(*n);
    if !(1..=128).contains(&count) {return None}
    for _ in 0..count {
        let (head,rest)=bytes.split_first_chunk::<6>()?;
        let path_size=u16::from_be_bytes([head[0],head[1]]) as usize;
        let body_size=u32::from_be_bytes(head[2..].try_into().ok()?) as usize;
        if !(1..=240).contains(&path_size) || body_size>512*1024 {return None}
        let (path,rest)=rest.split_at_checked(path_size)?;
        let (source,rest)=rest.split_at_checked(body_size)?;
        bytes=rest;
        let name=std::str::from_utf8(path).ok()?;
        if name!="server.lua" && !name.starts_with("media/lua/shared/") && !name.starts_with("media/lua/server/") {
            return None
        }
        if !name.ends_with(".lua") || name.split('/').any(|part| {
            part.is_empty() || part.starts_with('.') || part.ends_with('.') ||
            !part.bytes().all(|c|c.is_ascii_lowercase() || c.is_ascii_digit() || b"-_.".contains(&c))
        }) {return None}
        let source=std::str::from_utf8(source).ok()?.trim_start_matches('\u{feff}');
        if source.contains('\0') || chunks.insert(name.to_owned(),source).is_some() {return None}
    }
    (bytes.is_empty() && chunks.contains_key("server.lua")).then_some(chunks)
}
pub(super) fn run_scripts(lua:&Lua,api:&Table,source:&[u8])->mlua::Result<()> {
    // The original single-source path retains its exact name and budget.
    let Some(bytes)=source.strip_prefix(MAGIC) else {
        let text=std::str::from_utf8(source).map_err(|_|bad())?;
        lua.load(text.trim_start_matches('\u{feff}')).set_name("@server.lua")
            .set_mode(ChunkMode::Text).exec()?;
        return api.raw_get::<Function>("loadedScript")?.call::<()>("server.lua")
    };
    // Compile every entry in the same restricted interpreter before any
    // entry can publish events. Never compile a name or buffer supplied
    // by Lua. Runtime cache paths and operator modules are disjoint.
    let table=lua.create_table()?;
    for (name,body) in signed_chunks(bytes).ok_or_else(bad)? {
        let chunk=lua.load(body).set_name(format!("@{name}")).set_mode(ChunkMode::Text).into_function()?;
        table.raw_set(name,chunk)?;
    }
    lua.load(MODULES).set_mode(ChunkMode::Text).call::<()>((api.clone(),table))
}
const MODULES:&str=r#"
local api,chunks=...
local manager=LuaManager
local loaded,loading,returns,paths={},{},{},{}
local depth=0
local protected,record,clear=api.protectedCall,api.loadedScript,api.clearScriptLookup
local setRewrite=api.setEventRewrite
local rewrite=false
local function normalize(name)
    if type(name)~='string' or #name==0 or #name>240 then return end
    name=name:gsub('\\','/'):lower()
    if name:find('[^%w_./%-]') or name:sub(1,1)=='/' or name:find('//',1,true) then return end
    for segment in name:gmatch('[^/]+') do
        if segment=='.' or segment=='..' then return end
    end
    return name
end
function api.operatorSource(name)
    if type(name)~='string' then return false end
    local path=normalize((name:gsub('^@','')))
    return path and chunks[path]~=nil
end
local function searchFolders(root)
    local files={}
    for name in pairs(chunks) do
        if name:sub(1,#root)==root then files[#files+1]=name end
    end
    table.sort(files)
    return files
end
local function runInternal(name)
    clear()
    if CraftRecipe and CraftRecipe.onLuaFileReloaded then CraftRecipe.onLuaFileReloaded() end
    local value=chunks[name]()
    returns[name],loaded[name]=value,true
    record(name)
    return value
end
local function run(name,replaceEvents)
    name=normalize(name)
    if not name or not chunks[name] or loading[name] then return end
    if loaded[name] then return returns[name] end
    assert(depth<64,'Lua module nesting limit')
    local saved=rewrite
    loading[name],depth,rewrite=true,depth+1,replaceEvents==true
    setRewrite(rewrite)
    local ok,value=protected(runInternal,name)
    loading[name],depth,rewrite=nil,depth-1,saved
    setRewrite(saved)
    if not ok then error(value,0) end
    return value
end
local function loadDir(sub,checksumOnly)
    if sub~='shared' and sub~='server' then return end
    local root='media/lua/'..sub..'/'
    for _,registered in ipairs(paths) do
        if registered==root then root=nil break end
    end
    if root then paths[#paths+1]=root end
    if checksumOnly then return end
    for _,name in ipairs(searchFolders('media/lua/'..sub..'/')) do run(name) end
end
function require(name)
    name=normalize(name)
    if not name then return end
    if name:sub(-4)~='.lua' then name=name..'.lua' end
    for _,root in ipairs(paths) do
        local key=root..name
        if chunks[key] then return run(key) end
    end
end
-- Generated by tools/overload_adapters.py (operator)
function manager.RunLua(...)
    if select('#',...)==1 then
        local a0=...
        return run(a0,false)
    else
        return run(...)
    end
end
function manager.LoadDirBase(...)
    if select('#',...)==1 then
        local a0=...
        loadDir(a0,false)
    else
        loadDir(...)
    end
end
local loadFolder,entryPoint=manager.LoadDirBase,manager.RunLua
loadFolder('shared')
loadFolder('server')
entryPoint('server.lua')
"#;
