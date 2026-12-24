use super::{ChunkMode, Lua, Table, WorldHost, bad, stock};
use std::collections::HashMap;

// The sandbox packet is already authenticated during preparation. For server
// settings consume only the public connection table and the permitted fields.
// This module never reads an INI path, credentials, or private control inputs.
fn read_fields(mut input: &[u8], sandbox: bool) -> Option<HashMap<&str, &str>> {
    if sandbox {
        input = input.strip_prefix(b"SAND")?;
        if stock::int(&mut input)? != 251 || stock::int(&mut input)? != 6 {
            return None;
        }
    }
    let count = stock::int(&mut input)?;
    if count > 4096 { return None; }
    let mut fields = HashMap::new();
    for _ in 0..count {
        let name = std::str::from_utf8(stock::text(&mut input, 256)?).ok()?;
        let raw = std::str::from_utf8(stock::text(&mut input, 32767)?).ok()?;
        if name.is_empty() || fields.insert(name, raw).is_some() { return None; }
    }
    if sandbox && !input.is_empty() {
        stock::text(&mut input, 32767)?;
    }
    input.is_empty().then_some(fields)
}

fn row(lua: &Lua, key: &str, kind: &str, value: &str) -> mlua::Result<Table> {
    let r = lua.create_table_with_capacity(7, 0)?;
    r.raw_set(1, key)?;
    r.raw_set(2, kind)?;
    r.raw_set(3, value)?;
    match kind {
        "integer" | "enum" => r.raw_set(4, value.parse::<i32>().map_err(|_| bad())?)?,
        "double" => {
            let v = value.parse::<f64>().map_err(|_| bad())?;
            if !v.is_finite() { return Err(bad()); }
            r.raw_set(4, v)?;
        }
        "boolean" => r.raw_set(4, crate::server::strings::boolean(value).ok_or_else(bad)?)?,
        _ => r.raw_set(4, value)?,
    }
    Ok(r)
}

pub(super) fn display_number(value: f64) -> String {
    if value.is_infinite() {
        return (if value.is_sign_negative() { "-Infinity" } else { "Infinity" }).to_owned();
    }
    if value.is_finite() && value != 0.0 && !(0.001..10_000_000.0).contains(&value.abs()) {
        let s = format!("{value:E}");
        if let Some((base,exp)) = s.split_once('E') {
            return format!("{base}{}E{exp}", if base.contains('.') { "" } else { ".0" });
        }
    }
    format!("{value:?}")
}

fn converters(lua: &Lua) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.raw_set("integer", lua.create_function(|_, s: String| Ok(crate::server::strings::integer(&s)))?)?;
    t.raw_set("double", lua.create_function(|_, s: String| Ok(super::scalar_math::parse_float(Some(s))))?)?;
    t.raw_set("decimal", lua.create_function(|_, v: f64| Ok(display_number(v)))?)?;
    t.raw_set("truncate", lua.create_function(|_, v: f64| Ok(v as i32))?)?;
    t.raw_set("limit", lua.create_function(|_, (value, units): (String, i32)| {
        if units <= 0 || value.len() <= units as usize { return Ok(value); }
        let part: Vec<_> = value.encode_utf16().take(units as usize).collect();
        Ok(String::from_utf16_lossy(&part))
    })?)?;
    Ok(t)
}

pub(super) fn install_options(lua: &Lua, world: &WorldHost<'_>, data_views: Table) -> mlua::Result<()> {
    let assets = &world.pack.assets;
    let mut bytes = Vec::new();
    assets.settings.encode(&mut bytes);
    let exposed = read_fields(&bytes, false).ok_or_else(bad)?;
    let fields = read_fields(assets.sandbox(), true).ok_or_else(bad)?;
    let server = lua.create_table()?;
    let sandbox = lua.create_table()?;
    for &(key, kind) in PUBLIC {
        if let Some(&value) = exposed.get(key) {
            let &(_,lo,hi,default,limit)=PUBLIC_BOUNDS.iter().find(|r|r.0==key).ok_or_else(bad)?;
            let entry=row(lua,key,kind,value)?;
            entry.raw_set(5,lo.parse::<f64>().ok())?;
            entry.raw_set(6,hi.parse::<f64>().ok())?;
            let initial=if default.is_empty() {value} else {default};
            entry.raw_set(7,row(lua,key,kind,initial)?.raw_get::<mlua::Value>(4)?)?;
            if limit>=0 {entry.raw_set("maxLength",limit)?;}
            server.raw_push(entry)?;
        }
    }
    for &(key, kind, default, min, max) in SANDBOX {
        let value = fields.get(key).copied().unwrap_or(default);
        let entry = row(lua, key, kind, value)?;
        entry.raw_set(5, min.parse::<f64>().ok())?;
        entry.raw_set(6, max.parse::<f64>().ok())?;
        let fallback = row(lua, key, kind, default)?;
        entry.raw_set(7, fallback.raw_get::<mlua::Value>(4)?)?;
        sandbox.raw_push(entry)?;
    }
    let single = lua.create_function(|_, n: f64| Ok(n as f32))?;
    let configure = lua.load(CONFIG).set_mode(ChunkMode::Text)
        .call::<mlua::Function>(converters(lua)?)?;
    lua.load(OPTIONS).set_mode(ChunkMode::Text)
        .call::<()>((server, sandbox, assets.settings.capacity, single, configure, data_views))
}

// Only options constructed or copied by scripts have mutable values.
// No callback can replace a bound setting or obtain its private source text.
const CONFIG: &str = r#"
local convert=...
local function boolean(s)
    if type(s)=='string' then
        local folded=s:lower()
        if folded=='true' or s=='1' then return true end
        if folded=='false' or s=='0' then return false end
    end
end
local function numberType(kind) return kind=='integer' or kind=='enum' end
local function checkRange(d,n)
    return n~=nil and (not d[5] or n>=d[5]) and (not d[6] or n<=d[6])
end
local function stringForm(kind,v)
    if kind=='double' then return convert.decimal(v) end
    if numberType(kind) then return string.format('%.0f',v) end
    return tostring(v)
end
local function contains(values,key)
    for i=1,#values do if values[i]==key then return true end end
    return false
end
local function refresh(d)
    if not d.csv then return end
    d.csv:clear()
    local csv=d[4]:gsub('%s+','')
    if csv=='' then d.csv:add(''); return end
    csv=csv:gsub(',+$','')
    if csv~='' then
        for s in (csv..','):gmatch('([^,]*),') do d.csv:add(s) end
    end
end
return function(entry,mt,values)
    local function make(name,kind,default,lo,hi,callback)
        assert(type(name)=='string' and name~='' and not name:find('=',1,true),'invalid option name')
        if kind=='boolean' then assert(type(default)=='boolean')
        elseif kind=='string' then assert(type(default)=='string')
        else
            assert(type(default)=='number')
            if numberType(kind) then
                assert(lo%1==0 and hi%1==0 and default%1==0 and lo>=-2147483648 and hi<=2147483647)
            end
            assert(not (default<lo or default>hi),'invalid option range')
        end
        local obj=setmetatable({},mt)
        values[obj]={name,kind,stringForm(kind,default),default,lo,hi,default,
            owned=true,callback=callback}
        return obj
    end
    BooleanConfigOption={new=function(n,v) return make(n,'boolean',v) end}
    IntegerConfigOption={new=function(n,lo,hi,v,cb) return make(n,'integer',v,lo,hi,cb) end}
    DoubleConfigOption={new=function(n,lo,hi,v) return make(n,'double',v,lo,hi) end}
    EnumConfigOption={new=function(n,count,v) return make(n,'enum',v,1,count) end}
    StringConfigOption={}
    function StringConfigOption.new(name,v,extra)
        local choices,cb,maxLength
        if type(extra)=='number' then maxLength=extra
        elseif type(extra)=='function' or type(extra)=='table' and extra.onChanged then cb=extra
        elseif type(extra)=='table' then
            choices={}
            if extra.get and extra.size then
                for i=0,extra:size()-1 do choices[i+1]=extra:get(i) end
            else for i,s in ipairs(extra) do choices[i]=s end end
            assert(#choices>0)
            if not contains(choices,v) then v=choices[1] end
        end
        local obj=make(name,'string',v or '',nil,nil,cb)
        values[obj].allowed,values[obj].maxLength=choices,maxLength
        return obj
    end
    function entry:makeCopy()
        local src=values[self]
        local d={}
        for key,value in pairs(src) do
            if key~='callback' and key~='csv' then d[key]=value end
        end
        if d[7]==nil then d[7]=d[4] end
        d.owned=true
        local copy=setmetatable({},mt)
        values[copy]=d
        return copy
    end
    function entry:setOnChangeCallback(callback)
        local d=values[self]
        if d.owned then d.callback=callback end
    end
    function entry:invokeOnChangeEvent()
        local cb=values[self].callback
        if type(cb)=='function' then cb(self) elseif cb then cb:onChanged(self) end
    end
    function entry:getValueAsLuaString()
        local s=self:getValueAsString()
        if self:getType()=='string' then return '"'..s:gsub('\\','\\\\'):gsub('"','\\"')..'"' end
        return s
    end
    function entry:getTooltip() return self:getValueAsString() end
    function entry:getSplitCSVList()
        local d=values[self]
        if d[2]~='string' then return nil end
        if not d.csv then d.csv=HashSet.new(); refresh(d) end
        return d.csv
    end
    function entry:isValidString(s)
        local d=values[self]
        if d[2]=='string' then return not d.allowed or contains(d.allowed,s) end
        if type(s)~='string' then return false end
        if d[2]=='boolean' then return boolean(s)~=nil end
        if d[2]=='double' then return checkRange(d,convert.double(s)) end
        return checkRange(d,convert.integer(s))
    end
    local function update(self,v)
        local d=values[self]
        if not d.owned then return end
        local changed=d[4]~=v
        d[4],d[3]=v,stringForm(d[2],v)
        if changed and (d[2]=='string' or numberType(d[2])) then self:invokeOnChangeEvent() end
        if d[2]=='string' then refresh(d) end
    end
    function entry:setValue(v)
        local d=values[self]
        if not d.owned then return end
        if d[2]=='string' then
            if d.allowed and not contains(d.allowed,v) then return end
            if v==nil then v='' end
            if type(v)~='string' then return end
            if d.maxLength then v=convert.limit(v,d.maxLength) end
        elseif d[2]=='boolean' then
            if type(v)~='boolean' then return end
        else
            if type(v)~='number' then return end
            if numberType(d[2]) then v=convert.truncate(v) end
            if d[5] and v<d[5] or d[6] and v>d[6] then return end
        end
        update(self,v)
    end
    function entry:setValueFromObject(v)
        local d=values[self]
        if not d.owned then return end
        if d[2]=='string' then
            if d.allowed and not contains(d.allowed,v) then return end
            if type(v)=='number' then v=convert.decimal(v) end
            update(self,v==nil and '' or tostring(v))
        elseif type(v)=='string' then self:parse(v)
        elseif d[2]=='boolean' and type(v)=='number' then self:setValue(v~=0)
        else self:setValue(v) end
    end
    function entry:parse(s)
        local d=values[self]
        if not d.owned then return end
        if d[2]=='string' then self:setValueFromObject(s)
        elseif d[2]=='boolean' then self:setValue(boolean(s))
        elseif type(s)=='string' then self:setValue(convert.double(s)) end
    end
    function entry:resetToDefault()
        local d=values[self]
        local default=entry.getDefaultValue(self)
        if d[2]=='string' then update(self,default) else self:setValue(default) end
    end
    function entry:setDefaultToCurrentValue()
        local d=values[self]
        if d.owned then d[7]=d[4] end
    end
    function entry:setDefault(v)
        local d=values[self]
        if d.owned and d[2]=='double' and type(v)=='number' then d[7]=v end
    end
ArrayConfigOption={}
local arrayCopies=setmetatable({},{__mode='k'})
local function splitFields(s,sep)
    if type(s)~='string' then return nil end
    local result={}
    if s:match('^%s*$') then return result end
    local literal=sep:gsub('\\([%.|+*?%[%](){}^$\\])','%1')
    local whitespace=sep=='\\s+' or sep=='\\s'
    if whitespace then literal=sep=='\\s+' and '%s+' or '%s' end
    local offset=1
    while true do
        local first,last=s:find(literal,offset,not whitespace)
        result[#result+1]=s:sub(offset,first and first-1 or -1)
        if not first then break end
        offset=last+1
    end
    while result[#result]=='' do table.remove(result) end
    return result
end
function ArrayConfigOption.new(name,handler,sep,initial)
    sep=sep or ','
    assert(type(name)=='string' and #name>0 and not name:find('=',1,true))
    assert(type(sep)=='string' and #sep>0)
    local a,items,defaults={},{},{}
    local fixed,multi=-1,false
    local parser=handler:makeCopy()
    local function resized(list,n)
        assert(n>=0 and n%1==0)
        fixed=n
        parser:resetToDefault()
        for i=#list+1,n do list[i]=parser:makeCopy() end
        for i=#list,n+1,-1 do list[i]=nil end
    end
    local function copied(list)
        local dest={}
        for i,x in ipairs(list) do dest[i]=x:makeCopy() end
        return dest
    end
    local function format(list)
        local strings={}
        for i,x in ipairs(list) do strings[i]=x:getValueAsString() end
        return table.concat(strings,sep)
    end
    function a:getType() return 'array' end
    function a:getName() return name end
    function a:setFixedSize(n)
        if n>0 then resized(items,n) resized(defaults,n) else fixed=-1 end
        return self
    end
    function a:setMultiLine(v) multi=v return self end
    function a:isMultiLine() return multi end
    function a:clear() items={} end
    function a:resetToDefault() items=copied(defaults) end
    function a:setDefaultToCurrentValue() defaults=copied(items) end
    function a:getValueAsString() return format(items) end
    a.getValueAsObject,a.getTooltip=a.getValueAsString,a.getValueAsString
    local function checked(s)
        local fields=splitFields(s,sep)
        if not fields then return end
        for _,x in ipairs(fields) do if not parser:isValidString(x) then return end end
        return fields
    end
    function a:isValidString(s) return checked(s)~=nil end
    function a:setValueFromObject(s)
        local fields=checked(s)
        if not fields then return end
        if not multi then items={} end
        for _,x in ipairs(fields) do
            parser:resetToDefault()
            parser:parse(x)
            items[#items+1]=parser:makeCopy()
        end
        if fixed>0 then resized(items,fixed) end
    end
    a.parse=a.setValueFromObject
    function a:size() return #items end
    function a:getElement(i) return assert(items[i+1]) end
    function a:setValueVarArgs(...)
        local n=select('#',...)
        if fixed>0 then
            n=math.min(fixed,n)
            if #items<fixed then resized(items,fixed) end
        else resized(items,n) end
        for i=1,n do items[i]:setValueFromObject((select(i,...))) end
        return self
    end
    function a:getElementAsDouble(i,fallback)
        if parser:getType()=='double' and items[i+1] then return items[i+1]:getValue() end
        return fallback
    end
    function a:getValueAsColorInfo(out)
        local function channel(i) return self:getElementAsDouble(i,1) end
        return out:set(channel(0),channel(1),channel(2),channel(3))
    end
    function a:makeCopy()
        local dest=ArrayConfigOption.new(name,parser,sep,format(defaults))
        arrayCopies[dest](copied(items))
        return dest
    end
    arrayCopies[a]=function(copy) items=copy end
    a:parse(initial)
    a:setDefaultToCurrentValue()
    return a
end
end
"#;

const OPTIONS: &str = r#"
local current,rules,maxPlayers,single,configure,native=...
local setmeta,sort,ipairs= setmetatable,table.sort,ipairs
local indexed={}
function indexed:size() return #self end
function indexed:get(i) return self[i+1] end
function indexed:isEmpty() return #self==0 end
function indexed:contains(x)
    for _,v in ipairs(self) do if v==x then return true end end
    return false
end
local listMT={__index=indexed,__metatable=false}
local values=setmeta({},{__mode='k'})
local entry={}
function entry:getName() return values[self][1] end
function entry:getType() return values[self].displayType or values[self][2] end
function entry:getValueAsString() return values[self][3] end
function entry:getValue() return values[self][4] end
entry.getValueAsObject=entry.getValue
function entry:getMin() return values[self][5] end
function entry:getMax() return values[self][6] end
entry.getNumValues=entry.getMax
function entry:getDefaultValue() return values[self][7] end
function entry:getTableName() return values[self][8] end
function entry:getShortName() return values[self][9] end
function entry:asConfigOption() return self end
function entry:toTable(t)
    local parent=self:getTableName()
    if parent then
        if type(t[parent])~='table' then t[parent]={} end
        t=t[parent]
    end
    t[self:getShortName()]=self:getValue()
end
local entryMT={__index=entry,__metatable=false}
configure(entry,entryMT,values)
local fieldNames={
    ['Zombies']={'zombies','ZombieCount',nil},
    ['Distribution']={'distribution','ZombieDistribution',nil},
    ['ZombieVoronoiNoise']={'zombieVoronoiNoise',nil,nil},
    ['ZombieRespawn']={'zombieRespawn','ZombieRespawn',nil},
    ['ZombieMigrate']={'zombieMigrate','ZombieMigrate',nil},
    ['DayLength']={'dayLength',nil,nil},
    ['StartYear']={'startYear',nil,nil},
    ['StartMonth']={'startMonth',nil,nil},
    ['StartDay']={'startDay',nil,nil},
    ['StartTime']={'startTime',nil,nil},
    ['DayNightCycle']={'dayNightCycle',nil,'DayNightCycle'},
    ['ClimateCycle']={'climateCycle',nil,'ClimateCycle'},
    ['FogCycle']={'fogCycle',nil,'FogCycle'},
    ['WaterShut']={'waterShut',nil,'Shutoff'},
    ['ElecShut']={'elecShut',nil,nil},
    ['AlarmDecay']={'alarmDecay',nil,'Shutoff'},
    ['WaterShutModifier']={'waterShutModifier','WaterShut',nil},
    ['ElecShutModifier']={'elecShutModifier','ElecShut',nil},
    ['AlarmDecayModifier']={'alarmDecayModifier','AlarmDecay',nil},
    ['FoodLootNew']={'foodLootNew',nil,nil},
    ['LiteratureLootNew']={'literatureLootNew',nil,nil},
    ['SkillBookLoot']={'skillBookLoot',nil,nil},
    ['RecipeResourceLoot']={'recipeResourceLoot',nil,nil},
    ['MedicalLootNew']={'medicalLootNew',nil,nil},
    ['SurvivalGearsLootNew']={'survivalGearsLootNew',nil,nil},
    ['CannedFoodLootNew']={'cannedFoodLootNew',nil,nil},
    ['WeaponLootNew']={'weaponLootNew',nil,nil},
    ['RangedWeaponLootNew']={'rangedWeaponLootNew',nil,nil},
    ['AmmoLootNew']={'ammoLootNew',nil,nil},
    ['MechanicsLootNew']={'mechanicsLootNew',nil,nil},
    ['OtherLootNew']={'otherLootNew',nil,nil},
    ['ClothingLootNew']={'clothingLootNew',nil,nil},
    ['ContainerLootNew']={'containerLootNew',nil,nil},
    ['KeyLootNew']={'keyLootNew',nil,nil},
    ['MediaLootNew']={'mediaLootNew',nil,nil},
    ['MementoLootNew']={'mementoLootNew',nil,nil},
    ['CookwareLootNew']={'cookwareLootNew',nil,nil},
    ['MaterialLootNew']={'materialLootNew',nil,nil},
    ['FarmingLootNew']={'farmingLootNew',nil,nil},
    ['ToolLootNew']={'toolLootNew',nil,nil},
    ['RollsMultiplier']={'rollsMultiplier',nil,nil},
    ['LootItemRemovalList']={'lootItemRemovalList',nil,nil},
    ['RemoveStoryLoot']={'removeStoryLoot',nil,nil},
    ['RemoveZombieLoot']={'removeZombieLoot',nil,nil},
    ['ZombiePopLootEffect']={'zombiePopLootEffect','ZombiePopLootEffect',nil},
    ['InsaneLootFactor']={'insaneLootFactor',nil,nil},
    ['ExtremeLootFactor']={'extremeLootFactor',nil,nil},
    ['RareLootFactor']={'rareLootFactor',nil,nil},
    ['NormalLootFactor']={'normalLootFactor',nil,nil},
    ['CommonLootFactor']={'commonLootFactor',nil,nil},
    ['AbundantLootFactor']={'abundantLootFactor',nil,nil},
    ['Temperature']={'temperature','WorldTemperature',nil},
    ['Rain']={'rain','RainAmount',nil},
    ['ErosionSpeed']={'erosionSpeed',nil,nil},
    ['ErosionDays']={'erosionDays',nil,nil},
    ['Farming']={'farming','FarmingSpeed',nil},
    ['CompostTime']={'compostTime',nil,nil},
    ['StatsDecrease']={'statsDecrease','StatDecrease',nil},
    ['NatureAbundance']={'natureAbundance','NatureAmount',nil},
    ['Alarm']={'alarm','HouseAlarmFrequency',nil},
    ['LockedHouses']={'lockedHouses','LockedHouseFrequency',nil},
    ['StarterKit']={'starterKit',nil,nil},
    ['Nutrition']={'nutrition',nil,nil},
    ['FoodRotSpeed']={'foodRotSpeed','FoodSpoil',nil},
    ['FridgeFactor']={'fridgeFactor','FridgeEffect',nil},
    ['SeenHoursPreventLootRespawn']={'seenHoursPreventLootRespawn',nil,nil},
    ['HoursForLootRespawn']={'hoursForLootRespawn',nil,nil},
    ['MaxItemsForLootRespawn']={'maxItemsForLootRespawn',nil,nil},
    ['ConstructionPreventsLootRespawn']={'constructionPreventsLootRespawn',nil,nil},
    ['WorldItemRemovalList']={'worldItemRemovalList',nil,nil},
    ['HoursForWorldItemRemoval']={'hoursForWorldItemRemoval',nil,nil},
    ['ItemRemovalListBlacklistToggle']={'itemRemovalListBlacklistToggle',nil,nil},
    ['TimeSinceApo']={'timeSinceApo',nil,nil},
    ['PlantResilience']={'plantResilience',nil,nil},
    ['PlantAbundance']={'plantAbundance',nil,'FarmingAmount'},
    ['EndRegen']={'endRegen','EnduranceRegen',nil},
    ['Helicopter']={'helicopter',nil,'HelicopterFreq'},
    ['MetaEvent']={'metaEvent',nil,'MetaEventFreq'},
    ['SleepingEvent']={'sleepingEvent',nil,'MetaEventFreq'},
    ['GeneratorFuelConsumption']={'generatorFuelConsumption',nil,nil},
    ['GeneratorSpawning']={'generatorSpawning',nil,nil},
    ['AnnotatedMapChance']={'annotatedMapChance',nil,nil},
    ['CharacterFreePoints']={'characterFreePoints',nil,nil},
    ['ConstructionBonusPoints']={'constructionBonusPoints',nil,nil},
    ['NightDarkness']={'nightDarkness',nil,nil},
    ['NightLength']={'nightLength',nil,nil},
    ['BoneFracture']={'boneFracture',nil,nil},
    ['HoursForCorpseRemoval']={'hoursForCorpseRemoval',nil,nil},
    ['DecayingCorpseHealthImpact']={'decayingCorpseHealthImpact',nil,nil},
    ['ZombieHealthImpact']={'zombieHealthImpact',nil,nil},
    ['BloodLevel']={'bloodLevel',nil,nil},
    ['ClothingDegradation']={'clothingDegradation',nil,nil},
    ['FireSpread']={'fireSpread',nil,nil},
    ['DaysForRottenFoodRemoval']={'daysForRottenFoodRemoval',nil,nil},
    ['AllowExteriorGenerator']={'allowExteriorGenerator',nil,nil},
    ['MaxFogIntensity']={'maxFogIntensity',nil,nil},
    ['MaxRainFxIntensity']={'maxRainFxIntensity',nil,nil},
    ['EnableSnowOnGround']={'enableSnowOnGround',nil,nil},
    ['AttackBlockMovements']={'attackBlockMovements',nil,nil},
    ['SurvivorHouseChance']={'survivorHouseChance',nil,nil},
    ['VehicleStoryChance']={'vehicleStoryChance',nil,'SurvivorHouseChance'},
    ['ZoneStoryChance']={'zoneStoryChance',nil,'SurvivorHouseChance'},
    ['AllClothesUnlocked']={'allClothesUnlocked',nil,nil},
    ['EnableTaintedWaterText']={'enableTaintedWaterText',nil,nil},
    ['EnableVehicles']={'enableVehicles',nil,nil},
    ['CarSpawnRate']={'carSpawnRate',nil,nil},
    ['ZombieAttractionMultiplier']={'zombieAttractionMultiplier',nil,nil},
    ['VehicleEasyUse']={'vehicleEasyUse',nil,nil},
    ['InitialGas']={'initialGas',nil,nil},
    ['FuelStationGasInfinite']={'fuelStationGasInfinite',nil,nil},
    ['FuelStationGasMin']={'fuelStationGasMin',nil,nil},
    ['FuelStationGasMax']={'fuelStationGasMax',nil,nil},
    ['FuelStationGasEmptyChance']={'fuelStationGasEmptyChance',nil,nil},
    ['LockedCar']={'lockedCar',nil,nil},
    ['CarGasConsumption']={'carGasConsumption',nil,nil},
    ['CarGeneralCondition']={'carGeneralCondition',nil,nil},
    ['CarDamageOnImpact']={'carDamageOnImpact',nil,nil},
    ['TrafficJam']={'trafficJam',nil,nil},
    ['CarAlarm']={'carAlarm','CarAlarmFrequency',nil},
    ['PlayerDamageFromCrash']={'playerDamageFromCrash',nil,nil},
    ['SirenShutoffHours']={'sirenShutoffHours',nil,nil},
    ['ChanceHasGas']={'chanceHasGas',nil,nil},
    ['RecentlySurvivorVehicles']={'recentlySurvivorVehicles',nil,nil},
    ['MultiHitZombies']={'multiHitZombies',nil,nil},
    ['RearVulnerability']={'rearVulnerability',nil,nil},
    ['SirenEffectsZombies']={'sirenEffectsZombies',nil,nil},
    ['AnimalStatsModifier']={'animalStatsModifier',nil,'AnimalSpeed'},
    ['AnimalMetaStatsModifier']={'animalMetaStatsModifier',nil,'AnimalSpeed'},
    ['AnimalPregnancyTime']={'animalPregnancyTime',nil,'AnimalSpeed'},
    ['AnimalAgeModifier']={'animalAgeModifier',nil,'AnimalSpeed'},
    ['AnimalMilkIncModifier']={'animalMilkIncModifier',nil,'AnimalSpeed'},
    ['AnimalWoolIncModifier']={'animalWoolIncModifier',nil,'AnimalSpeed'},
    ['AnimalRanchChance']={'animalRanchChance',nil,'AnimalRanchChance'},
    ['AnimalGrassRegrowTime']={'animalGrassRegrowTime',nil,nil},
    ['AnimalMetaPredator']={'animalMetaPredator',nil,nil},
    ['AnimalMatingSeason']={'animalMatingSeason',nil,nil},
    ['AnimalEggHatch']={'animalEggHatch',nil,'AnimalSpeed'},
    ['AnimalSoundAttractZombies']={'animalSoundAttractZombies',nil,nil},
    ['AnimalTrackChance']={'animalTrackChance',nil,'HouseAlarmFrequency'},
    ['AnimalPathChance']={'animalPathChance',nil,'HouseAlarmFrequency'},
    ['MaximumRatIndex']={'maximumRatIndex',nil,nil},
    ['DaysUntilMaximumRatIndex']={'daysUntilMaximumRatIndex',nil,nil},
    ['MetaKnowledge']={'metaKnowledge',nil,nil},
    ['SeeNotLearntRecipe']={'seeNotLearntRecipe',nil,nil},
    ['MaximumLootedBuildingRooms']={'maximumLootedBuildingRooms',nil,nil},
    ['EnablePoisoning']={'enablePoisoning',nil,nil},
    ['MaggotSpawn']={'maggotSpawn',nil,nil},
    ['LightBulbLifespan']={'lightBulbLifespan',nil,nil},
    ['FishAbundance']={'fishAbundance','FishAmount',nil},
    ['LevelForMediaXPCutoff']={'levelForMediaXpCutoff',nil,nil},
    ['LevelForDismantleXPCutoff']={'levelForDismantleXpCutoff',nil,nil},
    ['BloodSplatLifespanDays']={'bloodSplatLifespanDays',nil,nil},
    ['LiteratureCooldown']={'literatureCooldown',nil,nil},
    ['NegativeTraitsPenalty']={'negativeTraitsPenalty',nil,nil},
    ['MinutesPerPage']={'minutesPerPage',nil,nil},
    ['KillInsideCrops']={'killInsideCrops',nil,nil},
    ['PlantGrowingSeasons']={'plantGrowingSeasons',nil,nil},
    ['PlaceDirtAboveground']={'placeDirtAboveground',nil,nil},
    ['FarmingSpeedNew']={'farmingSpeedNew',nil,nil},
    ['FarmingAmountNew']={'farmingAmountNew',nil,nil},
    ['MaximumLooted']={'maximumLooted',nil,nil},
    ['DaysUntilMaximumLooted']={'daysUntilMaximumLooted',nil,nil},
    ['RuralLooted']={'ruralLooted',nil,nil},
    ['MaximumDiminishedLoot']={'maximumDiminishedLoot',nil,nil},
    ['DaysUntilMaximumDiminishedLoot']={'daysUntilMaximumDiminishedLoot',nil,nil},
    ['MuscleStrainFactor']={'muscleStrainFactor',nil,nil},
    ['DiscomfortFactor']={'discomfortFactor',nil,nil},
    ['WoundInfectionFactor']={'woundInfectionFactor',nil,nil},
    ['NoBlackClothes']={'noBlackClothes',nil,nil},
    ['EasyClimbing']={'easyClimbing',nil,nil},
    ['MaximumFireFuelHours']={'maximumFireFuelHours',nil,nil},
    ['FirearmUseDamageChance']={'firearmUseDamageChance',nil,nil},
    ['FirearmNoiseMultiplier']={'firearmNoiseMultiplier',nil,nil},
    ['FirearmJamMultiplier']={'firearmJamMultiplier',nil,nil},
    ['FirearmMoodleMultiplier']={'firearmMoodleMultiplier',nil,nil},
    ['FirearmWeatherMultiplier']={'firearmWeatherMultiplier',nil,nil},
    ['FirearmHeadGearEffect']={'firearmHeadGearEffect',nil,nil},
    ['ClayLakeChance']={'clayLakeChance',nil,nil},
    ['ClayRiverChance']={'clayRiverChance',nil,nil},
    ['GeneratorTileRange']={'generatorTileRange',nil,nil},
    ['GeneratorVerticalPowerRange']={'generatorVerticalPowerRange',nil,nil},
    ['Basement.SpawnFrequency']={'spawnFrequency','BasementSpawnFrequency',nil},
    ['Map.AllowMiniMap']={'allowMiniMap',nil,nil},
    ['Map.AllowWorldMap']={'allowWorldMap',nil,nil},
    ['Map.MapAllKnown']={'mapAllKnown',nil,nil},
    ['Map.MapNeedsLight']={'mapNeedsLight',nil,nil},
    ['MultiplierConfig.Global']={'xpMultiplierGlobal',nil,nil},
    ['MultiplierConfig.GlobalToggle']={'xpMultiplierGlobalToggle',nil,nil},
    ['MultiplierConfig.Fitness']={'xpMultiplierFitness',nil,nil},
    ['MultiplierConfig.Strength']={'xpMultiplierStrength',nil,nil},
    ['MultiplierConfig.Sprinting']={'xpMultiplierSprinting',nil,nil},
    ['MultiplierConfig.Lightfoot']={'xpMultiplierLightfoot',nil,nil},
    ['MultiplierConfig.Nimble']={'xpMultiplierNimble',nil,nil},
    ['MultiplierConfig.Sneak']={'xpMultiplierSneak',nil,nil},
    ['MultiplierConfig.Axe']={'xpMultiplierAxe',nil,nil},
    ['MultiplierConfig.Blunt']={'xpMultiplierBlunt',nil,nil},
    ['MultiplierConfig.SmallBlunt']={'xpMultiplierSmallBlunt',nil,nil},
    ['MultiplierConfig.LongBlade']={'xpMultiplierLongBlade',nil,nil},
    ['MultiplierConfig.SmallBlade']={'xpMultiplierSmallBlade',nil,nil},
    ['MultiplierConfig.Spear']={'xpMultiplierSpear',nil,nil},
    ['MultiplierConfig.Maintenance']={'xpMultiplierMaintenance',nil,nil},
    ['MultiplierConfig.Woodwork']={'xpMultiplierWoodwork',nil,nil},
    ['MultiplierConfig.Cooking']={'xpMultiplierCooking',nil,nil},
    ['MultiplierConfig.Farming']={'xpMultiplierFarming',nil,nil},
    ['MultiplierConfig.Doctor']={'xpMultiplierDoctor',nil,nil},
    ['MultiplierConfig.Electricity']={'xpMultiplierElectricity',nil,nil},
    ['MultiplierConfig.MetalWelding']={'xpMultiplierMetalWelding',nil,nil},
    ['MultiplierConfig.Mechanics']={'xpMultiplierMechanics',nil,nil},
    ['MultiplierConfig.Tailoring']={'xpMultiplierTailoring',nil,nil},
    ['MultiplierConfig.Aiming']={'xpMultiplierAiming',nil,nil},
    ['MultiplierConfig.Reloading']={'xpMultiplierReloading',nil,nil},
    ['MultiplierConfig.Fishing']={'xpMultiplierFishing',nil,nil},
    ['MultiplierConfig.Trapping']={'xpMultiplierTrapping',nil,nil},
    ['MultiplierConfig.PlantScavenging']={'xpMultiplierPlantScavenging',nil,nil},
    ['MultiplierConfig.FlintKnapping']={'xpMultiplierFlintKnapping',nil,nil},
    ['MultiplierConfig.Masonry']={'xpMultiplierMasonry',nil,nil},
    ['MultiplierConfig.Pottery']={'xpMultiplierPottery',nil,nil},
    ['MultiplierConfig.Carving']={'xpMultiplierCarving',nil,nil},
    ['MultiplierConfig.Husbandry']={'xpMultiplierHusbandry',nil,nil},
    ['MultiplierConfig.Tracking']={'xpMultiplierTracking',nil,nil},
    ['MultiplierConfig.Blacksmith']={'xpMultiplierBlacksmith',nil,nil},
    ['MultiplierConfig.Butchering']={'xpMultiplierButchering',nil,nil},
    ['MultiplierConfig.Glassmaking']={'xpMultiplierGlassmaking',nil,nil},
    ['ZombieConfig.PopulationStartMultiplier']={'populationStartMultiplier',nil,nil},
    ['ZombieConfig.PopulationPeakMultiplier']={'populationPeakMultiplier',nil,nil},
    ['ZombieConfig.PopulationPeakDay']={'populationPeakDay',nil,nil},
    ['ZombieConfig.RespawnHours']={'respawnHours',nil,nil},
    ['ZombieConfig.RespawnUnseenHours']={'respawnUnseenHours',nil,nil},
    ['ZombieConfig.RespawnMultiplier']={'respawnMultiplier',nil,nil},
    ['ZombieConfig.RedistributeHours']={'redistributeHours',nil,nil},
    ['ZombieConfig.FollowSoundDistance']={'followSoundDistance',nil,nil},
    ['ZombieConfig.RallyGroupSize']={'rallyGroupSize',nil,nil},
    ['ZombieConfig.RallyGroupSizeVariance']={'rallyGroupSizeVariance',nil,nil},
    ['ZombieConfig.RallyTravelDistance']={'rallyTravelDistance',nil,nil},
    ['ZombieConfig.RallyGroupSeparation']={'rallyGroupSeparation',nil,nil},
    ['ZombieConfig.RallyGroupRadius']={'rallyGroupRadius',nil,nil},
    ['ZombieConfig.ZombiesCountBeforeDelete']={'zombiesCountBeforeDeletion',nil,nil},
    ['ZombieLore.Speed']={'speed','ZSpeed',nil},
    ['ZombieLore.SprinterPercentage']={'sprinterPercentage','ZSprinterPercentage',nil},
    ['ZombieLore.Strength']={'strength','ZStrength',nil},
    ['ZombieLore.Toughness']={'toughness','ZToughness',nil},
    ['ZombieLore.Transmission']={'transmission','ZTransmission',nil},
    ['ZombieLore.Mortality']={'mortality','ZInfectionMortality',nil},
    ['ZombieLore.Reanimate']={'reanimate','ZReanimateTime',nil},
    ['ZombieLore.Cognition']={'cognition','ZCognition',nil},
    ['ZombieLore.DoorOpeningPercentage']={'doorOpeningPercentage','ZDoorOpeningPercentage',nil},
    ['ZombieLore.CrawlUnderVehicle']={'crawlUnderVehicle','ZCrawlUnderVehicle',nil},
    ['ZombieLore.Memory']={'memory','ZMemory',nil},
    ['ZombieLore.Sight']={'sight','ZSight',nil},
    ['ZombieLore.Hearing']={'hearing','ZHearing',nil},
    ['ZombieLore.SpottedLogic']={'spottedLogic',nil,nil},
    ['ZombieLore.ThumpNoChasing']={'thumpNoChasing',nil,nil},
    ['ZombieLore.ThumpOnConstruction']={'thumpOnConstruction',nil,nil},
    ['ZombieLore.ActiveOnly']={'activeOnly','ActiveOnly',nil},
    ['ZombieLore.TriggerHouseAlarm']={'triggerHouseAlarm',nil,nil},
    ['ZombieLore.ZombiesDragDown']={'zombiesDragDown',nil,nil},
    ['ZombieLore.ZombiesCrawlersDragDown']={'zombiesCrawlersDragDown',nil,nil},
    ['ZombieLore.ZombiesFenceLunge']={'zombiesFenceLunge',nil,nil},
    ['ZombieLore.ZombiesArmorFactor']={'zombiesArmorFactor',nil,nil},
    ['ZombieLore.ZombiesMaxDefense']={'zombiesMaxDefense',nil,nil},
    ['ZombieLore.ChanceOfAttachedWeapon']={'chanceOfAttachedWeapon',nil,nil},
    ['ZombieLore.ZombiesFallDamage']={'zombiesFallDamage',nil,nil},
    ['ZombieLore.DisableFakeDead']={'disableFakeDead',nil,nil},
    ['ZombieLore.PlayerSpawnZombieRemoval']={'playerSpawnZombieRemoval','ZSpawnRemoval',nil},
    ['ZombieLore.FenceThumpersRequired']={'fenceThumpersRequired',nil,nil},
    ['ZombieLore.FenceDamageMultiplier']={'fenceDamageMultiplier',nil,nil},
}
local function parseName(d)
    d[8],d[9]=d[1]:match('^([^.]+)%.([^.]+)$')
    if not d[9] then d[9]=d[1] end
end
function entry:fromTable(t)
    local key=self:getTableName()
    if key then t=rawget(t,key) end
    if type(t)=='table' then
        local v=rawget(t,self:getShortName())
        if v~=nil then self:setValueFromObject(v) end
    end
end
function entry:isCustom() return values[self].custom==true end
function entry:setCustom() if values[self].owned then values[self].custom=true end end
for _,prop in ipairs({'Translation','ValueTranslation','PageName'}) do
    entry['set'..prop]=function(self,v)
        local d=values[self]
        if d.owned then d[prop]=v end
        return self
    end
end
function entry:getPageName() return values[self].PageName end
local function translate(key,...)
    return getText and getText(key,...) or key
end
local function optional(key)
    if getTextOrNull then return getTextOrNull(key) end
    if getText then
        local t=getText(key)
        if t~=key then return t end
    end
end
local function label(self) return 'Sandbox_'..(values[self].Translation or self:getShortName()) end
function entry:getTranslatedName() return translate(label(self)) end
function entry:getValueTranslation()
    local d=values[self]
    return d.ValueTranslation or d.Translation or d[9]
end
local function enumKey(self,i)
    assert(i>=1 and i<=self:getNumValues() and i%1==0,'invalid enum index')
    return 'Sandbox_'..self:getValueTranslation()..'_option'..i
end
function entry:getValueTranslationByIndex(i)
    if values[self].serverOption then
        assert(i%1==0 and i>=1 and i<=self:getNumValues(),'invalid enum index')
        return optional('UI_ServerOption_AntiCheat_option'..i)
    end
    return translate(enumKey(self,i))
end
function entry:getValueTranslationByIndexOrNull(i) return optional(enumKey(self,i)) end
local configTooltip=entry.getTooltip
function entry:getTooltip()
    local d=values[self]
    if d.serverOption then
        local tip=optional('UI_ServerOption_'..d[1]..'_tooltip')
        if d[2]=='integer' or d[2]=='double' then
            local function format(v)
                if d[2]=='double' then return string.format('%.02f',v) end
                return v
            end
            local extra=translate('Sandbox_MinMaxDefault',format(d[5]),format(d[6]),format(d[7]))
            if not tip then return extra end
            if extra then return tip..'\\n'..extra end
        end
        return tip
    end
    if not d.sandbox then return configTooltip(self) end
    local numeric=d[2]=='integer' or d[2]=='double'
    local help=optional(label(self)..(numeric and d[8]=='ZombieConfig' and '_help' or '_tooltip'))
    local extra
    if numeric then
        local function display(n) if d[2]=='double' then return string.format('%.02f',n) end return n end
        extra=translate('Sandbox_MinMaxDefault',display(d[5]),display(d[6]),display(d[7]))
    elseif d[2]=='enum' then
        local value=self:getValueTranslationByIndexOrNull(d[7])
        if value then extra=translate('Sandbox_Default',value) end
    end
    if help and extra then return help..'\\n'..extra end
    return help or extra
end
local groupFields={ZombieConfig='zombieConfig',Map='map',Basement='basement',ZombieLore='lore',MultiplierConfig='multipliersConfig'}
local function registry(rows,isSandbox,detached)
    local all,byName={},{}
    local instance={}
    local function append(option,d)
        parseName(d)
        d.sandbox=isSandbox
        d.serverOption=not isSandbox
        local names=isSandbox and fieldNames[d[1]]
        if names then
            local target=instance
            if d[8] and groupFields[d[8]] then
                local group=groupFields[d[8]]
                instance[group]=instance[group] or {}
                target=instance[group]
            end
            target[names[1]]=option
            d.Translation,d.ValueTranslation=names[2],names[3]
        end
        all[#all+1],byName[d[1]]=option,option
    end
    for i,row in ipairs(rows) do
        local option=setmeta({},entryMT)
        if detached then
            local d={}
            for k=1,7 do d[k]=row[k] end
            d.maxLength=row.maxLength
            if d[2]=='text' then d[2],d.displayType='string','text' end
            d.owned=true
            values[option]=d
            option:resetToDefault()
        else values[option]=row end
        append(option,values[option])
    end
    if detached then
        function instance:addOption(option)
            local d=assert(values[option])
            assert(d.owned and not d.sandbox and not byName[d[1]],'duplicate or bound option')
            append(option,d)
            return self
        end
        function instance:addCustomOption(option,custom)
            if byName[option:getName()]~=option then self:addOption(option) end
            option:setCustom()
            if custom.page then option:setPageName(custom.page) end
            if custom.translation then option:setTranslation(custom.translation) end
        end
        function instance:removeCustomOptions()
            for i=#all,1,-1 do
                local x=all[i]
                if x:isCustom() then
                    byName[x:getName()]=nil
                    table.remove(all,i)
                end
            end
        end
    end
    function instance:getNumOptions() return #all end
    function instance:getOptionByIndex(i) return all[i+1] end
    function instance:getOptionByName(key) return byName[key] end
    function instance:getOptions()
        local copy={}
        for i,x in ipairs(all) do copy[i]=x end
        return setmeta(copy,listMT)
    end
    return instance,byName
end
local server,public=registry(current)
local function value(t,key,kind)
    local x=t[key]
    if x and (not kind or x:getType()==kind) then return x:getValue() end
    return nil
end
function server:getPublicOptions()
    local names={}
    for i,opt in ipairs(current) do names[i]=opt[1] end
    sort(names)
    return setmeta(names,listMT)
end
function server:getOption(key)
    if public[key] then return public[key]:getValueAsString() end
    return nil
end
function server:getBoolean(key) return value(public,key,'boolean') end
function server:getInteger(key) return value(public,key,'integer') end
function server:getDouble(key) return value(public,key,'double') end
function server:getFloat(key)
    local n=value(public,key,'double')
    if n then return single(n) end
end
function server:getMaxPlayers() return maxPlayers end
local function makeSandbox(detached)
local sandbox,world=registry(rules,true,detached)
sandbox.isUnstableScriptNameSpam=native.unstable
sandbox.sendToServer=native.sendSandbox
local function get(key) return value(world,key) end
local function dayLength(n)
    return ({15,30,60,90})[n] or (n-3)*60
end
function sandbox:getDayLengthMinutes() return dayLength(get('DayLength')) end
function sandbox:getDayLengthMinutesDefault() return dayLength(world.DayLength:getDefaultValue()) end
function sandbox:getFirstYear() return 1993 end
function sandbox:getTemperatureModifier() return get('Temperature') end
function sandbox:getRainModifier() return get('Rain') end
function sandbox:getWaterShutModifier() return get('WaterShutModifier') end
function sandbox:getElecShutModifier() return get('ElecShutModifier') end
function sandbox:getErosionSpeed() return get('ErosionSpeed') end
function sandbox:getTimeSinceApo() return get('TimeSinceApo') end
function sandbox:getAllClothesUnlocked() return get('AllClothesUnlocked') end
function sandbox:getStatsDecreaseMultiplier()
    return ({2,1.6,1,0.8,0.65})[get('StatsDecrease')] or 1
end
function sandbox:getEnduranceRegenMultiplier()
    return ({1.8,1.3,1,0.7,0.4})[get('EndRegen')] or 1
end
function sandbox:getCompostHours()
    return ({168,336,504,672,1008,1344,1680,2016})[get('CompostTime')] or 336
end
local function ramp(key,square)
    local limit=get(key)
    if limit<=0 then return 0 end
    local days=get('DaysUntil'..key)
    if days<=0 then return limit end
    local age=math.floor(getGameTime():getWorldAgeDaysSinceBegin())
    local n=math.floor(limit*math.min(days,math.max(1,age))/days)
    if square and not ItemPickerJava.getSquareRegion(square) then
        n=n*math.floor(get('RuralLooted'))
    end
    if key=='MaximumDiminishedLoot' then return math.min(100,math.max(0,n)) end
    if square and ItemPickerJava.getSquareZombiesType(square)=='Rich' then n=math.floor(n*1.5) end
    return math.max(1,n)
end
function sandbox:getCurrentRatIndex() return ramp('MaximumRatIndex') end
function sandbox:getCurrentLootedChance(square) return ramp('MaximumLooted',square) end
function sandbox:getCurrentDiminishedLootPercentage(square) return ramp('MaximumDiminishedLoot',square) end
function sandbox:getCurrentLootMultiplier(square)
    return single(1-single(self:getCurrentDiminishedLootPercentage(square)/100))
end
function sandbox:lootItemRemovalListContains(name)
    return world.LootItemRemovalList:getSplitCSVList():contains(name)
end
function sandbox:worldItemRemovalListContains(name)
    return world.WorldItemRemovalList:getSplitCSVList():contains(name)
end
local function shutoff(v,lo)
    local last=({0,30,60,180,360,1800})[v]
    if last then return ZombRand(lo,last) end
    if v==7 then return ZombRand(60,180) end
    if v==8 then return ZombRand(180,360) end
    return v==9 and 2147483647 or -1
end
function sandbox:randomElectricityShut(v) return shutoff(v,14) end
function sandbox:randomWaterShut(v) return shutoff(v,0) end
function sandbox:randomAlarmDecay(v) return v>=2 and v<=6 and shutoff(v,0) or 0 end
function sandbox:set(name,v)
    assert(name~=nil and v~=nil and world[name],'invalid sandbox option')
    world[name]:setValueFromObject(v)
end
function sandbox:resetToDefault()
    for _,opt in ipairs(self:getOptions()) do opt:resetToDefault() end
end
function sandbox:setDefaultsToCurrentValues()
    for _,opt in ipairs(self:getOptions()) do opt:setDefaultToCurrentValue() end
end
function sandbox:copyValuesFrom(other)
    assert(other)
    for _,opt in ipairs(self:getOptions()) do
        local src=other:getOptionByName(opt:getName())
        if src then opt:setValueFromObject(src:getValueAsObject()) end
    end
end
function sandbox:toLua()
    for _,opt in ipairs(self:getOptions()) do opt:toTable(SandboxVars) end
end
function sandbox:initSandboxVars()
    for _,opt in ipairs(self:getOptions()) do
        opt:fromTable(SandboxVars)
        opt:toTable(SandboxVars)
    end
end
function sandbox:updateFromLua()
    for _,opt in ipairs(self:getOptions()) do opt:fromTable(SandboxVars) end
end
local preset=''
function sandbox:newCopy()
    local result=SandboxOptions.new()
    for _,opt in ipairs(self:getOptions()) do
        if not result:getOptionByName(opt:getName()) then
            local copy=opt:makeCopy()
            values[copy].sandbox=nil
            result:addOption(copy)
        end
    end
    result:copyValuesFrom(self)
    return result
end
function sandbox:save(output)
    output:put(83) output:put(65) output:put(78) output:put(68)
    output:putInt(251) output:putInt(6) output:putInt(self:getNumOptions())
    for _,opt in ipairs(self:getOptions()) do
        GameWindow.WriteString(output,opt:getName())
        GameWindow.WriteString(output,opt:getValueAsString())
    end
    GameWindow.WriteString(output,preset)
end
if detached then
    local lootKeys={FoodLoot=true,CannedFoodLoot=true,LiteratureLoot=true,SurvivalGearsLoot=true,
        MedicalLoot=true,MechanicsLoot=true,OtherLoot=true}
    -- Through sandbox version 6 the stored option names survive
    -- migration. Only old preset keys are rewritten on import.
    local function upgradeName(name,version) return name end
    local function upgrade(name,v,version)
        local n=tonumber(v)
        if not n then return v end
        n=math.modf(n)
        if version<3 and name=='DayLength' then
            if n==8 then return '14' elseif n==9 then return '26' end
        end
        if version<4 and name=='CarSpawnRate' and n>1 then return tostring(n+1) end
        if version<5 and n>0 then
            if lootKeys[name] then return tostring(n+2) end
            if name=='RecentlySurvivorVehicles' then return tostring(n+1) end
        end
        return v
    end
    function sandbox:upgradeLuaTable(prefix,raw,version)
        local result={}
        for k,v in pairs(raw) do
            assert(type(k)=='string')
            if type(v)=='table' then
                result[k]=self:upgradeLuaTable(prefix..k..'.',v,version)
            else result[k]=upgrade(prefix..k,tostring(v),version) end
        end
        return result
    end
    function sandbox:readTextFile(key,isPreset)
        local cfg=ConfigFile.new()
        if not cfg:read(key) then return false end
        local version,entries=cfg:getVersion(),cfg:getOptions()
        for i=0,entries:size()-1 do
            local opt=entries:get(i)
            local name,s=opt:getName(),opt:getValueAsString()
            if isPreset and version==1 then
                if world['ZombieLore.'..name] then name='ZombieLore.'..name
                elseif name=='WaterShutModifier' then name='WaterShut'
                elseif name=='ElecShutModifier' then name='ElecShut' end
            end
            name=upgradeName(name,version)
            if world[name] then world[name]:parse(upgrade(name,s,version)) end
        end
        return true
    end
    function sandbox:writeTextFile(name,version)
        return ConfigFile.new():write(name,version,self:getOptions())
    end
    function sandbox:savePresetFile(name)
        return SandboxOptions.isValidPresetName(name) and self:writeTextFile(name..'.cfg',6)
    end
    function sandbox:loadPresetFile(name)
        return SandboxOptions.isValidPresetName(name) and self:readTextFile(name..'.cfg',true)
    end
    function sandbox:load(input)
        local b=input:asReadOnlyBuffer()
        assert(b:get()==83 and b:get()==65 and b:get()==78 and b:get()==68,'expected SAND')
        local build,version,count=b:getInt(),b:getInt(),b:getInt()
        assert(build>0 and build<=251 and version>=0 and version<=6)
        assert(count>=0 and count*4+2<=b:remaining(),'invalid sandbox size')
        local pending={}
        for i=1,count do
            local k,s=b:getUTF(),b:getUTF()
            k=upgradeName(k,version)
            if world[k] then pending[#pending+1]={world[k],upgrade(k,s,version)} end
        end
        local selected=b:getUTF()
        for _,row in ipairs(pending) do row[1]:parse(row[2]) end
        preset=selected
        input:mark()
        input:position(b:position())
    end
    for name,handler in pairs({Boolean=BooleanConfigOption,Double=DoubleConfigOption,
                               Enum=EnumConfigOption,Integer=IntegerConfigOption,String=StringConfigOption}) do
        sandbox['new'..name..'Option']=function(self,key,...)
            local opt=handler.new(key,...)
            self:addOption(opt)
            return opt
        end
    end
    local numericEnum=sandbox.newEnumOption
    function sandbox:newEnumOption(name,kind,initial)
        if type(kind)=='number' then return numericEnum(self,name,kind,initial) end
        local entries=(kind.getEnumConstants or kind.values)()
        local count=entries.size and entries:size() or #entries
        local ordered={}
        for i=1,count do ordered[i]=entries.get and entries:get(i-1) or entries[i] end
        local start=initial:ordinal()+1
        assert(ordered[start]==initial,'wrong default enum class')
        local opt=numericEnum(self,name,count,start)
        function opt:getEnumValue() return ordered[self:getValue()] or initial end
        return opt
    end
    function sandbox:newCustomOption(o)
        local fn=assert(self['new'..o.kind..'Option'])
        local option
        if o.kind=='Integer' or o.kind=='Double' then option=fn(self,o.id,o.min,o.max,o.defaultValue)
        elseif o.kind=='Enum' then
            option=fn(self,o.id,o.numValues,o.defaultValue)
            option:setValueTranslation(o.valueTranslation)
        else option=fn(self,o.id,o.defaultValue) end
        self:addCustomOption(option,o)
    end
end
return sandbox
end
local sandbox=makeSandbox(false)
function getServerOptions() return server end
function getSandboxOptions() return sandbox end
ServerOptions={instance=server,getInstance=getServerOptions}
for _,kind in ipairs({'Boolean','Double','Integer','Enum','String','Text'}) do
    local class=kind..'ServerOption'
    local ctor=_G[(kind=='Text' and 'String' or kind)..'ConfigOption'].new
    local text=kind=='Text'
    local function create(owner,name,...)
        local option=ctor(name,...)
        if text then values[option].displayType='text' end
        owner:addOption(option)
        return option
    end
    ServerOptions[class]={new=create}
    _G[class]=ServerOptions[class]
end
-- New server option objects are local to the operator's VM. The host
-- registry is read-only and is never registered with this document store.
local hints
local commands={{'changepwd','ChangePwd'},{'help','Help'},{'safehouse','SafeHouse'},
    {'roll','Roll'},{'card','Card'}}
function ServerOptions.initClientCommandsHelp()
    hints={}
    for i,pair in ipairs(commands) do
        local key='UI_ServerOptionDesc_'..pair[2]
        hints[i]=getText and getText(key) or key
    end
end
function ServerOptions.getClientCommandList(markup)
    if not hints then ServerOptions.initClientCommandsHelp() end
    local sep=markup and ' <LINE> ' or '\n'
    local lines=ArrayList.new()
    lines:add('List of commands : '..sep)
    for i,pair in ipairs(commands) do
        lines:add('* '..pair[1]..' : '..hints[i]..(i<#commands and sep or ''))
    end
    return lines
end
local function configKey(name)
    assert(type(name)=='string' and name~='' and not name:find('..',1,true)
        and not name:find('[/\\%c]'),'invalid logical configuration name')
    return 'Server/'..name..'.ini'
end
function ServerOptions.tryInitSpawnRegionsFile(document,reset)
    configKey(document)
    local registry=ServerSettingsManager.instance
    local source=SpawnRegions.new()
    local key=registry:getNameInSettingsFolder(document..'_spawnregions.lua')
    if reset or not source:loadRegionsFile(key) then
        local defaults=ArrayList.new()
        for _,town in ipairs({'Muldraugh','West Point','Rosewood','Riverside'}) do
            local name=town..', KY'
            defaults:add({name=name,file='media/maps/'..name..'/spawnpoints.lua'})
        end
        source:saveRegionsFile(key,defaults)
    end
    key=registry:getNameInSettingsFolder(document..'_spawnpoints.lua')
    if not source:loadPointsFile(key) then
        source:savePointsTable(key,{unemployed={{worldX=40,worldY=22,posX=67,posY=201}}})
    end
end
function ServerOptions.new(label)
    local options,byName=registry(current,false,true)
    local document=label or 'servertest'
    function options:getPublicOptions()
        local names={}
        for name in pairs(byName) do names[#names+1]=name end
        sort(names)
        return setmeta(names,listMT)
    end
    function options:getOption(name)
        local entry=byName[name]
        if entry then return entry:getValueAsString() end
    end
    function options:getBoolean(name) return value(byName,name,'boolean') end
    function options:getInteger(name) return value(byName,name,'integer') end
    function options:getDouble(name) return value(byName,name,'double') end
    function options:getFloat(name)
        local v=self:getDouble(name)
        if v then return single(v) end
    end
    function options:getMaxPlayers() return math.min(254,self:getInteger('MaxPlayers') or maxPlayers) end
    function options:initOptions()
        ServerOptions.initClientCommandsHelp()
        for i=0,self:getNumOptions()-1 do self:getOptionByIndex(i):resetToDefault() end
    end
    function options:putOption(name,v)
        local opt=byName[name]
        if opt then opt:asConfigOption():parse(v) end
    end
    function options:saveServerTextFile(name)
        return ConfigFile.new():write(configKey(name),0,self:getOptions())
    end
    function options:loadServerTextFile(name)
        local file=ConfigFile.new()
        if not file:read(configKey(name)) then return false end
        local entries=file:getOptions()
        for i=0,entries:size()-1 do
            local e=entries:get(i)
            self:putOption(e:getName(),e:getValueAsString())
        end
        return true
    end
    function options:init()
        self:initOptions()
        self:loadServerTextFile(document)
        self:saveServerTextFile(document)
        ServerOptions.tryInitSpawnRegionsFile(document,false)
    end
    function options:resetRegionFile()
        ServerOptions.tryInitSpawnRegionsFile(document,true)
    end
    function options:putSaveOption(name,v)
        self:putOption(name,v)
        self:saveServerTextFile(document)
    end
    function options:changeOption(name,v)
        if not byName[name] then return 'Option '..name.." doesn't exist." end
        self:putOption(name,v)
        if not self:saveServerTextFile(document) then return 'An error as occured.' end
        if self==getServerOptions() and (name=='PVP' or name=='SafetySystem') and SafetySystemManager then
            SafetySystemManager.updateOptions()
        end
        return 'Option : '..name..' is now : '..self:getOption(name)
    end
    return options
end
SandboxOptions={instance=sandbox,getInstance=getSandboxOptions}
function SandboxOptions.new() return makeSandbox(true) end
SandboxOptions.StrongEnumSandboxOption={new=function(owner,name,kind,initial)
    return owner:newEnumOption(name,kind,initial)
end}
StrongEnumSandboxOption=SandboxOptions.StrongEnumSandboxOption
function SandboxOptions.isValidPresetName(name)
    return type(name)=='string' and #name>0 and not name:find('[/\\:;"%.]')
end
for _,n in ipairs({'Boolean','Enum','Double','Integer','String'}) do
    local cls={new=function(owner,...) return owner['new'..n..'Option'](owner,...) end}
    SandboxOptions[n..'SandboxOption']=cls
    _G[n..'SandboxOption']=cls
end
SandboxVars={}
sandbox:toLua()
"#;

// Script callers supply the option text. Presets have VM-local names and
// cannot open host files or replace the bound server configuration.
const PRESETS: &str = r#"
local api=...
local parser=ScriptParser
local function trim(s) return s and s:match('^%s*(.-)%s*$') end
local function read(block,key)
    local row=block:getValue(key)
    if row then return trim(row:getValue()) end
end
local function optional(block,key)
    local s=read(block,key)
    if s and #s>0 then return s end
end
local base={}
CustomSandboxOption=base
function base.new(id)
    return setmetatable({id=id},{__index=base,__metatable=false})
end
for _,name in ipairs({'Double','Float','Int'}) do
    local parse=PZMath['tryParse'..name]
    base['getValue'..name]=function(block,key,missing)
        local text=read(block,key)
        if not text then return missing end
        return parse(text,missing)
    end
end
function base:parseCommon(block)
    self.page,self.translation=optional(block,'page'),optional(block,'translation')
    return true
end
local kinds={}
for _,kind in ipairs({'Enum','Integer','Double','Boolean','String'}) do
    local option={}
    function option.new(id,a,b,c)
        local spec=base.new(id)
        spec.kind=kind
        if kind=='Double' or kind=='Integer' then
            spec.min,spec.max,spec.defaultValue=a,b,c
        elseif kind=='Enum' then spec.numValues,spec.defaultValue=a,b
        else spec.defaultValue=a end
        return spec
    end
    function option.parse(block)
        local raw=read(block,'default')
        if not raw then return end
        local result
        if kind=='Boolean' then result=option.new(block.id,raw:lower()=='true')
        elseif kind=='String' then result=option.new(block.id,raw)
        elseif kind=='Enum' then
            local size=base.getValueInt(block,'numValues',-1)
            local default=base.getValueInt(block,'default',-1)
            if size<=0 or default<=0 or default>size then return end
            result=option.new(block.id,size,default)
            result.valueTranslation=optional(block,'valueTranslation')
        else
            local number=kind=='Double' and base.getValueDouble or base.getValueInt
            local missing=kind=='Double' and 0/0 or -2147483648
            local lo,hi=number(block,'min',missing),number(block,'max',missing)
            local default=number(block,'default',missing)
            if not (lo<=default and default<=hi) or lo==missing or hi==missing or default==missing
                or lo==-math.huge or hi==math.huge then return end
            result=option.new(block.id,lo,hi,default)
        end
        if result:parseCommon(block) then return result end
    end
    _G['Custom'..kind..'SandboxOption']=option
    kinds[kind:lower()]=option
end
local options={}
local group={__index=options,__metatable=false}
CustomSandboxOptions={new=function() return setmetatable({rows={}},group) end}
CustomSandboxOptions.instance=CustomSandboxOptions.new()
function CustomSandboxOptions.Reset() CustomSandboxOptions.instance.rows={} end
function options:parseOption(block)
    if not block.id or not block.id:find('%S') or block.id:find('=',1,true) then return end
    local t=optional(block,'type')
    local ctor=t and kinds[t:lower()]
    if ctor then return ctor.parse(block) end
end
function options:parse(contents)
    local root=parser.parse(parser.stripComments(contents))
    assert(base.getValueInt(root,'VERSION',-1)==1,'unsupported sandbox declarations')
    local rows={}
    for i=0,root.children:size()-1 do
        local block=root.children:get(i)
        assert(block.type:lower()=='option','unknown sandbox declaration')
        local spec=self:parseOption(block)
        if spec then rows[#rows+1]=spec end
    end
    for _,spec in ipairs(rows) do self.rows[#self.rows+1]=spec end
end
function options:initInstance(dest)
    assert(dest~=getSandboxOptions() and dest.newCustomOption,'detached sandbox required')
    for _,spec in ipairs(self.rows) do
        if not dest:getOptionByName(spec.id) then dest:newCustomOption(spec) end
    end
end
local documents={}
local function documentKey(key)
    if type(key)=='string' and key:match('^Server\\[^\\/]+%.ini$') then
        return 'Server/'..key:sub(8)
    end
    return key
end
local create=SandboxOptions.new
function SandboxOptions.new()
    local dest=create()
    CustomSandboxOptions.instance:initInstance(dest)
    function dest:discardZombieDocument(key)
        if key:match('^Server[\\/][^\\/]+_zombies%.ini$') then documents[documentKey(key)]=nil end
    end
    local decode=dest.load
    function dest:saveCurrentGameBinFile()
        local out=api.itemBuffer()
        self:save(out)
        api.sandboxImage(out)
    end
    function dest:loadCurrentGameBinFile()
        local source=api.sandboxImage()
        if not source then return false end
        decode(self,source)
        self:toLua()
        return true
    end
    function dest:applySettings()
        -- Detached copies set the start parameters of their own clock.
        local time=self.time or GameTime.new()
        local function get(key) return self:getOptionByName(key):getValue() end
        time:setStartYear(self:getFirstYear()+get('StartYear')-1)
        time:setStartMonth(get('StartMonth')-1)
        time:setStartDay(get('StartDay')-1)
        time:setMinutesPerDay(self:getDayLengthMinutes())
        time:setStartTimeOfDay(({7,9,12,14,17,21,0,2,5})[get('StartTime')] or 9)
        self.time=time
    end
    function dest:load(input)
        if input then return decode(self,input) end
        local source=api.sandboxImage()
        if source then
            decode(self,source)
            self:applySettings()
            self:toLua()
        else
            self:resetToDefault()
            self:updateFromLua()
        end
    end
    return dest
end

local file={}
ConfigFile={}
function ConfigFile.new()
    return setmetatable({version=0,key='Version',tips=true,options=ArrayList.new(),errors={}},
        {__index=file,__metatable=false})
end
function file:getVersion() return self.version end
function file:getOptions() return self.options end
function file:setVersionString(key) self.key=key end
function file:setWriteTooltips(value) self.tips=value==true end
function file:fileError(key,line,message)
    self.errors[#self.errors+1]={key=key,line=line,message=message}
end
function file:readText(text,key)
    self.version,self.options,self.errors=0,ArrayList.new(),{}
    if type(text)~='string' then return false end
    local i=0
    for raw in (text:gsub('\r\n','\n'):gsub('\r','\n')..'\n'):gmatch('([^\n]*)\n') do
        i=i+1
        local line=trim(raw)
        if line~='' and line:sub(1,1)~='#' then
            local k,s=line:match('^([^=]+)=(.*)$')
            if k==self.key then
                local n=s:match('^[+-]?%d+$') and tonumber(s)
                if n and n>=-2147483648 and n<=2147483647 then self.version=n
                else self:fileError(key,i,'expected version number') end
            elseif k then self.options:add(StringConfigOption.new(k,s,-1))
            else self:fileError(key,i,line) end
        end
    end
    return true
end
function file:read(key) return self:readText(documents[documentKey(key)],key) end
function file:discardSettings(key)
    key=documentKey(key)
    if key:match('^Server/[^\\/]+%.ini$') then documents[key]=nil end
end
local function unquote(s) return (s:gsub('\\"','"')) end
function file:writeText(version,entries)
    local eol='\r\n'
    local separator=self.tips and eol..eol or eol
    local lines={}
    local function emit(s) lines[#lines+1]=s end
    if version~=0 then emit(self.key..'='..version..eol) end
    for i=0,entries:size()-1 do
        local entry=entries:get(i)
        if self.tips then
            local note=entry:getTooltip()
            if note then emit('# '..unquote(note:gsub('\\n',' ')):gsub('\n',eol..'# ')..eol) end
            if entry:getType()=='enum' and entry:getShortName() then
                for j=1,entry:getNumValues() do
                    local title=entry:getValueTranslationByIndexOrNull(j)
                    if title then emit('    -- '..j..' = '..unquote(title)..eol) end
                end
            end
        end
        local multi=entry:getType()=='array' and entry:isMultiLine()
        local n=multi and entry:size() or 1
        for j=0,n-1 do
            local value=multi and entry:getElement(j) or entry
            emit(entry:getName()..'='..value:getValueAsString())
            if j<n-1 or i<entries:size()-1 then emit(separator) end
        end
    end
    return table.concat(lines)
end
function file:write(key,version,entries)
    if type(key)~='string' or key=='' then return false end
    key=documentKey(key)
    documents[key]=self:writeText(version,entries)
    local name=key:match('^Server/([^\\/]+)%.ini$')
    if name and ServerSettingsManager and not name:match('_sandbox$') then
        ServerSettingsManager.instance:recordOptions(name)
    end
    return true
end
function getSandboxPresets()
    local names,list={},ArrayList.new()
    for name in pairs(documents) do
        if name:sub(-4)=='.cfg' then names[#names+1]=(name:gsub('%.cfg','')) end
    end
    table.sort(names)
    for _,name in ipairs(names) do list:add(name) end
    return list
end
"#;
pub(super) fn install_presets(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(PRESETS).set_mode(ChunkMode::Text).call::<()>(api)
}

const SANDBOX: &[(&str,&str,&str,&str,&str)] = &[
    ("Zombies","enum","4","1","6"),
    ("Distribution","enum","1","1","2"),
    ("ZombieVoronoiNoise","boolean","true","",""),
    ("ZombieRespawn","enum","2","1","4"),
    ("ZombieMigrate","boolean","true","",""),
    ("DayLength","enum","4","1","27"),
    ("StartYear","enum","1","1","100"),
    ("StartMonth","enum","7","1","12"),
    ("StartDay","enum","23","1","31"),
    ("StartTime","enum","2","1","9"),
    ("DayNightCycle","enum","1","1","3"),
    ("ClimateCycle","enum","1","1","6"),
    ("FogCycle","enum","1","1","3"),
    ("WaterShut","enum","2","1","9"),
    ("ElecShut","enum","2","1","9"),
    ("AlarmDecay","enum","2","1","6"),
    ("WaterShutModifier","integer","14","-1","2147483647"),
    ("ElecShutModifier","integer","14","-1","2147483647"),
    ("AlarmDecayModifier","integer","14","-1","2147483647"),
    ("FoodLootNew","double","0.6","0.0","4.0"),
    ("LiteratureLootNew","double","0.6","0.0","4.0"),
    ("SkillBookLoot","double","0.6","0.0","4.0"),
    ("RecipeResourceLoot","double","0.6","0.0","4.0"),
    ("MedicalLootNew","double","0.6","0.0","4.0"),
    ("SurvivalGearsLootNew","double","0.6","0.0","4.0"),
    ("CannedFoodLootNew","double","0.6","0.0","4.0"),
    ("WeaponLootNew","double","0.6","0.0","4.0"),
    ("RangedWeaponLootNew","double","0.6","0.0","4.0"),
    ("AmmoLootNew","double","0.6","0.0","4.0"),
    ("MechanicsLootNew","double","0.6","0.0","4.0"),
    ("OtherLootNew","double","0.6","0.0","4.0"),
    ("ClothingLootNew","double","0.6","0.0","4.0"),
    ("ContainerLootNew","double","0.6","0.0","4.0"),
    ("KeyLootNew","double","0.6","0.0","4.0"),
    ("MediaLootNew","double","0.6","0.0","4.0"),
    ("MementoLootNew","double","0.6","0.0","4.0"),
    ("CookwareLootNew","double","0.6","0.0","4.0"),
    ("MaterialLootNew","double","0.6","0.0","4.0"),
    ("FarmingLootNew","double","0.6","0.0","4.0"),
    ("ToolLootNew","double","0.6","0.0","4.0"),
    ("RollsMultiplier","double","1.0","0.1","100.0"),
    ("LootItemRemovalList","string","","",""),
    ("RemoveStoryLoot","boolean","false","",""),
    ("RemoveZombieLoot","boolean","false","",""),
    ("ZombiePopLootEffect","integer","10","0","20"),
    ("InsaneLootFactor","double","0.05","0.0","0.2"),
    ("ExtremeLootFactor","double","0.2","0.05","0.6"),
    ("RareLootFactor","double","0.6","0.2","1.0"),
    ("NormalLootFactor","double","1.0","0.6","2.0"),
    ("CommonLootFactor","double","2.0","1.0","3.0"),
    ("AbundantLootFactor","double","3.0","2.0","4.0"),
    ("Temperature","enum","3","1","5"),
    ("Rain","enum","3","1","5"),
    ("ErosionSpeed","enum","3","1","5"),
    ("ErosionDays","integer","0","-1","36500"),
    ("Farming","enum","3","1","5"),
    ("CompostTime","enum","2","1","8"),
    ("StatsDecrease","enum","3","1","5"),
    ("NatureAbundance","enum","3","1","5"),
    ("Alarm","enum","4","1","6"),
    ("LockedHouses","enum","4","1","6"),
    ("StarterKit","boolean","false","",""),
    ("Nutrition","boolean","false","",""),
    ("FoodRotSpeed","enum","3","1","5"),
    ("FridgeFactor","enum","3","1","6"),
    ("SeenHoursPreventLootRespawn","integer","0","0","2147483647"),
    ("HoursForLootRespawn","integer","0","0","2147483647"),
    ("MaxItemsForLootRespawn","integer","5","0","2147483647"),
    ("ConstructionPreventsLootRespawn","boolean","true","",""),
    ("WorldItemRemovalList","string","Base.Hat,Base.Glasses,Base.Dung_Turkey,Base.Dung_Chicken,Base.Dung_Cow,Base.Dung_Deer,Base.Dung_Mouse,Base.Dung_Pig,Base.Dung_Rabbit,Base.Dung_Rat,Base.Dung_Sheep","",""),
    ("HoursForWorldItemRemoval","double","24.0","0.0","2.147483647E9"),
    ("ItemRemovalListBlacklistToggle","boolean","false","",""),
    ("TimeSinceApo","enum","1","1","13"),
    ("PlantResilience","enum","3","1","5"),
    ("PlantAbundance","enum","3","1","5"),
    ("EndRegen","enum","3","1","5"),
    ("Helicopter","enum","2","1","4"),
    ("MetaEvent","enum","2","1","3"),
    ("SleepingEvent","enum","1","1","3"),
    ("GeneratorFuelConsumption","double","0.1","0.0","100.0"),
    ("GeneratorSpawning","enum","5","1","7"),
    ("AnnotatedMapChance","enum","4","1","6"),
    ("CharacterFreePoints","integer","0","-100","100"),
    ("ConstructionBonusPoints","enum","3","1","5"),
    ("NightDarkness","enum","3","1","4"),
    ("NightLength","enum","3","1","5"),
    ("BoneFracture","boolean","true","",""),
    ("HoursForCorpseRemoval","double","-1.0","-1.0","2.147483647E9"),
    ("DecayingCorpseHealthImpact","enum","3","1","5"),
    ("ZombieHealthImpact","boolean","false","",""),
    ("BloodLevel","enum","3","1","5"),
    ("ClothingDegradation","enum","3","1","4"),
    ("FireSpread","boolean","true","",""),
    ("DaysForRottenFoodRemoval","integer","-1","-1","2147483647"),
    ("AllowExteriorGenerator","boolean","true","",""),
    ("MaxFogIntensity","enum","1","1","4"),
    ("MaxRainFxIntensity","enum","1","1","3"),
    ("EnableSnowOnGround","boolean","true","",""),
    ("AttackBlockMovements","boolean","true","",""),
    ("SurvivorHouseChance","enum","3","1","7"),
    ("VehicleStoryChance","enum","3","1","7"),
    ("ZoneStoryChance","enum","3","1","7"),
    ("AllClothesUnlocked","boolean","false","",""),
    ("EnableTaintedWaterText","boolean","true","",""),
    ("EnableVehicles","boolean","true","",""),
    ("CarSpawnRate","enum","4","1","5"),
    ("ZombieAttractionMultiplier","double","1.0","0.0","100.0"),
    ("VehicleEasyUse","boolean","false","",""),
    ("InitialGas","enum","3","1","6"),
    ("FuelStationGasInfinite","boolean","false","",""),
    ("FuelStationGasMin","double","0.0","0.0","1.0"),
    ("FuelStationGasMax","double","0.7","0.0","1.0"),
    ("FuelStationGasEmptyChance","integer","20","0","100"),
    ("LockedCar","enum","4","1","6"),
    ("CarGasConsumption","double","1.0","0.0","100.0"),
    ("CarGeneralCondition","enum","3","1","5"),
    ("CarDamageOnImpact","enum","3","1","5"),
    ("TrafficJam","boolean","true","",""),
    ("CarAlarm","enum","4","1","6"),
    ("PlayerDamageFromCrash","boolean","true","",""),
    ("SirenShutoffHours","double","0.0","0.0","168.0"),
    ("ChanceHasGas","enum","2","1","3"),
    ("RecentlySurvivorVehicles","enum","3","1","4"),
    ("MultiHitZombies","boolean","false","",""),
    ("RearVulnerability","enum","3","1","3"),
    ("SirenEffectsZombies","boolean","true","",""),
    ("AnimalStatsModifier","enum","4","1","6"),
    ("AnimalMetaStatsModifier","enum","4","1","6"),
    ("AnimalPregnancyTime","enum","2","1","6"),
    ("AnimalAgeModifier","enum","3","1","6"),
    ("AnimalMilkIncModifier","enum","3","1","6"),
    ("AnimalWoolIncModifier","enum","3","1","6"),
    ("AnimalRanchChance","enum","7","1","7"),
    ("AnimalGrassRegrowTime","integer","240","1","9999"),
    ("AnimalMetaPredator","boolean","false","",""),
    ("AnimalMatingSeason","boolean","true","",""),
    ("AnimalEggHatch","enum","3","1","6"),
    ("AnimalSoundAttractZombies","boolean","false","",""),
    ("AnimalTrackChance","enum","4","1","6"),
    ("AnimalPathChance","enum","4","1","6"),
    ("MaximumRatIndex","integer","25","0","50"),
    ("DaysUntilMaximumRatIndex","integer","90","0","365"),
    ("MetaKnowledge","enum","3","1","3"),
    ("SeeNotLearntRecipe","boolean","true","",""),
    ("MaximumLootedBuildingRooms","integer","50","0","200"),
    ("EnablePoisoning","enum","1","1","3"),
    ("MaggotSpawn","enum","1","1","3"),
    ("LightBulbLifespan","double","1.0","0.0","1000.0"),
    ("FishAbundance","enum","3","1","5"),
    ("LevelForMediaXPCutoff","integer","3","0","10"),
    ("LevelForDismantleXPCutoff","integer","0","0","10"),
    ("BloodSplatLifespanDays","integer","0","0","365"),
    ("LiteratureCooldown","integer","90","1","365"),
    ("NegativeTraitsPenalty","enum","1","1","4"),
    ("MinutesPerPage","double","2.0","0.0","60.0"),
    ("KillInsideCrops","boolean","true","",""),
    ("PlantGrowingSeasons","boolean","true","",""),
    ("PlaceDirtAboveground","boolean","false","",""),
    ("FarmingSpeedNew","double","1.0","0.1","100.0"),
    ("FarmingAmountNew","double","1.0","0.1","10.0"),
    ("MaximumLooted","integer","50","0","200"),
    ("DaysUntilMaximumLooted","integer","90","0","3650"),
    ("RuralLooted","double","0.5","0.0","2.0"),
    ("MaximumDiminishedLoot","integer","0","0","100"),
    ("DaysUntilMaximumDiminishedLoot","integer","3650","0","3650"),
    ("MuscleStrainFactor","double","1.0","0.0","10.0"),
    ("DiscomfortFactor","double","1.0","0.0","10.0"),
    ("WoundInfectionFactor","double","0.0","0.0","10.0"),
    ("NoBlackClothes","boolean","true","",""),
    ("EasyClimbing","boolean","false","",""),
    ("MaximumFireFuelHours","integer","8","1","168"),
    ("FirearmUseDamageChance","enum","2","1","3"),
    ("FirearmNoiseMultiplier","double","1.0","0.2","2.0"),
    ("FirearmJamMultiplier","double","0.0","0.0","10.0"),
    ("FirearmMoodleMultiplier","double","1.0","0.0","10.0"),
    ("FirearmWeatherMultiplier","double","1.0","0.0","10.0"),
    ("FirearmHeadGearEffect","boolean","true","",""),
    ("ClayLakeChance","double","0.05","0.0","1.0"),
    ("ClayRiverChance","double","0.05","0.0","1.0"),
    ("GeneratorTileRange","integer","20","1","100"),
    ("GeneratorVerticalPowerRange","integer","3","1","15"),
    ("Basement.SpawnFrequency","enum","4","1","7"),
    ("Map.AllowMiniMap","boolean","false","",""),
    ("Map.AllowWorldMap","boolean","true","",""),
    ("Map.MapAllKnown","boolean","false","",""),
    ("Map.MapNeedsLight","boolean","true","",""),
    ("MultiplierConfig.Global","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.GlobalToggle","boolean","true","",""),
    ("MultiplierConfig.Fitness","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Strength","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Sprinting","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Lightfoot","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Nimble","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Sneak","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Axe","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Blunt","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.SmallBlunt","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.LongBlade","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.SmallBlade","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Spear","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Maintenance","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Woodwork","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Cooking","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Farming","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Doctor","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Electricity","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.MetalWelding","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Mechanics","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Tailoring","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Aiming","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Reloading","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Fishing","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Trapping","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.PlantScavenging","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.FlintKnapping","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Masonry","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Pottery","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Carving","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Husbandry","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Tracking","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Blacksmith","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Butchering","double","1.0","0.0","1000.0"),
    ("MultiplierConfig.Glassmaking","double","1.0","0.0","1000.0"),
    ("ZombieConfig.PopulationStartMultiplier","double","1.0","0.0","4.0"),
    ("ZombieConfig.PopulationPeakMultiplier","double","1.5","0.0","4.0"),
    ("ZombieConfig.PopulationPeakDay","integer","28","1","365"),
    ("ZombieConfig.RespawnHours","double","72.0","0.0","8760.0"),
    ("ZombieConfig.RespawnUnseenHours","double","16.0","0.0","8760.0"),
    ("ZombieConfig.RespawnMultiplier","double","0.1","0.0","1.0"),
    ("ZombieConfig.RedistributeHours","double","12.0","0.0","8760.0"),
    ("ZombieConfig.FollowSoundDistance","integer","100","10","1000"),
    ("ZombieConfig.RallyGroupSize","integer","20","0","1000"),
    ("ZombieConfig.RallyGroupSizeVariance","integer","50","0","100"),
    ("ZombieConfig.RallyTravelDistance","integer","20","5","50"),
    ("ZombieConfig.RallyGroupSeparation","integer","15","5","25"),
    ("ZombieConfig.RallyGroupRadius","integer","3","1","10"),
    ("ZombieConfig.ZombiesCountBeforeDelete","integer","300","0","5000"),
    ("ZombieLore.Speed","enum","2","1","4"),
    ("ZombieLore.SprinterPercentage","integer","33","0","100"),
    ("ZombieLore.Strength","enum","2","1","4"),
    ("ZombieLore.Toughness","enum","2","1","4"),
    ("ZombieLore.Transmission","enum","1","1","4"),
    ("ZombieLore.Mortality","enum","5","1","7"),
    ("ZombieLore.Reanimate","enum","3","1","6"),
    ("ZombieLore.Cognition","enum","3","1","4"),
    ("ZombieLore.DoorOpeningPercentage","integer","33","0","100"),
    ("ZombieLore.CrawlUnderVehicle","enum","5","1","7"),
    ("ZombieLore.Memory","enum","2","1","6"),
    ("ZombieLore.Sight","enum","2","1","5"),
    ("ZombieLore.Hearing","enum","2","1","5"),
    ("ZombieLore.SpottedLogic","boolean","true","",""),
    ("ZombieLore.ThumpNoChasing","boolean","false","",""),
    ("ZombieLore.ThumpOnConstruction","boolean","true","",""),
    ("ZombieLore.ActiveOnly","enum","1","1","3"),
    ("ZombieLore.TriggerHouseAlarm","boolean","false","",""),
    ("ZombieLore.ZombiesDragDown","boolean","true","",""),
    ("ZombieLore.ZombiesCrawlersDragDown","boolean","false","",""),
    ("ZombieLore.ZombiesFenceLunge","boolean","true","",""),
    ("ZombieLore.ZombiesArmorFactor","double","2.0","0.0","100.0"),
    ("ZombieLore.ZombiesMaxDefense","integer","85","0","100"),
    ("ZombieLore.ChanceOfAttachedWeapon","integer","6","0","100"),
    ("ZombieLore.ZombiesFallDamage","double","1.0","0.0","100.0"),
    ("ZombieLore.DisableFakeDead","enum","1","1","3"),
    ("ZombieLore.PlayerSpawnZombieRemoval","enum","1","1","4"),
    ("ZombieLore.FenceThumpersRequired","integer","50","-1","100"),
    ("ZombieLore.FenceDamageMultiplier","double","1.0","","100.0"),
];
// Generated by tools/server_option_bounds.py from paired public declarations.
const PUBLIC_BOUNDS: &[(&str,&str,&str,&str,i32)] = &[
    ("PVP","","","true",-1),
    ("PVPLogToolChat","","","true",-1),
    ("PVPLogToolFile","","","true",-1),
    ("PauseEmpty","","","true",-1),
    ("GlobalChat","","","true",-1),
    ("ChatStreams","","","",-1),
    ("Open","","","true",-1),
    ("ServerWelcomeMessage","","","",-1),
    ("DisplayUserName","","","true",-1),
    ("ShowFirstAndLastName","","","false",-1),
    ("UsernameDisguises","","","false",-1),
    ("HideDisguisedUserName","","","false",-1),
    ("SwitchZombiesOwnershipEachUpdate","","","false",-1),
    ("SpawnPoint","","","",-1),
    ("SafetySystem","","","true",-1),
    ("ShowSafety","","","true",-1),
    ("SafetyToggleTimer","0","1000","2",-1),
    ("SafetyCooldownTimer","0","1000","3",-1),
    ("SafetyDisconnectDelay","0","60","60",-1),
    ("SpawnItems","","","",-1),
    ("DefaultPort","0","65535","16261",-1),
    ("UDPPort","0","65535","16262",-1),
    ("ResetID","0","2147483647","",-1),
    ("Mods","","","",-1),
    ("Map","","","",-1),
    ("DoLuaChecksum","","","true",-1),
    ("DenyLoginOnOverloadedServer","","","true",-1),
    ("Public","","","false",-1),
    ("PublicName","","","",64),
    ("PublicDescription","","","",256),
    ("MaxPlayers","1","254","32",-1),
    ("PingLimit","0","2147483647","0",-1),
    ("SafehousePreventsLootRespawn","","","true",-1),
    ("DropOffWhiteListAfterDeath","","","false",-1),
    ("NoFire","","","false",-1),
    ("AnnounceDeath","","","false",-1),
    ("AnnounceAnimalDeath","","","false",-1),
    ("SaveWorldEveryMinutes","0","2147483647","0",-1),
    ("PlayerSafehouse","","","false",-1),
    ("AdminSafehouse","","","false",-1),
    ("SafehouseAllowTrepass","","","true",-1),
    ("SafehouseAllowFire","","","true",-1),
    ("SafehouseAllowLoot","","","true",-1),
    ("SafehouseAllowRespawn","","","false",-1),
    ("SafehouseDaySurvivedToClaim","0","2147483647","0",-1),
    ("SafeHouseRemovalTime","0","2147483647","144",-1),
    ("SafehouseAllowNonResidential","","","false",-1),
    ("SafehouseDisableDisguises","","","true",-1),
    ("MaxSafezoneSize","0","2147483647","20000",-1),
    ("AllowDestructionBySledgehammer","","","true",-1),
    ("SledgehammerOnlyInSafehouse","","","false",-1),
    ("War","","","false",-1),
    ("WarStartDelay","60","2147483647","600",-1),
    ("WarDuration","60","2147483647","3600",-1),
    ("WarSafehouseHitPoints","0","2147483647","3",-1),
    ("ServerPlayerID","","","",-1),
    ("WebhookAddress","","","",-1),
    ("MaxAccountsPerUser","0","2147483647","0",-1),
    ("AllowCoop","","","true",-1),
    ("SleepAllowed","","","false",-1),
    ("SleepNeeded","","","false",-1),
    ("KnockedDownAllowed","","","false",-1),
    ("SneakModeHideFromOtherPlayers","","","true",-1),
    ("UltraSpeedDoesnotAffectToAnimals","","","false",-1),
    ("WorkshopItems","","","",-1),
    ("UPnP","","","true",-1),
    ("VoiceEnable","","","true",-1),
    ("VoiceMinDistance","0.0","100000.0","10.0",-1),
    ("VoiceMaxDistance","0.0","100000.0","100.0",-1),
    ("Voice3D","","","true",-1),
    ("SpeedLimit","10.0","150.0","70.0",-1),
    ("LoginQueueEnabled","","","false",-1),
    ("LoginQueueConnectTimeout","20","1200","60",-1),
    ("server_browser_announced_ip","","","",-1),
    ("PlayerRespawnWithSelf","","","false",-1),
    ("PlayerRespawnWithOther","","","false",-1),
    ("FastForwardMultiplier","1.0","100.0","40.0",-1),
    ("Faction","","","true",-1),
    ("FactionDaySurvivedToCreate","0","2147483647","0",-1),
    ("FactionPlayersRequiredForTag","1","2147483647","1",-1),
    ("DisableRadioStaff","","","false",-1),
    ("DisableRadioAdmin","","","true",-1),
    ("DisableRadioGM","","","true",-1),
    ("DisableRadioOverseer","","","false",-1),
    ("DisableRadioModerator","","","false",-1),
    ("DisableRadioInvisible","","","true",-1),
    ("ClientCommandFilter","","","",-1),
    ("ClientActionLogs","","","",-1),
    ("PerkLogs","","","true",-1),
    ("BloodSplatLifespanDays","0","365","0",-1),
    ("AllowNonAsciiUsername","","","false",-1),
    ("BanKickGlobalSound","","","true",-1),
    ("RemovePlayerCorpsesOnCorpseRemoval","","","false",-1),
    ("TrashDeleteAll","","","false",-1),
    ("PVPMeleeWhileHitReaction","","","false",-1),
    ("MouseOverToSeeDisplayName","","","true",-1),
    ("HidePlayersBehindYou","","","true",-1),
    ("PVPMeleeDamageModifier","0.0","500.0","30.0",-1),
    ("PVPFirearmDamageModifier","0.0","500.0","50.0",-1),
    ("CarEngineAttractionModifier","0.0","10.0","0.5",-1),
    ("PlayerBumpPlayer","","","false",-1),
    ("MapRemotePlayerVisibility","1","4","1",-1),
    ("BackupsCount","1","300","5",-1),
    ("BackupsOnStart","","","true",-1),
    ("BackupsOnVersionChange","","","true",-1),
    ("BackupsPeriod","0","1500","0",-1),
    ("DisableVehicleTowing","","","false",-1),
    ("DisableTrailerTowing","","","false",-1),
    ("DisableBurntTowing","","","false",-1),
    ("BadWordListFile","","","",-1),
    ("GoodWordListFile","","","",-1),
    ("BadWordReplacement","","","",16),
    ("MultiplayerStatisticsPeriod","0","10","1",-1),
    ("DisableScoreboard","","","false",-1),
    ("HideAdminsInPlayerList","","","false",-1),
    ("MaxPacketsPerSecond","100","1000","300",-1),
    ("ShowCoordinates","","","false",-1),
    ("Seed","","","",-1),
    ("UsePhysicsHitReaction","","","false",-1),
    ("ChatMessageCharacterLimit","64","1024","200",-1),
    ("ChatMessageSlowModeTime","1","30","3",-1),
];
const PUBLIC: &[(&str,&str)] = &[
    ("PVP","boolean"),
    ("PVPLogToolChat","boolean"),
    ("PVPLogToolFile","boolean"),
    ("PauseEmpty","boolean"),
    ("GlobalChat","boolean"),
    ("ChatStreams","string"),
    ("Open","boolean"),
    ("ServerWelcomeMessage","text"),
    ("DisplayUserName","boolean"),
    ("ShowFirstAndLastName","boolean"),
    ("UsernameDisguises","boolean"),
    ("HideDisguisedUserName","boolean"),
    ("SwitchZombiesOwnershipEachUpdate","boolean"),
    ("SpawnPoint","string"),
    ("SafetySystem","boolean"),
    ("ShowSafety","boolean"),
    ("SafetyToggleTimer","integer"),
    ("SafetyCooldownTimer","integer"),
    ("SafetyDisconnectDelay","integer"),
    ("SpawnItems","string"),
    ("DefaultPort","integer"),
    ("UDPPort","integer"),
    ("ResetID","integer"),
    ("Mods","string"),
    ("Map","string"),
    ("DoLuaChecksum","boolean"),
    ("DenyLoginOnOverloadedServer","boolean"),
    ("Public","boolean"),
    ("PublicName","string"),
    ("PublicDescription","text"),
    ("MaxPlayers","integer"),
    ("PingLimit","integer"),
    ("SafehousePreventsLootRespawn","boolean"),
    ("DropOffWhiteListAfterDeath","boolean"),
    ("NoFire","boolean"),
    ("AnnounceDeath","boolean"),
    ("AnnounceAnimalDeath","boolean"),
    ("SaveWorldEveryMinutes","integer"),
    ("PlayerSafehouse","boolean"),
    ("AdminSafehouse","boolean"),
    ("SafehouseAllowTrepass","boolean"),
    ("SafehouseAllowFire","boolean"),
    ("SafehouseAllowLoot","boolean"),
    ("SafehouseAllowRespawn","boolean"),
    ("SafehouseDaySurvivedToClaim","integer"),
    ("SafeHouseRemovalTime","integer"),
    ("SafehouseAllowNonResidential","boolean"),
    ("SafehouseDisableDisguises","boolean"),
    ("MaxSafezoneSize","integer"),
    ("AllowDestructionBySledgehammer","boolean"),
    ("SledgehammerOnlyInSafehouse","boolean"),
    ("War","boolean"),
    ("WarStartDelay","integer"),
    ("WarDuration","integer"),
    ("WarSafehouseHitPoints","integer"),
    ("ServerPlayerID","string"),
    ("WebhookAddress","string"),
    ("MaxAccountsPerUser","integer"),
    ("AllowCoop","boolean"),
    ("SleepAllowed","boolean"),
    ("SleepNeeded","boolean"),
    ("KnockedDownAllowed","boolean"),
    ("SneakModeHideFromOtherPlayers","boolean"),
    ("UltraSpeedDoesnotAffectToAnimals","boolean"),
    ("WorkshopItems","string"),
    ("UPnP","boolean"),
    ("VoiceEnable","boolean"),
    ("VoiceMinDistance","double"),
    ("VoiceMaxDistance","double"),
    ("Voice3D","boolean"),
    ("SpeedLimit","double"),
    ("LoginQueueEnabled","boolean"),
    ("LoginQueueConnectTimeout","integer"),
    ("server_browser_announced_ip","string"),
    ("PlayerRespawnWithSelf","boolean"),
    ("PlayerRespawnWithOther","boolean"),
    ("FastForwardMultiplier","double"),
    ("Faction","boolean"),
    ("FactionDaySurvivedToCreate","integer"),
    ("FactionPlayersRequiredForTag","integer"),
    ("DisableRadioStaff","boolean"),
    ("DisableRadioAdmin","boolean"),
    ("DisableRadioGM","boolean"),
    ("DisableRadioOverseer","boolean"),
    ("DisableRadioModerator","boolean"),
    ("DisableRadioInvisible","boolean"),
    ("ClientCommandFilter","string"),
    ("ClientActionLogs","string"),
    ("PerkLogs","boolean"),
    ("BloodSplatLifespanDays","integer"),
    ("AllowNonAsciiUsername","boolean"),
    ("BanKickGlobalSound","boolean"),
    ("RemovePlayerCorpsesOnCorpseRemoval","boolean"),
    ("TrashDeleteAll","boolean"),
    ("PVPMeleeWhileHitReaction","boolean"),
    ("MouseOverToSeeDisplayName","boolean"),
    ("HidePlayersBehindYou","boolean"),
    ("PVPMeleeDamageModifier","double"),
    ("PVPFirearmDamageModifier","double"),
    ("CarEngineAttractionModifier","double"),
    ("PlayerBumpPlayer","boolean"),
    ("MapRemotePlayerVisibility","integer"),
    ("BackupsCount","integer"),
    ("BackupsOnStart","boolean"),
    ("BackupsOnVersionChange","boolean"),
    ("BackupsPeriod","integer"),
    ("DisableVehicleTowing","boolean"),
    ("DisableTrailerTowing","boolean"),
    ("DisableBurntTowing","boolean"),
    ("BadWordListFile","string"),
    ("GoodWordListFile","string"),
    ("BadWordReplacement","string"),
    ("MultiplayerStatisticsPeriod","integer"),
    ("DisableScoreboard","boolean"),
    ("HideAdminsInPlayerList","boolean"),
    ("MaxPacketsPerSecond","integer"),
    ("ShowCoordinates","boolean"),
    ("Seed","string"),
    ("UsePhysicsHitReaction","boolean"),
    ("ChatMessageCharacterLimit","integer"),
    ("ChatMessageSlowModeTime","integer"),
];
