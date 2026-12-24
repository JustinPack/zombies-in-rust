use super::{Lua,Table,ChunkMode};
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(EVENTS).set_mode(ChunkMode::Text).call::<()>(api.clone())
}

const EVENTS:&str=r#"
local api=...
local events={}
local function quote(value)
    local text=tostring(value or 'null')
    return '"'..text:gsub('\\','\\\\'):gsub('"','\\"'):gsub('\r','\\r'):gsub('\n','\\n')..'"'
end
local line='\r\n'
local base={}
local function make(tag,data)
    data.kind=tag
    return setmetatable(data,{__index=base,__metatable=false})
end
function base:isIgnoreSaveCheck() return self.ignore==true end
function base:getTypeTag() return self.entry:getInfoType()=='item' and 'item' or 'entity' end
function base:getItemString()
    local v=self.entry
    return 'fulltype = '..quote(v:getFullType())..', registeryID = '..v:getRegistryID()
        ..', existsVanilla = '..tostring(v:isExistsAsVanilla())..', isModded = '..tostring(v:isModded())
        ..', modID = '..quote(v:getModID())..', obsolete = '..tostring(v:isObsolete())
        ..', removed = '..tostring(v:isRemoved())..', isLoaded = '..tostring(v:isLoaded())
end
function base:getScriptString()
    local v=self.script
    return 'name = '..quote(v:getName())..', registeryID = '..v:getRegistryID()
        ..', version = '..tostring(v:getVersion())..', isLoaded = '..tostring(v:isLoaded())
end
local function detail(v)
    local typ=v.kind
    if v.entry then typ=typ..v:getTypeTag() end
    local prefix='{ type = '..quote(typ)..', '
    if v.entry then
        if v.kind=='removed_' then prefix=prefix..'scriptMissing = '..tostring(v.missing)..', ' end
        if v.kind=='modchange_' then prefix=prefix..'oldModID = '..quote(v.old)..', ' end
        return prefix..v:getItemString()
    end
    if v.script then
        if v.kind=='script_version' then prefix=prefix..'old_version = '..tostring(v.version)..',' end
        return prefix..v:getScriptString()
    end
    if v.kind=='reg_obj' then return prefix..'id = '..v.id..', obj = '..quote(v.name) end
    return prefix..'register = '..v.register..', id = '..v.id..', value = '..quote(v.name)
end
function base:saveAsText(w,padding)
    local function write(s) w:write(padding..s..line) end
    if self.kind=='comment' then write('-- '..self.text:gsub('[\r\n]',' ')) return end
    if self.kind~='info' then write(detail(self)..' }') return end
    write('{')
    write('\ttype = "info",')
    write('\ttimeStamp = '..quote(self.time)..',')
    write('\tsaveWorld = '..quote(self.world)..',')
    write('\tworldVersion = '..self.version..',')
    write('\thasErrored = '..tostring(self.hasErrored)..',')
    write('\titemMods = {')
    for i=0,self.mods:size()-1 do write('\t\t'..quote(self.mods:get(i))..',') end
    write('\t},')
    write('},')
end
local function item(kind)
    return {new=function(entry,x,y)
        return make(kind,{entry=entry,missing=x,old=x,newModId=y})
    end}
end
events.RegisterItem=item('reg_')
events.ObsoleteItem=item('obsolete_')
events.RemovedItem=item('removed_')
events.ReinstateItem=item('reinstate_')
events.ModIDChangedItem=item('modchange_')
events.Comment={new=function(text) return make('comment',{text=text,ignore=true}) end}
events.Info={new=function(time,world,version,mods)
    return make('info',{time=time,world=world,version=version,mods=mods,ignore=true,hasErrored=false})
end}
events.RegisterObject={new=function(name,id) return make('reg_obj',{id=id,name=name}) end}
events.RegisterString={new=function(group,name,id,register)
    return make(register==false and 'un_reg_str' or 'reg_str',{register=group,name=name,id=id})
end}
events.RegisterScript={new=function(v) return make('reg_script',{script=v}) end}
events.VersionChangedScript={new=function(v,version) return make('script_version',{script=v,version=version}) end}
local log={Log=events}
WorldDictionaryLogger=log
local pending={}
function log.reset() pending={} end
log.startLogging=log.reset
function WorldDictionary.log(line,display)
    if display~=false then DebugLog.log('WorldDictionary: '..line) end
end
function log.log(v,display)
    if type(v)=='string' then
        WorldDictionary.log(v,display)
        v=events.Comment.new(v)
    end
    assert(#pending<32767,'too many dictionary changes')
    pending[#pending+1]=v
end
function log.saveLog(name)
    local changed=false
    for _,v in ipairs(pending) do
        if not v:isIgnoreSaveCheck() then changed=true break end
    end
    if not changed then return end
    local text={'log = log or {};'..line,'table.insert(log, {'..line}
    local sink={}
    function sink:write(s) text[#text+1]=s end
    for _,v in ipairs(pending) do v:saveAsText(sink,'\t') end
    text[#text+1]='};'..line
    api.appendDictionaryLog(name,table.concat(text))
end
"#;
