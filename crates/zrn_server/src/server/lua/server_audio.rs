//! Headless emitters for the private script state. Audible world stimuli
//! belong to WorldSoundManager and do not travel through the device API.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let float = lua.create_function(|_, n:f32| Ok(n))?;
    let native = lua.create_table()?;
    native.raw_set("sound_manager_blend_then_start", lua.create_function(sound_manager_blend_then_start)?)?;
    native.raw_set("sound_manager_has_music", lua.create_function(sound_manager_has_music)?)?;
    native.raw_set("sound_manager_is_music_playing", lua.create_function(sound_manager_is_music_playing)?)?;
    native.raw_set("sound_manager_play_music", lua.create_function(sound_manager_play_music)?)?;
    native.raw_set("sound_manager_prepare_music", lua.create_function(sound_manager_prepare_music)?)?;
    native.raw_set("sound_manager_start", lua.create_function(sound_manager_start)?)?;
    native.raw_set("sound_manager_is_ui_sound_muted", lua.create_function(sound_manager_is_ui_sound_muted)?)?;
    native.raw_set("sound_manager_set_ui_sound_muted", lua.create_function(sound_manager_set_ui_sound_muted)?)?;
    native.raw_set("data_point_get_intensity", lua.create_function(data_point_get_intensity)?)?;
    native.raw_set("data_point_get_time", lua.create_function(data_point_get_time)?)?;
    native.raw_set("event_sound_get_color", lua.create_function(event_sound_get_color)?)?;
    native.raw_set("event_sound_get_data_points", lua.create_function(event_sound_get_data_points)?)?;
    native.raw_set("event_sound_get_name", lua.create_function(event_sound_get_name)?)?;
    native.raw_set("event_sound_get_story_sounds", lua.create_function(event_sound_get_story_sounds)?)?;
    native.raw_set("event_sound_set_color", lua.create_function(event_sound_set_color)?)?;
    native.raw_set("event_sound_set_data_points", lua.create_function(event_sound_set_data_points)?)?;
    native.raw_set("event_sound_set_name", lua.create_function(event_sound_set_name)?)?;
    native.raw_set("event_sound_set_story_sounds", lua.create_function(event_sound_set_story_sounds)?)?;
    native.raw_set("s_l_sound_manager_get_debug", lua.create_function(s_l_sound_manager_get_debug)?)?;
    native.raw_set("s_l_sound_manager_get_lua_debug", lua.create_function(s_l_sound_manager_get_lua_debug)?)?;
    native.raw_set("s_l_sound_manager_get_random_border_range", lua.create_function(s_l_sound_manager_get_random_border_range)?)?;
    native.raw_set("s_l_sound_manager_get_story_sounds", lua.create_function(s_l_sound_manager_get_story_sounds)?)?;
    native.raw_set("story_sound_get_base_volume", lua.create_function(story_sound_get_base_volume)?)?;
    native.raw_set("story_sound_get_name", lua.create_function(story_sound_get_name)?)?;
    native.raw_set("story_sound_set_base_volume", lua.create_function(story_sound_set_base_volume)?)?;
    native.raw_set("story_sound_set_name", lua.create_function(story_sound_set_name)?)?;
    native.raw_set("story_sound_event_get_event_sounds", lua.create_function(story_sound_event_get_event_sounds)?)?;
    native.raw_set("story_sound_event_get_name", lua.create_function(story_sound_event_get_name)?)?;
    native.raw_set("story_sound_event_set_event_sounds", lua.create_function(story_sound_event_set_event_sounds)?)?;
    native.raw_set("story_sound_event_set_name", lua.create_function(story_sound_event_set_name)?)?;
    native.raw_set("setIntensity", lua.create_function(story_point_set_intensity)?)?;
    native.raw_set("setTime", lua.create_function(story_point_set_time)?)?;
    lua.load(EMITTERS).set_mode(ChunkMode::Text).call::<()>((api.clone(), SILENT, float.clone(), native.clone()))?;
    lua.load(STORY_DATA).set_mode(ChunkMode::Text).call::<()>((native, float))
}

fn sound_manager_blend_then_start(_: &Lua, _: Table) -> mlua::Result<Option<Table>> {
    Ok(crate::native_methods::migrated_5ee5a01de1ccd97a9712())
}
fn sound_manager_has_music(_: &Lua, _: Table) -> mlua::Result<bool> {
    Ok(crate::native_methods::migrated_39d285af0d5a665d8c39())
}
fn sound_manager_is_music_playing(_: &Lua, _: Table) -> mlua::Result<bool> {
    Ok(crate::native_methods::migrated_5c9963946dd013782500())
}
fn sound_manager_play_music(_: &Lua, _: Table) -> mlua::Result<Option<Table>> {
    Ok(crate::native_methods::migrated_0c148f81072970c34349())
}
fn sound_manager_prepare_music(_: &Lua, _: Table) -> mlua::Result<Option<Table>> {
    Ok(crate::native_methods::migrated_ac1b6c6f529e3b975250())
}
fn sound_manager_start(_: &Lua, _: Table) -> mlua::Result<Option<Table>> {
    Ok(crate::native_methods::migrated_ea6b51a75295eec81b2f())
}
fn sound_manager_is_ui_sound_muted(_: &Lua, row: Table) -> mlua::Result<bool> {
    let slot = row.raw_get::<bool>("uiSoundMuted")?;
    Ok(crate::native_methods::migrated_8a7e1d739ad1f4f97f53(&slot))
}
fn sound_manager_set_ui_sound_muted(_: &Lua, (row, value): (Table, bool)) -> mlua::Result<()> {
    let mut slot = row.raw_get::<bool>("uiSoundMuted")?;
    crate::native_methods::migrated_22e204941e9cefda5901(&mut slot, value);
    row.raw_set("uiSoundMuted", slot)
}
fn data_point_get_intensity(_: &Lua, row: Table) -> mlua::Result<f32> {
    let slot = row.raw_get::<f32>("intensity")?;
    Ok(crate::native_methods::migrated_66526c61d4714d35eba0(&slot))
}
fn data_point_get_time(_: &Lua, row: Table) -> mlua::Result<f32> {
    let slot = row.raw_get::<f32>("time")?;
    Ok(crate::native_methods::migrated_25f60b45970378b60847(&slot))
}
fn event_sound_get_color(_: &Lua, row: Table) -> mlua::Result<Option<Table>> {
    let slot = row.raw_get::<Option<Table>>("color")?;
    Ok(crate::native_methods::migrated_1cc4636299026464cabf(&slot.as_ref().map(|_| ())).and(slot))
}
fn event_sound_get_data_points(_: &Lua, row: Table) -> mlua::Result<Option<Table>> {
    let slot = row.raw_get::<Option<Table>>("dataPoints")?;
    Ok(crate::native_methods::migrated_44a2ad45668e8851f2ad(&slot.as_ref().map(|_| ())).and(slot))
}
fn event_sound_get_name(_: &Lua, row: Table) -> mlua::Result<Option<mlua::String>> {
    let slot = row.raw_get::<Option<mlua::String>>("name")?;
    Ok(crate::native_methods::migrated_1baa8cc51c73c068a69b(&slot.as_ref().map(|_| ())).and(slot))
}
fn event_sound_get_story_sounds(_: &Lua, row: Table) -> mlua::Result<Option<Table>> {
    let slot = row.raw_get::<Option<Table>>("storySounds")?;
    Ok(crate::native_methods::migrated_61296809b9c2b9559849(&slot.as_ref().map(|_| ())).and(slot))
}
fn event_sound_set_color(_: &Lua, (row, value): (Table, Option<Table>)) -> mlua::Result<()> {
    let previous = row.raw_get::<Option<Table>>("color")?;
    let mut slot = previous.as_ref().map(|_| false);
    crate::native_methods::migrated_3ac9827fa9171f539c36(&mut slot, value.as_ref().map(|_| true));
    let next = match slot { Some(true) => value, Some(false) => previous, None => None };
    row.raw_set("color", next)
}
fn event_sound_set_data_points(_: &Lua, (row, value): (Table, Option<Table>)) -> mlua::Result<()> {
    let previous = row.raw_get::<Option<Table>>("dataPoints")?;
    let mut slot = previous.as_ref().map(|_| false);
    crate::native_methods::migrated_bebf71f18f0788c547bd(&mut slot, value.as_ref().map(|_| true));
    let next = match slot { Some(true) => value, Some(false) => previous, None => None };
    row.raw_set("dataPoints", next)
}
fn event_sound_set_name(_: &Lua, (row, value): (Table, Option<mlua::String>)) -> mlua::Result<()> {
    let previous = row.raw_get::<Option<mlua::String>>("name")?;
    let mut slot = previous.as_ref().map(|_| false);
    crate::native_methods::migrated_79df9f9c2309f12f03ff(&mut slot, value.as_ref().map(|_| true));
    let next = match slot { Some(true) => value, Some(false) => previous, None => None };
    row.raw_set("name", next)
}
fn event_sound_set_story_sounds(_: &Lua, (row, value): (Table, Option<Table>)) -> mlua::Result<()> {
    let previous = row.raw_get::<Option<Table>>("storySounds")?;
    let mut slot = previous.as_ref().map(|_| false);
    crate::native_methods::migrated_4c89a47bd8f750f25bd7(&mut slot, value.as_ref().map(|_| true));
    let next = match slot { Some(true) => value, Some(false) => previous, None => None };
    row.raw_set("storySounds", next)
}
fn s_l_sound_manager_get_debug(_: &Lua, mut flag: bool) -> mlua::Result<bool> {
    crate::native_methods::migrated_7de751ac3bca12caccc1(&mut flag, |v| Ok(*v))
}
fn s_l_sound_manager_get_lua_debug(_: &Lua, mut flag: bool) -> mlua::Result<bool> {
    crate::native_methods::migrated_c65ede47e918c923480e(&mut flag, |v| Ok(*v))
}
fn s_l_sound_manager_get_random_border_range(_: &Lua, mut random: mlua::Function) -> mlua::Result<f32> {
    crate::native_methods::migrated_8fbaf8b75a93ac6e86cc(&mut random, |rng, min, max| rng.call::<f32>((min, max)))
}
fn s_l_sound_manager_get_story_sounds(_: &Lua, row: Table) -> mlua::Result<Option<Table>> {
    let slot = row.raw_get::<Option<Table>>("storySounds")?;
    Ok(crate::native_methods::migrated_46221bd1e5b58c5eba82(&slot.as_ref().map(|_| ())).and(slot))
}
fn story_sound_get_base_volume(_: &Lua, row: Table) -> mlua::Result<f32> {
    let slot = row.raw_get::<f32>("baseVolume")?;
    Ok(crate::native_methods::migrated_325ccd6369589e96fea0(&slot))
}
fn story_sound_get_name(_: &Lua, row: Table) -> mlua::Result<Option<mlua::String>> {
    let slot = row.raw_get::<Option<mlua::String>>("name")?;
    Ok(crate::native_methods::migrated_e0c9554e9f565c5c3a13(&slot.as_ref().map(|_| ())).and(slot))
}
fn story_sound_set_base_volume(_: &Lua, (row, value): (Table, f32)) -> mlua::Result<()> {
    let mut slot = row.raw_get::<f32>("baseVolume")?;
    crate::native_methods::migrated_46623c92bcb60dfd576a(&mut slot, value);
    row.raw_set("baseVolume", slot)
}
fn story_sound_set_name(_: &Lua, (row, value): (Table, Option<mlua::String>)) -> mlua::Result<()> {
    let previous = row.raw_get::<Option<mlua::String>>("name")?;
    let mut slot = previous.as_ref().map(|_| false);
    crate::native_methods::migrated_7aa67db95a6ca4b018a4(&mut slot, value.as_ref().map(|_| true));
    let next = match slot { Some(true) => value, Some(false) => previous, None => None };
    row.raw_set("name", next)
}
fn story_sound_event_get_event_sounds(_: &Lua, row: Table) -> mlua::Result<Option<Table>> {
    let slot = row.raw_get::<Option<Table>>("eventSounds")?;
    Ok(crate::native_methods::migrated_0df08d269c1e2df97434(&slot.as_ref().map(|_| ())).and(slot))
}
fn story_sound_event_get_name(_: &Lua, row: Table) -> mlua::Result<Option<mlua::String>> {
    let slot = row.raw_get::<Option<mlua::String>>("name")?;
    Ok(crate::native_methods::migrated_adeacd3dfaa380b7c4a4(&slot.as_ref().map(|_| ())).and(slot))
}
fn story_sound_event_set_event_sounds(_: &Lua, (row, value): (Table, Option<Table>)) -> mlua::Result<()> {
    let previous = row.raw_get::<Option<Table>>("eventSounds")?;
    let mut slot = previous.as_ref().map(|_| false);
    crate::native_methods::migrated_30e46bd47ec2395ba272(&mut slot, value.as_ref().map(|_| true));
    let next = match slot { Some(true) => value, Some(false) => previous, None => None };
    row.raw_set("eventSounds", next)
}
fn story_sound_event_set_name(_: &Lua, (row, value): (Table, Option<mlua::String>)) -> mlua::Result<()> {
    let previous = row.raw_get::<Option<mlua::String>>("name")?;
    let mut slot = previous.as_ref().map(|_| false);
    crate::native_methods::migrated_cdbc2f2c046ce65de065(&mut slot, value.as_ref().map(|_| true));
    let next = match slot { Some(true) => value, Some(false) => previous, None => None };
    row.raw_set("name", next)
}
fn story_point_set_intensity(_: &Lua, (mut row, value): (Table, f32)) -> mlua::Result<()> {
    crate::native_methods::migrated_98d1c8c51889a5657676(&mut row, (), value, |s, _, x| s.raw_set("intensity", x))
}
fn story_point_set_time(_: &Lua, (mut row, value): (Table, f32)) -> mlua::Result<()> {
    crate::native_methods::migrated_1b93bbafec3567eb7702(&mut row, (), value, |s, _, x| s.raw_set("time", x))
}
const STORY_DATA: &str = r#"

-- Private event state. No audio devices, file loading or event playback.
local native,float=...
local function object()
    local methods={}
    local data=setmetatable({},{__mode='k'})
    local mt={__index=methods,__metatable=false}
    return methods,data,function(row)
        local instance=setmetatable({},mt)
        data[instance]=row
        return instance
    end
end
local point,points,makePoint=object()
local event,events,makeEvent=object()
local sound,sounds,makeSound=object()
local group,groups,makeGroup=object()
local manager,managers,makeManager=object()
function point:setTime(v) native.setTime(points[self],v) end
function point:setIntensity(v) native.setIntensity(points[self],v) end
DataPoint={new=function(time,intensity)
    local p=makePoint({})
    p:setTime(time)
    p:setIntensity(intensity)
    return p
end}
StorySound={new=function(name,volume) return makeSound({name=name,baseVolume=float(volume)}) end}
function sound:getClone() return StorySound.new(self:getName(),self:getBaseVolume()) end
local function label(...)
    if select('#',...)==0 then return 'Unnamed' end
    return (...)
end
StorySoundEvent={new=function(...) return makeGroup({name=label(...),eventSounds=ArrayList.new()}) end}
EventSound={new=function(...)
    return makeEvent({name=label(...),color=Color.new(1,1,1),dataPoints=ArrayList.new(),storySounds=ArrayList.new()})
end}
local singleton
local class={enabled=false,debug=false,luaDebug=false}
SLSoundManager=class
function class.getInstance()
    if not singleton then singleton=makeManager({storySounds=ArrayList.new()}) end
    return singleton
end
function point:getIntensity() return native.data_point_get_intensity(points[self]) end
function point:getTime() return native.data_point_get_time(points[self]) end
function event:getColor() return native.event_sound_get_color(events[self]) end
function event:getDataPoints() return native.event_sound_get_data_points(events[self]) end
function event:getName() return native.event_sound_get_name(events[self]) end
function event:getStorySounds() return native.event_sound_get_story_sounds(events[self]) end
function event:setColor(value) native.event_sound_set_color(events[self],value) end
function event:setDataPoints(value) native.event_sound_set_data_points(events[self],value) end
function event:setName(value) native.event_sound_set_name(events[self],value) end
function event:setStorySounds(value) native.event_sound_set_story_sounds(events[self],value) end
function manager:getDebug() return native.s_l_sound_manager_get_debug(class.debug) end
function manager:getLuaDebug() return native.s_l_sound_manager_get_lua_debug(class.luaDebug) end
function manager:getRandomBorderRange() return native.s_l_sound_manager_get_random_border_range(ZombRandFloat) end
function manager:getStorySounds() return native.s_l_sound_manager_get_story_sounds(managers[self]) end
function sound:getBaseVolume() return native.story_sound_get_base_volume(sounds[self]) end
function sound:getName() return native.story_sound_get_name(sounds[self]) end
function sound:setBaseVolume(value) native.story_sound_set_base_volume(sounds[self],value) end
function sound:setName(value) native.story_sound_set_name(sounds[self],value) end
function group:getEventSounds() return native.story_sound_event_get_event_sounds(groups[self]) end
function group:getName() return native.story_sound_event_get_name(groups[self]) end
function group:setEventSounds(value) native.story_sound_event_set_event_sounds(groups[self],value) end
function group:setName(value) native.story_sound_event_set_name(groups[self],value) end
"#;
const SILENT: &str = r#"
world no hasSoundsToStart hasSustainPoints isPlaying isUsingParameter restart
world void randomStart set3D setParameterValue setParameterValueByName setPitch setPlayRemoteEvents setPos setTimelinePosition setVolume setVolumeAll stopAll stopOrTriggerSound stopOrTriggerSoundByName stopOrTriggerSoundLocal stopSoundLocal tick triggerCue
world yes isEmpty
world zero playAmbientLoopedImpl playAmbientSound playClip playSound playSoundImpl playSoundLooped playSoundLoopedImpl stopSound stopSoundByName stopSoundDelayRelease
actor no hasSoundsToStart hasSustainPoints
actor void playFootsteps register setParameterValue setParameterValueByName setPitch setVolume tick unregister
actor zero playVocals
manager missing BlendThenStart PlayJukeboxSound PlayMusic PlaySound PlaySoundEvenSilent PlaySoundWav PlayWorldSound PlayWorldSoundImpl PlayWorldSoundWavImpl PrepareMusic Start getCurrentMusicLibrary getCurrentMusicName
manager no HasMusic IsMusicPlaying isListenerInRange isPlayingMusic isPlayingUISound isRemastered
manager pause pauseSoundAndMusic
manager pieces getAmbientPieces
manager void BlendVolume CacheSound CheckDoMusic DoMusic FadeOutMusic PlayAsMusic Purge StopMusic StopSound Update debugScriptSounds playAmbient playDamageSound playDestructionSound playMusic playMusicNonTriggered playNightAmbient registerEmitter resumeSoundAndMusic setAmbientVolume setMusicState setMusicVolume setMusicWakeState setSoundVolume setVehicleEngineVolume stop stopMusic stopUISound unregisterEmitter update1 update2 update3 update3D update4
manager worldwav PlayWorldSoundWav
manager zero getAmbientVolume getMusicPosition getMusicVolume getSoundVolume getVehicleEngineVolume playUISound
"#;

const EMITTERS: &str = r#"
local api,rules,float,native=...
local actor,ambient={},{}
local device={world=ambient,actor=actor,manager={}}
local pieces=ArrayList.new()
-- A dedicated server does not create device channels. These per-class
-- responses come only from paired no-device implementations.
local silent={
    void=function() end, zero=function() return 0 end,
    yes=function() return true end, no=function() return false end,
    missing=function() return nil end,
    pieces=function() return pieces end,
    pause=function(self,keep)
        if keep==nil then self:pauseSoundAndMusic(false) end
    end,
    worldwav=function(self,name,source,...)
        if type(source)~='boolean' and select('#',...)==5 then return end
        return nil
    end
}
for kind,action,names in rules:gmatch('(%w+) (%w+) ([%w_ ]+)') do
    for key in names:gmatch('%S+') do device[kind][key]=assert(silent[action]) end
end
local soundMaps=setmetatable({},{__mode='k'})
local characterMeta={__index=actor,__metatable=false}
local function characterEmitter(chr)
    local emitter=setmetatable({x=0,y=0,z=0,character=chr},characterMeta)
    soundMaps[emitter]={}
    return emitter
end
DummyCharacterSoundEmitter={new=characterEmitter}
function actor:set(x,y,z) self.x,self.y,self.z=x,y,z end
local function play(self,name,handle)
    soundMaps[self][handle]=name
    return handle
end
function actor:playSound(name)
    return play(self,name,ZombRand(2147483647))
end
function actor:playSoundImpl(name)
    -- RandAbstract.Next(long) narrows Long.MAX_VALUE to -1 before
    -- dispatching Next(int), so local sounds share the zero handle.
    return play(self,name,0)
end
function actor:isClear() return next(soundMaps[self])==nil end
function actor:isPlaying(key)
    if type(key)=='number' then return soundMaps[self][key]~=nil end
    for _,name in pairs(soundMaps[self]) do if name==key then return true end end
    return false
end
function actor:stopSoundLocal(handle) soundMaps[self][handle]=nil end
actor.stopOrTriggerSoundLocal=actor.stopSoundLocal
actor.stopOrTriggerSound=actor.stopSoundLocal
function actor:stopSound(handle) self:stopSoundLocal(handle) return 0 end
actor.stopSoundDelayRelease=actor.stopSound
function actor:stopOrTriggerSoundByName(name)
    local sounds=soundMaps[self]
    for id,sound in pairs(sounds) do
        if sound==name then sounds[id]=nil return end
    end
end
function actor:stopSoundByName(name) self:stopOrTriggerSoundByName(name) return 0 end
function actor:stopAll() soundMaps[self]={} end
local class=api.characterAudio
api.characterAudio=nil
function class:playSound(name) return self:getEmitter():playSound(name) end
function class:playSoundLocal(name) return self:getEmitter():playSoundImpl(name,nil) end
function class:stopOrTriggerSound(handle) self:getEmitter():stopOrTriggerSound(handle) end
api.newCharacterEmitter=characterEmitter

local world=getWorld()
-- Dispatch by registered receiver. Keep the backing tables private
-- so casting a manager cannot change another instance's methods.
local function contract(defaults)
    local backends=setmetatable({},{__mode='k'})
    local public={}
    for key,default in pairs(defaults) do
        public[key]=function(receiver,...)
            local impl=assert(backends[receiver],'wrong audio receiver')
            return (impl[key] or default)(receiver,...)
        end
    end
    return public,function(obj,impl)
        backends[obj]=impl or defaults
        return obj
    end
end
local emitterAPI,registerEmitter=contract(ambient)
local managerAPI,registerManager=contract(device.manager)
BaseSoundEmitter,BaseSoundManager=emitterAPI,managerAPI
local worldMeta={__index=emitterAPI,__metatable=false}
local function silentEmitter()
    return registerEmitter(setmetatable({},worldMeta))
end
DummySoundEmitter={new=silentEmitter}
-- A directly constructed character emitter owns three independent channels.
-- They use the same no-device backend as the rest of the server. Ordinary
-- server characters still select DummyCharacterSoundEmitter at creation.
do
    CharacterSoundEmitter=CharacterSoundEmitter or {}
    local methods={}
    local mt={__index=methods,__metatable=false}
    local channels=setmetatable({},{__mode='k'})
    local function channel(owner,kind)
        local e=silentEmitter()
        e.emitterType,e.parent,e.parameterUpdater=kind,owner,owner
        e.x,e.y,e.z=0,0,0
        return e
    end
    function CharacterSoundEmitter.new(owner)
        assert(api.isPreviewActor(owner) or api.looseAnimal(owner),'expected a detached character')
        local voices,feet,extra=channel(owner,'Voice'),channel(owner,'Footstep'),channel(owner,'Extra')
        local v=setmetatable({character=owner,vocals=voices,footsteps=feet,extra=extra,
footstep1=0,footstep2=0,currentPriority=0},mt)
        channels[v]={extra,feet,voices,owner=owner}
        return v
    end
    function methods:register()
        local ch=channels[self]
        for i=3,1,-1 do SoundManager.instance:registerEmitter(ch[i]) end
    end
    function methods:unregister()
        local ch=channels[self]
        for i=3,1,-1 do SoundManager.instance:unregisterEmitter(ch[i]) end
    end
    function methods:set(x,y,z)
        x,y,z=float(x),float(y),float(z)
        for _,part in ipairs(channels[self]) do part.x,part.y,part.z=x,y,z end
    end
    methods.setPos=methods.set
    function methods:tick()
        local ch=channels[self]
        for i=3,1,-1 do ch[i]:tick() end
    end
    function methods:isClear()
        local ch=channels[self]
        return ch[3]:isEmpty() and ch[2]:isEmpty() and ch[1]:isEmpty()
    end
    methods.isEmpty=methods.isClear
    function methods:isPlaying(key)
        local ch=channels[self]
        return ch[1]:isPlaying(key) or ch[2]:isPlaying(key) or ch[3]:isPlaying(key)
    end
    function methods:hasSoundsToStart()
        local ch=channels[self]
        return ch[1]:hasSoundsToStart() or ch[2]:hasSoundsToStart() or ch[3]:hasSoundsToStart()
    end
    local function source(emitter,id)
        for _,part in ipairs(channels[emitter]) do
if part:isPlaying(id) then return part end
        end
    end
    function methods:hasSustainPoints(id)
        local part=source(self,id)
        return part~=nil and part:hasSustainPoints(id)
    end
    function methods:triggerCue(id)
        local part=source(self,id)
        if part then part:triggerCue(id) end
    end
    for _,name in ipairs({'setPitch','setVolume','stopSound','stopSoundDelayRelease','stopSoundLocal',
        'stopOrTriggerSound','stopOrTriggerSoundLocal','stopOrTriggerSoundByName','stopAll','stopSoundByName'}) do
        local status=name=='stopSound' or name=='stopSoundDelayRelease' or name=='stopSoundByName'
        methods[name]=function(self,...)
for _,part in ipairs(channels[self]) do part[name](part,...) end
if status then return 0 end
        end
    end
    function methods:setParameterValue(id,parameter,value) channels[self][1]:setParameterValue(id,parameter,float(value)) end
    function methods:setParameterValueByName(id,name,value) channels[self][1]:setParameterValueByName(id,name,float(value)) end
    local function invisible(owner) return owner.isInvisible and owner:isInvisible() end
    function methods:playSound(name,...)
        local ch=channels[self]
        if invisible(ch.owner) then return 0 end
        if select('#',...)>0 and type(...)~='boolean' and isServer() then return 0 end
        return ch[1]:playSound(name,...)
    end
    function methods:playSoundImpl(name,proxy)
        local ch=channels[self]
        if api.isPreviewPlayer(ch.owner) and ch.owner:isRemote() and invisible(ch.owner) then return 0 end
        return ch[1]:playSoundImpl(name,false,proxy)
    end
    function methods:playVocals(name)
        if isServer() then return 0 end
        local ch=channels[self]
        return ch[3]:playSoundImpl(name,false,nil)
    end
    function methods:playFootsteps(name,volume)
        if isServer() then return end
        local feet=channels[self][2]
        local first,second=feet:isPlaying(self.footstep1),feet:isPlaying(self.footstep2)
        if first and second then
self.footstep1,self.footstep2=self.footstep2,self.footstep1
if feet:restart(self.footstep2) then return end
feet:stopSoundLocal(self.footstep2)
self.footstep2=0
        elseif second then
self.footstep1,self.footstep2,first=self.footstep2,0,true
        end
        local id=feet:playSoundImpl(name,false,nil)
        if first then self.footstep2=id else self.footstep1=id end
    end
    function methods:getFootstepToPlay()
        local owner,sounds=channels[self].owner,CharacterSoundEmitter.footstep
        if not isServer() and getNumActivePlayers()==1 then
local other=getSpecificPlayer(0)
if other and other~=owner and not other:hasTrait(CharacterTrait.DEAF) and
    math.floor(other:getZ())<math.floor(owner:getZ()) then return sounds.upstairs end
        end
        local sq=owner:getCurrentSquare()
        local tile=sq and sq:getFloor()
        local sprite=tile and tile:getSprite()
        local key=sprite and sprite:getName()
        if not key then return sounds.concrete end
        if key:find('blends_natural_01_[0567]$') or key:find('blends_street_01_48$')
or key:find('blends_street_01_5[345]$') then return sounds.gravel end
        if key:find('^blends_natural_01') then return sounds.grass end
        local index=tonumber(key:match('^floors_interior_tilesandwood_01_(%d+)$'))
        if index and index>40 and index<48 or key:find('^carpentry_02_') or key:find('^floors_interior_carpet_') then
return sounds.wood
        end
        return sounds.concrete
    end
end
local managerMT={__index=managerAPI,__metatable=false}
DummySoundManager={new=function()
    return registerManager(setmetatable({allowMusic=true},managerMT))
end}
local free,active,pooled,owners={},{},{},{}
local deviceOwners=setmetatable({},{__mode='kv'})
function world:getFreeEmitter(x,y,z)
    local emitter=table.remove(free) or silentEmitter()
    deviceOwners[emitter]=nil
    pooled[emitter]=nil
    emitter:setPlayRemoteEvents(false)
    active[#active+1]=emitter
    if x~=nil then emitter:setPos(x,y,z) end
    return emitter
end
function world:takeOwnershipOfEmitter(emitter)
    for i,e in ipairs(active) do
        if e==emitter then table.remove(active,i) return end
    end
end
function api.claimDeviceEmitter(device,x,y,z)
    local emitter=world:getFreeEmitter(x,y,z)
    world:takeOwnershipOfEmitter(emitter)
    deviceOwners[emitter]=device
    return emitter
end
function api.ownsDeviceEmitter(device,emitter) return deviceOwners[emitter]==device end
function world:setEmitterOwner(emitter,object)
    if emitter and object and not owners[emitter] then owners[emitter]=object end
end
local function recycle(e)
    free[#free+1]=e
    pooled[e]=true
end
function world:returnOwnershipOfEmitter(emitter)
    if not emitter or pooled[emitter] then return end
    deviceOwners[emitter]=nil
    for _,e in ipairs(active) do if e==emitter then return end end
    if emitter:isEmpty() then recycle(emitter) else active[#active+1]=emitter end
end
function api.tickEmitters()
    local keep=0
    for i=1,#active do
        local e=active[i]
        if e:hasSoundsToStart() then e:tick() end
        if e:isEmpty() then
            recycle(e)
            local owner=owners[e]
            owners[e]=nil
            if owner and owner.emitter==e then owner.emitter=nil end
        else
            keep=keep+1
            active[keep]=e
        end
    end
    for i=#active,keep+1,-1 do active[i]=nil end
end

-- Public manager state is isolated from the system mixer. Dedicated
-- emitters never start a device channel, even for interface clips.
local manager={}
api.audioManager=manager
local function newManager()
    local m=setmetatable({emitters={},uiEmitter=silentEmitter(),ambientPieces=ArrayList.new(),
        soundVolume=float(0.8),musicVolume=float(0.36),vehicleEngineVolume=float(0.5),
        ambientVolume=float(0.8),uiSoundMuted=false,pausedEventCount=0},{__index=manager,__metatable=false})
    registerManager(m,manager)
    if api.configureAudio then api.configureAudio(m) end
    return m
end
local instance=newManager()
SoundManager={new=newManager,instance=instance}
-- Missing local device operations retain the dedicated response.
for name,dispatch in pairs(managerAPI) do
    if manager[name]==nil then manager[name]=device.manager[name] end
end
manager.allowMusic=true
function getSoundManager() return instance end
GameSounds.soundIsPaused=false
function manager:getAmbientPieces() return self.ambientPieces end
function manager:registerEmitter(emitter) self.emitters[emitter]=true end
function manager:unregisterEmitter(emitter) self.emitters[emitter]=nil end
function manager:stop()
    for emitter in pairs(self.emitters) do emitter:stopAll() end
    self.emitters={}
    self.pausedEventCount=0
end
function manager:pauseSoundAndMusic() GameSounds.soundIsPaused=true end
function manager:resumeSoundAndMusic() GameSounds.soundIsPaused=false end
function pauseSoundAndMusic() instance:pauseSoundAndMusic() end
function resumeSoundAndMusic() instance:resumeSoundAndMusic() end
local function volume(name,field)
    manager['set'..name..'Volume']=function(self,n) self[field]=float(n) end
    manager['get'..name..'Volume']=function(self) return self[field] end
end
volume('Sound','soundVolume')
volume('Music','musicVolume')
volume('VehicleEngine','vehicleEngineVolume')
-- The pinned ambient setter deliberately ignores the requested gain.
function manager:setAmbientVolume(_) self.ambientVolume=1 end
function manager:getAmbientVolume() return 1 end
function manager:BlendThenStart() return native.sound_manager_blend_then_start(self) end
function manager:HasMusic() return native.sound_manager_has_music(self) end
function manager:IsMusicPlaying() return native.sound_manager_is_music_playing(self) end
function manager:PlayMusic() return native.sound_manager_play_music(self) end
function manager:PrepareMusic() return native.sound_manager_prepare_music(self) end
function manager:Start() return native.sound_manager_start(self) end
function manager:isUiSoundMuted() return native.sound_manager_is_ui_sound_muted(self) end
function manager:setUiSoundMuted(value) native.sound_manager_set_ui_sound_muted(self,value) end
function manager:playUISound(name)
    if self:isUiSoundMuted() then return 0 end
    local s=GameSounds.getSound(name)
    if not s or s.clips:isEmpty() then return 0 end
    local channel=self.uiEmitter:playClip(s:getRandomClip(),nil)
    self.uiEmitter:tick()
    return channel
end
function manager:isPlayingUISound(handle) return self.uiEmitter:isPlaying(handle) end
function manager:stopUISound(handle) self.uiEmitter:stopSound(handle) end
-- Server-side calls to the local-playback overloads have no audio result.
-- playServerSound is the separate, checkpointed network operation.
function manager:PlayWorldSound() return nil end
manager.PlaySound=manager.PlayWorldSound
manager.PlaySoundEvenSilent=manager.PlayWorldSound
manager.PlaySoundWav=manager.PlayWorldSound
manager.PlayJukeboxSound=manager.PlayWorldSound
function manager:PlayWorldSoundWav(name,a,b,c,d,e,f,g)
    if type(a)~='boolean' and type(e)=='number' then
        return self:PlayWorldSoundWav(name..(ZombRand(e)+1),a,b,c,d,f)
    end
    return nil
end
local dedicated=isServer()
function manager:isListenerInRange(x,y,range)
    if dedicated then return false end
    for i=0,getNumActivePlayers()-1 do
        local p=getSpecificPlayer(i)
        if p and not p:hasTrait(CharacterTrait.DEAF) then
            local dx,dy=p:getX()-x,p:getY()-y
            if dx*dx+dy*dy<range*range then return true end
        end
    end
    return false
end

local item=api.itemMethods
function item:playSoundOnPlayer(key)
    if not key then return end
    local owner=self:getOwnerPlayer(self:getContainer())
    if owner and owner.isLocalPlayer and owner:isLocalPlayer() then
        owner:getEmitter():playSound(tostring(key))
    end
end
function item:playActivateSound() self:playSoundOnPlayer(self:getScriptItem():getSoundByID('Activate')) end
function item:playDeactivateSound() self:playSoundOnPlayer(self:getScriptItem():getSoundByID('Deactivate')) end
function item:playActivateDeactivateSound()
    if self:isActivated() then self:playActivateSound() else self:playDeactivateSound() end
end
"#;
