//! Server-side event metadata. Files and FMOD names remain identifiers.
//! No client audio bank, user mixer file or playback device is opened.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let int = lua.create_function(|_, s: String| Ok(crate::server::strings::integer(&s)))?;
    let float = lua.create_function(|_, n: f32| Ok(n))?;
    lua.load(SOUNDS).set_mode(ChunkMode::Text).call::<()>((api, int, float))
}

const SOUNDS: &str = r#"
local api,int,float=...
local array,manager,kind=ArrayList.new,getScriptManager(),ScriptType.Sound
local master,add=api.scriptEnum()
for _,name in ipairs({'Primary','Ambient','Music','VehicleEngine'}) do add(name) end
local list,index=array(),{}
local sound,clip={},{}
local smt,cmt={__index=sound},{__index=clip}
GameSounds={}
GameSound={MasterVolume=master}
GameSoundClip={INIT_FLAG_DISTANCE_MIN=1,INIT_FLAG_DISTANCE_MAX=2,INIT_FLAG_STOP_IMMEDIATE=4}
function GameSound.new()
    return setmetatable({clips=array(),loop=false,is3d=true,userVolume=1,category='General',
        master=master.Primary,maxInstancesPerEmitter=-1,reloadEpoch=0},smt)
end
function sound:getName() return self.name end
function sound:getCategory() return self.category end
function sound:isLooped() return self.loop end
function sound:setUserVolume(gain) self.userVolume=float(math.max(0,math.min(2,gain))) end
function sound:getUserVolume()
    -- Advanced volume preferences belong to a local listener.
    if SystemDisabler and SystemDisabler.getEnableAdvancedSoundOptions
        and SystemDisabler.getEnableAdvancedSoundOptions() then return self.userVolume end
    return 1
end
function sound:getRandomClip() return self.clips:get(ZombRand(self.clips:size())) end
function sound:getMasterName() return self.master:name() end
function sound:getMaxDistanceOfClips()
    local distance=0
    for i=0,self.clips:size()-1 do
        local c=self.clips:get(i)
        if c:hasMaxDistance() then distance=math.max(distance,c:getMaxDistance()) end
    end
    return distance
end
function sound:reset()
    self.name,self.category,self.loop,self.is3d=nil,'General',false,true
    self.clips:clear()
    self.userVolume,self.master,self.maxInstancesPerEmitter=1,master.Primary,-1
    self.reloadEpoch=(self.reloadEpoch+32769)%65536-32768
end
function GameSoundClip.new(owner)
    return setmetatable({gameSound=owner,reloadEpoch=owner.reloadEpoch,volume=1,pitch=1,
        distanceMin=10,distanceMax=10,reverbMaxRange=10,reverbFactor=0,priority=5,initFlags=0},cmt)
end
function clip:getEvent() return self.event end
function clip:getFile() return self.file end
function clip:getVolume() return self.volume end
function clip:getPitch() return self.pitch end
function clip:getMinDistance() return self.distanceMin end
function clip:getMaxDistance() return self.distanceMax end
function clip:hasMinDistance() return self.initFlags%2==1 end
function clip:hasMaxDistance() return self.initFlags%4>=2 end
function clip:isStopImmediate() return self.initFlags%8>=4 end
function clip:getEffectiveVolume() return float(self.volume*self.gameSound:getUserVolume()) end
clip.getEffectiveVolumeInMenu=clip.getEffectiveVolume
function clip:checkReloaded()
    local game=self.gameSound
    if self.reloadEpoch==game.reloadEpoch then return self end
    local nextClip
    for i=0,game.clips:size()-1 do
        local row=game.clips:get(i)
        if row==self then return self end
        if row.event and row.event==self.event or row.file and row.file==self.file then nextClip=row end
    end
    if nextClip then return nextClip end
    self.reloadEpoch=game.reloadEpoch
    return self
end
function clip:getEventDescription(remote)
    if remote then return self.eventDescriptionMp end
    return self.eventDescription
end
function clip:hasSustainPoints(remote)
    local description=self:getEventDescription(remote)
    return description~=nil and description.hasSustainPoints==true
end
function clip:hasParameter(remote,key)
    local description=self:getEventDescription(remote)
    return description~=nil and description:hasParameter(key)==true
end
function sound:numClipsUsingParameter(remote,name)
    if not name then return 0 end
    local count=0
    for i=0,self.clips:size()-1 do
        local item=self.clips:get(i)
        if item:hasParameter(remote,name) then count=count+1 end
    end
    return count
end
local function row(data,i)
    local entry=data.values:get(i)
    return entry:getKey():match('^%s*(.-)%s*$'),entry:getValue():match('^%s*(.-)%s*$')
end
local function loadClip(owner,block)
    local c=GameSoundClip.new(owner)
    for i=0,block.values:size()-1 do
        local k,v=row(block,i)
        if k=='distanceMin' or k=='distanceMax' then
            c[k]=float(assert(int(v),'invalid clip distance'))
            if k=='distanceMin' and not c:hasMinDistance() then c.initFlags=c.initFlags+1 end
            if k=='distanceMax' and not c:hasMaxDistance() then c.initFlags=c.initFlags+2 end
        elseif k=='event' or k=='file' then c[k]=v
        elseif k=='pitch' or k=='volume' or k=='reverbFactor' or k=='reverbMaxRange' then
            c[k]=float(assert(tonumber(v),'invalid clip parameter'))
        elseif k=='stopImmediate' and not c:isStopImmediate() then c.initFlags=c.initFlags+4 end
    end
    return c
end
GameSoundScript={}
function GameSoundScript.new()
    local definition=api.baseScriptObject(kind)
    definition.gameSound=GameSound.new()
    function definition:Load(name,text)
        if not self:getScriptObjectName() then api.prepareDefinition(self,name) end
        local block=api.scriptParser.parse(text,self:getScriptObjectFullType()).children:get(0)
        self:LoadCommonBlock(block)
        local s=self.gameSound
        s.name=self:getScriptObjectName()
        for i=0,block.values:size()-1 do
            local k,v=row(block,i)
            if k=='category' then s.category=v
            elseif k=='is3D' then s.is3d=v:lower()=='true'
            elseif k=='loop' then s.loop=v:lower()=='true'
            elseif k=='master' then s.master=master.valueOf(v)
            elseif k=='maxInstancesPerEmitter' then s.maxInstancesPerEmitter=int(v) or -1 end
        end
        for i=0,block.children:size()-1 do
            local child=block.children:get(i)
            if child.type=='clip' then s.clips:add(loadClip(s,child)) end
        end
        api.registerScript(self)
    end
    function definition:reset() self.gameSound:reset() end
    return definition
end
api.registerScriptType(kind,GameSoundScript.new)
function manager:getGameSound(name) return api.findScript(kind,name) end
function manager:getAllGameSounds()
    local result=array()
    result:addAll(api.listScripts(kind))
    return result
end
function GameSounds.addSound(s)
    local name=assert(s:getName(),'missing sound name')
    local old=index[name]
    if old then
        local pos=list:indexOf(old)
        if pos>=0 then list:set(pos,s) else list:add(s) end
    else list:add(s) end
    index[name]=s
end
function GameSounds.isKnownSound(name) return index[name]~=nil end
function GameSounds.getOrCreateSound(name)
    if not name or name=='' then return end
    if index[name] then return index[name] end
    local game=GameSound.new()
    game.name,game.category=name,'AUTO'
    game.clips:add(GameSoundClip.new(game))
    list:add(game)
    local key=name:gsub('%.wav',''):gsub('%.ogg','')
    index[key]=game
    return game
end
GameSounds.getSound=GameSounds.getOrCreateSound
function GameSounds.getCategories()
    local keys,seen,result={},{},array()
    for i=0,list:size()-1 do
        local key=list:get(i):getCategory()
        if not seen[key] then keys[#keys+1]=key seen[key]=true end
    end
    table.sort(keys)
    for _,key in ipairs(keys) do result:add(key) end
    return result
end
function GameSounds.getSoundsInCategory(category)
    local result=array()
    for i=0,list:size()-1 do
        local s=list:get(i)
        if s:getCategory()==category then result:add(s) end
    end
    return result
end
function GameSounds.Reset() list:clear() index={} end
function GameSounds.OnReloadSound(script)
    local s=script.gameSound
    if not list:contains(s) and not s.clips:isEmpty() then GameSounds.addSound(s) end
end
function GameSounds.ScriptsLoaded()
    local scripts=manager:getAllGameSounds()
    for i=0,scripts:size()-1 do
        local s=scripts:get(i).gameSound
        if not s.clips:isEmpty() then GameSounds.addSound(s) end
    end
end
"#;
