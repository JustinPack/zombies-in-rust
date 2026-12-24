//! Script-side type predicates. These are compatibility lookups only. All
//! privileged operations still require native handles and host validation.
use super::{Lua,Table,ChunkMode};
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let len=lua.create_function(|_,s:String|Ok(s.encode_utf16().count()))?;
    let ends=lua.create_function(|_,(s,t):(String,String)|
        Ok(crate::server::strings::ends_case(&s,&t)))?;
    lua.load(RESOLVE).set_mode(ChunkMode::Text).call::<()>((api,HIERARCHY,lua.globals()))?;
    lua.load(STRINGS).set_mode(ChunkMode::Text).call::<()>((api,len,ends))
}
const RESOLVE:&str=r#"
local api,schema,env=...
local names,types,visible,parents,refs,known={},{},{String=true,Boolean=true,Double=true},{},{},setmetatable({},{__mode='k'})
local function declare(name,full)
    if refs[name] then return refs[name] end
    local c={getSimpleName=function() return name end,getName=function() return full end}
    c.isInstance=function(_,v) return instanceof(v,name) end
    c.cast=function(_,v)
        if v~=nil and not instanceof(v,name) then error('invalid cast to '..name) end
        return v
    end
    names[c],refs[name]=name,c
    local existing=rawget(env,name)
    if type(existing)=='table' then names[existing]=name end
    return c
end
for line in schema:gmatch('[^\r\n]+') do
    local full,bit,bases=line:match('^%s*([%w_.$]+) ([01])%s*(.*)$')
    if full then
        local name=full:match('[^.$]+$')
        declare(name,full)
        types[full]=name
        visible[name]=bit=='1'
        local set={}
        for base in bases:gmatch('%w+') do set[base]=true visible[base]=true end
        parents[name]=set
    end
end
local tags={normal='InventoryItem',map='MapItem',drainable='DrainableComboItem',food='Food',
    container='InventoryContainer',key='Key',keyring='KeyRing',animal='AnimalInventoryItem',
    radio='Radio',alarmclock='AlarmClock',alarmclockclothing='AlarmClockClothing',
    clothing='Clothing',literature='Literature',moveable='Moveable'}
local special={Animal='IsoAnimal',DeadBody='IsoDeadBody',WorldInventoryItem='IsoWorldInventoryObject',
    Tree='IsoTree',Door='IsoDoor',Window='IsoWindow',LightSwitch='IsoLightSwitch',Curtain='IsoCurtain',
    Mannequin='IsoMannequin',Pushable='IsoPushableObject',WheelieBin='IsoWheelieBin',
    Barbecue='IsoBarbecue',Stove='IsoStove',Fireplace='IsoFireplace',Fire='IsoFire',Thumpable='IsoThumpable'}
local function put(value,name)
    if type(value)=='table' and refs[name] then known[value]=name end
    return value
end
api.tagScriptView=put
put(api.cell,'IsoCell')
put(getCore(),'Core')
put(getGameTime(),'GameTime')
put(getSandboxOptions(),'SandboxOptions')
put(getServerOptions(),'ServerOptions')
put(getScriptManager(),'ScriptManager')
put(getSpriteManager(),'IsoSpriteManager')
local baseName=getClassSimpleName
local function classOf(v)
    if type(v)~='table' then return baseName(v) end
    if known[v] then return known[v] end
    if (api.isPreviewPlayer and api.isPreviewPlayer(v)) or (api.isObservedPlayer and api.isObservedPlayer(v)) then return 'IsoPlayer' end
    if (api.isPreviewActor and api.isPreviewActor(v)) then return 'IsoGameCharacter' end
    if (api.isZone and api.isZone(v)) then return 'Zone' end
    if (api.isEntityDefinition and api.isEntityDefinition(v)) then return 'GameEntityScript' end
    if (api.isScratchContainer and api.isScratchContainer(v)) or v.getType and v.getType==api.containerMethods.getType then return 'ItemContainer' end
    if v.getFullType and v.getFullType==api.itemMethods.getFullType or v.getGameEntityType and v.getGameEntityType==api.itemMethods.getGameEntityType then
        if v.food then return 'Food' end
        if v.radio then return 'Radio' end
        if v[18] then return 'InventoryContainer' end
        if v.drain then return 'DrainableComboItem' end
        return tags[v.family] or 'InventoryItem'
    end
    if v.getFullName and v.getFullName==api.scriptMethods.getFullName then return 'Item' end
    if v.getObjectName and type(v.getObjectName)=='function' then
        local kind=v:getObjectName()
        if special[kind] then return special[kind] end
        if kind and refs[kind] then return kind end
        if v.getSquare and v.getSprite then return 'IsoObject' end
    end
    if v.getScriptObjectType and type(v.getScriptObjectType)=='function' then
        local token=v:getScriptObjectType()
        if token and token.name then
            local name=token:name()
            if name=='Vehicle' then return 'VehicleScript' end
            if name=='Model' then return 'ModelScript' end
            if name=='Entity' then return 'GameEntityScript' end
            if refs[name] then return name end
        end
    end
    if v.getGridSquare and v.getChunkForGridSquare then return 'IsoCell' end
    if v.getObjects and v.getX and v.getChunk then return 'IsoGridSquare' end
    if v.getGridSquare and v.getWorldX then return 'IsoChunk' end
    if v.getSquares and v.getBuilding and v.getRoomDef then return 'IsoRoom' end
    if v.getRoom and v.getRooms and v.getDef then return 'IsoBuilding' end
    if v.getAmount and v.getPrimaryFluid and v.getCapacity then return 'FluidContainer' end
    return baseName(v)
end
local function classHandle(v) return refs[classOf(v)] end
for _,group in ipairs({api.itemMethods,api.containerMethods,api.scriptMethods}) do
    if not group.getClass then group.getClass=classHandle end
end
function getClassSimpleName(v) return classOf(v) end
function typeof(v)
    local kind=type(v)
    if kind~='table' then return kind end
    local name=classOf(v)
    if name~='KahluaTableImpl' then return name end
    local custom=rawget(v,'Type')
    return type(custom)=='string' and custom or 'table'
end
local simple={['function']='LuaClosure',table='KahluaTableImpl'}
local function target(k)
    if type(k)=='string' then return types[k] or simple[k] or k end
    if type(k)=='table' then
        if names[k] then return names[k] end
        if k.getSimpleName then return k:getSimpleName() end
    end
end
function isType(v,name)
    if v==nil then return false end
    local exact=classOf(v)
    local want=target(name)
    return exact~=nil and exact==want and visible[want]==true
end
function instanceof(v,name)
    if v==nil then return false end
    local want=target(name)
    if not want then return false end
    local actual=classOf(v)
    if actual==want then
        return visible[want]==true or actual=='LuaClosure' or actual=='KahluaTableImpl'
            or actual=='Boolean' or actual=='Double' or actual=='String'
    end
    return parents[actual]~=nil and parents[actual][want]==true
end
function api.addEnumClass(token,name)
    names[token],visible[name]=name,true
end
api.visitExposedEnums(api.addEnumClass)
Type=Type or {}
function Type.tryCastTo(value,class)
    if value~=nil and class~=nil then
        local exact=classOf(value)
        local wanted=target(class)
        if wanted and (wanted==exact or parents[exact] and parents[exact][wanted]) then return value end
    end
end
function Type.asBoolean(value,fallback)
    if type(value)=='boolean' then return value end
    return fallback==true
end
"#;
const STRINGS:&str=r#"
local api,len,ends=...
local m=StringUtils or {}
StringUtils=m
function m.equals(a,b) return a==b end
m.endsWithIgnoreCase=ends
m.equalsIgnoreCase=api.textEqual
m.startsWithIgnoreCase=api.textStarts
m.containsIgnoreCase=api.textContains
function m.leftJustify(text,n)
    text=text or ''
    n=math.floor(n)-len(text)
    if n<=0 then return text end
    assert(n<=1048576,'padding too large')
    return text..string.rep(' ',n)
end
function m.indent(text,...)
    if not text or text=='' then return text end
    local separator,first,nextLine='\r\n','','\t'
    if select('#',...)==2 then first,nextLine=...
    elseif select('#',...)==3 then separator,first,nextLine=... end
    local out={}
    for s in (text:gsub('\r','')..'\n'):gmatch('([^\n]*)\n') do
        if #out>0 then out[#out+1]=separator end
        if s~='' then out[#out+1]=#out==0 and first or nextLine end
        out[#out+1]=s
    end
    return table.concat(out)
end
local function matches(pred,a,b)
    if type(pred)=='function' then return pred(a,b) end
    if pred.apply then return pred:apply(a,b) end
    return pred:test(a,b)
end
function m.indexOf(values,value,equal)
    local size=values.size and values:size() or #values
    for i=0,size-1 do
        local v
        if values.get then v=values:get(i) else v=values[i+1] end
        if matches(equal,v,value) then return i end
    end
    return -1
end
function m.contains(a,value,equal) return m.indexOf(a,value,equal)>=0 end
function m.tryParseEnum(class,key,...)
    local filter,default=...
    local compare=select('#',...)>1
    if not compare then default=filter end
    if not class then return default end
    local values=(class.getEnumConstants or class.values)()
    for i=0,(values.size and values:size() or #values)-1 do
        local v=values.get and values:get(i) or values[i+1]
        if compare and matches(filter,v,key) or not compare and v:name()==key then return v end
    end
    return default
end
"#;
const HIERARCHY:&str=r#"
zombie.inventory.InventoryItem 1 GameEntity
zombie.inventory.ItemContainer 1
zombie.inventory.types.AlarmClock 1 GameEntity InventoryItem
zombie.inventory.types.AlarmClockClothing 1 Clothing GameEntity InventoryItem
zombie.inventory.types.AnimalInventoryItem 1 GameEntity InventoryItem
zombie.inventory.types.Clothing 1 GameEntity InventoryItem
zombie.inventory.types.DrainableComboItem 1 Drainable GameEntity InventoryItem
zombie.inventory.types.Food 1 GameEntity InventoryItem
zombie.inventory.types.InventoryContainer 1 GameEntity InventoryItem
zombie.inventory.types.Key 1 GameEntity InventoryItem
zombie.inventory.types.KeyRing 1 GameEntity InventoryItem
zombie.inventory.types.Literature 1 GameEntity InventoryItem
zombie.inventory.types.Moveable 1 GameEntity InventoryItem
zombie.inventory.types.Radio 1 GameEntity InventoryItem Moveable WaveSignalDevice
zombie.scripting.objects.Item 1 BaseScriptObject GameEntityScript
zombie.characters.IsoGameCharacter 1 GameEntity IsoMovingObject IsoObject
zombie.characters.IsoPlayer 1 GameEntity IsoGameCharacter IsoMovingObject IsoObject
zombie.characters.IsoZombie 1 GameEntity IsoGameCharacter IsoMovingObject IsoObject
zombie.characters.animals.IsoAnimal 1 GameEntity IsoGameCharacter IsoMovingObject IsoObject IsoPlayer
zombie.iso.objects.IsoDeadBody 1 GameEntity IsoMovingObject IsoObject
zombie.iso.IsoObject 1 GameEntity
zombie.iso.IsoMovingObject 1 GameEntity IsoObject
zombie.iso.IsoPushableObject 1 GameEntity IsoMovingObject IsoObject
zombie.iso.objects.IsoWheelieBin 1 GameEntity IsoPushableObject IsoMovingObject IsoObject
zombie.iso.IsoGridSquare 1
zombie.iso.IsoCell 1
zombie.iso.IsoChunk 1
zombie.iso.areas.IsoRoom 1
zombie.iso.areas.IsoBuilding 1
zombie.iso.objects.IsoDoor 1 BarricadeAble GameEntity GridSquareEdgeElement IForceableDoor IForceablePortal ILockableDoor IsoObject
zombie.iso.objects.IsoWindow 1 BarricadeAble GameEntity GridSquareEdgeElement IForceablePortal IsoObject
zombie.iso.objects.IsoThumpable 1 BarricadeAble GameEntity GridSquareEdgeElement IForceableDoor IForceablePortal ILockableDoor IsoObject
zombie.iso.objects.IsoTree 1 GameEntity IsoObject
zombie.iso.objects.IsoWorldInventoryObject 1 GameEntity IsoObject
zombie.iso.objects.IsoStove 1 GameEntity IsoObject
zombie.iso.objects.IsoGenerator 1 GameEntity IsoObject
zombie.iso.objects.IsoLightSwitch 1 GameEntity IsoObject
zombie.iso.objects.IsoMannequin 1 GameEntity IHumanVisual IsoObject
zombie.iso.objects.IsoCompost 1 GameEntity IsoObject
zombie.iso.objects.IsoFire 1 GameEntity IsoObject
zombie.iso.objects.IsoFireplace 1 GameEntity IsoObject
zombie.iso.objects.IsoCarBatteryCharger 1 GameEntity IsoObject
zombie.iso.objects.IsoBarbecue 1 GameEntity IsoObject
zombie.iso.objects.IsoCurtain 1 GameEntity GridSquareEdgeElement IsoObject
zombie.vehicles.BaseVehicle 1 GameEntity IsoMovingObject IsoObject
zombie.vehicles.VehiclePart 1 GameEntity WaveSignalDevice
zombie.vehicles.VehicleWindow 1
zombie.vehicles.VehicleDoor 1
zombie.vehicles.VehicleLight 1
zombie.vehicles.VehicleEngine 0
zombie.scripting.objects.VehicleScript 1 BaseScriptObject
zombie.scripting.ScriptManager 1
zombie.scripting.entity.GameEntityScript 1 BaseScriptObject
zombie.entity.components.fluids.FluidContainer 1 Component
zombie.scripting.entity.components.crafting.CraftRecipe 1 BaseScriptObject
zombie.scripting.objects.Recipe 1 BaseScriptObject
zombie.scripting.objects.EvolvedRecipe 1 BaseScriptObject
zombie.GameTime 1
zombie.core.Core 1
zombie.SandboxOptions 1
zombie.network.ServerOptions 1
zombie.radio.devices.DeviceData 1
zombie.characters.BodyDamage.BodyDamage 1
zombie.characters.BodyDamage.BodyPart 1
zombie.core.skinnedmodel.visual.ItemVisual 1
zombie.core.skinnedmodel.visual.HumanVisual 1
zombie.entity.GameEntity 1
zombie.entity.Component 1
zombie.iso.sprite.IsoSprite 1
zombie.core.properties.PropertyContainer 1
zombie.iso.sprite.IsoSpriteManager 1
zombie.iso.IsoMetaGrid 1
zombie.iso.zones.Zone 1
zombie.iso.IsoWorld 1
zombie.entity.components.spriteconfig.SpriteConfig 1 Component
zombie.iso.IsoDirections 1
zombie.iso.Vector2 1
zombie.iso.Vector3 1
zombie.core.Color 1
zombie.core.textures.ColorInfo 1
zombie.scripting.objects.ModelScript 1 BaseScriptObject
zombie.characters.CharacterTimedActions.LuaTimedActionNew 1
zombie.characters.skills.PerkFactory 1
zombie.characters.Faction 1
zombie.entity.components.crafting.recipe.HandcraftLogic 1 BaseCraftingLogic
"#;
