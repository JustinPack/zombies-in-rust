//! Stable property spellings are independent of script-facing enum symbols.
use super::{ChunkMode, Lua, Table};

pub(super) fn install_enum(lua: &Lua, name: &str, entries: Table, methods: Table) -> mlua::Result<()> {
    if name == "IsoPropertyType" {
        lua.load(PROPERTIES).set_mode(ChunkMode::Text).call::<()>((entries, methods, ALIASES))
    } else {
        lua.load(INDICES).set_mode(ChunkMode::Text).call::<()>((entries, methods))
    }
}

const INDICES: &str = r#"
local e,methods=...
local all=e.values()
local members={}
for i=1,#all do members[all[i]:name()]=all[i] end
methods.index=methods.ordinal
function e.fromIndex(i) return assert(all[i+1]) end
function e.FromString(name) return members[name] or e.MAX end
"#;

const PROPERTIES: &str = r#"
local e,methods,aliases=...
local names,members={},{}
for symbol,key in aliases:gmatch('([%w_]+)=([%w_]+)') do
    local value=e.valueOf(symbol)
    names[value],members[key]=key,value
end
function methods:getName() return names[self] end
function methods:isProperty(s) return type(s)=='string' and s:lower()==names[self]:lower() end
methods.toString=methods.getName
function e.lookup(s)
    local prop=members[s]
    assert(prop,'unknown tile property')
    return prop
end
function e.lookupOrDefaultStr(s)
    local prop=members[s]
    if prop then return names[prop] end
    return s
end
"#;

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.load(CONTAINERS).set_mode(ChunkMode::Text).exec()
}

// The host never accepts these VM-local values as terrain or collision data.
const CONTAINERS: &str = r#"
local m={}
local mt={__index=m,__metatable=false}
local flags,flagNames,alias=IsoFlagType.values(),{},{}
for _,key in ipairs(flags) do flagNames[key]=key:name() end
for _,key in ipairs(IsoPropertyType.values()) do alias[key]=key:getName() end
PropertyContainer={}
function PropertyContainer.new() return setmetatable({values={},flags={}},mt) end
function m:CreateKeySet()
    local keys={}
    for name in pairs(self.values) do keys[#keys+1]=name end
    self.keyArray=#keys>0 and keys or nil
end
function m:recreateKeyArray()
    if self.keyArray then self:CreateKeySet() end
end
function m:Clear() self.values,self.flags,self.keyArray,self.surface={},{},nil,nil end
function m:AddProperties(src)
    if src.keyArray then
        for _,key in ipairs(src.keyArray) do self.values[key]=src.values[key] end
    else
        for key,val in pairs(src.values) do self.values[key]=val end
    end
    self.surface=nil
    self:recreateKeyArray()
    for flag in pairs(src.flags) do self.flags[flag]=true end
end
local function contains(p,key)
    if type(key)=='number' then key=IsoFlagType.fromIndex(math.modf(key)) end
    if flagNames[key] then return p.flags[key]==true end
    return p.values[alias[key] or key]~=nil
end
function m:has(key,...)
    if type(key)=='table' and not alias[key] and not flagNames[key] then
        for _,k in ipairs(key) do if contains(self,k) then return true end end
    elseif contains(self,key) then return true end
    for i=1,select('#',...) do if contains(self,select(i,...)) then return true end end
    return false
end
function m:get(key) return self.values[alias[key] or key] end
function m:propertyEquals(key,value)
    local current=self:get(key)
    if current==value then return true end
    if current==nil or current=='' then return value==nil or value=='' end
    return type(value)=='string' and current:lower()==value:lower()
end
function m:set(key,value,check)
    if key==nil then return end
    if flagNames[key] then self.flags[key]=true; return end
    local name=alias[key] or key
    assert(type(name)=='string')
    if check~=false then
        local flag=IsoFlagType.FromString(name)
        if flag~=IsoFlagType.MAX then self.flags[flag]=true; return end
    end
    local added=self.values[name]==nil
    self.values[name]=value==nil and '' or tostring(value)
    self.surface=nil
    if added then self:recreateKeyArray() end
end
function m:unset(key)
    if flagNames[key] then self.flags[key]=nil; return end
    self.values[alias[key] or key]=nil
    self.surface=nil
    self:recreateKeyArray()
end
function m:getFlagsList()
    local list=ArrayList.new()
    for _,flag in ipairs(flags) do if self.flags[flag] then list:add(flag) end end
    return list
end
function m:getPropertyNames()
    local keys,list={},ArrayList.new()
    for k in pairs(self.values) do keys[#keys+1]=k end
    table.sort(keys)
    for _,k in ipairs(keys) do list:add(k) end
    return list
end
local function integer(p,name)
    local s=p.values[name]
    if not s or not s:match('^[+-]?%d+$') then return 0 end
    local n=tonumber(s)
    return n and n>=-2147483648 and n<=2147483647 and n or 0
end
local function pixels(p,name)
    local value=integer(p,name)
    return value>=0 and value<=127 and value or 0
end
function m:initSurface()
    if self.surface then return self.surface end
    local direction=self.values.SlopedSurfaceDirection
    self.surface={
        height=pixels(self,'Surface'), item=pixels(self,'ItemHeight'),
        offset=self:has('IsSurfaceOffset'),isTable=self:has('IsTable'),top=self:has('IsTableTop'),
        stack=(integer(self,'StackReplaceTileOffset')+32768)%65536-32768,
        slope=direction and IsoDirections.fromString(direction),
        low=math.min(100,math.max(0,integer(self,'SlopedSurfaceHeightMin'))),
        high=math.min(100,math.max(0,integer(self,'SlopedSurfaceHeightMax')))
    }
    return self.surface
end
function m:getSurface() return self:initSurface().height end
function m:getItemHeight() return self:initSurface().item end
function m:isSurfaceOffset() return self:initSurface().offset end
function m:isTable() return self:initSurface().isTable end
function m:isTableTop() return self:initSurface().top end
function m:getStackReplaceTileOffset() return self:initSurface().stack end
function m:getSlopedSurfaceDirection() return self:initSurface().slope end
function m:getSlopedSurfaceHeightMin() return self:initSurface().low end
function m:getSlopedSurfaceHeightMax() return self:initSurface().high end
"#;

// Generated from the paired enum declarations by tools/tile_properties.py.
const ALIASES: &str = "
ISO_TYPE=IsoType IS_MOVE_ABLE=IsMoveAble OPEN_TILE_OFFSET=OpenTileOffset WINDOW_LOCKED=WindowLocked
SMASHED_TILE_OFFSET=SmashedTileOffset GLASS_REMOVED_OFFSET=GlassRemovedOffset GARAGE_DOOR=GarageDoor
DOUBLE_DOOR=DoubleDoor ENERGY=Energy LIGHT_RADIUS=LightRadius RED_LIGHT=lightR GREEN_LIGHT=lightG
BLUE_LIGHT=lightB CONNECT_X=connectX CONNECT_Y=connectY CONTAINER=container CUSTOM_NAME=CustomName
GROUP_NAME=GroupName CONTAINER_CAPACITY=ContainerCapacity CONTAINER_POSITION=ContainerPosition
FACING=Facing FUEL_AMOUNT=fuelAmount WATER_AMOUNT=waterAmount MAXIMUM_WATER_AMOUNT=waterMaxAmount
PROPANE_TANK=propaneTank DAMAGED_SPRITE=DamagedSprite CAN_ATTACH_ANIMAL=CanAttachAnimal
CONTAINER_CLOSE_SOUND=ContainerCloseSound CONTAINER_OPEN_SOUND=ContainerOpenSound
CONTAINER_PUT_SOUND=ContainerPutSound CONTAINER_TAKE_SOUND=ContainerTakeSound IS_FRIDGE=IsFridge
DOOR_TRANS=doorTrans STREETLIGHT=streetlight FOOTSTEP_MATERIAL=FootstepMaterial
ENTITY_SCRIPT_NAME=EntityScriptName ATTACHED_SE=attachedSE WINDOW_W=windowW WINDOW_FRAME_W=WindowW
WINDOW_N=windowN WINDOW_FRAME_N=WindowN IGNORE_SURFACE_SNAP=IgnoreSurfaceSnap HOPPABLE_W=HoppableW
THUMP_SOUND=ThumpSound DOOR_SOUND=DoorSound HOPPABLE_N=HoppableN TIE_SHEET_ROPE=TieSheetRope
IS_PAINTABLE=IsPaintable IS_TABLE=IsTable FORCE_SINGLE_ITEM=ForceSingleItem BUSH=Bush
ROOF_WALL_START=RoofWallStart SLOPED_SURFACE_HEIGHT_MAX=SlopedSurfaceHeightMax
IS_GRID_EXTENSION_TILE=IsGridExtensionTile SOLID=solid TAINTED_WATER=taintedWater
ATTACHED_SURFACE=attachedSurface IS_TABLE_TOP=IsTableTop ATTACHED_W=attachedW WHEELIE_BIN=WheelieBin
WALL_SE=WallSE WEST_ROOF_M=WestRoofM MICROWAVE=Microwave NO_WALL_LIGHTING=NoWallLighting SURFACE=Surface
AMBIENT_SOUND=AmbientSound ATTACHED_E=attachedE ITEM_HEIGHT=ItemHeight NATURE_FLOOR=natureFloor
BLOCKS_PLACEMENT=BlocksPlacement GRIME_TYPE=GrimeType ATTACHED_N=attachedN
ATTACHED_CEILING=attachedCeiling SCRAP_USE_TOOL=ScrapUseTool ATTACHED_S=attachedS E_OFFSET=Eoffset
WEST_ROOF_T=WestRoofT CUT_N=cutN CURTAIN_W=curtainW BED_TYPE=BedType CURTAIN_S=curtainS
RENDER_LAYER=RenderLayer FORCE_RENDER=forceRender ATTACHED_TO_GLASS=AttachedToGlass
CORNER_NORTH_WALL=CornerNorthWall IS_WATER_COLLECTOR=IsWaterCollector WEST_ROOF_B=WestRoofB
SLOPED_SURFACE_DIRECTION=SlopedSurfaceDirection VEGETATION=vegitation
MINIMUM_CAR_SPEED_DMG=MinimumCarSpeedDmg CUT_W=cutW CORNER_WEST_WALL=CornerWestWall BED=bed TV=TV
FREEZER_POSITION=FreezerPosition STAIRS_MW=stairsMW GENERATOR_SOUND=GeneratorSound
MATERIAL_TYPE=MaterialType WALL_OVERLAY=WallOverlay CLIMB_SHEET_TOP_E=climbSheetTopE STAIRS_MN=stairsMN
SIGNAL=signal ATTACHED_NW=attachedNW STACK_REPLACE_TILE_OFFSET=StackReplaceTileOffset
CLIMB_SHEET_TOP_S=climbSheetTopS CUTAWAY_HINT=CutawayHint CLIMB_SHEET_TOP_W=climbSheetTopW
CLIMB_SHEET_TOP_N=climbSheetTopN CANT_CLIMB=CantClimb DOOR_WALL_W_TRANS=DoorWallWTrans
WALL_W_TRANS=WallWTrans DOOR_WALL_N=DoorWallN STOP_CAR=StopCar HAS_LIGHT_ON_SPRITE=HasLightOnSprite
DOOR_WALL_W=DoorWallW SINK_TYPE=SinkType IS_TRASH_CAN=IsTrashCan CUSTOM_ITEM=CustomItem
MOVE_WITH_WIND=MoveWithWind FLOOR_HEIGHT=FloorHeight PICK_UP_TOOL=PickUpTool SOLID_FLOOR=solidfloor
TRANSPARENT_FLOOR=transparentFloor IS_FLOOR_ATTACHED=IsFloorAttached WALL_NW=WallNW BLOCK_RAIN=BlockRain
WIND_TYPE=WindType FLOOR_MATERIAL=FloorMaterial W_OFFSET=Woffset FLOOR_ATTACHMENT_S=FloorAttachmentS
CHAIR_W=chairW BURNT_TILE=BurntTile MATERIAL=Material FLOOR_ATTACHMENT_W=FloorAttachmentW CHAIR_E=chairE
FASCIA_EDGE=FasciaEdge CHAIR_S=chairS PHYSICS_SHAPE=PhysicsShape CHAIR_N=chairN IS_HIGH=IsHigh
TALL_HOPPABLE_N=TallHoppableN INVISIBLE=invisible FORCE_FADE=forceFade TALL_HOPPABLE_W=TallHoppableW
FLOOR_ATTACHMENT_E=FloorAttachmentE PHYSICS_MESH=PhysicsMesh IS_STACKABLE=IsStackable
FLOOR_ATTACHMENT_N=FloorAttachmentN IS_SURFACE_OFFSET=IsSurfaceOffset CAN_BE_REMOVED=canBeRemoved
LIGHT_SWITCH=lightswitch SLOPED_SURFACE_HEIGHT_MIN=SlopedSurfaceHeightMin NO_FREEZER=NoFreezer
PICK_UP_LEVEL=PickUpLevel SPEAR_ONLY_ATTACK_THROUGH=SpearOnlyAttackThrough IS_EAVE=isEave
FENCE_TYPE_HIGH=FenceTypeHigh DOOR_WALL_N_TRANS=DoorWallNTrans SEAT_MATERIAL=SeatMaterial N_OFFSET=Noffset
CURTAIN_SOUND=CurtainSound PICK_UP_WEIGHT=PickUpWeight WALL_N=WallN WALL_W=WallW PLACE_TOOL=PlaceTool
FENCE_TYPE_LOW=FenceTypeLow MOVEMENT=Movement ROOF_GROUP=RoofGroup MOVE_TYPE=MoveType WALL_TYPE=WallType
DIAMOND_FLOOR=diamondFloor ALWAYS_DRAW=alwaysDraw S_OFFSET=Soffset FORCE_LOCKED=forceLocked
COLLIDE_N=collideN FORCE_AMBIENT=ForceAmbient INTERIOR_SIDE=InteriorSide
GENERIC_CRAFTING_SURFACE=GenericCraftingSurface SOLID_TRANS=solidtrans WATER_PIPED=waterPiped
PAINTING_TYPE=PaintingType COLLIDE_W=collideW IS_LOW=IsLow CURTAIN_E=curtainE WALL_N_TRANS=WallNTrans
CAN_BREAK=CanBreak CURTAIN_N=curtainN FREEZER=Freezer CAN_SCRAP=CanScrap TREE=tree
DOUBLE_DOOR_1=DoubleDoor1 WATER=water IS_MIRROR=IsMirror DOUBLE_DOOR_2=DoubleDoor2
TILE_OVERLAY=TileOverlay STAIRS_TW=stairsTW STAIRS_TN=stairsTN FREEZER_CAPACITY=FreezerCapacity
MATERIAL_2=Material2 FLOOR_OVERLAY=FloorOverlay HIT_BY_CAR=HitByCar EXTERIOR=exterior MATERIAL_3=Material3
FIRE_REQUIREMENT=fireRequirement SCRAP_USE_SKILL=ScrapUseSkill IS_CLOSED_STATE=IsClosedState
SPRITE_GRID_POS=SpriteGridPos DOOR_N=doorN NEVER_CUTAWAY=NeverCutaway CLIMB_SHEET_E=climbSheetE
DOOR_FR_W=doorFrW ATTACHED_FLOOR=attachedFloor CAN_BE_CUT=canBeCut
WALL_OBJECT_ALLOW_DOORFRAME=WallObjectAllowDoorframe DOOR_W=doorW DOOR_FR_N=doorFrN
CLIMB_SHEET_W=climbSheetW STAIRS_BW=stairsBW CLIMB_SHEET_S=climbSheetS CLIMB_SHEET_N=climbSheetN
LIVING_ROOM=livingRoom STAIRS_BN=stairsBN TREAT_AS_WALL_ORDER=TreatAsWallOrder WALL_NW_TRANS=WallNWTrans
CLOSE_SNEAK_BONUS=CloseSneakBonus SCRAP_SIZE=ScrapSize GRASS_FLOOR=grassFloor SNOW_TILE=SnowTile WALL=wall
MAKE_WINDOW_INVINCIBLE=makeWindowInvincible LADDER_N=ladderN LADDER_S=ladderS LADDER_E=ladderE
LADDER_W=ladderW COUNTERTOP=Countertop COUNTERTOP_ATTACH=CountertopAttach
FITS_BENEATH_COUNTERTOP=FitsBeneathCountertop CAR_SLOW_FACTOR=CarSlowFactor
";
