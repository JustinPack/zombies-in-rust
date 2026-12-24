//! Event views start with survival::Simulation::moodle_levels. Lua
//! threshold overrides apply to the display, not the admission or tick.
use super::*;

const METHODS: &str = r#"
local playerById, resolve, float, api = ...
local attach = setmetatable
local typeMethods, levels, positions, labels, names, registry = {}, {}, {}, {}, {}, {}
local tokenMT={__index=typeMethods,__metatable=false}
local catalog,types={},{}
local parse,check=ResourceLocation.of,assert
MoodleType=catalog
local function register(label,base)
    local location=parse(label)
    check(base or location:getNamespace()~='base','reserved moodle namespace')
    local name=resolve(location)
    check(not registry[name],'duplicate moodle type')
    local token=attach({},tokenMT)
    labels[#labels+1]=label
    types[#labels],registry[name],positions[token],names[token]=token,token,#labels,name
    return token
end
function catalog.register(id) return register(id,false) end
local function entry(symbol,label)
    catalog[symbol]=register(label,true)
end
entry('ENDURANCE','Endurance')
entry('TIRED','Tired')
entry('HUNGRY','Hungry')
entry('PANIC','Panic')
entry('SICK','Sick')
entry('BORED','Bored')
entry('UNHAPPY','Unhappy')
entry('BLEEDING','Bleeding')
entry('WET','Wet')
entry('HAS_A_COLD','HasACold')
entry('ANGRY','Angry')
entry('STRESS','Stress')
entry('THIRST','Thirst')
entry('INJURED','Injured')
entry('PAIN','Pain')
entry('HEAVY_LOAD','HeavyLoad')
entry('DRUNK','Drunk')
entry('DEAD','Dead')
entry('ZOMBIE','Zombie')
entry('HYPERTHERMIA','Hyperthermia')
entry('HYPOTHERMIA','Hypothermia')
entry('WINDCHILL','Windchill')
entry('CANT_SPRINT','CantSprint')
entry('UNCOMFORTABLE','Uncomfortable')
entry('NOXIOUS_SMELL','NoxiousSmell')
entry('FOOD_EATEN','FoodEaten')
local fed = catalog.FOOD_EATEN
function catalog.get(id) return registry[resolve(id)] end
function typeMethods:toString() return names[self] end
function typeMethods:getTranslationName() return labels[positions[self]] end
tokenMT.__tostring=typeMethods.toString
local metadata,thresholds,overrides={}, {}, {}
local statMT={__index=metadata,__metatable=false}
MoodleStat={}
function MoodleStat.register(kind,minimum,lowest,moderate,highest,maximum)
    check(positions[kind])
    if not thresholds[kind] then
        thresholds[kind]=attach({float(minimum),float(lowest),float(moderate),
            float(highest),float(maximum),kind=kind},statMT)
    end
    return thresholds[kind]
end
function MoodleStat.get(kind) return thresholds[kind] end
function metadata:getMoodleType() return self.kind end
for i,label in ipairs({'Minimum','Lowest','Moderate','Highest','Maximum'}) do
    metadata['get'..label..'Threshold']=function(self) return self[i] end
    metadata['set'..label..'Threshold']=function(self,n)
        self[i]=float(n)
        overrides[self.kind]=true
    end
end
MoodleStat.ENDURANCE=MoodleStat.register(catalog.ENDURANCE,0.75, 0.5, 0.25, 0.1, 0.0)
MoodleStat.ANGRY=MoodleStat.register(catalog.ANGRY,0.0, 0.1, 0.25, 0.5, 0.75)
MoodleStat.TIRED=MoodleStat.register(catalog.TIRED,0.0, 0.6, 0.7, 0.8, 0.9)
MoodleStat.HUNGRY=MoodleStat.register(catalog.HUNGRY,0.0, 0.15, 0.25, 0.45, 0.7)
MoodleStat.PANIC=MoodleStat.register(catalog.PANIC,0.0, 6.0, 30.0, 65.0, 80.0)
MoodleStat.SICK=MoodleStat.register(catalog.SICK,0.0, 0.25, 0.5, 0.75, 0.9)
MoodleStat.BORED=MoodleStat.register(catalog.BORED,0.0, 25.0, 50.0, 75.0, 90.0)
MoodleStat.UNHAPPY=MoodleStat.register(catalog.UNHAPPY,0.0, 20.0, 45.0, 60.0, 80.0)
MoodleStat.STRESS=MoodleStat.register(catalog.STRESS,0.0, 0.25, 0.5, 0.75, 0.9)
MoodleStat.THIRST=MoodleStat.register(catalog.THIRST,0.0, 0.12, 0.25, 0.7, 0.84)
MoodleStat.PAIN=MoodleStat.register(catalog.PAIN,0.0, 10.0, 20.0, 50.0, 75.0)
MoodleStat.WET=MoodleStat.register(catalog.WET,0.0, 15.0, 40.0, 70.0, 90.0)
MoodleStat.HAS_A_COLD=MoodleStat.register(catalog.HAS_A_COLD,0.0, 20.0, 40.0, 60.0, 75.0)
MoodleStat.INJURED=MoodleStat.register(catalog.INJURED,0.0, 20.0, 40.0, 60.0, 75.0)
MoodleStat.DRUNK=MoodleStat.register(catalog.DRUNK,0.0, 10.0, 30.0, 50.0, 70.0)
MoodleStat.UNCOMFORTABLE=MoodleStat.register(catalog.UNCOMFORTABLE,0.0, 20.0, 40.0, 60.0, 80.0)
MoodleStat.NOXIOUS_SMELL=MoodleStat.register(catalog.NOXIOUS_SMELL,0.0, 0.001, 0.001, 0.002, 0.002)
MoodleStat.HYPOTHERMIA=MoodleStat.register(catalog.HYPOTHERMIA,0.0, 30.0, 70.0, 9.0, 100.0)
MoodleStat.WINDCHILL=MoodleStat.register(catalog.WINDCHILL,0.0, 5.0, 10.0, 15.0, 20.0)
MoodleStat.HEAVY_LOAD=MoodleStat.register(catalog.HEAVY_LOAD,0.0, 1.0, 1.25, 1.5, 1.75)
local byStat={
    [catalog.ANGRY]=CharacterStat.ANGER,[catalog.TIRED]=CharacterStat.FATIGUE,
    [catalog.HUNGRY]=CharacterStat.HUNGER,[catalog.PANIC]=CharacterStat.PANIC,
    [catalog.BORED]=CharacterStat.BOREDOM,[catalog.UNHAPPY]=CharacterStat.UNHAPPINESS,
    [catalog.THIRST]=CharacterStat.THIRST,[catalog.WET]=CharacterStat.WETNESS,
    [catalog.DRUNK]=CharacterStat.INTOXICATION,[catalog.UNCOMFORTABLE]=CharacterStat.DISCOMFORT
}
local function sampleFor(player)
    local moods=player:getMoodles()
    if moods then return moods.sample end
    return {body=player:getBodyDamageRemote(),wind=0,pain=0}
end
local function severity(player,kind,sample)
    local s,d=player:getStats(),sample.body or player:getBodyDamage()
    if d:getHealth()<=0 then
        if kind~=catalog.DEAD and kind~=catalog.ZOMBIE then return 0 end
        local infected=not d:IsFakeInfected() and s:get(CharacterStat.ZOMBIE_INFECTION)>=float(0.001)
        return (kind==catalog.ZOMBIE)==infected and 4 or 0
    end
    local t=thresholds[kind]
    if kind==catalog.ENDURANCE then
        local value=s:get(CharacterStat.ENDURANCE)
        for i=1,4 do if value>t[i] then return i-1 end end
        return 4
    elseif kind==catalog.BLEEDING then
        return d:isNeckBleeding() and 4 or math.min(4,d:getNumPartsBleeding())
    elseif kind==catalog.NOXIOUS_SMELL then
        local rate=player:getCorpseSicknessRate()
        if rate<=0 then return 0 end
        return rate>t[4] and 3 or rate>t[3] and 2 or 1
    elseif kind==catalog.HYPOTHERMIA then
        local c,alcohol=s:get(CharacterStat.TEMPERATURE),s:get(CharacterStat.INTOXICATION)
        if c==0 then return 0 end
        if c<25 then return 4 end
        if c<30 then return 3 end
        if c<35 and alcohol<=t[3] then return 2 end
        return c<36.5 and alcohol<=t[2] and 1 or 0
    elseif kind==catalog.HYPERTHERMIA then
        local c=s:get(CharacterStat.TEMPERATURE)
        return c>41 and 4 or c>40 and 3 or c>39 and 2 or c>37.5 and 1 or 0
    elseif kind==catalog.WINDCHILL then
        local wind=sample.wind
        return wind>t[5] and 4 or wind>t[4] and 3 or wind>t[3] and 2 or 0
    elseif kind==catalog.CANT_SPRINT then
        return player.moodleCantSprint and 1 or 0
    elseif kind==fed then
        local n,time=d:getHealthFromFoodTimer(),d:getStandardHealthFromFoodTime()
        return n>3*time and 4 or n>2*time and 3 or n>time and 2 or n>0 and 1 or 0
    end
    local value
    if byStat[kind] then value=s:get(byStat[kind])
    elseif kind==catalog.SICK then value=float(float(d:getApparentInfectionLevel()/100)+s:get(CharacterStat.SICKNESS))
    elseif kind==catalog.STRESS then value=s:getNicotineStress()
    elseif kind==catalog.HAS_A_COLD then value=d:getColdStrength()
    elseif kind==catalog.INJURED then value=float(100-d:getHealth())
    elseif kind==catalog.PAIN then value=sample.pain
    elseif kind==catalog.HEAVY_LOAD then
        local load,limit=player:getInventory():getCapacityWeight(),player:getMaxWeight()
        if limit==0 then return load>0 and 4 or 0 end
        value=float(load/limit)
    else return 0 end
    for i=5,2,-1 do
        local inclusive=kind==catalog.UNCOMFORTABLE or (kind==catalog.HEAVY_LOAD and i>2)
        if value>t[i] or (inclusive and value==t[i]) then return i-1 end
    end
    return 0
end
function api.previewMoodleLevel(actor,body,kind)
    if api.isPreviewActor(actor) then
        return severity(actor,kind,{body=body,wind=0,pain=actor:getStats():get(CharacterStat.PAIN)})
    end
    return actor:getMoodles():getMoodleLevel(kind)
end
local moodle={}
local single={__index=moodle,__metatable=false}
local good=Color.new(0.15686275,0.88235295,0.15686275)
local bad=Color.new(0.88235295,0.15686275,0.15686275)
Moodle={}
function Moodle.new(kind,player)
    check(positions[kind])
    return attach({kind=kind,player=player,count=0,up=true,color=Color.white,level=0,painTicks=0},single)
end
function moodle:getMoodleType() return self.kind end
function moodle:getLevel() return self.level end
function moodle:getChevronCount() return self.count end
function moodle:isChevronIsUp() return self.up end
function moodle:getChevronColor() return self.color end
function moodle:chevronDifference(n,up,color)
    return n~=self.count or up~=self.up or not rawequal(color,self.color)
end
function moodle:setChevron(n,up,color)
    self.count,self.up,self.color=math.min(3,math.max(0,n)),up,color or Color.white
end
local function setLevel(item,nextLevel)
    if item.level==nextLevel then return false end
    item.level=math.min(4,math.max(0,nextLevel))
    return true
end
function moodle:Update()
    local p,k=self.player,self.kind
    local sample=sampleFor(p)
    local body=sample.body or p:getBodyDamage()
    if k==catalog.PAIN and body:getHealth()>0 then
        self.painTicks=self.painTicks+1
        if self.painTicks<120 then return false end
        self.painTicks=0
        sample={body=body,pain=p:getStats():get(CharacterStat.PAIN)}
    end
    local nextLevel=severity(p,k,sample)
    if k==catalog.HYPOTHERMIA or k==catalog.HYPERTHERMIA then
        local count,up,color=0,self.up,self.color
        local c=p:getStats():get(CharacterStat.TEMPERATURE)
        local regulator=body:getThermoregulator()
        if regulator and (c<36.5 or c>37.5) then
            up,count=regulator:thermalChevronUp(),regulator:thermalChevronCount()
            if count>0 then color=(up==(k==catalog.HYPOTHERMIA)) and good or bad end
        end
        if nextLevel~=self.level or (nextLevel>0 and self:chevronDifference(count,up,color)) then
            self:setChevron(count,up,color)
        end
    end
    return setLevel(self,nextLevel)
end
Moodles={NeutralMoodleType=0,GoodMoodleType=1,BadMoodleType=2}
function levels:getMoodleLevel(kind) return self[positions[kind]] or 0 end
function levels:isMaxMoodleLevel(kind) return self[positions[kind]]==4 end
function levels:GoodBadNeutral(kind) return kind==fed and 1 or 2 end
function levels:getGoodBadNeutral(kind) return self:GoodBadNeutral(kind) end
local function translated(kind,n,suffix)
    if n==0 then return 'Invalid Moodle Level' end
    local key='Moodles_'..labels[positions[kind]]..suffix..math.min(n,4)
    return getText and getText(key) or key
end
function levels:getMoodleDisplayString(kind)
    return translated(kind,self:getMoodleLevel(kind),'_lvl')
end
function levels:getMoodleDescriptionString(kind)
    return translated(kind,self:getMoodleLevel(kind),'_desc_lvl')
end
function levels:UI_RefreshNeeded()
    local changed=self.state.changed
    self.state.changed=false
    return changed
end
function levels:setMoodlesStateChanged(refresh) self.state.changed=refresh end
local function remember(self)
    local state=self.state
    for i=1,#types do
        local value=self[i] or 0
        if (state[i] or 0)~=value then state.changed=true end
        state[i]=value
    end
end
function levels:Update()
    if self.independent then
        for i,item in ipairs(self.independent) do
            item:Update()
            self[i]=item:getLevel()
        end
    else
        for i,kind in ipairs(types) do self[i]=severity(self.player,kind,self.sample) end
    end
    remember(self)
end
local mt={__index=levels,__metatable=false}
local previous=attach({},{__mode='k'})
function Moodles.new(player)
    local independent={}
    for i,kind in ipairs(types) do independent[i]=Moodle.new(kind,player) end
    return attach({player=player,state={changed=false},sample=sampleFor(player),independent=independent},mt)
end
local function flag(i)
    return function(player) return player.gait[i] end
end
local moving,walking,sneaking,running=flag(1),flag(2),flag(3),flag(4)
local function sprinting(player)
    return player.gait[5] and (not player.canSprint or player:canSprint())
end
local function turn(player)
    if player.gait[5] and not sprinting(player) then return 1 end
    return player.travel[1]
end
local function limp(player) return player.travel[2] end
local function rope(player,down) return player.travel[down and 4 or 3] end
local function injury(player) return player.travel[5] end
local function sneakScale(player) return sneaking(player) and float(0.6) or 1 end
local function runSpeedModifier(player)
    local shoes=player:getWornItem('base:shoes')
    return (not shoes or shoes:getCondition()==0) and float(0.85) or 1
end
local function clothingSpeed(player)
    local worn=player:getWornItems()
    local sum,count=0,0
    for i=0,worn:size()-1 do
        local item=worn:getItemByIndex(i)
        if item.getRunSpeedModifier then
            local n=item:getRunSpeedModifier()
            if n~=1 then sum,count=float(sum+n),count+1 end
        end
    end
    if count==0 then sum,count=1,1 end
    if not player:getWornItem('base:shoes') then sum=float(sum*float(0.8)) end
    return float(sum/count)
end
return function(id,values,gait,travel,pain,wind)
    local moodles=attach(values,mt)
    local player=playerById(id)
    local state=previous[player] or {changed=false}
    previous[player]=state
    moodles.player,moodles.state,moodles.sample=player,state,{pain=pain,wind=wind}
    for kind in pairs(overrides) do
        moodles[positions[kind]]=severity(player,kind,moodles.sample)
    end
    remember(moodles)
    player.getMoodles=function() return moodles end
    player.gait,player.travel=gait,travel
    player.isPlayerMoving,player.isWalking= moving,walking
    player.isSneaking,player.isRunning,player.isSprinting=sneaking,running,sprinting
    player.IsRunning=running
    player.getRunSpeedModifier,player.calcRunSpeedModByClothing=runSpeedModifier,clothingSpeed
    player.getFootInjurySpeedModifier,player.calculateSneakLimpSpeedScale=injury,sneakScale
    player.getTurnDelta,player.getSneakLimpSpeedScale,player.getClimbRopeSpeed=turn,limp,rope
end
"#;

pub(super) fn install(lua: &Lua, api: &Table, resolve: Function) -> mlua::Result<()> {
    let player = lua.globals().raw_get::<Function>("getPlayerByOnlineID")?;
    let attach = lua
        .load(METHODS)
        .set_mode(ChunkMode::Text)
        .call::<Function>((
            player,
            resolve,
            lua.create_function(|_, n: f32| n.is_finite().then_some(n).ok_or_else(bad))?,
            api.clone(),
        ))?;
    api.raw_set("moodles", attach)
}

pub(super) fn expose(
    engine: &Engine,
    id: Identity,
    survival: &survival::Simulation,
    body: &[u8],
    load: f32,
) -> mlua::Result<()> {
    let levels = survival
        .moodle_levels(id.owner, body, load)
        .ok_or_else(bad)?;
    let (gait, travel) = survival.mobility(id.owner, body, &levels).ok_or_else(bad)?;
    let (pain, wind) = survival.moodle_samples(id.owner).ok_or_else(bad)?;
    let values = engine.lua.create_sequence_from(levels)?;
    let gait = engine.lua.create_sequence_from(gait)?;
    let travel = engine.lua.create_sequence_from(travel)?;
    engine
        .api
        .raw_get::<Function>("moodles")?
        .call::<()>((id.online(), values, gait, travel, pain, wind))
}
