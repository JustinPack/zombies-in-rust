//! Shared geometry for equipped items, players and first-fill snapshots.
//! A definition describes the source footprint. It does not imply a resident
//! world object, loaded square, or permission to edit anything in that space.
use super::{ChunkMode, Lua, Table, WorldHost};

pub(super) fn project(
    lua: &Lua, world: &WorldHost<'_>, room: Option<u64>,
) -> mlua::Result<Option<Table>> {
    let Some(id) = room else { return Ok(None) };
    let Some((building, rooms)) = world.pack.room_geometry.script_rooms(id) else {
        return Ok(None);
    };
    let snapshot = lua.create_table_with_capacity(rooms.len(), 2)?;
    if let Some(key) = building {
        snapshot.raw_set("buildingId", (key as i64).to_string())?;
    }
    snapshot.raw_set("roomId", (id as i64).to_string())?;
    for (key, name, rects) in rooms {
        let row = lua.create_table_with_capacity(rects.len(), 2)?;
        row.raw_set("id", (key as i64).to_string())?;
        row.raw_set("name", name)?;
        for span in rects {
            row.raw_push(lua.create_sequence_from(span)?)?;
        }
        snapshot.raw_push(row)?;
    }
    Ok(Some(snapshot))
}

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let single = lua.create_function(|_, x: f64| Ok(x as f32))?;
    let make_id=lua.create_function(|lua,(x,y,index):(i32,i32,i32)| {
        let high=(y<<16)|x;
        let id=(i64::from(high)<<32)|i64::from(index);
        if id.unsigned_abs()<(1u64<<53) {
            Ok(mlua::Value::Number(id as f64))
        } else {
            Ok(mlua::Value::String(lua.create_string(id.to_string())?))
        }
    })?;
    let components=lua.create_function(|_,value:mlua::Value| {
        let id=match value {
            mlua::Value::Integer(n)=>n as i64,
            mlua::Value::Number(n) if n.fract()==0. && n.abs()<9_007_199_254_740_992. => n as i64,
            mlua::Value::String(s)=>s.to_str()?.parse::<i64>().map_err(|_| super::bad())?,
            _=>return Err(super::bad()),
        };
        Ok(((id>>32) as u16,(id>>48) as u16,id as i32))
    })?;
    let meta_id=lua.create_function(|lua,(x,y,level,cx,cy):(i32,i32,i32,i32,i32)| {
        let x=x.wrapping_sub(cx.wrapping_mul(256));
        let y=y.wrapping_sub(cy.wrapping_mul(256));
        let id=(i64::from(level)<<32)|(i64::from(y)<<16)|i64::from(x);
        if id.unsigned_abs()<(1u64<<53) {
            Ok(mlua::Value::Number(id as f64))
        } else {
            Ok(mlua::Value::String(lua.create_string(id.to_string())?))
        }
    })?;
    lua.load(META_IDENTITIES).set_mode(ChunkMode::Text)
        .call::<()>((api.clone(),make_id,components,meta_id))?;
    let rooms = lua.load(FOOTPRINTS).set_mode(ChunkMode::Text)
        .call::<mlua::Function>((single.clone(),api.clone()))?;
    let combine_flags=lua.create_function(|_,(a,b,op):(String,mlua::Value,u8)| {
        let left=a.parse::<i64>().map_err(|_| super::bad())?;
        let right=match b {
            mlua::Value::Integer(n)=>n as i64,
            mlua::Value::Number(n) if n.is_finite() && n.fract()==0.0=>n as i64,
            mlua::Value::String(s)=>s.to_str()?.parse::<i64>().map_err(|_| super::bad())?,
            _=>return Err(super::bad()),
        };
        let combined=match op {
            1=>left|right,
            2=>left & !right,
            3=>left & right,
            _=>return Err(super::bad()),
        };
        Ok(combined.to_string())
    })?;
    lua.load(CHUNK_LEVELS).set_mode(ChunkMode::Text)
        .call::<()>((api.clone(),single.clone(),combine_flags))?;
    let tiles = lua.load(OBJECT_LISTS).set_mode(ChunkMode::Text).call::<Table>((api.clone(), single.clone()))?;
    lua.load(REGION_GRAPH).set_mode(ChunkMode::Text).call::<()>(single.clone())?;
    let region_hash=lua.create_function(|_,(x,y):(i32,i32)| Ok(y.wrapping_shl(16)^x))?;
    lua.load(REGION_DATA).set_mode(ChunkMode::Text)
        .call::<()>((api.clone(),tiles.clone(),region_hash))?;
    lua.load(OCCLUSION_DATA).set_mode(ChunkMode::Text).call::<()>((api.clone(),tiles.clone()))?;
    lua.load(SQUARE_PATHS).set_mode(ChunkMode::Text).call::<()>((
        api.clone(),
        lua.create_function(|_,value:f32| Ok(value))?,
        lua.create_function(|_,(a,b):(i64,i64)| Ok((a & b) != 0))?,
        lua.create_function(path_clip)?,
    ))?;
    lua.load(BENT_FENCES).set_mode(ChunkMode::Text).call::<()>((single.clone(),api.clone()))?;
    lua.load(BROKEN_FENCES).set_mode(ChunkMode::Text).call::<()>(api.clone())?;
    lua.load(MAP_COLLISION).set_mode(ChunkMode::Text).call::<()>(api.clone())?;
    lua.load(GRID_CONTACTS).set_mode(ChunkMode::Text).call::<()>((api.clone(),tiles.clone(),single.clone()))?;
    lua.load(ZONE_GEOMETRY).set_mode(ChunkMode::Text).call::<()>((api.clone(),single.clone()))?;
    lua.load(META_CHUNKS).set_mode(ChunkMode::Text)
        .call::<()>((api.clone(),lua.create_function(|_,n:f32| Ok(n))?))?;
    lua.load(ZONE_KINDS).set_mode(ChunkMode::Text).call::<()>((api.clone(),single.clone()))?;
    lua.load(CONTEXT_ACTIONS).set_mode(ChunkMode::Text).call::<()>(api.clone())?;
    lua.load(META_AREAS).set_mode(ChunkMode::Text).call::<()>(api.clone())?;
    lua.load(META_GRID).set_mode(ChunkMode::Text).call::<()>((api.clone(),tiles.clone()))?;
    lua.load(REGION_BUILDINGS).set_mode(ChunkMode::Text).call::<()>(api.clone())?;
    let replace_channel=lua.create_function(|_, (rgb,shift,value):(i32,u32,i32)| {
        Ok((rgb & !255i32.wrapping_shl(shift)) | value.wrapping_shl(shift))
    })?;
    lua.load(TILE_LIGHTING).set_mode(ChunkMode::Text)
        .call::<()>((tiles.clone(),single.clone(),replace_channel,api.clone()))?;
    lua.load(WATER_FLOW).set_mode(ChunkMode::Text).call::<()>((tiles.clone(),single))?;
    lua.load(SQUARES).set_mode(ChunkMode::Text).call::<()>((api, rooms, tiles))
}

const META_IDENTITIES: &str = r#"
local api,pack,unpackID,metaID=...
api.metaID=metaID
local function identity()
    local ids={makeID=pack}
    function ids.getCellX(id) local x=unpackID(id) return x end
    function ids.getCellY(id) local _,y=unpackID(id) return y end
    function ids.getIndex(id) local _,_,i=unpackID(id) return i end
    function ids.isSameCell(id,cx,cy)
        local x,y=unpackID(id)
        return x==cx and y==cy
    end
    return ids
end
RoomID,BuildingID=identity(),identity()
function api.spatialId(id)
    local exact=tonumber(id)
    if exact and math.abs(exact)<9007199254740992 then return exact end
    return id
end
local object={}
local meta={__index=object,__metatable=false}
MetaObject={}
function MetaObject.new(kind,x,y,room)
    return setmetatable({type=kind,x=x,y=y,def=room,used=false},meta)
end
function object:getRoom() return self.def end
function object:getUsed() return self.used end
function object:setUsed(v) self.used=v==true end
function object:getX() return self.x end
function object:getY() return self.y end
function object:getType() return self.type end
Trigger={}
function Trigger.new(def,range,exclusion,kind)
    local v={def=def,triggerRange=range,zombieExclusionRange=exclusion,type=kind,triggered=false,data={}}
    function v:getModData() return self.data end
    return v
end
"#;

const FOOTPRINTS: &str = r#"
local single,api=...
local abs,min,max,floor=math.abs,math.min,math.max,math.floor
local rect,room,building={},{},{}
local rmt={__index=rect,__metatable=false}
local dmt={__index=room,__metatable=false}
local bmt={__index=building,__metatable=false}
local private=setmetatable({},{__mode='k'})
function api.detachedDefinition(v) return private[v]~=nil end
local function owned(v)
    private[v]={}
    return v
end
function rect:set(x,y,w,h)
    self.x,self.y,self.w,self.h=x,y,w,h
    return self
end
function rect:getX() return self.x end
function rect:getY() return self.y end
function rect:getX2() return self.x+self.w end
function rect:getY2() return self.y+self.h end
function rect:getW() return self.w end
function rect:getH() return self.h end
function rect:contains(x,y)
    return self.x<=x and self.y<=y and x<self.x+self.w and y<self.y+self.h
end
function rect:getClosestPoint(x,y,out)
    local a,b=self.x+0.5,self.y+0.5
    local c,d=self.x+self.w-0.5,self.y+self.h-0.5
    if (self.w==1 and self.h==1) or self:contains(x,y) then
        if self:contains(x,y) then a,b=floor(x)+0.5,floor(y)+0.5 end
        out:set(a,b)
        return single((x-a)^2+(y-b)^2)
    end
    local best=3.4028234663852886e38
    local function consider(u,v,vertical)
        local dist=(x-u)^2+(y-v)^2
        if dist<best then
            best=single(dist)
            if vertical then v=(v<0 and math.ceil(v) or floor(v))+0.5
            else u=(u<0 and math.ceil(u) or floor(u))+0.5 end
            out:set(u,v)
        end
    end
    if self.w>1 then
        local u=max(a,min(c,x))
        consider(u,b,false)
        consider(u,d,false)
    end
    if self.h>1 then
        local v=max(b,min(d,y))
        consider(c,v,true)
        consider(a,v,true)
    end
    return best
end
local function expand(self,r)
    local right,bottom=r:getX2(),r:getY2()
    self.x=min(self.x or r.x,r.x)
    self.y=min(self.y or r.y,r.y)
    self.x2=max(self.x2 or right,right)
    self.y2=max(self.y2 or bottom,bottom)
end
function room:getX() return self.x end
function room:getY() return self.y end
function room:getZ() return self.level end
function room:getW() return self.x2-self.x end
function room:getH() return self.y2-self.y end
function room:getX2() return self.x2 end
function room:getY2() return self.y2 end
function room:getName() return self.name end
function room:getID() return api.spatialId(self.id) end
function room:getIDString() return self.id end
function room:getArea() return self.area end
function room:getBuilding() return self.building end
function room:getRects() return self.rects end
-- Local definition flags follow the signed string ID, including
-- identifiers that cannot be represented by a Lua double.
local roomFlags,buildingFlags={},{}
local function state(map,def)
    if private[def] then return private[def] end
    local key=def.id
    if not key or key=='-1' then key=def end
    if not map[key] then map[key]={} end
    return map[key]
end
local function flag(methods,map,key,mutable)
    methods['is'..key]=function(self) return state(map,self)[key]==true end
    if mutable then
        methods['set'..key]=function(self,value) state(map,self)[key]=value==true end
    end
end
flag(room,roomFlags,'Explored',true)
flag(room,roomFlags,'RoofFixed',true)
flag(room,roomFlags,'UserDefined',false)
function room:getObjects()
    local data=state(roomFlags,self)
    if not data.objects then data.objects=self.objects or ArrayList.new() end
    self.objects=data.objects
    return data.objects
end
room.getMetaObjects=room.getObjects
flag(building,buildingFlags,'Alarmed',true)
flag(building,buildingFlags,'UserDefined',true)
flag(building,buildingFlags,'HasBeenVisited',true)
function room:getProceduralSpawnedContainer()
    local data=state(roomFlags,self)
    if not data.spawned then data.spawned=HashMap.new() end
    return data.spawned
end
function room:isShop()
    return self.name~=nil and ItemPickerJava~=nil and ItemPickerJava.isShop~=nil
        and ItemPickerJava.isShop(self.name,nil)==true
end
function room:getIsoRoom()
    if private[self] then return private[self].view end
    if api.retainedRoom then return api.retainedRoom(self.id) end
end
function api.attachDefinitionView(def,room)
    if private[def] then private[def].view=room end
end
local nursery={furniture_bedding_01_36=true,furniture_bedding_01_38=true,
    walls_decoration_01_50=true,walls_decoration_01_51=true,
    location_community_school_01_62=true,location_community_school_01_63=true}
for i=12,15 do nursery['furniture_seating_indoor_02_'..i]=true end
for i=63,71 do nursery['floors_rugs_01_'..i]=true end
function room:isKidsRoom()
    if self.name=='kidsbedroom' then return true end
    if self.building and self.building:getRoomsNumber()>500 then return false end
    for _,sq in ipairs(api.scopedBox(self,self.x,self.y,self.x2,self.y2,self.level,self.level)) do
        local list=sq:getObjects()
        for i=0,list:size()-1 do
            local obj=list:get(i)
            local sprite=obj and obj.getSprite and obj:getSprite()
            local name=sprite and (sprite.name or sprite.getName and sprite:getName())
            if name and nursery[name] then return true end
        end
    end
    return false
end
local function collect(def,predicate,found)
    for _,r in ipairs(def.spans) do
        for _,sq in ipairs(api.scopedBox(def,r.x,r.y,r.x+r.w,r.y+r.h,def.level,def.level)) do
            if not predicate or predicate(sq) then found[#found+1]=sq end
        end
    end
end
local function choose(list)
    if #list>0 then return list[ZombRand(#list)+1] end
end
function room:getRandomSquare(test)
    local found={}
    if type(test)=='table' then
        local obj=test
        test=function(sq) return obj:test(sq) end
    end
    collect(self,test,found)
    return choose(found)
end
local function vacant(sq) return sq:isFree(false) end
local function unoccupied(sq) return sq:isFree(true) end
local function bare(sq)
    return vacant(sq) and sq:getObjects():size()<2 and not sq:HasStairs() and sq:hasFloor()
end
function room:getFreeSquare() return self:getRandomSquare(vacant) end
function room:getFreeUnoccupiedSquare() return self:getRandomSquare(unoccupied) end
function room:getExtraFreeSquare() return self:getRandomSquare(bare) end
function room:isEmptyOutside() return self.name:lower()=='emptyoutside' end
function building:isRural()
    local sq=api.scopedSquare(self,self.x,self.y,0)
    if not sq then return false end
    return sq:isRural()
end
function room:contains(x,y)
    for _,r in ipairs(self.spans) do if r:contains(x,y) then return true end end
    return false
end
function room:isInside(x,y,z) return self.level==z and self:contains(x,y) end
function room:getRoomRect(x,y,z)
    for _,r in ipairs(self.spans) do
        if r.x<=x and r.y<=y and x<=r:getX2() and y<=r:getY2() then return r end
    end
end
function room:intersects(x,y,w,h)
    for _,r in ipairs(self.spans) do
        if x+w>r.x and x<r:getX2() and y+h>r.y and y<r:getY2() then return true end
    end
    return false
end
function room:getAreaOverlapping(x,y,w,h)
    if type(x)=='table' then x,y,w,h=x.wx*8,x.wy*8,8,8 end
    local total=0
    for _,r in ipairs(self.spans) do
        local dx=min(r:getX2(),x+w)-max(r.x,x)
        local dy=min(r:getY2(),y+h)-max(r.y,y)
        if dx>0 and dy>0 then total=total+dx*dy end
    end
    return total>0 and single(total/self.area) or 0
end
function room:overlaps(other)
    for _,r in ipairs(other.spans) do
        if self:getAreaOverlapping(r.x,r.y,r.w,r.h)>0 then return true end
    end
    return false
end
function room:isAdjacent(x,y,w,h)
    if type(x)~='table' then return self:intersects(x-1,y-1,w+2,h+2) end
    for _,r in ipairs(x.spans) do
        if self:isAdjacent(r.x,r.y,r.w,r.h) then return true end
    end
    return false
end
function room:getClosestPoint(x,y,out)
    local best=3.4028234663852886e38
    local point={set=function(self,a,b) self.x,self.y=a,b end}
    for _,r in ipairs(self.spans) do
        local dist=r:getClosestPoint(x,y,point)
        if dist<best then best=dist; out:set(point.x,point.y) end
        if dist<=0.5 then break end
    end
    return best
end
for _,name in ipairs({'getX','getY','getX2','getY2','getW','getH','getID','getIDString','getArea'}) do
    building[name]=room[name]
end
function building:getRooms() return self.rooms end
function building:getFirstRoom() if not self.rooms:isEmpty() then return self.rooms:get(0) end end
function building:getRoomsNumber() return self.rooms:size() end
function building:getArea()
    local n=0
    for i=0,self.rooms:size()-1 do n=n+self.rooms:get(i):getArea() end
    return n
end
function building:getEmptyOutside()
    if not self.emptyoutside then self.emptyoutside=ArrayList.new() end
    return self.emptyoutside
end
function building:isEntirelyEmptyOutside()
    return self.rooms:isEmpty() and not self:getEmptyOutside():isEmpty()
end
function building:getTable()
    local data=state(buildingFlags,self)
    if not data.table then data.table={} end
    return data.table
end
function building:isAllExplored()
    for _,def in ipairs(self.defs) do if not def:isExplored() then return false end end
    return true
end
function building:setAllExplored(value)
    for _,def in ipairs(self.defs) do def:setExplored(value) end
end
function building:isResidential() return self:containsRoom('bedroom') end
function building:isShop()
    for _,def in ipairs(self.defs) do if def:isShop() then return true end end
    return false
end
function building:isBasement() return #self.defs>0 and self.defs[1].level<0 end
function building:resetMinMaxLevel() self.minLevel,self.maxLevel=100,-100 end
function building:getMinLevel()
    if self.minLevel==100 then
        for _,def in ipairs(self.defs) do self.minLevel=min(self.minLevel,def.level) end
    end
    return self.minLevel
end
function building:getMaxLevel()
    if self.maxLevel==-100 then
        for _,def in ipairs(self.defs) do self.maxLevel=max(self.maxLevel,def.level) end
    end
    return self.maxLevel
end
function building:getClosestPoint(x,y,out)
    local best=3.4028234663852886e38
    local tmp={set=function(p,a,b) p.x,p.y=a,b end}
    for _,r in ipairs(self.defs) do
        local dist=r:getClosestPoint(x,y,tmp)
        if dist<best then best=dist out:set(tmp.x,tmp.y) end
        if dist<=0.5 then break end
    end
    return best
end
function building:getSquares()
    local list=ArrayList.new()
    for _,sq in ipairs(api.scopedBox(self,self.x-1,self.y-1,self.x2+1,self.y2+1,-32,30)) do
        list:add(sq)
    end
    return list
end
function building:getObjects()
    local list,squares=ArrayList.new(),self:getSquares()
    for i=0,squares:size()-1 do
        local objects=squares:get(i):getObjects()
        for j=0,objects:size()-1 do
            local obj=objects:get(j)
            if obj then list:add(obj) end
        end
    end
    return list
end
function building:getFreeSquareInRoom()
    local found={}
    for _,def in ipairs(self.defs) do collect(def,vacant,found) end
    return choose(found)
end
function building:getRandomRoom(area,noKids)
    if #self.defs==0 then return nil end
    area=area or 0
    local def=choose(self.defs)
    if area>0 and def.area>=area and not (noKids and def:isKidsRoom()) then return def end
    for _=1,21 do
        def=choose(self.defs)
        if def.area>=area and not (noKids and def:isKidsRoom()) then break end
    end
    return def
end
-- Projections of the same building share the VM's own construction
-- draw and counter. Neither value is a persisted building key.
local buildingKeys={}
local function keyState(def)
    if private[def] then return private[def] end
    local state=buildingKeys[def.id]
    if not state then
        state={code=ZombRand(100000000),spawned=0}
        buildingKeys[def.id]=state
    end
    return state
end
local function keyInteger(n)
    assert(type(n)=='number' and n%1==0 and n>=-2147483648 and n<=2147483647)
    return n
end
function building:getKeyId() return keyState(self).code end
function building:setKeyId(n) keyState(self).code=keyInteger(n) end
function building:getKeySpawned() return keyState(self).spawned end
function building:setKeySpawned(n) keyState(self).spawned=keyInteger(n) end
function building:containsRoom(name)
    for _,r in ipairs(self.defs) do if r.name==name then return true end end
    return false
end
function building:getRoom(name,noKids)
    local key=name:lower()
    for _,r in ipairs(self.defs) do
        if r.name:lower()==key and not (noKids and r:isKidsRoom()) then return r end
    end
end
function building:getChunkX() return floor(self.x/8) end
function building:getChunkY() return floor(self.y/8) end
function building:getCellX() return floor(self.x/256) end
function building:getCellY() return floor(self.y/256) end
function building:getCellX2() return floor((self.x2-1)/256) end
function building:getCellY2() return floor((self.y2-1)/256) end
function building:containsXYZ(x,y,z) return self:intersects(x,y,1,1,z) end
function building:intersects(x,y,w,h,z)
    for _,r in ipairs(self.defs) do
        if r.level==z and r:intersects(x,y,w,h) then return true end
    end
    return false
end
function building:overlapsChunk(cx,cy)
    for _,r in ipairs(self.defs) do
        if r:intersects(cx*8,cy*8,8,8) then return true end
    end
    return false
end
local function compare(a,b,ignoreZ,rule)
    for _,left in ipairs(a.defs) do
        for _,right in ipairs(b.defs) do
            if (ignoreZ or left.level==right.level) and rule(left,right) then return true end
        end
    end
    return false
end
function building:isAdjacent(x,y,w,h,z)
    if type(x)=='table' then return compare(self,x,y,room.isAdjacent) end
    for _,r in ipairs(self.defs) do
        if r.level==z and r:isAdjacent(x,y,w,h) then return true end
    end
    return false
end
function building:overlaps(other,ignoreZ) return compare(self,other,ignoreZ,room.overlaps) end
RoomRect={}
RoomDef={RoomRect=RoomRect}
BuildingDef={}
function RoomRect.new(x,y,w,h) return setmetatable({},rmt):set(x or 0,y or 0,w or 0,h or 0) end
function RoomDef.new(id,name)
    if type(id)=='number' then
        assert(math.abs(id)<9007199254740992 and id%1==0,'imprecise room identifier')
        id=string.format('%.0f',id)
    end
    if id then RoomID.getIndex(id) end
    return owned(setmetatable({id=id or '0',name=name or '',level=0,spawnCount=-1,
        x=100000,y=100000,x2=-10000,y2=-10000,
        rects=ArrayList.new(),spans={},area=0,objects=ArrayList.new()},dmt))
end
function BuildingDef.new(user)
    local v=owned(setmetatable({id='0',rooms=ArrayList.new(),emptyoutside=ArrayList.new(),
        defs={},area=0,x=10000000,y=10000000,x2=-10000000,y2=-10000000,lootRespawnHour=-1,
        alarmDecay=10000000,collapseRectX=-1,collapseRectY=-1,collapseRectX2=-1,collapseRectY2=-1},bmt))
    private[v].code,private[v].spawned=ZombRand(100000000),0
    v:setUserDefined(user==true)
    v:resetMinMaxLevel()
    return v
end
function api.newRegionRoom()
    local def=RoomDef.new(0,'')
    private[def].UserDefined=true
    def:setExplored(true)
    return def
end
function room:setName(name) if private[self] and self.name~=nil then self.name=name end end
function room:setBuilding(def)
    if private[self] and (def==nil or private[def] and def.rooms) then self.building=def end
end
function room:CalculateBounds()
    if not private[self] then return end
    self.x,self.y,self.x2,self.y2,self.area=10000000,10000000,-1000000,-1000000,0
    self.spans={}
    for i=0,self.rects:size()-1 do
        local r=self.rects:get(i)
        self.spans[i+1]=r
        expand(self,r)
        self.area=self.area+r:getW()*r:getH()
    end
end
local function minimum(def,x,y)
    for i=0,def.rects:size()-1 do
        local r=def.rects:get(i)
        if r.x<=x and r.y<y then x,y=r.x,r.y end
    end
    return x,y
end
function room:calculateMetaID(cx,cy)
    local x,y=minimum(self,2147483647,2147483647)
    return api.metaID(x,y,self.level,cx,cy)
end
function building:calculateMetaID(cx,cy)
    local x,y,z=2147483647,2147483647,2147483647
    local rooms=self.rooms:isEmpty() and self:getEmptyOutside() or self.rooms
    for i=0,rooms:size()-1 do
        local def=rooms:get(i)
        if def.level<=z then
            if def.level<z then x,y=2147483647,2147483647 end
            x,y=minimum(def,x,y)
            z=def.level
        end
    end
    return api.metaID(x,y,z,cx,cy)
end
function room:offset(dx,dy)
    if not private[self] then return end
    self.x,self.y,self.x2,self.y2=self.x+dx,self.y+dy,self.x2+dx,self.y2+dy
    for i=0,self.rects:size()-1 do
        local r=self.rects:get(i)
        r.x,r.y=r.x+dx,r.y+dy
    end
end
function room:copyFrom(source)
    if not private[self] or self==source then return end
    self:setExplored(source:isExplored())
    self:setRoofFixed(source:isRoofFixed())
    for _,key in ipairs({'doneSpawn','indoorZombies','spawnCount','lightsActive','level','name'}) do
        self[key]=source[key]
    end
    local containers=self:getProceduralSpawnedContainer()
    containers:clear()
    containers:putAll(source:getProceduralSpawnedContainer())
    local spans=source:getRects()
    for i=0,spans:size()-1 do
        local r=spans:get(i)
        self.rects:add(RoomRect.new(r.x,r.y,r.w,r.h))
    end
    self:CalculateBounds()
end
function room:forEachChunk(consumer)
    local seen={}
    local chunks={}
    for i=0,self.rects:size()-1 do
        local r=self.rects:get(i)
        for _,chunk in ipairs(api.scopedChunks(self,r.x,r.y,r:getX2(),r:getY2())) do
            if not seen[chunk] then seen[chunk]=true chunks[#chunks+1]=chunk end
        end
    end
    for _,chunk in ipairs(chunks) do
        if type(consumer)=='function' then consumer(self,chunk) else consumer:accept(self,chunk) end
    end
end
function room:refreshSquares()
    local view=self:getIsoRoom()
    if view and view.refreshSquares then view:refreshSquares() end
end
function building:refreshSquares()
    for i=0,self.rooms:size()-1 do self.rooms:get(i):refreshSquares() end
end
function building:recalculate()
    local items=self.items or ArrayList.new()
    local types=self.itemTypes or HashSet.new()
    items:clear()
    types:clear()
    local count=0
    for i=0,self.rooms:size()-1 do
        local r=self.rooms:get(i):getIsoRoom()
        local containers=r and (r.containers or r.getContainer and r:getContainer())
        if containers then
for j=0,containers:size()-1 do
    local list=containers:get(j):getItems()
    for k=0,list:size()-1 do
        local item=list:get(k)
        items:add(item)
        types:add(item:getFullType())
        if item:IsFood() then count=count+1 end
    end
end
        end
    end
    self.food,self.items,self.itemTypes=count,items,types
end
function building:getZone() return self.zone end
function building:getRoofRoomID(level)
    assert(type(level)=='number' and level%1==0 and level>=-32 and level<32,'invalid roof level')
    local memory=state(buildingFlags,self)
    local ids=memory.roofIds
    if not ids then ids={} memory.roofIds=ids end
    if ids[level]~=nil then return ids[level] end
    local cx,cy=math.modf(self.x/256),math.modf(self.y/256)
    local grid=api.definitionGrid(self)
    local cell=grid and grid:getCellData(cx,cy)
    local index=cell and cell.buildings:indexOf(self) or -1
    if index<0 then ids[level]=-1
    else ids[level]=RoomID.makeID(cx,cy,cell.rooms:size()+index*64+32+level) end
    return ids[level]
end
local function overlap(self,visit)
    local grid=api.definitionGrid(self)
    if not grid then return false end
    local seen={}
    for _,rows in ipairs({self.rooms,self:getEmptyOutside()}) do
        for i=0,rows:size()-1 do
local spans=rows:get(i):getRects()
for j=0,spans:size()-1 do
    local r=spans:get(j)
    local x,y=math.modf((r.x-1)/8),math.modf((r.y-1)/8)
    local x2,y2=math.modf(r:getX2()/8),math.modf(r:getY2()/8)
    for cy=y,y2 do for cx=x,x2 do
        local key=cx..','..cy
        if not seen[key] then
            seen[key]=true
            local result=visit(api.gridChunk(grid,cx,cy),cx,cy)
            if result~=nil then return result end
        end
    end end
end
        end
    end
    return false
end
function room:setInvalidateCacheForAllChunks(player,mask)
    self:forEachChunk(function(_,chunk) chunk:getRenderLevels(player):invalidateAll(mask) end)
end
local function invalidateOverlap(self,player,mask,minLevel)
    local grid=api.definitionGrid(self)
    local cell=grid and api.terrainOwner(grid)
    local map=cell and cell:getChunkMap(player)
    overlap(self,function(chunk,x,y)
        if map then chunk=map:getChunk(x-map:getWorldXMin(),y-map:getWorldYMin()) end
        if chunk then
local levels=chunk:getRenderLevels(player)
if minLevel then
    for z=math.max(minLevel,chunk:getMinLevel()),chunk:getMaxLevel() do levels:invalidateLevel(z,mask) end
else levels:invalidateAll(mask) end
        end
    end)
end
function building:setInvalidateCacheForAllChunks(player,mask) invalidateOverlap(self,player,mask) end
function building:invalidateOverlappedChunkLevelsAbove(player,minLevel,mask)
    invalidateOverlap(self,player,mask,minLevel)
end
function building:isAnyChunkNewlyLoaded()
    return overlap(self,function(chunk)
        if not chunk then return false end
        if chunk:isNewChunk() then return true end
    end)
end
function building:isFullyStreamedIn()
    local any=false
    for _,defs in ipairs({self.rooms,self:getEmptyOutside()}) do
        for i=0,defs:size()-1 do
            local spans=defs:get(i):getRects()
            for j=0,spans:size()-1 do
                local r=spans:get(j)
                local left,top=math.modf((r.x-1)/8),math.modf((r.y-1)/8)
                local right,bottom=math.modf(r:getX2()/8),math.modf(r:getY2()/8)
                local chunks=api.scopedChunks(self,left*8,top*8,(right+1)*8,(bottom+1)*8)
                if #chunks~=(right-left+1)*(bottom-top+1) then return false end
                any=true
            end
        end
    end
    return any
end
function room:Dispose()
    if not private[self] then return end
    self.building=nil
    self.rects:clear()
    self.spans={}
    self:getObjects():clear()
    self:getProceduralSpawnedContainer():clear()
end
function building:CalculateBounds(out)
    if not private[self] then return end
    local all=out or ArrayList.new()
    all:clear()
    self.x,self.y,self.x2,self.y2=2147483647,2147483647,-2147483648,-2147483648
    self.defs={}
    self.area=0
    for _,rows in ipairs({self.rooms,self:getEmptyOutside()}) do
        for i=0,rows:size()-1 do
            local def=rows:get(i)
            if rows==self.rooms then
                self.defs[#self.defs+1]=def
                self.area=self.area+def:getArea()
            end
            all:add(def)
            local spans=def:getRects()
            for j=0,spans:size()-1 do expand(self,spans:get(j)) end
        end
    end
    self:resetMinMaxLevel()
    self.collapseRectX,self.collapseRectY,self.collapseRectX2,self.collapseRectY2=-1,-1,-1,-1
end
function building:addRoomsOf(source,out)
    if not private[self] or not private[source] or source==self then return end
    for _,key in ipairs({'rooms','emptyoutside'}) do
        local src=source[key]
        for i=0,src:size()-1 do if not private[src:get(i)] then return end end
    end
    for _,key in ipairs({'rooms','emptyoutside'}) do
        local src=source[key]
        for i=0,src:size()-1 do
            local def=src:get(i)
            def.building=self
            self[key]:add(def)
        end
    end
    self:CalculateBounds(out)
    source:resetMinMaxLevel()
end
function building:calculateCollapseRect()
    if self.collapseRectX2 and self.collapseRectX2~=-1 then return end
    local shift=(self:getMaxLevel()+1)*3
    local a,b=min(self.x,self.x2,self.x-shift),min(self.y,self.y2,self.y-shift)
    local c,d=max(self.x,self.x2,self.x2-shift),max(self.y,self.y2,self.y2-shift)
    if self.collapseRectX and self.collapseRectX~=-1 then
        a,b=min(a,self.collapseRectX),min(b,self.collapseRectY)
        c,d=max(c,a),max(d,b)
    end
    self.collapseRectX,self.collapseRectY,self.collapseRectX2,self.collapseRectY2=a,b,c-1,d-1
end
function building:Dispose()
    if not private[self] then return end
    for i=0,self.rooms:size()-1 do self.rooms:get(i):Dispose() end
    self:getEmptyOutside():clear()
    self.rooms:clear()
    self.defs={}
    self:resetMinMaxLevel()
end
return function(data)
    local b,selected
    if data.buildingId then
        b=setmetatable({id=data.buildingId,rooms=ArrayList.new(),defs={},area=0},bmt)
        b:resetMinMaxLevel()
    end
    for _,entry in ipairs(data) do
        local def=setmetatable({id=entry.id,name=entry.name,level=entry[1][5],
            rects=ArrayList.new(),spans={},area=0,building=b},dmt)
        for _,v in ipairs(entry) do
            local r=setmetatable({},rmt):set(v[1],v[2],v[3],v[4])
            def.rects:add(r)
            def.spans[#def.spans+1]=r
            def.area=def.area+r.w*r.h
            expand(def,r)
        end
        if b then
            expand(b,def)
            b.area=b.area+def.area
            b.rooms:add(def)
            b.defs[#b.defs+1]=def
        end
        if entry.id==data.roomId then selected=def end
    end
    return selected,b
end
"#;

// Retain only the callback's actual objects. Empty slots before a known index
// are unobserved records, not substitute objects or collision information.
// Script-local per-player spatial caches. No framebuffer, texture,
// device, camera or host-world ownership is transferred to Lua.
const CHUNK_LEVELS: &str = r#"
local api,single,flags=...
local dedicated=isServer()
local cacheNames={
    AnimatedAttachments='animatedAttachments',Corpses='corpseSquares',CutawayWindowFrames='cutawayWindowFrames',
    Flies='fliesSquares',Items='itemSquares',Puddles='puddleSquares',TranslucentFloor='translucentFloor',
    TranslucentNonFloor='translucentNonFloor',Water='waterSquares',WaterShore='waterShoreSquares',
    WaterAttach='waterAttachSquares'
}
local class={clearCachedSquares=true}
FBORenderLevels=class
local levels,pair={},{}
local levelMeta,pairMeta={__index=levels,__metatable=false},{__index=pair,__metatable=false}
function class.getTextureScale(zoom)
    local debug=DebugOptions and DebugOptions.instance
    local option=debug and debug.fboRenderChunk and debug.fboRenderChunk.highResChunkTextures
    if option and option:getValue() and single(zoom)<0.75 then return 2 end
    return 1
end
function class.calculateMinLevel(z) return math.floor(z/2)*2 end
function class.extraHeightForJumboTrees(low,high)
    if low~=0 or high>1 then return 0 end
    return high==1 and 96 or 288
end
local function textureSpan(pixels,zoom)
    local span=math.ceil(pixels)*class.getTextureScale(zoom)
    local n=1
    while n<span and n<2147483648 do n=n*2 end
    return n
end
-- For the isometric projection x=64(x-y), y=32(x+y)-192z.
function class.calculateTextureWidthForLevels(low,high,zoom)
    return textureSpan(8*128,zoom)
end
function class.calculateTextureHeightForLevels(low,high,zoom)
    return textureSpan(8*64+192*math.abs(high-low+1)+class.extraHeightForJumboTrees(low,high),zoom)
end
local function zoomInfo() return {dirty=false,dirtyFlags='0'} end
local function newPair(minLevel)
    local t=setmetatable({minLevel=minLevel,zoomInfo={zoomInfo(),zoomInfo()},
        delayedLoading=false,onScreen=false,renderedSquareCount=0},pairMeta)
    for _,key in pairs(cacheNames) do t[key]=ArrayList.new() end
    return t
end
function pair:getZoomInfo(zoom) return self.zoomInfo[class.getTextureScale(zoom)] end
function pair:isDirty(zoom) return self:getZoomInfo(zoom).dirty end
function pair:setDirty(mask)
    for _,row in ipairs(self.zoomInfo) do
        row.dirtyFlags=flags(row.dirtyFlags,mask,1)
        row.dirty=true
    end
end
function pair:clearDirty(a,b)
    local row=self:getZoomInfo(b or a)
    row.dirtyFlags=b and flags(row.dirtyFlags,a,2) or '0'
    row.dirty=row.dirtyFlags~='0'
end
function pair:invalidate(mask)
    self:setDirty(mask)
    if class.clearCachedSquares then
        for name,key in pairs(cacheNames) do
if name:sub(1,5)~='Water' then self[key]:clear() end
        end
    end
end
local function snow(chunk) return {chunk=chunk,adjacentChunkLoadedCounter=-1} end
function class.new(playerIndex,chunk)
    assert(playerIndex>=0 and playerIndex<4 and playerIndex%1==0,'invalid player index')
    local t=setmetatable({playerIndex=playerIndex,chunk=chunk,fbos={},treeSquares=ArrayList.new(),
        snowLevelZero=snow(chunk),snowLevelNotZero=snow(chunk),adjacentChunkLoadedCounter=0,
        prevMinZ=2147483647,prevMaxZ=-2147483648},levelMeta)
    for i=0,31 do t.fbos[i]=newPair(i*2-32) end
    return t
end
function levels:getPlayerIndex() return self.playerIndex end
function levels:getChunk() return self.chunk end
function levels:indexForLevel(z) return (class.calculateMinLevel(z)+32)/2 end
function levels:getNLevels(z) return assert(self.fbos[self:indexForLevel(z)],'invalid level') end
function levels:getMinLevel(z) return math.max(self:getNLevels(z).minLevel,self.chunk:getMinLevel()) end
function levels:getMaxLevel(z) return math.min(self:getNLevels(z).minLevel+1,self.chunk:getMaxLevel()) end
function levels:setOnScreen(z,on) self:getNLevels(z).onScreen=on==true end
function levels:isOnScreen(z) return self:getNLevels(z).onScreen end
function levels:setRenderedSquaresCount(z,n) self:getNLevels(z).renderedSquareCount=n end
function levels:getRenderedSquaresCount(z) return self:getNLevels(z).renderedSquareCount end
function levels:handleDelayedLoading(obj) self:getNLevels(obj:getSquare():getZ()).delayedLoading=true end
function levels:isDelayedLoading(z) return self:getNLevels(z).delayedLoading end
function levels:clearDelayedLoading(z) self:getNLevels(z).delayedLoading=false end
function levels:clearCachedSquares(z)
    local p=self:getNLevels(z)
    for _,key in pairs(cacheNames) do p[key]:clear() end
end
for name,key in pairs(cacheNames) do
    levels['getCachedSquares_'..name]=function(self,z) return self:getNLevels(z)[key] end
end
function levels:invalidateLevel(z,mask) self:getNLevels(z):invalidate(mask) end
function levels:invalidateAll(mask)
    for i=0,31 do self.fbos[i]:setDirty(mask) end
end
function levels:isDirty(z,a,b)
    local p=self:getNLevels(z)
    if b==nil then return p:isDirty(a) end
    local row=p:getZoomInfo(b)
    return row.dirty and flags(row.dirtyFlags,a,3)~='0'
end
function levels:clearDirty(z,a,b) self:getNLevels(z):clearDirty(a,b) end
function levels:calculateRenderBounds(low,high)
    if not high then low=class.calculateMinLevel(low); high=low+1 end
    local span=192*(high-low+1)+class.extraHeightForJumboTrees(low,high)
    if low==0 then span=math.max(span,960) end
    local x,y=self.chunk.wx*8,self.chunk.wy*8
    local cam=IsoCamera.cameras:get(self.playerIndex)
    local zoom=cam.zoom>0 and cam.zoom or 1
    self.renderW=single(1024/zoom)
    self.renderH=single((512+span)/zoom)
    self.renderX=single(single(single(IsoUtils.XToScreen(x,y,low,0)-cam:getOffX())/zoom)-single(self.renderW/2))
    self.renderY=single(single(single(IsoUtils.YToScreen(x,y,low,0)-span)-cam:getOffY())/zoom)
end
function levels:calculateOnScreen(z)
    self:calculateRenderBounds(z)
    local w,h=IsoCamera.getScreenWidth(self.playerIndex),IsoCamera.getScreenHeight(self.playerIndex)
    return w~=nil and h~=nil and self.renderX+self.renderW>0 and self.renderX<w
        and self.renderY+self.renderH>0 and self.renderY<h
end
function api.installLevelQueries(chunk)
    local players=setmetatable({},{__mode='k'})
    function chunk:getRenderLevels(i)
        local all=players[self]
        if not all then all={}; players[self]=all end
        if not all[i] then all[i]=class.new(i,self) end
        return all[i]
    end
    function chunk:invalidateRenderChunkLevel(z,mask)
        if dedicated or PerformanceSettings and PerformanceSettings.fboRenderChunk==false then return end
        for i=0,3 do self:getRenderLevels(i):invalidateLevel(z,mask) end
    end
    function chunk:invalidateRenderChunkLevels(mask)
        if dedicated or PerformanceSettings and PerformanceSettings.fboRenderChunk==false then return end
        for i=0,3 do self:getRenderLevels(i):invalidateAll(mask) end
    end
end
"#;
// Connectivity is maintained inside one spatial projection. IDs and
// pooled handles belong to one manager, never to a saved native map.
const REGION_BUILDINGS: &str = r#"
local api=...
local converter={}
converter.__index=converter
WorldRegionToMetaGrid=converter
local function list() return ArrayList.new() end
function converter.new(root,grid,cell)
    local localGrid=cell and api.terrainGrid(cell)
    if grid==api.metaGrid then grid=nil end
    return setmetatable({root=root or DataRoot.new(),grid=localGrid or grid or IsoMetaGrid.new(),cell=cell,
        tempBuildingList=list(),tempRooms=list(),tempRegionList=list(),worldRegions=list(),allWorldRegions=list(),
        done=HashSet.new(),added=HashSet.new(),buildingsByLevel=HashMap.new(),buildingToRegions=HashMap.new(),
        freeSquares={},dirtyChunks=list(),updateChunks=list(),dirty={},owned={}},converter)
end
local function eligible(region)
    return region:isEnclosed() and region:getRoofedPercentage()>=0.5
end
function converter:getConnectedRegions(region,out)
    local stack={region}
    while #stack>0 do
        local at=table.remove(stack)
        if not out:contains(at) then
out:add(at)
local neighbors=at:getNeighbors()
for i=neighbors:size()-1,0,-1 do
    local candidate=neighbors:get(i)
    if eligible(candidate) and not out:contains(candidate) then stack[#stack+1]=candidate end
end
        end
    end
end
function converter:getSpan(data,part,x,y,z)
    local first=x
    while x<8 and self.freeSquares[x+y*8] and data:getSquare(x,y,z)>0 do x=x+1 end
    return x-first
end
function converter:addRoomRect(room,part,x,y,z)
    local data=part:getDataChunk()
    local width=self:getSpan(data,part,x,y,z)
    local bottom=y+1
    while bottom<8 and self:getSpan(data,part,x,bottom,z)>=width do bottom=bottom+1 end
    local rect=RoomDef.RoomRect.new(data:getChunkX()*8+x,data:getChunkY()*8+y,width,bottom-y)
    room:getRects():add(rect)
    return rect
end
function converter:regionToRoomDef(region)
    local room=api.newRegionRoom()
    local parts=region:getDebugIsoChunkRegionCopy()
    local z
    for i=0,parts:size()-1 do
        local part=parts:get(i)
        local data=part:getDataChunk()
        z=z or part:getzLayer()
        local free=self.freeSquares
        for offset=0,63 do
local x,y=offset%8,math.floor(offset/8)
free[offset]=data:getSquare(x,y,z)>0 and data:getIsoChunkRegion(x,y,z)==part
        end
        -- Greedy horizontal spans form rectangles in row-major order inside each chunk.
        for offset=0,63 do
if free[offset] then
    local x,y=offset%8,math.floor(offset/8)
    local rect=self:addRoomRect(room,part,x,y,z)
    for row=y,y+rect:getH()-1 do
        for col=x,x+rect:getW()-1 do free[col+row*8]=nil end
    end
end
        end
    end
    room.level=z or 2147483647
    return room
end
function converter:regionToBuildingDef(region,done,added)
    done,added=done or self.done,added or self.added
    local building=BuildingDef.new(true)
    self.owned[building]=true
    local members=list()
    self.buildingToRegions:put(building,members)
    local connected=self.tempRegionList
    connected:clear()
    self:getConnectedRegions(region,connected)
    for i=0,connected:size()-1 do
        local candidate=connected:get(i)
        if not done:contains(candidate) then
done:add(candidate)
local assigned=candidate:getBuildingDef()
if eligible(candidate) and (not assigned or not added:contains(assigned)) then
    local room=self:regionToRoomDef(candidate)
    room:setBuilding(building)
    room:CalculateBounds()
    building:getRooms():add(room)
    candidate:setBuildingDef(building)
    members:add(candidate)
    self.allWorldRegions:add(candidate)
end
        end
    end
    building:CalculateBounds(self.tempRooms)
    return building
end
function converter:createBuildingsFromRegions(x,y,done,added,levels)
    done,added,levels=done or self.done,added or self.added,levels or self.buildingsByLevel
    self.root:getIsoWorldRegionsInCell(x,y,self.worldRegions)
    for i=0,self.worldRegions:size()-1 do
        local region=self.worldRegions:get(i)
        local assigned=region:getBuildingDef()
        if eligible(region) and not done:contains(region) and not (assigned and added:contains(assigned)) then
local b=self:regionToBuildingDef(region,done,added)
local z=b:getMinLevel()
local buildings=levels:get(z)
if not buildings then buildings=list() levels:put(z,buildings) end
buildings:add(b)
added:add(b)
        end
    end
end
function converter:assignBuildingToRegions(regions,building)
    for i=0,regions:size()-1 do
        local r=regions:get(i)
        r:setBuildingDef(building)
        if building then
if not self.allWorldRegions:contains(r) then self.allWorldRegions:add(r) end
self.buildingToRegions:get(building):add(r)
        else self.allWorldRegions:remove(r) end
    end
end
function converter:releaseRooms(rooms)
    for i=0,rooms:size()-1 do
        local room=rooms:get(i)
        if api.detachedDefinition(room) then
room:getRects():clear()
room:setBuilding(nil)
room:Dispose()
        end
    end
    rooms:clear()
end
function converter:discardBuilding(building,release)
    if not self.owned[building] then return end
    local members=self.buildingToRegions:get(building)
    if members then
        self:assignBuildingToRegions(members,nil)
        members:clear()
        self.buildingToRegions:remove(building)
    end
    for _,rooms in ipairs({building:getRooms(),building:getEmptyOutside()}) do
        if release then self:releaseRooms(rooms) else rooms:clear() end
    end
    building:resetMinMaxLevel()
    building:Dispose()
    self.owned[building]=nil
end
local function touching(a,b) return a:isAdjacent(b,true) or a:overlaps(b,true) end
function converter:isAdjacentToOrOverlappingAPredefinedBuilding(building)
    local candidates=self.tempBuildingList
    candidates:clear()
    self.grid:getBuildingsIntersecting(building.x-1,building.y-1,building.x2-building.x+2,building.y2-building.y+2,candidates)
    for i=0,candidates:size()-1 do
        local other=candidates:get(i)
        if building~=other and building:isBasement()==other:isBasement() and not other:isUserDefined()
and touching(building,other) then return true end
    end
    return false
end
function converter:combineBuildingLevels(building,levels)
    levels=levels or self.buildingsByLevel
    for z=building:getMaxLevel()+1,31 do
        local buildings=levels:get(z)
        if buildings then
for i=buildings:size()-1,0,-1 do
    local other=buildings:get(i)
    assert(other~=building,'building is in two levels')
    if touching(building,other) then
        building:addRoomsOf(other,self.tempRooms)
        local members=self.buildingToRegions:get(other)
        self:assignBuildingToRegions(members,building)
        members:clear()
        self:discardBuilding(other,false)
        building:resetMinMaxLevel()
        buildings:remove(i)
    end
end
        end
    end
end
function converter:markChunkDirty(x,y)
    local key=x..','..y
    if self.dirty[key] then return end
    local loc=Location.new(x,y,0)
    self.dirty[key]=loc
    self.dirtyChunks:add(loc)
end
function converter:markRegionChunksDirty(region)
    local parts=region:getChunkRegions()
    for i=0,parts:size()-1 do
        local data=parts:get(i):getDataChunk()
        self:markChunkDirty(data:getChunkX(),data:getChunkY())
    end
end
function converter:markBuildingChunksDirty(building)
    for _,rooms in ipairs({building:getRooms(),building:getEmptyOutside()}) do
        for i=0,rooms:size()-1 do
local rects=rooms:get(i):getRects()
for j=0,rects:size()-1 do
    local r=rects:get(j)
    for cy=math.modf((r:getY()-1)/8),math.modf(r:getY2()/8) do
        for cx=math.modf((r:getX()-1)/8),math.modf(r:getX2()/8) do
            self:markChunkDirty(cx,cy)
        end
    end
end
        end
    end
end
function converter:chunkIsDirty(chunk) return self.dirty[chunk.wx..','..chunk.wy]~=nil end
function converter:forEachSquare(visitor)
    for i=0,self.updateChunks:size()-1 do
        local chunk=self.updateChunks:get(i)
        for z=chunk:getMinLevel(),chunk:getMaxLevel() do
local squares=chunk:getSquaresForLevel(z)
if squares then
    for j=1,64 do
        local sq=squares[j]
        if sq then
            if type(visitor)=='function' then visitor(sq) else visitor:accept(sq) end
        end
    end
end
        end
    end
end

local function rekey(views)
    local old={}
    local it=views:values():iterator()
    while it:hasNext() do old[#old+1]=it:next() end
    views:clear()
    for _,view in ipairs(old) do
        if view.def then views:put(view.def.id,view) end
    end
end
function converter:recalculateBuildingAndRoomIDs(meta)
    local cx,cy=meta:getX(),meta:getY()
    meta.rooms:clear()
    for i=0,meta.roomList:size()-1 do
        local room=meta.roomList:get(i)
        room.id=RoomID.makeID(cx,cy,i)
        meta.rooms:put(room.id,room)
    end
    for i=0,meta.buildings:size()-1 do meta.buildings:get(i).id=BuildingID.makeID(cx,cy,i) end
    rekey(meta.isoBuildings)
    rekey(meta.isoRooms)
end
function converter:mergeRoomsOntoMetaCell(b,rooms,meta)
    if rooms:isEmpty() then return end
    local x,y=meta:getX(),meta:getY()
    for i=0,rooms:size()-1 do
        local r=rooms:get(i)
        if not api.bindGridScope(self.grid,r,b) then return end
        r.id=RoomID.makeID(x,y,meta.roomList:size())
        r.metaId=r:calculateMetaID(x,y)
        meta.rooms:put(r.id,r)
        meta.roomList:add(r)
        meta.roomByMetaId:put(r.metaId,r)
    end
    meta:addRooms(rooms,b:getCellX()*256,b:getCellY()*256)
    self.grid:addRoomsToAdjacentCells(b,rooms)
end
function converter:addToMetaGrid(b)
    if not self.owned[b] or self.grid==api.metaGrid then return end
    local x,y=b:getCellX(),b:getCellY()
    local meta=self.grid:getCellData(x,y)
    if not meta then return end
    self:mergeRoomsOntoMetaCell(b,b:getRooms(),meta)
    self:mergeRoomsOntoMetaCell(b,b:getEmptyOutside(),meta)
    b.metaId=b:calculateMetaID(x,y)
    meta.buildings:add(b)
    meta.buildingByMetaId:put(b.metaId,b)
    self:recalculateBuildingAndRoomIDs(meta)
end
function converter:removeIsoRoom(view,loading) view:clear(loading) end
function converter:removeRoomDef(meta,def,loading)
    meta.rooms:remove(def.id)
    meta.roomList:remove(def)
    meta.roomByMetaId:remove(def.metaId)
    local view=meta.isoRooms:remove(def.id)
    if view then self:removeIsoRoom(view,loading) end
end
function converter:removeBuildingFromMetaCell(b,meta)
    for _,rooms in ipairs({b:getRooms(),b:getEmptyOutside()}) do
        for i=0,rooms:size()-1 do self:removeRoomDef(meta,rooms:get(i),false) end
    end
    meta.buildings:remove(b)
    meta.buildingByMetaId:remove(b.metaId)
    meta.isoBuildings:remove(b.id)
end
function converter:removeFromMetaGrid(b)
    if self.grid==api.metaGrid then return end
    local meta=self.grid:getCellData(b:getCellX(),b:getCellY())
    if not meta then return end
    local current=meta.buildingByMetaId:get(b.metaId)
    if current and current~=b and self.owned[current] then b=current end
    if not self.owned[b] then return end
    meta:removeRooms(b:getRooms())
    meta:removeRooms(b:getEmptyOutside())
    self.grid:removeRoomsFromAdjacentCells(b)
    self:removeBuildingFromMetaCell(b,meta)
    self:recalculateBuildingAndRoomIDs(meta)
end
function converter:removeUserDefinedBuildingsFromCell(x,y)
    self.root:getIsoWorldRegionsInCell(x,y,self.worldRegions)
    for i=0,self.worldRegions:size()-1 do
        local region=self.worldRegions:get(i)
        local b=region:getBuildingDef()
        if b and self.owned[b] then
region:setBuildingDef(nil)
self:markRegionChunksDirty(region)
        end
    end
    local meta=self.grid:getCellData(x,y)
    local removed=0
    if meta then
        for i=meta.buildings:size()-1,0,-1 do
local b=meta.buildings:get(i)
if b:isUserDefined() and self.owned[b] then
    self:markBuildingChunksDirty(b)
    self:removeFromMetaGrid(b)
    self:discardBuilding(b,true)
    removed=removed+1
end
        end
    end
    return removed
end
function converter:updateSquares()
    self.updateChunks:clear()
    if not api.scratchCell(self.cell) or api.terrainGrid(self.cell)~=self.grid then return end
    for i=0,self.dirtyChunks:size()-1 do
        local p=self.dirtyChunks:get(i)
        local chunk=self.cell:getChunk(p.x,p.y)
        if chunk and self:chunkIsDirty(chunk) then self.updateChunks:add(chunk) end
    end
    self:forEachSquare(function(sq)
        local x,y,z=sq:getX(),sq:getY(),sq:getZ()
        local room=self.grid:getRoomAt(x,y,z)
        sq:setRoomID(room and room:getID() or -1)
        local out=self.grid:getEmptyOutsideAt(x,y,z)
        if out then
local view=sq:getChunk():getRoom(out:getID())
sq.roofHideBuilding=view and view:getBuilding()
        end
        local view=sq:getRoom()
        if not room or not view then return end
        if view.roomLights and view.roomLights:isEmpty() and view.createLights then
view:createLights(room.lightsActive==true)
        end
        local objects=sq:getObjects()
        for i=0,objects:size()-1 do
local obj=objects:get(i)
if instanceof(obj,'IsoGenerator') and obj:isActivated() and not sq:has(IsoFlagType.exterior) then
    local b=view:getBuilding()
    if b and b.setToxic then b:setToxic(true) end
end
if instanceof(obj,'IsoLightSwitch') and not view.lightSwitches:contains(obj) then view.lightSwitches:add(obj) end
        end
    end)
    self:forEachSquare(function(sq)
        sq.associatedBuilding=self.grid:getAssociatedBuildingAt(sq:getX(),sq:getY())
        sq:RecalcProperties()
        PolygonalMap2.instance:squareChanged(sq)
    end)
    for i=0,self.updateChunks:size()-1 do
        local chunk=self.updateChunks:get(i)
        chunk:invalidateRenderChunkLevels(2112)
        chunk:getCutawayData():invalidateAll()
        chunk:checkLightingLater_AllPlayers_AllLevels()
    end
end
local neighbors={{0,0},{0,-1},{-1,-1},{-1,0},{-1,1},{0,1},{1,1},{1,0},{1,-1}}
function converter:clientProcessBuildings(changed)
    if changed:isEmpty() or self.grid==api.metaGrid then return end
    local work,seen={},{}
    for i=0,changed:size()-1 do
        local p=changed:get(i)
        for _,offset in ipairs(neighbors) do
local x,y=p.x+offset[1],p.y+offset[2]
local name=x..','..y
if not seen[name] then
    seen[name]=true
    work[#work+1]={x,y}
    if not self.grid:getCellData(x,y) and self.root:getDataChunk(x*32,y*32) then
        self.grid:setCellData(x,y,IsoMetaCell.new(x,y))
    end
end
        end
    end
    self.dirty={}
    self.dirtyChunks:clear()
    local changedCount=0
    for _,p in ipairs(work) do changedCount=changedCount+self:removeUserDefinedBuildingsFromCell(p[1],p[2]) end
    self.done:clear()
    self.added:clear()
    self.allWorldRegions:clear()
    self.buildingsByLevel:clear()
    for _,p in ipairs(work) do self:createBuildingsFromRegions(p[1],p[2]) end
    local function each(fn)
        for z=0,30 do
local rows=self.buildingsByLevel:get(z)
if rows then fn(rows) end
        end
    end
    each(function(rows)
        for i=rows:size()-1,0,-1 do
local b=rows:get(i)
if self:isAdjacentToOrOverlappingAPredefinedBuilding(b) then
    self:discardBuilding(b,true)
    rows:remove(i)
end
        end
    end)
    each(function(rows)
        for i=0,rows:size()-1 do self:combineBuildingLevels(rows:get(i)) end
    end)
    each(function(rows)
        for i=0,rows:size()-1 do
local b=rows:get(i)
local cx,cy=b:getCellX(),b:getCellY()
if not self.grid:getCellData(cx,cy) then self.grid:setCellData(cx,cy,IsoMetaCell.new(cx,cy)) end
self:addToMetaGrid(b)
changedCount=changedCount+1
        end
    end)
    self.buildingsByLevel:clear()
    if changedCount>0 then
        for i=0,self.allWorldRegions:size()-1 do self:markRegionChunksDirty(self.allWorldRegions:get(i)) end
        self:updateSquares()
        IsoGridOcclusionData.SquareChanged()
        FBORenderCutaways.getInstance():squareChanged(nil)
    end
end
"#;

const REGION_GRAPH: &str = r#"
local single=...
local part,world,manager={},{},{}
local pm,wm,mm={__index=part,__metatable=false},{__index=world,__metatable=false},{__index=manager,__metatable=false}
local function add(list,v)
    if v and not list:contains(v) then list:add(v) end
end
local function get(key) return function(self) return self[key] end end
for _,methods in ipairs({world,part}) do
    methods.getID=get('id')
    methods.getSquareSize=get('squares')
    methods.getRoofCnt=get('roofs')
    methods.getColor=get('color')
    methods.isInPool=get('pooled')
    methods.getDebugConnectedNeighborCopy=function(self) return ArrayList.new(self.connected) end
end
IsoChunkRegion={}
IsoWorldRegion={}
IsoRegionManager={}
function IsoRegionManager.new(root)
    return setmetatable({root=root,ids={},parts={},worlds={},nextId=0,colorIndex=0,
        worldCount=0,partCount=0},mm)
end
function manager:getColor()
    local c=Colors.GetColorFromIndex(self.colorIndex)
    self.colorIndex=(self.colorIndex+1)%Colors.GetColorsCount()
    return c
end
manager.getWorldRegionCount=get('worldCount')
manager.getChunkRegionCount=get('partCount')
local function allocateId(m)
    if #m.ids>0 then return table.remove(m.ids) end
    local id=m.nextId
    m.nextId=id+1
    return id
end
function manager:allocIsoChunkRegion(chunk,z)
    local r=table.remove(self.parts) or IsoChunkRegion.new(self)
    r:init(allocateId(self),chunk,z)
    self.partCount=self.partCount+1
    return r
end
function manager:allocIsoWorldRegion()
    local r=table.remove(self.worlds) or IsoWorldRegion.new(self)
    r:init(allocateId(self))
    self.worldCount=self.worldCount+1
    return r
end
function manager:releaseIsoChunkRegion(r)
    if r.manager~=self or r.pooled then return end
    self.ids[#self.ids+1]=r.id
    self.parts[#self.parts+1]=r:reset()
    self.partCount=self.partCount-1
end
function manager:releaseIsoWorldRegion(r)
    if r.manager~=self then return end
    if self.root then self.root:DequeueDirtyIsoWorldRegion(r) end
    if r.pooled then return end
    self.ids[#self.ids+1]=r.id
    self.worlds[#self.worlds+1]=r:reset()
    self.worldCount=self.worldCount-1
end
function IsoChunkRegion.new(owner)
    return setmetatable({manager=owner,pooled=false,squares=0,roofs=0,id=0,z=0,border=0,sides={},
        enclosed=true,dirty=false,connected=ArrayList.new(),neighbors=ArrayList.new()},pm)
end
function part:init(id,chunk,z)
    self.id,self.chunk,self.z=id,chunk,z
    self.pooled,self.squares,self.roofs=false,0,0
    if not self.color then self.color=self.manager:getColor() end
    self:resetChunkBorderSquaresCnt()
    self:resetEnclosed()
end
function part:reset()
    self.pooled=true
    self:unlinkNeighbors()
    local prior=self:unlinkFromIsoWorldRegion()
    if prior and prior:size()==0 then self.manager:releaseIsoWorldRegion(prior) end
    self:resetChunkBorderSquaresCnt()
    self.id,self.squares,self.roofs=-1,0,0
    self:resetEnclosed()
    return self
end
part.getDataChunk=get('chunk')
part.getzLayer=get('z')
part.getIsoWorldRegion=get('world')
function part:setIsoWorldRegion(w) self.world=w end
function part:unlinkFromIsoWorldRegion()
    local w=self.world
    if w then w:removeIsoChunkRegion(self); self.world=nil end
    return w
end
function part:addSquareCount() self.squares=self.squares+1 end
part.getChunkBorderSquaresCnt=get('border')
function part:addChunkBorderSquaresCnt() self.border=self.border+1 end
function part:removeChunkBorderSquaresCnt() self.border=math.max(0,self.border-1) end
function part:resetChunkBorderSquaresCnt() self.border=0 end
function part:addRoof()
    if self.roofs>=self.squares then self.roofs=self.squares; return end
    self.roofs=self.roofs+1
    if self.world then self.world:addRoof() end
end
function part:resetRoofCnt()
    if self.world then self.world:removeRoofs(self.roofs) end
    self.roofs=0
end
function part:resetEnclosed()
    for side=0,3 do self.sides[side]=true end
    self.dirty,self.enclosed=false,true
end
function part:setEnclosed(side,on)
    self.sides[side]=on==true
    self.dirty=true
end
function part:setDirtyEnclosed()
    self.dirty=true
    if self.world then self.world:setDirtyEnclosed() end
end
function part:getIsEnclosed()
    if self.dirty then
        self.dirty=false
        self.enclosed=true
        for side=0,3 do if not self.sides[side] then self.enclosed=false end end
        if self.world then self.world:setDirtyEnclosed() end
    end
    return self.enclosed
end
part.getConnectedNeighbors=get('connected')
part.getAllNeighbors=get('neighbors')
function part:addConnectedNeighbor(r) add(self.connected,r) end
function part:removeConnectedNeighbor(r) self.connected:remove(r) end
function part:getNeighborCount() return self.neighbors:size() end
function part:addNeighbor(r) add(self.neighbors,r) end
function part:removeNeighbor(r) self.neighbors:remove(r) end
function part:unlinkNeighbors()
    for i=0,self.connected:size()-1 do self.connected:get(i):removeConnectedNeighbor(self) end
    self.connected:clear()
    for i=0,self.neighbors:size()-1 do self.neighbors:get(i):removeNeighbor(self) end
    self.neighbors:clear()
end
function part:containsConnectedNeighbor(r) return self.connected:contains(r) end
function part:containsConnectedNeighborID(id)
    for i=0,self.connected:size()-1 do if self.connected:get(i).id==id then return true end end
    return false
end
function part:getConnectedNeighborWithLargestIsoWorldRegion()
    local best
    for i=0,self.connected:size()-1 do
        local r=self.connected:get(i)
        if r.world and (not best or r.world.squares>best.world.squares) then best=r end
    end
    return best
end
function part:getFirstNeighborWithIsoWorldRegion()
    for i=0,self.connected:size()-1 do
        local r=self.connected:get(i)
        if r.world then return r end
    end
end
function IsoWorldRegion.new(owner)
    return setmetatable({manager=owner,pooled=false,id=0,squares=0,roofs=0,enclosed=true,
        dirty=false,connected=ArrayList.new(),parts=ArrayList.new()},wm)
end
function world:init(id)
    self.id,self.squares,self.roofs=id,0,0
    self.pooled,self.dirty,self.enclosed=false,false,true
    if not self.color then self.color=self.manager:getColor() end
end
function world:reset()
    self.id,self.squares,self.roofs=-1,0,0
    self.pooled,self.dirty,self.enclosed=true,false,true
    self:unlinkNeighbors()
    for i=0,self.parts:size()-1 do self.parts:get(i):setIsoWorldRegion(nil) end
    self.parts:clear()
    self.building=nil
    return self
end
function world:size() return self.parts:size() end
world.getChunkRegions=get('parts')
world.getNeighbors=get('connected')
function world:addNeighbor(w) add(self.connected,w) end
function world:removeNeighbor(w) self.connected:remove(w) end
function world:unlinkNeighbors()
    for i=self.connected:size()-1,0,-1 do self.connected:get(i):removeNeighbor(self) end
    self.connected:clear()
end
function world:linkNeighbors()
    for i=0,self.parts:size()-1 do
        local all=self.parts:get(i):getAllNeighbors()
        for j=0,all:size()-1 do
local w=all:get(j):getIsoWorldRegion()
if w and w~=self then self:addNeighbor(w); w:addNeighbor(self) end
        end
    end
end
function world:addIsoChunkRegion(r)
    if r.manager~=self.manager or self.parts:contains(r) then return end
    self.squares,self.roofs=self.squares+r.squares,self.roofs+r.roofs
    self.dirty=true
    self.parts:add(r)
    r:setIsoWorldRegion(self)
end
function world:removeIsoChunkRegion(r)
    if self.parts:remove(r) then
        self.squares,self.roofs=self.squares-r.squares,self.roofs-r.roofs
        self.dirty=true
        r:setIsoWorldRegion(nil)
    end
end
function world:containsIsoChunkRegion(r) return self.parts:contains(r) end
function world:swapIsoChunkRegions(replacement)
    local old=self.parts
    self.parts=replacement
    return old
end
function world:getDebugIsoChunkRegionCopy() return ArrayList.new(self.parts) end
function world:resetSquareSize() self.squares=0 end
function world:setDirtyEnclosed() self.dirty=true end
function world:isEnclosed()
    if self.dirty then self:recalcEnclosed() end
    return self.enclosed
end
function world:recalcEnclosed()
    self.dirty,self.enclosed=false,true
    for i=0,self.parts:size()-1 do
        if not self.parts:get(i):getIsEnclosed() then self.enclosed=false end
    end
end
function world:addRoof() self.roofs=math.min(self.squares,self.roofs+1) end
function world:removeRoofs(n) if n>0 then self.roofs=math.max(0,self.roofs-n) end end
function world:getRoofedPercentage()
    if self.squares==0 then return 0 end
    return single(single(self.roofs)/single(self.squares))
end
function world:isFullyRoofed() return self.roofs==self.squares end
IWorldRegion={}
for _,name in ipairs({'getDebugConnectedNeighborCopy','getNeighbors','isFogMask','isPlayerRoom',
        'isFullyRoofed','getRoofCnt','getSquareSize','getDebugIsoChunkRegionCopy'}) do
    IWorldRegion[name]=function(region,...) return region[name](region,...) end
end
function world:isFogMask() return self:isEnclosed() and IWorldRegion.isFullyRoofed(self) end
function world:isPlayerRoom() return IWorldRegion.isFogMask(self) end
function world:merge(other)
    if other==self or other.manager~=self.manager or other.pooled then return end
    for i=other:size()-1,0,-1 do
        local p=other.parts:get(i)
        other:removeIsoChunkRegion(p)
        self:addIsoChunkRegion(p)
    end
    for i=0,other.connected:size()-1 do
        local n=other.connected:get(i)
        n:removeNeighbor(other)
        self:addNeighbor(n)
    end
    other.connected:clear()
    self.manager:releaseIsoWorldRegion(other)
end
function world:getCellX() return self.parts:get(0):getDataChunk():getCellX() end
function world:getCellY() return self.parts:get(0):getDataChunk():getCellY() end
function world:setBuildingDef(def) self.building=def end
world.getBuildingDef=get('building')
function world:clearBuildingDef(changed)
    if not self.building then return end
    self.building=nil
    local seen={}
    for i=0,changed:size()-1 do
        local p=changed:get(i)
        if p.z==0 then seen[p.x..','..p.y]=true end
    end
    for i=0,self.parts:size()-1 do
        local chunk=self.parts:get(i):getDataChunk()
        local x,y=chunk:getCellX(),chunk:getCellY()
        local k=x..','..y
        if not seen[k] then changed:add(Location.new(x,y,0)); seen[k]=true end
    end
end
"#;
// Region data is intentionally separate from native persistence. A
// sparse retained chunk cannot establish a missing wall or floor.
const REGION_DATA: &str = r#"
local api,nav,hash=...
local R={CELL_DIM=256,CELL_CHUNK_DIM=32,CHUNK_DIM=8,CHUNK_MAX_Z=32,
    BIT_EMPTY=0,BIT_WALL_N=1,BIT_WALL_W=2,BIT_PATH_WALL_N=4,BIT_PATH_WALL_W=8,
    BIT_HAS_FLOOR=16,BIT_STAIRCASE=32,BIT_HAS_ROOF=64,DIR_NONE=-1,
    DIR_N=0,DIR_W=1,DIR_S=2,DIR_E=3,DIR_2D_NW=2,DIR_2D_MAX=4,DIR_TOP=4,DIR_BOT=5,DIR_MAX=6,
    SINGLE_CHUNK_PACKET_SIZE=2076,CHUNKS_DATA_PACKET_SIZE=65536,CHUNK_LOAD_DIMENSIONS=7,hash=hash}
IsoRegions=R
local flags,types=IsoFlagType,IsoObjectType
R.printD=false
function R.new() return setmetatable({},{__index=R,__metatable=false}) end
do
    local logger,row={},{}
    IsoRegionsLogger=logger
    logger.IsoRegionLog=row
    local entryMeta={__index=row,__metatable=false}
    local function levels() return api.enumClass('zombie.iso.areas.isoregion.IsoRegionLogType') end
    function row.new() return setmetatable({},entryMeta) end
    function row:getStr() return self.str end
    function row:getType() return self.type end
    function row:getColor()
        if self.col then return self.col end
        return self.type==levels().Warn and Color.red or Color.white
    end
    function logger.new(console)
        return setmetatable({consolePrint=console==true,pool={},queue={},logs=ArrayList.new(),dirty=false},
{__index=logger,__metatable=false})
    end
    function logger:getLogs() return self.logs end
    function logger:isDirtyUI() return self.dirty end
    function logger:unsetDirtyUI() self.dirty=false end
    function logger:getLog()
        if #self.pool>0 then return table.remove(self.pool,1) end
        return row.new()
    end
    local function queue(self,text,color,level)
        local entry=self:getLog()
        entry.str,entry.col,entry.type=text,color,level
        self.queue[#self.queue+1]=entry
    end
    function logger:log(text,color)
        if not Core.debug then return end
        if self.consolePrint then print(text) end
        queue(self,text,color,levels().Normal)
    end
    function logger:warn(text)
        print('IsoRegion',text)
        if Core.debug then queue(self,text,nil,levels().Warn) end
    end
    function logger:update()
        if not Core.debug then return end
        for _,entry in ipairs(self.queue) do
if self.logs:size()>=100 then
    local old=self.logs:remove(0)
    old.col=nil
    self.pool[#self.pool+1]=old
end
self.logs:add(entry)
self.dirty=true
        end
        self.queue={}
    end
    local instance
    function R.getLogger()
        if not instance then instance=logger.new(R.printD) end
        return instance
    end
    function R.log(text,color) R.getLogger():log(text,color) end
    function R.warn(text) R.getLogger():warn(text) end
end
local root,cell,chunk,selection,pos={},{},{},{},{}
local function meta(t) return {__index=t,__metatable=false} end
local rm,cm,km,sm,pm=meta(root),meta(cell),meta(chunk),meta(selection),meta(pos)
local debugAll=false
local opposite={[0]=2,3,0,1,5,4}
local dx,dy={[0]=0,-1,0,1},{[0]=-1,0,1,0}
function R.GetOppositeDir(d) return opposite[d] or -1 end
function R.isDebugLoadAllChunks() return debugAll end
function R.setDebugLoadAllChunks(on) debugAll=on==true end
function R.calculateSquareFlags(sq)
    if not sq then return 0 end
    local value=sq:has(flags.solidfloor) and 16 or 0
    if sq:has(flags.cutN) or sq:has(types.doorFrN) then
        value=value+1
        if sq:has(flags.WindowN) or sq:has(flags.windowN) or sq:has(flags.DoorWallN) then value=value+4 end
    end
    if not sq:has(flags.WallSE) and (sq:has(flags.cutW) or sq:has(types.doorFrW)) then
        value=value+2
        if sq:has(flags.WindowW) or sq:has(flags.windowW) or sq:has(flags.DoorWallW) then value=value+8 end
    end
    if sq:HasStairsNorth() or sq:HasStairsWest() then value=value+32 end
    return value
end
DataSquarePos={}
local pool={}
function DataSquarePos.new() return setmetatable({x=0,y=0,z=0},pm) end
function pos:set(x,y,z) self.x,self.y,self.z=x,y,z end
function DataSquarePos.alloc(x,y,z)
    local p=table.remove(pool) or DataSquarePos.new()
    p.pooled=false
    p:set(x,y,z)
    return p
end
function DataSquarePos.release(p)
    if not p.pooled then p.pooled=true; pool[#pool+1]=p end
end
local function trunc(n) return (math.modf(n)) end
local function unique(list,v) if not list:contains(v) then list:add(v) end end
DataRoot={SelectInfo={}}
DataCell={}
DataChunk={}
function DataRoot.SelectInfo.new(owner) return setmetatable({root=owner,square=-1},sm) end
function DataRoot.new()
    local d=setmetatable({cells={},floodFills=0,recalcs=0,merges=0,dirtyChunks=ArrayList.new(),dirtyIsoWorldRegions=ArrayList.new(),
        changedCells=ArrayList.new()},rm)
    d.regionManager=IsoRegionManager.new(d)
    d.select,d.selectInternal=DataRoot.SelectInfo.new(d),DataRoot.SelectInfo.new(d)
    return d
end
function DataCell.new(owner) return setmetatable({dataRoot=owner,chunks={}},cm) end
function cell:getDataRoot() return self.dataRoot end
function cell:getChunk(id) return self.chunks[id] end
function cell:addChunk(x,y,id)
    local c=DataChunk.new(x,y,self,id)
    self.chunks[id]=c
    return c
end
function cell:setChunk(c) self.chunks[c:getHashId()]=c end
function cell:getAllChunks(out) for _,v in pairs(self.chunks) do out:add(v) end end
function root:getAllChunks(out) for _,v in pairs(self.cells) do v:getAllChunks(out) end end
function root:getCell(id) return self.cells[id] end
function root:addCell(id)
    local c=DataCell.new(self)
    self.cells[id]=c
    return c
end
function root:getDataChunk(x,y)
    local c=self:getCell(hash(trunc(x/32),trunc(y/32)))
    if c then return c:getChunk(hash(x,y)) end
end
function root:setDataChunk(c)
    local id=hash(c:getCellX(),c:getCellY())
    local owner=self:getCell(id) or self:addCell(id)
    owner:setChunk(c)
end
function selection:ensureCell(create)
    self.cell=self.cell or self.root:getCell(self.cellId)
    if create and not self.cell then self.cell=self.root:addCell(self.cellId) end
end
function selection:ensureChunk(create)
    self:ensureCell(create)
    if not self.cell then return end
    self.chunk=self.chunk or self.cell:getChunk(self.chunkId)
    if create and not self.chunk then self.chunk=self.cell:addChunk(self.chunkx,self.chunky,self.chunkId) end
end
function selection:ensureSquare(create)
    self:ensureChunk(create)
    if not self.chunk then return end
    if self.square==-1 then self.square=self.chunk:getSquare(self.chunkSquareX,self.chunkSquareY,self.z,true) end
    if create and self.square==-1 then
        self.square=self.chunk:setOrAddSquare(self.chunkSquareX,self.chunkSquareY,self.z,0,true)
    end
end
function selection:reset(x,y,z,createChunk,createSquare)
    if createSquare==nil then createSquare=createChunk end
    self.x,self.y,self.z=x,y,z
    self.chunkSquareX,self.chunkSquareY=x%8,y%8
    self.chunkx,self.chunky=trunc(x/8),trunc(y/8)
    self.cellx,self.celly=trunc(x/256),trunc(y/256)
    self.chunkId,self.cellId=hash(self.chunkx,self.chunky),hash(self.cellx,self.celly)
    self.cell,self.chunk,self.square=nil,nil,-1
    self:ensureSquare(createSquare)
    if not self.chunk and createChunk then self:ensureChunk(true) end
end
function root:getSquareFlags(x,y,z)
    local q=self.selectInternal
    q:reset(x,y,z,false)
    return q.square
end
function root:getIsoChunkRegion(x,y,z)
    local q=self.selectInternal
    q:reset(x,y,z,false)
    if q.chunk then return q.chunk:getIsoChunkRegion(q.chunkSquareX,q.chunkSquareY,z) end
end
function root:getIsoWorldRegion(x,y,z)
    local p=self:getIsoChunkRegion(x,y,z)
    if p then return p:getIsoWorldRegion() end
end
function root:getIsoWorldRegionsInCell(x,y,out)
    out:clear()
    local c=self:getCell(hash(x,y))
    if c then
        for _,k in pairs(c.chunks) do
for z=0,31 do
    local list=k:getChunkRegions(z)
    for i=0,list:size()-1 do unique(out,list:get(i):getIsoWorldRegion()) end
end
        end
    end
    return out
end
function root:EnqueueDirtyDataChunk(c) unique(self.dirtyChunks,c) end
function root:EnqueueDirtyIsoWorldRegion(w) unique(self.dirtyIsoWorldRegions,w) end
function root:DequeueDirtyIsoWorldRegion(w) self.dirtyIsoWorldRegions:remove(w) end
function root:updateExistingSquare(x,y,z,value)
    local q=self.select
    q:reset(x,y,z,false)
    if q.chunk and q.square~=value then q.chunk:setOrAddSquare(q.chunkSquareX,q.chunkSquareY,z,value,true) end
end
function root:resetAllData()
    local owners=ArrayList.new()
    local manager=self.regionManager
    for _,c in pairs(self.cells) do
        for _,k in pairs(c.chunks) do
for z=0,31 do
    local list=k:getChunkRegions(z)
    for i=0,list:size()-1 do
        local p=list:get(i)
        if p.world then unique(owners,p.world) end
        p:setIsoWorldRegion(nil)
        manager:releaseIsoChunkRegion(p)
    end
    list:clear()
end
        end
        c.chunks={}
    end
    self.cells={}
    for i=0,owners:size()-1 do manager:releaseIsoWorldRegion(owners:get(i)) end
    if self.worker then self.worker.known:clear(); self.worker.discovered={} end
    self.dirtyChunks:clear()
    self.dirtyIsoWorldRegions:clear()
    self.changedCells:clear()
end
local function validLayer(z) return z>=0 and z<32 and z%1==0 end
local function coord(x,y,z) return z*64+y*8+x end
function DataChunk.new(x,y,c,id)
    local t=setmetatable({cell=c,x=x,y=y,hashId=id<0 and hash(x,y) or id,highestZ=0,stamp=0,
        active={},dirty={},regions={},ids={},values={},capacity=0,selected=0,explored={}},km)
    for z=0,31 do t.regions[z]=ArrayList.new() end
    return t
end
function chunk:getHashId() return self.hashId end
function chunk:getChunkX() return self.x end
function chunk:getChunkY() return self.y end
function chunk:getCellX() return math.floor(self.x/32) end
function chunk:getCellY() return math.floor(self.y/32) end
function chunk:getChunkRegions(z) return self.regions[z] end
function chunk:getLastUpdateStamp() return self.stamp end
function chunk:setLastUpdateStamp(stamp) self.stamp=stamp end
function chunk:isDirty(z) return self.active[z]==true and self.dirty[z]==true end
function chunk:setDirty(z)
    if self.active[z] then
        self.dirty[z]=true
        self.cell.dataRoot:EnqueueDirtyDataChunk(self)
    end
end
function chunk:setDirtyAllActive()
    local any=false
    for z=0,31 do if self.active[z] then self.dirty[z],any=true,true end end
    if any then self.cell.dataRoot:EnqueueDirtyDataChunk(self) end
end
function chunk:unsetDirtyAll() self.dirty={} end
function chunk:validCoords(x,y,z) return x>=0 and x<8 and y>=0 and y<8 and z>=0 and z<=self.highestZ end
function chunk:getCoord1D(x,y,z) return coord(x,y,z) end
function chunk:ensureSquareArray(z)
    if not validLayer(z) then return end
    local n=(z+1)*64
    if n<=self.capacity then return end
    for i=self.capacity,n-1 do self.values[i],self.ids[i]=0,0 end
    self.capacity=n
end
function chunk:ensureSquares(z)
    if self.active[z] or not validLayer(z) then return end
    self:ensureSquareArray(z)
    self.active[z]=true
    self.highestZ=math.max(z,self.highestZ)
    local initial=z==0 and 16 or 0
    for i=z*64,z*64+63 do self.values[i]=initial end
end
function chunk:getSquare(x,y,z,ignore)
    if not self.active[z] or not ignore and not self:validCoords(x,y,z) then return -1 end
    return self.values[coord(x,y,z)] or -1
end
function chunk:setOrAddSquare(x,y,z,value,ignore)
    if not validLayer(z) or not ignore and not self:validCoords(x,y,z) then return -1 end
    self:ensureSquares(z)
    local i=coord(x,y,z)
    if i<0 or i>=self.capacity then return -1 end
    if self.values[i]~=value then self:setDirty(z) end
    self.values[i]=value
    return value
end
local function writeLayer(out,top,valueAt)
    local n=(top+1)*64
    assert(validLayer(top) and out:remaining()>=n+12,'invalid region chunk length')
    out:putInt(n+12)
    out:putInt(top)
    out:putInt(n)
    for i=0,n-1 do out:put(valueAt(i)) end
end
function chunk:save(out)
    writeLayer(out,self.highestZ,function(i) return self.values[i] or 0 end)
end
function chunk:load(input,version,framed)
    local b=api.bufferCursor(input)
    local length=framed and b:getInt()
    local top,n=b:getInt(),b:getInt()
    assert(validLayer(top) and n==(top+1)*64 and n<=b:remaining()
        and (not framed or length==n+12),'invalid region chunk frame')
    local staged={}
    for i=0,n-1 do staged[i]=b:get() end
    input:position(b:position())
    self.highestZ=top
    for z=top,0,-1 do self:ensureSquares(z) end
    for i=0,n-1 do self.values[i]=staged[i] end
end
ChunkUpdate={}
function ChunkUpdate.writeIsoChunkIntoBuffer(c,out)
    if not c then out:putInt(-1); return end
    writeLayer(out,c:getMaxLevel(),function(i)
        local sq=c:getGridSquare(i%8,math.floor(i/8)%8,math.floor(i/64))
        return R.calculateSquareFlags(sq)
    end)
end
local function has(value,bits)
    if bits==0 then return true end
    if bits==1 or bits==2 or bits==4 or bits==8 or bits==16 or bits==32 or bits==64 then
        return math.floor(value/bits)%2==1
    end
    for i=0,7 do
        if math.floor(bits/2^i)%2==1 and math.floor(value/2^i)%2==0 then return false end
    end
    return true
end
local function edit(old,mask,toggle)
    local v=old%256
    for i=0,7 do
        local bit=2^i
        if math.floor(mask/bit)%2==1 then
if math.floor(v/bit)%2==0 then v=v+bit elseif toggle then v=v-bit end
        end
    end
    return (v+128)%256-128
end
function chunk:setSelectedFlags(x,y,z)
    self.selected=z>=0 and z<=self.highestZ and self.values[coord(x,y,z)] or -1
end
function chunk:selectedHasFlags(bits) return has(self.selected,bits) end
function chunk:squareGetFlags(x,y,z) return self.values[z and coord(x,y,z) or x] end
local function address(a,b,c,d)
    if d~=nil then return coord(a,b,c),d end
    return a,b
end
function chunk:squareHasFlags(...)
    local i,bits=address(...)
    return has(self.values[i],bits)
end
function chunk:squareAddFlags(...)
    local i,bits=address(...)
    self.values[i]=edit(self.values[i],bits,false)
end
function chunk:squareRemoveFlags(...)
    local i,bits=address(...)
    -- The bytecode uses XOR rather than clearing absent bits.
    self.values[i]=edit(self.values[i],bits,true)
end
local blockers={[0]=1,[1]=2,[4]=64,[5]=16}
function chunk:squareCanConnect(i,z,dir,d)
    if d~=nil then i,z,dir=coord(i,z,dir),dir,d end
    if z<0 or z>self.highestZ then return false end
    if dir==2 or dir==3 then return true end
    local bit=blockers[dir]
    return bit~=nil and not has(self.values[i],bit)
end
function chunk:getIsoChunkRegion(i,z,layer)
    if layer~=nil then i,z=coord(i,z,layer),layer end
    if z<0 or z>self.highestZ then return end
    local id=self.ids[i]
    if id and id>=0 and id<self.regions[z]:size() then return self.regions[z]:get(id) end
end
function chunk:setRegion(x,y,z,id) self.ids[coord(x,y,z)]=id end
local function clearAdjacent(world,changed,done)
    if not world or done:contains(world) then return end
    local pending={world}
    while #pending>0 do
        local w=table.remove(pending)
        if not done:contains(w) then
done:add(w)
w:clearBuildingDef(changed)
local adjacent=w:getNeighbors()
for i=adjacent:size()-1,0,-1 do pending[#pending+1]=adjacent:get(i) end
        end
    end
end
function chunk:clearBuildingDefs(a,changed,done)
    if done then return clearAdjacent(a,changed,done) end
    local seen=HashSet.new()
    for z=0,self.highestZ do
        if self:isDirty(z) then
local list=self.regions[z]
for i=list:size()-1,0,-1 do clearAdjacent(list:get(i):getIsoWorldRegion(),a,seen) end
        end
    end
end
function chunk:isExploredPosition(i,z) return self.explored[i-z*64]==true end
function chunk:setExploredPosition(i,z) self.explored[i-z*64]=true end
function chunk:clearExploredPositions() self.explored={} end
function chunk:getNeighbor(p,dir)
    local x,y=p.x+(dx[dir] or 0),p.y+(dy[dir] or 0)
    if x>=0 and x<8 and y>=0 and y<8 then return DataSquarePos.alloc(x,y,p.z) end
end
local function adjacent(a,b)
    a:addNeighbor(b)
    b:addNeighbor(a)
end
function chunk:floodFill(x,y,z)
    local part=self.cell.dataRoot.regionManager:allocIsoChunkRegion(self,z)
    local id=self.regions[z]:size()
    self.regions[z]:add(part)
    self:clearExploredPositions()
    local pending={DataSquarePos.alloc(x,y,z)}
    local head=1
    while head<=#pending do
        local p=pending[head]
        head=head+1
        local i=coord(p.x,p.y,z)
        self:setExploredPosition(i,z)
        if self.ids[i]==-1 then
self.ids[i]=id
part:addSquareCount()
for d=0,3 do
    local n=self:getNeighbor(p,d)
    local open=self:squareCanConnect(i,z,d)
    if n then
        local j=coord(n.x,n.y,z)
        if not self:isExploredPosition(j,z) then
            if open and self:squareCanConnect(j,z,opposite[d]) then
                if self.ids[j]==-1 then
                    self:setExploredPosition(j,z)
                    pending[#pending+1]=n
                    n=nil
                end
            else
                local other=self:getIsoChunkRegion(j,z)
                if other and other~=part then
                    adjacent(part,other)
                    self:setExploredPosition(j,z)
                end
            end
        end
        if n then DataSquarePos.release(n) end
    elseif open then part:addChunkBorderSquaresCnt() end
end
        end
        DataSquarePos.release(p)
    end
    return part
end
function chunk:recalculate(z)
    if not z then
        for layer=0,self.highestZ do if self:isDirty(layer) then self:recalculate(layer) end end
        return
    end
    local list,manager=self.regions[z],self.cell.dataRoot.regionManager
    for i=list:size()-1,0,-1 do
        local part=list:get(i)
        local prior=part:unlinkFromIsoWorldRegion()
        if prior and prior:size()==0 then manager:releaseIsoWorldRegion(prior) end
        manager:releaseIsoChunkRegion(part)
        list:remove(i)
    end
    for i=64*z,64*z+63 do self.ids[i]=-1 end
    for i=64*z,64*z+63 do
        if self.ids[i]==-1 then self:floodFill(i%8,math.floor(i/8)%8,z) end
    end
end
function chunk:resetEnclosedSide(z,d)
    local list=self.regions[z]
    for i=0,list:size()-1 do
        local p=list:get(i)
        if p:getzLayer()==z then p:setEnclosed(d,true) end
    end
end
function chunk:linkRegionsOnSide(z,other,d)
    local od=opposite[d]
    if other and other:isDirty(z) then other:resetEnclosedSide(z,od) end
    local last,linked
    for offset=0,7 do
        local x=dx[d]==0 and offset or dx[d]<0 and 0 or 7
        local y=dy[d]==0 and offset or dy[d]<0 and 0 or 7
        local i=coord(x,y,z)
        local j=coord((x+dx[d])%8,(y+dy[d])%8,z)
        local a=self:getIsoChunkRegion(i,z)
        local b=other and other:getIsoChunkRegion(j,z)
        if a and (a~=last or not b or linked~=b) then
if a~=last then linked=nil end
if b then
    local pass=self:squareCanConnect(i,z,d) and other:squareCanConnect(j,z,od)
    if pass then a:addConnectedNeighbor(b); b:addConnectedNeighbor(a) end
    adjacent(a,b)
    if not b:getIsEnclosed() then b:setEnclosed(od,true) end
    linked=pass and b or nil
elseif self:squareCanConnect(i,z,d) then a:setEnclosed(d,false) end
last=a
        end
    end
end
function chunk:link(n,w,s,e)
    local sides={[0]=n,w,s,e}
    for z=0,self.highestZ do
        if self:isDirty(z) then for d=0,3 do self:linkRegionsOnSide(z,sides[d],d) end end
    end
end
function chunk:floodFillExpandWorldRegion(start,world)
    local pending,waiting,head={start},{[start]=true},1
    while head<=#pending do
        local p=pending[head]
        waiting[p]=nil
        head=head+1
        world:addIsoChunkRegion(p)
        local connected=p:getConnectedNeighbors()
        for i=0,connected:size()-1 do
local other=connected:get(i)
if not waiting[other] then
    local owner=other:getIsoWorldRegion()
    if not owner then
        pending[#pending+1]=other
        waiting[other]=true
    elseif owner~=world then world:merge(owner) end
end
        end
    end
end
local function newWorld(data)
    local world=data.regionManager:allocIsoWorldRegion()
    data:EnqueueDirtyIsoWorldRegion(world)
    return world
end
function chunk:interConnect()
    local data=self.cell.dataRoot
    for z=0,self.highestZ do
        if self:isDirty(z) then
local list=self.regions[z]
for i=0,list:size()-1 do
    local p=list:get(i)
    if p:getzLayer()==z and not p:getIsoWorldRegion() then
        if p:getConnectedNeighbors():isEmpty() then newWorld(data):addIsoChunkRegion(p)
        else
            local neighbor=p:getConnectedNeighborWithLargestIsoWorldRegion()
            local old
            if neighbor then
                local w=neighbor:getIsoWorldRegion()
                old=w:swapIsoChunkRegions(ArrayList.new())
                for j=0,old:size()-1 do old:get(j):setIsoWorldRegion(nil) end
                data.regionManager:releaseIsoWorldRegion(w)
            end
            self:floodFillExpandWorldRegion(p,newWorld(data))
            if old then
                for j=0,old:size()-1 do
                    local v=old:get(j)
                    if not v:getIsoWorldRegion() then self:floodFillExpandWorldRegion(v,newWorld(data)) end
                end
            end
            data.floodFills=data.floodFills+1
        end
    end
end
        end
    end
end
function chunk:recalcRoofs()
    local top=self.highestZ
    if top<1 then return end
    for z=0,31 do
        local list=self.regions[z]
        for j=0,list:size()-1 do list:get(j):resetRoofCnt() end
    end
    for k=0,63 do
        local x,y=k%8,math.floor(k/8)
        local value=self:getSquare(x,y,top)
        local roof=value>0 and has(value,16)
        for z=top-1,0,-1 do
value=self:getSquare(x,y,z)
local p=self:getIsoChunkRegion(k+64*z,z)
local w=p and p:getIsoWorldRegion()
local enclosed=w and w:isEnclosed()
if value<=0 and not enclosed then roof=false
else
    local floorFlags=self.values[k+64*z]
    roof=roof or has(floorFlags,32)
    if roof then
        if p then p:addRoof() end
        if not p or w and not enclosed then roof=false end
    end
    if not roof then roof=has(floorFlags,16) end
end
        end
    end
end
local function markCell(changed,obj)
    local x,y=obj:getCellX(),obj:getCellY()
    for i=0,changed:size()-1 do
        local p=changed:get(i)
        if p.x==x and p.y==y and p.z==0 then return end
    end
    changed:add(Location.new(x,y,0))
end
function root:processDirtyChunks()
    local dirty,worlds,cells=self.dirtyChunks,self.dirtyIsoWorldRegions,self.changedCells
    if dirty:isEmpty() then return end
    self.recalcs,self.floodFills,self.merges=0,0,0
    for i=0,dirty:size()-1 do
        local c=dirty:get(i)
        c:clearBuildingDefs(cells)
        markCell(cells,c)
    end
    for i=0,dirty:size()-1 do
        dirty:get(i):recalculate()
        self.recalcs=self.recalcs+1
    end
    for i=0,dirty:size()-1 do
        local c=dirty:get(i)
        local x,y=c:getChunkX(),c:getChunkY()
        c:link(self:getDataChunk(x,y-1),self:getDataChunk(x-1,y),
self:getDataChunk(x,y+1),self:getDataChunk(x+1,y))
    end
    for i=0,dirty:size()-1 do dirty:get(i):interConnect() end
    for i=0,dirty:size()-1 do dirty:get(i):recalcRoofs(); dirty:get(i):unsetDirtyAll() end
    for i=0,worlds:size()-1 do worlds:get(i):unlinkNeighbors() end
    for i=0,worlds:size()-1 do worlds:get(i):linkNeighbors() end
    local done={}
    for i=0,worlds:size()-1 do
        local w=worlds:get(i)
        if not done[w] and w:size()>0 then markCell(cells,w); done[w]=true end
        local neighbors=w:getNeighbors()
        for j=0,neighbors:size()-1 do
local other=neighbors:get(j)
if not done[other] and other:size()>0 then markCell(cells,other); done[other]=true end
        end
    end
    worlds:clear()
    dirty:clear()
    if self.boundCell and api.scratchCell(self.boundCell) then
        if not self.converter then self.converter=WorldRegionToMetaGrid.new(self,nil,self.boundCell) end
        self.converter:clientProcessBuildings(cells)
        cells:clear()
    end
end
local sparse
local private=setmetatable({},{__mode='k'})
local function current(cell)
    if not cell or cell==api.cell then
        if not sparse then sparse=DataRoot.new() end
        return sparse
    end
    if api.scratchCell(cell) then
        if not private[cell] then
private[cell]=DataRoot.new()
private[cell].boundCell=cell
        end
        return private[cell]
    end
end
function R.getDataRoot(owner) return current(owner) end
function R.getSquareFlags(x,y,z) return current():getSquareFlags(x,y,z) end
function R.getDataChunk(x,y) return current():getDataChunk(x,y) end
function R.getChunkRegion(x,y,z) return current():getIsoChunkRegion(x,y,z) end
function R.getIsoWorldRegion(x,y,z) return current():getIsoWorldRegion(x,y,z) end
function R.getIsoWorldRegionsInCell(x,y,out) return current():getIsoWorldRegionsInCell(x,y,out) end
function nav:setIsoWorldRegion(w)
    self.hasSetIsoWorldRegion=w~=nil
    self.isoWorldRegion=w
end
function nav:ResetIsoWorldRegion() self:setIsoWorldRegion(nil) end
function nav:getIsoWorldRegion()
    if self:getZ()<0 then return end
    local data=current(self:getCell())
    if data then return data:getIsoWorldRegion(self:getX(),self:getY(),self:getZ()) end
end
-- Jobs are staged in memory. A request's connection or save bit is
-- metadata only and never confers a transport or native save capability.
local jobs,base,batch={},{},{}
RegionJobManager=jobs
local pools={}
RegionJob={}
function RegionJob.new(kind) return setmetatable({kind=kind},meta(base)) end
function base:getJobType() return self.kind end
local function define(name,methods,init)
    local cls={}
    local mt=meta(setmetatable(methods,{__index=base}))
    pools[name]={first=1,last=0}
    function cls.new()
        local kinds=api.enumClass('zombie.iso.areas.isoregion.jobs.RegionJobType')
        local t=setmetatable({kind=kinds[name],class=name},mt)
        if init then init(t) end
        return t
    end
    jobs['alloc'..name]=function(...)
        local p=pools[name]
        local t
        if p.first<=p.last then
t=p[p.first]
p[p.first]=nil
p.first=p.first+1
        else t=cls.new() end
        t.pooled=false
        if t.assign then t:assign(...) end
        return t
    end
    return cls
end
function jobs.release(t)
    local p=pools[t.class]
    if not p or t.pooled then return end
    if t.reset then t:reset() end
    t.pooled=true
    if p.first>p.last then p.first,p.last=1,0 end
    p.last=p.last+1
    p[p.last]=t
end
local change,apply,send={},{},{}
function change:assign(x,y,z,f) self.x,self.y,self.z,self.flags=x,y,z,f end
function change:getWorldSquareX() return self.x end
function change:getWorldSquareY() return self.y end
function change:getWorldSquareZ() return self.z end
function change:getNewSquareFlags() return self.flags end
function apply:setSaveToDisk(v) self.save=v==true end
function apply:isSaveToDisk() return self.save end
function apply:reset() self.save=false end
apply.assign=apply.setSaveToDisk
function send:assign(conn) self.target=conn end
function send:reset() self.target=nil end
function send:getTargetConn() return self.target end
JobSquareUpdate=define('SquareUpdate',change,function(t) t:assign(0,0,0,0) end)
JobApplyChanges=define('ApplyChanges',apply,apply.reset)
JobServerSendFullData=define('ServerSendFullData',send)
JobDebugResetAllData=define('DebugResetAllData',{})
function batch:reset()
    self.count,self.length,self.stamp,self.target=0,0,-1,nil
    self.buffer:clear()
end
JobChunkUpdate=define('ChunkUpdate',batch,function(t)
    t.buffer=ByteBuffer.allocate(R.CHUNKS_DATA_PACKET_SIZE)
    t:reset()
end)
batch.getTargetConn=send.getTargetConn
batch.setTargetConn=send.assign
function batch:getChunkCount() return self.count end
function batch:getBuffer() return self.buffer end
function batch:getNetTimeStamp() return self.stamp end
function batch:setNetTimeStamp(v) self.stamp=v end
function batch:canAddChunk()
    return self.buffer:position()+R.SINGLE_CHUNK_PACKET_SIZE<self.buffer:capacity()
end
function batch:startBufferBlock()
    local b=self.buffer
    if self.count==0 then b:position(0); b:putInt(0); b:putInt(0) end
    local start=b:position()
    b:putInt(0)
    return start
end
function batch:endBufferBlock(start)
    local b=self.buffer
    self.length,self.count=b:position(),self.count+1
    b:position(start)
    b:putInt(self.length-start)
    b:position(0)
    b:putInt(self.length)
    b:putInt(self.count)
    b:position(self.length)
end
local function addFrame(self,x,y,write,top)
    if not self:canAddChunk() or not validLayer(top) then return false end
    local b=self.buffer
    if b:remaining()<28+64*(top+1)+(self.count==0 and 8 or 0) then return false end
    local start=self:startBufferBlock()
    b:putInt(251)
    b:putInt(x)
    b:putInt(y)
    write(b)
    self:endBufferBlock(start)
    return true
end
function batch:addChunkFromDataChunk(c)
    return addFrame(self,c:getChunkX(),c:getChunkY(),function(out) c:save(out) end,c.highestZ)
end
function batch:addChunkFromIsoChunk(c)
    return addFrame(self,c.wx,c.wy,function(out) ChunkUpdate.writeIsoChunkIntoBuffer(c,out) end,c:getMaxLevel())
end
local function frame(b)
    local start=b:position()
    local size,version,x,y=b:getInt(),b:getInt(),b:getInt(),b:getInt()
    local mark=b:position()
    local inner,z,count=b:getInt(),b:getInt(),b:getInt()
    assert(validLayer(z) and count==(z+1)*64 and inner==12+count and size==16+inner
        and count<=b:remaining(),'invalid region block')
    b:position(start+size)
    return {version=version,x=x,y=y,start=mark,finish=start+size}
end
function batch:addChunkFromFile(input)
    local out=self.buffer
    if out:position()+input:limit()>=out:capacity() then return false end
    local v=api.bufferCursor(input)
    local row=frame(v)
    if out:remaining()<row.finish-input:position()+(self.count==0 and 8 or 0) then return false end
    local start=self:startBufferBlock()
    out:putInt(row.version)
    out:putInt(row.x)
    out:putInt(row.y)
    v:position(row.start)
    v:limit(row.finish)
    out:put(v)
    self:endBufferBlock(start)
    input:position(row.start)
    return true
end
local function records(b)
    local start=b:position()
    local bytes,count=b:getInt(),b:getInt()
    assert(bytes>=8 and bytes<=65536 and bytes-8<=b:remaining() and count>=0
        and count<=math.floor((bytes-8)/92),'invalid region packet')
    b:limit(start+bytes)
    local rows={}
    for i=1,count do rows[i]=frame(b) end
    assert(b:remaining()==0,'trailing region packet bytes')
    return rows,bytes
end
function batch:readChunksPacket(data,known)
    local b=api.bufferCursor(self.buffer)
    b:position(0)
    local rows,bytes=records(b)
    for _,r in ipairs(rows) do
        local q=data.select
        q:reset(r.x*8,r.y*8,0,true,false)
        b:position(r.start)
        q.chunk:load(b,r.version,true)
        q.chunk:setDirtyAllActive()
        unique(known,hash(r.x,r.y))
    end
    self.buffer:position(bytes)
    return true
end
function batch:saveChunksToNetBuffer(output)
    local b=api.bufferCursor(self.buffer)
    b:position(0)
    b:limit(self.length)
    output:put(b)
    return true
end
function batch:readChunksFromNetBuffer(input,stamp)
    local b=api.bufferCursor(input)
    local start=b:position()
    local rows,bytes=records(b)
    b:position(start)
    self.buffer:clear()
    self.buffer:put(b)
    self.stamp,self.length,self.count=stamp,bytes,#rows
    return true
end
local cache,cacheDir,headerFile={},nil,nil
local diskWorker
local function directory()
    local fs=ZomboidFileSystem.instance
    local dir=fs:getFileInCurrentSave('isoregiondata')
    if not cacheDir or cacheDir:getPath()~=dir:getPath() then
        cache,cacheDir,headerFile={},dir,fs:getFileInCurrentSave('isoregiondata','RegionHeader.bin')
    end
    return fs,dir
end
function R.getDirectory() directory() return cacheDir end
function R.getHeaderFile() directory() return headerFile end
local function chunkName(x,y) return string.format('datachunk_%d_%d.bin',x,y) end
function R.getChunkFile(x,y)
    local fs=directory()
    local id=hash(x,y)
    if not cache[id] then cache[id]=fs:getFileInCurrentSave('isoregiondata',chunkName(x,y)) end
    return cache[id]
end
local function noSave() return getCore().isNoSave and getCore():isNoSave() end
local function saveImage(name,image)
    local path=ZomboidFileSystem.instance:getFileNameInCurrentSave('isoregiondata',name)
    api.chunkSaveImage(path,image)
end
local function staged(job)
    local b=api.bufferCursor(job.buffer)
    b:position(0)
    b:limit(job.length)
    local rows,bytes=records(b)
    assert(#rows==job.count and job.length==bytes,'incorrect region frame count')
    return b,rows,bytes
end
function batch:saveChunksToDisk()
    if noSave() then return true end
    if self.count<=0 then return false end
    local b,rows,bytes=staged(self)
    for _,r in ipairs(rows) do
        assert(r.version==251,'unsupported region version')
        local block=ByteBuffer.allocate(r.finish-r.start+16)
        b:limit(r.finish)
        b:position(r.start-16)
        block:put(b)
        saveImage(chunkName(r.x,r.y),block)
    end
    self.buffer:position(bytes)
    return true
end
local worker={}
local workerMeta=meta(worker)
local owned=setmetatable({},{__mode='k'})
IsoRegionWorker={}
local function newWorker(data,owner)
    local t=setmetatable({rootBuffer=data,owner=owner,queue={},known=ArrayList.new(),
        discovered={},pending={},lastCount=0},workerMeta)
    owned[t]={owner=owner}
    return t
end
function IsoRegionWorker.new()
    local t=newWorker(DataRoot.new(),api.cell)
    IsoRegionWorker.instance=t
    return t
end
local function alive(w)
    local r=owned[w]
    return r and not w.finished and w.rootBuffer and r.owner==w.owner
        and (w.owner==api.cell or api.scratchCell(w.owner))
end
function worker:EnqueueJob(job)
    if not alive(self) or job.pooled then return end
    assert(#self.queue+#self.pending<8192,'too many region jobs')
    self.queue[#self.queue+1]=job
end
function worker:ApplyChunkChanges(save) self:EnqueueJob(jobs.allocApplyChanges(save~=false)) end
function worker:getRootBuffer() return self.rootBuffer end
function worker:setRootBuffer(data) self.rootBuffer=data end
function worker:readSurroundingChunks(x,y,dimension,applyChanges,force)
    if not api.scratchCell(self.owner) then return end
    local side,width=1,IsoChunkMap.chunkGridWidth
    if dimension>0 and dimension<=width then
        side=math.floor(dimension/2)
        if side*2>=width then side=side-1 end
    end
    local packet=jobs.allocChunkUpdate()
    local added=false
    for a=x-side,x+side do for b=y-side,y+side do
        local c=self.owner:getChunk(a,b)
        local id=hash(a,b)
        if c and (force or not self.discovered[id]) and validLayer(c:getMaxLevel()) then
if not packet:canAddChunk() then self:EnqueueJob(packet); packet=jobs.allocChunkUpdate() end
if packet:addChunkFromIsoChunk(c) then self.discovered[id],added=true,true end
        end
    end end
    if packet:getChunkCount()>0 then self:EnqueueJob(packet) else jobs.release(packet) end
    if added and applyChanges then self:ApplyChunkChanges() end
end
function worker:addSquareChangedJob(x,y,z,removal,value)
    if not validLayer(z) then return end
    local cx,cy=trunc(x/8),trunc(y/8)
    if self.discovered[hash(cx,cy)] or self.rootBuffer:getDataChunk(cx,cy) then
        self:EnqueueJob(jobs.allocSquareUpdate(x,y,z,value))
        self:readSurroundingChunks(cx,cy,7,false)
        self:ApplyChunkChanges()
    elseif not removal then self:readSurroundingChunks(cx,cy,7,true) end
end
local function canReceive(owner,target)
    if not target or not api.scratchCell(owner) then return false end
    local ready=false
    api.eachInventoryConnection(owner,function(view) if view==target then ready=true end end)
    return ready
end
local function transmit(self,packet)
    if not isServer() or not api.scratchCell(self.owner) or packet.count==0 then return end
    local image=api.entityBuffer(packet.length+8)
    image:putLong(GameTime.getServerTime())
    packet:saveChunksToNetBuffer(image)
    image:flip()
    local delivered={}
    api.eachInventoryConnection(self.owner,function(view)
        if not delivered[view] and (not packet.target or view==packet.target) then
delivered[view]=true
api.deliverPreviewFrame(self.owner,nil,0,0,'IsoRegionServerPacket',image,nil,view)
        end
    end)
end
local function eachPacket(source,consume,target)
    local all=ArrayList.new()
    source:getAllChunks(all)
    local job=jobs.allocChunkUpdate()
    job:setTargetConn(target)
    for i=0,all:size()-1 do
        if not job:canAddChunk() then
consume(job)
jobs.release(job)
job=jobs.allocChunkUpdate()
job:setTargetConn(target)
        end
        assert(job:addChunkFromDataChunk(all:get(i)),'invalid region source chunk')
    end
    if job:getChunkCount()>0 then consume(job) end
    jobs.release(job)
end
function worker:create()
    if not alive(self) or self.running then return end
    local state=owned[self]
    -- The script thread advances both maps at an apply barrier. Only the
    -- published map may rebuild a private cell's room and building views.
    state.front=self.rootBuffer
    local back=DataRoot.new()
    eachPacket(state.front,function(job) job:readChunksPacket(back,self.known) end)
    back:processDirtyChunks()
    back.changedCells:clear()
    self.rootBuffer=back
    self.running=true
end
local function writeHeader(self)
    local size=self.known:size()
    if diskWorker~=self or noSave() or size<=self.lastCount or size>65536 then return end
    local data=ByteBuffer.allocate(8+size*4)
    data:putInt(251):putInt(size)
    for i=0,size-1 do data:putInt(self.known:get(i)) end
    saveImage('RegionHeader.bin',data)
    self.lastCount=size
end
local function finish(self,job)
    if self==diskWorker and not noSave() then
        local ok,message=api.protectedCall(job.saveChunksToDisk,job)
        if not ok then R.warn(tostring(message)) end
    end
    transmit(self,job)
end
local function cycle(self,data)
    for _,job in ipairs(self.pending) do
        if job.class=='SquareUpdate' then
data:updateExistingSquare(job.x,job.y,job.z,job.flags)
        elseif job.class=='ChunkUpdate' then job:readChunksPacket(data,self.known)
        elseif job.class=='ApplyChanges' then data:processDirtyChunks() end
    end
end
function worker:thread_run_batched_jobs()
    if not alive(self) or not self.running or #self.pending==0 then return end
    local state=owned[self]
    local back,front=self.rootBuffer,state.front
    if not front or front==back then return end
    cycle(self,back)
    if front==sparse or private[self.owner]==front then
        if self.owner==api.cell then sparse=back else private[self.owner]=back end
        back.worker,front.worker=self,nil
        back.previousFlags=front.previousFlags
        back.boundCell,front.boundCell=front.boundCell,nil
    end
    state.front,self.rootBuffer=back,front
    if back.boundCell and api.scratchCell(back.boundCell) then
        if not back.converter then back.converter=WorldRegionToMetaGrid.new(back,nil,back.boundCell) end
        back.converter:clientProcessBuildings(back.changedCells)
    end
    back.changedCells:clear()
    cycle(self,front)
    front.changedCells:clear()
    if self.savePending and not isClient() then
        for i=#self.pending,1,-1 do
local job=self.pending[i]
if job.class=='ChunkUpdate' then finish(self,job)
elseif job.class=='SquareUpdate' then
    local chunk=front:getDataChunk(trunc(job.x/8),trunc(job.y/8))
    if chunk then
        local update=jobs.allocChunkUpdate()
        if update:addChunkFromDataChunk(chunk) then finish(self,update) end
        jobs.release(update)
    end
end
        end
        local ok,message=api.protectedCall(writeHeader,self)
        if not ok then R.warn(tostring(message)) end
    end
    for _,job in ipairs(self.pending) do jobs.release(job) end
    self.pending,self.savePending={},nil
end
function worker:thread_main_loop()
    if not alive(self) then return end
    self:create()
    local queue,applyIndex=self.queue,nil
    self.queue={}
    for i,job in ipairs(self.pending) do if job.class=='ApplyChanges' then applyIndex=i end end
    for _,job in ipairs(queue) do
        local kind=job.class
        if kind=='ServerSendFullData' then
local target=job:getTargetConn()
if isServer() and canReceive(self.owner,target) then
    eachPacket(self.rootBuffer,function(part) transmit(self,part) end,target)
end
jobs.release(job)
        elseif kind=='DebugResetAllData' then
self.rootBuffer:resetAllData()
owned[self].front:resetAllData()
self.discovered,self.lastCount={},0
self.known:clear()
jobs.release(job)
        elseif kind=='ApplyChanges' or kind=='SquareUpdate' or kind=='ChunkUpdate' then
if kind=='ApplyChanges' then
    if applyIndex then
        local prior=table.remove(self.pending,applyIndex)
        job:setSaveToDisk(job:isSaveToDisk() or prior:isSaveToDisk())
        jobs.release(prior)
    end
    applyIndex=#self.pending+1
    self.savePending=job:isSaveToDisk()
end
self.pending[#self.pending+1]=job
        else jobs.release(job) end
    end
    if applyIndex then self:thread_run_batched_jobs() end
end
local function drain(w)
    if not alive(w) or w.processing then return end
    w.processing=true
    local ok,message=api.protectedCall(w.thread_main_loop,w)
    w.processing=false
    if not ok then error(message,0) end
end
local function forCell(data,owner)
    if not data then return end
    if not data.worker or data.worker.finished then data.worker=newWorker(data,owner) end
    return data.worker
end
function R.getRegionWorker(owner)
    owner=owner or api.cell
    return forCell(current(owner),owner)
end
function worker:stop()
    self.finished=true
    self.running=false
    if #self.queue+#self.pending>0 then R.warn('Stopped region worker with pending jobs') end
    for _,list in ipairs({self.queue,self.pending}) do
        for _,job in ipairs(list) do jobs.release(job) end
    end
    self.queue,self.pending={},{}
    self.rootBuffer,self.discovered,self.known=nil,nil,nil
    owned[self]=nil
    if diskWorker==self then diskWorker=nil end
    if IsoRegionWorker.instance==self then IsoRegionWorker.instance=nil end
end
function worker:addDebugResetJob()
    if not isServer() and not isClient() then self:EnqueueJob(jobs.allocDebugResetAllData()) end
end
function worker:update()
    if not alive(self) or #self.queue==0 then return end
    drain(self)
end
function R.reset()
    if sparse then
        sparse.previousFlags=0
        if sparse.worker then sparse.worker:stop() end
        sparse=nil
    end
    for c,data in pairs(private) do
        if data.worker then data.worker:stop() end
        private[c]=nil
    end
    cache,cacheDir,headerFile,diskWorker={},nil,nil,nil
    R.squareChangePerTick=0
end
local filenames={}
function filenames:accept(dir,name)
    name=name or dir:getName()
    return name:sub(1,10)=='datachunk_' and name:sub(-4)=='.bin'
end
local function fileFilter(owner) return setmetatable({worker=owner},{__index=filenames,__metatable=false}) end
local function header()
    local file=R.getHeaderFile()
    local rows={}
    if not file:exists() then return rows end
    assert(file:length()>=8 and file:length()<=262152,'invalid region header size')
    local b=assert(api.deviceBuffer(file:getPath()),'unavailable region header')
    local version,n=b:getInt(),b:getInt()
    assert(version==251 and n>=0 and n<=65536 and b:remaining()==4*n,'invalid region header')
    for i=1,n do rows[b:getInt()]=true end
    return rows
end
local function readImage(file)
    assert(file:isFile() and file:length()>=92 and file:length()<=2076,'invalid region file size')
    local b=assert(api.deviceBuffer(file:getPath()),'unavailable region chunk')
    local row=frame(b)
    assert(row.version==251 and b:remaining()==0 and file:getName()==chunkName(row.x,row.y),'invalid region chunk name or version')
    b:position(0)
    return b,hash(row.x,row.y)
end
function worker:loadSaveMap()
    if not alive(self) or isClient() or diskWorker and diskWorker~=self then return end
    local known=header()
    local files=R.getDirectory():listFiles(fileFilter(self)) or {}
    assert(#files<=65536,'too many region chunks')
    local job=jobs.allocChunkUpdate()
    local count=0
    for _,file in ipairs(files) do
        local ok,b,id=api.protectedCall(readImage,file)
        if not ok then R.warn(tostring(b))
        elseif not self.discovered[id] then
if not job:canAddChunk() then self:EnqueueJob(job) job=jobs.allocChunkUpdate() end
if job:addChunkFromFile(b) then
    self.discovered[id]=true
    count=count+1
    if not known[id] then R.warn('Unlisted region chunk '..file:getName()) end
    known[id]=nil
end
        end
    end
    if job:getChunkCount()>0 then self:EnqueueJob(job) else jobs.release(job) end
    if count>0 then self:ApplyChunkChanges(false) end
    local missing=0
    for _ in pairs(known) do missing=missing+1 end
    if missing>0 then R.warn(tostring(missing)..' region chunks missing from the private save') end
end
function worker:load()
    if isClient() or not alive(self) then return end
    local ok,message=api.protectedCall(self.loadSaveMap,self)
    if not ok then R.warn(tostring(message)) end
end
function R.init(owner)
    owner=owner or api.cell
    if owner~=api.cell and not api.scratchCell(owner) then return end
    local old=current(owner)
    if old.worker then old.worker:stop() end
    if owner==api.cell then sparse=nil else private[owner]=nil end
    cache,cacheDir,headerFile={},nil,nil
    api.prepareRegionDirectory()
    directory()
    local t=R.getRegionWorker(owner)
    diskWorker,IsoRegionWorker.instance=t,t
    t:create()
    t:load()
    t:update()
end
function worker:readClientRequestFullUpdatePacket(input,connection)
    if not isServer() or not alive(self) or not canReceive(self.owner,connection) then return end
    self:EnqueueJob(jobs.allocServerSendFullData(connection))
end
function R.receiveClientRequestFullDataChunks(input,connection)
    if not connection or not isServer() or not api.soundConnectionIndex(connection) then return end
    local player=GameServer.getAnyPlayerFromConnection(connection)
    if not api.isPreviewPlayer(player) then return end
    local cell=player:getCell()
    if not canReceive(cell,connection) then return end
    local w=R.getRegionWorker(cell)
    if w then w:readClientRequestFullUpdatePacket(input,connection) w:update() end
end
function R.ResetAllDataDebug()
    if Core.debug and not isClient() and not isServer() then R.getRegionWorker():addDebugResetJob() end
end
function R.forceRecalcSurroundingChunks()
    if not Core.debug or isClient() then return end
    local player=getPlayer()
    if not player then return end
    local c=player:getCell()
    local data=current(c)
    if not data then return end
    R.log('Recalculating surrounding regions',Color.yellow)
    local w=forCell(data,c)
    w:readSurroundingChunks(trunc(math.floor(player:getX())/8),trunc(math.floor(player:getY())/8),
        IsoChunkMap.chunkGridWidth-2,true,true)
    w:update()
end
function R.update()
    local changed=R.squareChangePerTick or 0
    if Core.debug and changed>20 then R.warn(tostring(changed)..' region squares changed in a single tick') end
    R.squareChangePerTick=0
    if sparse and sparse.worker then sparse.worker:update() end
    for _,d in pairs(private) do if d.worker then d.worker:update() end end
    R.getLogger():update()
end
function R.setPreviousFlags(sq)
    local d=current(sq and sq:getCell())
    if d then d.previousFlags=R.calculateSquareFlags(sq) end
end
function R.squareChanged(sq,removal)
    if not sq or not validLayer(sq:getZ()) then return end
    local owner=sq:getCell()
    local data=current(owner)
    if not data then return end
    local value=R.calculateSquareFlags(sq)
    if value==(data.previousFlags or 0) then return end
    data.previousFlags=0
    R.squareChangePerTick=(R.squareChangePerTick or 0)+1
    local x,y,z=sq:getX(),sq:getY(),sq:getZ()
    local w=forCell(data,owner)
    w:addSquareChangedJob(x,y,z,removal,value)
    drain(w)
end
"#;
// CPU-only square and chunk visibility data, scoped to the owning
// cell. Queries never fetch absent chunks from disk.
const OCCLUSION_DATA: &str = r#"
local api,nav=...
local dedicated=isServer()
local occlusion,epoch={},0
local function meta(mt) return {__index=mt,__metatable=false} end
local om=meta(occlusion)
IsoGridOcclusionData={MAXBUILDINGOCCLUDERS=3}
function IsoGridOcclusionData.new(square)
    return setmetatable({ownerSquare=square,objectEpoch=-1,initialized=false,leftOrphan=false,rightOrphan=false,
        left=ArrayList.new(),right=ArrayList.new(),all=ArrayList.new()},om)
end
function IsoGridOcclusionData.SquareChanged() epoch=(epoch+1)%2147483648 end
function occlusion:Reset()
    self.initialized,self.leftOrphan,self.rightOrphan=false,false,false
    self.left:clear()
    self.right:clear()
    self.all:clear()
    self.objectEpoch=-1
end
local function collect(list,b)
    if not list:contains(b) then list:add(b) end
end
function occlusion:GetBuildingFloorsProjectedOnSquare(out,x,y,start)
    local cell=self.ownerSquare:getCell()
    local orphan=false
    for z=start,(IsoCell.maxHeight or 32)-1 do
        local sq=cell:getGridSquare(x,y,z)
        if sq then
local b=sq:getBuilding()
if not b then
    b=sq:getRoofHideBuilding()
    if z>0 and b and b:isEntirelyEmptyOutside() then b,orphan=nil,true end
end
local below=z-1
while not b and below>=0 do
    local tile=cell:getGridSquare(x,y,below)
    if tile then b=tile:getBuilding() or tile:getRoofHideBuilding() end
    below=below-1
end
if b then collect(out,b)
elseif z~=0 and sq:getPlayerBuiltFloor() then orphan=true end
        end
        x,y=x+3,y+3
    end
    return orphan
end
function occlusion:LazyInitializeSoftOccluders()
    local sq=self.ownerSquare
    local x,y,z=sq:getX(),sq:getY(),sq:getZ()
    local function row(out,a,b,n)
        local orphan=false
        for i=0,n do
if self:GetBuildingFloorsProjectedOnSquare(out,x+a+i,y+b+i,z) then orphan=true end
        end
        return orphan
    end
    local shared=ArrayList.new()
    local common=row(shared,0,0,3)
    self.leftOrphan=row(self.left,0,1,2) or common
    self.rightOrphan=row(self.right,1,0,2) or common
    for _,list in ipairs({self.left,self.right}) do
        for i=0,shared:size()-1 do collect(list,shared:get(i)) end
        for i=0,list:size()-1 do collect(self.all,list:get(i)) end
    end
    self.initialized=true
end
local function prepare(self,filter)
    if self.objectEpoch~=epoch then
        if self.initialized then self:Reset() end
        self.objectEpoch=epoch
    end
    if not self.initialized then self:LazyInitializeSoftOccluders() end
    if type(filter)=='table' and filter.name then return filter:name() end
    return filter
end
function occlusion:getCouldBeOccludedByOrphanStructures(filter)
    local side=prepare(self,filter)
    if side=='Left' then return self.leftOrphan end
    if side=='Right' then return self.rightOrphan end
    return self.leftOrphan or self.rightOrphan
end
function occlusion:getBuildingsCouldBeOccluders(filter)
    local side=prepare(self,filter)
    return side=='Left' and self.left or side=='Right' and self.right or self.all
end
function nav:getOcclusionData() return self.occlusionDataCache end
function nav:getOrCreateOcclusionData()
    if not self.occlusionDataCache then self.occlusionDataCache=IsoGridOcclusionData.new(self) end
    return self.occlusionDataCache
end
local poly={dirtyObstacleCounter=0}
VisibilityPolygon2={instance=poly,ChunkData={},ChunkLevelData={}}
function VisibilityPolygon2.getInstance() return poly end
function poly:addChunkToWorld(chunk) self.dirtyObstacleCounter=self.dirtyObstacleCounter+1 end
local cut={perPlayerData={}}
for i=0,3 do cut.perPlayerData[i]={} end
FBORenderCutaways={instance=cut,ChunkLevelsData={},ChunkLevelData={},OrphanStructures={}}
function FBORenderCutaways.getInstance() return cut end
function cut:isRoofRoomSquare(sq)
    return sq~=nil and sq:getZ()~=0 and sq:getRoomID()==-1 and sq.associatedBuilding~=nil and sq:TreatAsSolidFloor()
end
function cut:squareChanged(square)
    for i=0,(IsoPlayer.numPlayers or 0)-1 do self.perPlayerData[i].checkSquare=nil end
end
local visual,layer,orphans,group={},{},{},{}
local vm,lm,orphanMeta,gm=meta(visual),meta(layer),meta(orphans),meta(group)
function VisibilityPolygon2.ChunkData.new(chunk)
    return setmetatable({chunk=chunk,levelData={},visual=true},gm)
end
function FBORenderCutaways.ChunkLevelsData.new(chunk)
    return setmetatable({chunk=chunk,levelData={},visual=false},gm)
end
function group:getDataForLevel(z)
    if z< -32 or z>31 or z%1~=0 then return end
    local data=self.levelData[z+32]
    if not data then
        if self.visual then data=VisibilityPolygon2.ChunkLevelData.new(self,z)
        else data=FBORenderCutaways.ChunkLevelData.new(z); data.levelsData=self end
        self.levelData[z+32]=data
    end
    return data
end
function group:invalidateAll()
    for z=self.chunk:getMinLevel(),self.chunk:getMaxLevel() do
        local cached=self.levelData[z+32]
        if cached then cached.adjacentChunkLoadedCounter=0 end
    end
end
function group:removeFromWorld()
    for _,d in pairs(self.levelData) do d:removeFromWorld() end
end
function VisibilityPolygon2.ChunkLevelData.new(parent,z)
    return setmetatable({chunkData=parent,level=z,adjacentChunkLoadedCounter=-1,
        allWalls=ArrayList.new(),solidSquares=ArrayList.new()},vm)
end
function visual:invalidate()
    self.adjacentChunkLoadedCounter=-1
    poly.dirtyObstacleCounter=poly.dirtyObstacleCounter+1
end
function visual:removeFromWorld()
    self.adjacentChunkLoadedCounter=-1
    self.allWalls:clear()
    self.solidSquares:clear()
end
function FBORenderCutaways.OrphanStructures.new(owner)
    return setmetatable({chunkLevelData=owner,playerInRange={},hasOrphanStructures=false,
        isOrphanStructureSquare=0,adjacentChunkLoadedCounter=0},orphanMeta)
end
function orphans:resetForStore()
    local value=api.enumClass('zombie.iso.fboRenderChunk.FBORenderCutaways$PlayerInRange').Unset
    for i=0,3 do self.playerInRange[i]=value end
    self.hasOrphanStructures,self.isOrphanStructureSquare,self.adjacentChunkLoadedCounter=false,0,0
end
local function clearFlags(self)
    self.adjacentChunkLoadedCounter=0
    self.hasCutawayNorthWallsOnWestEdge,self.hasCutawayNorthWallsOnEastEdge=false,false
    self.hasCutawayWestWallsOnNorthEdge,self.hasCutawayWestWallsOnSouthEdge=false,false
    for i=0,3 do
        local row=self.squareFlags[i] or {}
        for j=0,63 do row[j]=0 end
        self.squareFlags[i],self.occludingSquares[i]=row,0
    end
end
function FBORenderCutaways.ChunkLevelData.new(z)
    local data=setmetatable({level=z,exteriorWalls=ArrayList.new(),allWalls=ArrayList.new(),
        slopedSurfaces=ArrayList.new(),squareFlags={},occludingSquares={}},lm)
    data.orphanStructures=FBORenderCutaways.OrphanStructures.new(data)
    clearFlags(data)
    return data
end
function layer:shouldRenderSquare(i,sq)
    local chunk=sq and sq:getChunk()
    if not chunk or sq:getZ()~=self.level then return false end
    local n=sq:getX()-chunk.wx*8+(sq:getY()-chunk.wy*8)*8
    return self.squareFlags[i][n]%2==1
end
function layer:calculateOccludingSquares(player,x1,y1,x2,y2,grid)
    local old,mask=self.occludingSquares[player],0
    local chunk,z=self.levelsData.chunk,self.level
    for i=0,63 do
        local x,y=i%8,math.floor(i/8)
        local sq=chunk:getGridSquare(x,y,z)
        if sq then
local px,py=sq:getX()-z*3,sq:getY()-z*3
if px>=x1 and py>=y1 and px<=x2 and py<=y2 and self:shouldRenderSquare(player,sq)
    and (sq:getVisionMatrix(0,0,-1) or not chunk:getGridSquare(x,y,z-1)) then
    local k=1+(px-x1)+(py-y1)*(x2-x1+1)
    grid[k]=math.max(grid[k] or 0,z)
    -- The original shift is 32-bit before conversion to long.
    local bit=2^(i%32)
    if math.floor(mask/bit)%2==0 then mask=mask+bit end
end
        end
    end
    if mask>=2147483648 then mask=mask-4294967296 end
    self.occludingSquares[player]=mask
    return old~=mask
end
function layer:removeFromWorld()
    self.exteriorWalls:clear()
    self.allWalls:clear()
    self.orphanStructures:resetForStore()
    clearFlags(self)
end
function api.installOcclusion(chunk)
    function chunk:getVispolyData()
        if not self.vispolyData then self.vispolyData=VisibilityPolygon2.ChunkData.new(self) end
        return self.vispolyData
    end
    function chunk:getVispolyDataForLevel(z) return self:getVispolyData():getDataForLevel(z) end
    function chunk:invalidateVispolyChunkLevel(z)
        if not dedicated then self:getVispolyDataForLevel(z):invalidate() end
    end
    function chunk:getCutawayData()
        if not self.cutawayData then self.cutawayData=FBORenderCutaways.ChunkLevelsData.new(self) end
        return self.cutawayData
    end
    function chunk:getCutawayDataForLevel(z) return self:getCutawayData():getDataForLevel(z) end
end
function nav:invalidateVispolyChunkLevel()
    local chunk=self:getChunk()
    if chunk then chunk:invalidateVispolyChunkLevel(self:getZ()) end
end
local ambient={}
FMODAmbientWalls={getInstance=function() return ambient end}
function ambient:squareChanged(sq)
    local chunk=sq and sq:getChunk()
    local d=chunk and chunk.getLevelData and chunk:getLevelData(sq:getZ())
    if d and d.fmodAmbientWallLevelData then d.fmodAmbientWallLevelData.dirty=true end
end
function nav:setSquareChanged()
    self:setCachedIsFree(false)
    MapCollisionData.instance:squareChanged(self)
    PolygonalMap2.instance:squareChanged(self)
    IsoGridOcclusionData.SquareChanged()
    IsoRegions.squareChanged(self)
end
"#;
// Clip the convex footprints used by the navigation layers. On each
// directed input edge, intersect all the other half-planes and sweep
// their entry/exit parameters. Only spans with different filled sides
// survive. A coincident edge contributes to just one side of the span.
fn path_clip(lua: &Lua, paths: Table) -> mlua::Result<Table> {
    use std::collections::{BTreeMap, BTreeSet};
    type Point = (i64, i64);
    const SCALE: f64 = 100_000.0;
    struct Footprint {
        points: Vec<Point>,
        cut: bool,
        min: Point,
        max: Point,
    }
    fn turn(a: Point, b: Point, c: Point) -> i128 {
        (b.0-a.0) as i128 * (c.1-a.1) as i128 - (b.1-a.1) as i128 * (c.0-a.0) as i128
    }
    fn area(ring: &[Point]) -> i128 {
        ring.iter().zip(ring.iter().cycle().skip(1)).map(|(&a,&b)| turn((0,0),a,b)).sum()
    }
    fn contains(ring: &[Point], p: Point) -> bool {
        let mut odd = false;
        for (&a,&b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            if (a.1 > p.1) != (b.1 > p.1) && (turn(a,b,p)>0) == (b.1>a.1) {
                odd = !odd;
            }
        }
        odd
    }
    fn position(a: Point, b: Point, t: f64) -> Point {
        (a.0+((b.0-a.0) as f64*t).round() as i64, a.1+((b.1-a.1) as f64*t).round() as i64)
    }
    fn bounds(a: Point, b: Point, poly: &Footprint) -> Option<(f64,f64,bool,bool)> {
        let (mut start, mut end)=(0.0_f64,1.0_f64);
        let (mut left, mut right)=(true,true);
        for (&c,&d) in poly.points.iter().zip(poly.points.iter().cycle().skip(1)) {
            let p=turn(c,d,a);
            let q=turn(c,d,b);
            if p<0 && q<0 { return None; }
            if p==0 && q==0 {
                left=(d.0-c.0) as i128*(b.0-a.0) as i128+(d.1-c.1) as i128*(b.1-a.1) as i128>0;
                right=!left;
            } else if p<0 {
                start=start.max(p as f64/(p-q) as f64);
            } else if q<0 {
                end=end.min(p as f64/(p-q) as f64);
            }
            if start>=end { return None; }
        }
        Some((start,end,left,right))
    }
    let n=paths.raw_len();
    if n>4096 { return Err(super::bad()); }
    let mut polys=Vec::with_capacity(n);
    let mut vertices=0;
    for i in 1..=n {
        let row: Table=paths.raw_get(i)?;
        let count=row.raw_len();
        if !(6..=128).contains(&count) || count%2!=0 { return Err(super::bad()); }
        vertices+=count/2;
        if vertices>32768 { return Err(super::bad()); }
        let mut p=Footprint{points:Vec::with_capacity(count/2),cut:row.raw_get("cut")?,
            min:(i64::MAX,i64::MAX),max:(i64::MIN,i64::MIN)};
        for j in (1..=count).step_by(2) {
            let x:f64=row.raw_get(j)?;
            let y:f64=row.raw_get(j+1)?;
            if !x.is_finite() || !y.is_finite() || x.abs()>2147483648.0 || y.abs()>2147483648.0 {
                return Err(super::bad());
            }
            let v=((x*SCALE).round() as i64,(y*SCALE).round() as i64);
            if p.points.last()==Some(&v) { continue; }
            p.min=(p.min.0.min(v.0),p.min.1.min(v.1));
            p.max=(p.max.0.max(v.0),p.max.1.max(v.1));
            p.points.push(v);
        }
        if p.points.first()==p.points.last() { p.points.pop(); }
        let signed=area(&p.points);
        if signed==0 { continue; }
        if signed<0 { p.points.reverse(); }
        let len=p.points.len();
        if (0..len).any(|j| turn(p.points[j],p.points[(j+1)%len],p.points[(j+2)%len])<0) {
            return Err(super::bad());
        }
        polys.push(p);
    }
    polys.sort_by_key(|p| p.min);
    let mut edges=BTreeMap::<Point,BTreeSet<Point>>::new();
    let mut events=Vec::new();
    let mut remaining=16_000_000_usize;
    let mut edge_count=0;
    for p in &polys {
        let mut nearby=Vec::new();
        for q in &polys {
            if q.min.0>p.max.0 { break; }
            if q.max.0>=p.min.0 && q.min.1<=p.max.1 && q.max.1>=p.min.1 {
                nearby.push(q);
            }
        }
        for (&a,&b) in p.points.iter().zip(p.points.iter().cycle().skip(1)) {
            events.clear();
            for q in &nearby {
                remaining=remaining.checked_sub(q.points.len()).ok_or_else(super::bad)?;
                if let Some((start,end,left,right))=bounds(a,b,q) {
                    let side=if q.cut {2} else {0};
                    for index in [left.then_some(side),right.then_some(side+1)].into_iter().flatten() {
                        events.push((start,index,1_i32));
                        events.push((end,index,-1));
                    }
                }
            }
            events.sort_unstable_by(|a,b| a.0.total_cmp(&b.0));
            let mut depth=[0_i32;4];
            let mut prior=a;
            for &(t,side,delta) in &events {
                let next=position(a,b,t);
                let left=depth[0]>0 && depth[2]==0;
                let right=depth[1]>0 && depth[3]==0;
                if next!=prior && left!=right {
                    let (start,end)=if left {(prior,next)} else {(next,prior)};
                    if edges.entry(start).or_default().insert(end) {
                        edge_count+=1;
                        if edge_count>65536 { return Err(super::bad()); }
                    }
                }
                depth[side]+=delta;
                prior=next;
            }
        }
    }
    let mut shells=Vec::new();
    let mut holes=Vec::new();
    while let Some((&start,_))=edges.first_key_value() {
        let mut ring=Vec::<Point>::new();
        let mut p=start;
        loop {
            let outgoing=edges.get_mut(&p).ok_or_else(super::bad)?;
            let next=if let Some(&prev)=ring.last() {
                let angle=|q:Point| {
                    let cross=turn(prev,p,q);
                    let dot=(p.0-prev.0) as f64*(q.0-p.0) as f64+(p.1-prev.1) as f64*(q.1-p.1) as f64;
                    (cross as f64).atan2(dot)
                };
                outgoing.iter().copied().max_by(|a,b| angle(*a).total_cmp(&angle(*b)))
            } else { outgoing.first().copied() }.ok_or_else(super::bad)?;
            outgoing.remove(&next);
            if outgoing.is_empty() { edges.remove(&p); }
            if ring.last().map_or(true,|&prev| turn(prev,p,next)!=0) { ring.push(p); }
            if next==start { break; }
            p=next;
        }
        if ring.len()>2 && turn(*ring.last().unwrap(),start,ring[1])==0 { ring.remove(0); }
        if ring.len()>32767 { return Err(super::bad()); }
        let signed=area(&ring);
        if signed>0 { shells.push((signed,ring,Vec::new())); }
        else if signed<0 { holes.push(ring); }
    }
    shells.sort_by_key(|p| p.0);
    for hole in holes {
        let shell=shells.iter_mut().find(|(_,outer,_)| contains(outer,hole[0])).ok_or_else(super::bad)?;
        shell.2.push(hole);
    }
    let output=lua.create_table()?;
    for (_,outer,inner) in shells {
        let polygon=lua.create_table()?;
        for ring in std::iter::once(outer).chain(inner) {
            let coords=ring.into_iter().flat_map(|(x,y)| [x as f64/SCALE,y as f64/SCALE]);
            polygon.raw_push(lua.create_sequence_from(coords)?)?;
        }
        output.raw_push(polygon)?;
    }
    Ok(output)
}

// Navigation records track detached script squares only. No path
// queue is forwarded to the authoritative world or native client.
const SQUARE_PATHS: &str = r#"
local api,float,intersects,pathClip=...
local f,t,dir=IsoFlagType,IsoObjectType,IsoDirections
local facing=GridSquareEdgeFacingDirection
-- The server only submits closed, convex world footprints with a zero
-- offset. All buffers are owned by the script instance.
local clipper={}
function clipper.new()
    local self=setmetatable({bb=ByteBuffer.allocate(64)},{__index=clipper,__metatable=false})
    self:newInstance()
    return self
end
function clipper:newInstance() self.paths,self.output={},nil end
function clipper:clear() self:newInstance() end
function clipper:addPath(count,buffer,cut,closed)
    assert(closed~=false and count>=3 and count<=64 and count%1==0,'invalid collision contour')
    local cursor=api.bufferCursor(buffer)
    cursor:position(0)
    local row={cut=cut==true}
    for i=1,count*2 do row[i]=cursor:getFloat() end
    self.paths[#self.paths+1]=row
end
function clipper:addPolygon(x,y,a,b,u,v,c,d)
    self.paths[#self.paths+1]={float(x),float(y),float(a),float(b),float(u),float(v),float(c),float(d),cut=false}
end
function clipper:addAABB(x,y,u,v) self:addPolygon(x,y,u,y,u,v,x,v) end
function clipper:clipAABB(x,y,u,v)
    self:addAABB(x,y,u,v)
    self.paths[#self.paths].cut=true
end
function clipper:addAABBBevel(x,y,u,v,r)
    local b=self.bb
    b:clear()
    x,y,u,v,r=float(x),float(y),float(u),float(v),float(r)
    for _,p in ipairs({x+r,y,u-r,y,u,y+r,u,v-r,u-r,v,x+r,v,x,v-r,x,y+r}) do b:putFloat(p) end
    self:addPath(8,b,false)
end
function clipper:generatePolygons()
    self.output=pathClip(self.paths)
    return #self.output
end
function clipper:getPolygon(i,b)
    local polygon=assert(self.output[i+1],'unknown polygon')
    local function write(ring)
        b:putShort(#ring/2)
        for _,v in ipairs(ring) do b:putFloat(v) end
    end
    b:clear()
    write(polygon[1])
    b:putShort(#polygon-1)
    for j=2,#polygon do write(polygon[j]) end
    local size=b:position()
    b:flip()
    return size
end
local function polygons(clip,target,z)
    local count=clip:generatePolygons()
    for i=0,count-1 do
        local size=2
        for _,ring in ipairs(clip.output[i+1]) do size=size+2+#ring*4 end
        local b=ByteBuffer.allocate(size)
        clip:getPolygon(i,b)
        target:readPolygon(b,z)
    end
end
local function pooled(class,create,reset)
    local stash={}
    local mt={__index=class,__metatable=false}
    function class.new()
        local value=setmetatable({},mt)
        if create then create(value) end
        return value
    end
    function class.alloc()
        local value=table.remove(stash) or class.new()
        value.pooled=false
        return value
    end
    function class:release()
        if self.pooled then return end
        if reset then reset(self) end
        self.pooled=true
        if #stash<512 then stash[#stash+1]=self end
    end
end
local slope={}
pooled(slope)
local function surface(sq,x,y)
    if not sq:hasSlopedSurface() then return end
    local v=slope.alloc()
    v.x,v.y,v.direction=x,y,sq:getSlopedSurfaceDirection()
    v.heightMin,v.heightMax=sq:getSlopedSurfaceHeightMin(),sq:getSlopedSurfaceHeightMax()
    return v
end
local function clearWindow(sq,north)
    local objects=sq:getSpecialObjects()
    for i=0,objects:size()-1 do
        local v=objects:get(i)
        local kind=api.edgeKind(v)
        if kind=='thumpable' and v:isWindow() and v:isNorth()==north then return not v:isBarricaded() end
        if kind=='window' and v:isNorth()==north then
return not v:isBarricaded() and not v:isInvincible() and (v:IsOpen() or v:isDestroyed() and v:isGlassRemoved())
        end
    end
    local frame=sq:getWindowFrame(north and facing.NORTH_SOUTH or facing.EAST_WEST)
    return frame~=nil and frame:canClimbThrough(nil)
end
local function obstructed(sq)
    if sq:HasStairs() then return false end
    local objects=sq:getSpecialObjects()
    for i=0,objects:size()-1 do
        local v=objects:get(i)
        if api.edgeKind(v)=='thumpable' and v:isThumpable() and v:isBlockAllTheSquare() then return true end
    end
    objects=sq:getObjects()
    for i=0,objects:size()-1 do
        local v=objects:get(i)
        if v and v.isMovedThumpable and v:isMovedThumpable() then return true end
    end
    return false
end
local function wall(sq,north,native)
    local nextSquare
    if not native then
        nextSquare=sq:getAdjacentSquare(north and dir.N or dir.W)
        if not nextSquare then return false end
    end
    local list=sq:getSpecialObjects()
    for i=0,list:size()-1 do
        local v=list:get(i)
        if api.edgeKind(v)=='thumpable' and not v:canClimbThrough(nil) and (not v:canClimbOver(nil)
or native and v:isTallHoppable()) and v:isThumpable() and not v:isBlockAllTheSquare() and not v:isDoor() then
if native then
    return (v:isCorner() or north and v:isWallN() or not north and v:isWallW()) and not v:isCanPassThrough()
end
if v:TestCollide(nil,sq,nextSquare) then return true end
        end
    end
    return false
end
local function bendable(sq,north)
    local objects=sq:getObjects()
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        if obj and BentFences.getInstance():isUnbentObject(obj) and (north and obj:isWallN() or not north and obj:isWallW()) then
return true
        end
    end
    return false
end
local function climbSide(sq)
    if not sq or sq.haveRoof or not sq:TreatAsSolidFloor() or IsoWindow.isSheetRopeHere(sq)
        or sq:getBuilding() or sq:has(f.water) or sq:has(f.CantClimb) or sq:isSolid() or sq:isSolidTrans() then return false end
    local above=sq:getCell():getGridSquare(sq:getX(),sq:getY(),sq:getZ()+1)
    return not above or (not above:HasSlopedRoof() or above:HasEave()) and not above:has(f.collideN)
end
local function climb(sq,d) return climbSide(sq) and climbSide(sq:getAdjacentSquare(d)) end
local function rope(sq)
    if not sq then return false end
    local z=sq:getZ()
    while sq do
        if not IsoWindow.isSheetRopeHere(sq) or not IsoWindow.canClimbHere(sq) then return false end
        if sq:TreatAsSolidFloor() then return sq:getZ()<z end
        sq=sq:getCell():getGridSquare(sq:getX(),sq:getY(),sq:getZ()-1)
    end
    return false
end
local baseBits={{f.solid,1},{f.collideW,2},{f.collideN,4},{t.stairsTW,8},{t.stairsMW,16},{t.stairsBW,32},
    {t.stairsTN,64},{t.stairsMN,128},{t.stairsBN,256},{f.solidfloor,512},{f.solidtrans,1024},
    {f.canPathW,8192},{f.canPathN,16384}}
local function bits(sq,native)
    local value=0
    local function add(bit)
        if math.floor(value/bit)%2==0 then value=value+bit end
    end
    for _,pair in ipairs(baseBits) do if sq:has(pair[1]) then add(pair[2]) end end
    if native then
        if sq:has(f.HoppableN) then add(16777216)
        elseif (sq:has(f.TallHoppableN) or sq:has(f.WallN) or sq:has(f.WallNTrans))
and climb(sq,dir.N) and climb(sq,dir.S) then add(1073741824) end
        if sq:has(f.HoppableW) then add(33554432)
        elseif (sq:has(f.TallHoppableW) or sq:has(f.WallW) or sq:has(f.WallWTrans))
and climb(sq,dir.W) and climb(sq,dir.E) then add(2147483648) end
    end
    if sq:has(f.windowW) or sq:has(f.WindowW) then
        add(2); add(2048)
        if clearWindow(sq,false) then add(1048576) end
    end
    if sq:has(f.windowN) or sq:has(f.WindowN) then
        add(4); add(4096)
        if clearWindow(sq,true) then add(2097152) end
    end
    local closedN,closedW=false,false
    local list=sq:getSpecialObjects()
    for i=0,list:size()-1 do
        local v=list:get(i)
        local kind=api.edgeKind(v)
        if kind=='door' or kind=='thumpable' and v:isDoor() then
local d=v:getSpriteEdge(v:IsOpen())
if v:IsOpen() then
    if d==dir.N then add(8388608) elseif d==dir.W then add(4194304) end
elseif d==dir.W then add(8192); add(2); closedW=true
elseif d==dir.N then add(16384); add(4); closedN=true
elseif d==dir.S then add(524288)
elseif d==dir.E then add(262144) end
        end
    end
    if sq:has(f.DoorWallW) then add(8192); add(2); if not closedW then add(4194304) end end
    if sq:has(f.DoorWallN) then add(16384); add(4); if not closedN then add(8388608) end end
    if obstructed(sq) then
        add(8192); add(16384); add(131072)
        if native and not sq:isSolid() and not sq:isSolidTrans() then add(1024) end
    end
    if native and sq:hasLitCampfire() then add(8192); add(16384); add(131072); add(1024) end
    if wall(sq,true,native) then add(16384); add(65536) end
    if wall(sq,false,native) then add(8192); add(32768) end
    if native and BentFences and BentFences.getInstance():isEnabled() then
        if bendable(sq,true) then add(16384); add(65536); add(536870912); add(134217728) end
        if bendable(sq,false) then add(8192); add(32768); add(268435456); add(67108864) end
    end
    if native and sq:hasFarmingPlant() then add(4294967296) end
    return value
end
local function taskType(native)
    local class={isWindowUnblocked=clearWindow,hasSquareThumpable=obstructed}
    pooled(class,function(v) v.x,v.y,v.z,v.bits,v.cost=0,0,0,0,0 end,function(v)
        if v.slopedSurface then v.slopedSurface:release() v.slopedSurface=nil end
        v.map=nil
    end)
    function class.getBits(sq) return bits(sq,native) end
    function class.getCost(sq) return (sq:HasTree() or sq:hasBush()) and 5 or 0 end
    function class.hasWallThumpableN(sq) return wall(sq,true,native) end
    function class.hasWallThumpableW(sq) return wall(sq,false,native) end
    function class:init(a,b)
        local sq=native and a or b
        local chunk=sq:getChunk()
        self.x,self.y,self.z=sq:getX(),sq:getY(),sq:getZ()+32
        self.bits,self.cost=class.getBits(sq),class.getCost(sq)
        if native then
self.slopedSurfaceDirection=sq:getSlopedSurfaceDirection()
self.slopedSurfaceHeightMin=sq:getSlopedSurfaceHeightMin()
self.slopedSurfaceHeightMax=sq:getSlopedSurfaceHeightMax()
self.loadId=api.pathChunkID(chunk,true)
        else
self.map=a
if self.slopedSurface then self.slopedSurface:release() end
self.slopedSurface=surface(sq,self.x-chunk.wx*8,self.y-chunk.wy*8)
        end
        return self
    end
    return class
end
local native,legacy=taskType(true),taskType(false)
native.canClimbOverWall,native.canClimbDownSheetRope=climb,rope
function native.hasWallBendableN(sq) return bendable(sq,true) end
function native.hasWallBendableW(sq) return bendable(sq,false) end
legacy.initSlopedSurface=surface
PathfindNative=PathfindNative or {}
PathfindNative.instance=PathfindNative.instance or {}
PathfindNative.SquareUpdateTask=native
PolygonalMap2=PolygonalMap2 or {}
PolygonalMap2.instance=PolygonalMap2.instance or {}
PolygonalMap2.SquareUpdateTask=legacy
local updates=setmetatable({},{__mode='k'})
local function enqueue(map,sq,isNative)
    if not api.scratchSquare(sq) then return end
    local cell=sq:getCell()
    local queue=updates[cell]
    if not queue then queue={}; updates[cell]=queue end
    local function capture(tile)
        if not tile or not api.scratchSquare(tile) or tile:getCell()~=cell or not tile:getChunk() then return end
        local last=queue[tile]
        if last then last:release() end
        if isNative then queue[tile]=native.alloc():init(tile)
        else queue[tile]=legacy.alloc():init(map,tile) end
        api.refreshPathTile(tile,queue[tile],isNative)
    end
    for i=0,7 do capture(sq:getAdjacentSquare(dir.fromIndex(i))) end
    capture(sq)
    queue.revision=(queue.revision or 0)+1
end
function PathfindNative.instance:squareChanged(sq)
    local c=sq:getChunk()
    if c and math.floor((c.loadedBits or 0)/2)%2==1 then enqueue(self,sq,true) end
end
function PolygonalMap2.instance:squareChanged(sq)
    local useNative=DebugOptions.instance.pathfindUseNativeCode:getValue()
    if not useNative then enqueue(self,sq,false) end
    sq:invalidateVispolyChunkLevel()
    FBORenderCutaways.getInstance():squareChanged(sq)
    FMODAmbientWalls.getInstance():squareChanged(sq)
    if useNative then PathfindNative.instance:squareChanged(sq) end
end
function api.pathUpdateForSquare(sq)
    local queue=updates[sq:getCell()]
    if queue then return queue[sq],queue.revision end
end
-- Navigation keeps the Java raw level convention. Index 32 is ground
-- level and the 8 by 8 arrays are addressed by local x and y.
local root=PolygonalMap2.instance
root.epochCount,root.rebuild=0,false
local square,level,chunk,cell={},{},{},{}
local update,block,removal={},{},{}
PolygonalMap2.Square,PolygonalMap2.ChunkLevel,PolygonalMap2.Chunk,PolygonalMap2.Cell=square,level,chunk,cell
PolygonalMap2.ChunkUpdateTask,PolygonalMap2.ChunkUpdateTaskLevel,PolygonalMap2.ChunkRemoveTask=update,block,removal
local nextID=1
local function slopeData(s,v)
    s.slopedSurfaceDirection=v and v.direction
    s.slopedSurfaceHeightMin=v and v.heightMin or 0
    s.slopedSurfaceHeightMax=v and v.heightMax or 0
end
pooled(square,function(s)
    s.id=nextID
    nextID=nextID+1
    s:init(0,0,0)
end,function(s) s.map=nil end)
function square:init(x,y,z)
    self.x,self.y,self.z,self.bits,self.cost=x,y,z,0,0
    slopeData(self)
    return self
end
function square:getX() return self.x end
function square:getY() return self.y end
function square:getZ() return self.z end
function square:has(mask) return intersects(self.bits,mask) end
function square:TreatAsSolidFloor() return self:has(512+504) end
function square:isReallySolid()
    return self:has(1) or self:has(1024) and not self:isAdjacentToWindow() and not self:isAdjacentToHoppable()
end
function square:isNonThumpableSolid() return self:isReallySolid() and not self:has(131072) end
function square:getAdjacentSquare(d)
    if d and self.map then return self.map:getSquareRawZ(self.x+d:dx(),self.y+d:dy(),self.z) end
end
function square:isInside(x1,y1,x2,y2) return self.x>=x1 and self.x<x2 and self.y>=y1 and self.y<y2 end
local function nearby(s,north,west)
    if s:has(north+west) then return true end
    local south=s:getAdjacentSquare(dir.S)
    if south and south:has(north) then return true end
    local east=s:getAdjacentSquare(dir.E)
    return east~=nil and east:has(west)
end
function square:isAdjacentToWindow() return nearby(self,4096,2048) end
function square:isAdjacentToHoppable() return nearby(self,16777216,33554432) end
for _,edge in ipairs({
    {'W',8192,393216,2,262592,32768,1048576,4194304},
    {'N',16384,655360,4,524344,65536,2097152,8388608},
}) do
    local name,d=edge[1],dir[edge[1]]
    local path,other,wall,barrier,thump,window,door=edge[2],edge[3],edge[4],edge[5],edge[6],edge[7],edge[8]
    square['isCanPath'..name]=function(self)
        if self:has(path) then return true end
        local adjacent=self:getAdjacentSquare(d)
        return adjacent~=nil and adjacent:has(other)
    end
    square['isCollide'..name]=function(self)
        if self:has(wall) then return true end
        local adjacent=self:getAdjacentSquare(d)
        return adjacent~=nil and (adjacent:has(barrier) or adjacent:isReallySolid())
    end
    square['isThump'..name]=function(self)
        if self:has(thump) then return true end
        local adjacent=self:getAdjacentSquare(d)
        return adjacent~=nil and adjacent:has(131072)
    end
    square['isUnblockedWindow'..name]=function(self)
        if not self:has(window) or self:isReallySolid() then return false end
        local adjacent=self:getAdjacentSquare(d)
        return adjacent~=nil and not adjacent:isReallySolid()
    end
    square['isUnblockedDoor'..name]=function(self)
        if not self:has(door) or self:has(1025) then return false end
        local adjacent=self:getAdjacentSquare(d)
        return adjacent~=nil and not adjacent:has(1025)
    end
end
function square:hasTransitionToLevelAbove(d)
    return d==dir.N and self:has(64) or d==dir.W and self:has(8) or self:hasSlopedSurfaceToLevelAbove(d)
end
function square:hasSlopedSurface() return self.slopedSurfaceDirection~=nil end
function square:getSlopedSurfaceDirection() return self.slopedSurfaceDirection end
function square:getSlopedSurfaceHeightMin() return self.slopedSurfaceHeightMin end
function square:getSlopedSurfaceHeightMax() return self.slopedSurfaceHeightMax end
function square:hasIdenticalSlopedSurface(other)
    return self.slopedSurfaceDirection==other.slopedSurfaceDirection and
        self.slopedSurfaceHeightMin==other.slopedSurfaceHeightMin and self.slopedSurfaceHeightMax==other.slopedSurfaceHeightMax
end
function square:isSlopedSurfaceDirectionVertical()
    return self.slopedSurfaceDirection==dir.N or self.slopedSurfaceDirection==dir.S
end
function square:isSlopedSurfaceDirectionHorizontal()
    return self.slopedSurfaceDirection==dir.W or self.slopedSurfaceDirection==dir.E
end
function square:getSlopedSurfaceHeight(x,y)
    local d=self.slopedSurfaceDirection
    if not d then return 0 end
    local lo,hi=self.slopedSurfaceHeightMin,self.slopedSurfaceHeightMax
    if y==nil then
        if x==d then return hi end
        return x==d:Rot180() and lo or -1
    end
    x,y=math.max(0,math.min(1,float(x))),math.max(0,math.min(1,float(y)))
    local t=d==dir.N and float(1-y) or d==dir.S and y or d==dir.W and float(1-x) or d==dir.E and x
    return t and math.max(0,float(lo+float(float(hi-lo)*t))) or 0
end
function square:isSlopedSurfaceEdgeBlocked(edge)
    if not edge or not self:hasSlopedSurface() then return false end
    local other=self:getAdjacentSquare(edge)
    return not other or self:getSlopedSurfaceHeight(edge)~=other:getSlopedSurfaceHeight(edge:Rot180())
end
function square:hasSlopedSurfaceToLevelAbove(d)
    return self:hasSlopedSurface() and self:getSlopedSurfaceHeight(d)==1
end
function square:hasSlopedSurfaceBottom(d)
    return self:hasSlopedSurface() and self:getSlopedSurfaceHeight(d:Rot180())==0
end
local function columns()
    local result={}
    for i=1,8 do result[i]={} end
    return result
end
pooled(level,function(v) v.squares=columns() end,function(v)
    v:clear()
    v.chunk=nil
end)
function level:init(owner,z)
    self.chunk,self.z=owner,z
    return self
end
function level:getChunk() return self.chunk end
function level:getLevel() return self.z end
function level:getSquare(x,y)
    x,y=x-self.chunk:getMinX(),y-self.chunk:getMinY()
    if x>=0 and y>=0 and x<8 and y<8 then return self.squares[x+1][y+1] end
end
function level:setBits(x,y,value,cost)
    local line=self.squares[x+1]
    local sq=line[y+1]
    if value==0 then
        if sq then sq:release() line[y+1]=nil end
        return
    end
    if not sq then
        sq=square.alloc():init(self.chunk:getMinX()+x,self.chunk:getMinY()+y,self.z)
        line[y+1]=sq
    end
    sq.map,sq.bits,sq.cost=self.chunk.map,value,cost
end
function level:clear()
    for x=1,8 do
        local line=self.squares[x]
        for y=1,8 do if line[y] then line[y]:release() line[y]=nil end end
    end
    if self.hlChunkLevel then self.hlChunkLevel:removeFromWorld() end
end
local function resize(owner,lo,hi,task)
    assert(lo>=0 and hi<=63 and lo<=hi and lo%1==0 and hi%1==0,'invalid navigation levels')
    if owner.minLevel==lo and owner.maxLevel==hi and owner.levels then return end
    local replacement={}
    for i,v in ipairs(owner.levels or {}) do
        local z=owner.minLevel+i-1
        if z<lo or z>hi then v:release() else replacement[z-lo+1]=v end
    end
    for z=lo,hi do
        local i=z-lo+1
        if not replacement[i] then replacement[i]=task and block.alloc() or level.alloc():init(owner,z) end
    end
    owner.levels,owner.minLevel,owner.maxLevel=replacement,lo,hi
end
local chunkData={}
pooled(chunk,function(v)
    v.visibilityGraphs=ArrayList.new()
    v.collision=chunkData.new()
    resize(v,32,32,false)
end,function(v)
    v.map=nil
    v.visibilityGraphs:clear()
end)
function chunk:init(x,y)
    self.wx,self.wy=(x+32768)%65536-32768,(y+32768)%65536-32768
    return self
end
function chunk:clear()
    self.collision:clear()
    self.loadId=nil
    for _,v in ipairs(self.levels) do v:release() end
    self.levels=nil
    self.wx,self.wy=-1,-1
    resize(self,32,32,false)
end
function chunk:getMinX() return self.wx*8 end
function chunk:getMaxX() return self.wx*8+7 end
function chunk:getMinY() return self.wy*8 end
function chunk:getMaxY() return self.wy*8+7 end
function chunk:getMinLevel() return self.minLevel end
function chunk:getMaxLevel() return self.maxLevel end
function chunk:isValidLevel(z) return z>=self.minLevel and z<=self.maxLevel end
function chunk:contains(x,y)
    return x>=self:getMinX() and y>=self:getMinY() and x<=self:getMaxX() and y<=self:getMaxY()
end
function chunk:setMinMaxLevel(lo,hi) resize(self,lo,hi,false) end
function chunk:getLevelData(z)
    if self:isValidLevel(z) then return self.levels[z-self.minLevel+1] end
end
function chunk:getSquare(x,y,z)
    local layer=self:getLevelData(z)
    if layer then return layer:getSquare(x,y) end
end
function chunk:getSquaresForLevel(z)
    local layer=self:getLevelData(z)
    if layer then return layer.squares end
end
function chunk:setData(task)
    if task.levels then
        self:setMinMaxLevel(task.minLevel,task.maxLevel)
        for i,src in ipairs(task.levels) do
local dst=self.levels[i]
for y=1,8 do for x=1,8 do
    dst:setBits(x-1,y-1,src.data[x][y],src.cost[x][y])
    local sq=dst.squares[x][y]
    if sq then slopeData(sq) end
end end
for j=0,src.slopedSurfaces:size()-1 do
    local surface=src.slopedSurfaces:get(j)
    local sq=dst.squares[surface.x+1][surface.y+1]
    if sq then slopeData(sq,surface) end
end
        end
        return
    end
    local x,y=task.x-self:getMinX(),task.y-self:getMinY()
    if x<0 or x>=8 or y<0 or y>=8 then return false end
    local dst=self:getLevelData(task.z)
    if not dst then return false end
    local prev=dst.squares[x+1][y+1]
    if not prev and task.bits==0 then return false end
    local v=task.slopedSurface
    if prev and prev.bits==task.bits and prev.cost==task.cost and prev.slopedSurfaceDirection==(v and v.direction)
        and prev.slopedSurfaceHeightMin==(v and v.heightMin or 0) and prev.slopedSurfaceHeightMax==(v and v.heightMax or 0) then
        return false
    end
    dst:setBits(x,y,task.bits,task.cost)
    local result=dst.squares[x+1][y+1]
    if result then slopeData(result,v) end
    return true
end
function chunk:addVisibilityGraph(graph)
    if not self.visibilityGraphs:contains(graph) then self.visibilityGraphs:add(graph) end
end
function chunk:removeVisibilityGraph(graph) self.visibilityGraphs:remove(graph) end
pooled(cell,nil,function(v) v:clearChunks() v.map=nil end)
function cell:init(map,x,y)
    self.map,self.cx,self.cy=map,(x+32768)%65536-32768,(y+32768)%65536-32768
    self.chunks={}
    return self
end
local function index(self,wx,wy)
    local x,y=wx-self.cx*32,wy-self.cy*32
    if x>=0 and y>=0 and x<32 and y<32 then return x+y*32+1 end
end
function cell:getChunkFromChunkPos(wx,wy)
    if self.chunks then return self.chunks[index(self,wx,wy)] end
end
function cell:allocChunkIfNeeded(wx,wy)
    local at=index(self,wx,wy)
    if not at then return end
    local c=self.chunks[at] or chunk.alloc()
    c.map,self.chunks[at]=self.map,c
    return c:init(wx,wy)
end
function cell:removeChunk(wx,wy)
    local at=index(self,wx,wy)
    local c=self.chunks and self.chunks[at]
    if c then c:clear() c:release() self.chunks[at]=nil end
end
function cell:clearChunks()
    for at,c in pairs(self.chunks or {}) do c:clear() c:release() self.chunks[at]=nil end
end
local function purge(layer)
    local slopes=layer.slopedSurfaces
    for i=0,slopes:size()-1 do slopes:get(i):release() end
    slopes:clear()
end
pooled(block,function(v)
    v.data,v.cost,v.slopedSurfaces=columns(),columns(),ArrayList.new()
end,purge)
local function clearTask(task)
    if task.levels then
        for _,v in ipairs(task.levels) do v:release() end
        task.levels=nil
    end
    task.map=nil
end
pooled(update,function(v) resize(v,32,32,true) end,clearTask)
pooled(removal,nil,clearTask)
function update:setMinMaxLevel(lo,hi) resize(self,lo,hi,true) end
function removal:init(map,ch)
    self.map,self.wx,self.wy=map,ch.wx,ch.wy
    return self
end
function update:init(map,ch)
    removal.init(self,map,ch)
    self:setMinMaxLevel(ch:getMinLevel()+32,ch:getMaxLevel()+32)
    for i,v in ipairs(self.levels) do
        purge(v)
        local z=self.minLevel+i-33
        for y=0,7 do for x=0,7 do
local sq=ch:getGridSquare(x,y,z)
v.data[x+1][y+1]=sq and legacy.getBits(sq) or 0
v.cost[x+1][y+1]=sq and legacy.getCost(sq) or 0
local slope=sq and surface(sq,x,y)
if slope then v.slopedSurfaces:add(slope) end
        end end
    end
    return self
end
function update:execute()
    local result=self.map:allocChunkIfNeeded(self.wx,self.wy)
    if result then
        result:setData(self)
        self.map.epochCount=self.map.epochCount+1
    end
end
function removal:execute()
    local region=self.map:getCellFromChunkPos(self.wx,self.wy)
    if region then region:removeChunk(self.wx,self.wy) end
end
function legacy:execute()
    local dest=self.map:getChunkFromSquarePos(self.x,self.y)
    if dest and dest:setData(self) then
        self.map.epochCount=self.map.epochCount+1
        self.map.rebuild=true
    end
end
-- Coordinates alone cannot identify a private world. Keep each cell's
-- navigation records separate and reject ambiguous singleton lookups.
local maps=setmetatable({},{__mode='k'})
local collisionGeometry={}
local function privateMover(actor)
    return api.isPreviewPlayer(actor) or api.isPreviewZombie(actor) or api.isDetachedAnimal(actor)
end
local function pathMap(owner,create)
    if not api.scratchCell(owner) then return end
    local map=maps[owner]
    if not map and create then
        map=setmetatable({cells={},rebuild=false,epochCount=0,vehicles=ArrayList.new(),vehicleMap={},vehicleState={},
graphs=ArrayList.new(),clusters=ArrayList.new(),squareToNode={}},{__index=root,__metatable=false})
        maps[owner]=map
        api.initPathRequests(map)
    end
    return map
end
function api.pathMapFor(owner,create) return pathMap(owner,create==true) end
local function key(x,y) return x..','..y end
local function getRegion(self,x,y,create)
    local id=key(x,y)
    if self==root then
        local camera=IsoCamera and IsoCamera.getCameraCharacter()
        if api.isPreviewActor(camera) then
local map=maps[camera:getCell()]
if map then return map.cells[id] end
        end
        local only
        for _,map in pairs(maps) do
if map.cells[id] then
    if only then return end
    only=map.cells[id]
end
        end
        return only
    end
    local found=self.cells[id]
    if not found and create then
        found=cell.alloc():init(self,x,y)
        self.cells[id]=found
    end
    return found
end
function root:getCellFromSquarePos(x,y) return getRegion(self,math.floor(x/256),math.floor(y/256),false) end
function root:getCellFromChunkPos(wx,wy) return self:getCellFromSquarePos(wx*8,wy*8) end
function root:allocChunkIfNeeded(wx,wy)
    local region=getRegion(self,math.floor(wx/32),math.floor(wy/32),true)
    if region then return region:allocChunkIfNeeded(wx,wy) end
end
function root:getChunkFromChunkPos(wx,wy)
    local region=self:getCellFromChunkPos(wx,wy)
    if region then return region:getChunkFromChunkPos(wx,wy) end
end
function root:getChunkFromSquarePos(x,y) return self:getChunkFromChunkPos(math.floor(x/8),math.floor(y/8)) end
function root:getSquare(x,y,z)
    local part=self:getChunkFromSquarePos(x,y)
    if part then return part:getSquare(x,y,z) end
end
root.getSquareRawZ=root.getSquare
local function clearPending(owner,ch)
    local pending=updates[owner]
    if not pending then return end
    for sq,task in pairs(pending) do
        if sq~='revision' and (not ch or sq:getChunk()==ch) then
task:release()
pending[sq]=nil
        end
    end
end
function root:addChunkToWorld(ch)
    local owner=api.terrainCell(ch)
    local map=pathMap(owner,true)
    if not map then return end
    if DebugOptions.instance.pathfindUseNativeCode:getValue() then
        return PathfindNative.instance:addChunkToWorld(ch)
    end
    local task=update.alloc():init(map,ch)
    clearPending(owner,ch)
    task:execute()
    task:release()
    map.rebuild=true
end
function root:removeChunkFromWorld(ch)
    local owner=api.terrainCell(ch)
    local map=pathMap(owner,false)
    if not map then return end
    if intersects(ch.loadedBits or 0,2) then return PathfindNative.instance:removeChunkFromWorld(ch) end
    clearPending(owner,ch)
    local task=removal.alloc():init(map,ch)
    task:execute()
    task:release()
    map.rebuild,map.epochCount=true,map.epochCount+1
end
function api.disposePathMap(owner)
    clearPending(owner)
    updates[owner]=nil
    local map=maps[owner]
    if map then
        if map.nativeWorker then map.nativeWorker:cleanup() else api.disposePathRequests(map) end
        api.clearPathVehicles(map)
        for _,region in pairs(map.cells) do region:release() end
        map.cells,map.hl,map.astar,map.stepCost={},nil,nil,nil
        maps[owner]=nil
    end
end
function api.refreshPathTile(sq,task,isNative)
    local map=pathMap(sq:getCell(),false)
    if map and map.collideWithObstaclesPoly then
        local data=map.collideWithObstaclesPoly.layers[sq:getChunk()]
        if data then data:clear() end
    end
    if not map then return end
    if isNative then
        api.captureNativeSquare(sq,map,task)
    else
        task.map=map
        task:execute()
    end
end
local mover,vga={},{}
local moverMT={__index=mover,__metatable=false}
local moverKind=api.enumClass('zombie.pathfind.MoverType')
local moverSet=setmetatable({},{__mode='k'})
PMMover=mover
function mover.new()
    local value=setmetatable({canCrawl=false,crawling=false,ignoreCrawlCost=false,canThump=false,
        canClimbFences=false,canClimbTallFences=false,minLevel=0,maxLevel=0},moverMT)
    moverSet[value]=true
    return value
end
local function chooseKind(self,actor)
    self.crawling,self.canClimbFences,self.canClimbTallFences=false,false,false
    if api.isDetachedAnimal(actor) then
        self.type,self.canClimbFences=moverKind.Animal,actor:canClimbFences()
    elseif api.isPreviewPlayer(actor) then
        self.type,self.canClimbTallFences=moverKind.Player,true
    elseif api.isPreviewZombie(actor) then
        self.type,self.crawling=moverKind.Zombie,actor:isCrawling()
    else error('unsupported path mover') end
end
function mover:set(request)
    if moverSet[request] then
        self.type,self.crawling,self.canClimbTallFences=request.type,request.crawling,request.canClimbTallFences
    else chooseKind(self,request.mover) end
    self.canCrawl,self.ignoreCrawlCost,self.canThump=request.canCrawl,request.ignoreCrawlCost,request.canThump
    self.avoidFarmingPlants=request.avoidFarmingPlants==true
    if request.canClimbFences~=nil then self.canClimbFences=request.canClimbFences end
    if request.canClimbTallFences~=nil then self.canClimbTallFences=request.canClimbTallFences end
    self.minLevel,self.maxLevel=request.minLevel,request.maxLevel
    self.allowedChunkLevels,self.allowedLevelTransitions=request.allowedChunkLevels,request.allowedLevelTransitions
    return self
end
function mover:isAnimal() return self.type==moverKind.Animal end
function mover:isPlayer() return self.type==moverKind.Player end
function mover:isZombie() return self.type==moverKind.Zombie end
function mover:isAllowedChunkLevel(sq)
    local allowed=self.allowedChunkLevels
    if not allowed or allowed:isEmpty() then return true end
    local cell=sq.map and sq.map:getChunkFromSquarePos(sq.x,sq.y)
    local floor=cell and cell:getLevelData(sq.z)
    return floor~=nil and allowed:contains(floor:getHighLevelData())
end
function mover:isAllowedLevelTransition(direction,sq,top)
    local allowed=self.allowedLevelTransitions
    if not allowed or allowed:isEmpty() then return true end
    for i=0,allowed:size()-1 do
        local transition=allowed:get(i)
        if top and transition:getTopFloorSquare()==sq or not top and transition:getBottomFloorSquare()==sq then return true end
    end
    return false
end
function vga:isKnownBlocked(a,b)
    if a.z~=b.z then return false end
    local x,y=self.knownBlockedEdges[a.id],self.knownBlockedEdges[b.id]
    return x~=nil and x:isBlocked(b.x,b.y) or y~=nil and y:isBlocked(a.x,a.y)
end
function vga:canAnimalBreakObstacle(a,b,w,n,e,s)
    if not self.mover.canThump then return false end
    if w then return a:has(2) and a:has(8192) end
    if n then return a:has(4) and a:has(16384) end
    if e then return b:has(2) and b:has(8192) end
    return s and b:has(4) and b:has(16384)
end
local function ordinary(m,face,testN,testW,other,diag)
    if testN and (other and face:has(131076) or not other and face:isCollideN())
        and (diag or not face:isCanPathN() or not m.canThump and face:isThumpN()) then return true end
    if testW and (other and face:has(131074) or not other and face:isCollideW())
        and (diag or not face:isCanPathW() or not m.canThump and face:isThumpW()) then return true end
    return false
end
function vga:canNotMoveBetween(a,b,between)
    local dx,dy=b.x-a.x,b.y-a.y
    if math.abs(dx)>1 or math.abs(dy)>1 or a.z~=b.z or a==b or a.map~=b.map then return true end
    local m=self.mover
    if m.avoidFarmingPlants and b:has(4294967296) then return true end
    if b:isNonThumpableSolid() or not m.canThump and b:isReallySolid() then return true end
    local n,w,s,e=dy<0,dx<0,dy>0,dx>0
    if n and a:has(64) or w and a:has(8) or s and dx==0 and b:has(64) or e and dy==0 and b:has(8) then return true end
    if dx~=0 and (a:has(448) or b:has(448)) or dy~=0 and (a:has(56) or b:has(56)) then return true end
    local diagonal=dx~=0 and dy~=0
    if not diagonal then
        local d=n and dir.N or w and dir.W or s and dir.S or dir.E
        if a:isSlopedSurfaceEdgeBlocked(d) or b:isSlopedSurfaceEdgeBlocked(d:Rot180()) then return true end
    end
    if not b:TreatAsSolidFloor() or self:isKnownBlocked(a,b) then return true end
    local limit=diagonal or between
    if m:isAnimal() then
        if limit and (n and a:isCanPathN() or w and a:isCanPathW() or s and b:isCanPathN() or e and b:isCanPathW()) then return true end
        local west=w and (a:isCollideW() or a:isThumpW()) and not a:isUnblockedDoorW()
        local north=n and (a:isCollideN() or a:isThumpN()) and not a:isUnblockedDoorN()
        if (west or north) and not self:canAnimalBreakObstacle(a,b,west,north,false,false) then return true end
        local east=e and (b:isCollideW() or b:isThumpW()) and not b:isUnblockedDoorW()
        local south=s and (b:isCollideN() or b:isThumpN()) and not b:isUnblockedDoorN()
        if (east or south) and not self:canAnimalBreakObstacle(a,b,false,false,east,south) then return true end
    elseif ordinary(m,a,n,w,false,limit) or ordinary(m,b,s,e,true,limit) then return true end
    if not diagonal then return false end
    local p=a.map:getSquareRawZ(a.x,b.y,a.z)
    local q=a.map:getSquareRawZ(b.x,a.y,a.z)
    if not p or not q then return true end
    if e and s and (p:has(4096) and q:has(2048) or p:isThumpN() and q:isThumpW()) then return true end
    if w and n and (p:has(2048) and q:has(4096) or p:isThumpW() and q:isThumpN()) then return true end
    return self:canNotMoveBetween(a,p,true) or self:canNotMoveBetween(a,q,true)
        or self:canNotMoveBetween(b,p,true) or self:canNotMoveBetween(b,q,true)
end
function vga:canMoveBetween(a,b,between) return not self:canNotMoveBetween(a,b,between) end
local finderMT={__index=vga,__metatable=false}
local function edgesFor(m)
    return setmetatable({mover=m or mover.new(),knownBlockedEdges={}},finderMT)
end
function root:canMoveBetween(m,x,y,z,u,v,w)
    local a,b=self:getSquare(x,y,z),self:getSquare(u,v,w)
    if not a or not b then return false end
    return edgesFor(m):canMoveBetween(a,b,false)
end
function root:canNotMoveBetween(...) return not self:canMoveBetween(...) end
function root:isBlockedInAllDirections(x,y,z)
    local a=self:getSquare(x,y,z)
    if not a then return false end
    local search=edgesFor()
    for _,d in ipairs({dir.N,dir.S,dir.W,dir.E}) do
        local b=a:getAdjacentSquare(d)
        if not b or search:canMoveBetween(a,b,false) then return false end
    end
    return true
end
function square:testPathFindAdjacent(m,dx,dy,dz)
    if math.abs(dx)>1 or math.abs(dy)>1 or math.abs(dz)>1 then return true end
    if dx==0 and dy==0 and dz==0 then return false end
    return not self.map or self.map:canNotMoveBetween(m,self.x,self.y,self.z,self.x+dx,self.y+dy,self.z+dz)
end
-- A snapshot can rule out an edge only after all involved squares exist.
-- The caller owns the separate question of whether any tile was observed.
function api.pathEdgeBlocked(actor,source,target)
    local map=api.pathMapFor(source:getCell())
    if not map or target:getCell()~=source:getCell() then return false end
    local x,y,z=source:getX(),source:getY(),source:getZ()+32
    local u,v=target:getX(),target:getY()
    local a,b=map:getSquare(x,y,z),map:getSquare(u,v,z)
    if not a or not b or x~=u and y~=v and (not map:getSquare(x,v,z) or not map:getSquare(u,y,z)) then return false end
    if not (api.isPreviewPlayer(actor) or api.isPreviewZombie(actor) or api.isDetachedAnimal(actor)) then return false end
    local profile=mover.new()
    chooseKind(profile,actor)
    return edgesFor(profile):canNotMoveBetween(a,b,false) or api.pathVehicleBlock(map,actor,x,y,z,u,v)
end
-- Vertical transitions use the same raw Z as the square snapshots.
local high,region,flood,transition={},{},{},{}
PolygonalMap2.HLChunkLevel,PolygonalMap2.HLChunkRegion,PolygonalMap2.FloodFill=high,region,flood
PolygonalMap2.HLLevelTransition=transition
local function transitionType(name,isStair)
    local class=setmetatable({},{__index=transition})
    pooled(class,function(v) v.kind=class end,function(v) v.map=nil end)
    PolygonalMap2[name]=class
    function class:set(d,x,y,z)
        if d and d.kind==class then
self.map=d.map
d,x,y,z=d.dir,d.x,d.y,d.z
        end
        assert(d==dir.N or d==dir.W or not isStair and (d==dir.S or d==dir.E),'invalid level transition')
        self.dir,self.x,self.y,self.z=d,x,y,z
        return self
    end
    return class
end
local stairs=transitionType('HLStaircase',true)
local slopes=transitionType('HLSlopedSurface',false)
function transition:equals(other)
    return type(other)=='table' and self.kind==other.kind and self.dir==other.dir
        and self.x==other.x and self.y==other.y and self.z==other.z
end
function transition:getDir() return self.dir end
function transition:getReverseDir() return self.dir:Rot180() end
function transition:isDir(d) return self.dir==d end
function transition:isNorth() return self.dir==dir.N end
function transition:isWest() return self.dir==dir.W end
function slopes:isSouth() return self.dir==dir.S end
function slopes:isEast() return self.dir==dir.E end
function transition:getBottomFloorX() return self.x end
function transition:getBottomFloorY() return self.y end
function transition:getBottomFloorZ() return self.z end
function transition:getTopFloorX() return self.x+self.dir:dx() end
function transition:getTopFloorY() return self.y+self.dir:dy() end
function transition:getTopFloorZ() return self.z+1 end
function transition:getSearchNodeX(bottom) return float((bottom and self.x or self:getTopFloorX())+0.5) end
function transition:getSearchNodeY(bottom) return float((bottom and self.y or self:getTopFloorY())+0.5) end
function transition:isBottomFloorAt(x,y) return x==self.x and y==self.y end
function transition:getBottomFloorSquare()
    local map=self.map or root
    return map:getSquare(self.x,self.y,self.z)
end
function transition:getTopFloorSquare()
    local map=self.map or root
    return map:getSquare(self:getTopFloorX(),self:getTopFloorY(),self:getTopFloorZ())
end
function transition:getBottomFloorChunk()
    local map=self.map or root
    return map:getChunkFromSquarePos(self.x,self.y)
end
function transition:getTopFloorChunk()
    local map=self.map or root
    return map:getChunkFromSquarePos(self:getTopFloorX(),self:getTopFloorY())
end
function transition:asStaircase() if self.kind==stairs then return self end end
function transition:asSlopedSurface() if self.kind==slopes then return self end end
function transition:isStaircase() return self.kind==stairs end
function transition:isSlopedSurface() return self.kind==slopes end
function root:getVisGraphAt(x,y,z,expand)
    local chunk=self:getChunkFromSquarePos(math.floor(x),math.floor(y))
    if not chunk then return end
    local list=chunk.visibilityGraphs
    for i=0,list:size()-1 do
        local graph=list:get(i)
        if graph:contains(x,y,z,expand or 0) then return graph end
    end
end
function root:getVisibilityGraphsOverlappingChunk(chunk,z,out)
    local list=chunk.visibilityGraphs
    for i=0,list:size()-1 do
        local graph=list:get(i)
        if graph.cluster.z==z and not out:contains(graph) then out:add(graph) end
    end
end
function root:getVisibilityGraphsAdjacentToChunk(chunk,z,out)
    for i=0,7 do
        local d=dir.fromIndex(i)
        local other=self:getChunkFromChunkPos(chunk.wx+d:dx(),chunk.wy+d:dy())
        if other then
local list=other.visibilityGraphs
for j=0,list:size()-1 do
    local graph=list:get(j)
    if graph.cluster.z==z and not out:contains(graph) then
        local bounds=graph.cluster:bounds()
        if bounds:intersects(chunk:getMinX()-1,chunk:getMinY()-1,chunk:getMaxX()+2,chunk:getMaxY()+2,1) then out:add(graph) end
        bounds:release()
    end
end
        end
    end
end
pooled(region,function(r)
    r.squaresMask=BooleanGrid.new(8,8)
    r.edgeN,r.edgeS,r.edgeW,r.edgeE={},{},{},{}
end,function(r)
    r.levelData=nil
    r.squaresMask:clear()
end)
function region:getChunk() return self.levelData:getChunk() end
function region:getLevel() return self.levelData:getLevel() end
function region:containsSquare(x,y)
    local c=self:getChunk()
    return self.squaresMask:getValue(x-c:getMinX(),y-c:getMinY())
end
function region:containsSquareLocal(x,y) return self.squaresMask:getValue(x,y) end
function region:initEdges()
    for i=1,8 do self.edgeN[i],self.edgeS[i],self.edgeW[i],self.edgeE[i]=0,0,0,0 end
    for y=0,7 do for x=0,7 do
        if self:containsSquareLocal(x,y) then
if not self:containsSquareLocal(x,y-1) then self.edgeN[y+1]=self.edgeN[y+1]+2^x end
if not self:containsSquareLocal(x,y+1) then self.edgeS[y+1]=self.edgeS[y+1]+2^x end
if not self:containsSquareLocal(x-1,y) then self.edgeW[x+1]=self.edgeW[x+1]+2^y end
if not self:containsSquareLocal(x+1,y) then self.edgeE[x+1]=self.edgeE[x+1]+2^y end
        end
    end end
end
function region:isOnEdgeOfLoadedArea()
    local c=self:getChunk()
    local map=c.map
    return self.edgeN[1]~=0 and not map:getChunkFromChunkPos(c.wx,c.wy-1)
        or self.edgeS[8]~=0 and not map:getChunkFromChunkPos(c.wx,c.wy+1)
        or self.edgeW[1]~=0 and not map:getChunkFromChunkPos(c.wx-1,c.wy)
        or self.edgeE[8]~=0 and not map:getChunkFromChunkPos(c.wx+1,c.wy)
end
local function free(list)
    for i=0,list:size()-1 do list:get(i):release() end
    list:clear()
end
local function at(list,x,y)
    for i=0,list:size()-1 do
        local v=list:get(i)
        if v:isBottomFloorAt(x,y) then return v end
    end
end
local function insertTransition(class,list,s,d)
    local v=class.alloc():set(d,s.x,s.y,s.z)
    v.map=s.map
    list:add(v)
end
function high.new(owner)
    return setmetatable({modificationCount=-1,modificationCountStairs=-1,chunkLevel=owner,
        regionList=ArrayList.new(),stairs=ArrayList.new(),slopedSurfaces=ArrayList.new()},{__index=high,__metatable=false})
end
function high:getChunk() return self.chunkLevel:getChunk() end
function high:getLevel() return self.chunkLevel:getLevel() end
function high:releaseRegions() free(self.regionList) end
function high:releaseStairs() free(self.stairs) end
function high:releaseSlopedSurfaces() free(self.slopedSurfaces) end
function high:removeFromWorld()
    self:releaseRegions()
    self:releaseStairs()
    self:releaseSlopedSurfaces()
    self.modificationCount,self.modificationCountStairs=-1,-1
end
function high:initSlopedSurfaces()
    self:releaseSlopedSurfaces()
    local rows=self.chunkLevel.squares
    for y=1,8 do for x=1,8 do
        local sq=rows[x][y]
        if sq and sq:hasSlopedSurface() and sq:getSlopedSurfaceHeightMax()>=1 then
insertTransition(slopes,self.slopedSurfaces,sq,sq:getSlopedSurfaceDirection())
        end
    end end
end
function high:initStairsInternal()
    self:releaseStairs()
    local rows=self.chunkLevel.squares
    for y=1,8 do for x=1,8 do
        local sq=rows[x][y]
        if sq then
if sq:has(64) then insertTransition(stairs,self.stairs,sq,dir.N) end
if sq:has(8) then insertTransition(stairs,self.stairs,sq,dir.W) end
        end
    end end
    self:initSlopedSurfaces()
end
function high:initStairs() self:initStairsInternal() end
function high:initStairsIfNeeded()
    local rev=self:getChunk().map.epochCount
    if rev~=self.modificationCountStairs then
        self:initStairs()
        self.modificationCountStairs=rev
    end
end
function high:getStaircaseAt(x,y) return at(self.stairs,x,y) end
function high:getSlopedSurfaceAt(x,y) return at(self.slopedSurfaces,x,y) end
function high:getLevelTransitionAt(x,y) return self:getStaircaseAt(x,y) or self:getSlopedSurfaceAt(x,y) end
function high:findRegionContainingSquare(x,y)
    for i=0,self.regionList:size()-1 do
        local r=self.regionList:get(i)
        if r:containsSquare(x,y) then return r end
    end
end
function high:isSquareInRegion(x,y) return self:findRegionContainingSquare(x,y)~=nil end
function high:canWalkOnSquare(s) return s~=nil and s:TreatAsSolidFloor() and not s:isReallySolid() end
function high:isCanPathTransition(a,b)
    if not a or not b or a==b or a.z~=b.z then return false end
    return a.x>b.x and a:has(8192) or a.x<b.x and b:has(8192)
        or a.y>b.y and a:has(16384) or a.y<b.y and b:has(16384)
end
flood.mover=mover.new()
flood.mover.type=moverKind.Player
function flood.new()
    return setmetatable({stack={},visited=BooleanGrid.new(8,8),choices=ArrayList.new(),
        visibilityGraphs=ArrayList.new()},{__index=flood,__metatable=false})
end
function flood:gridX(x) return x-self.minX end
function flood:gridY(y) return y-self.minY end
function flood:push(x,y) self.stack[#self.stack+1]=self.squares[self:gridX(x)+1][self:gridY(y)+1] end
function flood:pop() return table.remove(self.stack) end
function flood:reset()
    self.choices:clear()
    self.stack={}
    self.visited:clear()
end
function flood:initVisibilityGraphs()
    local c=self.region:getChunk()
    local list=self.visibilityGraphs
    list:clear()
    c.map:getVisibilityGraphsOverlappingChunk(c,self.region:getLevel(),list)
    for i=0,list:size()-1 do
        local rects=list:get(i).cluster.rects
        for j=0,rects:size()-1 do
local r=rects:get(j)
for y=math.max(c:getMinY(),r.y-1),math.min(c:getMaxY(),r.y+r.h) do
    for x=math.max(c:getMinX(),r.x-1),math.min(c:getMaxX(),r.x+r.w) do
        local u,v=self:gridX(x),self:gridY(y)
        local s=self.squares[u+1][v+1]
        if not s or not s:has(504) and not s:hasSlopedSurface() then self.visited:setValue(u,v,true) end
    end
end
        end
    end
end
function flood:shouldVisit(x,y,u,v)
    local i,j=self:gridX(u),self:gridY(v)
    if i<0 or i>7 or j<0 or j>7 or self.visited:getValue(i,j) then return false end
    local b=self.squares[i+1][j+1]
    local data=self.region.levelData
    if self.thumpable then
        if not b or not b:has(131072) or not b:TreatAsSolidFloor() then return false end
    elseif not data:canWalkOnSquare(b)
        or data:isCanPathTransition(self.squares[self:gridX(x)+1][self:gridY(y)+1],b) then return false end
    local z=data:getLevel()
    self.mover.minLevel,self.mover.maxLevel=z,z
    return data:getChunk().map:canMoveBetween(self.mover,x,y,z,u,v,z)
end
function flood:calculate(r,rows,start)
    self.region,self.squares,self.thumpable=r,rows,start:has(131072)
    self.minX,self.minY=r:getChunk():getMinX(),r:getChunk():getMinY()
    self:initVisibilityGraphs()
    self:push(start.x,start.y)
    local function extend(x,y,side,active)
        local nextX=x+side
        if not self:shouldVisit(x,y,nextX,y) then return false end
        if not active or not self:shouldVisit(nextX,y,nextX,y-1) then self:push(nextX,y) end
        return true
    end
    while #self.stack>0 do
        local origin=self:pop()
        local x,y=origin.x,origin.y
        while self:shouldVisit(x,y,x,y-1) do y=y-1 end
        local left,right=false,false
        repeat
local i,j=self:gridX(x),self:gridY(y)
self.visited:setValue(i,j,true)
local s=rows[i+1][j+1]
if s then self.choices:add(s) end
left,right=extend(x,y,-1,left),extend(x,y,1,right)
y=y+1
        until not self:shouldVisit(x,y-1,x,y)
    end
    r.minX,r.maxX,r.minY,r.maxY=2147483647,-2147483648,2147483647,-2147483648
    for i=0,self.choices:size()-1 do
        local s=self.choices:get(i)
        r.squaresMask:setValue(self:gridX(s.x),self:gridY(s.y),true)
        r.minX,r.maxX=math.min(r.minX,s.x),math.max(r.maxX,s.x)
        r.minY,r.maxY=math.min(r.minY,s.y),math.max(r.maxY,s.y)
    end
end
function high:floodFill(r,rows,s)
    if not self.fill then self.fill=flood.new() end
    self.fill:reset()
    self.fill:calculate(r,rows,s)
end
function high:initRegions()
    self:releaseRegions()
    local rows=self.chunkLevel.squares
    local map=self:getChunk().map
    for y=1,8 do for x=1,8 do
        local s=rows[x][y]
        if self:canWalkOnSquare(s) and not self:isSquareInRegion(s.x,s.y)
and (not map:getVisGraphAt(s.x+0.5,s.y+0.5,s.z,1) or s:has(504) or s:hasSlopedSurface()) then
local r=region.alloc()
r.levelData=self
r.squaresMask:clear()
self:floodFill(r,rows,s)
r:initEdges()
self.regionList:add(r)
        end
    end end
end
function level:getHighLevelData()
    local data=self.hlChunkLevel
    if not data then data=high.new(self) self.hlChunkLevel=data end
    local epoch=self.chunk.map.epochCount
    if data.modificationCount~=epoch then
        data:initRegions()
        data.modificationCount=epoch
    end
    return data
end
-- Navigation workers own detached footprints. Capture both shapes together
-- so later movement never changes the geometry of an in-flight update.
do
local vehicle,tracking,add,move,remove,cluster,graph={},{},{},{},{},{},{}
local function footprint(v)
    v.poly,v.polyPlusRadius=VehiclePoly.new(),VehiclePoly.new()
    v.upVectorDot=0
end
local function withCrawl(v)
    footprint(v)
    v.crawlOffsets=ArrayList.new()
end
local function unlink(v) v.vehicle,v.map=nil,nil end
pooled(vehicle,withCrawl,function(v) v.crawlOffsets:clear() end)
pooled(tracking,function(v)
    v.forward,v.polyPlusRadius=Vector3f.new(),VehiclePoly.new()
end,unlink)
pooled(add,withCrawl,unlink)
pooled(move,footprint,unlink)
pooled(remove,nil,unlink)
function tracking:init(v)
    self.vehicle=v
    self.x,self.y,self.z=v:getX(),v:getY(),v:getZ()
    v:getForwardVector(self.forward)
    self.polyPlusRadius:init(v:getPolyPlusRadius())
    return self
end
function tracking:check()
    local v=self.vehicle
    local x,y,z=v:getX(),v:getY(),v:getZ()
    if self.x==x and self.y==y and math.floor(self.z)==math.floor(z) then
        local a,b=self.forward,v:getForwardVector(Vector3f.new())
        local dot=float(float(float(a.x*b.x)+float(a.y*b.y))+float(a.z*b.z))
        if dot>=float(0.999) then return false end
        a:set(b)
    end
    self.x,self.y,self.z=x,y,z
    return true
end
function remove:init(map,v)
    self.map,self.vehicle=map,v
    return self
end
function move:init(map,v)
    remove.init(self,map,v)
    self.poly:init(v:getPoly())
    self.polyPlusRadius:init(v:getPolyPlusRadius())
    self.poly.z,self.polyPlusRadius.z=float(self.poly.z+32),float(self.polyPlusRadius.z+32)
    self.upVectorDot=v:getUpVectorDot()
    return self
end
function add:init(map,v)
    move.init(self,map,v)
    self.crawlOffsets:clear()
    self.crawlOffsets:addAll(v:getScript():getCrawlOffsets())
    return self
end
local function transfer(dst,src)
    dst.poly:init(src.poly)
    dst.polyPlusRadius:init(src.polyPlusRadius)
    dst.upVectorDot=src.upVectorDot
end
function add:execute()
    local map,v=self.map,self.vehicle
    local dst=vehicle.alloc()
    transfer(dst,self)
    dst.crawlOffsets:clear()
    dst.crawlOffsets:addAll(self.crawlOffsets)
    map.vehicles:add(dst)
    map.vehicleMap[v]=dst
    self.vehicle=nil
end
function move:execute()
    local dst=self.map.vehicleMap[self.vehicle]
    if dst then transfer(dst,self) end
    self.vehicle=nil
end
function remove:execute()
    local map,v=self.map,self.vehicle
    local prior=map.vehicleMap[v]
    if prior then
        map.vehicleMap[v]=nil
        map.vehicles:remove(prior)
        prior:release()
    end
    self.vehicle=nil
end
pooled(cluster,function(c) c.rects=ArrayList.new() end,function(c) c.rects:clear() c.map=nil end)
function cluster:init()
    self.rects:clear()
    return self
end
function cluster:merge(other)
    for i=0,other.rects:size()-1 do other.rects:get(i).cluster=self end
    self.rects:addAll(other.rects)
    other.rects:clear()
end
function cluster:bounds()
    local l,t,r,b=2147483647,2147483647,-2147483648,-2147483648
    for i=0,self.rects:size()-1 do
        local v=self.rects:get(i)
        l,t=math.min(l,v:left()),math.min(t,v:top())
        r,b=math.max(r,v:right()),math.max(b,v:bottom())
    end
    return VehicleRect.alloc():init(l,t,r-l,b-t,self.z)
end
function root:createVehicleCluster(rect,rects,clusters)
    local function fresh()
        local c=cluster.alloc():init()
        c.z,c.map=rect.z,self
        clusters:add(c)
        return c
    end
    local function assign(v,c)
        v.cluster=c
        c.rects:add(v)
    end
    for i=0,rects:size()-1 do
        local other=rects:get(i)
        if other~=rect and other.z==rect.z and (not rect.cluster or other.cluster~=rect.cluster) and rect:isAdjacent(other) then
if not rect.cluster then assign(rect,other.cluster or fresh()) end
if not other.cluster then assign(other,rect.cluster)
elseif rect.cluster~=other.cluster then
    local previous=other.cluster
    clusters:remove(previous)
    rect.cluster:merge(previous)
    previous:release()
end
        end
    end
    if not rect.cluster then assign(rect,fresh()) end
end
function root:createVehicleClusters()
    local rects=ArrayList.new()
    self.clusters:clear()
    for i=0,self.vehicles:size()-1 do
        local car=self.vehicles:get(i)
        local rect=car.polyPlusRadius:getAABB(VehicleRect.alloc())
        rect.vehicle=car
        rects:add(rect)
    end
    for i=0,rects:size()-1 do self:createVehicleCluster(rects:get(i),rects,self.clusters) end
end
-- Topology shared by visibility, segment tests and path endpoint adjustment.
local box,node,link,edge,ring,obstacle={},{},{},{},{},{}
local hits=api.enumClass('zombie.pathfind.EdgeRingHit')
local function releaseAll(list)
    for i=0,list:size()-1 do list:get(i):release() end
end
pooled(box)
function box:init(x,y,w,h)
    self.x,self.y,self.w,self.h=float(x),float(y),float(w),float(h)
    return self
end
function box:left() return self.x end
function box:top() return self.y end
function box:right() return float(self.x+self.w) end
function box:bottom() return float(self.y+self.h) end
function box:width() return self.w end
function box:height() return self.h end
function box:containsPoint(x,y)
    return x>=self.x and y>=self.y and x<self:right() and y<self:bottom()
end
function box:intersects(other)
    return self.x<other:right() and self:right()>other.x and self.y<other:bottom() and self:bottom()>other.y
end
pooled(link,nil,function(c) c.node1,c.node2=nil,nil end)
function link:init(a,b,flags)
    self.node1,self.node2,self.flags=a,b,flags
    return self
end
function link:otherNode(n)
    assert(n==self.node1 or n==self.node2,'node not in connection')
    if n==self.node1 then return self.node2 end
    return self.node1
end
function link:has(mask) return intersects(self.flags,mask) end
function root:connectTwoNodes(a,b,flags)
    local v=link.alloc():init(a,b,flags or 0)
    a.visible:add(v)
    b.visible:add(v)
    return v
end
function root:breakConnection(v,other)
    if other then
        for i=0,v.visible:size()-1 do
local c=v.visible:get(i)
if c:otherNode(v)==other then self:breakConnection(c) return end
        end
    elseif not v.pooled then
        v.node1.visible:remove(v)
        v.node2.visible:remove(v)
        v:release()
    end
end
local function disconnect(n)
    while not n.visible:isEmpty() do root:breakConnection(n.visible:get(n.visible:size()-1)) end
end
local nextNode=1
pooled(node,function(n)
    n.id,n.edges,n.visible=nextNode,ArrayList.new(),ArrayList.new()
    nextNode=nextNode+1
end,function(n)
    disconnect(n)
    n.square,n.map=nil,nil
    n.edges:clear()
    if n.graphs then n.graphs:clear() end
end)
node.releaseAll=releaseAll
function node:init(x,y,z)
    local sq
    if type(x)=='table' then sq=x x,y,z=sq.x+0.5,sq.y+0.5,sq.z end
    self.x,self.y,self.z,self.square,self.ignore,self.flags=float(x),float(y),z,sq,false,0
    self.map=sq and sq.map
    self.edges:clear()
    self.visible:clear()
    if self.graphs then self.graphs:clear() end
    return self
end
function node:setXY(x,y)
    self.x,self.y=float(x),float(y)
    return self
end
function node:addGraph(g)
    if not self.graphs then self.graphs=ArrayList.new() end
    if not self.graphs:contains(g) then self.graphs:add(g) end
    self.map=g.cluster.map
end
function node:sharesEdge(other)
    for i=0,self.edges:size()-1 do if self.edges:get(i):hasNode(other) then return true end end
    return false
end
function node:sharesShape(other)
    for i=0,self.edges:size()-1 do
        local shape=self.edges:get(i).obstacle
        if shape then
for j=0,other.edges:size()-1 do if other.edges:get(j).obstacle==shape then return true end end
        end
    end
    return false
end
function node:getObstacles(dst)
    for i=0,self.edges:size()-1 do
        local shape=self.edges:get(i).obstacle
        if shape and not dst:contains(shape) then dst:add(shape) end
    end
end
function node:onSameShapeButDoesNotShareAnEdge(other)
    local obstacles=ArrayList.new()
    self:getObstacles(obstacles)
    for i=0,obstacles:size()-1 do
        local shape=obstacles:get(i)
        if shape:hasNode(other) and not shape:hasAdjacentNodes(self,other) then return true end
    end
    return false
end
function node:hasFlag(mask) return intersects(self.flags,mask) end
function node:isConnectedTo(other)
    if self:hasFlag(4) then return true end
    for i=0,self.visible:size()-1 do
        local connection=self.visible:get(i)
        if connection.node1==other or connection.node2==other then return true end
    end
    return false
end
function node:isOnEdgeOfLoadedArea()
    local map=self.map or root
    local x,y=math.floor(self.x),math.floor(self.y)
    return x%8==0 and not map:getChunkFromSquarePos(x-1,y) or x%8==7 and not map:getChunkFromSquarePos(x+1,y)
        or y%8==0 and not map:getChunkFromSquarePos(x,y-1) or y%8==7 and not map:getChunkFromSquarePos(x,y+1)
end
function root:getExistingNodeForSquare(sq)
    local map=sq.map
    if not map or self~=root and self~=map then return end
    local n=map.squareToNode[sq.id]
    if n and n.square==sq then return n end
end
function root:getNodeForSquare(sq)
    local map=sq.map
    if not map or self~=root and self~=map then return end
    local current=self:getExistingNodeForSquare(sq)
    if not current then
        current=node.alloc():init(sq)
        map.squareToNode[sq.id]=current
    end
    return current
end
pooled(edge,function(e)
    e.intersections,e.normal=ArrayList.new(),Vector2.new()
end,function(e)
    e.node1,e.node2,e.obstacle,e.edgeRing=nil,nil,nil,nil
    e.intersections:clear()
end)
edge.releaseAll=releaseAll
function edge:init(a,b,shape,list)
    self.node1,self.node2,self.obstacle,self.edgeRing=a,b,shape,list
    a.edges:add(self)
    b.edges:add(self)
    self.intersections:clear()
    self.normal:set(float(b.x-a.x),float(b.y-a.y))
    self.normal:normalize()
    self.normal:rotate(float(math.pi/2))
    return self
end
function edge:hasNode(n) return n==self.node1 or n==self.node2 end
local function closest(self,x,y)
    local a,b=self.node1,self.node2
    if not a:isConnectedTo(b) then return end
    local dx,dy=float(b.x-a.x),float(b.y-a.y)
    local t=float(float(float(x-a.x)*dx)+float(float(y-a.y)*dy))/(dx*dx+dy*dy)
    local u,v,n
    if t<=0 then u,v,n=a.x,a.y,a
    elseif t>=1 then u,v,n=b.x,b.y,b
    else u,v=a.x+t*dx,a.y+t*dy end
    return (x-u)^2+(y-v)^2,u,v,n
end
function edge:getClosestPointOnEdge(x,y,out)
    local ds,u,v,n=closest(self,x,y)
    if ds and ds<out.distSq then
        out.point:set(float(u),float(v))
        out.distSq,out.edge,out.node=ds,self,n
    end
end
function edge:isPointOn(x,y)
    local ds=closest(self,x,y)
    return ds~=nil and ds<1e-6
end
function edge:split(n)
    local old=self.node2
    local added=edge.alloc():init(n,old,self.obstacle,self.edgeRing)
    self.edgeRing:add(self.edgeRing:indexOf(self)+1,added)
    root:breakConnection(self.node1,old)
    old.edges:remove(self)
    self.node2=n
    n.edges:add(self)
    return added
end
pooled(ring,function(r) r.items=ArrayList.new() end,function(r)
    edge.releaseAll(r.items)
    r.items:clear()
end)
ring.releaseAll=releaseAll
for _,name in ipairs({'get','remove','size','indexOf','contains','clear','isEmpty'}) do
    ring[name]=function(self,...) return self.items[name](self.items,...) end
end
function ring:add(i,v)
    if v then return self.items:add(i,v) end
    assert(not self.items:contains(i),'duplicate path edge')
    return self.items:add(i)
end
function ring:hasNode(n)
    for i=0,self:size()-1 do if self:get(i):hasNode(n) then return true end end
    return false
end
function ring:hasAdjacentNodes(a,b)
    for i=0,self:size()-1 do
        local e=self:get(i)
        if e:hasNode(a) and e:hasNode(b) then return true end
    end
    return false
end
function ring:isPointInPolygon_CrossingNumber(x,y)
    local odd=false
    for i=0,self:size()-1 do
        local e=self:get(i)
        local a,b=e.node1,e.node2
        if (a.y<=y)~=(b.y<=y) then
local t=float(float(y-a.y)/float(b.y-a.y))
if x<float(a.x+float(t*float(b.x-a.x))) then odd=not odd end
        end
    end
    return odd
end
function ring:isLeft(x,y,u,v,a,b)
    return float(float(float(u-x)*float(b-y))-float(float(a-x)*float(v-y)))
end
function ring:isPointInPolygon_WindingNumber(x,y,flags)
    local count=0
    for i=0,self:size()-1 do
        local e=self:get(i)
        local a,b=e.node1,e.node2
        if intersects(flags,16) and e:isPointOn(x,y) then return hits.OnEdge end
        if a.y<=y then
if b.y>y and self:isLeft(a.x,a.y,b.x,b.y,x,y)>0 then count=count+1 end
        elseif b.y<=y and self:isLeft(a.x,a.y,b.x,b.y,x,y)<0 then count=count-1 end
    end
    return count==0 and hits.Outside or hits.Inside
end
function ring:lineSegmentIntersects(x,y,u,v)
    local dx,dy=float(u-x),float(v-y)
    local length=float(math.sqrt(float(float(dx*dx)+float(dy*dy))))
    if length==0 then return self:isPointInPolygon_WindingNumber(x,y,0)~=hits.Outside end
    dx,dy=float(dx/length),float(dy/length)
    for i=0,self:size()-1 do
        local e=self:get(i)
        if not e:isPointOn(x,y) and not e:isPointOn(u,v) then
local a,b=e.node1,e.node2
local ox,oy=float(x-a.x),float(y-a.y)
local ex,ey=float(b.x-a.x),float(b.y-a.y)
local det=float(float(ey*dx)-float(ex*dy))
if det~=0 then
    local factor=float(1/det)
    local t=float(float(float(ex*oy)-float(ey*ox))*factor)
    if t>=0 and t<=length then
        local q=float(float(float(oy*dx)-float(ox*dy))*factor)
        if q>=0 and q<=1 then return true end
    end
end
        end
    end
    return self:isPointInPolygon_WindingNumber(float((x+u)/2),float((y+v)/2),0)~=hits.Outside
end
function ring:getClosestPointOnEdge(x,y,out)
    for i=0,self:size()-1 do self:get(i):getClosestPointOnEdge(x,y,out) end
end
pooled(obstacle,function(v)
    v.inner,v.crawlNodes=ArrayList.new(),ArrayList.new()
end,function(v)
    if v.outer then v.outer:release() end
    if v.bounds then v.bounds:release() end
    v.outer,v.bounds,v.nodeCrawlFront,v.nodeCrawlRear,v.vehicle=nil,nil,nil,nil,nil
    ring.releaseAll(v.inner)
    v.inner:clear()
    v.crawlNodes:clear()
end)
obstacle.releaseAll=releaseAll
function obstacle:init(source)
    self.vehicle=source and source.polyPlusRadius and source or nil
    self.outer=ring.alloc()
    self.nodeCrawlFront,self.nodeCrawlRear=nil,nil
    self.inner:clear()
    self.crawlNodes:clear()
    return self
end
for _,name in ipairs({'hasNode','hasAdjacentNodes','lineSegmentIntersects'}) do
    obstacle[name]=function(self,...)
        if ring[name](self.outer,...) then return true end
        for i=0,self.inner:size()-1 do if ring[name](self.inner:get(i),...) then return true end end
        return false
    end
end
function obstacle:isPointInside(x,y,flags)
    if self.outer:isPointInPolygon_WindingNumber(x,y,flags or 0)~=hits.Inside then return false end
    for i=0,self.inner:size()-1 do
        if self.inner:get(i):isPointInPolygon_WindingNumber(x,y,flags or 0)~=hits.Outside then return false end
    end
    return true
end
function obstacle:isNodeInsideOf(n)
    return not self:hasNode(n) and self.bounds:containsPoint(n.x,n.y) and self:isPointInside(n.x,n.y)
end
function obstacle:getClosestPointOnEdge(x,y,out)
    out.edge,out.node,out.distSq=nil,nil,math.huge
    self.outer:getClosestPointOnEdge(x,y,out)
    for i=0,self.inner:size()-1 do self.inner:get(i):getClosestPointOnEdge(x,y,out) end
end
function obstacle:splitEdgeAtNearestPoint(out,z,adjust)
    if not out.edge then return false end
    adjust.obstacle=self
    adjust.isNodeNew=not out.node
    if out.node then
        adjust.node,adjust.newEdge=out.node,nil
    else
        adjust.node=node.alloc():init(out.point.x,out.point.y,z)
        adjust.newEdge=out.edge:split(adjust.node)
    end
    return true
end
function obstacle:unsplit(split,list)
    for i=0,list:size()-1 do
        local e=list:get(i)
        if e.node1==split then
if i>0 then
    local prev=list:get(i-1)
    prev.node2=e.node2
    e.node2.edges:remove(e)
    e.node2.edges:add(prev)
    root:connectTwoNodes(prev.node1,prev.node2)
else list:get(1).node1=list:get(list:size()-1).node2 end
e:release()
list:remove(i)
return
        end
    end
end
function obstacle:calcBounds()
    local l,t,r,b=math.huge,math.huge,1.401298464324817e-45,1.401298464324817e-45
    for i=0,self.outer:size()-1 do
        local n=self.outer:get(i).node1
        l,t,r,b=math.min(l,n.x),math.min(t,n.y),math.max(r,n.x),math.max(b,n.y)
    end
    if self.bounds then self.bounds:release() end
    self.bounds=box.alloc():init(l-float(0.01),t-float(0.01),float(r-l)+float(0.02),float(b-t)+float(0.02))
end
function obstacle:getClosestInteriorCrawlNode(x,y)
    local found,best=nil,math.huge
    for i=1,self.crawlNodes:size()-1,3 do
        local n=self.crawlNodes:get(i)
        local d=IsoUtils.DistanceToSquared(n.x,n.y,x,y)
        if d<best then found,best=n,d end
    end
    return found
end
function obstacle:connectCrawlNode(g,other,a,b)
    if self:isNodeInsideOf(b) then
        if not b:hasFlag(2) then b.flags=b.flags+2 end
        a=self:getClosestInteriorCrawlNode(b.x,b.y)
        if a and not a:isConnectedTo(b) then root:connectTwoNodes(a,b) end
    elseif not a.ignore and not b.ignore and not a:isConnectedTo(b) and g:isVisible(a,b) then
        root:connectTwoNodes(a,b)
    end
end
function obstacle:connectCrawlNodes(g,other)
    local function pair(a,b,c,d)
        self:connectCrawlNode(g,other,a,c)
        self:connectCrawlNode(g,other,a,d)
        self:connectCrawlNode(g,other,b,c)
        self:connectCrawlNode(g,other,b,d)
    end
    pair(self.nodeCrawlFront,self.nodeCrawlRear,other.nodeCrawlFront,other.nodeCrawlRear)
    local a,b=self.crawlNodes,other.crawlNodes
    for i=0,a:size()-1,3 do
        for j=0,b:size()-1,3 do pair(a:get(i),a:get(i+2),b:get(j),b:get(j+2)) end
    end
end
local function lineHit(x,y,u,v,a,b,c,d)
    local dx,dy,ex,ey=float(u-x),float(v-y),float(c-a),float(d-b)
    local det=float(float(ey*dx)-float(ex*dy))
    if det==0 then return false end
    local ox,oy=float(x-a),float(y-b)
    local t=float(float(ex*oy)-float(ey*ox))/det
    local q=float(float(dx*oy)-float(dy*ox))/det
    if t>=0 and t<=1 and q>=0 and q<=1 then return float(t),float(q),float(x+t*dx),float(y+t*dy) end
end
function root:intersectLineWithVehicle(x,y,u,v,car,out)
    if not car or not car:getScript() then return false end
    local points=car:getPoly().borders
    local closest=math.huge
    for i=0,3 do
        local a,b=points[i],points[(i+1)%4]
        local t,q,px,py=lineHit(x,y,u,v,a.x,a.y,b.x,b.y)
        if t==false then return false end
        if t then
local distance=IsoUtils.DistanceTo(x,y,px,py)
if distance<closest then out:set(px,py) closest=distance end
        end
    end
    return closest<math.huge
end
local intersection={}
function intersection.new(a,b,t,q,x,y)
    local n=x
    if y~=nil then n=node.alloc():init(x,y,a.node1.z) end
    return setmetatable({edge1=a,edge2=b,dist1=t,dist2=q,nodeSplit=n},{__index=intersection,__metatable=false})
end
function intersection:split(e) return e:split(self.nodeSplit) end
function graph:getIntersection(a,b)
    local p,q,u,v=a.node1,a.node2,b.node1,b.node2
    local s,t,x,y=lineHit(p.x,p.y,q.x,q.y,u.x,u.y,v.x,v.y)
    if s then return intersection.new(a,b,s,t,x,y) end
end
function graph:isVisible(a,b)
    if a:sharesEdge(b) then return not a:onSameShapeButDoesNotShareAnEdge(b) end
    if a:sharesShape(b) then return false end
    for i=0,self.edges:size()-1 do if self:intersects(a,b,self.edges:get(i)) then return false end end
    for i=0,self.perimeterEdges:size()-1 do if self:intersects(a,b,self.perimeterEdges:get(i)) then return false end end
    return true
end
local function vertexList(g)
    local list=ArrayList.new()
    list:addAll(g.nodes)
    list:addAll(g.perimeterNodes)
    return list
end
function graph:addNode(n)
    n.map=self.cluster.map
    if self.created and not n.ignore then
        local list=vertexList(self)
        for i=0,list:size()-1 do
local prior=list:get(i)
if not prior.ignore and self:isVisible(prior,n) then root:connectTwoNodes(n,prior) end
        end
    end
    self.nodes:add(n)
end
function graph:removeNode(n)
    self.nodes:remove(n)
    disconnect(n)
end
function graph:getPointOutsideObstacles(x,y,z,adjust)
    local best
    for i=0,self.obstacles:size()-1 do
        local shape=self.obstacles:get(i)
        if shape.bounds:containsPoint(x,y) and shape:isPointInside(x,y) then
local out={point=Vector2f.new()}
shape:getClosestPointOnEdge(x,y,out)
if out.edge and (not best or out.distSq<best.distSq) then best=out end
        end
    end
    if not best then return 0 end
    if not best.edge.obstacle:splitEdgeAtNearestPoint(best,math.floor(z),adjust) then return -1 end
    adjust.graph=self
    if adjust.isNodeNew then self.edges:add(adjust.newEdge) self:addNode(adjust.node) end
    return 1
end
function graph:addEdgesForVehicle(car)
    local poly=car.polyPlusRadius
    local z=math.floor(poly.z)
    local function point(x,y,flags)
        local n=node.alloc():init(x,y,z)
        n.flags,n.map=flags or 0,self.cluster.map
        self.nodes:add(n)
        return n
    end
    local function midpoint(a,b,flags) return point((a.x+b.x)/2,(a.y+b.y)/2,flags) end
    local function along(a,b,f)
        return point(a.x+float(float(b.x-a.x)*f),a.y+float(float(b.y-a.y)*f),1)
    end
    local function split(e,n)
        local part=e:split(n)
        self.edges:add(part)
        return part
    end
    local p={}
    for i=1,4 do p[i]=point(poly['x'..i],poly['y'..i]) end
    local shape=obstacle.alloc():init(car)
    self.obstacles:add(shape)
    for i=1,4 do
        local e=edge.alloc():init(p[i],p[i%4+1],shape,shape.outer)
        shape.outer:add(e)
        self.edges:add(e)
    end
    shape:calcBounds()
    if car.upVectorDot<float(0.95) then return end
    shape.nodeCrawlFront=midpoint(p[1],p[2],1)
    shape.nodeCrawlRear=midpoint(p[3],p[4],1)
    local left,right=shape.outer:get(1),shape.outer:get(3)
    local front,rear=shape.outer:get(0),shape.outer:get(2)
    split(front,shape.nodeCrawlFront)
    split(rear,shape.nodeCrawlRear)
    for i=0,car.crawlOffsets:size()-1 do
        local f=car.crawlOffsets:get(i)
        local l,r=along(p[3],p[2],f),along(p[4],p[1],f)
        local middle=midpoint(l,r,3)
        shape.crawlNodes:add(l)
        shape.crawlNodes:add(middle)
        shape.crawlNodes:add(r)
        split(left,l)
        right=split(right,r)
    end
end
local order={}
function order:compare(a,b)
    local u=self.edge==a.edge1 and a.dist1 or a.dist2
    local v=self.edge==b.edge1 and b.dist1 or b.dist2
    return u<v and -1 or u>v and 1 or 0
end
function graph:checkEdgeIntersectionSplit(edges)
    for i=edges:size()-1,0,-1 do
        local e=edges:get(i)
        local list=e.intersections
        if not list:isEmpty() then
order.edge=e
for j=1,list:size()-1 do
    local value,k=list:get(j),j
    while k>0 and order:compare(list:get(k-1),value)>0 do
        list:set(k,list:get(k-1))
        k=k-1
    end
    list:set(k,value)
end
order.edge=nil
for j=list:size()-1,0,-1 do self.edges:add(list:get(j):split(e)) end
        end
    end
end
local function boundary(shape,i)
    if i<0 then return shape.outer end
    return shape.inner:get(i)
end
function graph:checkEdgeIntersection(a,b)
    if a then
        for i=0,a:size()-1 do
local first=a:get(i)
for j=0,b:size()-1 do
    local second=b:get(j)
    if self:intersects(first.node1,first.node2,second) then
        local hit=self:getIntersection(first,second)
        if hit then
            first.intersections:add(hit)
            second.intersections:add(hit)
            hit.nodeSplit.map=self.cluster.map
            self.nodes:add(hit.nodeSplit)
            self.intersectNodes:add(hit.nodeSplit)
        end
    end
end
        end
        return
    end
    for i=0,self.obstacles:size()-1 do
        local first=self.obstacles:get(i)
        for j=i+1,self.obstacles:size()-1 do
local second=self.obstacles:get(j)
if first.bounds:intersects(second.bounds) then
    for u=-1,first.inner:size()-1 do for v=-1,second.inner:size()-1 do
        self:checkEdgeIntersection(boundary(first,u),boundary(second,v))
    end end
end
        end
    end
    for i=0,self.obstacles:size()-1 do
        local shape=self.obstacles:get(i)
        for k=-1,shape.inner:size()-1 do self:checkEdgeIntersectionSplit(boundary(shape,k)) end
    end
end
function graph:checkNodesInObstacles()
    local list=vertexList(self)
    for i=0,list:size()-1 do
        local n=list:get(i)
        for j=0,self.obstacles:size()-1 do
if self.obstacles:get(j):isNodeInsideOf(n) then n.ignore=true break end
        end
    end
end
function graph:calculateNodeVisibility()
    local list=vertexList(self)
    local function eligible(n) return not n.ignore and (not n.square or not n.square:has(504)) end
    for i=0,list:size()-1 do
        local a=list:get(i)
        if eligible(a) then
for j=i+1,list:size()-1 do
    local b=list:get(j)
    if eligible(b) and not (a:hasFlag(8) and b:hasFlag(8))
        and not a:isConnectedTo(b) and self:isVisible(a,b) then root:connectTwoNodes(a,b) end
end
        end
    end
end
local function splitCrossing(g,shape,inside,c)
    local other=c:otherNode(inside)
    local middle=shape:getClosestInteriorCrawlNode(inside.x,inside.y)
    for i=0,shape.outer:size()-1 do
        local e=shape.outer:get(i)
        local p,q,u,v=e.node1,e.node2,c.node1,c.node2
        local t,s,x,y=lineHit(p.x,p.y,q.x,q.y,u.x,u.y,v.x,v.y)
        if t then
local n=node.alloc():init(x,y,g.cluster.z)
n.flags,n.map=1,g.cluster.map
local connected=p:isConnectedTo(q)
local extra=e:split(n)
if connected then root:connectTwoNodes(p,n) root:connectTwoNodes(n,q) end
g.edges:add(extra)
g.nodes:add(n)
root:connectTwoNodes(other,n,c:has(2) and 3 or 1)
root:connectTwoNodes(n,middle)
break
        end
    end
    root:breakConnection(c)
end
function graph:connectVehicleCrawlNodes()
    local map=self.cluster.map
    for i=0,self.obstacles:size()-1 do
        local shape=self.obstacles:get(i)
        if shape.vehicle and shape.nodeCrawlFront then
local nodes=shape.crawlNodes
local count=nodes:size()
for j=0,count-1,3 do
    local middle=nodes:get(j+1)
    root:connectTwoNodes(nodes:get(j),middle)
    root:connectTwoNodes(nodes:get(j+2),middle)
    if j+3<count then root:connectTwoNodes(middle,nodes:get(j+4)) end
end
if count>0 then
    root:connectTwoNodes(shape.nodeCrawlFront,nodes:get(count-2))
    root:connectTwoNodes(shape.nodeCrawlRear,nodes:get(1))
    local b=shape.bounds
    for y=math.floor(b:top()),math.ceil(b:bottom())-1 do
        for x=math.floor(b:left()),math.ceil(b:right())-1 do
            local sq=map:getSquare(x,y,self.cluster.z)
            if sq and shape:isPointInside(x+0.5,y+0.5) then
                local inside=map:getNodeForSquare(sq)
                for k=inside.visible:size()-1,0,-1 do
                    local c=inside.visible:get(k)
                    if c:has(1) then splitCrossing(self,shape,inside,c) end
                end
            end
        end
    end
end
for j=i+1,self.obstacles:size()-1 do
    local other=self.obstacles:get(j)
    if other.vehicle and other.nodeCrawlFront then
        shape:connectCrawlNodes(self,other)
        other:connectCrawlNodes(self,shape)
    end
end
        end
    end
end
-- Restore the directed edge rings from the same big-endian point list
-- for both visibility graphs and per-level collision data.
local function readEdges(self,b,obj,outer,z,reverse)
    local count=b:getShort()
    assert(count>=0 and b:remaining()>=count*8,'invalid collision ring')
    if count<3 then b:position(b:position()+count*8) return end
    local edges=obj.outer
    if not outer then
        edges=ring.alloc()
        obj.inner:add(edges)
    end
    local first=self.nodes:size()
    for i=1,count do
        local n=node.alloc():init(b:getFloat(),b:getFloat(),z)
        if reverse then
n.flags=4
self.nodes:add(first,n)
        else
if i<count and not self:contains(n.x,n.y,n.z) then n.ignore=true end
self.nodes:add(n)
        end
    end
    for j=0,count-1 do
        local a,c=self.nodes:get(first+j),self.nodes:get(first+(j+1)%count)
        edges:add(edge.alloc():init(a,c,obj,edges))
    end
end
local function readPolygon(self,b,z)
    local obj=obstacle.alloc():init()
    self:getEdgesFromBuffer(b,obj,true,z)
    local holes=b:getShort()
    for i=1,holes do self:getEdgesFromBuffer(b,obj,false,z) end
    obj:calcBounds()
    self.obstacles:add(obj)
    if self.edges then
        local function append(list)
for i=0,list:size()-1 do self.edges:add(list:get(i)) end
        end
        append(obj.outer)
        for i=0,obj.inner:size()-1 do append(obj.inner:get(i)) end
    end
end
do
    local cache,layer=chunkData,{}
    function cache.new() return setmetatable({data={}},{__index=cache,__metatable=false}) end
    function cache:init(part,z)
        assert(z>=0 and z<64 and z%1==0,'invalid collision level')
        local l=self.data[z]
        if not l then
l=layer.alloc()
l:init(part,z)
self.data[z]=l
        elseif l.epoch~=part.map.epochCount then
l:clear()
l:init(part,z)
        end
        return l
    end
    local function free(l)
        l:clear()
        l:release()
    end
    function cache:clear()
        for z,l in pairs(self.data) do free(l) self.data[z]=nil end
    end
    pooled(layer,function(l) l.obstacles,l.nodes=ArrayList.new(),ArrayList.new() end)
    function layer:clear()
        node.releaseAll(self.nodes)
        self.nodes:clear()
        obstacle.releaseAll(self.obstacles)
        self.obstacles:clear()
        self.chunk=nil
    end
    layer.readPolygon=readPolygon
    function layer:getEdgesFromBuffer(b,obj,outer) readEdges(self,b,obj,outer,self.z,true) end
    function layer:addEdgesForVehicle(car)
        local p=car.polyPlusRadius
        local obj=obstacle.alloc():init(car)
        local points={}
        for i=1,4 do
local n=node.alloc():init(p['x'..i],p['y'..i],math.floor(p.z))
n.flags=4
points[i]=n
self.nodes:add(n)
        end
        for i=1,4 do obj.outer:add(edge.alloc():init(points[i],points[i%4+1],obj,obj.outer)) end
        obj:calcBounds()
        self.obstacles:add(obj)
    end
    function layer:init(part,z)
        local map=part.map
        self.chunk,self.z,self.epoch=part,z,map.epochCount
        local clip=clipper.new()
        local cx,cy,bevel=part.wx*8,part.wy*8,float(0.19800001)
        for y=cy-2,cy+9 do for x=cx-2,cx+9 do
local s=map:getSquare(x,y,z)
if s and s:has(512) then
    if s:isReallySolid() or s:has(216) then clip:addAABBBevel(x-0.3,y-0.3,x+1.3,y+1.3,bevel) end
    if s:has(258) then clip:addAABBBevel(x-0.3,y-0.3,x+0.3,y+1.3,bevel) end
    if s:has(36) then clip:addAABBBevel(x-0.3,y-0.3,x+1.3,y+0.3,bevel) end
    if s:has(256) and map:getSquare(x+1,y,z) then
        clip:addAABBBevel(x+0.7,y-0.3,x+1.3,y+1.3,bevel)
    end
    if s:has(32) and map:getSquare(x,y+1,z) then
        clip:addAABBBevel(x-0.3,y+0.7,x+1.3,y+1.3,bevel)
    end
else clip:addAABB(x,y,x+1,y+1) end
        end end
        polygons(clip,self,z)
        local area=box.alloc():init(cx-2,cy-2,12,12)
        local rect=box.alloc()
        for i=0,map.vehicles:size()-1 do
local car=map.vehicles:get(i)
local p=car.polyPlusRadius
local x=math.min(p.x1,p.x2,p.x3,p.x4)
local y=math.min(p.y1,p.y2,p.y3,p.y4)
local u=math.max(p.x1,p.x2,p.x3,p.x4)
local v=math.max(p.y1,p.y2,p.y3,p.y4)
if area:intersects(rect:init(x,y,u-x,v-y)) then self:addEdgesForVehicle(car) end
        end
        area:release()
        rect:release()
    end
end
graph.readPolygon=readPolygon
function graph:getEdgesFromBuffer(b,obj,outer,z) readEdges(self,b,obj,outer,z,false) end
function graph:addWorldObstacles()
    local bounds=self.cluster:bounds()
    local x,y,z=bounds.x-1,bounds.y-1,self.cluster.z
    local grid={width=bounds.w+3,height=bounds.h+3}
    bounds:release()
    local shape=PolygonalMap2.ObjectOutline
    for j=0,grid.height-2 do for i=0,grid.width-2 do
        local s=self.cluster.map:getSquare(x+i,y+j,z)
        if s and self:contains(s,1) then
if s:has(504) or s:isReallySolid() then shape.setSolid(i,j,z,grid) end
if s:has(2) then shape.setWest(i,j,z,grid) end
if s:has(4) then shape.setNorth(i,j,z,grid) end
if s:has(262144) then shape.setWest(i+1,j,z,grid) end
if s:has(524288) then shape.setNorth(i,j+1,z,grid) end
        end
    end end
    local list=ArrayList.new()
    for j=0,grid.height-1 do for i=0,grid.width-1 do
        local v=shape.get(i,j,z,grid)
        if v.nw and v.nwW and v.nwN then
v:trace(grid,list)
if not list:isEmpty() then
    local obj=obstacle.alloc():init()
    for k=0,list:size()-2 do
        local n=list:get(k)
        n:setXY(n.x+x,n.y+y)
        n.ignore=not self:contains(n.x,n.y,z)
        self.nodes:add(n)
    end
    for k=1,list:size()-1 do
        local e=edge.alloc():init(list:get(k-1),list:get(k),obj,obj.outer)
        obj.outer:add(e)
        self.edges:add(e)
    end
    obj:calcBounds()
    self.obstacles:add(obj)
end
        end
    end end
    for i=0,grid.width-1 do for j=0,grid.height-1 do grid[i][j]:release() end end
end
function graph:addWorldObstaclesClipper()
    local bounds=self.cluster:bounds()
    local map,z=self.cluster.map,self.cluster.z
    local clip=clipper.new()
    for y=bounds:top()-1,bounds:bottom() do for x=bounds:left()-1,bounds:right() do
        local s=map:getSquare(x,y,z)
        if s and self:contains(s,1) then
if s:has(504) or s:isReallySolid() then clip:addAABB(x-0.3,y-0.3,x+1.3,y+1.3) end
local w,n=s:getAdjacentSquare(dir.W),s:getAdjacentSquare(dir.N)
if s:has(2) or s:isSlopedSurfaceEdgeBlocked(dir.W) or w and w:isSlopedSurfaceEdgeBlocked(dir.E) then
    clip:addAABB(x-0.3,y-0.3,x+0.3,y+1.3)
end
if s:has(4) or s:isSlopedSurfaceEdgeBlocked(dir.N) or n and n:isSlopedSurfaceEdgeBlocked(dir.S) then
    clip:addAABB(x-0.3,y-0.3,x+1.3,y+0.3)
end
        end
    end end
    bounds:release()
    polygons(clip,self,z)
end
function graph:create()
    if self.created then return end
    local rects=self.cluster.rects
    for i=0,rects:size()-1 do self:addEdgesForVehicle(rects:get(i).vehicle) end
    self:addWorldObstaclesClipper()
    for i=0,self.obstacles:size()-1 do
        local obj=self.obstacles:get(i)
        if not obj.vehicle then
self:splitWorldObstacleEdges(obj.outer)
for j=0,obj.inner:size()-1 do self:splitWorldObstacleEdges(obj.inner:get(j)) end
        end
    end
    self:checkEdgeIntersection()
    self:checkNodesInObstacles()
    self:calculateNodeVisibility()
    self:connectVehicleCrawlNodes()
    self.created=true
end
function node:createGraphsIfNeeded()
    if not self.graphs then return end
    for i=0,self.graphs:size()-1 do
        local g=self.graphs:get(i)
        if not g.created then g:create() end
    end
end
local function ensureVehicles(g) if not g.created then g:create() end end
function api.pathVehicleBlock(map,actor,x,y,z,u,v)
    if map.vehicles:isEmpty() then return false end
    local car=actor.getVehicle and actor:getVehicle()
    local own=car and map.vehicleMap[car]
    local crawling=actor.isCrawling and actor:isCrawling()
    local list=ArrayList.new()
    for _,part in ipairs({map:getChunkFromSquarePos(x,y),map:getChunkFromSquarePos(u,v)}) do
        map:getVisibilityGraphsOverlappingChunk(part,z,list)
    end
    for i=0,list:size()-1 do
        local g=list:get(i)
        if g:intersects(math.min(x,u),math.min(y,v),math.max(x,u)+1,math.max(y,v)+1,0) then
ensureVehicles(g)
for j=0,g.obstacles:size()-1 do
    local shape=g.obstacles:get(j)
    if shape.vehicle and shape.vehicle~=own and not (crawling and not shape.crawlNodes:isEmpty())
        and shape:lineSegmentIntersects(x+0.5,y+0.5,u+0.5,v+0.5)
        and not shape:isPointInside(x+0.5,y+0.5) then return true end
end
        end
    end
    return false
end
local graphLists={'edges','nodes','obstacles','intersectNodes','perimeterEdges','perimeterNodes','overlappedChunks'}
pooled(graph,function(g)
    for _,name in ipairs(graphLists) do g[name]=ArrayList.new() end
end,function(g)
    local c=g.cluster
    if c then
        for i=0,g.nodes:size()-1 do
local node=g.nodes:get(i)
if not node.square or c.map.squareToNode[node.square.id]~=node then node:release() end
        end
        for i=0,g.perimeterEdges:size()-1 do
local edge=g.perimeterEdges:get(i)
edge.node1:release()
edge:release()
        end
        for i=0,g.obstacles:size()-1 do g.obstacles:get(i):release() end
        for i=0,c.rects:size()-1 do c.rects:get(i):release() end
        c:release()
        g.cluster=nil
    end
    g:clearOverlappedChunks()
    for _,name in ipairs(graphLists) do g[name]:clear() end
end)
function graph:init(c)
    self.created,self.cluster=false,c
    for _,name in ipairs(graphLists) do self[name]:clear() end
    return self
end
function graph:isCreated() return self.created end
function graph:contains(x,y,z,expand)
    if type(x)=='table' then x,y,z,expand=x.x+0.5,x.y+0.5,x.z,y end
    local list=self.cluster.rects
    for i=0,list:size()-1 do
        if list:get(i):containsPoint(x,y,z,expand) then return true end
    end
    return false
end
local function relative(x,y,u,v,a,b)
    u,v,a,b=u-x,v-y,a-x,b-y
    local d=a*v-b*u
    if d==0 then
        d=a*u+b*v
        if d>0 then d=math.max(0,(a-u)*u+(b-v)*v) end
    end
    return d<0 and -1 or d>0 and 1 or 0
end
local function crosses(x,y,u,v,a,b,c,d)
    return relative(x,y,u,v,a,b)*relative(x,y,u,v,c,d)<=0 and relative(a,b,c,d,x,y)*relative(a,b,c,d,u,v)<=0
end
function graph:intersects(x,y,u,v,expand)
    if type(x)=='table' then
        return not u:hasNode(x) and not u:hasNode(y)
and crosses(x.x,x.y,y.x,y.y,u.node1.x,u.node1.y,u.node2.x,u.node2.y)
    end
    local list=self.cluster.rects
    for i=0,list:size()-1 do
        if list:get(i):intersects(x,y,u,v,expand) then return true end
    end
    return false
end
function graph:getClosestNodeTo(x,y)
    local best,distance=nil,math.huge
    for i=0,self.nodes:size()-1 do
        local node=self.nodes:get(i)
        local dx,dy=float(node.x-x),float(node.y-y)
        local ds=float(float(dx*dx)+float(dy*dy))
        if ds<distance then best,distance=node,ds end
    end
    return best
end
function graph:clearOverlappedChunks()
    local list=self.overlappedChunks
    for i=0,list:size()-1 do list:get(i):removeVisibilityGraph(self) end
    list:clear()
end
function graph:initOverlappedChunks()
    self:clearOverlappedChunks()
    local box,map=self.cluster:bounds(),self.cluster.map
    for y=math.floor((box:top()-1)/8),math.ceil(box:bottom()/8)-1 do
        for x=math.floor((box:left()-1)/8),math.ceil(box:right()/8)-1 do
local part=map:getChunkFromChunkPos(x,y)
if part and self:intersects(part:getMinX(),part:getMinY(),part:getMaxX()+1,part:getMaxY()+1,1) then
    self.overlappedChunks:add(part)
    part:addVisibilityGraph(self)
end
        end
    end
    box:release()
end
function root:getVisGraphForSquare(sq)
    return self:getVisGraphAt(sq.x+0.5,sq.y+0.5,sq.z)
end
local function clearGraphs(map)
    for i=0,map.graphs:size()-1 do map.graphs:get(i):release() end
    for id,n in pairs(map.squareToNode) do n:release() map.squareToNode[id]=nil end
    map.graphs:clear()
    map.clusters:clear()
end
-- Perimeter tracing works in coordinates relative to the expanded bounds.
-- The traces own their corner nodes. Walkable border squares, in contrast,
-- use the map's shared square-to-node lookup.
do
    local outline,grid={},{}
    pooled(outline)
    function outline:init(x,y,z)
        self.x,self.y,self.z=x,y,z
        self.w,self.n,self.e,self.s=false,false,false,false
        self.tw,self.tn,self.te,self.ts=false,false,false,false
        self.inner,self.innerCorner,self.start=false,false,false
        return self
    end
    local rules={
        W={0,0,'S',-1,-1,0,-1,'N'},
        N={1,0,'W',1,-1,1,0,'E'},
        E={1,1,'N',1,1,0,1,'S'},
        S={0,1,'E',-1,1,-1,0,'W'},
    }
    function grid.new()
        return setmetatable({elements={},w=0,h=0},{__index=grid,__metatable=false})
    end
    function grid:setSize(w,h)
        self.w,self.h=w,h
        return self
    end
    function grid:releaseElements()
        for i,e in pairs(self.elements) do e:release() self.elements[i]=nil end
    end
    function grid:get(x,y,z)
        if x<0 or y<0 or x>=self.w or y>=self.h then return end
        local i=x+y*self.w
        local e=self.elements[i]
        if not e then e=outline.alloc():init(x,y,z) self.elements[i]=e end
        return e
    end
    function grid:isInner(x,y,z)
        local e=self:get(x,y,z)
        return e~=nil and (e.start or e.inner)
    end
    for name,key in pairs({Inner='inner',West='w',North='n',East='e',South='s'}) do
        grid['set'..name]=function(self,x,y,z)
local e=self:get(x,y,z)
if e then e[key]=true end
        end
    end
    local function trace(g,start,co,nodes,extend)
        local d=start
        while true do
local step=rules[d]
local x,y,z=co.x,co.y,co.z
local u,v=x+step[1],y+step[2]
local tip=extend or node.alloc():init(u,v,z)
if extend then tip:setXY(u,v) else nodes:add(tip) end
co['t'..d:lower()]=true
local ax,ay=x+step[4],y+step[5]
local bx,by=x+step[6],y+step[7]
if g['canTrace_'..step[3]](g,ax,ay,z) then
    g:get(bx,by,z).innerCorner=true
    co,d,extend=g:get(ax,ay,z),step[3],nil
elseif g['canTrace_'..d](g,bx,by,z) then
    co,extend=g:get(bx,by,z),tip
elseif g['canTrace_'..step[8]](g,x,y,z) then
    d,extend=step[8],nil
else return end
        end
    end
    for d in pairs(rules) do
        local side=d:lower()
        grid['canTrace_'..d]=function(self,x,y,z)
local e=self:get(x,y,z)
return e~=nil and e.inner and e[side] and not e['t'..side]
        end
        grid['trace_'..d]=function(self,co,nodes,extend)
trace(self,d,co,nodes,extend)
        end
    end
    function grid:trace(co)
        local points=ArrayList.new()
        local start=node.alloc():init(co.x,co.y,co.z)
        co.start=true
        points:add(start)
        self:trace_N(co,points,nil)
        local last=points:get(points:size()-1)
        if math.modf(start.x+0.1)==math.modf(last.x+0.1) and math.modf(start.y+0.1)==math.modf(last.y+0.1) then
last:release()
points:set(points:size()-1,start)
        end
        return points
    end
    local work=grid.new()
    local function addFlag(n,flag)
        if not n:hasFlag(flag) then n.flags=n.flags+flag end
    end
    function graph:addPerimeterEdges()
        local c=self.cluster
        local bb=c:bounds()
        local x,y,z=bb.x-1,bb.y-1,c.z
        local g=work:setSize(bb.w+2,bb.h+2)
        bb:release()
        for i=0,c.rects:size()-1 do
local r=c.rects:get(i)
for j=r:top()-1,r:bottom() do for k=r:left()-1,r:right() do g:setInner(k-x,j-y,z) end end
        end
        for j=0,g.h-1 do for i=0,g.w-1 do
if g:get(i,j,z).inner then
    if not g:isInner(i-1,j,z) then g:setWest(i,j,z) end
    if not g:isInner(i,j-1,z) then g:setNorth(i,j,z) end
    if not g:isInner(i+1,j,z) then g:setEast(i,j,z) end
    if not g:isInner(i,j+1,z) then g:setSouth(i,j,z) end
end
        end end
        for j=0,g.h-1 do for i=0,g.w-1 do
local e=g:get(i,j,z)
if e.w or e.n or e.e or e.s or e.innerCorner then
    local sq=c.map:getSquare(x+i,y+j,z)
    if sq and not sq:isNonThumpableSolid() and not sq:has(504) then
        local n=c.map:getNodeForSquare(sq)
        addFlag(n,8)
        n:addGraph(self)
        self.perimeterNodes:add(n)
    end
end
if e.n and e.w and e.inner and not (e.tw or e.tn or e.te or e.ts) then
    local points=g:trace(e)
    for k=0,points:size()-1 do
        local p=points:get(k)
        if k==0 or p~=points:get(0) then p:setXY(x+p.x,y+p.y) end
    end
    for k=1,points:size()-1 do
        self.perimeterEdges:add(edge.alloc():init(points:get(k-1),points:get(k),nil,nil))
    end
end
        end end
        g:releaseElements()
    end
    local function nearby(g,squares,stairs)
        local c=g.cluster
        local bb=c:bounds()
        local pad=stairs and 4 or 1
        for y=bb:top()-pad,bb:bottom() do for x=bb:left()-pad,bb:right() do
local sq=c.map:getSquare(x,y,c.z)
if sq and (stairs and sq:has(72) or not stairs and (sq:isCanPathW() or sq:isCanPathN()))
    and not squares:contains(sq) then squares:add(sq) end
        end end
        bb:release()
    end
    function graph:getStairSquares(list) nearby(self,list,true) end
    function graph:getCanPathSquares(list) nearby(self,list,false) end
    local function register(g,n)
        for i=0,g.obstacles:size()-1 do
if g.obstacles:get(i):isNodeInsideOf(n) then n.ignore=true break end
        end
        g:addNode(n)
    end
    local function endpoint(map,sq)
        local g=map:getVisGraphForSquare(sq)
        local n=map:getNodeForSquare(sq)
        if g and not g.nodes:contains(n) then
n:addGraph(g)
register(g,n)
        end
        addFlag(n,16)
    end
    function root:addStairNodes()
        local list=ArrayList.new()
        for i=0,self.graphs:size()-1 do self.graphs:get(i):getStairSquares(list) end
        for i=0,list:size()-1 do
local s=list:get(i)
local dx,dy=1,0
if s:has(64) then dx,dy=0,1 end
local upper=self:getSquare(s.x-dx,s.y-dy,s.z+1)
local lower=self:getSquare(s.x+3*dx,s.y+3*dy,s.z)
if upper and lower and self:getSquare(s.x+dx,s.y+dy,s.z) and self:getSquare(s.x+2*dx,s.y+2*dy,s.z) then
    endpoint(self,upper)
    endpoint(self,lower)
end
        end
    end
    function root:getOrCreateCanPathNode(sq)
        local g=self:getVisGraphForSquare(sq)
        local n=self:getNodeForSquare(sq)
        if g and not g.nodes:contains(n) then register(g,n) end
        return n
    end
    local function eligible(s) return s and not s:isNonThumpableSolid() and not s:has(504) and s:has(512) end
    local function join(map,a,b,mask)
        if not eligible(b) then return end
        local flags=(a:has(mask) or b:has(131072)) and 3 or 1
        map:connectTwoNodes(map:getOrCreateCanPathNode(a),map:getOrCreateCanPathNode(b),flags)
    end
    function root:addCanPathNodes()
        local list=ArrayList.new()
        for i=0,self.graphs:size()-1 do self.graphs:get(i):getCanPathSquares(list) end
        for i=0,list:size()-1 do
local s=list:get(i)
if eligible(s) then
    if s:isCanPathW() then join(self,s,s:getAdjacentSquare(dir.W),163840) end
    if s:isCanPathN() then join(self,s,s:getAdjacentSquare(dir.N),196608) end
end
        end
    end
    function root:createVisibilityGraph(c)
        local g=graph.alloc():init(c)
        g:addPerimeterEdges()
        g:initOverlappedChunks()
        self.graphs:add(g)
    end
    function root:createVisibilityGraphs()
        clearGraphs(self)
        self:createVehicleClusters()
        for i=0,self.clusters:size()-1 do self:createVisibilityGraph(self.clusters:get(i)) end
        self:addStairNodes()
        self:addCanPathNodes()
    end
end
do
    local abs,min,max=math.abs,math.min,math.max
    local function horizontal(e) return abs(e.node1.x-e.node2.x)>abs(e.node1.y-e.node2.y) end
    function graph:trySplit(e,r,values)
        local a,b=e.node1,e.node2
        local axis=horizontal(e)
        local t,u=axis and a.x or a.y,axis and b.x or b.y
        local fixed=axis and a.y or a.x
        if axis then
if fixed<=r:top() or fixed>=r:bottom() then return end
        elseif fixed<=r:left() or fixed>=r:right() then return end
        local function boundary(c,offset)
local test=c+offset
if c>min(t,u) and c<max(t,u) and not values:contains(c)
    and not self:contains(axis and test or fixed,axis and fixed or test,self.cluster.z) then
    values:add(c)
end
        end
        boundary(axis and r:left() or r:top(),-0.5)
        boundary(axis and r:right() or r:bottom(),0.5)
    end
    function graph:splitWorldObstacleEdges(list)
        local rects=self.cluster.rects
        local hits=ArrayList.new()
        for i=list:size()-1,0,-1 do
local e=list:get(i)
hits:clear()
for j=0,rects:size()-1 do self:trySplit(e,rects:get(j),hits) end
if not hits:isEmpty() then
    local split={}
    for j=0,hits:size()-1 do split[j+1]=hits:get(j) end
    table.sort(split)
    local across=horizontal(e)
    local reverse=across and e.node1.x<e.node2.x or not across and e.node1.y<e.node2.y
    for j=1,#split do
        local at=split[reverse and #split-j+1 or j]
        local n=node.alloc():init(across and at or e.node1.x,across and e.node1.y or at,self.cluster.z)
        self.nodes:add(n)
        self.edges:add(e:split(n))
    end
end
        end
    end
    function root:getPointOutsideObjects(sq,tx,ty)
        local map=sq.map or self
        local x,y,z=sq.x,sq.y,sq.z
        local w,e=map:getSquare(x-1,y,z),map:getSquare(x+1,y,z)
        local n,s=map:getSquare(x,y-1,z),map:getSquare(x,y+1,z)
        local function occupied(p,mask)
return p and (p:has(504) or p:isReallySolid() or mask and p:has(mask))
        end
        local radius,pad=float(0.3),float(0.35000002)
        local l,t=x+(sq:isCollideW() and pad or 0),y+(sq:isCollideN() and pad or 0)
        local r,b=x+1-(occupied(e,2) and pad or 0),y+1-(occupied(s,4) and pad or 0)
        tx,ty=float(min(r,max(l,tx))),float(min(b,max(t,ty)))
        local west,east=tx<=float(x+radius),tx>=float(x+1-radius)
        local north,south=ty<=float(y+radius),ty>=float(y+1-radius)
        if west and north and (occupied(map:getSquare(x-1,y-1,z)) or n and n:has(2) or w and w:has(4))
or east and north and (occupied(map:getSquare(x+1,y-1,z),2) or e and e:has(4))
or west and south and (occupied(map:getSquare(x-1,y+1,z),4) or s and s:has(2))
or east and south and occupied(map:getSquare(x+1,y+1,z),6) then
local dx=west and float(float(x+radius)+0.05) or float(float(x+1-radius)-0.05)
local dy=north and float(float(y+radius)+0.05) or float(float(y+1-radius)-0.05)
if abs(dx-tx)<=abs(dy-ty) then tx=dx else ty=dy end
        end
        return node.alloc():init(tx,ty,z)
    end
end
local function rebuild(map)
    map:createVisibilityGraphs()
    map.rebuild=false
    map.epochCount=map.epochCount+1
end
local function apply(map,v,kind)
    if map.collideWithObstaclesPoly then
        local previous=map.vehicleState[v]
        map.collideWithObstaclesPoly:vehicleMoved(previous and previous.polyPlusRadius,
kind~=remove and v:getPolyPlusRadius() or nil)
    end
    local task=kind.alloc():init(map,v)
    task:execute()
    task:release()
    local record=map.vehicleState[v]
    if kind==remove then
        if record then record:release() end
        map.vehicleState[v]=nil
    elseif kind==add then
        map.vehicleState[v]=tracking.alloc():init(v)
        map.vehicleState[v].registered=false
    elseif record then
        record:init(v)
    end
    map.rebuild=true
end
local function resolve(self,v,create)
    if not v or type(v.getSquare)~='function' then return end
    local sq=v:getSquare()
    if not api.scratchSquare(sq) then return end
    local owner=sq:getCell()
    if not api.soundPreviewVehicle(v,owner) or not v:getScript() then return end
    local map=pathMap(owner,create)
    if self==root or self==map then return map end
end
function root:addVehicleToWorld(v)
    local map=resolve(self,v,true)
    if map and not map.vehicleMap[v] then apply(map,v,add) rebuild(map) end
end
function root:updateVehicle(v)
    local map=resolve(self,v,false)
    if map and map.vehicleMap[v] then apply(map,v,move) rebuild(map) end
end
function root:removeVehicleFromWorld(v)
    for _,map in pairs(maps) do
        if (self==root or self==map) and map.vehicleMap[v] then apply(map,v,remove) rebuild(map) end
    end
end
local function refreshVehicles(owner,map)
    if map.nativeWorker then return api.refreshNativeVehicles(owner,map) end
    local list=owner:getVehicles()
    local it=list:iterator()
    while it:hasNext() do
        local v=it:next()
        if api.soundPreviewVehicle(v,owner) and v:getScript() then
local state=map.vehicleState[v]
if not state then apply(map,v,add)
elseif state:check() then apply(map,v,move) end
map.vehicleState[v].registered=true
        end
    end
    for v,state in pairs(map.vehicleState) do
        if not api.soundPreviewVehicle(v,owner) or not v:getScript() or state.registered and not list:contains(v) then apply(map,v,remove) end
    end
    if map.rebuild then rebuild(map) end
end
function api.updatePathVehicles(selected)
    for owner,map in pairs(maps) do
        if not selected or selected==map then refreshVehicles(owner,map) end
    end
end
function api.clearPathVehicles(map)
    clearGraphs(map)
    for v in pairs(map.vehicleMap) do apply(map,v,remove) end
    for v,s in pairs(map.vehicleState) do s:release() map.vehicleState[v]=nil end
end
collisionGeometry.vehicle=vehicle
collisionGeometry.box,collisionGeometry.hits=box,hits
collisionGeometry.expand=ensureVehicles
collisionGeometry.node,collisionGeometry.edge,collisionGeometry.ring,collisionGeometry.obstacle=node,edge,ring,obstacle
end
-- A sweep reads the live squares of one private cell. The navigation map
-- identifies its owner, but queued square publications need not be current.
do
    local floor,ceil,min,max,abs=math.floor,math.ceil,math.min,math.max,math.abs
    local radius=float(0.3)
    local diagonal=float(math.sqrt(float(0.18)))
    PolygonalMap2.RADIUS_DIAGONAL=diagonal
    local LineClearCollideMain={}
    local function vectors()
        local a={}
        for i=1,4 do a[i]=Vector2.new() end
        return a
    end
    function LineClearCollideMain.new(class)
        return setmetatable({pts=ArrayList.new(),pointPool=PointPool.new(),lb=LiangBarsky.new(),
perp=Vector2.new(),polyVec=vectors(),vehicleVec=vectors(),sweepAabb=VehicleRect.new(),
vehicleAabb=VehicleRect.new(),hit=Vector2.new()},{__index=class or LineClearCollideMain,__metatable=false})
    end
    local function ownerOf(map,x,y,ignored)
        if map~=root then
for cell,active in pairs(maps) do
    if active==map and api.scratchCell(cell) then return cell end
end
return
        end
        if ignored then
for cell in pairs(maps) do
    if api.soundPreviewVehicle(ignored,cell) then return cell end
end
        end
        local camera=IsoCamera and IsoCamera.getCameraCharacter()
        if api.isPreviewActor(camera) and maps[camera:getCell()] then return camera:getCell() end
        local owner
        for cell in pairs(maps) do
if api.scratchCell(cell) and cell:getChunk(floor(x/8),floor(y/8)) then
    if owner then return end
    owner=cell
end
        end
        return owner
    end
    local function flags(ignoreDoors,close)
        if type(ignoreDoors)=='number' then return ignoreDoors end
        if ignoreDoors==nil then return 3 end
        return (ignoreDoors and 1 or 0)+(close and 2 or 0)
    end
    local function resolve(self,ignored)
        if api.isPreviewActor(ignored) then
if self==root then self=pathMap(ignored:getCell(),true) or self end
ignored=ignored:getVehicle()
        end
        if not self.lccMain then self.lccMain=LineClearCollideMain.new() end
        return self,self.lccMain,ignored
    end
    local function vehicles(owner,ignored,x,y,r,b,visit)
        local seen={}
        local function check(car)
if car~=ignored and not seen[car] and api.soundPreviewVehicle(car,owner) then
    seen[car]=true
    return visit(car)
end
        end
        for _,ch in ipairs(api.scopedChunks(owner,x,y,r,b)) do
local list=ch.vehicles
for i=0,list:size()-1 do if check(list:get(i)) then return true end end
        end
        -- A script can attach a car to the cell before the chunk takes custody.
        local it=owner:getVehicles():iterator()
        while it:hasNext() do
local car=it:next()
if car~=ignored and not seen[car] and api.soundPreviewVehicle(car,owner) then
    local a,c=car:getX(),car:getY()
    if a>=x and a<r and c>=y and c<b and owner:getChunk(floor(a/8),floor(c/8))
        and check(car) then return true end
end
        end
        return false
    end
    collisionGeometry.vehicles=vehicles
    local function walkable(owner,sq,x,y,z,point)
        if not sq or sq:isSolid() or sq:isSolidTrans() and not (sq:isAdjacentToWindow() or sq:isAdjacentToHoppable()) then return false end
        if point and sq:HasStairs() then return false end
        if sq:TreatAsSolidFloor() then return true end
        if not point and sq:getObjects():isEmpty() then
local below=owner:getGridSquare(x,y,z-1)
return below~=nil and below:getSlopedSurfaceHeight(0.5,0.5)>0.9
        end
        return false
    end
    local function wall(sq,west,ignore)
        return sq:has(west and f.collideW or f.collideN)
or not ignore and sq:hasBlockedDoor(west and facing.EAST_WEST or facing.NORTH_SOUTH)
    end
    local function clamp(x,a,b) return min(max(a,x),b) end
    local function near(dx,dy)
        return float(float(dx*dx)+float(dy*dy))<float(0.09)
    end
    local function stand(owner,x,y,z,ignored,options)
        if not owner or z< -32 or z>31 then return false end
        local ignore,close=intersects(options,1),intersects(options,2)
        for j=floor(float(y-radius)),ceil(float(y+radius))-1 do
for i=floor(float(x-radius)),ceil(float(x+radius))-1 do
    local target=x>=i and y>=j and x<i+1 and y<j+1
    local sq=owner:getGridSquare(i,j,z)
    local dx,dy=x-clamp(x,i,i+1),y-clamp(y,j,j+1)
    if not walkable(owner,sq,i,j,z,false) then
        if close and target or not close and near(dx,dy) then return false end
    elseif not close then
        local edge
        if sq:HasStairs() then edge=sq.isStairsEdgeBlocked
        elseif sq:hasSlopedSurface() then edge=sq.isSlopedSurfaceEdgeBlocked end
        if edge then
            if not target and (edge(sq,dir.N) and near(dx,y-j) or edge(sq,dir.S) and near(dx,y-j-1)
                or edge(sq,dir.W) and near(x-i,dy) or edge(sq,dir.E) and near(x-i-1,dy)) then return false end
        elseif wall(sq,true,ignore) and near(x-i,dy) or wall(sq,false,ignore) and near(dx,y-j) then
            return false
        end
    end
end
        end
        return not vehicles(owner,ignored,(math.modf((floor(x)-4)/8)-1)*8,(math.modf((floor(y)-4)/8)-1)*8,
(ceil((x+4)/8)+1)*8,(ceil((y+4)/8)+1)*8,function(car)
    if car.addedToWorld~=false and floor(car:getZ())==z then
        local poly=car:getPolyPlusRadius()
        return poly and poly:containsPoint(x,y)
    end
end)
    end
    function LineClearCollideMain:canStandAtOld(map,x,y,z,ignored,options)
        return stand(ownerOf(map,x,y,ignored),float(x),float(y),floor(z),ignored,options)
    end
    function LineClearCollideMain:canStandAtClipper(map,x,y,z,ignored,options)
        local owner=ownerOf(map,x,y,ignored)
        return owner~=nil and collisionGeometry.world(owner):canStandAt(x,y,z,ignored,options)
    end
    function LineClearCollideMain:isNotClearClipper(map,x,y,u,v,z,ignored,options)
        local owner=ownerOf(map,x,y,ignored)
        if not owner then return true end
        local sq=owner:getGridSquare(floor(x),floor(y),z)
        if sq and sq:HasStairs() then return not sq:isSameStaircase(floor(u),floor(v),z) end
        local world=collisionGeometry.world(owner)
        if not world:canStandAt(u,v,z,ignored,options) then return true end
        return world:isNotClear(x,y,u,v,z,false,ignored,intersects(options,1),intersects(options,2))
    end
    function root:canStandAt(x,y,z,ignored,doors,close)
        local map,sweep,car=resolve(self,ignored)
        return sweep:canStandAtOld(map,x,y,z,car,flags(doors,close))
    end
    -- Expand only the side crossed by the line, leaving the side that
    -- contains both endpoints flush. Stairs can omit one face explicitly.
    local function clip(self,x,y,u,v,a,b,width,height,west,north,east,south)
        local r,d=a+width,b+height
        local left=(west or x<a and u<a) and a or float(a-radius)
        local top=(north or y<b and v<b) and b or float(b-radius)
        local right=(east or x>=r and u>=r) and r or float(r+radius)
        local bottom=(south or y>=d and v>=d) and d or float(d+radius)
        return self.lb:lineRectIntersect(x,y,float(u-x),float(v-y),left,top,right,bottom)
    end
    function LineClearCollideMain:testCollisionHorizontal(x,y,u,v,a,b,skipN,skipS,z,render)
        return clip(self,x,y,u,v,a,b,1,0,false,skipN,false,skipS)
    end
    function LineClearCollideMain:testCollisionVertical(x,y,u,v,a,b,skipW,skipE,z,render)
        return clip(self,x,y,u,v,a,b,0,1,skipW,false,skipE,false)
    end
    local function testRamp(sweep,sq,x,y,u,v,a,b,z,snapshot)
        local function west() return sweep:testCollisionVertical(x,y,u,v,a,b,false,true,z,false) end
        local function east() return sweep:testCollisionVertical(x,y,u,v,a+1,b,true,false,z,false) end
        local function north() return sweep:testCollisionHorizontal(x,y,u,v,a,b,false,true,z,false) end
        local function south() return sweep:testCollisionHorizontal(x,y,u,v,a,b+1,true,false,z,false) end
        if not snapshot and sq:HasStairs() then
return sq:HasStairsNorth() and (west() or east() or sq:has(t.stairsTN) and north())
    or sq:HasStairsWest() and (north() or south() or sq:has(t.stairsTW) and west())
        end
        local d=sq:getSlopedSurfaceDirection()
        local function side(edge)
local neighbor=sq:getAdjacentSquare(edge)
return not neighbor or not sq:hasIdenticalSlopedSurface(neighbor)
        end
        local function top(edge,dx,dy)
if edge~=d then return false end
local neighbor=sq:getAdjacentSquare(edge)
return not neighbor or sq:getSlopedSurfaceHeightMax()~=neighbor:getSlopedSurfaceHeight(dx,dy)
        end
        if d==dir.N or d==dir.S then
return side(dir.W) and west() or side(dir.E) and east()
    or top(dir.N,0.5,1) and north() or top(dir.S,0.5,0) and south()
        elseif d==dir.W or d==dir.E then
return side(dir.N) and north() or side(dir.S) and south()
    or top(dir.W,1,0.5) and west() or top(dir.E,0,0.5) and east()
        end
        return false
    end
    local function cover(self,map,x,y,u,v,z,ordered)
        local dx,dy=float(v-y),float(x-u)
        local len=float(math.sqrt(float(float(dx*dx)+float(dy*dy))))
        if len~=0 then dx,dy=float(dx/len),float(dy/len) end
        self.perp:set(dx,dy)
        local list,pool=self.pts,self.pointPool
        for i=0,list:size()-1 do pool:release(list:get(i)) end
        list:clear()
        list:add(pool:alloc():init(floor(x),floor(y)))
        if floor(x)~=floor(u) or floor(y)~=floor(v) then list:add(pool:alloc():init(floor(u),floor(v))) end
        local px,py=float(dx*diagonal),float(dy*diagonal)
        map:supercover(x+px,y+py,u+px,v+py,z,pool,list)
        map:supercover(x-px,y-py,u-px,v-py,z,pool,list)
        if ordered then
local rows={}
for i=0,list:size()-1 do
    local p=list:get(i)
    rows[i+1]={p=p,index=i,distance=float(abs(x-p.x)+abs(y-p.y))}
end
table.sort(rows,function(a,b)
    if a.distance==b.distance then return a.index<b.index end
    return floor(float(a.distance-b.distance))<0
end)
list:clear()
for _,row in ipairs(rows) do list:add(row.p) end
        end
        return list
    end
    local function terrain(self,owner,map,x,y,u,v,z,options,point)
        local list=cover(self,map,x,y,u,v,z,point)
        local ignore,checkCost=intersects(options,1),intersects(options,4)
        for i=0,list:size()-1 do
local p=list:get(i)
local a,b=p.x,p.y
local sq=owner:getGridSquare(a,b,z)
if checkCost and sq and legacy.getCost(sq)>0 then return a+0.5,b+0.5 end
if not walkable(owner,sq,a,b,z,point) then
    if clip(self,x,y,u,v,a,b,1,1) then return a+0.5,b+0.5 end
elseif not point and (sq:HasStairs() or sq:hasSlopedSurface()) then
    if testRamp(self,sq,x,y,u,v,a,b,z) then return a+0.5,b+0.5 end
else
    if wall(sq,true,ignore) and self:testCollisionVertical(x,y,u,v,a,b,false,false,z,false) then
        return a+(x<u and -0.5 or 0.5),b+0.5
    end
    if wall(sq,false,ignore) and self:testCollisionHorizontal(x,y,u,v,a,b,false,false,z,false) then
        return a+0.5,b+(y<v and -0.5 or 0.5)
    end
end
        end
    end
    function LineClearCollideMain:polyVehicleIntersect(poly,render)
        local strip,car=self.polyVec,self.vehicleVec
        for i=1,4 do car[i]:set(poly['x'..i],poly['y'..i]) end
        for i=1,4 do
local a,b=strip[i],strip[i%4+1]
for j=1,4 do
    local c,d=car[j],car[j%4+1]
    if PZMath.lineSegmentsIntersect(a.x,a.y,b.x,b.y,c.x,c.y,d.x,d.y) then return true end
end
        end
        return false
    end
    local function stripBounds(self,x,y,u,v,z)
        local dx,dy=float(self.perp.x*0.15),float(self.perp.y*0.15)
        local strip=self.polyVec
        strip[1]:set(x+dx,y+dy)
        strip[2]:set(u+dx,v+dy)
        strip[3]:set(u-dx,v-dy)
        strip[4]:set(x-dx,y-dy)
        local a,b=floor(float(min(x,u)-abs(dx))),floor(float(min(y,v)-abs(dy)))
        local r,d=ceil(float(max(x,u)+abs(dx))),ceil(float(max(y,v)+abs(dy)))
        self.sweepAabb:init(a,b,r-a,d-b,z)
        return a,b,r,d
    end
    local function sweepCars(self,owner,x,y,u,v,z,ignored)
        local a,b,r,d=stripBounds(self,x,y,u,v,z)
        return vehicles(owner,ignored,(math.modf(a/8)-1)*8,(math.modf(b/8)-1)*8,(ceil(r/8)+1)*8,(ceil(d/8)+1)*8,function(car)
if car:getId()==-1 then return false end
local poly=car:getPoly()
return poly and poly:getAABB(self.vehicleAabb):intersects(self.sweepAabb)
    and self:polyVehicleIntersect(poly,false)
        end)
    end
    function LineClearCollideMain:isNotClearOld(map,x,y,u,v,z,ignored,options)
        x,y,u,v=float(x),float(y),float(u),float(v)
        local owner=ownerOf(map,x,y,ignored)
        if not stand(owner,u,v,z,ignored,options) then return true end
        if terrain(self,owner,map,x,y,u,v,z,options,false) then return true end
        return sweepCars(self,owner,x,y,u,v,z,ignored)
    end
    function LineClearCollideMain:isNotClear(...) return self:isNotClearOld(...) end
    function LineClearCollideMain:getCollidepoint(map,x,y,u,v,z,ignored,options)
        x,y,u,v=float(x),float(y),float(u),float(v)
        local owner=ownerOf(map,x,y,ignored)
        if not owner then self.hit:set(x,y) return self.hit end
        local a,b=terrain(self,owner,map,x,y,u,v,z,options,true)
        self.hit:set(a or u,b or v)
        return self.hit
    end
    function root:lineClearCollide(x,y,u,v,z,ignored,doors,close)
        local map,sweep,car=resolve(self,ignored)
        return sweep:isNotClear(map,x,y,u,v,z,car,flags(doors,close))
    end
    function root:getCollidepoint(x,y,u,v,z,ignored,options)
        local map,sweep,car=resolve(self,ignored)
        return sweep:getCollidepoint(map,x,y,u,v,z,car,options)
    end
-- Route smoothing works on immutable square flags and the captured
    -- vehicle footprints. All levels here use the search layer's raw Z.
    local route={}
    function route.new() return LineClearCollideMain.new(route) end
    collisionGeometry.newRoute=route.new
    function route:clamp(value,lo,hi) return clamp(value,lo,hi) end
    route.testCollisionHorizontal=LineClearCollideMain.testCollisionHorizontal
    route.testCollisionVertical=LineClearCollideMain.testCollisionVertical
    route.isLeft=collisionGeometry.ring.isLeft
    function route:isPointInPolygon_WindingNumber(x,y,p)
        for i=1,4 do self.polyVec[i]:set(p['x'..i],p['y'..i]) end
        local count=0
        for i=1,4 do
local a,b=self.polyVec[i],self.polyVec[i%4+1]
if a.y<=y then
    if b.y>y and self:isLeft(a.x,a.y,b.x,b.y,x,y)>0 then count=count+1 end
elseif b.y<=y and self:isLeft(a.x,a.y,b.x,b.y,x,y)<0 then count=count-1 end
        end
        return count~=0
    end
    function route:canStandAt(map,x,y,u,v,z,ignored)
        local a,b,h=floor(u),floor(v),floor(z)
        if (floor(x)~=a or floor(y)~=b) and map:isBlockedInAllDirections(a,b,h) then return false end
        local target=map:getSquare(a,b,h)
        if not target or target:isReallySolid() or not target:has(512) then return false end
        for i=0,map.vehicles:size()-1 do
local car=map.vehicles:get(i)
local p=car.polyPlusRadius
if car~=ignored and floor(p.z)==h and p:containsPoint(u,v) then return false end
        end
        return true
    end
    -- Line2D includes a shared endpoint or overlapping collinear interval.
    local function orientation(a,b,c)
        local x,y=b.x-a.x,b.y-a.y
        local u,v=c.x-a.x,c.y-a.y
        local cross=u*y-v*x
        if cross==0 then
cross=u*x+v*y
if cross>0 then cross=max(0,(u-x)*x+(v-y)*y) end
        end
        return cross<0 and -1 or cross>0 and 1 or 0
    end
    function route:polyVehicleIntersect(p)
        local strip,car=self.polyVec,self.vehicleVec
        for i=1,4 do car[i]:set(p['x'..i],p['y'..i]) end
        for i=1,4 do
local a,b=strip[i],strip[i%4+1]
for j=1,4 do
    local c,d=car[j],car[j%4+1]
    if orientation(a,b,c)*orientation(a,b,d)<=0 and orientation(c,d,a)*orientation(c,d,b)<=0 then
        return true
    end
end
        end
        return false
    end
    function route:isNotClearCost(map,x,y,u,v,z)
        local points=cover(self,map,x,y,u,v,z,false)
        for i=0,points:size()-1 do
local p=points:get(i)
local sq=map:getSquare(p.x,p.y,z)
if sq and sq.cost>0 then return true end
        end
        return false
    end
    function route:isNotClearOld(map,x,y,u,v,z,options)
        if not self:canStandAt(map,x,y,u,v,z,nil) then return true end
        local points=cover(self,map,x,y,u,v,z,false)
        local check=intersects(options,4)
        for i=0,points:size()-1 do
local p=points:get(i)
local a,b=p.x,p.y
local sq=map:getSquare(a,b,z)
if check and sq and sq.cost>0 then return true end
if not sq or sq:isReallySolid() or not sq:has(512) then
    if clip(self,x,y,u,v,a,b,1,1) then return true end
elseif sq:has(504) then
    if sq:has(448) and (self:testCollisionVertical(x,y,u,v,a,b,false,true)
        or self:testCollisionVertical(x,y,u,v,a+1,b,true,false)
        or sq:has(64) and self:testCollisionHorizontal(x,y,u,v,a,b,false,true)) then return true end
    -- The snapshot path uses the next column for this west stair face.
    if sq:has(56) and (self:testCollisionHorizontal(x,y,u,v,a,b,false,true)
        or self:testCollisionHorizontal(x,y,u,v,a+1,b,true,false)
        or sq:has(8) and self:testCollisionVertical(x,y,u,v,a,b,false,true)) then return true end
elseif sq:hasSlopedSurface() then
    if testRamp(self,sq,x,y,u,v,a,b,z,true) then return true end
elseif sq:isCollideW() and self:testCollisionVertical(x,y,u,v,a,b,false,false)
    or sq:isCollideN() and self:testCollisionHorizontal(x,y,u,v,a,b,false,false) then return true end
        end
        stripBounds(self,x,y,u,v,z)
        for i=0,map.vehicles:size()-1 do
local poly=map.vehicles:get(i).poly
if poly:getAABB(self.vehicleAabb):intersects(self.sweepAabb) and self:polyVehicleIntersect(poly) then return true end
        end
        return false
    end
function route:canStandAtClipper(map,x,y,u,v,z,ignored,options)
        local a,b,h=floor(u),floor(v),floor(z)
        if (floor(x)~=a or floor(y)~=b) and map:isBlockedInAllDirections(a,b,h) then return false end
        local part=map:getChunkFromSquarePos(a,b)
        if not part then return false end
        local shapes=part.collision:init(part,h).obstacles
        for i=0,shapes:size()-1 do
local obj=shapes:get(i)
if (not ignored or obj.vehicle~=ignored) and obj.bounds:containsPoint(u,v)
    and obj:isPointInside(u,v,options) then return false end
        end
        return true
    end
    function route:isNotClearClipper(map,x,y,u,v,z,options)
        local sq=map:getSquare(floor(x),floor(y),z)
        if sq and sq:has(504) or not self:canStandAtClipper(map,x,y,u,v,z,nil,options) then return true end
        local points=ArrayList.new()
        map:supercover(x/8,y/8,u/8,v/8,z,self.pointPool,points)
        local hit=false
        for i=0,points:size()-1 do
local p=points:get(i)
local part=not hit and map:getChunkFromChunkPos(p.x,p.y)
if part then
    local shapes=part.collision:init(part,z).obstacles
    for j=0,shapes:size()-1 do
        if shapes:get(j):lineSegmentIntersects(x,y,u,v) then hit=true break end
    end
end
self.pointPool:release(p)
        end
        return hit or intersects(options,4) and self:isNotClearCost(map,x,y,u,v,z)
    end
    function route:isNotClear(...) return self:isNotClearOld(...) end
    function root:addPathSegmentNodes(src,dest)
        for i=0,src:size()-1 do
local n=src:getNode(i)
if dest:size()<2 or not n:isApproximatelyEqual(dest:getLastNode()) then dest.nodes:add(n) end
        end
    end
    function root:smoothPath(path)
        if self==root then
if path:size()<3 then return end
local start=path:getNode(0)
local owner=ownerOf(self,start.x,start.y)
if not owner then return end
self=maps[owner]
        end
        if not self.lcc then self.lcc=route.new() end
        local i=0
        while i<path:size()-2 do
local a,b,c=path:getNode(i),path:getNode(i+1),path:getNode(i+2)
local z=floor(a.z)
if z==floor(b.z) and z==floor(c.z) and not self.lcc:isNotClear(self,a.x,a.y,c.x,c.y,z,20) then
    path.nodes:remove(i+1)
    path.nodePool[#path.nodePool+1]=b
else i=i+1 end
        end
    end
    function root:fixPathZ(path)
        for i=0,path:size()-1 do
local n=path:getNode(i)
n.z=float(n.z-32)
        end
    end
    function api.finishPath(actor,path)
        local map=pathMap(actor:getCell(),true)
        if not map then return end
        if DebugOptions.instance.pathfindSmoothPlayerPath:getValue() and api.isPreviewPlayer(actor) and not actor:isNpc() then
local complete=true
for i=0,path:size()-1 do
    local p=path:getNode(i)
    if not map:getSquare(floor(p.x),floor(p.y),floor(p.z)) then complete=false break end
end
if complete then map:smoothPath(path) end
        end
        map:fixPathZ(path)
    end
end
-- Collision uses the same rectangle and winding predicates as path visibility.
-- Its visible lists store adjacent nodes directly, with separate lifetimes.
do
    local g=collisionGeometry
    local node,edge,shape,cut={},{},{},{}
    g.CCNode,g.CCEdge,g.CCObstacle,g.CCIntersection=node,edge,shape,cut
    pooled(node,function(n) n.edges,n.visible=ArrayList.new(),ArrayList.new() end,function(n)
        n.edges:clear()
        n.visible:clear()
    end)
    for _,name in ipairs({'init','setXY','sharesEdge','sharesShape','getObstacles','onSameShapeButDoesNotShareAnEdge'}) do
        node[name]=g.node[name]
    end
    function node:getNormalAndEdgeVectors(normal,along)
        local a,b
        for i=0,self.edges:size()-1 do
local e=self.edges:get(i)
if e.node1.visible:contains(e.node2) then
    if not a then a=e elseif not a:hasNode(e.node1) or not a:hasNode(e.node2) then b=e end
end
        end
        if not a or not b then return false end
        normal:set(a.normal.x+b.normal.x,a.normal.y+b.normal.y)
        normal:normalize()
        local other=self==a.node1 and a.node2 or a.node1
        along:set(other.x-self.x,other.y-self.y)
        along:normalize()
        return true
    end
    pooled(edge,function(e) e.intersections,e.normal=ArrayList.new(),Vector2.new() end,function(e)
        e.intersections:clear()
        e.node1,e.node2,e.obstacle,e.edgeRing=nil,nil,nil,nil
    end)
    edge.init,edge.hasNode=g.edge.init,g.edge.hasNode
    function edge:split(point)
        local other=self.node2
        local list=self.obstacle.edges
        local e=edge.alloc():init(point,other,self.obstacle)
        list:add(list:indexOf(self)+1,e)
        other.edges:remove(self)
        self.node2=point
        point.edges:add(self)
        return e
    end
    local function project(e,x,y,snap)
        local a,b=e.node1,e.node2
        local dx,dy=float(b.x-a.x),float(b.y-a.y)
        local len=dx*dx+dy*dy
        local p=len==0 and 0 or float(float(float(x-a.x)*dx)+float(float(y-a.y)*dy))/len
        if p<=snap then return a.x,a.y,a end
        if p>=1-snap then return b.x,b.y,b end
        return a.x+p*dx,a.y+p*dy
    end
    g.project=project
    function edge:closestPoint(x,y,out)
        local a,b,n=project(self,x,y,0.001)
        out:set(a,b)
        return n
    end
    function edge:isPointOn(x,y)
        local a,b=project(self,x,y,0)
        return (x-a)^2+(y-b)^2<1e-6
    end
    pooled(shape,function(s)
        s.edges=ArrayList.new()
        s.outer=s.edges
    end,function(s)
        for i=0,s.edges:size()-1 do s.edges:get(i):release() end
        s.edges:clear()
        if s.bounds then s.bounds:release() s.bounds=nil end
    end)
    function shape:init() self.edges:clear() return self end
    function shape:size() return self.edges:size() end
    function shape:get(i) return self.edges:get(i) end
    for _,name in ipairs({'hasNode','hasAdjacentNodes','isPointInPolygon_CrossingNumber','isLeft','isPointInPolygon_WindingNumber'}) do
        shape[name]=g.ring[name]
    end
    shape.calcBounds,shape.isNodeInsideOf=g.obstacle.calcBounds,g.obstacle.isNodeInsideOf
    function shape:isPointInside(x,y,options)
        return self:isPointInPolygon_WindingNumber(x,y,options or 0)==g.hits.Inside
    end
    function shape:getClosestPointOnEdge(x,y,out)
        local best,found,px,py=math.huge,nil,3.4028234663852886e38,3.4028234663852886e38
        for i=0,self.edges:size()-1 do
local e=self.edges:get(i)
if e.node1.visible:contains(e.node2) then
    local n=e:closestPoint(x,y,out)
    local d=(out.x-x)^2+(out.y-y)^2
    if d<best then best,found,px,py=d,n,out.x,out.y end
end
        end
        out:set(px,py)
        return found
    end
    pooled(cut,nil,function(c) c.edge1,c.edge2,c.nodeSplit=nil,nil,nil end)
    function cut:init(a,b,s,t,x,y)
        self.edge1,self.edge2,self.dist1,self.dist2=a,b,float(s),float(t)
        self.nodeSplit=y and node.alloc():init(x,y,a.node1.z) or x
        return self
    end
    function cut:split(e)
        local n=self.nodeSplit
        if e:hasNode(n) or e.node1.x==n.x and e.node1.y==n.y or e.node2.x==n.x and e.node2.y==n.y then return end
        return e:split(n)
    end
end
-- Each corner advances to one of two exits. A straight continuation
-- extends the last point and a turn appends a node. The table is shared
-- between route contours and the small working grid for character motion.
do
    local radius=float(0.3)
    local steps={
        NW_N={'nwN',radius,-radius,'NW_E',0,0,false,'N_N',0,0,true},
        NW_S={'nwS',-radius,radius,'NW_W',0,0,false,'N_S',-1,0,true},
        NW_W={'nwW',-radius,-radius,'NW_N',0,0,false,'W_W',0,-1,true},
        NW_E={'nwE',radius,radius,'NW_S',0,0,false,'W_E',0,0,true},
        W_E={'wE',radius,1-radius,'NW_E',0,1,true,'N_N',0,1,false},
        W_W={'wW',-radius,radius,'NW_W',0,0,true,'N_S',-1,0,false},
        N_N={'nN',1-radius,-radius,'NW_N',1,0,true,'W_W',1,-1,false},
        N_S={'nS',radius,radius,'NW_S',0,0,true,'W_E',0,0,false},
    }
    local function outlines(node)
        local c={}
        pooled(c,nil,function(v) v.nodes=nil end)
        function c:init(x,y,z)
self.x,self.y,self.z=x,y,z
self.nw,self.nwN,self.nwS,self.nwW,self.nwE=false,false,false,false,false
self.wW,self.wE,self.wCutoff=false,false,false
self.nN,self.nS,self.nCutoff=false,false,false
self.nodes=nil
return self
        end
        function c.get(x,y,z,grid)
if x<0 or y<0 or x>=grid.width or y>=grid.height then return end
local row=grid[x]
if not row then row={} grid[x]=row end
local v=row[y]
if not v then v=c.alloc():init(x,y,z) row[y]=v end
return v
        end
        local function corner(p,hide)
if not p.nw then p.nw,p.nwN,p.nwS,p.nwW,p.nwE=true,true,true,true,true end
p[hide]=false
        end
        function c.setWest(x,y,z,grid)
local a,b=c.get(x,y,z,grid),c.get(x,y+1,z,grid)
if a then
    corner(a,'nwS')
    a.wW,a.wE,a.wCutoff=true,true,b==nil
end
if b then corner(b,'nwN') end
        end
        function c.setNorth(x,y,z,grid)
local a,b=c.get(x,y,z,grid),c.get(x+1,y,z,grid)
if a then
    corner(a,'nwE')
    a.nN,a.nS,a.nCutoff=true,true,b==nil
end
if b then corner(b,'nwW') end
        end
        function c.setSolid(x,y,z,grid)
c.setWest(x,y,z,grid)
c.setNorth(x,y,z,grid)
c.setWest(x+1,y,z,grid)
c.setNorth(x,y+1,z,grid)
        end
        local function tracePart(p,grid,extend,step)
local nodes=p.nodes
while p do
    local x,y,z=p.x,p.y,p.z
    p.nodes=nodes
    local s=steps[step]
    local u,v=x+s[2],y+s[3]
    local tip=extend or node.alloc():init(u,v,z)
    if extend then tip:setXY(u,v) else nodes:add(tip) end
    p[s[1]]=false
    if step=='W_E' and p.wCutoff then
        tip:setXY(x+radius,y+1+radius)
        nodes:add(node.alloc():init(x-radius,y+1+radius,z))
        extend=node.alloc():init(x-radius,y+1-radius,z)
        nodes:add(extend)
        step='W_W'
    elseif step=='N_N' and p.nCutoff then
        tip:setXY(x+1+radius,y-radius)
        nodes:add(node.alloc():init(x+1+radius,y+radius,z))
        extend=node.alloc():init(x+1-radius,y+radius,z)
        nodes:add(extend)
        step='N_S'
    else
        local nextPoint=c.get(x+s[5],y+s[6],z,grid)
        if nextPoint and nextPoint[steps[s[4]][1]] then
            p,step,extend=nextPoint,s[4],s[7] and tip
        else
            nextPoint=c.get(x+s[9],y+s[10],z,grid)
            if not nextPoint or not nextPoint[steps[s[8]][1]] then return end
            p,step,extend=nextPoint,s[8],s[11] and tip
        end
    end
end
        end
        for step in pairs(steps) do
c['trace_'..step]=function(self,grid,extend) tracePart(self,grid,extend,step) end
        end
        function c:trace(grid,nodes)
nodes:clear()
self.nodes=nodes
local start=node.alloc():init(self.x-radius,self.y-radius,self.z)
nodes:add(start)
self:trace_NW_N(grid,nil)
local last=nodes:get(nodes:size()-1)
if nodes:size()~=2 and last.x==start.x and last.y==start.y then
    last:release()
    nodes:set(nodes:size()-1,start)
else
    for i=0,nodes:size()-1 do nodes:get(i):release() end
    nodes:clear()
end
        end
        return c
    end
    collisionGeometry.CCObjectOutline=outlines(collisionGeometry.CCNode)
    PolygonalMap2.ObjectOutline=outlines(collisionGeometry.node)
end
do
    local g=collisionGeometry
    local floor,ceil,min,max=math.floor,math.ceil,math.min,math.max
    local node,edge,shape,cut,outline=g.CCNode,g.CCEdge,g.CCObstacle,g.CCIntersection,g.CCObjectOutline
    local resolver,compare={},{}
    function compare.new() return setmetatable({},{__index=compare}) end
    function compare:compare(a,b)
        local d=self.edge==a.edge1 and a.dist1 or a.dist2
        local e=self.edge==b.edge1 and b.dist1 or b.dist2
        return d<e and -1 or d>e and 1 or 0
    end
    function resolver.new()
        return setmetatable({obstacles=ArrayList.new(),nodes=ArrayList.new(),intersections=ArrayList.new(),
moveBounds=g.box.new(),vehicleBounds=g.box.new(),move=Vector2.new(),closest=Vector2.new(),
nodeNormal=Vector2.new(),edgeVec=Vector2.new(),vehicles=ArrayList.new(),oo={width=5,height=5},
obstacleTraceNodes=ArrayList.new(),comparator=compare.new()},{__index=resolver,__metatable=false})
    end
    function resolver:cleanupLastCall()
        for _,list in ipairs({self.nodes,self.obstacles,self.intersections}) do
for i=0,list:size()-1 do list:get(i):release() end
list:clear()
        end
        self.comparator.edge=nil
    end
    function resolver:getVehiclesInRect(owner,x,y,u,v,z)
        self.vehicles:clear()
        g.vehicles(owner,nil,floor(x/8)*8,floor(y/8)*8,ceil(u/8)*8,ceil(v/8)*8,function(car)
if car:getScript() and floor(car:getZ())==z then self.vehicles:add(car) end
        end)
    end
    local function register(self,list)
        local obj=shape.alloc():init()
        for i=1,#list do
obj.edges:add(edge.alloc():init(list[i],list[i%#list+1],obj))
self.nodes:add(list[i])
        end
        obj:calcBounds()
        self.obstacles:add(obj)
    end
    local function mark(grid,sq,x,y,z)
        if sq:isSolid() or sq:isSolidTrans() and not sq:isAdjacentToWindow() and not sq:isAdjacentToHoppable()
or sq:has(t.stairsMN) or sq:has(t.stairsTN) or sq:has(t.stairsMW) or sq:has(t.stairsTW) then
outline.setSolid(x,y,z,grid)
        end
        if (sq:has(f.collideW) or sq:has(f.windowW) or sq:has(f.WindowW)) and not sq:has(f.doorW)
or sq:hasBlockedDoor(facing.EAST_WEST) or sq:has(t.stairsBN) then outline.setWest(x,y,z,grid) end
        if (sq:has(f.collideN) or sq:has(f.windowN) or sq:has(f.WindowN)) and not sq:has(f.doorN)
or sq:hasBlockedDoor(facing.NORTH_SOUTH) or sq:has(t.stairsBW) then outline.setNorth(x,y,z,grid) end
        if sq:has(t.stairsBN) and x~=3 then
if sq:getAdjacentSquare(dir.E) then outline.setWest(x+1,y,z,grid) end
        elseif sq:has(t.stairsBW) and y~=3 and sq:getAdjacentSquare(dir.S) then
outline.setNorth(x,y+1,z,grid)
        end
    end
    function resolver:getObstaclesInRect(owner,x,y,u,v,tx,ty,z)
        self.moveBounds:init(x-1,y-1,u-x+2,v-y+2)
        self:getVehiclesInRect(owner,x-5,y-5,u+10,v+10,z)
        for i=0,self.vehicles:size()-1 do
local p=self.vehicles:get(i):getPolyPlusRadius()
local l,h=min(p.x1,p.x2,p.x3,p.x4),min(p.y1,p.y2,p.y3,p.y4)
local r,b=max(p.x1,p.x2,p.x3,p.x4),max(p.y1,p.y2,p.y3,p.y4)
if self.moveBounds:intersects(self.vehicleBounds:init(l,h,r-l,b-h)) then
    local list={}
    for j=1,4 do list[j]=node.alloc():init(p['x'..j],p['y'..j],floor(p.z)) end
    register(self,list)
end
        end
        -- The square controller already handles ordinary tile movement.
        -- Trace additional walls only where they overlap a vehicle sweep.
        if self.obstacles:isEmpty() then return end
        local grid,nodes=self.oo,self.obstacleTraceNodes
        local left,top=tx-2,ty-2
        for j=0,4 do for i=0,4 do outline.get(i,j,z,grid):init(i,j,z) end end
        for j=0,3 do for i=0,3 do
local sq=owner:getGridSquare(left+i,top+j,z)
if sq then mark(grid,sq,i,j,z) end
        end end
        for j=0,4 do for i=0,4 do
local p=grid[i][j]
if p.nw and p.nwW and p.nwN then
    p:trace(grid,nodes)
    if not nodes:isEmpty() then
        local list={}
        for k=nodes:size()-1,1,-1 do
            local n=nodes:get(k)
            list[#list+1]=n:setXY(left+n.x,top+n.y)
        end
        register(self,list)
    end
end
        end end
    end
    function resolver:collinear(x,y,u,v,a,b)
        local value=g.ring.isLeft(self,x,y,u,v,a,b)
        return value>=float(-0.05) and value<float(0.05)
    end
    function resolver:within(x,y,z) return x<=y and y<=z or z<=y and y<=x end
    function resolver:is_on(x,y,u,v,a,b)
        if not self:collinear(x,y,u,v,a,b) then return false end
        if x~=u then return self:within(x,a,u) end
        return self:within(y,b,v)
    end
    local function cross(x,y,u,v,e,tolerance)
        local a,b=e.node1,e.node2
        local dx,dy=float(u-x),float(v-y)
        local ex,ey=float(b.x-a.x),float(b.y-a.y)
        local den=float(float(ey*dx)-float(ex*dy))
        if den==0 or math.abs(den)<tolerance then return end
        local px,py=float(x-a.x),float(y-a.y)
        local along=float(float(ex*py)-float(ey*px))/den
        local side=float(float(dx*py)-float(dy*px))/den
        if along>=0 and along<=1 and side>=0 and side<=1 then
return along,side,float(x+along*dx),float(y+along*dy)
        end
    end
    local function endpoint(e,d)
        if d<float(0.01) then return e.node1 end
        if d>float(0.99) then return e.node2 end
    end
    function resolver:getIntersection(a,b)
        local s,t,x,y=cross(a.node1.x,a.node1.y,a.node2.x,a.node2.y,b,0.01)
        if not s then return end
        local p,q=endpoint(a,s),endpoint(b,t)
        if p and q then
local first,last=cut.alloc():init(a,b,s,t,p),cut.alloc():init(a,b,s,t,q)
a.intersections:add(first)
b.intersections:add(last)
self.intersections:add(first)
self.intersections:add(last)
return
        end
        if p or q then return cut.alloc():init(a,b,s,t,p or q) end
        return cut.alloc():init(a,b,s,t,x,y)
    end
    function resolver:checkEdgeIntersection()
        local list=self.obstacles
        for i=0,list:size()-1 do
local a=list:get(i)
for j=i+1,list:size()-1 do
    local b=list:get(j)
    if a.bounds:intersects(b.bounds) then
        for l=0,a.edges:size()-1 do for m=0,b.edges:size()-1 do
            local p,q=a.edges:get(l),b.edges:get(m)
            local hit=self:getIntersection(p,q)
            if hit then
                p.intersections:add(hit)
                q.intersections:add(hit)
                if not p:hasNode(hit.nodeSplit) and not q:hasNode(hit.nodeSplit) then
                    self.nodes:add(hit.nodeSplit)
                end
                self.intersections:add(hit)
            end
        end end
    end
end
        end
        for i=0,list:size()-1 do
local edges=list:get(i).edges
for j=edges:size()-1,0,-1 do
    local e=edges:get(j)
    if not e.intersections:isEmpty() then
        local ordered={}
        self.comparator.edge=e
        for k=0,e.intersections:size()-1 do ordered[k+1]={e.intersections:get(k),k} end
        table.sort(ordered,function(a,b)
            local c=self.comparator:compare(a[1],b[1])
            return c<0 or c==0 and a[2]<b[2]
        end)
        for k=#ordered,1,-1 do ordered[k][1]:split(e) end
    end
end
        end
    end
    function resolver:checkNodesInObstacles()
        local first={}
        for i=0,self.intersections:size()-1 do
local hit=self.intersections:get(i)
if not first[hit.nodeSplit] then first[hit.nodeSplit]=hit end
        end
        for i=0,self.nodes:size()-1 do
local n=self.nodes:get(i)
local hit=first[n]
for j=0,self.obstacles:size()-1 do
    local obj=self.obstacles:get(j)
    if not (hit and (hit.edge1.obstacle==obj or hit.edge2.obstacle==obj)) and obj:isNodeInsideOf(n) then
        n.ignore=true
        break
    end
end
        end
    end
    function resolver:isVisible(a,b)
        if a:sharesEdge(b) then return not a:onSameShapeButDoesNotShareAnEdge(b) end
        return not a:sharesShape(b)
    end
    function resolver:calculateNodeVisibility()
        for i=0,self.obstacles:size()-1 do
local edges=self.obstacles:get(i).edges
for j=0,edges:size()-1 do
    local e=edges:get(j)
    local a,b=e.node1,e.node2
    if not a.ignore and not b.ignore and self:isVisible(a,b) then
        a.visible:add(b)
        b.visible:add(a)
    end
end
        end
    end
    local function nearest(self,owner,x,y,z,l,h,r,b)
        self:cleanupLastCall()
        self:getObstaclesInRect(owner,l,h,r,b,floor(x),floor(y),floor(z))
        self:checkEdgeIntersection()
        self:checkNodesInObstacles()
        self:calculateNodeVisibility()
        local edge,point,best=nil,nil,math.huge
        for i=0,self.obstacles:size()-1 do
local obj=self.obstacles:get(i)
if obj:isPointInside(x,y,0) then
    for j=0,obj.edges:size()-1 do
        local e=obj.edges:get(j)
        if e.node1.visible:contains(e.node2) then
            local n=e:closestPoint(x,y,self.closest)
            local d=IsoUtils.DistanceToSquared(x,y,self.closest.x,self.closest.y)
            if d<best then best,edge,point=d,e,n end
        end
    end
end
        end
        return edge,point,best
    end
    local function outward(self,n)
        if n and n:getNormalAndEdgeVectors(self.nodeNormal,self.edgeVec) then
return float(self.nodeNormal:dot(self.move)+float(0.05))>=self.nodeNormal:dot(self.edgeVec)
        end
    end
    local function firstCrossing(self,x,y,u,v)
        local best,chosen,point=math.huge
        for i=0,self.obstacles:size()-1 do
local edges=self.obstacles:get(i).edges
for j=0,edges:size()-1 do
    local e=edges:get(j)
    if e.node1.visible:contains(e.node2) and e.normal:dot(self.move)<0 then
        local s,t,px,py=cross(x,y,u,v,e,0)
        if s then
            local n=t<0.01 and e.node1 or t>0.99 and e.node2 or nil
            local leaving=outward(self,n)
            if leaving==false then chosen,point=e,n break end
            if not leaving then
                local dist=IsoUtils.DistanceToSquared(x,y,px,py)
                if dist<best then best,chosen=dist,e end
            end
        end
    end
end
        end
        return chosen,point
    end
    local function same(a,b) return a.x==b.x and a.y==b.y end
    local function followCorner(self,chosen,n)
        local second
        for i=0,n.edges:size()-1 do
local e=n.edges:get(i)
if e~=chosen and e.node1.visible:contains(e.node2)
    and not (same(chosen.node1,e.node1) and same(chosen.node2,e.node2))
    and not (same(chosen.node2,e.node1) and same(chosen.node1,e.node2))
    and not (chosen:hasNode(e.node1) and chosen:hasNode(e.node2)) then second=e end
        end
        if second then
local other=n==second.node1 and second.node2 or second.node1
self.edgeVec:set(other.x-n.x,other.y-n.y)
self.edgeVec:normalize()
if self.move:dot(self.edgeVec)>=0 then return second end
        end
        return chosen
    end
    local function moveTo(self,owner,x,y,z,u,v,out)
        out:set(u,v)
        if x==u and y==v then return out end
        self.move:set(u-x,v-y)
        self.move:normalize()
        local chosen,n=nearest(self,owner,x,y,z,min(x,u),min(y,v),max(x,u),max(y,v))
        if chosen and chosen.normal:dot(self.move)>=float(0.01) or outward(self,n) then chosen=nil end
        if not chosen then chosen,n=firstCrossing(self,x,y,u,v) end
        if chosen then
if n then chosen=followCorner(self,chosen,n) end
chosen:closestPoint(u,v,self.closest)
out:set(self.closest.x,self.closest.y)
        end
        return out
    end
    local function separate(self,owner,x,y,z,radius,out)
        out:set(x,y)
        if radius<=0 then return false end
        local chosen,n,best=nearest(self,owner,x,y,z,x-radius,y-radius,x+radius,y+radius)
        if not chosen or outward(self,n) or best>radius then return false end
        local point=self.closest
        chosen:closestPoint(x,y,point)
        local normal=chosen.normal
        if n then
normal=self.nodeNormal
n:getNormalAndEdgeVectors(normal,self.edgeVec)
        end
        if (point.x-x)*normal.x+(point.y-y)*normal.y<0 then return false end
        out:set(point.x+normal.x*radius,point.y+normal.y*radius)
        return true
    end
    g.outward,g.cross,g.followCorner=outward,cross,followCorner
    function resolver:resolveCollision(actor,u,v,out)
        local sq=actor:getCurrentSquare()
        local x,y,z=actor:getX(),actor:getY(),actor:getZ()
        if not out then
if sq and sq:HasStairs() then v:set(x,y) return false end
return separate(self,actor:getCell(),x,y,z,float(u),v)
        end
        if sq and sq:HasStairs() then out:set(u,v) return out end
        return moveTo(self,actor:getCell(),x,y,z,float(u),float(v),out)
    end
    function root:resolveCollision(actor,u,v,out)
        assert(api.isPreviewActor(actor),'private collision actor required')
        local map=pathMap(actor:getCell(),true)
        assert(map and (self==root or self==map),'foreign collision cell')
        if not map.collideWithObstacles then map.collideWithObstacles=resolver.new() end
        return map.collideWithObstacles:resolveCollision(actor,u,v,out)
    end
end
-- The polygon resolver clips static and vehicle geometry once per level.
-- Its separate vehicle rings permit a caller to exclude a single vehicle.
do
    local g=collisionGeometry
    local node,edge,ring,obj,point={},{},{},{},{}
    local floor,ceil,min,max=math.floor,math.ceil,math.min,math.max
    local function releaseAll(list)
        for i=0,list:size()-1 do list:get(i):release() end
        list:clear()
    end
    node.releaseAll,edge.releaseAll,ring.releaseAll,obj.releaseAll=releaseAll,releaseAll,releaseAll,releaseAll
    pooled(node,function(n) n.edges,n.visible=ArrayList.new(),ArrayList.new() end,function(n)
        n.edges:clear()
        n.visible:clear()
    end)
    node.init,node.setXY,node.getNormalAndEdgeVectors=g.CCNode.init,g.CCNode.setXY,g.CCNode.getNormalAndEdgeVectors
    pooled(edge,function(e) e.normal,e.intersections=Vector2.new(),ArrayList.new() end,function(e)
        e.node1,e.node2,e.obstacle=nil,nil,nil
    end)
    function edge:init(a,b,shape)
        -- Every edge surviving the union is visible in this contour.
        a.visible:add(b)
        b.visible:add(a)
        return g.CCEdge.init(self,a,b,shape)
    end
    edge.hasNode,edge.isPointOn=g.CCEdge.hasNode,g.CCEdge.isPointOn
    function edge:getClosestPointOnEdge(x,y,out)
        local a,b,n=g.project(self,x,y,0.001)
        local dist=(x-a)^2+(y-b)^2
        if dist<out.distSq then
out.distSq,out.edge,out.node=dist,self,n
out.point:set(a,b)
        end
    end
    function point.new() return {point=Vector2f.new(),distSq=math.huge} end
    pooled(ring,function(r) r.items=ArrayList.new() end,function(r) edge.releaseAll(r.items) end)
    for _,name in ipairs({'size','get','add','clear','isLeft','isPointInPolygon_WindingNumber','getClosestPointOnEdge'}) do
        ring[name]=g.ring[name]
    end
    local function direction(x,y,u,v)
        local move=Vector2.new(u-x,v-y)
        move:normalize()
        return move
    end
    function ring:lineSegmentIntersects(x,y,u,v,render,outer)
        local move=direction(x,y,u,v)
        for i=0,self:size()-1 do
local e=self:get(i)
if not e:isPointOn(x,y) and not e:isPointOn(u,v) and e.normal:dot(move)<float(0.01)
    and g.cross(x,y,u,v,e,0) then return true end
        end
        return self:isPointInPolygon_WindingNumber(float((x+u)/2),float((y+v)/2),0)~=g.hits.Outside
    end
    function ring:lineSegmentIntersect(x,y,u,v,out,render)
        local movement={move=direction(x,y,u,v),nodeNormal=Vector2.new(),edgeVec=Vector2.new()}
        for i=0,self:size()-1 do
local e=self:get(i)
if e.normal:dot(movement.move)<0 then
    local a,b,px,py=g.cross(x,y,u,v,e,0)
    if a then
        local n=b<0.01 and e.node1 or b>0.99 and e.node2 or nil
        local d=n and IsoUtils.DistanceToSquared(x,y,n.x,n.y)
        local accepted=true
        if d then
            if d>=out.distSq then accepted=false
            else
                local leaving=g.outward(movement,n)
                if leaving~=nil then
                    accepted=false
                    if not leaving then out.edge,out.node,out.distSq=e,n,d end
                end
            end
        end
        if accepted then
            d=IsoUtils.DistanceToSquared(x,y,px,py)
            if d<out.distSq then out.edge,out.node,out.distSq=e,nil,d end
        end
    end
end
        end
    end
    pooled(obj,function(o) o.inner=ArrayList.new() end,function(o)
        o.outer:release()
        ring.releaseAll(o.inner)
        if o.bounds then o.bounds:release() end
        o.outer,o.vehicle,o.bounds=nil,nil,nil
    end)
    function obj:init()
        self.outer=ring.alloc()
        self.inner:clear()
        self.vehicle=nil
        return self
    end
    obj.isPointInside,obj.calcBounds=g.obstacle.isPointInside,g.obstacle.calcBounds
    function obj:lineSegmentIntersects(x,y,u,v,render)
        if self.outer:lineSegmentIntersects(x,y,u,v,render,true) then return true end
        for i=0,self.inner:size()-1 do
if self.inner:get(i):lineSegmentIntersects(x,y,u,v,render,false) then return true end
        end
        return false
    end
    for _,name in ipairs({'lineSegmentIntersect','getClosestPointOnEdge'}) do
        obj[name]=function(self,...)
self.outer[name](self.outer,...)
for i=0,self.inner:size()-1 do
    local r=self.inner:get(i)
    r[name](r,...)
end
        end
    end
    local cache,layer,poly={},{},{}
    function cache.new() return setmetatable({data={}},{__index=cache,__metatable=false}) end
    function cache:init(part,z,world)
        if self.pending or self.epoch~=world.map.epochCount then
self:clearInner()
self.pending=false
self.epoch=world.map.epochCount
        end
        local l=self.data[z]
        if not l then
l=layer.alloc()
l:init(part,z,world)
self.data[z]=l
        end
        return l
    end
    local function free(l)
        l:clear()
        l:release()
    end
    function cache:clearInner()
        for z,l in pairs(self.data) do free(l) self.data[z]=nil end
    end
    function cache:clear() self.pending=true end
    pooled(layer,function(l)
        l.nodes,l.worldVehicleUnion,l.worldVehicleSeparate=ArrayList.new(),ArrayList.new(),ArrayList.new()
    end)
    function layer:clear()
        node.releaseAll(self.nodes)
        obj.releaseAll(self.worldVehicleUnion)
        obj.releaseAll(self.worldVehicleSeparate)
        self.owner=nil
    end
    function layer:isCollideW(x,y,z)
        local s=self.owner:getGridSquare(x,y,z)
        return s~=nil and (s:has(f.collideW) or s:hasBlockedDoor(facing.EAST_WEST) or s:HasStairsNorth())
    end
    function layer:isCollideN(x,y,z)
        local s=self.owner:getGridSquare(x,y,z)
        return s~=nil and (s:has(f.collideN) or s:hasBlockedDoor(facing.NORTH_SOUTH) or s:HasStairsWest())
    end
    function layer:isOpenDoorAt(x,y,z,north)
        local sq=self.owner:getGridSquare(x,y,z)
        local d=north and facing.NORTH_SOUTH or facing.EAST_WEST
        return sq~=nil and sq:getDoor(d)~=nil and not sq:hasBlockedDoor(d)
    end
    local function connect(l,shape,edges,first)
        local n=l.nodes:size()-first
        for i=0,n-1 do
local a,b=l.nodes:get(first+i),l.nodes:get(first+(i+1)%n)
edges:add(edge.alloc():init(a,b,shape))
        end
    end
    function layer:getEdgesFromBuffer(b,shape,outer)
        local count=b:getShort()
        assert(count>=0 and b:remaining()>=count*8,'invalid collision contour')
        if count<3 then b:position(b:position()+count*8) return end
        local edges=shape.outer
        if not outer then edges=ring.alloc() shape.inner:add(edges) end
        local first=self.nodes:size()
        for i=1,count do self.nodes:add(first,node.alloc():init(b:getFloat(),b:getFloat(),self.z)) end
        connect(self,shape,edges,first)
    end
    function layer:clipperToObstacles(clip,b,list)
        local count=clip:generatePolygons()
        for i=0,count-1 do
clip:getPolygon(i,b)
local shape=obj.alloc():init()
self:getEdgesFromBuffer(b,shape,true)
local n=b:getShort()
for j=1,n do self:getEdgesFromBuffer(b,shape,false) end
shape:calcBounds()
list:add(shape)
        end
    end
    function layer:init(part,z,world)
        self.z,self.owner=z,world.owner
        local clip=world.clipper
        clip:clear()
        local x0,y0,bevel=part.wx*8,part.wy*8,float(0.19800001)
        for y=y0-2,y0+9 do for x=x0-2,x0+9 do
local s=self.owner:getGridSquare(x,y,z)
if s and not s:getObjects():isEmpty() then
    if s:isSolid() or s:isSolidTrans() and not s:isAdjacentToWindow() and not s:isAdjacentToHoppable() then
        clip:addAABBBevel(x-0.3,y-0.3,x+1.3,y+1.3,bevel)
    end
    if self:isCollideW(x,y,z) or s:has(f.windowW) or s:has(f.WindowW) then
        clip:addAABBBevel(x-0.3,y-0.3,x+0.3,y+1.3,bevel)
    end
    if self:isCollideN(x,y,z) or s:has(f.windowN) or s:has(f.WindowN) then
        clip:addAABBBevel(x-0.3,y-0.3,x+1.3,y+0.3,bevel)
    end
    if s:HasStairsNorth() then
        if self.owner:getGridSquare(x+1,y,z) then clip:addAABBBevel(x+0.7,y-0.3,x+1.3,y+1.3,bevel) end
        if s:has(t.stairsTN) then
            local below=self.owner:getGridSquare(x,y,z-1)
            if not below or not below:has(t.stairsTN) then
                clip:addAABBBevel(x-0.3,y-0.3,x+1.3,y+0.3,bevel)
                clip:clipAABB(x+0.3,y-0.1,x+0.7,y+0.3)
            end
        end
    end
    if s:HasStairsWest() then
        if self.owner:getGridSquare(x,y+1,z) then clip:addAABBBevel(x-0.3,y+0.7,x+1.3,y+1.3,bevel) end
        if s:has(t.stairsTW) then
            local below=self.owner:getGridSquare(x,y,z-1)
            if not below or not below:has(t.stairsTW) then
                clip:addAABBBevel(x-0.3,y-0.3,x+0.3,y+1.3,bevel)
                clip:clipAABB(x-0.1,y+0.3,x+0.3,y+0.7)
            end
        end
    end
end
        end end
        self:clipperToObstacles(clip,world.xyBuffer,self.worldVehicleSeparate)
        local area=g.box.alloc():init(x0-2,y0-2,12,12)
        world:getVehiclesInRect(x0-7,y0-7,x0+15,y0+15,z)
        for i=0,world.vehicles:size()-1 do
local car=world.vehicles:get(i)
local p=car:getPolyPlusRadius()
local x,y=min(p.x1,p.x2,p.x3,p.x4),min(p.y1,p.y2,p.y3,p.y4)
local r,d=max(p.x1,p.x2,p.x3,p.x4),max(p.y1,p.y2,p.y3,p.y4)
if area:intersects(world.vehicleBounds:init(x,y,r-x,d-y)) then
    clip:addPolygon(p.x1,p.y1,p.x4,p.y4,p.x3,p.y3,p.x2,p.y2)
    local first=self.nodes:size()
    for j=1,4 do self.nodes:add(node.alloc():init(p['x'..j],p['y'..j],z)) end
    local shape=obj.alloc():init()
    shape.vehicle=car
    connect(self,shape,shape.outer,first)
    shape:calcBounds()
    self.worldVehicleSeparate:add(shape)
end
        end
        area:release()
        self:clipperToObstacles(clip,world.xyBuffer,self.worldVehicleUnion)
    end
    function poly.new(map,owner)
        return setmetatable({map=map,owner=owner,obstacles=ArrayList.new(),nodes=ArrayList.new(),
vehicles=ArrayList.new(),layers=setmetatable({},{__mode='k'}),clipper=clipper.new(),
xyBuffer=ByteBuffer.allocate(8192),moveBounds=g.box.new(),vehicleBounds=g.box.new(),
move=Vector2.new(),nodeNormal=Vector2.new(),edgeVec=Vector2.new(),closestPointOnEdge=point.new()},
{__index=poly,__metatable=false})
    end
    local function obstacles(self,part,z,merged)
        local data=self.layers[part]
        if not data then data=cache.new() self.layers[part]=data end
        local l=data:init(part,z,self)
        return merged and l.worldVehicleUnion or l.worldVehicleSeparate,l.nodes
    end
    local function trunc(n) return (math.modf(n)) end
    function poly:getVehiclesInRect(x,y,u,v,z)
        local list=self.vehicles
        list:clear()
        g.vehicles(self.owner,nil,trunc(x/8)*8,trunc(y/8)*8,ceil(u/8)*8,ceil(v/8)*8,function(car)
if car:getScript() and car:getZi()==z then list:add(car) end
        end)
    end
    function poly:getObstaclesInRect(x,y,u,v,tx,ty,z,merged)
        self.clipper:clear()
        local box=self.moveBounds:init(x-2,y-2,u-x+4,v-y+4)
        local l,t,r,b=trunc(box.x/8),trunc(box.y/8),ceil(box:right()/8),ceil(box:bottom()/8)
        if math.abs(u-x)<2 and math.abs(v-y)<2 then
l,t=trunc(tx/8),trunc(ty/8)
r,b=l+1,t+1
        end
        for _,part in ipairs(api.scopedChunks(self.owner,l*8,t*8,r*8,b*8)) do
local list,nodes=obstacles(self,part,z,merged)
for i=0,list:size()-1 do
    local shape=list:get(i)
    if shape.bounds:intersects(box) then self.obstacles:add(shape) end
end
self.nodes:addAll(nodes)
        end
    end
    function poly:canStandAt(x,y,z,ignored,options)
        self.nodes:clear()
        self.obstacles:clear()
        self:getObstaclesInRect(x-0.3,y-0.3,x+0.3,y+0.3,floor(x),floor(y),floor(z),not ignored)
        for i=0,self.obstacles:size()-1 do
local shape=self.obstacles:get(i)
if (not ignored or shape.vehicle~=ignored) and shape:isPointInside(x,y,options) then return false end
        end
        return true
    end
    function poly:isNotClear(x,y,u,v,z,render,ignored,doors,close)
        local points=self.map:getPointInLine(x/8,y/8,u/8,v/8,z)
        for i=0,points:size()-1 do
local p=points:get(i)
local part=self.owner:getChunk(p.x,p.y)
if part then
    local list=obstacles(self,part,z,not ignored)
    for j=0,list:size()-1 do
        local o=list:get(j)
        if (not ignored or o.vehicle~=ignored) and o:lineSegmentIntersects(x,y,u,v,render) then return true end
    end
end
        end
        return false
    end
    local function invalidate(self,p)
        local x,y=trunc(min(p.x1,p.x2,p.x3,p.x4)),trunc(min(p.y1,p.y2,p.y3,p.y4))
        local u,v=trunc(max(p.x1,p.x2,p.x3,p.x4)),trunc(max(p.y1,p.y2,p.y3,p.y4))
        local l,t,r,b,z=trunc((x-2)/8),trunc((y-2)/8),ceil((u+1)/8),ceil((v+1)/8),floor(p.z)
        for part,data in pairs(self.layers) do
if part.wx>=l and part.wx<=r and part.wy>=t and part.wy<=b and data.data[z] then
    free(data.data[z])
    data.data[z]=nil
end
        end
    end
    function poly:vehicleMoved(old,new)
        if old then invalidate(self,old) end
        if new then invalidate(self,new) end
    end
    function poly:resolveCollision(actor,u,v,out)
        assert(api.isPreviewActor(actor) and actor:getCell()==self.owner,'foreign polygon actor')
        out:set(u,v)
        local x,y,z=actor:getX(),actor:getY(),floor(actor:getZ())
        if x==u and y==v then return out end
        self.move:set(u-x,v-y)
        self.move:normalize()
        self.nodes:clear()
        self.obstacles:clear()
        self:getObstaclesInRect(min(x,u),min(y,v),max(x,u),max(y,v),floor(x),floor(y),z,true)
        local hit=self.closestPointOnEdge
        hit.node,hit.edge,hit.distSq=nil,nil,math.huge
        for i=0,self.obstacles:size()-1 do
local shape=self.obstacles:get(i)
if shape:isPointInside(x,y,0) then shape:getClosestPointOnEdge(x,y,hit) end
        end
        if hit.edge and hit.edge.normal:dot(self.move)>=float(0.01) or g.outward(self,hit.node) then hit.edge=nil end
        if not hit.edge then
hit.node,hit.distSq=nil,math.huge
for i=0,self.obstacles:size()-1 do self.obstacles:get(i):lineSegmentIntersect(x,y,u,v,hit,false) end
        end
        if hit.edge then
local selected=hit.node and g.followCorner(self,hit.edge,hit.node) or hit.edge
hit.distSq=math.huge
selected:getClosestPointOnEdge(u,v,hit)
out:set(hit.point.x,hit.point.y)
        end
        return out
    end
    function g.world(owner)
        local map=pathMap(owner,true)
        if not map then return end
        if not map.collideWithObstaclesPoly then map.collideWithObstaclesPoly=poly.new(map,owner) end
        return map.collideWithObstaclesPoly
    end
end
-- Search nodes retain both identities when a streamed square serves as
-- a visibility-graph vertex. Path costs and level changes use raw levels.
do
    local floor,abs,max=math.floor,math.abs,math.max
    local goal,search,initProc={},{},{}
    local nextId=1
    function goal.new() return setmetatable({},{__index=goal,__metatable=false}) end
    function goal:init(target) self.searchNode=target return self end
    function goal:inGoal(other) return other==self.searchNode end
    pooled(search,function(s) s.id=nextId nextId=nextId+1 end,function(s)
        s.astar,s.parent,s.square,s.vgNode=nil,nil,nil,nil
    end)
    function search:init(finder,value,y)
        self.astar,self.g,self.parent=finder,0,nil
        self.unloadedX,self.unloadedY=-1,-1
        self.square,self.vgNode=nil,nil
        self.inUnloadedArea=y~=nil
        if self.inUnloadedArea then self.unloadedX,self.unloadedY=value,y
        elseif value.has==square.has then self.square=value
        else self.vgNode=value end
        return self
    end
    function search:getParent() return self.parent end
    function search:setParent(n) self.parent=n end
    function search:keyCode() return self.id end
    function search:getX() return self.square and self.square.x+0.5 or self.vgNode and self.vgNode.x or self.unloadedX end
    function search:getY() return self.square and self.square.y+0.5 or self.vgNode and self.vgNode.y or self.unloadedY end
    function search:getZ() return self.square and self.square.z or self.vgNode and self.vgNode.z or 32 end
    function search:getApparentZ()
        local s=self.square
        if not s then return self:getZ() end
        if s:has(72) then return s.z+0.75 end
        if s:has(144) then return s.z+0.5 end
        return s.z+(s:has(288) and 0.25 or 0)
    end
    function search:isOnEdgeOfLoadedArea()
        local map=self.astar.map
        local x,y=floor(self:getX()),floor(self:getY())
        return x%8==0 and not map:getChunkFromSquarePos(x-1,y) or x%8==7 and not map:getChunkFromSquarePos(x+1,y)
or y%8==0 and not map:getChunkFromSquarePos(x,y-1) or y%8==7 and not map:getChunkFromSquarePos(x,y+1)
    end
    function search:dist(other)
        local a,b=self.square,other.square
        if a and b and abs(a.x-b.x)<=1 and abs(a.y-b.y)<=1 then
return a.x~=b.x and a.y~=b.y and math.sqrt(2) or 1
        end
        local dx,dy,dz=float(self:getX()-other:getX()),float(self:getY()-other:getY()),float(self:getZ()-other:getZ())
        return math.sqrt(dx*dx+dy*dy+float(dz*2.5)^2)
    end
    function search:h() return self:dist(self.astar.goalNode.searchNode) end
    local function border(a,b)
        if not a or not b then return end
        if a.y==b.y and abs(a.x-b.x)==1 then return a.x>b.x and a or b,true end
        if a.x==b.x and abs(a.y-b.y)==1 then return a.y>b.y and a or b,false end
    end
    local function tile(n)
        if n.square then return n.square end
        if n.vgNode then return n.astar.map:getSquare(floor(n.vgNode.x),floor(n.vgNode.y),n.vgNode.z) end
    end
    function search:c(other)
        if other.inUnloadedArea then return self:dist(other) end
        local profile=self.astar.mover
        local crawler=profile:isZombie() and profile.crawling
        local fence=profile:isAnimal() and not profile.canClimbFences
        local cost=0
        if not profile:isZombie() or profile.crawling or fence then
local s,west=border(self.square,other.square)
if s and s:has(west and 2048 or 4096) then
    cost=not crawler and s:has(west and 1048576 or 2097152) and 20 or 200
end
        end
        if other.square and other.square:has(131072) then cost=max(cost,20) end
        local a,b=self.vgNode,other.vgNode
        if a and b then
for i=0,a.visible:size()-1 do
    local link=a.visible:get(i)
    if link:otherNode(a)==b then
        if link:has(2) and not (a.square and a.square:has(131072)) then cost=max(cost,20) end
        break
    end
end
        end
        local side,west=border(tile(self),tile(other))
        if side then
if side:has(west and 32768 or 65536) then cost=max(cost,20) end
if (crawler or fence) and side:has(west and 2 or 4) and side:has(west and 8192 or 16384)
    and (not profile:isAnimal() or not (west and side:isUnblockedDoorW() or not west and side:isUnblockedDoorN())) then
    cost=max(cost,20)
end
        end
        if b and b:hasFlag(2) and not (a and a:hasFlag(2)) and not profile.ignoreCrawlCost then cost=cost+10 end
        return self:dist(other)+cost+(other.square and other.square.cost or 0)
    end
    function initProc.new(finder) return setmetatable({finder=finder},{__index=initProc}) end
    function initProc:execute(id,n)
        local astar=self.finder
        local v=search.alloc():init(astar,n)
        v.square=n.square
        astar.squareToNode[id],astar.nodeMap[n.id]=v,v
        astar.searchNodes:add(v)
        return true
    end
    function vga.new(map)
        local astar=edgesFor()
        astar.map,astar.searchNodes,astar.goalNode=map,ArrayList.new(),goal.new()
        astar.initProc=initProc.new(astar)
        astar.nodeMap,astar.squareToNode={},{}
        return astar
    end
    local function reset(finder)
        for i=0,finder.searchNodes:size()-1 do finder.searchNodes:get(i):release() end
        finder.searchNodes:clear()
        finder.goalNode.searchNode=nil
        finder.nodeMap,finder.squareToNode,finder.knownBlockedEdges={},{},{}
    end
    function vga:init(graphs,nodes)
        reset(self)
        self.graphs,self.maxSteps=graphs,5000
        for id,n in pairs(nodes) do self.initProc:execute(id,n) end
        return self
    end
    function vga:getVisGraphForSquare(s) return self.map:getVisGraphForSquare(s) end
    function vga:isSquareInCluster(s) return self:getVisGraphForSquare(s)~=nil end
    function vga:getSearchNode(value,y)
        local index
        if y==nil then
if value.square then value=value.square end
index=value.has==square.has and self.squareToNode or self.nodeMap
if index[value.id] then return index[value.id] end
        end
        local result=search.alloc():init(self,value,y)
        self.searchNodes:add(result)
        if index then index[value.id]=result end
        return result
    end
    local function add(dst,finder,s)
        local n=finder:getSearchNode(s)
        if not dst:contains(n) then dst:add(n) end
    end
    local cardinal={dir.N,dir.S,dir.W,dir.E}
    function search:getSuccessors(dst)
        local finder=self.astar
        local profile,map,goal=finder.mover,finder.map,finder.goalNode.searchNode
        local n,s=self.vgNode,self.square
        if goal.inUnloadedArea and self:isOnEdgeOfLoadedArea() then dst:add(goal) end
        if n then
n:createGraphsIfNeeded()
for i=0,n.visible:size()-1 do
    local link=n.visible:get(i)
    local target=link:otherNode(n)
    local next=finder:getSearchNode(target)
    if not (n.square and next.square and finder:isKnownBlocked(n.square,next.square))
        and (profile.canCrawl or not target:hasFlag(2)) and (profile.canThump or not link:has(2)) then
        dst:add(next)
    end
end
if n.graphs and not n.graphs:isEmpty() then
    if n:hasFlag(16) and s then
        for _,d in ipairs({dir.W,dir.N}) do
            local other=s:getAdjacentSquare(d)
            if other and other:has(d==dir.W and 32 or 256) then
                if not profile:isAllowedChunkLevel(other) then return end
                if finder:canMoveBetween(s,other,false) then add(dst,finder,other) end
            end
        end
        return
    end
    if not n:hasFlag(8) then return end
end
        end
        if not s then return end
        for dy=-1,1 do for dx=-1,1 do
if dx~=0 or dy~=0 then
    local other=map:getSquareRawZ(s.x+dx,s.y+dy,s.z)
    if other and profile:isAllowedChunkLevel(other) and (not finder:isSquareInCluster(other) or other:has(504))
        and finder:canMoveBetween(s,other,false) then add(dst,finder,other) end
end
        end end
        if s:has(288) then
local other=s:getAdjacentSquare(s:has(256) and dir.S or dir.E)
local n=other and map:getExistingNodeForSquare(other)
if n and n:hasFlag(16) and profile:isAllowedChunkLevel(other)
    and finder:canMoveBetween(s,other,false) then add(dst,finder,other) end
        end
        if s.z>profile.minLevel then
for _,d in ipairs(cardinal) do
    local below=map:getSquare(s.x-d:dx(),s.y-d:dy(),s.z-1)
    if below and below:hasTransitionToLevelAbove(d) and not finder:isSquareInCluster(below)
        and profile:isAllowedLevelTransition(d,s,true) then add(dst,finder,below) end
end
        end
        if s.z<profile.maxLevel then
for _,d in ipairs(cardinal) do
    if s:hasTransitionToLevelAbove(d) then
        local above=map:getSquareRawZ(s.x+d:dx(),s.y+d:dy(),s.z+1)
        if above and not finder:isSquareInCluster(above)
            and profile:isAllowedLevelTransition(d,above,true) then add(dst,finder,above) end
    end
end
        end
    end
    local function shortest(start,goal,limit)
        local queue,closed,cost={}, {}, {[start]=0}
        local nearby=ArrayList.new()
        api.pathPriorityPush(queue,{node=start,cost=0,score=start:h()})
        local expanded=0
        while #queue>0 and expanded<limit do
local visit=api.pathPriorityPop(queue)
local current=visit.node
if not closed[current] and cost[current]==visit.cost then
    if goal:inGoal(current) then
        local result,reverse=ArrayList.new(),{}
        while current do
            reverse[#reverse+1]=current
            current=current:getParent()
        end
        for i=#reverse,1,-1 do result:add(reverse[i]) end
        return result
    end
    expanded=expanded+1
    closed[current]=true
    nearby:clear()
    current:getSuccessors(nearby)
    for i=0,nearby:size()-1 do
        local n=nearby:get(i)
        if not closed[n] then
            local value=visit.cost+current:c(n)
            if not cost[n] or value<cost[n] then
                n:setParent(current)
                cost[n],n.g=value,value
                api.pathPriorityPush(queue,{node=n,cost=value,score=value+n:h()})
            end
        end
    end
end
        end
    end
    collisionGeometry.shortest=shortest
    function vga:shortestPath(request,start,target)
        self.mover:set(request)
        self.goalNode:init(target)
        return shortest(start,self.goalNode,self.maxSteps)
    end
    -- The incremental actor search owns its admission checks. Supply a
    -- weight only for a pair of tiles present in the same streamed map.
    function api.pathStepCost(request,from,to)
        local actor=request.mover
        if not (api.isPreviewPlayer(actor) or api.isPreviewZombie(actor) or api.isDetachedAnimal(actor)) then return end
        local map=pathMap(from:getCell(),false)
        if not map or from:getCell()~=to:getCell() or actor:getCell()~=from:getCell() then return end
        local first=map:getSquare(from:getX(),from:getY(),from:getZ()+32)
        local last=map:getSquare(to:getX(),to:getY(),to:getZ()+32)
        if not first or not last then return end
        local finder=map.stepCost
        if not finder then finder=vga.new(map) map.stepCost=finder end
        finder.mover:set(request)
        local a,b=finder:getSearchNode(first),finder:getSearchNode(last)
        a.vgNode,b.vgNode=map:getExistingNodeForSquare(first),map:getExistingNodeForSquare(last)
        local cost=a:c(b)
        reset(finder)
        return cost
    end
    function root:cleanPath(path,request,adjustStart,adjustGoal,target)
        local npc=api.isPreviewPlayer(request.mover) and request.mover:isNpc()
        local prev,dx,dy=nil,-123,-123
        local result=request.path
        for i=0,path:size()-1 do
local n=path:get(i)
local x,y,z=n:getX(),n:getY(),n:getZ()
local flags=n.vgNode and n.vgNode.flags or 0
local current=n.square
local same=prev and current and prev.z==current.z
local u,v=same and current.x-prev.x or -123,same and current.y-prev.y or -123
local side,west=border(prev,current)
local gate=side and side:has(west and 8192 or 16384)
local last=result:size()>1 and result:getLastNode() or nil
if same and not npc and u==dx and v==dy and last and not last:hasFlag(65536) and not gate then
    last.x,last.y=current.x+0.5,current.y+0.5
elseif last and last:isApproximatelyEqual(x,y,z) then
    last.x,last.y,last.z=x,y,z
else
    if gate and not intersects(flags,65536) then flags=flags+65536 end
    result:addNode(x,y,z,flags)
end
prev,dx,dy=current,u,v
        end
        local sq=target.square
        if api.isPreviewPlayer(request.mover) and not npc and not adjustGoal and sq
and IsoUtils.DistanceToSquared(sq.x+0.5,sq.y+0.5,request.targetX,request.targetY)>0.010000001 then
result:addNodeRawZ(request.targetX,request.targetY,request.targetZ,0)
        end
        for i=0,result:size()-1 do
local n=result:getNode(i)
if n:hasFlag(1) and not (i>0 and result:getNode(i-1):hasFlag(2)
    or i+1<result:size() and result:getNode(i+1):hasFlag(2)) then n.flags=n.flags-n.flags%4 end
        end
    end
    local function endpoint(map,finder,x,y,z,finish,temporary)
        local sq=map:getSquare(floor(x),floor(y),floor(z))
        if not sq or sq:isReallySolid() then return end
        if not sq:has(504) then
local graph=finder:getVisGraphForSquare(sq)
if graph then
    collisionGeometry.expand(graph)
    local adjust={}
    local changed=graph:getPointOutsideObstacles(x,y,z,adjust)
    if changed<0 then return end
    if changed==0 then
        adjust.node=collisionGeometry.node.alloc():init(x,y,floor(z))
        graph:addNode(adjust.node)
    end
    if changed==0 or adjust.isNodeNew then
        adjust.graph=graph
        temporary[#temporary+1]=adjust
    end
    return finder:getSearchNode(adjust.node),changed==1
end
if finish then
    for i=0,map.graphs:size()-1 do
        local g=map.graphs:get(i)
        if g:contains(sq,1) then
            collisionGeometry.expand(g)
            local n=map:getPointOutsideObjects(sq,x,y)
            g:addNode(n)
            temporary[#temporary+1]={node=n,graph=g}
            return finder:getSearchNode(n),n.x~=x or n.y~=y
        end
    end
end
        end
        return finder:getSearchNode(sq),false
    end
    local function pathSearch(map,finder,request,temporary)
        local x,y,z=request.startX,request.startY,float(request.startZ+32)
        local u,v,w=request.targetX,request.targetY,float(request.targetZ+32)
        local path=request.path
        local flags=api.isPreviewZombie(request.mover) and 16 or 20
        if floor(z)==floor(w) and not map.lcc:isNotClear(map,x,y,u,v,floor(z),flags) then
path:addNode(x,y,request.startZ)
path:addNode(u,v,request.targetZ)
return true
        end
        finder:init(map.graphs,map.squareToNode)
        for i=0,request.knownBlockedEdges:size()-1 do
local e=request.knownBlockedEdges:get(i)
local sq=map:getSquare(e.x,e.y,e.z)
if sq then finder.knownBlockedEdges[sq.id]=e end
        end
        local first,adjusted=endpoint(map,finder,x,y,z,false,temporary)
        if not first then return false end
        local last,shift
        if not map:getChunkFromSquarePos(floor(u),floor(v)) then last=finder:getSearchNode(floor(u),floor(v))
        else
if (floor(x)~=floor(u) or floor(y)~=floor(v) or floor(z)~=floor(w))
    and map:isBlockedInAllDirections(floor(u),floor(v),floor(w)) then return false end
last,shift=endpoint(map,finder,u,v,w,true,temporary)
        end
        if not last then return false end
        local list=finder:shortestPath(request,first,last)
        if not list then return false end
        if list:size()==1 then
path:addNode(first)
if not shift and last.square and last.square.x+0.5~=u and last.square.y+0.5~=v then path:addNode(u,v,w,0)
else path:addNode(last) end
map:fixPathZ(path)
        else
map:cleanPath(list,request,adjusted,shift,last)
api.finishPath(request.mover,path)
        end
        return true
    end
    function root:findPath(request,render)
        if request.cancel or not privateMover(request.mover) then return false end
        local map=pathMap(request.mover:getCell(),false)
        if not map or self~=root and self~=map or map.searching then return false end
        if not map.lcc then map.lcc=collisionGeometry.newRoute() end
        if not map.astar then map.astar=vga.new(map) end
        local temporary={}
        map.searching=true
        local ok,result=api.protectedCall(pathSearch,map,map.astar,request,temporary)
        for i=#temporary,1,-1 do
local entry=temporary[i]
entry.graph:removeNode(entry.node)
if entry.isNodeNew then
    entry.graph.edges:remove(entry.newEdge)
    entry.obstacle:unsplit(entry.node,entry.newEdge.edgeRing)
end
entry.node:release()
        end
        reset(map.astar)
        map.searching=false
        if not ok then error(result) end
        return result
    end
end
-- Find a corridor of loaded regions and level transitions before walking tiles.
-- All coordinates in this search are path-map coordinates, with ground at 32.
do
    local finder,search,goal,successor,adjust={},{},{},{},{}
    local floor,nextId=math.floor,1
    PolygonalMap2.HLAStar,PolygonalMap2.HLSearchNode=finder,search
    PolygonalMap2.HLGoalNode,PolygonalMap2.HLSuccessor=goal,successor
    finder.AdjustVisibilityGraphData=adjust
    function adjust.new() return {adjusted=false,adjustStartEndNodeData={}} end
    function goal.new() return setmetatable({},{__index=goal,__metatable=false}) end
    function goal:init(n) self.searchNode=n return self end
    function goal:inGoal(other) return self.searchNode==other end
    pooled(successor,function(s) s.cost=0 end,function(s) s.searchNode=nil end)
    pooled(search,function(n)
        n.id,nextId=nextId,nextId+1
        n.successors=ArrayList.new()
        n.unloadedX,n.unloadedY=-1,-1
    end,function(n)
        free(n.successors)
        n.astar,n.parent,n.chunkRegion,n.levelTransition,n.vgNode=nil,nil,nil,nil,nil
    end)
    local function midX(r) return (r.minX+r.maxX+1)*0.5 end
    local function midY(r) return (r.minY+r.maxY+1)*0.5 end
    function search:getX()
        if self.chunkRegion then return midX(self.chunkRegion) end
        if self.levelTransition then return self.levelTransition:getSearchNodeX(self.bottomOfStaircase) end
        return self.vgNode and self.vgNode.x or self.unloadedX
    end
    function search:getY()
        if self.chunkRegion then return midY(self.chunkRegion) end
        if self.levelTransition then return self.levelTransition:getSearchNodeY(self.bottomOfStaircase) end
        return self.vgNode and self.vgNode.y or self.unloadedY
    end
    function search:getZ()
        if self.chunkRegion then return self.chunkRegion:getLevel() end
        local stair=self.levelTransition
        if stair then return self.bottomOfStaircase and stair:getBottomFloorZ() or stair:getTopFloorZ() end
        return self.vgNode and self.vgNode.z or 32
    end
    function search:calculateOnEdgeOfLoadedArea()
        if self.chunkRegion then return self.chunkRegion:isOnEdgeOfLoadedArea() end
        return self.vgNode~=nil and self.vgNode:isOnEdgeOfLoadedArea()
    end
    function search:keyCode() return self.id end
    function search:getParent() return self.parent end
    function search:setParent(n) self.parent=n end
    function search:h()
        local other=self.astar.goalNode.searchNode
        local x,y,z=self:getX()-other:getX(),self:getY()-other:getY(),(self:getZ()-other:getZ())*2.5
        return math.sqrt(x*x+y*y+z*z)
    end
    local function costEntry(n,target)
        for i=0,n.successors:size()-1 do
local e=n.successors:get(i)
if e.searchNode==target then return e end
        end
    end
    function search:c(other)
        if other.inUnloadedArea or self.vgNode and other.vgNode then
return IsoUtils.DistanceTo(self:getX(),self:getY(),self:getZ(),other:getX(),other:getY(),other:getZ())
        end
        return costEntry(self,other).cost
    end
    function search:getSuccessors(out) self.astar:getSuccessors(self,out) end
    function finder.new(map)
        return setmetatable({map=map or root,mover=mover.new(),goalNode=goal.new(),maxSteps=5000,
nodeMapChunkRegion={},nodeMapLevelTransition={},nodeMapVisGraph={},visibilityGraphs=ArrayList.new(),
adjustVisibilityGraphDataStart=adjust.new(),adjustVisibilityGraphDataGoal=adjust.new()},
{__index=finder,__metatable=false})
    end
    function finder:releaseSearchNodes()
        self.goalNode.searchNode,self.initialNode=nil,nil
        if self.unloadedSearchNode then self.unloadedSearchNode:release() self.unloadedSearchNode=nil end
        for _,index in ipairs({self.nodeMapChunkRegion,self.nodeMapLevelTransition,self.nodeMapVisGraph}) do
for key,n in pairs(index) do n:release() index[key]=nil end
        end
        self.visibilityGraphs:clear()
    end
    function finder:getSearchNode(key,detail)
        local index,field
        if type(key)=='number' then
if self.unloadedSearchNode then return self.unloadedSearchNode end
        elseif key.levelData then index,field=self.nodeMapChunkRegion,'chunkRegion'
        elseif key.getBottomFloorZ then index,field=self.nodeMapLevelTransition,'levelTransition'
        else index,field=self.nodeMapVisGraph,'vgNode' end
        if index and index[key] then return index[key] end
        local n=search.alloc()
        n.astar,n.g,n.bottomOfStaircase=self,0,detail==true
        n.inUnloadedArea=index==nil
        if index then
index[key],n[field]=n,key
n.unloadedX,n.unloadedY=-1,-1
        else
self.unloadedSearchNode=n
n.unloadedX,n.unloadedY=key,detail
        end
        n.onEdgeOfLoadedArea=self.goalInUnloadedArea and n:calculateOnEdgeOfLoadedArea()
        return n
    end
    function finder:setLowestCostSuccessor(n,target,cost)
        local entry=costEntry(n,target)
        if not entry then
entry=successor.alloc()
entry.cost,entry.searchNode=cost,target
n.successors:add(entry)
        elseif cost<entry.cost then entry.cost=cost end
    end
    function finder:addSuccessor(cost,n,key,bottom,out)
        if not key then return end
        if out==nil then out,bottom=bottom,nil end
        local target=self:getSearchNode(key,bottom)
        if not out:contains(target) then out:add(target) end
        if not (n.vgNode and target.vgNode) then self:setLowestCostSuccessor(n,target,cost) end
    end
    function finder:isAdjacentSquare(a,b,d)
        return a.x+d:dx()==b.x and a.y+d:dy()==b.y and a.z==b.z
    end
    function finder:calculateCost(n,a,x,y,b)
        local u,v=a.x+0.5,a.y+0.5
        local cost=IsoUtils.DistanceTo(n:getX(),n:getY(),u,v)
        if x==nil then return cost end
        if type(x)=='table' then x,y,b=midX(x),midY(x),y end
        cost=cost+IsoUtils.DistanceTo(u,v,x,y)
        local zombie=self.mover:isZombie()
        if zombie and not self.mover.crawling then return cost end
        local side,west
        if self:isAdjacentSquare(a,b,dir.N) then side=a
        elseif self:isAdjacentSquare(a,b,dir.S) then side=b
        elseif self:isAdjacentSquare(a,b,dir.W) then side,west=a,true
        elseif self:isAdjacentSquare(a,b,dir.E) then side,west=b,true end
        if side then
if not zombie and (west and side:isUnblockedWindowW() or not west and side:isUnblockedWindowN()) then
    cost=cost+20
elseif side:has(west and 2048 or 4096) then cost=cost+200 end
        end
        return cost
    end
    local function dataAt(c,z)
        local layer=c and c:getLevelData(z)
        if layer then return layer:getHighLevelData() end
    end
    function finder:getRegionAt(x,y,z)
        x,y=floor(x),floor(y)
        local data=dataAt(self.map:getChunkFromSquarePos(x,y),z)
        if data then return data:findRegionContainingSquare(x,y) end
    end
    function finder:getLevelTransitionAt(x,y,z)
        local data=dataAt(self.map:getChunkFromSquarePos(x,y),z)
        if data then
data:initStairsIfNeeded()
return data:getLevelTransitionAt(x,y)
        end
    end
    function finder:getSquarePolygonalMapNode(sq,y,z)
        if y then sq=self.map:getSquare(sq,y,z) end
        local n=sq and self.map:getNodeForSquare(sq)
        if n and not n.visible:isEmpty() then return n end
    end
    function finder:getStairSquarePolygonalMapNode(sq,y,z)
        if y then sq=self.map:getSquare(sq,y,z) end
        if sq and sq:has(504) then return self:getSquarePolygonalMapNode(sq) end
    end
    function finder:isStairSquareWithPolygonalMapNode(sq,y,z)
        return self:getStairSquarePolygonalMapNode(sq,y,z)~=nil
    end
    function finder:shouldIgnoreNode(n)
        if not n:hasFlag(16) then return false end
        for i=0,n.visible:size()-1 do
local link=n.visible:get(i)
if not link.node1:hasFlag(16) or not link.node2:hasFlag(16) then return false end
        end
        return true
    end
    function finder:initVisibilityGraphNode(graph,x,y,z,data)
        collisionGeometry.expand(graph)
        local change=data.adjustStartEndNodeData
        local result=graph:getPointOutsideObstacles(x,y,z,change)
        if result<0 then return end
        if result==1 then
data.vgNode,data.adjusted=change.node,true
if change.isNodeNew then data.graph=graph end
        else
data.vgNode,data.graph=collisionGeometry.node.alloc():init(x,y,floor(z)),graph
graph:addNode(data.vgNode)
        end
        return data.vgNode
    end
    function finder:cleanUpVisibilityGraphNode(data)
        local graph,n,change=data.graph,data.vgNode,data.adjustStartEndNodeData
        if graph then
graph:removeNode(n)
if data.adjusted and change.isNodeNew then
    graph.edges:remove(change.newEdge)
    change.obstacle:unsplit(n,change.newEdge.edgeRing)
end
n:release()
        end
        data.graph,data.vgNode,data.adjusted,data.adjustStartEndNodeData=nil,nil,false,{}
    end
    local function endpoint(self,x,y,z,data)
        local map=self.map
        local u,v=floor(x),floor(y)
        local n=self:getSquarePolygonalMapNode(u,v,z)
        if n and not self:shouldIgnoreNode(n) then return self:getSearchNode(n) end
        local r=self:getRegionAt(x,y,z)
        if r then return self:getSearchNode(r) end
        n=nil
        local g=map:getVisGraphAt(x,y,z,0)
        if g then
n=self:initVisibilityGraphNode(g,x,y,z,data)
        else
g=map:getVisGraphAt(x,y,z,1)
if g then
    collisionGeometry.expand(g)
    local sq=map:getSquare(u,v,z)
    if sq then
        n=map:getPointOutsideObjects(sq,x,y)
        g:addNode(n)
        data.graph,data.vgNode,data.adjusted=g,n,n.x~=x or n.y~=y
    end
end
        end
        if n then return self:getSearchNode(n) end
        local t=self:getLevelTransitionAt(u,v,z)
        if t then return self:getSearchNode(t,true) end
    end
    function finder:initStartNode(x,y,z) return endpoint(self,x,y,z,self.adjustVisibilityGraphDataStart) end
    function finder:initGoalNode(x,y,z)
        if not self.map:getChunkFromSquarePos(floor(x),floor(y)) then return self:getSearchNode(floor(x),floor(y)) end
        return endpoint(self,x,y,z,self.adjustVisibilityGraphDataGoal)
    end
    local function step(self,n,a,b,r,out)
        if a and b and r and self.map:canMoveBetween(self.mover,a.x,a.y,a.z,b.x,b.y,b.z) then
self:addSuccessor(self:calculateCost(n,a,r,b),n,r,out)
        end
    end
    function finder:addSuccessorsOnEdge(n,r,pos,bits,c,d,z,out)
        local rows=c:getSquaresForLevel(z)
        for j=1,8 do
if bits%2==1 then
    local sq=d:dx()==0 and rows[j][pos+1] or rows[pos+1][j]
    step(self,n,sq,sq:getAdjacentSquare(d),r,out)
end
bits=floor(bits/2)
if bits==0 then break end
        end
    end
    local function sharedEdge(self,n,pos,d,field,opposite,otherPos,cross,out)
        local r=n.chunkRegion
        local bits=r[field][pos+1]
        if bits==0 then return end
        local c,z=r:getChunk(),r:getLevel()
        local data=r.levelData
        if cross then data=dataAt(self.map:getChunkFromChunkPos(c.wx+d:dx(),c.wy+d:dy()),z) end
        if not data then return end
        for i=0,data.regionList:size()-1 do
local target=data.regionList:get(i)
local other=target[opposite][otherPos+1]
if r~=target and intersects(bits,other) then
    local mask=0
    for k=0,7 do
        local flag=2^k
        if floor(bits/flag)%2==1 and floor(other/flag)%2==1 then mask=mask+flag end
    end
    self:addSuccessorsOnEdge(n,target,pos,mask,c,d,z,out)
end
        end
    end
    function finder:getSuccessorsOnSameChunk(n,out)
        for y=0,7 do
if y>0 then sharedEdge(self,n,y,dir.N,'edgeN','edgeS',y-1,false,out) end
if y<7 then sharedEdge(self,n,y,dir.S,'edgeS','edgeN',y+1,false,out) end
        end
        for x=0,7 do
if x>0 then sharedEdge(self,n,x,dir.W,'edgeW','edgeE',x-1,false,out) end
if x<7 then sharedEdge(self,n,x,dir.E,'edgeE','edgeW',x+1,false,out) end
        end
    end
    function finder:getSuccessorsOnAdjacentChunks(n,out)
        sharedEdge(self,n,0,dir.N,'edgeN','edgeS',7,true,out)
        sharedEdge(self,n,7,dir.S,'edgeS','edgeN',0,true,out)
        sharedEdge(self,n,0,dir.W,'edgeW','edgeE',7,true,out)
        sharedEdge(self,n,7,dir.E,'edgeE','edgeW',0,true,out)
        local r=n.chunkRegion
        local c,z=r:getChunk(),r:getLevel()
        for _,d in ipairs({dir.NW,dir.NE,dir.SE,dir.SW}) do
local x=d:dx()<0 and c:getMinX() or c:getMaxX()
local y=d:dy()<0 and c:getMinY() or c:getMaxY()
if r:containsSquare(x,y) then
    local sq=c:getSquare(x,y,z)
    local b=sq:getAdjacentSquare(d)
    if b then step(self,n,sq,b,self:getRegionAt(b.x,b.y,z),out) end
end
        end
    end
    function finder:addSuccessorChunkRegionsAdjacentToSquare(n,sq,out)
        for i=0,7 do
local b=sq:getAdjacentSquare(dir.fromIndex(i))
if b then step(self,n,sq,b,self:getRegionAt(b.x,b.y,b.z),out) end
        end
    end
    local function includeTransitions(self,n,r,list,up,out)
        for i=0,list:size()-1 do
local t=list:get(i)
local sq
if up then sq=t:getBottomFloorSquare() else sq=t:getTopFloorSquare() end
if sq and r:containsSquare(sq.x,sq.y) then
    local cost=self:calculateCost(n,sq)
    local vg=self:getSquarePolygonalMapNode(sq)
    if vg then self:addSuccessor(cost,n,vg,out)
    else self:addSuccessor(cost,n,t,up,out) end
end
        end
    end
    function finder:getSuccessorsGoingUp(n,out)
        local r=n.chunkRegion
        local data=r.levelData
        data:initStairsIfNeeded()
        includeTransitions(self,n,r,data.stairs,true,out)
        includeTransitions(self,n,r,data.slopedSurfaces,true,out)
    end
    function finder:getSuccessorsGoingDown_Staircases(n,r,x,y,z,out)
        local data=dataAt(self.map:getChunkFromChunkPos(x,y),z-1)
        if data then
data:initStairsIfNeeded()
includeTransitions(self,n,r,data.stairs,false,out)
        end
    end
    function finder:getSuccessorsGoingDown_SlopedSurfaces(n,r,x,y,z,out)
        local data=dataAt(self.map:getChunkFromChunkPos(x,y),z-1)
        if data then
data:initStairsIfNeeded()
includeTransitions(self,n,r,data.slopedSurfaces,false,out)
        end
    end
    function finder:getSuccessorsGoingDown(n,out)
        local r=n.chunkRegion
        local c,z=r:getChunk(),r:getLevel()
        self:getSuccessorsGoingDown_Staircases(n,r,c.wx,c.wy,z,out)
        self:getSuccessorsGoingDown_Staircases(n,r,c.wx,c.wy+1,z,out)
        self:getSuccessorsGoingDown_Staircases(n,r,c.wx+1,c.wy,z,out)
        self:getSuccessorsGoingDown_SlopedSurfaces(n,r,c.wx,c.wy,z,out)
        self:getSuccessorsGoingDown_SlopedSurfaces(n,r,c.wx,c.wy+1,z,out)
        self:getSuccessorsGoingDown_SlopedSurfaces(n,r,c.wx+1,c.wy,z,out)
        self:getSuccessorsGoingDown_SlopedSurfaces(n,r,c.wx,c.wy-1,z,out)
        self:getSuccessorsGoingDown_SlopedSurfaces(n,r,c.wx-1,c.wy,z,out)
    end
    function finder:getSuccessorChunkRegionsFromLevelTransition(n,out)
        local t=n.levelTransition
        local bottom,top=t:getBottomFloorSquare(),t:getTopFloorSquare()
        if not bottom or not top then return end
        local function connect(a,b)
local r=self:getRegionAt(b.x,b.y,b.z)
if r then self:addSuccessor(self:calculateCost(n,a,r,b),n,r,out) end
        end
        connect(top,bottom)
        connect(bottom,top)
    end
    function finder:getSuccessorVisibilityGraphsFromLevelTransition(n,out)
        local function connect(sq)
if not sq then return end
local graph=self.map:getVisGraphAt(sq.x+0.5,sq.y+0.5,sq.z,1)
if graph then
    collisionGeometry.expand(graph)
    self:addSuccessor(1,n,self.map:getNodeForSquare(sq),out)
end
        end
        connect(n.levelTransition:getTopFloorSquare())
        connect(n.levelTransition:getBottomFloorSquare())
    end
    function finder:getSuccessorsFromVisibilityGraph(n,out)
        local vg=n.vgNode
        vg:createGraphsIfNeeded()
        for i=0,vg.visible:size()-1 do
local link=vg.visible:get(i)
local other=link:otherNode(vg)
if not self:shouldIgnoreNode(other) and (self.mover.canCrawl or not other:hasFlag(2))
    and (self.mover.canThump or not link:has(2)) then
    self:addSuccessor(IsoUtils.DistanceTo(vg.x,vg.y,other.x,other.y),n,other,out)
end
        end
        if vg.square and vg:hasFlag(24) then self:addSuccessorChunkRegionsAdjacentToSquare(n,vg.square,out) end
    end
    function finder:getSuccessorVisibilityGraphs(n,out)
        local r=n.chunkRegion
        local c,z,graphs=r:getChunk(),r:getLevel(),self.visibilityGraphs
        graphs:clear()
        self.map:getVisibilityGraphsOverlappingChunk(c,z,graphs)
        self.map:getVisibilityGraphsAdjacentToChunk(c,z,graphs)
        if graphs:isEmpty() then return end
        local function link(a,b,target)
if a and self.map:canMoveBetween(self.mover,a.x,a.y,z,b.x,b.y,z) then
    self:addSuccessor(self:calculateCost(n,a,b.x+0.5,b.y+0.5,b),n,target,out)
end
        end
        for i=0,graphs:size()-1 do
local nodes=graphs:get(i).perimeterNodes
for j=0,nodes:size()-1 do
    local target=nodes:get(j)
    local b=target.square
    if b and b:isInside(c:getMinX()-1,c:getMinY()-1,c:getMaxX()+2,c:getMaxY()+2) then
        for k=0,7 do
            local d=dir.fromIndex(k)
            local x,y=b.x+d:dx(),b.y+d:dy()
            if r:containsSquare(x,y) then link(c:getSquare(x,y,z),b,target) end
        end
    end
end
        end
        local rows=c:getSquaresForLevel(z)
        for y=1,8 do for x=1,8 do
local a=rows[x][y]
if a and r:containsSquareLocal(x-1,y-1) and a:has(288) then
    local b=a:getAdjacentSquare(a:has(256) and dir.S or dir.E)
    local target=b and self.map:getExistingNodeForSquare(b)
    if target and target:hasFlag(16) then link(a,b,target) end
end
        end end
    end
    function finder:getStaircasesInVisibilityGraph(graph,out)
        local z,bounds=graph.cluster.z,graph.cluster:bounds()
        local function collect(c,level,lower)
local data=dataAt(c,level)
if not data then return end
data:initStairsIfNeeded()
for i=0,data.stairs:size()-1 do
    local t=data.stairs:get(i)
    local sq
    if lower then sq=t:getTopFloorSquare() else sq=t:getBottomFloorSquare() end
    if sq and sq.z==z and graph:contains(sq,0) then out:add(t) end
end
        end
        for y=floor((bounds:top()-4)/8),math.ceil((bounds:bottom()+4)/8)-1 do
for x=floor((bounds:left()-4)/8),math.ceil((bounds:right()+4)/8)-1 do
    local c=self.map:getChunkFromChunkPos(x,y)
    if c and c:isValidLevel(z) then
        collect(c,z,false)
        if c:isValidLevel(z-1) then collect(c,z-1,true) end
    end
end
        end
        bounds:release()
    end
    function finder:getSuccessorsInternal(n,out)
        free(n.successors)
        if n.inUnloadedArea then return end
        if n.onEdgeOfLoadedArea and self.unloadedSearchNode then out:add(self.unloadedSearchNode) end
        if n.levelTransition then
self:getSuccessorChunkRegionsFromLevelTransition(n,out)
self:getSuccessorVisibilityGraphsFromLevelTransition(n,out)
        elseif n.vgNode then
self:getSuccessorsFromVisibilityGraph(n,out)
        else
self:getSuccessorsOnSameChunk(n,out)
self:getSuccessorsOnAdjacentChunks(n,out)
self:getSuccessorsGoingUp(n,out)
self:getSuccessorsGoingDown(n,out)
self:getSuccessorVisibilityGraphs(n,out)
        end
    end
    function finder:getSuccessors(n,out) self:getSuccessorsInternal(n,out) end
    local function append(list,data)
        if data and not list:contains(data) then list:add(data) end
    end
    function finder:addChunkLevelAndAdjacentToList(source,list)
        local n=self.nodeMapChunkRegion[source]
        local layer=source.levelData or source
        local c,z=layer:getChunk(),layer:getLevel()
        append(list,layer)
        local allowed
        if n then
allowed={}
if n.successors:isEmpty() and self.goalNode:inGoal(n) then n:getSuccessors(ArrayList.new()) end
for i=0,n.successors:size()-1 do
    local r=n.successors:get(i).searchNode.chunkRegion
    if r then allowed[r.levelData]=true end
end
        end
        for i=0,7 do
local d=dir.fromIndex(i)
local data=dataAt(self.map:getChunkFromChunkPos(c.wx+d:dx(),c.wy+d:dy()),z)
if data and (not allowed or allowed[data]) then append(list,data) end
        end
    end
    function finder:addLevelTransitionChunkLevelData(t,list,x,y,z)
        if x==nil then
self:addLevelTransitionChunkLevelData(t,list,t:getBottomFloorX(),t:getBottomFloorY(),t:getBottomFloorZ())
self:addLevelTransitionChunkLevelData(t,list,t:getTopFloorX(),t:getTopFloorY(),t:getTopFloorZ())
        else
local data=dataAt(self.map:getChunkFromSquarePos(x,y),z)
if data then self:addChunkLevelAndAdjacentToList(data,list) end
        end
    end
    local function corridor(self,x,y,z,u,v,w,changes,levels,down)
        self.goalInUnloadedArea=not self.map:getChunkFromSquarePos(floor(u),floor(v))
        local start=self:initStartNode(x,y,z)
        if not start then return end
        local target=self:initGoalNode(u,v,w)
        if not target then return end
        if start.chunkRegion and start.chunkRegion==target.chunkRegion then
self:addChunkLevelAndAdjacentToList(start.chunkRegion.levelData,levels)
return
        end
        if start.levelTransition and start.levelTransition==target.levelTransition then
changes:add(start.levelTransition)
self:addLevelTransitionChunkLevelData(start.levelTransition,levels)
return
        end
        self.initialNode=start
        self.goalNode:init(target)
        local path=collisionGeometry.shortest(start,self.goalNode,self.maxSteps)
        if not path then return end
        down:clear()
        for i=0,path:size()-1 do
local n=path:get(i)
if n.chunkRegion then
    self:addChunkLevelAndAdjacentToList(n.chunkRegion,levels)
elseif n.levelTransition then
    local t=n.levelTransition
    changes:add(t)
    self:addLevelTransitionChunkLevelData(t,levels)
    down:add(i==path:size()-1 or floor(path:get(i+1):getZ())<=t:getBottomFloorZ())
elseif n.vgNode then
    local vg=n.vgNode
    local data=dataAt(self.map:getChunkFromSquarePos(floor(vg.x),floor(vg.y)),vg.z)
    if data then self:addChunkLevelAndAdjacentToList(data,levels) end
end
        end
    end
    function finder:findPath(profile,x,y,z,u,v,w,changes,levels,down,render)
        changes:clear()
        levels:clear()
        self.mover:set(profile)
        self:releaseSearchNodes()
        local ok,reason=api.protectedCall(corridor,self,x,y,z,u,v,w,changes,levels,down)
        self:cleanUpVisibilityGraphNode(self.adjustVisibilityGraphDataGoal)
        self:cleanUpVisibilityGraphNode(self.adjustVisibilityGraphDataStart)
        self:releaseSearchNodes()
        if not ok then error(reason) end
    end
    local function solve(map,request,render)
        local searcher=map.hl
        local x,y,z=request.startX,request.startY,request.startZ
        local u,v,w=request.targetX,request.targetY,request.targetZ
        local transitions,levels=request.allowedLevelTransitions,request.allowedChunkLevels
        local down=ArrayList.new()
        searcher:findPath(request,x,y,floor(z+32),u,v,floor(w+32),transitions,levels,down,render)
        if levels:isEmpty() then return false end
        if transitions:isEmpty() then
request.minLevel,request.maxLevel=floor(z+32),floor(w+32)
return map:findPath(request,render)
        end
        local last=searcher:getLevelTransitionAt(floor(u),floor(v),floor(w+32))
        local joined=Path.new()
        for i=0,transitions:size()-1 do
if last and i==transitions:size()-1 then break end
local t=transitions:get(i)
local bottom=down:get(i)
request.startX,request.startY,request.startZ=x,y,z
request.targetX=t:getSearchNodeX(bottom)
request.targetY=t:getSearchNodeY(bottom)
request.targetZ=(bottom and t:getBottomFloorZ() or t:getTopFloorZ())-32
request.minLevel,request.maxLevel=t:getBottomFloorZ(),t:getTopFloorZ()
if not map:findPath(request,render) then return false end
map:addPathSegmentNodes(request.path,joined)
request.path.nodes:clear()
x,y,z=request.targetX,request.targetY,request.targetZ
        end
        request.startX,request.startY,request.startZ=x,y,z
        request.targetX,request.targetY,request.targetZ=u,v,w
        request.minLevel,request.maxLevel=floor(math.min(z,w))+32,floor(math.max(z,w))+32
        if not map:findPath(request,render) then return false end
        map:addPathSegmentNodes(request.path,joined)
        request.path.nodes:clear()
        request.path.nodes:addAll(joined.nodes)
        return true
    end
    function root:findPathHighLevelThenLowLevel(request,render)
        if request.cancel or not privateMover(request.mover) then return false end
        local map=pathMap(request.mover:getCell(),false)
        if not map or self~=root and self~=map or map.searching or map.inCorridor then return false end
        if not map.hl then map.hl=finder.new(map) end
        local x,y,z=request.startX,request.startY,request.startZ
        local u,v,w=request.targetX,request.targetY,request.targetZ
        request.path:clear()
        map.inCorridor=true
        local ok,found=api.protectedCall(solve,map,request,render)
        map.inCorridor=false
        request.startX,request.startY,request.startZ=x,y,z
        request.targetX,request.targetY,request.targetZ=u,v,w
        if not ok or not found then request.path:clear() end
        if not ok then error(found) end
        return found
    end
end
-- The detached map uses the streamer tick as its worker. Square, chunk,
-- and vehicle callbacks have already captured their input before this phase.
do
    local task,queue={},{}
    PolygonalMap2.PathRequestTask,PolygonalMap2.RequestQueue=task,queue
    local flight=setmetatable({},{__mode='k'})
    function queue.new()
        return setmetatable({playerQ=ArrayList.new(),aggroZombieQ=ArrayList.new(),otherQ=ArrayList.new()},
{__index=queue,__metatable=false})
    end
    function queue:isEmpty() return self.playerQ:isEmpty() and self.aggroZombieQ:isEmpty() and self.otherQ:isEmpty() end
    function queue:removeFirst()
        local list=not self.playerQ:isEmpty() and self.playerQ or not self.aggroZombieQ:isEmpty() and self.aggroZombieQ or self.otherQ
        assert(not list:isEmpty(),'empty request queue')
        return list:remove(0)
    end
    function queue:removeLast()
        local list=not self.otherQ:isEmpty() and self.otherQ or not self.aggroZombieQ:isEmpty() and self.aggroZombieQ or self.playerQ
        assert(not list:isEmpty(),'empty request queue')
        return list:remove(list:size()-1)
    end
    pooled(task,nil,function(t) t.map,t.request=nil,nil end)
    function task:init(map,request)
        self.map,self.request=map,request
        return self
    end
    function task:execute()
        local q,actor=self.map.requests,self.request.mover
        if api.isPreviewPlayer(actor) then q.playerQ:add(self.request)
        elseif api.isPreviewZombie(actor) and actor:getTarget() then q.aggroZombieQ:add(self.request)
        else q.otherQ:add(self.request) end
    end
    function api.initPathRequests(map)
        map.requests,map.requestTaskQueue,map.requestToMain=queue.new(),ArrayList.new(),ArrayList.new()
        map.requestMap,map.requestCount={},0
    end
    function api.queuedPathRequest(request) return flight[request]~=nil end
    local function retire(map,request)
        local state=flight[request]
        if not state or state.map~=map then return end
        if map.requestMap[state.actor]==request then map.requestMap[state.actor]=nil end
        map.requestCount=map.requestCount-1
        flight[request]=nil
        if api.releaseControllerPath then api.releaseControllerPath(state.callback,request) end
        if not request.doNotRelease then request:release() end
    end
    function api.disposePathRequests(map)
        for i=0,map.requestTaskQueue:size()-1 do
local t=map.requestTaskQueue:get(i)
retire(map,t.request)
t:release()
        end
        map.requestTaskQueue:clear()
        while not map.requests:isEmpty() do retire(map,map.requests:removeLast()) end
        for i=0,map.requestToMain:size()-1 do retire(map,map.requestToMain:get(i)) end
        map.requestToMain:clear()
        map.requestMap={}
        map.stopped=true
    end
    function root:init(grid)
        local owner=api.terrainOwner(grid)
        assert(owner,'expected a private meta grid')
        local map=pathMap(owner,true)
        assert(self==root or self==map,'path map owner mismatch')
        local x,y,w,h=grid:getMinX(),grid:getMinY(),grid:getWidth(),grid:getHeight()
        if not x or not y or not w or not h then return end
        assert(w>0 and h>0 and w*h<=4096,'invalid private map extent')
        map.minX,map.minY,map.width,map.height=x,y,w,h
        for dy=0,h-1 do for dx=0,w-1 do getRegion(map,x+dx,y+dy,true) end end
        map.rebuild=true
        return map
    end
    function root:stop()
        local owners={}
        for owner,map in pairs(maps) do
if self==root or self==map then owners[#owners+1]=owner end
        end
        for _,owner in ipairs(owners) do api.disposePathMap(owner) end
    end
    function root:cancelRequest(actor)
        if not privateMover(actor) then return end
        for _,map in pairs(maps) do
if self==root or self==map then
    local old=map.requestMap[actor]
    if old then old.cancel=true map.requestMap[actor]=nil end
end
        end
    end
    function root:addRequest(callback,actor,x,y,z,u,v,w)
        if not privateMover(actor) or not callback or type(callback.Succeeded)~='function'
or type(callback.Failed)~='function' then return end
        local map=pathMap(actor:getCell(),true)
        if not map or self~=root and self~=map or map.requestCount>=512 then return end
        self:cancelRequest(actor)
        local request=PathFindRequest.alloc():init(callback,actor,x,y,z,u,v,w)
        flight[request]={map=map,actor=actor,callback=callback}
        map.requestMap[actor]=request
        map.requestCount=map.requestCount+1
        map.requestTaskQueue:add(task.alloc():init(map,request))
        return request
    end
    local function valid(map,request)
        local state=flight[request]
        return state and state.map==map and request.mover==state.actor and state.callback==request.finder
and map.requestMap[state.actor]==request and not request.cancel and privateMover(state.actor)
and maps[state.actor:getCell()]==map
    end
    local function selectShortest(map,request,solve)
        local extra=request.targetXyz
        if extra:isEmpty() then return end
        assert(extra:size()<=384 and extra:size()%3==0,'invalid alternative path targets')
        local best=Path.new()
        best:copyFrom(request.path)
        local length=best:isEmpty() and math.huge or best:length()
        local x,y,z=request.targetX,request.targetY,request.targetZ
        for i=0,extra:size()-1,3 do
request.targetX,request.targetY,request.targetZ=extra:get(i),extra:get(i+1),extra:get(i+2)
if solve(map,request,false) and not request.path:isEmpty() then
    local distance=request.path:length()
    if distance<length then
        best:copyFrom(request.path)
        x,y,z=request.targetX,request.targetY,request.targetZ
        length=distance
    end
end
        end
        request.targetX,request.targetY,request.targetZ=x,y,z
        request.path:copyFrom(best)
    end
    local function search(map,request)
        if flight[request].native then
map.nativeWorker:findPath(request)
if not request.targetXyz:isEmpty() then map.nativeWorker:findShortestPathOfMultiple(request) end
        else
map:findPathHighLevelThenLowLevel(request,false)
selectShortest(map,request,root.findPathHighLevelThenLowLevel)
        end
    end
    local function run(map)
        if map.stopped or map.searching or map.inCorridor then return end
        if map.nativeWorker then map.nativeWorker:stage() end
        for i=0,map.requestTaskQueue:size()-1 do
local t=map.requestTaskQueue:get(i)
t:execute()
t:release()
        end
        map.requestTaskQueue:clear()
        if map.rebuild then
map:createVisibilityGraphs()
map.rebuild=false
map.epochCount=map.epochCount+1
        end
        local remaining=2
        while remaining>0 and not map.requests:isEmpty() do
local request=map.requests:removeFirst()
if valid(map,request) then
    local ok=api.protectedCall(search,map,request)
    if not ok then request.path:clear() end
    remaining=remaining-1
end
map.requestToMain:add(request)
        end
    end
    local function publish(map)
        if map.publishing or map.stopped then return end
        map.publishing=true
        local outputs=map.requestToMain
        local left=outputs:size()
        while left>0 and not outputs:isEmpty() and not map.stopped do
local request=outputs:remove(0)
local state=flight[request]
local notify=valid(map,request)
local path
if notify and not request.path:isEmpty() then
    path=Path.new()
    path:copyFrom(request.path)
end
retire(map,request)
if notify then
    local ok,err
    if path then ok,err=api.protectedCall(state.callback.Succeeded,state.callback,path,state.actor)
    else ok,err=api.protectedCall(state.callback.Failed,state.callback,state.actor) end
    if not ok then map.publishing=false error(err) end
end
left=left-1
        end
        map.publishing=false
    end
    function root:updateMain()
        if self==root then api.updatePathVehicles() else api.updatePathVehicles(self) end
        local selected={}
        for _,map in pairs(maps) do if self==root or self==map then selected[#selected+1]=map end end
        for _,map in ipairs(selected) do publish(map) end
    end
local N=PathfindNative
    local service=N.instance
    local requestType,submit,thread={},{},{}
    N.PathFindRequest,N.PathRequestTask,N.RequestQueue,N.PathfindNativeThread=requestType,submit,queue,thread
    PathfindNativeThread=thread
    pooled(requestType,function(r)
        r.path,r.targetXyz,r.knownBlockedEdges=Path.new(),ArrayList.new(),ArrayList.new()
        r.allowedChunkLevels,r.allowedStaircases=ArrayList.new(),ArrayList.new()
        r.allowedLevelTransitions=r.allowedStaircases
    end,function(r)
        r.finder,r.mover,r.doNotRelease=nil,nil,false
        r.allowedStaircases:clear()
        r.allowedChunkLevels:clear()
    end)
    local releaseRequest=requestType.release
    function requestType:release()
        if flight[self] then self.cancel=true return end
        releaseRequest(self)
    end
    function requestType:init(callback,actor,x,y,z,u,v,w,avoid)
        assert(privateMover(actor) and not flight[self] and not self.pooled,'invalid path mover')
        self.finder,self.mover=callback,actor
        self.canCrawl,self.crawling,self.ignoreCrawlCost,self.canThump=false,false,false,false
        self.canClimbFences,self.canClimbTallFences,self.avoidFarmingPlants=false,false,avoid==true
        self.hasTarget,self.canBend,self.cancel=false,false,false
        if api.isDetachedAnimal(actor) then
self.canThump=actor:shouldBreakObstaclesDuringPathfinding()
self.canClimbFences=actor:canClimbFences()
        elseif api.isPreviewZombie(actor) then
self.crawling=actor:isCrawling()
self.canCrawl=self.crawling or actor:isCanCrawlUnderVehicle()
self.ignoreCrawlCost=self.crawling and not actor:isCanWalk()
self.canThump=true
self.hasTarget=actor:getTarget()~=nil or actor:isMovingToPlayerSound()
self.canBend=BentFences.getInstance():isEnabled()
        elseif api.isPreviewPlayer(actor) then
local easy=getSandboxOptions():getOptionByName('EasyClimbing')
self.canClimbTallFences=easy and easy:getValue() or actor:getClimbingFailChanceFloat()>=1
        end
        self.minLevel,self.maxLevel=0,63
        self.allowedChunkLevels:clear()
        self.allowedStaircases:clear()
        self.startX,self.startY,self.startZ=float(x),float(y),float(z)
        self.targetX,self.targetY,self.targetZ=float(u),float(v),float(w)
        self.targetXyz:clear()
        self.path:clear()
        return self
    end
    pooled(submit,function(t) t.queueNumber=0 end,function(t) t.request=nil end)
    function submit:init(request)
        self.request=request
        local actor=request.mover
        self.queueNumber=api.isPreviewPlayer(actor) and not api.isDetachedAnimal(actor) and 1
or api.isPreviewZombie(actor) and actor:getTarget() and 2 or 3
        return self
    end
    function submit:execute()
        local entry=flight[self.request]
        if entry then entry.map.nativeWorker:addRequest(self.request,self.queueNumber) end
    end
    function thread:addRequest(request,number)
        local list=number==1 and self.requests.playerQ or number==2 and self.requests.aggroZombieQ or self.requests.otherQ
        list:add(request)
    end
    local function requestBytes(r,render)
        local b=api.entityBuffer(47)
        b:putFloat(r.startX):putFloat(r.startY):putFloat(r.startZ+32)
        b:putFloat(r.targetX):putFloat(r.targetY):putFloat(r.targetZ+32)
        local actor=r.mover
        local player=api.isPreviewPlayer(actor) and not api.isDetachedAnimal(actor)
        b:putInt(player and 1 or api.isPreviewZombie(actor) and 2 or 0)
        b:put(player and actor:isNpc() and 1 or 0)
        for _,name in ipairs({'canCrawl','crawling','ignoreCrawlCost','canThump','canClimbFences','hasTarget','canBend'}) do
b:put(r[name] and 1 or 0)
        end
        b:putInt(r.minLevel):putInt(r.maxLevel):put(render and 1 or 0)
        b:put(r.canClimbTallFences and 1 or 0):put(r.avoidFarmingPlants and 1 or 0)
        return b:flip()
    end
    function service:findPath(request,output,render)
        output:clear()
        if not privateMover(request.mover) or request.cancel or request.pooled then return 0 end
        local map=pathMap(request.mover:getCell(),false)
        if not map then return 0 end
        self.requestBb=requestBytes(request,render)
        local lo,hi=request.minLevel,request.maxLevel
        local found=map:findPathHighLevelThenLowLevel(request,render)
        request.minLevel,request.maxLevel=lo,hi
        local path=request.path
        if not found or path:isEmpty() or path:size()>32767 or 2+16*path:size()>output:remaining() then return 0 end
        output:putShort(path:size())
        for i=0,path:size()-1 do
local p=path:getNode(i)
output:putFloat(p.x):putFloat(p.y):putFloat(p.z+32):putInt(p.flags or 0)
        end
        output:flip()
        return 1
    end
    function thread:findPath(request)
        local b=self.pathBb
        local result=service:findPath(request,b,request.doNotRelease)
        local path=request.path
        path:clear()
        if result~=1 then return false end
        local n=b:getShort()
        assert(n>=0 and b:remaining()==16*n,'invalid path result')
        for i=1,n do
local x,y,z,flags=b:getFloat(),b:getFloat(),b:getFloat(),b:getInt()
path:addNode(x,y,float(z-32),flags)
        end
        if n==1 then
local first=path:getNode(0)
path:addNode(first.x,first.y,first.z)
        end
        return path:size()>=2
    end
    function thread:findShortestPathOfMultiple(request)
        selectShortest(self,request,thread.findPath)
    end
    function service:addRequest(callback,actor,x,y,z,u,v,w,avoid)
        if not privateMover(actor) or not callback or type(callback.Succeeded)~='function'
or type(callback.Failed)~='function' then return end
        local owner=actor:getCell()
        local map=pathMap(owner,true)
        if not map or map.requestCount>=512 then return end
        local worker=map.nativeWorker or self:init(api.terrainGrid(owner))
        if not worker or worker.stop then return end
        self:cancelRequest(actor)
        local request=requestType.alloc():init(callback,actor,x,y,z,u,v,w,avoid)
        flight[request]={map=map,actor=actor,callback=callback,native=true}
        map.requestMap[actor]=request
        map.requestCount=map.requestCount+1
        worker.requestTaskQueue:add(submit.alloc():init(request))
        worker:wake()
        return request
    end
    function service:cancelRequest(actor) root:cancelRequest(actor) end
-- A script tick is the cooperative wake point. Keep each worker's
    -- submissions, return queue and path buffer with its owning cell.
    function thread.new(map,owner)
        return setmetatable({map=map,owner=owner,stop=false,signalled=false,pathBb=api.entityBuffer(3072),
chunkTaskQueue=ArrayList.new(),squareTaskQueue=ArrayList.new(),vehicleTaskQueue=ArrayList.new(),
requestTaskQueue=map.requestTaskQueue,taskReturnQueue=ArrayList.new(),requests=map.requests,
requestMap=map.requestMap,requestToMain=map.requestToMain},{__index=thread,__metatable=false})
    end
    function thread:wake() self.signalled=true end
    function thread:shouldWait()
        return not self.stop and self.chunkTaskQueue:isEmpty() and self.squareTaskQueue:isEmpty()
and self.vehicleTaskQueue:isEmpty() and self.requestTaskQueue:isEmpty() and self.requests:isEmpty()
    end
    function thread:stopThread()
        self.stop=true
        self:wake()
    end
    local function returnTasks(list)
        for i=0,list:size()-1 do list:get(i):release() end
        list:clear()
    end
    function thread:cleanup()
        self:stopThread()
        returnTasks(self.chunkTaskQueue)
        returnTasks(self.squareTaskQueue)
        returnTasks(self.vehicleTaskQueue)
        returnTasks(self.taskReturnQueue)
        if self.map.nativeWorker==self then
api.disposePathRequests(self.map)
self.map.nativeWorker=nil
        end
        if thread.instance==self then thread.instance=nil end
    end
    function thread:stage()
        local function consume(list,limit)
local n=0
while not list:isEmpty() do
    local t=list:remove(0)
    self.taskReturnQueue:add(t)
    t:execute()
    if limit and t.execute==N.ChunkUpdateTask.execute then
        n=n+1
        if n>=limit then return end
    end
end
        end
        consume(self.chunkTaskQueue,10)
        consume(self.squareTaskQueue)
        consume(self.vehicleTaskQueue)
        consume(self.requestTaskQueue)
    end
    function thread:updateThread()
        if not self.stop and self.map.nativeWorker==self then run(self.map) end
    end
    function thread:runInner()
        if self.stop or not self.signalled and self:shouldWait() and not self.map.rebuild then return end
        self.signalled=false
        self:updateThread()
    end
    function service:init(grid)
        local owner=api.terrainOwner(grid)
        if not owner then return end
        local map=pathMap(owner,true)
        if not map.nativeWorker then
root.init(map,grid)
map.nativeWorker=thread.new(map,owner)
        end
        thread.instance=map.nativeWorker
        return map.nativeWorker
    end
    function service:stop()
        local owners={}
        for owner,map in pairs(maps) do if map.nativeWorker then owners[#owners+1]=owner end end
        for _,owner in ipairs(owners) do api.disposePathMap(owner) end
        thread.instance,self.requestBb=nil,nil
    end
    function service:updateMain()
        local selected={}
        for _,map in pairs(maps) do if map.nativeWorker then selected[#selected+1]=map end end
        for _,map in ipairs(selected) do
if map.nativeWorker and not map.stopped then
    returnTasks(map.nativeWorker.taskReturnQueue)
    map:updateMain()
end
        end
    end
    N.useNativeCode=false
    function service:checkUseNativeCode()
        local enabled=DebugOptions.instance.pathfindUseNativeCode:getValue()
        if enabled==N.useNativeCode then return end
        local owners={}
        for cell in pairs(maps) do owners[#owners+1]=cell end
        N.useNativeCode=enabled
        for _,owner in ipairs(owners) do
local map=maps[owner]
if map and (map.nativeWorker~=nil)~=enabled then
    local chunks=api.activePathChunks(owner)
    api.disposePathMap(owner)
    local grid=api.terrainGrid(owner)
    if enabled then self:init(grid) else root:init(grid) end
    for _,ch in ipairs(chunks) do
        if intersects(ch.loadedBits,2) then ch.loadedBits=ch.loadedBits-2 end
        root:addChunkToWorld(ch)
    end
    api.updatePathVehicles(maps[owner])
end
        end
    end
    function root:updateThread()
        for _,map in pairs(maps) do
if self==root or self==map then
    if map.nativeWorker then map.nativeWorker:runInner() else run(map) end
end
        end
    end
    function api.advancePathRequests()
        service:checkUseNativeCode()
        service:updateMain()
        local selected={}
        for _,map in pairs(maps) do if not map.nativeWorker then selected[#selected+1]=map end end
        for _,map in ipairs(selected) do if not map.stopped then map:updateMain() end end
        root:updateThread()
    end
end
-- Flood-fill uses packed local coordinates so disconnected world areas
-- do not require a dense buffer spanning all registered cells.
do
    local connected={}
    PolygonalMap2.ConnectedRegions=connected
    local order={dir.W,dir.N,dir.E,dir.S}
    function connected.new(map)
        return setmetatable({map=map or root,doneChunks=HashSet.new(),visited=BooleanGrid.new(0,0),
minX=0,minY=0,maxX=0,maxY=0,minimumX=0,minimumY=0,width=0,height=0,
stack={},stackLen=0,choices={},choicesLen=0},{__index=connected,__metatable=false})
    end
    function connected:findAdjacentChunks(start,y)
        if y~=nil then
self.doneChunks:clear()
self.minX,self.minY,self.maxX,self.maxY=2147483647,2147483647,-2147483648,-2147483648
start=self.map:getChunkFromSquarePos(start,y)
        end
        if not start then return end
        local stack={start}
        local map=start.map or self.map
        while #stack>0 do
local c=table.remove(stack)
if self.doneChunks:add(c) then
    self.minX,self.maxX=math.min(self.minX,c.wx),math.max(self.maxX,c.wx)
    self.minY,self.maxY=math.min(self.minY,c.wy),math.max(self.maxY,c.wy)
    for i=4,1,-1 do
        local d=order[i]
        local next=map:getChunkFromChunkPos(c.wx+d:dx(),c.wy+d:dy())
        if next and not self.doneChunks:contains(next) then stack[#stack+1]=next end
    end
end
        end
    end
    function connected:gridX(x) return x-self.minimumX end
    function connected:gridY(y) return y-self.minimumY end
    local function pack(self,x,y)
        local u,v=self:gridX(x),self:gridY(y)
        if u>=0 and v>=0 and u<self.width and v<self.height then return u+v*65536 end
    end
    function connected:push(x,y)
        local value=pack(self,x,y)
        if not value or self.stackLen>=self.width*self.height then return false end
        self.stackLen=self.stackLen+1
        self.stack[self.stackLen]=value
        return true
    end
    function connected:pop()
        if self.stackLen==0 then return -1 end
        local value=self.stack[self.stackLen]
        self.stack[self.stackLen]=nil
        self.stackLen=self.stackLen-1
        return value
    end
    function connected:visit(x,y)
        local value=pack(self,x,y)
        if not value or self.choicesLen>=self.width*self.height then return false end
        self.choicesLen=self.choicesLen+1
        self.choices[self.choicesLen]=value
        self.visited:setValue(self:gridX(x),self:gridY(y),true)
        return true
    end
    function connected:isBlocked(a,b,between)
        local x,y=b.x-a.x,b.y-a.y
        assert(a~=b and math.abs(x)<=1 and math.abs(y)<=1 and a.z==b.z and a.map==b.map,'not adjacent')
        if b:isReallySolid() or not b:has(1016) then return true end
        if y<0 and a:has(64) or x<0 and a:has(8) or y>0 and x==0 and b:has(64)
or x>0 and y==0 and b:has(8) then return true end
        if x~=0 and (a:has(448) or b:has(448)) or y~=0 and (a:has(56) or b:has(56)) then return true end
        local diagonal=x~=0 and y~=0
        if y~=0 then
local side=y<0 and a or b
if side:has(4) and (diagonal or between or not side:has(16384)) then return true end
        end
        if x~=0 then
local side=x<0 and a or b
if side:has(2) and (diagonal or between or not side:has(8192)) then return true end
        end
        if not diagonal then return false end
        local map=a.map or self.map
        local p,q=map:getSquare(a.x,b.y,a.z),map:getSquare(b.x,a.y,a.z)
        if p and q and (x==1 and y==1 and p:has(4096) and q:has(2048)
or x==-1 and y==-1 and p:has(2048) and q:has(4096)) then return true end
        if p and (self:isBlocked(a,p,true) or self:isBlocked(b,p,true)) then return true end
        return q~=nil and (self:isBlocked(a,q,true) or self:isBlocked(b,q,true))
    end
    function connected:shouldVisit(x,y,u,v)
        if not pack(self,u,v) or self.visited:getValue(self:gridX(u),self:gridY(v)) then return false end
        local a=self.map:getSquare(x,y,self.level or 0)
        local b=a and (a.map or self.map):getSquare(u,v,a.z)
        return b~=nil and not self:isBlocked(a,b,false)
    end
    function connected:floodFill(x,y)
        self:findAdjacentChunks(x,y)
        self.stack,self.choices,self.stackLen,self.choicesLen={},{},0,0
        local w,h=math.max(0,self.maxX-self.minX+1)*8,math.max(0,self.maxY-self.minY+1)*8
        assert(w<65536 and h<65536 and w*h<=16777216,'invalid connected area')
        self.width,self.height=w,h
        self.minimumX,self.minimumY=self.minX*8,self.minY*8
        self.visited=BooleanGrid.new(w,h)
        if not self:push(x,y) then return end
        local function extend(x,y,dx,span)
local u=x+dx
if not self:shouldVisit(x,y,u,y) then return false end
if not span or not self:shouldVisit(u,y,u,y-1) then
    if not self:push(u,y) then return nil end
end
return true
        end
        while self.stackLen>0 do
local packed=self:pop()
local u,v=self.minimumX+packed%65536,self.minimumY+math.floor(packed/65536)
if not self.visited:getValue(self:gridX(u),self:gridY(v)) then
    while self:shouldVisit(u,v,u,v-1) do v=v-1 end
    local left,right=false,false
    repeat
        if not self:visit(u,v) then return end
        left,right=extend(u,v,-1,left),extend(u,v,1,right)
        if left==nil or right==nil then return end
        v=v+1
    until not self:shouldVisit(u,v-1,u,v)
end
        end
    end
end
-- BorderFinder classifies each neighboring square using the stream's
-- collision matrix. More enclosed areas are visited before open terrain.
do
    local directions=api.enumClass('zombie.pathfind.extra.Direction')
    local status=api.enumClass('zombie.pathfind.extra.BorderStatus')
    local position,border={},{}
    PolygonalMap2.BorderFinder,PolygonalMap2.Position=border,position
    border.Direction,border.BorderStatus=directions,status
    local directionsList=directions.values()
    local function delta(d,x,y,z)
        function d:x() return x end
        function d:y() return y end
        function d:z() return z end
        function d:move(c) return SquareCoord.new(c:x()+x,c:y()+y,c:z()+z) end
    end
    delta(directions.NORTH,0,-1,0)
    delta(directions.SOUTH,0,1,0)
    delta(directions.WEST,-1,0,0)
    delta(directions.EAST,1,0,0)
    delta(directions.NORTH_WEST,-1,-1,0)
    delta(directions.NORTH_EAST,1,-1,0)
    delta(directions.SOUTH_WEST,-1,1,0)
    delta(directions.SOUTH_EAST,1,1,0)
    function directions.move(coords,d) return d:move(coords) end
    function api.initBorderStatuses()
        status.NO_WALLS=HashMap.new()
        for _,d in ipairs(directionsList) do status.NO_WALLS:put(d,status.OPEN) end
    end
    local posMT={__index=position,__metatable=false}
    function position.new(c,d,distance,tick,walls)
        return setmetatable({c,d,distance,tick,walls},posMT)
    end
    function position:coords() return self[1] end
    function position:direction() return self[2] end
    function position:distance() return self[3] end
    function position:tick() return self[4] end
    function position:walls() return self[5] end
    function position:x() return self[1]:x() end
    function position:y() return self[1]:y() end
    function position:z() return self[1]:z() end
    function position:manhattan(c) return math.abs(self:x()-c:x())+math.abs(self:y()-c:y()) end
    function position:isWall(d) return self[5]:get(d) end
    function position:equals(other)
        if type(other)~='table' or other.coords~=position.coords or not self[1]:equals(other[1])
or self[2]~=other[2] or self[3]~=other[3] or self[4]~=other[4] or self[5]:size()~=other[5]:size() then return false end
        for _,d in ipairs(directionsList) do
if self:isWall(d)~=other:isWall(d) or self[5]:containsKey(d)~=other[5]:containsKey(d) then return false end
        end
        return true
    end
    local function wrap(n) return (n+2147483648)%4294967296-2147483648 end
    function position:hashCode()
        local hash=wrap(self[1]:hashCode()*31+self[2]:ordinal())
        hash=wrap(wrap(hash*31+self[3])*31+self[4])
        local walls=0
        for _,d in ipairs(directionsList) do
local value=self:isWall(d)
if value then
    local left,right=d:ordinal(),value:ordinal()
    for i=0,2 do
        if left%2~=right%2 then walls=walls+2^i end
        left,right=math.floor(left/2),math.floor(right/2)
    end
end
        end
        return wrap(hash*31+walls)
    end
    function position:toString()
        local lines={}
        for _,d in ipairs(directionsList) do
local wall=self:isWall(d)
if wall then lines[#lines+1]=d:name()..'='..wall:name() end
        end
        return string.format('Position[coords=%s, direction=%s, distance=%d, tick=%d, walls={%s}]',
self[1]:toString(),self[2]:name(),self[3],self[4],table.concat(lines,', '))
    end
    posMT.__eq,posMT.__tostring=position.equals,position.toString
    local function identity(c) return string.format('%d,%d,%d',c:x(),c:y(),c:z()) end
    local function pathTable()
        local list,ids=HashMap.new(),{}
        local get,put,contains,remove,clear=list.get,list.put,list.containsKey,list.remove,list.clear
        function list:get(c) return get(self,ids[identity(c)] or c) end
        function list:containsKey(c) return contains(self,ids[identity(c)] or c) end
        function list:put(c,v)
local k=identity(c)
ids[k]=ids[k] or c
return put(self,ids[k],v)
        end
        function list:remove(c)
local k=identity(c)
local entry=ids[k]
ids[k]=nil
return remove(self,entry or c)
        end
        function list:clear() ids={} clear(self) end
        return list
    end
    local function queues()
        local q={[0]={}}
        for i=1,8 do q[i]={first=1,last=0} end
        return q
    end
    function border.new(x,y,z,range,world)
        local c=SquareCoord.new(x,y,z)
        local owner=world.currentCell or world:getCell()
        assert(api.scratchCell(owner) or owner==api.cell,'unknown border map')
        return setmetatable({coordinates=c,world=world,owner=owner,maxRange=range,tick=0,maxDistance=0,running=true,
player=position.new(c,directions.NORTH,0,0,HashMap.new()),found={},parsed=queues(),path=pathTable()},
{__index=border,__metatable=false})
    end
    function border:getPath() return self.path end
    local function squareAt(self,c) return self.owner:getGridSquare(c:x(),c:y(),c:z()) end
    local function wall(sq,north)
        if not sq then return true end
        local flags=sq:getProperties()
        return flags:has(north and f.collideN or f.collideW) or flags:has(north and f.doorN or f.doorW)
    end
    function border:hasWall(sq,d)
        if d==directions.NORTH and wall(sq,true) or d==directions.WEST and wall(sq,false) then return status.WALL end
        local c=d:move(sq:getCoords())
        if d==directions.SOUTH and wall(squareAt(self,c),true)
or d==directions.EAST and wall(squareAt(self,c),false) then return status.WALL end
        if math.abs(c:x()-self.player:x())>self.maxRange or math.abs(c:y()-self.player:y())>self.maxRange then
return status.OUT_OF_RANGE
        end
        return sq:getCollideMatrix(d:x(),d:y(),d:z()) and status.WALL or status.OPEN
    end
    function border:oneStep()
        local sq=squareAt(self,self.coordinates)
        if not sq then self.running=false return end
        for _,d in ipairs(directionsList) do
local c=d:move(self.coordinates)
local k=identity(c)
local inner=squareAt(self,c)
if not self.found[k] and inner and self:hasWall(sq,d)==status.OPEN then
    local walls,total=HashMap.new(),0
    for _,other in ipairs(directionsList) do
        local value=self:hasWall(inner,other)
        walls:put(other,value)
        if value~=status.OPEN then total=total+1 end
    end
    local q=self.parsed[total]
    local item=position.new(c,d,self.player:manhattan(c),self.tick,walls)
    if total==0 then api.pathPriorityPush(q,{score=-item:distance(),node=item})
    else q.last=q.last+1 q[q.last]=item end
    self.found[k]=true
end
        end
        for i=8,0,-1 do
local q=self.parsed[i]
local value
if i==0 then
    if #q>0 then value=api.pathPriorityPop(q).node end
elseif q.first<=q.last then
    value=q[q.first]
    q[q.first]=nil
    q.first=q.first+1
end
if value then
    if i==0 and value:distance()<self.maxDistance then self.running=false end
    self.maxDistance=math.max(self.maxDistance,value:distance())
    self.coordinates=value:coords()
    self.path:put(self.coordinates,value)
    return
end
        end
        -- An isolated or partly loaded square can exhaust all queues.
        self.running=false
    end
    function border:run()
        self.found,self.parsed={},queues()
        self.path:clear()
        while self.running do self:oneStep() self.tick=self.tick+1 end
    end
end
-- The native-code task records are staged in VM-owned byte buffers. Their
-- consumer shares the private CPU geometry; no library or host thread is used.
do
    local N,service=PathfindNative,PathfindNative.instance
    local writer,erase={},{}
    N.ChunkUpdateTask,N.ChunkRemoveTask=writer,erase
    local function unlink(task)
        task.owner,task.chunk=nil,nil
        if task.bb and task.bb:capacity()>4096 then task.bb=nil end
    end
    pooled(writer,function(t) t.wx,t.wy,t.loadId=0,0,0 end,unlink)
    pooled(erase,function(t) t.wx,t.wy=0,0 end,unlink)
    function writer.bufferSize(n) return math.floor((n+255)/256)*256 end
    function writer.ensureCapacity(b,n)
        if n then
if b and b:capacity()>=n then return b end
return api.entityBuffer(writer.bufferSize(n))
        end
        if not b then return api.entityBuffer(256) end
        if b:capacity()-b:position()>=256 then return b end
        local dst=writer.ensureCapacity(nil,b:position()+256)
        dst:put(api.bufferCursor(b):flip())
        return dst
    end
    function erase:init(ch)
        self.owner,self.wx,self.wy=api.terrainCell(ch),ch.wx,ch.wy
        self.loadId=api.pathChunkID(ch,false)
        return self
    end
    function erase:execute()
        local map=maps[self.owner]
        if not map then return end
        local region=map:getCellFromChunkPos(self.wx,self.wy)
        local old=region and region:getChunkFromChunkPos(self.wx,self.wy)
        if old and (not old.loadId or old.loadId==self.loadId) then
region:removeChunk(self.wx,self.wy)
map.rebuild,map.epochCount=true,map.epochCount+1
        end
    end
    function writer:init(ch)
        erase.init(self,ch)
        self.chunk,self.loadId=ch,assert(api.pathChunkID(ch,true),'unloaded private path chunk')
        local lo,hi=ch:getMinLevel(),ch:getMaxLevel()
        local b=writer.ensureCapacity(self.bb,10+640*(hi-lo+1))
        b:clear()
        b:putInt(lo+32):putInt(hi+32)
        local slopes,n=writer.ensureCapacity(nil),0
        for z=lo,hi do
for y=0,7 do for x=0,7 do
    local sq=ch:getGridSquare(x,y,z)
    b:putLong(sq and native.getBits(sq) or 0):putShort(sq and native.getCost(sq) or 0)
    local d=sq and sq:getSlopedSurfaceDirection()
    if d then
        slopes=writer.ensureCapacity(slopes)
        slopes:put(x):put(y):put(z+32):put(d:ordinal())
        slopes:putFloat(sq:getSlopedSurfaceHeightMin()):putFloat(sq:getSlopedSurfaceHeightMax())
        n=n+1
    end
end end
        end
        b:putShort(n)
        if n>0 then
local need=b:position()+slopes:position()
if need>b:capacity() then
    local resized=writer.ensureCapacity(nil,need)
    resized:put(b:flip())
    b=resized
end
b:put(slopes:flip())
        end
        self.bb=b:flip()
        return self
    end
    local function decode(task,b)
        local lo,hi=b:getInt(),b:getInt()
        assert(lo>=0 and lo<=hi and hi<64 and b:remaining()>=640*(hi-lo+1)+2,'invalid path chunk layers')
        task:setMinMaxLevel(lo,hi)
        for _,layer in ipairs(task.levels) do
purge(layer)
for y=1,8 do for x=1,8 do
    layer.data[x][y],layer.cost[x][y]=b:getLong(),b:getShort()
end end
        end
        local n=b:getShort()
        assert(n>=0 and n<=64*(hi-lo+1) and b:remaining()==12*n,'invalid slope count')
        for i=1,n do
local x,y,z,d=b:get(),b:get(),b:get(),b:get()
assert(x>=0 and x<8 and y>=0 and y<8 and z>=lo and z<=hi and d>=0 and d<8,'invalid path slope')
local value=slope.alloc()
value.x,value.y,value.direction=x,y,dir.fromIndex(d)
value.heightMin,value.heightMax=b:getFloat(),b:getFloat()
task.levels[z-lo+1].slopedSurfaces:add(value)
        end
        task:execute()
    end
    function writer:execute()
        local map=maps[self.owner]
        if not map or self.owner:getChunk(self.wx,self.wy)~=self.chunk
or api.pathChunkID(self.chunk,false)~=self.loadId then return end
        local task=update.alloc()
        task.map,task.wx,task.wy=map,self.wx,self.wy
        local ok,message=api.protectedCall(decode,task,api.bufferCursor(self.bb))
        task:release()
        if not ok then error(message) end
        local dest=map:getChunkFromChunkPos(self.wx,self.wy)
        if dest then dest.loadId=self.loadId end
        map.rebuild=true
    end
    function native:execute()
        local map=self.map
        local dest=map and map:getChunkFromSquarePos(self.x,self.y)
        if not dest or dest.loadId~=self.loadId then return end
        local entry={x=self.x,y=self.y,z=self.z,bits=self.bits,cost=self.cost,map=map}
        if self.slopedSurfaceDirection then
entry.slopedSurface={direction=self.slopedSurfaceDirection,heightMin=self.slopedSurfaceHeightMin,
    heightMax=self.slopedSurfaceHeightMax}
        end
        legacy.execute(entry)
    end
    local function submit(map,list,task)
        local worker=map.nativeWorker
        if worker and not worker.stop then
assert(worker[list]:size()<4096,'too many private path tasks')
worker[list]:add(task)
worker:wake()
        else
task:execute()
task:release()
        end
    end
local state,addVehicle,moveVehicle,removeVehicle={},{},{},{}
    N.VehicleState,N.VehicleAddTask,N.VehicleUpdateTask,N.VehicleRemoveTask=state,addVehicle,moveVehicle,removeVehicle
    pooled(state,function(s)
        s.poly=VehiclePoly.new()
        s.polyPlusRadius=s.poly
    end,function(s) s.vehicle,s.registered=nil,false end)
    function state:init(v)
        self.vehicle=v
        self.poly:init(v:getPolyPlusRadius())
        return self
    end
    function state:check()
        local poly=self.vehicle:getPolyPlusRadius()
        if self.poly:isEqual(poly) then return false end
        self.poly:init(poly)
        return true
    end
    local function unbind(t) t.vehicle,t.map,t.bb=nil,nil,nil end
    local function capture(t,v,map)
        t.vehicle,t.vehicleId=v,v:getId()
        assert(t.vehicleId and t.vehicleId~=-1,'unassigned private vehicle')
        if not map then
local sq=v:getSquare()
map=sq and pathMap(sq:getCell(),false)
        end
        t.map=map
        return t
    end
    pooled(removeVehicle,function(t) t.vehicleId=-1 end,unbind)
    removeVehicle.init=capture
    local function invalidate(map,old,new)
        if not map.collideWithObstaclesPoly then return end
        local function world(poly)
if not poly then return end
local copy=VehiclePoly.new():init(poly)
copy.z=copy.z-32
return copy
        end
        map.collideWithObstaclesPoly:vehicleMoved(world(old),world(new))
    end
    function removeVehicle:execute()
        local map,v=self.map,self.vehicle
        if not map or map.stopped then return end
        local previous=map.vehicleMap[v]
        if not previous then return end
        invalidate(map,previous.polyPlusRadius,nil)
        map.vehicleMap[v]=nil
        map.vehicles:remove(previous)
        previous:release()
        map.rebuild=true
    end
    local function readPoly(b,out)
        for i=1,4 do
local x,y=b:getFloat(),b:getFloat()
out['x'..i],out['y'..i]=x,y
out.borders[i-1]:set(x,y)
        end
        out.z=b:getFloat()
    end
    local function vehicleTask(class,create)
        pooled(class,function(t) t.vehicleId=-1 end,unbind)
        function class:init(v,map)
capture(self,v,map)
local b=api.entityBuffer(256)
b:putInt(self.vehicleId)
v:getPoly():toByteBuffer(b)
v:getPolyPlusRadius():toByteBuffer(b)
b:putFloat(v:getUpVectorDot())
local offsets=v:getScript():getCrawlOffsets()
assert(offsets:size()<=43,'too many crawl offsets')
b:put(offsets:size())
for i=0,offsets:size()-1 do b:putFloat(offsets:get(i)) end
self.bb=b
return self
        end
        function class:execute()
local v,map=self.vehicle,self.map
if not map or map.stopped or v:getId()~=self.vehicleId then return end
local previous=map.vehicleMap[v]
if not create and not previous then return end
local b=api.bufferCursor(self.bb):flip()
assert(b:getInt()==self.vehicleId,'vehicle path id changed')
local poly,expanded=VehiclePoly.new(),VehiclePoly.new()
readPoly(b,poly)
readPoly(b,expanded)
local up,n=b:getFloat(),b:get()
assert(n>=0 and b:remaining()==4*n,'invalid path vehicle data')
local offsets={}
for i=1,n do offsets[i]=b:getFloat() end
invalidate(map,previous and previous.polyPlusRadius,expanded)
local dst=previous or collisionGeometry.vehicle.alloc()
dst.poly:init(poly)
dst.polyPlusRadius:init(expanded)
dst.upVectorDot=up
dst.crawlOffsets:clear()
for i=1,n do dst.crawlOffsets:add(offsets[i]) end
if not previous then
    map.vehicles:add(dst)
    map.vehicleMap[v]=dst
end
map.rebuild=true
        end
    end
    vehicleTask(addVehicle,true)
    vehicleTask(moveVehicle,false)
    local function vehicleMap(v,create)
        local sq=v and v.getSquare and v:getSquare()
        if not api.scratchSquare(sq) then return end
        local owner=sq:getCell()
        if api.soundPreviewVehicle(v,owner) and v:getScript() and v:getId() and v:getId()~=-1 then return pathMap(owner,create) end
    end
    function service:addVehicle(v)
        local map=vehicleMap(v,true)
        if not map then return end
        local t=addVehicle.alloc():init(v,map)
        local old=map.vehicleState[v]
        if old and old.check~=state.check then old:release() old=nil end
        map.vehicleState[v]=(old or state.alloc()):init(v)
        submit(map,'vehicleTaskQueue',t)
    end
    function service:updateVehicle(v)
        local map=vehicleMap(v,false)
        if map and map.vehicleState[v] then submit(map,'vehicleTaskQueue',moveVehicle.alloc():init(v,map)) end
    end
    function service:removeVehicle(v)
        for _,map in pairs(maps) do
local old=map.vehicleState[v]
if old then
    old:release()
    map.vehicleState[v]=nil
    if v:getId() and v:getId()~=-1 then submit(map,'vehicleTaskQueue',removeVehicle.alloc():init(v,map))
    else removeVehicle.execute({map=map,vehicle=v}) end
end
        end
    end
    function api.refreshNativeVehicles(owner,map)
        local list=owner:getVehicles()
        local it=list:iterator()
        while it:hasNext() do
local v=it:next()
if vehicleMap(v,false)==map then
    local old=map.vehicleState[v]
    if not old or old.check~=state.check then service:addVehicle(v)
    elseif old:check() then service:updateVehicle(v) end
    map.vehicleState[v].registered=true
end
        end
        for v,s in pairs(map.vehicleState) do
if vehicleMap(v,false)~=map or s.registered and not list:contains(v) then service:removeVehicle(v) end
        end
    end
    function service:addChunkToWorld(ch)
        local owner=api.terrainCell(ch)
        local map=pathMap(owner,true)
        if not map then return end
        if not map.nativeWorker then self:init(api.terrainGrid(owner)) end
        local task=writer.alloc():init(ch)
        clearPending(owner,ch)
        submit(map,'chunkTaskQueue',task)
        if not intersects(ch.loadedBits,2) then ch.loadedBits=ch.loadedBits+2 end
    end
    function service:removeChunkFromWorld(ch)
        local owner=api.terrainCell(ch)
        local map=pathMap(owner,false)
        if not map then return end
        clearPending(owner,ch)
        submit(map,'chunkTaskQueue',erase.alloc():init(ch))
    end
    function api.captureNativeSquare(sq,map,task)
        task.map=map
        if not map.nativeWorker then task:execute() return end
        local copy=native.alloc()
        for k,value in pairs(task) do copy[k]=value end
        copy.slopedSurfaceDirection=task.slopedSurfaceDirection
        submit(map,'squareTaskQueue',copy)
    end
end
"#;
const MAP_COLLISION: &str = r#"
local api=...
local flags,types=IsoFlagType,IsoObjectType
local map={BIT_SOLID=1,BIT_WALLN=2,BIT_WALLW=4,BIT_WATER=8,BIT_ROOM=16}
map.__index=map
MapCollisionData=map
local task={}
task.__index=task
map.PathTask=task
function map.new()
    local o=setmetatable({renderLock={},freePathTasks=ArrayList.new(),pathTaskQueue=ArrayList.new(),
        pathResultQueue=ArrayList.new(),client=isClient(),paused=false,noSave=false,lastUpdate=0,
        squares={},cells=setmetatable({},{__mode='k'})},map)
    for i=1,64 do o.squares[i]=0 end
    return o
end
map.instance=map.new()
function task.new(owner)
    return setmetatable({owner=owner or map.instance,startX=0,startY=0,endX=0,endY=0,
        curX=0,curY=0,status=0,myThread=false},task)
end
function task:init(sx,sy,ex,ey,result)
    self.startX,self.startY,self.endX,self.endY=sx,sy,ex,ey
    self.status,self.result=0,result
end
function task:release() self.owner.freePathTasks:add(self) end
function map:isWater(sq) return sq:has(flags.water) end
function map:isSolid(sq)
    return (sq:isSolid() or sq:isSolidTrans() or sq:HasStairs()) and not self:isWater(sq) and not sq:has(types.tree)
end
function map:isRoom(sq) return sq:getRoom()~=nil end
local function blocked(edge)
    local hop,wall,door=flags['Hoppable'..edge],flags['collide'..edge],flags['DoorWall'..edge]
    local low,high=flags['window'..edge],flags['Window'..edge]
    local frame,pane=types['doorFr'..edge],types['windowF'..edge]
    return function(self,sq)
        if sq:has(hop) then return false end
        return sq:has(wall) or sq:has(frame) or sq:has(door) or sq:has(pane) or sq:has(low) or sq:has(high)
    end
end
map.isBlockedN,map.isBlockedW=blocked('N'),blocked('W')
local function bits(owner,sq)
    if not sq then return map.BIT_SOLID end
    return (owner:isSolid(sq) and 1 or 0)+(owner:isBlockedN(sq) and 2 or 0)+(owner:isBlockedW(sq) and 4 or 0)
        +(owner:isWater(sq) and 8 or 0)+(owner:isRoom(sq) and 16 or 0)
end
-- Collision records are scoped by detached cell even when coordinates overlap.
local function cache(self,cell)
    if not self.cells[cell] then self.cells[cell]={chunks={},pending=ByteBuffer.allocate(1024)} end
    return self.cells[cell]
end
local function flush(state)
    local updates=state.pending
    if updates:position()==0 then return end
    updates:flip()
    while updates:remaining()>=9 do
        local x,y,value=updates:getInt(),updates:getInt(),updates:get()
        local key=math.floor(x/8)..','..math.floor(y/8)
        local chunk=state.chunks[key]
        if not chunk then chunk={} state.chunks[key]=chunk end
        chunk[1+x%8+8*(y%8)]=value
    end
    updates:clear()
end
function api.removeCollisionChunk(chunk)
    local owner=api.terrainCell(chunk)
    local state=owner and map.instance.cells[owner]
    if not state then return end
    flush(state)
    state.chunks[chunk.wx..','..chunk.wy]=nil
    if NearestWalls then NearestWalls.chunkLoaded(chunk) end
    if LosUtil then for player=0,3 do LosUtil.cachecleared[player]=true end end
end
function map:addChunkToWorld(chunk)
    local cell=api.terrainCell(chunk)
    if self.client or not cell or not api.scratchCell(cell) then return end
    local state=cache(self,cell)
    flush(state)
    local values={}
    for y=0,7 do
        for x=0,7 do
local i=1+x+8*y
local value=bits(self,chunk:getGridSquare(x,y,0))
values[i],self.squares[i]=value,value
        end
    end
    state.chunks[chunk.wx..','..chunk.wy]=values
end
function map:squareChanged(sq)
    if self.client or not api.scratchSquare(sq) then return end
    if NearestWalls then NearestWalls.chunkLoaded(sq:getChunk()) end
    if LosUtil then for player=0,3 do LosUtil.cachecleared[player]=true end end
    local state=cache(self,sq:getCell())
    local value=bits(self,sq)
    local b=state.pending
    b:putInt(sq:getX())
    b:putInt(sq:getY())
    b:put(value)
    if b:remaining()<9 then flush(state) end
end
function map:getSquareFlags(sq)
    if not api.scratchSquare(sq) then return end
    local cell=sq:getCell()
    local state=cache(self,cell)
    flush(state)
    local chunk=sq:getChunk()
    local key=chunk.wx..','..chunk.wy
    local i=1+sq:getX()%8+8*(sq:getY()%8)
    if not state.chunks[key] or state.chunks[key][i]==nil then self:addChunkToWorld(chunk) end
    local values=state.chunks[key]
    if values then return values[i] end
end
function map:hasDataForThread()
    for _,state in pairs(self.cells) do flush(state) end
    return not self.pathTaskQueue:isEmpty()
end
function map:updateMain()
    if self.client then return end
    while not self.pathResultQueue:isEmpty() do
        local job=self.pathResultQueue:get(0)
        self.pathResultQueue:remove(0)
        if type(job.result)=='function' then job.result(job.status,job.curX,job.curY)
        else job.result:finished(job.status,job.curX,job.curY) end
        job:release()
    end
    local now=getTimestampMs()
    if now-self.lastUpdate>10000 then
        self.lastUpdate=now
        self:hasDataForThread()
    end
end
"#;

const BROKEN_FENCES: &str = r#"
local api=...
local index,variant={},{}
local dir,flags=IsoDirections,IsoFlagType
BrokenFences={Tile={}}
function BrokenFences.Tile.new() return setmetatable({},{__index=variant}) end
function variant:pickRandom(values)
    if values and values:size()>0 then return values:get(ZombRand(values:size())) end
end
function index:Reset() self.intact,self.left,self.right,self.all={},{},{},{} end
function BrokenFences.new()
    local o=setmetatable({},{__index=index,__metatable=false})
    o:Reset()
    return o
end
local instance=BrokenFences.new()
function BrokenFences.getInstance() return instance end
local function alternatives(rows,key)
    if key then rows=rows[key] end
    if not rows then return end
    local out
    for _,name in pairs(rows) do
        out=out or ArrayList.new()
        out:add(tostring(name))
    end
    return out
end
local function aliases(out,tile,items)
    if items then for i=0,items:size()-1 do out[items:get(i)]=tile end end
end
function index:addBrokenTiles(rows)
    for key,record in pairs(rows) do
        local name=tostring(key)
        if name:lower()~='version' then
local tile=BrokenFences.Tile.new()
tile.self,tile.left,tile.right=alternatives(record,'self'),alternatives(record,'left'),alternatives(record,'right')
self.intact[name]=tile
aliases(self.left,tile,tile.left)
aliases(self.right,tile,tile.right)
        end
    end
    for _,entries in ipairs({self.intact,self.left,self.right}) do
        for name,tile in pairs(entries) do self.all[name]=tile end
    end
end
function index:addDebrisTiles(rows)
    for key,record in pairs(rows) do
        local name=tostring(key)
        if name:lower()~='version' then
local tile=assert(self.intact[name],'addDebrisTiles() with unknown tile')
tile.debrisN,tile.debrisS=alternatives(record,'north'),alternatives(record,'south')
tile.debrisW,tile.debrisE=alternatives(record,'west'),alternatives(record,'east')
        end
    end
end
local function sprite(obj)
    local s=obj and obj:getSprite()
    if s then return s:getName() end
    return nil
end
function index:isBreakableSprite(name) return self.all[name]~=nil end
function index:isBreakableObject(obj) return self:isBreakableSprite(sprite(obj)) end
function index:isUnbroken(obj) return self.intact[sprite(obj)]~=nil end
function index:isBrokenLeft(obj) return self.left[sprite(obj)]~=nil end
function index:isBrokenRight(obj) return self.right[sprite(obj)]~=nil end
function index:getBreakableObject(sq,north)
    local objects=sq:getObjects()
    local test=north and flags.collideN or flags.collideW
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        if self:isBreakableObject(obj) and obj:hasProperty(test) then return obj end
    end
end
local function changed(sq,mask)
    sq:RecalcAllWithNeighbours(true)
    MapCollisionData.instance:squareChanged(sq)
    PolygonalMap2.instance:squareChanged(sq)
    IsoRegions.squareChanged(sq)
    sq:invalidateRenderChunkLevel(mask)
end
function index:updateSprite(obj,left,right)
    local entry=self.all[sprite(obj)]
    local sq=obj and obj:getSquare()
    if not entry or not api.scratchSquare(sq) then return end
    local options
    if left and right then options=entry.self elseif left then options=entry.left elseif right then options=entry.right end
    local name=entry:pickRandom(options)
    if not name then return end
    local nextSprite=IsoSpriteManager.instance:getSprite(name)
    if not nextSprite then return end
    nextSprite:setName(name)
    obj:setSprite(nextSprite)
    obj.spriteName=name
    changed(sq,256)
end
function index:setDamagedLeft(obj) self:updateSprite(obj,true,false) end
function index:setDamagedRight(obj) self:updateSprite(obj,false,true) end
function index:setDestroyed(obj)
    local sq=obj:getSquare()
    if not api.scratchSquare(sq) then return end
    obj:RemoveAttachedAnims()
    sq:removeBlood(false,true)
    self:updateSprite(obj,true,true)
end
local salvage={{'MetalBars','MetalBar'},{'MetalPlates','SheetMetal','NutsBolts'},
    {'MetalScrap','SteelChunk','SteelPiece'},{'Nails','Nails'},{'Screws','Screws'}}
function index:addItems(obj,sq)
    local props=obj:getProperties()
    if not props or not api.scratchSquare(sq) then return end
    local function has(kind) return props:get('Material')==kind or props:get('Material2')==kind or props:get('Material3')==kind end
    local function drop(key)
        local v=InventoryItemFactory.CreateItem('Base.'..key)
        if v then sq:AddWorldInventoryItem(v,ZombRandFloat(0,0.5),ZombRandFloat(0,0.5),0) end
    end
    if has('Wood') then
        drop('UnusableWood')
        if ZombRand(5)==0 then drop('UnusableWood') end
    end
    for _,row in ipairs(salvage) do
        if has(row[1]) and ZombRand(2)==0 then
for i=2,#row do drop(row[i]) end
        end
    end
end
local directions={[dir.N]='debrisN',[dir.S]='debrisS',[dir.W]='debrisW',[dir.E]='debrisE'}
function index:addDebrisObject(obj,side)
    local tile=self.all[sprite(obj)]
    if not tile then return end
    local name=tile:pickRandom(tile[assert(directions[side],'invalid direction')])
    local sq=obj:getSquare()
    if side==dir.N or side==dir.W then sq=sq:getAdjacentSquare(side) end
    if not name or not api.scratchSquare(sq) or not sq:TreatAsSolidFloor() then return end
    local debris=IsoObject.getNew(sq,name,nil,false)
    sq:AddTileObject(debris,sq==obj:getSquare() and obj:getObjectIndex() or -1)
    self:addItems(obj,sq)
end
local function corner(obj) return obj:hasProperty(flags.collideN) and obj:hasProperty(flags.collideW) end
local function adjacent(self,sq,side,orientation,visited)
    local nextSq=sq:getAdjacentSquare(side)
    if not api.scratchSquare(nextSq) then return end
    local obj=self:getBreakableObject(nextSq,side==dir.W or side==dir.E)
    if not obj or visited[obj] or (corner(obj) and (side==dir.S or side==dir.E)) then return end
    local left=side==dir.N or side==dir.E
    if left and self:isBrokenRight(obj) or not left and self:isBrokenLeft(obj) then
        self:destroyFence(obj,orientation,visited)
    else self:updateSprite(obj,left,not left) end
end
function index:destroyFence(obj,side,visited)
    if not self:isBreakableObject(obj) then return end
    local sq=obj:getSquare()
    if not api.scratchSquare(sq) then return end
    visited=visited or {}
    if visited[obj] then return end
    visited[obj]=true
    local n,w=obj:hasProperty(flags.collideN),obj:hasProperty(flags.collideW)
    if instanceof(obj,'IsoThumpable') then
        local fresh=IsoObject.getNew()
        fresh:setSquare(sq)
        fresh:setSprite(obj:getSprite())
        local at=obj:getObjectIndex()
        sq:RemoveTileObject(obj)
        if sq:getObjects():contains(obj) then return end
        sq:AddTileObject(fresh,at)
        obj=fresh
        visited[obj]=true
    end
    self:addDebrisObject(obj,side)
    self:setDestroyed(obj)
    if n then
        adjacent(self,sq,w and dir.S or dir.W,side,visited)
        adjacent(self,sq,dir.E,side,visited)
    elseif w then
        adjacent(self,sq,dir.N,side,visited)
        adjacent(self,sq,dir.S,side,visited)
    end
    changed(sq,384)
end
"#;

const BENT_FENCES: &str = r#"
local single,api=...
local catalog,entry={},{}
local cm,em={__index=catalog,__metatable=false},{__index=entry,__metatable=false}
local instance
local dir,side=IsoDirections,GridSquareEdgeFacingDirection
BentFences={Entry={},ThumpData={}}
function BentFences.new()
    return setmetatable({entries=ArrayList.new(),collapsedTiles={},debrisTiles={},fenceMap={}},cm)
end
function BentFences.getInstance()
    if not instance then instance=BentFences.new() end
    return instance
end
function BentFences.Entry.new()
    return setmetatable({health=100,stages=HashMap.new(),collapsed=ArrayList.new(),debris=ArrayList.new(),
        length=-1,collapsedOffset=-1,collapsedSizeX=-1,collapsedSizeY=-1,doSmash=true},em)
end
function entry:isNorth() return self.dir==dir.N or self.dir==dir.S end
function entry:getFacingDirection() return self:isNorth() and side.NORTH_SOUTH or side.EAST_WEST end
local function append(src,out)
    if not src then return out end
    for i=1,#src do out:add(tostring(src[i])) end
    for k,v in pairs(src) do
        if type(k)~='number' or k<1 or k>#src or k%1~=0 then out:add(tostring(v)) end
    end
    return out
end
function catalog:tableToTiles(src,key)
    if type(key)=='string' then return append(src[key],ArrayList.new()) end
    return append(src,key)
end
local function remember(set,list)
    for i=0,list:size()-1 do set[list:get(i)]=true end
end
local function register(self,row)
    if type(row)~='table' or not row.stages then return end
    local e=BentFences.Entry.new()
    e.dir=dir.valueOf(row.dir)
    if row.health and row.health~=-1 then e.health=row.health end
    e.collapsedOffset=row.collapsedOffset or -1
    e.collapsedSizeX,e.collapsedSizeY=row.collapsedSizeX or -1,row.collapsedSizeY or -1
    e.doSmash=row.doSmash==true
    for _,stage in pairs(row.stages) do
        if type(stage)=='table' and stage.stage~=nil then
e.stages:put(stage.stage,self:tableToTiles(stage,'tiles'))
        end
    end
    if row.collapsed then
        append(row.collapsed,e.collapsed)
        if e.collapsedSizeX*e.collapsedSizeY~=e.collapsed:size() then return end
        remember(self.collapsedTiles,e.collapsed)
    end
    append(row.debris,e.debris)
    remember(self.debrisTiles,e.debris)
    if e.stages:isEmpty() then return end
    for i=0,e.stages:size()-1 do if not e.stages:get(i) then return end end
    e.length=e.stages:get(0):size()
    self.entries:add(e)
    for i=0,e.stages:size()-1 do
        local names=e.stages:get(i)
        for j=0,names:size()-1 do
local name=names:get(j)
local rows=self.fenceMap[name]
if not rows then rows={}; self.fenceMap[name]=rows end
rows[#rows+1]=e
        end
    end
end
function catalog:addFenceTiles(version,rows)
    for _,row in pairs(rows) do register(self,row) end
end
function catalog:Reset() self.entries:clear(); self.fenceMap={} end
local function name(obj)
    local sprite=obj and obj.getSprite and obj:getSprite()
    return sprite and sprite:getName()
end
function catalog:getBendStage(obj,e)
    local key=name(obj)
    if e and key then
        for stage=0,e.stages:size()-1 do if e.stages:get(stage):contains(key) then return stage end end
    end
    return -1
end
function catalog:getObjectForEntry(sq,names,index)
    local objects=sq:getObjects()
    local key=names:get(index)
    for i=0,objects:size()-1 do
        local v=objects:get(i)
        if name(v)==key then return v end
    end
end
local function at(anchor,north,distance)
    return anchor:getCell():getGridSquare(anchor:getX()+(north and distance or 0),
        anchor:getY()+(north and 0 or distance),anchor:getZ())
end
function catalog:isValidSpan(names,obj,e,index)
    local anchor=obj:getSquare()
    if not anchor then return false end
    for i=0,names:size()-1 do
        local sq=at(anchor,e:isNorth(),i-index)
        if not sq or i~=index and not self:getObjectForEntry(sq,names,i) then return false end
    end
    return true
end
function catalog:getTileIndex(names,obj,e,first)
    local key=obj:getSpriteName()
    local prev,index=-1,-1
    if key then
        for i=0,names:size()-1 do
if names:get(i)==key and self:isValidSpan(names,obj,e,i) then
    if first or i==math.floor(names:size()/2) then return i end
    prev,index=index,i
end
        end
    end
    if self:getBendStage(obj,e)==0 and prev~=-1 then return prev end
    return index
end
function catalog:isValidObject(obj,e)
    local stage=self:getBendStage(obj,e)
    return stage>=0 and self:getTileIndex(e.stages:get(stage),obj,e)>=0
end
function catalog:getEntryForObject(obj,direction)
    local rows=self.fenceMap[name(obj)]
    local best
    if rows then
        for _,e in ipairs(rows) do
if (not direction or direction==e.dir) and self:isValidObject(obj,e)
    and (not best or best.length<e.length) then best=e end
        end
    end
    return best
end
function catalog:isBentObject(obj) return self:getBendStage(obj,self:getEntryForObject(obj))>0 end
function catalog:isUnbentObject(obj,facing)
    local e=self:getEntryForObject(obj)
    return e~=nil and (not facing or facing==e:getFacingDirection()) and self:getBendStage(obj,e)<e.stages:size()-1
end
function catalog:isBendableFence(obj) return self:isBentObject(obj) or self:isUnbentObject(obj) end
function catalog:getCollapsedFence(sq)
    if not sq then return end
    local objects=sq:getObjects()
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        if self.collapsedTiles[name(obj)] then return obj end
    end
end
function BentFences.getThumpersRequired()
    return getSandboxOptions():getOptionByName('ZombieLore.FenceThumpersRequired'):getValue()
end
function BentFences.getFenceDamageMultiplier()
    return single(getSandboxOptions():getOptionByName('ZombieLore.FenceDamageMultiplier'):getValue())
end
function catalog:isEnabled() return BentFences.getThumpersRequired()>=1 end
function catalog:objectThump(obj,sq,z,n)
    if not sq or sq~=api.privateThumpSquare(obj,z,n) or not api.ordinaryThumpObject(obj) then return end
    local broken=BrokenFences.getInstance()
    local breakable,bendable=broken:isBreakableObject(obj),self:isUnbentObject(obj)
    local data=bendable and self:getThumpData(obj)
    local function sound(source,level,volume,stress)
        WorldSoundManager.instance:addSound(source,sq:getX(),sq:getY(),sq:getZ(),level,volume,true,4,stress)
    end
    local function reduce(points)
        obj:setDamage((obj:getDamage()-math.floor(points)+32768)%65536-32768)
    end
    local function accumulate(points)
        local total=single((obj.partialThumpDmg or 0)+points)
        if total>=1 then reduce(total) total=single(total-math.floor(total)) end
        obj.partialThumpDmg=total
    end
    if data and data.thumpersToDamage>0 then
        sound(z,40,40,obj:getStressModFromThumping())
        if data.totalThumpers>=data.thumpersToDamage then
local points=single(single(n*single(0.1))*data.damageMultiplier)
if points>=1 then reduce(points) else accumulate(single(points*n)) end
        end
    else
        local total=z:getSurroundingThumpers()
        if total>=8 then reduce(n) else accumulate(single(total/8*n)) end
    end
    sound(z,20,20,15)
    if obj:getDamage()>0 or obj:getSquare()~=sq then return end
    sound(nil,10,20,15)
    z:setThumpTarget(nil)
    if bendable and data and data.directionToBend then
        self:bendFence(obj,data.directionToBend)
        sound(z,40,40,25)
    elseif breakable or bendable then
        local facing
        if obj:hasProperty(IsoFlagType.collideN) then facing=z:getY()>=sq:getY() and dir.N or dir.S
        else facing=z:getX()>=sq:getX() and dir.W or dir.E end
        broken:destroyFence(obj,facing)
    else
        z:getEmitter():playSound('BreakObject',obj)
        IsoObjectUtils.dumpContentsInSquare(obj)
        for i=0,obj:getContainerCount()-1 do if not obj:getContainerByIndex(i):isEmpty() then return end end
        if obj:getSquare()==sq then sq:RemoveTileObject(obj) end
    end
end
function BentFences.ThumpData.new()
    return {totalThumpers=0,bendStage=0,health=100,stages=0,thumpersToDamage=100,
        damageModifier=single(0.1),damageMultiplier=1}
end
local function count(v) return v and v:getZombieCount() or 0 end
function catalog:getThumpData(obj,e)
    e=e or self:getEntryForObject(obj)
    local data=BentFences.ThumpData.new()
    if not e then return data end
    data.health,data.stages=e.health,e.stages:size()
    local stage=self:getBendStage(obj,e)
    data.bendStage=stage
    data.damageMultiplier=BentFences.getFenceDamageMultiplier()
    if not self:isEnabled() then data.thumpersToDamage=-1; return data end
    data.thumpersToDamage=BentFences.getThumpersRequired()
    if stage>0 then
        data.directionBent=e.dir
        data.thumpersToDamage=math.max(1,math.floor(data.thumpersToDamage/(stage+1)))
    end
    local names=e.stages:get(stage)
    if not names or not obj:getSquare() then return data end
    local index=self:getTileIndex(names,obj,e)
    local north,near,far=e:isNorth(),0,0
    for i=0,names:size()-1 do
        local sq=at(obj:getSquare(),north,i-index)
        if sq then
local other=at(sq,not north,-1)
if north then
    near=near+count(sq)+count(sq:getS())
    far=far+count(other)+count(other and other:getN())
    data.directionToBend=far>near and dir.S or dir.N
else
    near=near+count(sq)+count(sq:getE())
    far=far+count(other)+count(other and other:getW())
    data.directionToBend=near>far and dir.W or dir.E
end
        end
    end
    data.totalThumpers=near+far
    return data
end
-- Terrain edits require a complete set of private cells. In particular, a
-- partial span at the retained map boundary must not mutate observed tiles.
local function placed(o,sq)
    return api.scratchSquare(sq) and api.isDetachedTileObject(o) and o:getSquare()==sq and o:getObjectIndex()>=0
end
local function setName(obj,key)
    obj:setSpriteFromName(key)
    obj.spriteName,obj.tile=key,key
end
local function addTile(sq,key,index)
    if not key or not api.scratchSquare(sq) then return end
    local obj=IsoObject.new(sq:getCell(),sq,key)
    obj.spriteName=key
    sq:AddTileObject(obj,index or -1)
end
local function refresh(sq)
    if not api.scratchSquare(sq) then return end
    sq:RecalcAllWithNeighbours(true)
    sq:setSquareChanged()
    sq:invalidateRenderChunkLevel(384)
end
local function split(obj,sq,e)
    local n,w=obj:getProperty('CornerNorthWall'),obj:getProperty('CornerWestWall')
    if n and w then
        setName(obj,e:isNorth() and n or w)
        addTile(sq,e:isNorth() and w or n)
        refresh(sq)
    end
end
local function occupied(d,e,x,y,o)
    if d==dir.E then return x~=0 end
    if d==dir.S then return y~=0 end
    if d==dir.W and x+1==e.collapsedSizeX then return not o:isWallW() end
    if d==dir.N and y+1==e.collapsedSizeY then return not o:isWallN() end
    return true
end
local function area(o,d,e,i)
    local sq=o:getSquare()
    if not placed(o,sq) or not d or not i or i<0 or e.collapsedSizeX<1 or e.collapsedSizeY<1
        or e.collapsedSizeX*e.collapsedSizeY~=e.collapsed:size() then return end
    local dx,dy=d==dir.W and -1 or 1,d==dir.N and -1 or 1
    local ax=sq:getX()+(e:isNorth() and e.collapsedOffset-i or math.min(0,dx))
    local ay=sq:getY()+(e:isNorth() and math.min(0,dy) or e.collapsedOffset-i)
    local result={}
    for x=0,e.collapsedSizeX-1 do
        for y=0,e.collapsedSizeY-1 do
local target=sq:getCell():getGridSquare(ax+x*dx,ay+y*dy,sq:getZ())
if not api.scratchSquare(target) then return end
result[#result+1]={sq=target,x=x,y=y}
        end
    end
    return result
end
function catalog:checkCanCollapse(o,d,e)
    if not e or e.collapsed:isEmpty() then return false end
    local stage=e.stages:get(self:getBendStage(o,e))
    local tiles=stage and area(o,d,e,self:getTileIndex(stage,o,e))
    if not tiles then return false end
    for _,t in ipairs(tiles) do
        if not t.sq:TreatAsSolidFloor() then return false end
        local objects=t.sq:getObjects()
        for j=objects:size()-1,1,-1 do
local obj=objects:get(j)
if obj.isStairsObject and obj:isStairsObject()
    or obj.isWall and obj:isWall() and occupied(d,e,t.x,t.y,obj) then return false end
        end
    end
    return true
end
local function spill(o,sq)
    if not placed(o,sq) then return false end
    local inv=o:getContainer()
    if not inv or inv:isEmpty() then return true end
    if not api.isScratchContainer(inv) or not api.isDropSquare(sq) then return false end
    local copies={}
    for _,v in ipairs(inv.items) do
        if not api.editablePreview(v) or v:getContainer()~=inv or v:getWorldItem() then return false end
        copies[#copies+1]=v
    end
    for _,v in ipairs(copies) do
        if v:getContainer()==inv then sq:AddWorldInventoryItem(v,ZombRandFloat(0,0.5),ZombRandFloat(0,0.5),0) end
    end
    return inv:isEmpty()
end
local function actors(sq,out)
    local list=sq and sq:getMovingObjects()
    for j=0,(list and list:size() or 0)-1 do
        local a=list:get(j)
        if api.isPreviewActor(a) and a:getCurrentSquare()==sq then out[a]=true end
    end
end
function catalog:collapse(o,d,e,i)
    local targets=area(o,d,e,i)
    if not targets then return end
    local nearby,under={},{}
    local broken=BrokenFences.getInstance()
    for j,t in ipairs(targets) do
        local sq=t.sq
        if e:isNorth() and t.y==0 or not e:isNorth() and t.x==0 then
actors(targets[1].sq:getAdjacentSquare(d:Rot180()),nearby)
        end
        actors(sq,under)
        local objects=sq:getObjects()
        for k=objects:size()-1,1,-1 do
local row=objects:get(k)
if placed(row,sq) then
    local sprite=name(row)
    if broken:isBreakableObject(row) then broken:destroyFence(row,d)
    elseif sprite and not self.fenceMap[sprite] and not self.collapsedTiles[sprite]
        and not row:isWall() and not row:isFloor() and spill(row,sq) then
        if sq:RemoveTileObject(row)~=-1 then broken:addItems(row,sq) end
    end
end
        end
        addTile(sq,e.collapsed:get(j-1))
        refresh(sq)
    end
    for a in pairs(nearby) do
        if api.isPreviewZombie(a) and not a:isObjectBehind(o) then
a:setOnFloor(true)
a:setFallOnFront(true)
a:setHitReaction('Floor')
        end
    end
    for a in pairs(under) do
        if api.isPreviewZombie(a) then
a:setOnFloor(true)
a:setFallOnFront(a:isObjectBehind(o))
a:setHitReaction('Floor')
        elseif api.isPreviewPlayer(a) then
a:setForceSprint(false)
a:setBumpType('left')
a:setVariable('BumpDone',false)
a:setVariable('BumpFall',true)
a:setBumpFallType(a:isObjectBehind(o) and 'pushedBehind' or 'pushedFront')
a:setVariable('TripObstacleType',1)
        end
    end
end
function catalog:removeCollapsedTiles(o,d,e,i)
    local targets=area(o,d,e,i)
    if not targets then return end
    for _,t in ipairs(targets) do
        local objects=t.sq:getObjects()
        for j=objects:size()-1,1,-1 do
local row=objects:get(j)
if placed(row,t.sq) and self.collapsedTiles[name(row)] then t.sq:RemoveTileObject(row) end
        end
        refresh(t.sq)
    end
end
function catalog:addDebrisObject(o,d,e)
    if not e or o:isWall() or e.debris:isEmpty() then return end
    local sq=o:getSquare()
    if not placed(o,sq) then return end
    local key=e.debris:get(ZombRand(e.debris:size()))
    if d==dir.N or d==dir.W then sq=sq:getAdjacentSquare(d) end
    if api.scratchSquare(sq) and sq:TreatAsSolidFloor() then
        addTile(sq,key,sq==o:getSquare() and o:getObjectIndex() or -1)
        BrokenFences.getInstance():addItems(o,sq)
    end
end
local function span(self,o,e,keys,i)
    local sq=o:getSquare()
    if not placed(o,sq) or not keys or i<0 then return end
    local list={}
    for j=0,keys:size()-1 do
        local t=at(sq,e:isNorth(),j-i)
        if not api.scratchSquare(t) then return end
        local value=self:getObjectForEntry(t,keys,j)
        if not placed(value,t) then return end
        list[#list+1]={sq=t,obj=value}
    end
    return list
end
function catalog:resetFence(o)
    local e=self:getEntryForObject(o)
    if not e then return end
    local stage=self:getBendStage(o,e)
    local current,base=e.stages:get(stage),e.stages:get(0)
    if not current or not base or current:size()~=base:size() then return end
    local i=self:getTileIndex(current,o,e)
    local rows=span(self,o,e,current,i)
    if not rows then return end
    for j,t in ipairs(rows) do
        split(t.obj,t.sq,e)
        setName(t.obj,base:get(j-1))
        t.obj:setDamage(e.health)
        refresh(t.sq)
    end
    if stage+1==e.stages:size() then self:removeCollapsedTiles(o,e.dir,e,i) end
end
function catalog:smashFence(o,d,i)
    local e=self:getEntryForObject(o)
    if not e or not placed(o,o:getSquare()) then return end
    local base,stage=e.stages:get(0),self:getBendStage(o,e)
    if not i or i==-1 then i=self:getTileIndex(e.stages:get(stage),o,e,true) end
    if i<0 then return end
    if stage~=0 then self:resetFence(o) end
    local sq,broken=o:getSquare(),BrokenFences.getInstance()
    for j=1,base:size()-2 do
        local tile=at(sq,e:isNorth(),j-i)
        if api.scratchSquare(tile) then
local row=self:getObjectForEntry(tile,base,j) or broken:getBreakableObject(tile,e:isNorth())
if placed(row,tile) then
    setName(row,base:get(j))
    if broken:isBreakableSprite(base:get(j)) then broken:destroyFence(row,d)
    elseif spill(row,tile) then
        broken:addItems(row,tile)
        tile:RemoveTileObject(row)
        refresh(tile)
    end
end
        end
    end
end
local function signs(sq,obj)
    local all=sq:getObjects()
    local flags=IsoFlagType
    for j=all:size()-1,1,-1 do
        local other=all:get(j)
        if other~=obj and placed(other,sq) and other:getSprite() then
local p=other:getProperties()
if p and (p:has(flags.attachedN) or p:has(flags.attachedS) or p:has(flags.attachedE) or p:has(flags.attachedW))
    and spill(other,sq) and sq:RemoveTileObject(other)~=-1 then
    BrokenFences.getInstance():addItems(other,sq)
end
        end
    end
end
function catalog:swapTiles(o,d,bending,force)
    local e=self:getEntryForObject(o,d)
    if not e and bending then e=self:getEntryForObject(o) end
    if not e or d and e:isNorth()~=(d==dir.N or d==dir.S) then return end
    local stage=force and force~=-1 and force or self:getBendStage(o,e)
    local current,base=e.stages:get(stage),e.stages:get(0)
    local nextStage=e.stages:get(stage+(bending and 1 or -1))
    if not current or not base or not nextStage or current:size()~=nextStage:size() then return end
    local i=self:getTileIndex(current,o,e)
    local rows=span(self,o,e,current,i)
    if not rows then return end
    local smash=bending and stage>0 and e.dir~=d
    local collapse=not smash and bending and stage+1>=e.stages:size()-1
    if collapse then
        if d and not e.collapsed:isEmpty() and not area(o,d,e,i) then return end
        smash=not self:checkCanCollapse(o,d,e) and e.doSmash
    end
    local target=smash and base or nextStage
    if current:size()~=target:size() then return end
    for j,t in ipairs(rows) do
        split(t.obj,t.sq,e)
        if bending then signs(t.sq,t.obj) end
        setName(t.obj,target:get(j-1))
        if collapse then self:addDebrisObject(t.obj,d,e) end
        t.obj:setDamage(e.health)
    end
    for _,t in ipairs(rows) do refresh(t.sq) end
    if d and smash then self:smashFence(o,d,i)
    elseif d and collapse then self:collapse(o,d,e,i)
    elseif not d and not bending and stage+1==e.stages:size() then self:removeCollapsedTiles(o,e.dir,e,i) end
end
function catalog:bendFence(o,d)
    local e=self:getEntryForObject(o,d)
    if not self:isValidObject(o,e) then
        d=({[dir.N]=dir.W,[dir.S]=dir.E,[dir.E]=dir.S,[dir.W]=dir.N})[d]
        e=d and self:getEntryForObject(o,d)
    end
    if not e then return end
    local original=self:getBendStage(o,e)
    local sound=o:getProperty('ThumpSound')
    self:swapTiles(o,d,true)
    local stage=self:getBendStage(o,self:getEntryForObject(o))
    if stage>original and not isServer() then
        local label='BreakObject'
        if sound=='ZombieThumpChainlinkFence' or sound=='ZombieThumpMetalPoleFence' then
label=sound..'Damage'..(stage==1 and 'Low' or stage<e.stages:size()-1 and 'High' or 'Collapse')
        elseif sound=='ZombieThumpWood' and stage>=e.stages:size() then label='ZombieThumpWoodCollapse' end
        SoundManager.instance:PlayWorldSound(label,o:getSquare(),1,20,1,true)
    end
end
function catalog:unbendFence(o) self:swapTiles(o,nil,false) end
function catalog:checkDamageHoppableFence(actor,sq,far)
    if not self:isEnabled() or not api.isPreviewZombie(actor) or not api.scratchSquare(sq)
        or not api.scratchSquare(far) or actor:getCell()~=sq:getCell() or sq:getCell()~=far:getCell() then return end
    local obj=sq:getHoppableTo(far)
    if obj and self:isBendableFence(obj) then
        local row=self:getThumpData(obj)
        obj:setDamage((math.modf(single(obj:getDamage()-single(single(ZombRand(1)*row.damageMultiplier)*single(0.1))))))
        if obj:getDamage()<=0 then
self:bendFence(obj,row.directionBent)
obj:setDamage(row.health)
        end
    end
end
"#;
const OBJECT_LISTS: &str = r#"
local api,single=...
local methods={}
local types,flags=IsoObjectType,IsoFlagType
local facing,edges=GridSquareEdgeFacingDirection,GridSquareEdge
local bodies=setmetatable({},{__mode='k'})
local observed=setmetatable({},{__mode='k'})
local function list(s,key)
    local value=s[key]
    if not value then value=ArrayList.new(); s[key]=value end
    return value
end
function methods:getObjects() return list(self,'tileObjects') end
function methods:getWorldObjects() return list(self,'worldItems') end
function methods:getMovingObjects() return list(self,'moving') end
function methods:getSpecialObjects() return list(self,'special') end
local function luaObjects(source)
    local result={}
    for i=0,source:size()-1 do result[i+1]=source:get(i) end
    Objects=result
    return result
end
function methods:getLuaMovingObjectList() return luaObjects(self:getMovingObjects()) end
function methods:getLuaTileObjectList() return luaObjects(self:getObjects()) end
function methods:getTotalWeightOfItemsOnFloor()
    local drops,total=self:getWorldObjects(),0
    for i=0,drops:size()-1 do
        local drop=drops:get(i)
        local item=drop and drop.getItem and drop:getItem()
        if item then
            local weight=item:getUnequippedWeight()
            if not weight then return nil end
            total=single(total+weight)
        end
    end
    return total
end
local cached=setmetatable({},{__mode='k'})
local function freeState(sq)
    local v=cached[sq]
    if not v then v={valid=false,free=false} cached[sq]=v end
    return v
end
function methods:isCacheIsFree() return freeState(self).free end
function methods:isCachedIsFree() return freeState(self).valid end
function methods:setCacheIsFree(value)
    local state=freeState(self)
    state.free,state.explicit=value==true,true
end
function methods:setCachedIsFree(value)
    local state=freeState(self)
    state.valid,state.explicit=value==true,value==true
end
function api.retainObject(obj,slot,corpse)
    local sq=obj:getSquare()
    cached[sq]=nil
    local entries
    if corpse then
        bodies[obj]=true
        entries=sq:getStaticMovingObjects()
    else entries=sq:getObjects() end
    while entries:size()<=slot do entries:add(nil) end
    entries:set(slot,obj)
    if not corpse then observed[sq]=math.max(observed[sq] or 0,slot+1) end
end
do
    local erosion,placing,removing={},{},{}
    for _,map in ipairs({erosion,placing,removing}) do setmetatable(map,{__mode='k'}) end
    function api.registerErosionView(obj) erosion[obj]=true end
    local function localTile(obj)
        return obj and not (api.privatePushable and api.privatePushable(obj))
            and (erosion[obj] or api.fluidObjectSet and api.fluidObjectSet[obj])
    end
    api.isDetachedTileObject=localTile
    local function inOrder(v)
        local sprite=v and v.getSprite and v:getSprite()
        if not sprite then return end
        local t=sprite:getTileType()
        if t==types.doorN or t==types.doorW then return 'door' end
        if t==types.doorFrN or t==types.doorFrW or sprite.cutW or sprite.cutN or sprite.treatAsWallOrder
            or sprite:hasProperty(flags.cutW) or sprite:hasProperty(flags.cutN) then return 'wall' end
    end
    function methods:placeWallAndDoorCheck(obj,index)
        local key=inOrder(obj)
        if not key then return index end
        local seek=key=='wall' and 'door' or 'wall'
        local entries=self:getObjects()
        local n=-1
        for i=0,entries:size()-1 do if inOrder(entries:get(i))==seek then n=i end end
        if key=='door' and n>index then return n+1 end
        if key=='wall' and n>=0 and (n<index or index<0) then return n end
        return index
    end
    function methods:recalcHashCodeObjects() self.hashCodeObjects=0 end
    function methods:getHashCodeObjects()
        self:recalcHashCodeObjects()
        return self.hashCodeObjects
    end
    methods.getHashCodeObjectsInt=methods.getHashCodeObjects
    do
        -- JVM identity hash values are process-local. Use distinct weak identities
        -- for the lifetime of this VM without exposing any host object address.
        local identity,setNext=setmetatable({},{__mode='k'}),1
        function api.tileIdentity(value)
            if not value then return 0 end
            if not identity[value] then
                identity[value],setNext=setNext,setNext%2147483647+1
            end
            return identity[value]
        end
        local function signedInt(n) return (n+2147483648)%4294967296-2147483648 end
        local function hash(value)
            if value and type(value.hashCode)=='function' then return value:hashCode() end
            return api.tileIdentity(value)
        end
        function methods:hashCodeNoOverride()
            local objects,bodies=self:getObjects(),self:getStaticMovingObjects()
            self:recalcHashCodeObjects()
            local total=signedInt(objects:size()+self:getHashCodeObjects())
            local function mix(n) total=signedInt(total*2+n) end
            for i=0,objects:size()-1 do mix(hash(objects:get(i))) end
            local corpses={}
            for i=0,bodies:size()-1 do
                local body=bodies:get(i)
                if api.isPreviewBody(body) or api.isPreviewAnimalBody(body) or instanceof(body,'IsoDeadBody') then
                    corpses[#corpses+1]=body
                end
            end
            mix(#corpses)
            for _,body in ipairs(corpses) do mix(hash(body)) end
            if self:hasModData() then mix(api.tileIdentity(self:getModData())) end
            mix((self:isOverlayDone() and 1 or 0)+(self.haveRoof and 2 or 0)+(self.burntOut and 4 or 0))
            mix(hash(self:getErosionData()))
            local tx=api.read_square_trap_x(self)
            if tx>0 then
                mix(tx)
                mix(api.read_square_trap_y(self))
                mix(api.read_square_trap_z(self))
            end
            mix(self:haveElectricity() and 1 or 0)
            mix(self.haveSheetRope and 1 or 0)
            return total
        end
        function methods:addAshes()
            if not api.scratchSquare(self) then return end
            local name='floors_burnt_01_'..ZombRand(1,2)
            local ash=IsoObject.new(self,name)
            ash.spriteName=name
            self:getObjects():add(ash)
            ash:transmitCompleteItemToClients()
        end
    end
    function methods:isSeenByAnyLocalPlayer()
        for i=0,(IsoPlayer.numPlayers or 0)-1 do
            if getSpecificPlayer(i) and self:isSeen(i) then return true end
        end
        return false
    end
    function methods:setTableTopObjectDirection(surface,obj,props)
        if not api.isDetachedTileObject(obj) or not obj:getSprite() then return end
        local key=IsoPropertyType
        local dir=surface:getProperties():get(key.FACING)
        local opposite=({N='S',S='N',E='W',W='E'})[dir]
        if not opposite or dir==props:get(key.FACING) then return end
        local offset=PZMath.tryParseInt(props:get(key[dir..'_OFFSET']),0)
        if offset==0 then offset=PZMath.tryParseInt(props:get(key[opposite..'_OFFSET']),0) end
        if offset~=0 then
            local sprite=IsoSpriteManager.instance:getSprite(obj:getSprite():getID()+offset)
            if sprite then obj:setSprite(sprite) end
        end
    end
    function methods:fixPlacedItemRenderOffsets()
        if not api.isDropSquare(self) then return end
        local list,seen,levels=self:getObjects(),{},{}
        for i=0,list:size()-1 do
            local obj=list:get(i)
            local h=obj.getSurfaceOffsetNoTable and PZMath.roundToInt(obj:getSurfaceOffsetNoTable()) or 0
            if h>0 and not seen[h] then
                levels[#levels+1]=h
                seen[h]=true
            end
        end
        if #levels==0 then levels[1]=0 end
        for i=0,list:size()-1 do
            local obj=list:get(i)
            if obj.isExtendedPlacement and not obj:isExtendedPlacement() and self:getWorldObjects():contains(obj) then
                local z=PZMath.roundToInt(single(obj.zoff*96))
                for j,h in ipairs(levels) do
                    if z<=h or not levels[j+1] or z<levels[j+1] then
                        obj.zoff=single(h/96)
                        break
                    end
                end
            end
        end
    end
    local function place(sq,obj,index,special)
        if not localTile(obj) or not api.isDropSquare(sq) or placing[obj] or removing[obj] then return end
        local from=obj:getSquare()
        if from and from~=sq or sq:getWorldObjects():contains(obj) then return end
        local entries=sq:getObjects()
        if entries:contains(obj) or sq:getSpecialObjects():contains(obj) then return end
        index=sq:placeWallAndDoorCheck(obj,index or -1)
        if index<0 or index>entries:size() or index%1~=0 then index=entries:size() end
        -- Earlier slots retain the positions from the source callback.
        index=math.max(observed[sq] or 0,index)
        if index>entries:size() then return end
        if not from then obj:setSquare(sq) end
        if obj:getSquare()~=sq then return end
        placing[obj]=true
        entries:add(index,obj)
        if special then sq:getSpecialObjects():add(obj) end
        cached[sq]=nil
        sq.burntOut=false
        sq.propertiesDirty=true
        sq:RecalcPropertiesIfNeeded()
        if obj.addToWorld then obj:addToWorld() end
        if api.scratchSquare and api.scratchSquare(sq) and obj.couldBePoweredByGenerator
            and obj:couldBePoweredByGenerator() then sq:getChunk():addObjectPoweredByGenerator(obj) end
        placing[obj]=nil
        sq:fixPlacedItemRenderOffsets()
        MapCollisionData.instance:squareChanged(sq)
    end
    function methods:AddTileObject(obj,index) place(self,obj,index,false) end
    function methods:AddSpecialObject(obj,index) place(self,obj,index,true) end
    methods.AddSpecialTileObject=methods.AddSpecialObject
    function methods:addTileObject(name)
        if not api.isDropSquare(self) or type(name)~='string' or name=='' then return end
        local obj=IsoObject.getNew(self,name,nil,false)
        if not obj:getSprite() then return end
        self:AddTileObject(obj)
        if obj:getObjectIndex()>=0 then return obj end
    end
    local function removable(sq,obj)
        return sq and localTile(obj) and api.isDropSquare(sq) and obj:getSquare()==sq and not placing[obj]
            and not removing[obj] and not sq:getWorldObjects():contains(obj)
            and sq:getObjects():indexOf(obj)>=(observed[sq] or 0)
            and not (obj.getResources and api.hasCraftReservations(obj:getResources()))
    end
    function api.canRelocatePanel(sq,obj)
        return api.scratchSquare(sq) and removable(sq,obj) and sq:getSpecialObjects():contains(obj)
    end
    local function unlink(sq,obj)
        if api.scratchSquare and api.scratchSquare(sq) then sq:getChunk():removeObjectPoweredByGenerator(obj) end
        sq:getObjects():remove(obj)
        sq:getSpecialObjects():remove(obj)
        cached[sq]=nil
        sq.propertiesDirty=true
        sq:RecalcPropertiesIfNeeded()
    end
    function api.unlinkTileProjection(obj)
        local sq=obj:getSquare()
        if removable(sq,obj) then unlink(sq,obj) end
    end
    local function removeTile(sq,obj,quiet)
        if not removable(sq,obj) then return -1 end
        local entries=sq:getObjects()
        local at=entries:indexOf(obj)
        removing[obj]=true
        if not quiet then
            if obj.isTableSurface and obj:isTableSurface() then
                local height=obj:getSurfaceOffset()
                for i=at+1,entries:size()-1 do
                    local nextObject=entries:get(i)
                    if localTile(nextObject) and nextObject.isTableTopObject and
                        (nextObject:isTableTopObject() or nextObject:isTableSurface()
                            and not nextObject:hasProperty(IsoPropertyType.COUNTERTOP)) then
                        nextObject.renderYOffset=nextObject:getRenderYOffset()-height
                        nextObject.sx,nextObject.sy=0,0
                    end
                end
            end
            api.fire('OnObjectAboutToBeRemoved',obj)
            at=entries:indexOf(obj)
            assert(at>=0,'cannot remove the object during OnObjectAboutToBeRemoved')
        end
        if obj.removeFromWorld then obj:removeFromWorld() end
        unlink(sq,obj)
        removing[obj]=nil
        if not quiet then
            sq:fixPlacedItemRenderOffsets()
            MapCollisionData.instance:squareChanged(sq)
        end
        if not quiet then api.fire('OnTileRemoved',obj) end
        return at
    end
    IsoObjectUtils=IsoObjectUtils or {}
    local util=IsoObjectUtils
    local function spriteGrid(obj)
        local sprite=obj and obj.getSprite and obj:getSprite()
        return sprite and sprite:getSpriteGrid()
    end
    function util.isObjectMultiSquare(obj)
        if not obj then return false end
        if IsoDoor.getDoubleDoorIndex(obj)~=-1 or IsoDoor.getGarageDoorIndex(obj)~=-1 then return true end
        local config=obj.getSpriteConfig and obj:getSpriteConfig()
        return config and config:isValidMultiSquare() or spriteGrid(obj)~=nil
    end
    local function spriteParts(obj,grid,out)
        local at,sprite=obj:getSquare(),obj:getSprite()
        if not at then return false end
        local x0=at:getX()-grid:getSpriteGridPosX(sprite)
        local y0=at:getY()-grid:getSpriteGridPosY(sprite)
        local z0=at:getZ()-grid:getSpriteGridPosZ(sprite)
        for z=0,grid:getLevels()-1 do
            for x=0,grid:getWidth()-1 do
                for y=0,grid:getHeight()-1 do
                    local sq=at:getCell():getGridSquare(x0+x,y0+y,z0+z)
                    local tile=grid:getSprite(x,y,z)
                    local entries=sq and sq.getObjects and sq:getObjects()
                    local found
                    if tile and entries then
                        for i=0,entries:size()-1 do
                            local part=entries:get(i)
                            if part and part.getSprite and part:getSprite()==tile then found=part break end
                        end
                    end
                    if not found then out:clear() return false end
                    out:add(found)
                end
            end
        end
        return true
    end
    function util.getAllMultiTileObjects(obj,out)
        local index=IsoDoor.getDoubleDoorIndex(obj)
        if index~=-1 then
            local a=IsoDoor.getDoubleDoorObject(obj,index)
            local b=IsoDoor.getDoubleDoorObject(obj,IsoDoor.getDoubleDoorPartnerIndex(index))
            if a then out:add(a) end
            if b then out:add(b) end
            return a~=nil or b~=nil
        end
        local panel=IsoDoor.getGarageDoorFirst(obj)
        if panel then
            local seen={}
            while panel and not seen[panel] do
                out:add(panel)
                seen[panel]=true
                panel=IsoDoor.getGarageDoorNext(panel)
            end
            return true
        end
        local config=obj.getSpriteConfig and obj:getSpriteConfig()
        if config and config:isValidMultiSquare() then return config:getAllMultiSquareObjects(out) end
        local grid=spriteGrid(obj)
        return grid~=nil and spriteParts(obj,grid,out)
    end
    local function tileSet(obj)
        if not localTile(obj) or not obj:getSquare() then return end
        local parts=ArrayList.new()
        if util.isObjectMultiSquare(obj) then
            if not util.getAllMultiTileObjects(obj,parts) or not parts:contains(obj) then return end
            if IsoDoor.getDoubleDoorIndex(obj)~=-1 and parts:size()~=2 then return end
            if IsoDoor.getGarageDoorIndex(obj)~=-1 and
                (IsoDoor.getGarageDoorIndex(parts:get(0))~=1 or IsoDoor.getGarageDoorIndex(parts:get(parts:size()-1))~=3) then return end
        else parts:add(obj) end
        for i=0,parts:size()-1 do
            local part=parts:get(i)
            if not removable(part:getSquare(),part) then return end
        end
        return parts
    end
    function util.safelyRemoveTileObjectFromSquare(obj)
        local parts=tileSet(obj)
        if not parts then return -1 end
        local index=-1
        for i=0,parts:size()-1 do
            local part=parts:get(i)
            local at=removeTile(part:getSquare(),part,false)
            if obj==part then index=at end
        end
        return index
    end
    function util.dumpContentsInSquare(obj)
        local parts=tileSet(obj)
        if not parts then return end
        local containers,stores={},{}
        for i=0,parts:size()-1 do
            local part=parts:get(i)
            if part.getContainerCount then
                for j=0,part:getContainerCount()-1 do
                    local inv=part:getContainerByIndex(j)
                    if not inv or not api.isScratchContainer(inv) then return end
                    containers[#containers+1]={bag=inv,square=part:getSquare()}
                end
            end
            local store=part.getResources and part:getResources()
            if store then stores[#stores+1]=store end
        end
        for _,c in ipairs(containers) do c.bag:dumpContentsInSquare(c.square) end
        for _,store in ipairs(stores) do store:dumpContentsInSquare() end
    end
    function methods:RemoveTileObject(obj,safe)
        if not removable(self,obj) then return -1 end
        if safe~=false then return util.safelyRemoveTileObjectFromSquare(obj) end
        return removeTile(self,obj,false)
    end
    function methods:transmitAddObjectToSquare(obj,index)
        if not api.scratchSquare(self) or not obj or self:getObjects():contains(obj) then return end
        self:AddTileObject(obj,index)
        if isServer() and self:getObjects():contains(obj) then obj:transmitCompleteItemToClients() end
    end
    function methods:transmitRemoveItemFromSquare(obj,safe)
        if not api.scratchSquare(self) or not obj or not self:getObjects():contains(obj) then return -1 end
        if not isServer() then return self:RemoveTileObject(obj,safe) end
        if safe~=false and util.isObjectMultiSquare(obj) then
            local list=tileSet(obj)
            if not list then return -1 end
            local index=-1
            for i=0,list:size()-1 do
                local part=list:get(i)
                local at=GameServer.RemoveItemFromMap(part)
                if part==obj then index=at end
            end
            return index
        end
        return GameServer.RemoveItemFromMap(obj)
    end
    function methods:transmitRemoveItemFromSquareOnClients(obj)
        if isServer() and api.scratchSquare(self) and obj and self:getObjects():contains(obj) then
            GameServer.RemoveItemFromMap(obj)
        end
    end
    function methods:transmitModdata()
        if isServer() and api.scratchSquare(self) then GameServer.loadModData(self) end
    end
    function methods:RemoveTileObjectErosionNoRecalc(obj) return removeTile(self,obj,true) end
    function methods:DeleteTileObject(obj)
        if not removable(self,obj) then return end
        unlink(self,obj)
    end
    local function clearWhere(sq,shouldClear)
        local entries=sq:getObjects()
        for i=entries:size()-1,observed[sq] or 0,-1 do
            local obj=entries:get(i)
            if removable(sq,obj) and shouldClear(obj:getSprite()) then unlink(sq,obj) end
        end
    end
    function methods:ClearTileObjects() clearWhere(self,function() return true end) end
    function methods:ClearTileObjectsExceptFloor()
        clearWhere(self,function(sprite) return not sprite or not sprite:hasProperty(flags.solidfloor) end)
    end
    function methods:RemoveAllWith(flag)
        clearWhere(self,function(sprite) return sprite and sprite:hasProperty(flag) end)
    end
    function methods:FixStackableObjects()
        local entries,last=self:getObjects(),nil
        for i=0,entries:size()-1 do
            local obj=entries:get(i)
            local sprite=obj and obj.getSprite and obj:getSprite()
            if sprite and not self:getWorldObjects():contains(obj) then
                local p=sprite:getProperties()
                local shift=p:getStackReplaceTileOffset()
                if shift~=0 and localTile(obj) then
                    local alt=IsoSprite.getSprite(IsoSpriteManager.instance,sprite:getID()+shift)
                    if alt then obj.sprite=alt p=alt:getProperties() else p=nil end
                end
                if p then
                    if localTile(obj) and (p:isTable() and not p:has(IsoPropertyType.COUNTERTOP) or p:isTableTop()) then
                        local height=last and last:getRenderYOffset()+last:getSurfaceOffset() or 0
                        obj.renderYOffset=single(height-(p:isSurfaceOffset() and p:getSurface() or 0))
                    end
                    if p:isTable() and obj.getRenderYOffset and obj.getSurfaceOffset then last=obj end
                end
            elseif not obj then last=nil end
        end
    end
end
function api.craftBody(parent) return bodies[parent]==true end
local function matches(obj,class)
    if class==IsoObject or class=='IsoObject' then return true end
    if api.edgeKind then
        local kind=api.edgeKind(obj)
        if kind=='door' and (class==IsoDoor or class=='IsoDoor')
            or kind=='window' and (class==IsoWindow or class=='IsoWindow')
            or kind=='frame' and (class==IsoWindowFrame or class=='IsoWindowFrame')
            or kind=='curtain' and (class==IsoCurtain or class=='IsoCurtain')
            or kind=='thumpable' and (class==IsoThumpable or class=='IsoThumpable') then return true end
    end
    if class=='IsoDeadBody' or class=='IsoMovingObject' then return bodies[obj]==true end
    if type(class)=='function' then return class(obj) end
    if type(class)=='string' and obj.getObjectName then return obj:getObjectName()==class end
    return false
end
local function find(entries,kind,pred,arg)
    for i=0,entries:size()-1 do
        local obj=entries:get(i)
        if obj and matches(obj,kind) and (not pred or pred(obj,arg)) then return obj end
    end
    return nil
end
function methods:findObject(...) return find(self:getObjects(),...) end
function methods:findSpecialObject(...) return find(self:getSpecialObjects(),...) end
function methods:getAnimalTrack() return find(self:getObjects(),api.isAnimalTrack) end
function methods:getContainerItem(name)
    return self:findObject(IsoObject,function(v)
        local inv=v.getContainer and v:getContainer()
        return inv and inv:getType()==name
    end)
end
local function acceptContainer(fn)
    if not fn then return function() return true end end
    if type(fn)=='function' then return fn end
    return function(key,inv) return fn:accept(key,inv) end
end
function methods:getObjectContainers(key,predicate,result)
    local objects=self:getObjects()
    local accept=acceptContainer(predicate)
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        if obj and obj.getContainers then obj:getContainers(key,accept,result) end
    end
    return result
end
function methods:getVehicleContainer()
    local cell=self:getCell()
    local it=cell and cell.getVehicles and cell:getVehicles():iterator()
    if not it then return end
    local x,y,z=self:getX(),self:getY(),self:getZ()
    while it:hasNext() do
        local vehicle=it:next()
        if vehicle.isIntersectingSquare and (not api.previewCar or api.previewCar(vehicle)) then
            if vehicle:isIntersectingSquare(x,y,z) then return vehicle end
        elseif math.floor(vehicle:getX())==x and math.floor(vehicle:getY())==y and math.floor(vehicle:getZ())==z then
            -- The parked projection provides a location but no hull.
            return vehicle
        end
    end
end
function methods:isVehicleIntersecting() return self:getVehicleContainer()~=nil end
function methods:canSpawnVermin()
    if getSandboxOptions():getCurrentRatIndex()<=0 or self:isVehicleIntersecting() or self:isWaterSquare()
        or not self:isSolidFloor() then return false end
    local z=self:getZ()
    if self:isOutside() and z~=0 then return false end
    if z<0 then return true end
    local zone=self:getZoneType()
    if zone=='TownZone' or zone=='TownZones' or zone=='TrailerPark' or zone=='Farm' then return true end
    if self:getSquareRegion()~=nil then return true end
    local population=self:getSquareZombiesType()
    return population=='StreetPoor' or population=='TrailerPark' or self:getLootZone()=='Poor'
end
function methods:getVehicleItemContainers(key,predicate,result)
    result=result or ArrayList.new()
    local vehicle=self:getVehicleContainer()
    if vehicle then vehicle:getVehicleItemContainers(key,acceptContainer(predicate),result) end
    return result
end
function methods:getAllContainers(key,predicate,result)
    self:getObjectContainers(key,predicate,result)
    return self:getVehicleItemContainers(key,predicate,result)
end
function methods:getAllContainersFromAdjacentSquare(dir,key,predicate,result)
    local sq=self:getAdjacentSquare(dir)
    if sq then return sq:getAllContainers(key,predicate,result) end
    return result
end
function methods:hasObject(test) return self:findObject(IsoObject,function(v) return test(v) end)~=nil end
function methods:visitStaticMovingObjects(kind,ctx,predicate,visit)
    local entries=list(self,'staticMoving')
    for i=0,entries:size()-1 do
        local obj=entries:get(i)
        if obj and matches(obj,kind) and (not predicate or predicate(obj)) then visit(ctx,obj) end
    end
    return ctx
end
local function append(entries,obj) entries:add(obj) end
function methods:getStaticMovingObjects(kind,predicate)
    if not kind then return list(self,'staticMoving') end
    return self:visitStaticMovingObjects(kind,ArrayList.new(),predicate,append)
end
function methods:getDeadBody() return find(self:getStaticMovingObjects(),'IsoDeadBody') end
function methods:getDeadBodys() return self:getStaticMovingObjects('IsoDeadBody') end
local function dead(body)
    return api.isPreviewBody(body) or api.isPreviewAnimalBody(body)
end
local farms=setmetatable({},{__mode='k'})
function api.linkAnimalBody(body,sq)
    local old=farms[body]
    if old then old:removeCorpse(body) end
    local farm=sq and DesignationZoneAnimal.getZone(sq:getX(),sq:getY(),sq:getZ(),sq:getCell())
    if farm then farm:addCorpse(body) end
    farms[body]=farm
end
do
    function methods:DoSplat(id,flip,property,offX,offZ,alpha)
        if not api.scratchSquare(self) then return end
        local objects=self:getObjects()
        for i=0,objects:size()-1 do
            local obj=objects:get(i)
            local sprite=api.isDetachedTileObject(obj) and obj:getSquare()==self and obj:getSprite()
            if sprite and sprite:getProperties():has(property)
                and (obj:getObjectName()~='Window' or not obj:isDestroyed()) then
                local mark=IsoSprite.getSprite(IsoSpriteManager.instance,id,0)
                if not mark then return end
                local list=obj.wallBloodSplats or ArrayList.new()
                obj.wallBloodSplats=list
                if list:size()<4096 then list:add(IsoWallBloodSplat.new(single(getGameTime():getWorldAgeHours()),mark)) end
                return
            end
        end
    end
    local function hit(sq,west)
        return sq and sq:testCollideAdjacent(nil,west and -1 or 0,west and 0 or -1,0)
    end
    local function wall(sq,west,alpha)
        local left=sq:getAdjacentSquare(west and IsoDirections.S or IsoDirections.W)
        local right=sq:getAdjacentSquare(west and IsoDirections.N or IsoDirections.E)
        local lo=hit(left,west) and -1 or 0
        local hi=hit(right,west) and 1 or 0
        local pair=hi>lo and ZombRand(2)==0
        if pair and hi-lo>1 then
            if ZombRand(2)==0 then hi=0 else lo=0 end
        end
        local oz=single(ZombRand(100)/300)
        local cut=west and flags.cutW or flags.cutN
        local fence=west and flags.HoppableW or flags.HoppableN
        local function side(offset)
            local v=sq:getCell():getGridSquare(sq:getX()+(west and 0 or offset),
                sq:getY()+(west and offset or 0),sq:getZ())
            if api.scratchSquare(v) and v:has(cut) and not v:has(flags.WallSE) and not v:has(fence) then return v end
        end
        local a,b=side(lo),side(hi)
        if pair and a and b then
            local n=(west and 24 or 28)+ZombRand(2)*2+(ZombRand(2)==0 and 8 or 0)
            a:DoSplat('overlay_blood_wall_01_'..(n+(west and 1 or 0)),false,cut,0,oz,alpha)
            b:DoSplat('overlay_blood_wall_01_'..(n+(west and 0 or 1)),false,cut,0,oz,alpha)
        else
            local n=(west and 0 or 4)+ZombRand(3)*8+ZombRand(4)
            if n==17 or n==19 or n==20 or n==22 then oz=0 end
            if sq:has(fence) then sq:DoSplat('overlay_blood_fence_01_'..n,false,fence,0,west and 0 or oz,alpha)
            else sq:DoSplat('overlay_blood_wall_01_'..n,false,cut,0,oz,alpha) end
        end
    end
    function methods:splatBlood(distance,alpha)
        if not api.scratchSquare(self) then return end
        alpha=math.min(1,single(single(alpha*2)*3))
        local x,y,z,cell=self:getX(),self:getY(),self:getZ(),self:getCell()
        local west,north=self,self
        for i=0,distance-1 do
            if not west and not north then break end
            if west then west=cell:getGridSquare(x-i,y,z) end
            if north then north=cell:getGridSquare(x,y-i,z) end
            if hit(west,true) then wall(west,true,alpha) west=nil end
            if hit(north,false) then wall(north,false,alpha) north=nil end
        end
    end
end
local function attachBody(sq,body)
    if not api.scratchSquare(sq) or not dead(body) then return end
    local origin=body:getSquare()
    if origin and origin~=sq then return end
    if api.isPreviewBody(body) then
        local key=body:getObjectID()
        if key:getType()~=ObjectIDType.DeadBody then return end
        local current=key:getObject()
        if current and current~=body then return end
    end
    local list=sq:getStaticMovingObjects()
    local exists=list:contains(body)
    if not origin then body:setSquare(sq) end
    if not exists then list:add(body) end
    if api.isPreviewBody(body) then
        body:addToWorld()
    else
        api.linkAnimalBody(body,sq)
    end
    sq.burntOut=false
    sq:getProperties():unset(flags.burntOut)
    sq:invalidateRenderChunkLevel(66)
    return body
end
function methods:removeCorpse(body,remote)
    if not api.scratchSquare(self) or not dead(body) or body:getSquare()~=self
        or not self:getStaticMovingObjects():contains(body) then return end
    self:invalidateRenderChunkLevel(130)
    if api.isPreviewBody(body) then
        body:removeFromWorld()
        body:removeFromSquare()
    else
        api.linkAnimalBody(body,nil)
        self:getStaticMovingObjects():remove(body)
        body:setSquare(nil)
    end
end
function methods:createAnimalCorpseFromItem(item)
    if api.editablePreview(item) and item:getFullType()=='Base.CorpseAnimal' then
        return item:loadCorpseFromByteData(nil)
    end
end
function methods:tryAddCorpseToWorld(item,x,y,visible)
    if not api.scratchSquare(self) or not api.editablePreview(item) or item:getWorldItem()
        or item:getContainer() or api.inResource(item) or not (item:isHumanCorpse() or item:isAnimalCorpse()) then return end
    if api.isPlacedCorpseItem and api.isPlacedCorpseItem(item) then return end
    x,y=single(x),single(y)
    if not (math.abs(x)<math.huge and math.abs(y)<math.huge) then return end
    local body=item:loadCorpseFromByteData(nil)
    if not dead(body) or body:getSquare() then return end
    body.x,body.y,body.z=single(self:getX()+x),single(self:getY()+y),self:getApparentZ(x,y)
    body.doRender=visible~=false
    if not attachBody(self,body) then return end
    if api.markPlacedCorpseItem then api.markPlacedCorpseItem(item,body) end
    self:getCell():addToProcessItemsRemove(item)
    return body
end
local function selectSquare(sq)
    local manager=VirtualZombieManager.instance
    manager.choices:clear()
    manager.choices:add(sq)
    return manager
end
local function corpseZombie(sq)
    return selectSquare(sq):createCorpseZombie(IsoDirections.getRandom())
end
function methods:createCorpse(actor,skeleton)
    if not api.scratchSquare(self) then return end
    if type(actor)=='boolean' then skeleton,actor=actor,corpseZombie(self) end
    if not api.isPreviewZombie(actor) or actor:getCell()~=self:getCell() or not api.scratchSquare(actor:getCurrentSquare()) then return end
    selectSquare(self)
    RandomizedWorldBase.alignCorpseToSquare(actor,self)
    actor:setFakeDead(false)
    actor:setHealth(0)
    if skeleton then
        actor:setSkeleton(true)
        actor:getHumanVisual():setSkinTextureIndex(ZombRand(1,3))
    end
    return IsoDeadBody.new(actor,true)
end
function methods:addCorpse(body,remote)
    if not api.scratchSquare(self) then return end
    if body~=nil and type(body)~='boolean' then
        attachBody(self,body)
        return
    end
    local skeleton=body
    if skeleton==nil then skeleton=ZombRand(math.max(1,15-getSandboxOptions():getTimeSinceApo()))==0 end
    local count=ZombRand(10)==0 and 50 or 14
    if ZombRand(40)==0 then count=100 end
    local chunk=self:getChunk()
    for i=1,count do
        local dx=single(single(ZombRand(3000)/1000)-1.5)
        local dy=single(single(ZombRand(3000)/1000)-1.5)
        chunk:addBloodSplat(single(self:getX()+dx),single(self:getY()+dy),self:getZ(),ZombRand(20))
    end
    local actor=corpseZombie(self)
    if not actor then return end
    actor:setX(self:getX())
    actor:setY(self:getY())
    actor:setFakeDead(false)
    actor:setHealth(0)
    if not skeleton then
        actor:dressInRandomOutfit()
        for i=1,10 do
            actor:addHole(nil)
            actor:addBlood(nil,false,true,false)
            actor:addDirt(nil,nil,false)
        end
        actor:DoCorpseInventory()
    end
    actor:setSkeleton(skeleton)
    if skeleton then actor:getHumanVisual():setSkinTextureIndex(1) end
    body=IsoDeadBody.new(actor,true)
    if body and not skeleton and ZombRand(10)==0 then
        body:setFakeDead(true)
        if ZombRand(5)==0 then body:setCrawling(true) end
    end
    return body
end
function methods:hasRainBlockingTile() return self:has(flags.solidfloor) or self:has(flags.BlockRain) end
function methods:getGrassRegrowthZone()
    local grid=api.squareGrid(self)
    if not grid then return end
    local zones=grid:getZonesAt(self:getX(),self:getY(),self:getZ())
    for i=0,zones:size()-1 do
        local zone=zones:get(i)
        if zone:getType()=='GrassRegrowth' then return zone end
    end
end
function methods:getStump()
    return self:findObject(IsoObject,function(v) return v.isStump and v:isStump() end)
end
function methods:getSheetRope()
    return self:findObject(IsoObject,function(v) return v.sheetRope==true end)
end
do
    local function direction(sq)
        for _,d in ipairs({'N','S','W','E'}) do
            if sq:has(flags['climbSheet'..d]) then return d end
        end
    end
    local function higher(sq)
        if sq:getZ()==7 then return end
        return sq:getCell():getGridSquare(sq:getX(),sq:getY(),sq:getZ()+1)
    end
    function methods:removeSheetRopeFromBottom()
        if not api.scratchSquare(self) then return end
        local side=direction(self)
        if not side then return end
        if side=='S' or side=='E' then
            api.removeSheetRopeSegment(self,side,side=='S' and 'crafted_01_4' or 'crafted_01_3')
        end
        local sq,last=self,nil
        while sq and api.scratchSquare(sq) do
            if api.removeSheetRopeSegment(sq,side) then
                last=sq
                if sq:getZ()==7 then return end
            end
            sq=higher(sq)
        end
        if last then
            local top=last:getAdjacentSquare((side=='N' or side=='S') and IsoDirections.S or IsoDirections.E)
            if top then api.removeSheetRopeSegment(top,side) end
        end
    end
    function methods:damageSpriteSheetRopeFromBottom()
        if not api.scratchSquare(self) then return end
        local rope=self:getSheetRope()
        if not rope or (rope.sheetRopeHealth or 100)>=40 then return end
        if rope.sheetRopeHealth<=0 then self:removeSheetRopeFromBottom() return end
        local side=direction(self)
        if not side then return end
        local flag=flags['climbSheet'..side]
        local sq=self
        while sq and api.scratchSquare(sq) do
            local objects=sq:getObjects()
            for i=0,objects:size()-1 do
                local o=objects:get(i)
                if o:getProperties() and o:getProperties():has(flag) then
                    local old=o:getSprite()
                    local prefix,index=(old:getName() or ''):match('^([^_]+_[^_]+_)(%d+)$')
                    if not index or tonumber(index)>14 then return end
                    local name=prefix..(tonumber(index)+40)
                    local sprite=IsoSpriteManager.instance:getSprite(name)
                    if not sprite:getProperties():has(flag) then
                        local copy=IsoSprite.new(IsoSpriteManager.instance)
                        copy:AddProperties(old)
                        copy:AddProperties(sprite)
                        copy:setName(name)
                        copy.id,copy.tileType=sprite:getID(),old:getTileType()
                        sprite=copy
                    end
                    o:setSprite(sprite)
                    o.spriteName,o.tile=name,name
                    sq:invalidateRenderChunkLevel(64)
                    break
                end
            end
            sq=higher(sq)
        end
        self:RecalcProperties()
    end
    function methods:restackSheetRope()
        if not api.scratchSquare(self) or not direction(self) then return end
        local objects=self:getObjects()
        for i=0,objects:size()-2 do
            local o=objects:get(i)
            local p=o:getProperties()
            if p and p:has(flags.climbSheetW,flags.climbSheetN,flags.climbSheetE,flags.climbSheetS) then
                objects:remove(i)
                objects:add(o)
                self:invalidateRenderChunkLevel(64)
                break
            end
        end
    end
end
function methods:getBed()
    return self:findObject(IsoObject,function(v)
        local sprite=v:getSprite()
        return sprite and sprite:getProperties() and sprite:getProperties():has(flags.bed)
    end)
end
function methods:getAnimals(out)
    out=out or ArrayList.new()
    out:clear()
    local list=self:getMovingObjects()
    for i=0,list:size()-1 do
        local v=list:get(i)
        if api.isDetachedAnimal and api.isDetachedAnimal(v) and not v:isOnHook() then out:add(v) end
    end
    return out
end
function methods:getHutchTiles(source)
    local out,list=ArrayList.new(),self:getSpecialObjects()
    for i=0,list:size()-1 do
        local v=list:get(i)
        if api.isHutch and api.isHutch(v) and (not source or v:getHutch()==source:getHutch()) then out:add(v) end
    end
    return out
end
function methods:getHutch()
    local tiles=self:getHutchTiles(nil)
    if not tiles:isEmpty() then return tiles:get(0) end
end
function methods:getButcherHook()
    local list=self:getObjects()
    for i=0,list:size()-1 do
        local v=list:get(i)
        if api.ownsButcherHook and api.ownsButcherHook(v) then return v end
    end
end
local function lastProperty(sq,key)
    local objects=sq:getObjects()
    for i=objects:size()-1,0,-1 do
        local v=objects:get(i)
        if v and v.hasProperty and v:hasProperty(key) then return v end
    end
end
function methods:getCountertopObject() return lastProperty(self,IsoPropertyType.COUNTERTOP) end
function methods:getCountertopAttachObject() return lastProperty(self,IsoPropertyType.COUNTERTOP_ATTACH) end
function methods:getObjectWithSprite(name)
    return self:findObject(IsoObject,function(obj)
        local sprite=obj.getSprite and obj:getSprite()
        return sprite and sprite:getName()==name
    end)
end
function methods:getModData()
    if not self.modData then self.modData={} end
    return self.modData
end
function methods:hasModData() return self.modData~=nil and next(self.modData)~=nil end
function methods:getProperties()
    if not self.tileProperties then self.tileProperties=PropertyContainer.new() end
    return self.tileProperties
end
function methods:RecalcPropertiesIfNeeded()
    if self.propertiesDirty then self:RecalcProperties() end
end
function methods:RecalcProperties()
    cached[self]=nil
    local properties=self:getProperties()
    local fuel=properties:get(IsoPropertyType.FUEL_AMOUNT)
    local exterior=properties:has(flags.exterior)
    local merged=PropertyContainer.new()
    local nonWaterFloor,nonWaterTrans,opaqueFloor=false,false,false
    local noHopN,noHopW,opaqueN,opaqueW=false,false,false,false
    local objects=self:getObjects()
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        local p=obj and obj.getProperties and obj:getProperties()
        if p and not p:has(flags.blueprint) then
            merged:AddProperties(p)
            local sprite=obj.getSprite and obj:getSprite()
            if sprite and sprite.forceRender then merged:set(flags.forceRender) end
            if p:has(flags.water) then nonWaterFloor=false
            else
                nonWaterFloor=nonWaterFloor or p:has(flags.solidfloor)
                nonWaterTrans=nonWaterTrans or p:has(flags.solidtrans)
                opaqueFloor=opaqueFloor or p:has(flags.solidfloor) and not p:has(flags.transparentFloor)
            end
            noHopN=noHopN or p:has(flags.collideN) and not p:has(flags.HoppableN)
            noHopW=noHopW or p:has(flags.collideW) and not p:has(flags.HoppableW)
            if not p:has(flags.WallSE) then
                opaqueN=opaqueN or p:has(flags.cutN) and not p:has(flags.transparentN)
                opaqueW=opaqueW or p:has(flags.cutW) and not p:has(flags.transparentW)
            end
        end
    end
    -- Roof metadata can be absent in a storage callback. Preserve a
    -- positive observation and never deduce sky from an omitted tile.
    if self:getRoom() or self.haveRoof then merged:unset(flags.exterior)
    elseif exterior or self.haveRoof==false and self:getRoomIDString()=='-1' then
        merged:set(flags.exterior)
    end
    if fuel~=nil then merged:set(IsoPropertyType.FUEL_AMOUNT,fuel,false) end
    if self.getRainDrop and self:getRainDrop() then merged:set(flags.HasRaindrop) end
    if self.getRainSplash and self:getRainSplash() then merged:set(flags.HasRainSplashes) end
    if self.burntOut then merged:set(flags.burntOut) end
    if nonWaterFloor and not nonWaterTrans and merged:has(flags.water) then merged:unset(flags.solidtrans) end
    if opaqueFloor then merged:unset(flags.transparentFloor) end
    if noHopN and merged:has(flags.HoppableN) then
        merged:unset(flags.canPathN) merged:unset(flags.HoppableN)
    end
    if noHopW and merged:has(flags.HoppableW) then
        merged:unset(flags.canPathW) merged:unset(flags.HoppableW)
    end
    if opaqueN then merged:unset(flags.transparentN) end
    if opaqueW then merged:unset(flags.transparentW) end
    properties:Clear()
    properties:AddProperties(merged)
    self.propertiesDirty=false
    self.isExteriorCache=properties:has(flags.exterior)
    self.isSolidFloorCache=properties:has(flags.solidfloor)
    self.solidFloor,self.solidFloorCached=nil,false
    self.isVegitationCache=properties:has(flags.vegitation)
    self:clearWater()
    if self.puddleGeometry then self.puddleGeometry.recalc=true end
end
local names={}
for _,key in ipairs(types.values()) do names[key]=key:index() end
function methods:has(k,...)
    local id=type(k)=='number' and k or names[k]
    if id~=nil then
        return self:hasObject(function(obj)
            local t=obj.getType and obj:getType()
            return t~=types.MAX and names[t]==id
        end)
    end
    return self:getProperties():has(k,...)
end
function methods:getFloor()
    return self:findObject(IsoObject,function(obj)
        local sprite=obj.getSprite and obj:getSprite()
        return sprite and sprite:getProperties():has(flags.solidfloor)
    end)
end
local function floorName(square)
    local object=square:getFloor()
    local sprite=object and object:getSprite()
    return sprite and sprite:getName() or ''
end
function methods:hasNaturalFloor()
    local name=floorName(self)
    return name:find('blends_natural_01',1,true)==1 or name:find('floors_exterior_natural',1,true)==1
end
local function naturalTile(name)
    return name:find('blends_natural_01',1,true) or name:find('floors_exterior_natural_01',1,true)
end
function methods:hasSand()
    local name=floorName(self)
    if not naturalTile(name) then return false end
    return name=='blends_natural_01_0' or name=='blends_natural_01_5'
        or name=='blends_natural_01_6' or name=='blends_natural_01_7'
        or name:find('floors_exterior_natural_24',1,true)~=nil
end
local dirt={}
for _,i in ipairs({64,69,70,71,80,85,86,87}) do dirt['blends_natural_01_'..i]=true end
for i=16,19 do dirt['floors_exterior_natural_'..i]=true end
function methods:hasDirt()
    local name=floorName(self)
    return naturalTile(name)~=nil and dirt[name]==true
end
function methods:cleanSquareForStory()
    if not api.scratchSquare(self) then return end
    self:removeBlood(false,false)
    local objects=self:getObjects()
    for i=objects:size()-1,0,-1 do
        local o=objects:get(i)
        local sprite=o:getSprite()
        if o~=self:getFloor() and sprite and sprite:getProperties() and sprite:getName() then self:RemoveTileObject(o) end
    end
    local special=self:getSpecialObjects()
    for i=special:size()-1,0,-1 do self:RemoveTileObject(special:get(i)) end
    local bodies=self:getStaticMovingObjects()
    for i=bodies:size()-1,0,-1 do
        local body=bodies:get(i)
        if instanceof(body,'IsoDeadBody') and self.removeCorpse then self:removeCorpse(body,false) end
    end
    self:RecalcProperties()
    self:RecalcAllWithNeighbours(true)
end
function methods:dirtStamp()
    local function eligible(sq)
        return sq and api.scratchSquare(sq) and not sq:hasSand() and not sq:hasDirt() and sq:getFloor()~=nil
    end
    if not eligible(self) then return end
    local floor=self:getFloor()
    floor:setAttachedAnimSprite(nil)
    floor:setOverlaySprite(nil)
    local prefix='blends_natural_01_'
    local name=prefix..(ZombRand(4)==0 and 64 or 69+ZombRand(3))
    local old=floor:getSprite()
    floor:setSpriteFromName(name)
    local sprite=floor:getSprite()
    if not sprite:getProperties():has(flags.solidfloor) then
        local clone=IsoSprite.new(IsoSpriteManager.instance)
        if old then clone:AddProperties(old) end
        clone:AddProperties(sprite)
        clone:getProperties():set(flags.solidfloor)
        clone:setName(name)
        clone.id,clone.tileType=sprite:getID(),sprite:getTileType()
        floor:setSprite(clone)
    end
    floor.spriteName,floor.tile=name,name
    for _,pair in ipairs({{'N',75},{'S',72},{'E',73},{'W',74}}) do
        local sq=self:getAdjacentSquare(IsoDirections[pair[1]])
        if eligible(sq) then
            RandomizedZoneStoryBase.cleanSquareForStory(sq)
            local target=sq:getFloor()
            if target then
                target:setOverlaySprite(prefix..(pair[2]+(ZombRand(4)==0 and 0 or 4)))
                sq:RecalcAllWithNeighbours(true)
                target:addAttachedAnimSprite(target:getOverlaySprite())
            end
        end
    end
end
function methods:switchLight(active)
    if not api.scratchSquare(self) then return end
    local list=self:getObjects()
    for i=0,list:size()-1 do
        local o=list:get(i)
        if o.setActive and o:getObjectName()=='LightSwitch' then o:setActive(active) end
    end
end
function methods:removeGlassAttachments(window)
    if not api.scratchSquare(self) then return end
    local function matches(dir)
        if window:isNorth() then return dir==IsoDirections.N or dir==IsoDirections.S end
        return dir==IsoDirections.E or dir==IsoDirections.W
    end
    local list,t=self:getObjects(),IsoPropertyType
    for i=list:size()-1,0,-1 do
        local o=list:get(i)
        local p=o:getSprite() and o:getProperties()
        if p then
            local wall=p:has(t.IS_MOVE_ABLE) and (p:has(t.IS_HIGH) or p:get(t.MOVE_TYPE)=='WallObject')
            if p:has(t.ATTACHED_TO_GLASS) or (wall and matches(o:getFacing()) and o:getObjectName()=='LightSwitch') then
                self:RemoveTileObject(o)
            end
        end
    end
end
function methods:checkRoomSeen(index)
    if not api.scratchSquare(self) then return end
    local room=self:getRoom()
    if not room or not room.def or room.def:isExplored() then return end
    local player=getSpecificPlayer(index)
    if not player or not api.isPreviewActor(player) or player:getCell()~=self:getCell() or self:getZ()~=math.floor(player:getZ()) then return end
    local limit=player:getBuilding()==room:getBuilding() and 50 or 10
    local dx,dy=player:getX()-self:getX()-0.5,player:getY()-self:getY()-0.5
    if dx*dx+dy*dy<limit*limit then
        room.def:setExplored(true)
        room:onSee()
        room.seen=0
        if player:isLocalPlayer() then player:triggerMusicIntensityEvent('SeeUnexploredRoom') end
    end
end
function methods:hasFloor(north)
    if self:getProperties():has(flags.solidfloor) then return true end
    if north==nil then return false end
    local other=self:getAdjacentSquare(north and IsoDirections.N or IsoDirections.W)
    return other~=nil and other:getProperties():has(flags.solidfloor)
end
function methods:isUndergroundBlock()
    local objects=self:getObjects()
    if objects:size()~=1 then return false end
    local obj=objects:get(0)
    local sprite=obj and obj.getSprite and obj:getSprite()
    local name=sprite and sprite:getName()
    return name~=nil and name:find('underground_01',1,true)==1
end
for getter,query in pairs({getBushes='isBush',getOres='isOres',getGrassLike='isGrassLike'}) do
    methods[getter]=function(self)
        local out,objects=ArrayList.new(),self:getObjects()
        for i=0,objects:size()-1 do
            local v=objects:get(i)
            if v and v[query] and v[query](v) then out:add(v) end
        end
        return out
    end
end
function methods:getGrass()
    return self:findObject(IsoObject,function(obj) return obj.isGrass and obj:isGrass() end)
end
function methods:getBush()
    return self:findObject(IsoObject,function(obj) return obj.isBush and obj:isBush() end)
end
function methods:hasBush() return self:getBush()~=nil end
local function treeSize(obj)
    local sprite=obj:getSprite()
    local p=sprite and sprite:getProperties()
    local size=p and tonumber(p:get('tree') or '')
    return size and math.min(8,math.max(1,math.floor(size))) or 4
end
local function treeFactor(tree,actor)
    local mod=1
    local info=actor and actor.getDescriptor and actor:getDescriptor()
    if info and info.isCharacterProfession then
        if info:isCharacterProfession(CharacterProfession.PARK_RANGER) then mod=1.5 end
        if info:isCharacterProfession(CharacterProfession.LUMBERJACK) then mod=single(1.2) end
    end
    local size=tree:getSize()
    if size<=2 then return single(single(0.8)*mod) end
    return size<=4 and single(0.5*mod) or mod
end
do
    -- Detached tree metadata is kept separate from retained
    -- terrain. Construction does not place a new map object.
    local yields={1,1,2,3,4,5,6,8}
    local states=setmetatable({},{__mode='k'})
    local tree={getSlowFactor=treeFactor}
    function api.detachedTree(obj) return states[obj]~=nil end
    function tree:checkMoveWithWind() states[self].wind(self,true) end
    function tree:setSprite(sprite)
        states[self].setSprite(self,sprite)
        self:initTree()
    end
    function tree:reset()
        if not states[self] or not api.resetDetachedTree(self) then return end
        self.fadeAlpha,self.renderFlag,self.wasFaded,self.useTreeShader,self.cutawayAlpha=1,false,false,false,1
    end
    function tree:getRenderSquare()
        local sq,sprite=self:getSquare(),self:getSprite()
        if not sq or not sprite then return sq end
        local texture=sprite:getTextureForCurrentFrame(self:getDir(),self)
        local name=texture and texture:getName()
        if name and name:find('JUMBO',1,true) then
            local x,y=sq:getX()%8,sq:getY()%8
            if x==0 and y==7 then return sq:getAdjacentSquare(IsoDirections.S) end
            if x==7 and y==0 then return sq:getAdjacentSquare(IsoDirections.E) end
        end
        return sq
    end
    function tree:isWithinDistanceSquared(distance)
        local sq,cam=self:getSquare(),IsoCamera.frameState
        if not sq then return false end
        local dx,dy=single(sq:getX()-cam.camCharacterX),single(sq:getY()-cam.camCharacterY)
        return single(single(dx*dx)+single(dy*dy))<=single(distance*distance)
    end
    function tree:isPlayerCloseToARoom(player)
        return (player.numNearbyBuildingsRooms or 0)~=0 and not player:isInARoom() and self:isWithinDistanceSquared(9)
    end
    function tree:isPlayerInsideARoom(player)
        local room=player:isInARoom() and player:getSquare():getRoom()
        local box=room and room:getRectsBounds()
        local sq=self:getSquare()
        if not box or not sq then return false end
        local x,y=sq:getX(),sq:getY()
        return x>=box.x and y>=box.y and (x<=box.x+box.width+8 and y<=box.y+box.height+8
            or self:isWithinDistanceSquared(24))
    end
    function tree:countObscuredSeenSquaresOriginal(i,debugDraw)
        local sq,count=self:getSquare(),0
        if not sq or debugDraw then return count end
        for j=0,7 do
            local side=sq:getAdjacentSquare(IsoDirections.fromIndex(j))
            if side and side:isCanSee(i) then count=count+1 end
        end
        return count
    end
    function tree:countObscuredSeenSquares(i,stop,debugDraw,count,x,y,z,n)
        local sq=self:getSquare()
        if not sq then return count or 0 end
        if count==nil then
            local h=({[5]=8,[6]=8,[7]=12,[8]=16})[self:getSize()] or 5
            x,y,z=sq:getX(),sq:getY(),sq:getZ()
            count=self:countObscuredSeenSquares(i,stop,debugDraw,0,x,y,z,h-1)
            count=self:countObscuredSeenSquares(i,stop,debugDraw,count,x-1,y,z,h-2)
            return self:countObscuredSeenSquares(i,stop,debugDraw,count,x,y-1,z,h-2)
        end
        if debugDraw or stop==-1 or count>=stop then return count end
        for d=1,-n,-1 do
            local other=sq:getCell():getGridSquare(x+d,y+d,z)
            if other and other~=sq and other:isCanSee(i) then
                count=count+1
                if count>=stop then break end
            end
        end
        return count
    end
    function tree:getObjectName() return 'Tree' end
    function tree:getType() return self.treeType or types.MAX end
    function tree:getLogYield() return states[self].logs end
    local function privateTree(obj)
        local sq=states[obj] and obj:getSquare()
        if api.scratchSquare(sq) and obj:getObjectIndex()>=0 and sq:getObjects():contains(obj) then return sq end
    end
    local function dropProducts(sq,name,logs)
        if not api.isDropSquare(sq) then return end
        local key=name:lower()
        local acorn=key:find('oak',1,true) or name:match('^vegetation_trees_01_1[345]$')
        local cone=key:find('pine',1,true) or name:match('^vegetation_trees_01_0[89]$')
            or name:match('^vegetation_trees_01_01[01]$')
        local season=getClimateManager():getSeasonName()
        local holly=key:find('holly',1,true) and (season=='Autumn' or season=='Winter')
        local chance=math.min(6-logs,4)
        -- Only ordinary materials and seasonal food enter this drop path.
        for i=1,logs-1 do
            sq:AddWorldInventoryItem('Base.Log',0,0,0)
            if logs>2 then
                if acorn and Rand.NextBool(chance*2) then sq:AddWorldInventoryItem('Base.Acorn',0,0,0,false) end
                if cone and Rand.NextBool(chance) then sq:AddWorldInventoryItem('Base.Pinecone',0,0,0) end
                if holly and Rand.NextBool(chance*2) then sq:AddWorldInventoryItem('Base.HollyBerry',0,0,0,false) end
            end
        end
        for i=1,logs do
            if Rand.NextBool(chance) then sq:AddWorldInventoryItem('Base.Twigs',0,0,0) end
        end
        sq:AddWorldInventoryItem('Base.Splinters',0,0,0)
    end
    function tree:dropWood()
        local sq=privateTree(self)
        local sprite=sq and self:getSprite()
        if sprite then dropProducts(sq,sprite:getName() or '',states[self].logs) end
    end
    function tree:toppleTree(owner)
        local sq=privateTree(self)
        if not sq or owner and (not api.isPreviewActor(owner) or owner:getCell()~=sq:getCell()) then return end
        local sprite=self:getSprite()
        if not sprite or not api.idleWorldObject(self) then return end
        local name,logs=sprite:getName() or '',states[self].logs
        if sq:transmitRemoveItemFromSquare(self)<0 or sq:getObjects():contains(self) then return end
        GameServer.PlayWorldSoundServer('FallingTree',sq,70,-1)
        dropProducts(sq,name,logs)
        local description=IsoTreeJumbo.Jumbos:get(name)
        local stump=description and description:stump()
        if stump then
            local before=sq:getObjects():size()
            local template=IsoSpriteManager.instance:getSprite(stump)
            if template then
                CellLoader.DoTileObjectCreation(template,IsoObjectType.MAX,sq,sq:getCell(),sq:getX(),sq:getY(),sq:getZ(),stump)
                if sq:getObjects():size()>before then
                    local placed=sq:getObjects():get(sq:getObjects():size()-1)
                    if placed:getSprite()==template then placed:transmitCompleteItemToClients() end
                end
            end
        end
        api.retireFallenTree(self)
    end
    function tree:Damage(amount)
        if not privateTree(self) or not (math.abs(amount)<math.huge) then return end
        local s=states[self]
        s.health=math.modf(single(s.health-single(single(amount)*single(0.05))))
        if s.health<=0 then self:toppleTree() end
    end
    function tree:HitByVehicle(v,amount)
        local sq=privateTree(self)
        if not sq or not api.soundPreviewVehicle(v,sq:getCell()) then return end
        local emitter=getWorld():getFreeEmitter(sq:getX()+0.5,sq:getY()+0.5,sq:getZ())
        local id=emitter:playSound('VehicleHitTree')
        emitter:setParameterValueByName(id,'VehicleSpeed',v:getCurrentSpeedKmHour())
        api.cellWorldSound(sq:getCell(),sq:getX(),sq:getY(),sq:getZ(),20,20,nil,4,15,false,6)
        if privateTree(self)==sq then self:Damage(states[self].health) end
    end
    function tree:getSize() return self.size end
    function tree:getHealth() return states[self].health end
    function tree:getMaxHealth() return math.max(40,(self:getLogYield()-1)*80) end
    function tree:setHealth(n)
        assert(type(n)=='number' and n%1==0 and n>=-2147483648 and n<=2147483647,'invalid tree health')
        states[self].health=math.max(0,n)
    end
    function tree:initTree()
        local size=treeSize(self)
        self.treeType,self.size=types.tree,size
        states[self].logs=yields[size]
        states[self].health=self:getMaxHealth()
    end
    IsoTree={SIZE_JUMBO=5,SIZE_JUMBO_L=6,SIZE_JUMBO_XL=7,SIZE_JUMBO_XXL=8,WIDTH_JUMBO_XXL=8,MAX_SIZE=8}
    function IsoTree.new(square,sprite)
        local obj
        if type(sprite)=='string' then obj=IsoObject.new(square,sprite,false)
        elseif sprite then obj=IsoObject.new(square.getCell and square:getCell() or getCell(),square,sprite)
        else obj=IsoObject.new(square) end
        states[obj]={logs=1,health=500,wind=obj.checkMoveWithWind,setSprite=obj.setSprite}
        obj.fadeAlpha,obj.size,obj.renderFlag,obj.wasFaded,obj.useTreeShader=1,4,false,false,false
        for name,method in pairs(tree) do obj[name]=method end
        if sprite then obj:initTree() end
        return obj
    end
    function IsoTree.getNew()
        return api.takeTerrainObject and api.takeTerrainObject(true) or IsoTree.new()
    end
    api.registerObjectStream(28,IsoTree.new,function(obj) return states[obj]~=nil end,function(obj,b)
        local s=states[obj]
        b:put(s.logs) b:put(math.floor(s.health/10))
    end,function(obj,b,version,debug,containers,state)
        local logs,health=b:get(),b:get()*10
        assert(logs>=0 and health>=0,'invalid tree record')
        local props=state.sprite and state.sprite:getProperties()
        local size=props and props:get('tree')
        if size then
            size=tonumber(size)
            assert(size and size%1==0,'invalid tree size')
            size=math.min(8,math.max(1,size))
        end
        return function()
            states[obj].logs,states[obj].health=logs,health
            obj.treeType,obj.size=types.tree,size or 4
        end
    end)
end
function methods:getTree()
    local tree=self:findObject(IsoObject,function(obj)
        return obj.getType and obj:getType()==types.tree
    end)
    if tree then
        if not tree.getSize then tree.getSize=treeSize end
        if not tree.getSlowFactor then tree.getSlowFactor=treeFactor end
    end
    return tree
end
function methods:HasStairTopNorth() return self:has(types.stairsTN) end
function methods:HasStairTopWest() return self:has(types.stairsTW) end
function methods:HasStairTop() return self:HasStairTopNorth() or self:HasStairTopWest() end
function methods:HasStairsNorth() return self:HasStairTopNorth() or self:has(types.stairsMN) or self:has(types.stairsBN) end
function methods:HasStairsWest() return self:HasStairTopWest() or self:has(types.stairsMW) or self:has(types.stairsBW) end
function methods:HasStairs() return self:HasStairsNorth() or self:HasStairsWest() end
function methods:isSameStaircase(x,y,z)
    if z~=self:getZ() then return false end
    local dx,dy=x-self:getX(),y-self:getY()
    local match=dx==0 and ((self:has(types.stairsTN) and dy>=0 and dy<=2) or
        (self:has(types.stairsMN) and dy>=-1 and dy<=1) or (self:has(types.stairsBN) and dy>=-2 and dy<=0))
    if not match and dy==0 then
        match=(self:has(types.stairsTW) and dx>=0 and dx<=2) or
            (self:has(types.stairsMW) and dx>=-1 and dx<=1) or (self:has(types.stairsBW) and dx>=-2 and dx<=0)
    end
    if not match then return false end
    local sq=self:getCell():getGridSquare(x,y,z)
    return sq~=nil and sq:HasStairs()
end
function methods:getStairsDirection()
    if self:HasStairsNorth() then return IsoDirections.N end
    if self:HasStairsWest() then return IsoDirections.W end
end
function methods:getStairsHeightMin()
    if self:HasStairTop() then return single(0.66) end
    if self:has(types.stairsMN) or self:has(types.stairsMW) then return single(0.33) end
    return 0
end
function methods:getStairsHeightMax()
    if self:HasStairTop() then return 1 end
    if self:has(types.stairsMN) or self:has(types.stairsMW) then return single(0.66) end
    return 0
end
function methods:getStairsHeight(edge)
    local dir=self:getStairsDirection()
    if not dir then return 0 end
    if dir==edge then return self:getStairsHeightMax() end
    return dir:Rot180()==edge and self:getStairsHeightMin() or -1
end
function methods:isStairsEdgeBlocked(edge)
    if not self:getStairsDirection() then return false end
    local other=self:getAdjacentSquare(edge)
    return other==nil or self:getStairsHeight(edge)~=other:getStairsHeight(edge:Rot180())
end
function methods:getSlopedSurfaceDirection() return self:getProperties():getSlopedSurfaceDirection() end
function methods:hasSlopedSurface() return self:getSlopedSurfaceDirection()~=nil end
function methods:getSlopedSurfaceHeightMin() return single(self:getProperties():getSlopedSurfaceHeightMin()/100) end
function methods:getSlopedSurfaceHeightMax() return single(self:getProperties():getSlopedSurfaceHeightMax()/100) end
function methods:hasIdenticalSlopedSurface(other)
    return self:getSlopedSurfaceDirection()==other:getSlopedSurfaceDirection()
        and self:getSlopedSurfaceHeightMin()==other:getSlopedSurfaceHeightMin()
        and self:getSlopedSurfaceHeightMax()==other:getSlopedSurfaceHeightMax()
end
function methods:isSlopedSurfaceEdgeBlocked(edge)
    if not self:getSlopedSurfaceDirection() then return false end
    local other=self:getAdjacentSquare(edge)
    return other==nil or self:getSlopedSurfaceHeight(edge)~=other:getSlopedSurfaceHeight(edge:Rot180())
end
function methods:getApparentZ(dx,dy)
    dx,dy=math.min(1,math.max(0,single(dx))),math.min(1,math.max(0,single(dy)))
    local extra=PerformanceSettings and PerformanceSettings.fboRenderChunk==false and 0 or single(0.1)
    local a,b=single(single(0.3333)+extra),single(single(0.6666)+extra)
    local function height(lo,hi,axis)
        return single(self:getZ()+single(lo+single(single(hi-lo)*single(1-axis))))
    end
    if self:has(types.stairsTN) then return height(b,1,dy) end
    if self:has(types.stairsTW) then return height(b,1,dx) end
    if self:has(types.stairsMN) then return height(a,b,dy) end
    if self:has(types.stairsMW) then return height(a,b,dx) end
    if self:has(types.stairsBN) then return height(single(0.01),a,dy) end
    if self:has(types.stairsBW) then return height(single(0.01),a,dx) end
    return single(self:getZ()+self:getSlopedSurfaceHeight(dx,dy))
end
function methods:getSlopedSurfaceHeight(dx,dy)
    local dir=self:getSlopedSurfaceDirection()
    if not dir then return 0 end
    if dy==nil then
        if dir==dx then return self:getSlopedSurfaceHeightMax() end
        return dir:Rot180()==dx and self:getSlopedSurfaceHeightMin() or -1
    end
    dx,dy=math.min(1,math.max(0,single(dx))),math.min(1,math.max(0,single(dy)))
    local t
    if dir==IsoDirections.N then t=single(1-dy)
    elseif dir==IsoDirections.S then t=dy
    elseif dir==IsoDirections.W then t=single(1-dx)
    elseif dir==IsoDirections.E then t=dx
    else return 0 end
    local props=self:getProperties()
    local low,high=props:getSlopedSurfaceHeightMin(),props:getSlopedSurfaceHeightMax()
    return single(single(low+single((high-low)*t))/100)
end
function methods:TreatAsSolidFloor()
    if not self.solidFloorCached then
        self.solidFloor=self:getProperties():has(flags.solidfloor) or self:HasStairs() or self:hasSlopedSurface()
        self.solidFloorCached=true
    end
    return self.solidFloor==true
end
function methods:isSolidFloorCached() return self.solidFloorCached==true end
function methods:setSolidFloorCached(value) self.solidFloorCached=value==true end
function methods:setSolidFloor(value) self.solidFloor=value==true end
function methods:isSolidFloor()
    if self.solidFloor~=nil then return self.solidFloor end
    return self:TreatAsSolidFloor()
end
local ladderTypes={N=IsoPropertyType.LADDER_N,S=IsoPropertyType.LADDER_S,
    E=IsoPropertyType.LADDER_E,W=IsoPropertyType.LADDER_W}
function methods:getLadder()
    local objects=self:getObjects()
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        local p=obj and obj.getProperties and obj:getProperties()
        if p and (p:has(ladderTypes.N) or p:has(ladderTypes.S)
            or p:has(ladderTypes.E) or p:has(ladderTypes.W)) then return obj end
    end
end
function methods:getLadderUnder()
    for _,dir in ipairs(IsoDirections.values()) do
        local key=ladderTypes[dir:name()]
        if key then
            local neighbor=self:getAdjacentSquare(dir)
            local below=neighbor and neighbor:getSquareBelow()
            local ladder=below and below:getLadder()
            if ladder and ladder:getProperties():has(ladderTypes[dir:Rot180():name()]) then return ladder end
        end
    end
end
IsoWindow=IsoWindow or {}
function IsoWindow.isTopOfSheetRopeHere(sq,north)
    if not sq then return false end
    if north==nil then
        return sq:has(flags.climbSheetTopN) or sq:has(flags.climbSheetTopS)
            or sq:has(flags.climbSheetTopW) or sq:has(flags.climbSheetTopE)
    end
    if sq:has(north and flags.climbSheetTopN or flags.climbSheetTopW) then return true end
    local other=sq:getAdjacentSquare(north and IsoDirections.N or IsoDirections.W)
    return other~=nil and other:has(north and flags.climbSheetTopS or flags.climbSheetTopE)
end
function IsoWindow.isSheetRopeHere(sq)
    return sq~=nil and (IsoWindow.isTopOfSheetRopeHere(sq) or sq:has(flags.climbSheetW)
        or sq:has(flags.climbSheetN) or sq:has(flags.climbSheetE) or sq:has(flags.climbSheetS))
end
function IsoWindow.canClimbHere(sq)
    return sq~=nil and not sq:getProperties():has(flags.solid) and not sq:HasStairs()
end
local stairOrder={types.stairsTW,types.stairsTN,types.stairsMW,types.stairsMN,types.stairsBW,types.stairsBN}
function methods:getStairs()
    for _,t in ipairs(stairOrder) do if self:has(t) then return t end end
    return types.MAX
end
local function wall(s,north,exclude,full)
    return s:findObject(IsoObject,function(obj)
        local sprite=obj.getSprite and obj:getSprite()
        if not sprite or obj==exclude or (north~=nil and sprite:isWallSE()) then return false end
        local p=sprite:getProperties()
        local n=sprite.cutN or (full and p:has(flags.WallN))
        local w=sprite.cutW or (full and p:has(flags.WallW))
        return (north~=false and n) or (north~=true and w)
    end)
end
function methods:getWall(north) return wall(self,north,nil,false) end
function methods:hasNonHoppableWall(north)
    local side=north and 'N' or 'W'
    local list=self:getObjects()
    for i=0,list:size()-1 do
        local obj=list:get(i)
        local sprite=obj and obj.getSprite and obj:getSprite()
        if sprite and not sprite:isWallSE() then
            if api.edgeKind(obj)=='window' and obj:isNorth()==north then return true end
            local props=sprite:getProperties()
            if (sprite['cut'..side] or props:has(flags['Wall'..side]) or props:has(flags['Wall'..side..'Trans']))
                and not props:has(flags['Hoppable'..side]) and not props:has(flags['TallHoppable'..side]) then return true end
        end
    end
    return false
end
function methods:isPlayerAbleToHopWallTo(dir,other)
    if not other or not self:isAdjacentTo(other) then return false end
    local here=self
    if self:HasStairs() and self:has(types.stairsTN) or self:has(types.stairsTW) then
        here,other=self:getSquareAbove(),other:getSquareAbove()
        if not here or not other then return true end
    end
    local d=IsoDirections
    if dir==d.N or dir==d.W then return not here:hasNonHoppableWall(dir==d.N) end
    if dir==d.S or dir==d.E then return not other:hasNonHoppableWall(dir==d.S) end
    return true
end
function methods:getWallExcludingObject(north,obj) return wall(self,north,obj,true) end
function methods:getWallFull() return wall(self,nil,nil,true)~=nil end
function methods:getWallSE()
    return self:findObject(IsoObject,function(obj) return obj.isWallSE and obj:isWallSE() end)
end
function methods:getWallNW()
    return self:findObject(IsoObject,function(obj) return obj.hasProperty and obj:hasProperty(flags.WallNW) end)
end
function methods:getWallType()
    local function marked(s,k) return s and (s:has(k) or s:has(flags.WallNW)) end
    local e,s=self:getAdjacentSquare(IsoDirections.E),self:getAdjacentSquare(IsoDirections.S)
    return (marked(self,flags.WallN) and 1 or 0)+(marked(s,flags.WallN) and 2 or 0)
        +(marked(self,flags.WallW) and 4 or 0)+(marked(e,flags.WallW) and 8 or 0)
end
function methods:visitNearbySquares(ctx,predicate,visit)
    local cell,x,y,z=self:getCell(),self:getX(),self:getY(),self:getZ()
    for a=x-1,x+1 do
        for b=y-1,y+1 do
            local sq=cell:getGridSquare(a,b,z)
            if sq and predicate(self,sq) then visit(ctx,sq) end
        end
    end
    return ctx
end
function methods:visitStaticMovingObjectsInNearbySquares(kind,ctx,squarePredicate,predicate,visit)
    return self:visitNearbySquares(ctx,squarePredicate,function(out,sq)
        sq:visitStaticMovingObjects(kind,out,predicate,visit)
    end)
end
function methods:getStaticMovingObjectsInNearbySquares(kind,squarePredicate,predicate)
    return self:visitStaticMovingObjectsInNearbySquares(kind,ArrayList.new(),squarePredicate,predicate,append)
end
function methods:HasStairsBelow()
    local below=self:getSquareBelow()
    return below~=nil and below:HasStairs()
end
function methods:getFloorSquareBelow()
    local chunk=self.getChunk and self:getChunk()
    if not chunk or not chunk.getMinLevel then return nil end
    for z=self:getZ()-1,math.max(-32,chunk:getMinLevel()),-1 do
        local sq=self:getCell():getGridSquare(self:getX(),self:getY(),z)
        if sq and sq:TreatAsSolidFloor() then return sq end
    end
end
function methods:hasFloorBelow() return self:getFloorSquareBelow()~=nil end
function methods:hasFloorOverWater() return self:has(flags.water) and not self:isSolidTrans() end
function methods:HasEave() return self:has(flags.isEave) end
function methods:HasSlopedRoofWest()
    return self:has(types.WestRoofB) or self:has(types.WestRoofM) or self:has(types.WestRoofT)
end
-- The paired north query uses the same three roof tile types.
methods.HasSlopedRoofNorth=methods.HasSlopedRoofWest
function methods:HasSlopedRoof() return self:HasSlopedRoofWest() or self:HasSlopedRoofNorth() end
function methods:hasFloorAtTopOfStairs()
    if not self:getFloor() then return false end
    local south,east=self:getAdjacentSquare(IsoDirections.S),self:getAdjacentSquare(IsoDirections.E)
    return (south~=nil and south:HasStairsBelow()) or (east~=nil and east:HasStairsBelow())
end
function methods:getStairPillar()
    return self:getObjectWithSprite('carpentry_02_94') or self:getObjectWithSprite('carpentry_02_95')
end
function methods:canStand()
    if self:isSolid() then return false end
    if self:isSolidTrans() then return self:isAdjacentToWindow() or self:isAdjacentToHoppable() end
    return self:TreatAsSolidFloor()
end
function methods:hasAdjacentCanStandSquare()
    for i=1,8 do
        local sq=self:getAdjacentSquare(IsoDirections.fromIndex(i%8))
        if sq and sq:canStand() then return true end
    end
    return false
end
function methods:HasElevatedFloor()
    return self:HasStairTop() or self:has(types.stairsMN) or self:has(types.stairsMW)
end
function methods:hasProperty(flag) return self:getProperties():has(flag) end
function methods:set(key) self:getProperties():set(key) end
function methods:unset(key) self:getProperties():unset(key) end
function methods:shouldSave() return self:getZ()==0 or not self:getObjects():isEmpty() end
function methods:isRemovedAt(i,obj)
    local objects=self:getObjects()
    return i>=objects:size() or objects:get(i)~=obj
end
function methods:scoreAsWaypoint(x,y)
    local dx=math.abs(single(single(x)-single(self:getX())))
    local dy=math.abs(single(single(y)-single(self:getY())))
    return single(2-single(single(dx+dy)*5))
end
function methods:isFreeOrMidair(countOthers,ignoreBodies)
    if countOthers then
        local moving=self:getMovingObjects()
        for i=0,moving:size()-1 do
            if not ignoreBodies or not instanceof(moving:get(i),'IsoDeadBody') then return false end
        end
    end
    return self:HasStairs() or not (self:isSolid() or self:isSolidTrans() or self:has(types.tree))
end
function methods:isNotBlocked(countOthers)
    local state=freeState(self)
    if not state.valid then
        state.free=self:has(flags.solidfloor) and not self:isSolid() and not self:isSolidTrans()
        state.valid,state.explicit=true,false
    elseif not state.free then return false end
    return not countOthers or self:getMovingObjects():isEmpty()
end
function methods:getOpenAir()
    local sq,seen=self,{}
    while sq do
        if seen[sq] or not sq:has(flags.exterior) then return false end
        seen[sq]=true
        if not sq.u then
            local cell=sq:getCell()
            return sq:getZ()>=0 and cell:getGridSquare(sq:getX(),sq:getY(),sq:getZ()+1)==nil
        end
        sq=sq.u
    end
    return false
end
function methods:hasSupport()
    local objects=self:getObjects()
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        local sprite=obj and obj.getSprite and obj:getSprite()
        local p=sprite and sprite:getProperties()
        if p and (p:has(flags.solid) or not p:has(flags.halfheight) and (p:has(flags.cutN) or p:has(flags.cutW))) then
            return true
        end
    end
    local cell,x,y,z=self:getCell(),self:getX(),self:getY(),self:getZ()
    local south=cell:getGridSquare(x,y+1,z)
    if south and south:has(flags.cutN) and not south:has(flags.halfheight) then return true end
    local east=cell:getGridSquare(x+1,y,z)
    -- The reference reuses the south neighbor for its final half-height query.
    return east~=nil and east:has(flags.cutW) and south~=nil and not south:has(flags.halfheight)
end
function methods:getPlayerBuiltFloor()
    local roof=self:getRoofHideBuilding()
    if not self:getBuilding() and (not roof or roof:isEntirelyEmptyOutside()) then return self:getFloor() end
end
function methods:getThumpableWall(north)
    local obj=self:getWall(north)
    if obj and api.edgeKind(obj)=='thumpable' then return obj end
end
function methods:getHoppableWall(north)
    local list=self:getObjects()
    for i=0,list:size()-1 do
        local obj=list:get(i)
        local p=obj and obj.getSprite and obj:getSprite() and obj:getProperties()
        if p and p:has(north and flags.TallHoppableN or flags.TallHoppableW)
            and not p:has(north and flags.WallNTrans or flags.WallWTrans) then return obj end
    end
end
function methods:getThumpableWallOrHoppable(north)
    local a,b=self:getThumpableWall(north),self:getHoppableWall(north)
    if not a or not b or a==b then return a or b end
end
function methods:getIsoDoor() return self:findSpecialObject(IsoDoor) end
function methods:hasWindowFrame() return self:findObject(IsoWindowFrame)~=nil end
function methods:hasWindowOrWindowFrame()
    local objects=self:getObjects()
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        if obj and not instanceof(obj,'IsoWorldInventoryObject')
            and (self:isWindowOrWindowFrame(obj,true) or self:isWindowOrWindowFrame(obj,false)) then return true end
    end
    return false
end
function methods:getSpecialWall(north)
    local list=self:getSpecialObjects()
    for i=list:size()-1,0,-1 do
        local obj=list:get(i)
        local kind=api.edgeKind(obj)
        if kind=='thumpable' and obj:isNorth()==north and not obj:isStairs() and not obj:isCorner()
            and not obj:isBlockAllTheSquare() and (obj:isThumpable() or obj:isWindow() or obj:isDoor())
            and not (obj:isDoor() and obj:isOpen()) then
            local p=obj:getProperties()
            if not (obj:isCanPassThrough() and p and obj:getContainer() and p:has(IsoPropertyType.IS_HIGH)) then
                return obj
            end
        elseif (kind=='window' or kind=='door' and not obj:isOpen()) and obj:isNorth()==north then return obj end
    end
    if self:has(north and flags.WindowN or flags.WindowW) then
        return self:getWindowFrame(north and facing.NORTH_SOUTH or facing.EAST_WEST)
    end
end
function methods:getSpecialSolid()
    local list=self:getSpecialObjects()
    for i=0,list:size()-1 do
        local obj=list:get(i)
        if api.edgeKind(obj)=='thumpable' and not obj:isStairs() and obj:isThumpable() and obj:isBlockAllTheSquare() then
            local p=obj:getProperties()
            if not p or not p:has(flags.solidtrans) or not self:isAdjacentToWindow() and not self:isAdjacentToHoppable() then
                return obj
            end
            return nil
        end
    end
    list=self:getObjects()
    for i=0,list:size()-1 do
        local obj=list:get(i)
        if obj and obj.isMovedThumpable and obj:isMovedThumpable() then
            if not self:isAdjacentToWindow() and not self:isAdjacentToHoppable() then return obj end
            return nil
        end
    end
end
function methods:isSolid() return self:has(flags.solid) end
function methods:isSolidTrans() return self:has(flags.solidtrans) end
function methods:getGridSneakModifier(onlySolidTrans)
    local p=self:getProperties()
    if onlySolidTrans then return p:has(flags.solidtrans) and 4 or 1 end
    if p:has('CloseSneakBonus') then
        local raw=tonumber(p:get('CloseSneakBonus'))
        if raw and raw%1==0 and raw>=-2147483648 and raw<=2147483647 then return single(raw/100) end
    end
    if p:has(flags.collideN) or p:has(flags.collideW) or p:has(flags.WindowN)
        or p:has(flags.WindowW) or p:has(flags.doorN) or p:has(flags.doorW) then return 8 end
    return 1
end
function methods:isFree(countOthers)
    if countOthers and not self:getMovingObjects():isEmpty() then return false end
    local state=freeState(self)
    if state.valid and state.explicit then return state.free end
    -- Properties and tile lists are editable in the VM. Refresh
    -- derived results unless a caller supplied a valid override.
    state.free=self:HasStairs() or (self:has(flags.solidfloor) and not self:isSolid()
        and not self:isSolidTrans() and not self:has(types.tree))
    state.valid,state.explicit=true,false
    return state.free
end
do
    local shards=setmetatable({},{__mode='k'})
    function api.ownsBrokenGlass(obj) return shards[obj]==true end
    IsoBrokenGlass={}
    local function glassName() return 'IsoBrokenGlass' end
    function IsoBrokenGlass.new(cell)
        local obj=IsoObject.new(cell)
        local spriteName='brokenglass_1_'..ZombRand(4)
        obj:setSprite(IsoSpriteManager.instance:getSprite(spriteName))
        obj.spriteName=spriteName
        obj.getObjectName=glassName
        shards[obj]=true
        return obj
    end
    function methods:getBrokenGlass()
        local objects=self:getSpecialObjects()
        for i=0,objects:size()-1 do
            local obj=objects:get(i)
            if shards[obj] then return obj end
        end
    end
    function methods:addBrokenGlass()
        local existing=self:getBrokenGlass()
        if existing or not self:isFree(false) then return existing end
        if not api.isDropSquare(self) then return end
        local obj=IsoBrokenGlass.new(self:getCell())
        obj:setSquare(self)
        self:AddSpecialObject(obj)
        return self:getBrokenGlass()
    end
    function methods:getHiddenStash()
        local objects=self:getSpecialObjects()
        for i=0,objects:size()-1 do
            local obj=objects:get(i)
            local sprite=obj.getSprite and obj:getSprite()
            if sprite and (sprite:getName() or ''):lower()=='floors_interior_tilesandwood_01_62' then return obj end
        end
    end
end
function methods:isExtraFreeSquare()
    return self:isFree(false) and self:getObjects():size()<2 and not self:HasStairs() and self:hasFloor()
end
function methods:isWallSquareNW() return self:has(flags.WallN) or self:has(flags.WallW) or self:has(flags.WallNW) end
function methods:isWaterSquare()
    local floor=self:getFloor()
    local props=floor and floor.getProperties and floor:getProperties()
    return props~=nil and props:get('FloorMaterial')=='Water'
end
function methods:hasWater()
    return self:hasObject(function(obj) return obj.hasWater and obj:hasWater() end)
end
function methods:getWaterObject()
    return self:findObject(IsoObject,function(obj)
        local sprite=obj.getSprite and obj:getSprite()
        return sprite and sprite:getProperties():has(flags.water)
    end)
end
function methods:removeGrass()
    if not api.scratchSquare(self) then return false end
    local floor=self:getFloor()
    local sprite=floor and floor:getSprite()
    if not sprite or not sprite:getProperties():has('grassFloor') or not self:checkHaveGrass() then return false end
    floor:addAttachedAnimSpriteByName('blends_natural_01_87')
    local list=self:getObjects()
    for i=list:size()-1,0,-1 do
        local obj=list:get(i)
        local s=obj and obj.getSprite and obj:getSprite()
        if s and s:getProperties():has(flags.canBeRemoved) then self:DeleteTileObject(obj) end
    end
    self:RecalcProperties()
    self:RecalcAllWithNeighbours(true)
    self:flagForHotSave()
    if not self:isOutside() then return false end
    local zone=self:getGrassRegrowthZone()
    if not zone then
        local grid=api.squareGrid(self)
        if grid then zone=grid:registerZone('','GrassRegrowth',self:getX()-20,self:getY()-20,self:getZ(),40,40) end
    end
    if zone then
        local seconds=math.modf(getGameTime():getCalender():getTimeInMillis()/1000)
        zone:setLastActionTimestamp((seconds+2147483648)%4294967296-2147483648)
    end
    return true
end
function methods:checkHaveGrass()
    local tile=self:getFloor()
    if not tile or tile:getSprite() and not tile:getProperties():has(IsoPropertyType.GRASS_FLOOR) then return false end
    local layers=tile:getAttachedAnimSprite()
    if layers then
        for i=0,layers:size()-1 do
            local layer=layers:get(i)
            local sprite=layer and layer:getParentSprite()
            if sprite and sprite:getName()=='blends_natural_01_87' then return false end
        end
    end
    return true
end
function methods:getPuddleFloor()
    return self:findObject(IsoObject,function(obj)
        local sprite=obj.getSprite and obj:getSprite()
        return sprite and obj.hasWater and obj:hasWater() and sprite:getProperties():has(flags.solidfloor)
    end)
end
local lanes={[2]=4,[6]=4,[22]=4,[32]=4,[4]=2,[0]=2,[16]=2}
function methods:getPuddlesDir()
    if self:isInARoom() then return 1 end
    local result,objects=8,self:getObjects()
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        local sprites=obj and obj.attachedAnimSprite
        if sprites then
            for j=0,sprites:size()-1 do
                local instance=sprites:get(j)
                local sprite=instance and instance.parentSprite
                local name=sprite and sprite:getName()
                local line=name and name:match('^street_trafficlines_01_(%d+)$')
                if line then result=lanes[tonumber(line)] or result end
            end
        end
    end
    return result
end
local function door(sq,north)
    if not sq then return false end
    if north then return sq:has(flags.DoorWallN) or sq:has(types.doorN) end
    return sq:has(flags.DoorWallW) or sq:has(types.doorW)
end
function methods:isDoorSquare()
    return door(self,true) or door(self,false)
        or door(self:getAdjacentSquare(IsoDirections.S),true)
        or door(self:getAdjacentSquare(IsoDirections.E),false)
end
function methods:isDoorOrWallSquare() return self:isDoorSquare() or self:isWallSquare() end
function methods:isFreeWallSquare()
    local count=self:getObjects():size()
    if self:isWallSquareNW() and count<3 then return true end
    local s,e=self:getAdjacentSquare(IsoDirections.S),self:getAdjacentSquare(IsoDirections.E)
    return count<2 and ((s~=nil and s:has(flags.WallN)) or (e~=nil and e:has(flags.WallW)))
end
function methods:isGoodSquare()
    if not self:getFloor() or self:isWaterSquare() or self:isDoorSquare() or self:HasStairs() then
        return false
    end
    local n=self:getObjects():size()
    return n<=2 and (self:isWallSquareNW() or n<=1)
end
local function sharedRoom(a,b)
    local room=a:getRoom()
    if not room or not b:getRoom() then return false end
    if room==b:getRoom() then return true end
    local key=a:getRoomIDString()
    return key~=nil and key~='-1' and key==b:getRoomIDString()
end
local function adjacentChoice(origin,restrict)
    if restrict and not origin:getRoom() then return nil end
    local candidates={}
    for i=0,7 do
        local sq=origin:getAdjacentSquare(IsoDirections.fromIndex(i))
        if sq and sq:isExtraFreeSquare() and (not restrict or sharedRoom(origin,sq)) then
            candidates[#candidates+1]=sq
        end
    end
    if #candidates>0 then return candidates[1+ZombRand(#candidates)] end
end
function methods:getRandomAdjacent() return adjacentChoice(self,false) end
function methods:getRandomAdjacentFreeSameRoom() return adjacentChoice(self,true) end
function methods:isFreeWallPair(dir,both)
    local next=self:getAdjacentSquare(dir)
    if not next or not sharedRoom(self,next) or not self:canReachTo(next)
        or self:isDoorSquare() or next:isDoorSquare()
        or self:getObjects():size()>2 or next:getObjects():size()>2 then return false end
    local edge,parallel,side
    if dir==IsoDirections.N then
        if self:has(flags.WallN) or self:has(flags.WallNW) then return false end
        parallel,side=flags.WallW,IsoDirections.E
    elseif dir==IsoDirections.W or dir==IsoDirections.E then
        edge=dir==IsoDirections.W and self or next
        if edge:has(flags.WallW) or edge:has(flags.WallNW) then return false end
        parallel,side=flags.WallN,IsoDirections.S
    else return false end
    if self:has(parallel) and next:has(parallel) then return true end
    if not both then return false end
    local facing=self:getAdjacentSquare(side)
    return facing~=nil and facing:has(parallel) and self:getObjects():size()<2
        and facing:getObjects():size()<2
end
-- Workstations are created exclusively on local projections. Resolve
-- the supplied sprite and component graph before inserting either
-- member of a paired station into the square's special-object list.
local function placement(sq,definition,sprite)
    if not sq or not api.isDropSquare(sq) or not sq.AddSpecialObject then return nil end
    local obj
    if api.edgeKind(definition)=='thumpable' then
        obj,definition=definition,sprite
        if obj:getSquare()~=sq or obj:getObjectIndex()~=-1 then return nil end
    else
        local tile=IsoSpriteManager.instance:getNamedMap():get(sprite)
        if not tile then return nil end
        obj=IsoThumpable.new(getCell(),sq,tile,false,nil)
    end
    local init=api.prepareObjectEntity(obj,definition,true)
    if not init then return nil end
    return function()
        if not init() then return nil end
        obj:setHealth(obj:getMaxHealth())
        obj:setBreakSound('BreakObject')
        sq:AddSpecialObject(obj)
        if obj:getObjectIndex()>=0 then return obj end
    end
end
function methods:addWorkstationEntity(definition,sprite)
    local apply=placement(self,definition,sprite)
    if apply then return apply() end
end
function api.pairedStation(a,b,name,first,second)
    if not a or not b or a==b or not a:canReachTo(b) then return false end
    local script=api.objectDefinition(name)
    if not script then return false end
    local start,finish=placement(a,script,first),placement(b,script,second)
    if not start or not finish then return false end
    local initial=start()
    if not initial then return false end
    if finish() then return true end
    a:RemoveTileObject(initial)
    return false
end
local function wallSprite(sq,base,n,north,west,south,east,alternate)
    local text=base..(n+ZombRand(south and 4 or 2))
    local p=sq:getProperties()
    if not p then return nil end
    if south and p:has(flags.WallNW) then return base..(n+ZombRand(2)) end
    local prefix=alternate or base
    if p:has(flags.WallN) then return prefix..north end
    if p:has(flags.WallW) then return prefix..west end
    if south then
        local a,b=sq:getAdjacentSquare(IsoDirections.S),sq:getAdjacentSquare(IsoDirections.E)
        if a and a:has(flags.WallN) then return prefix..south end
        if b and b:has(flags.WallW) then return prefix..east end
    end
    return text
end
function methods:addFreezer()
    return self:addTileObject(wallSprite(self,'appliances_refrigeration_01_',48,48,49,50,51))
end
function methods:addFloodLights()
    return self:addTileObject(wallSprite(self,'lighting_outdoor_01_',48,48,49,51,50,'lighting_outdoor_01_01_'))
end
local function fixture(sq,name,...)
    local def=api.objectDefinition(name)
    if def then return sq:addWorkstationEntity(def,wallSprite(sq,...)) end
end
function methods:addHandPress() return fixture(self,'Base.Hand_Press','crafted_01_',72,72,73) end
function methods:addGrindstone() return fixture(self,'Base.Grindstone','crafted_01_',120,120,121,122,123) end
function methods:addLoom() return fixture(self,'Base.Loom','crafted_04_',72,72,73,74,75) end
function methods:addSpinningWheel()
    return fixture(self,'Base.Spinning_Wheel','crafted_04_',36,37,36,38,39)
end
function methods:spawnRandomRuralWorkstation()
    if not api.isDropSquare(self) then return end
    local n=ZombRand(7)
    if n==0 then return self:addFreezer() end
    if n==1 then return self:addFloodLights() end
    if n==2 then
        local tile=IsoSpriteManager.instance:getNamedMap():get('crafted_02_52')
        if not tile then return nil end
        local fixture=IsoBarbecue.new(getCell(),self,tile)
        self:AddTileObject(fixture)
        if fixture:getObjectIndex()>=0 then
            self:addTileObject('crafted_02_52')
            return fixture
        end
        return nil
    end
    if n==3 then return self:addHandPress() end
    if n==4 then return self:addGrindstone() end
    if n==5 then return self:addSpinningWheel() end
    return self:addLoom()
end
function methods:spawnRandomWorkstation()
    if self:isRural() then return self:spawnRandomRuralWorkstation() end
end
local seenHours=setmetatable({},{__mode='k'})
function methods:getHourLastSeen() return seenHours[self] or -2147483648 end
function methods:setHourSeenToCurrent()
    seenHours[self]=math.modf(getGameTime():getWorldAgeHours())
end
function methods:getHoursSinceLastSeen()
    return single(single(getGameTime():getWorldAgeHours())-single(self:getHourLastSeen()))
end
function methods:isWallSquare()
    if self:isWallSquareNW() then return true end
    local s,e=self:getAdjacentSquare(IsoDirections.S),self:getAdjacentSquare(IsoDirections.E)
    return (s~=nil and s:has(flags.WallN)) or (e~=nil and e:has(flags.WallW))
end
function methods:isEastOf(other) return self:getX()>other:getX() end
function methods:isWestOf(other) return self:getX()<other:getX() end
function methods:isSouthOf(other) return self:getY()>other:getY() end
function methods:isNorthOf(other) return self:getY()<other:getY() end
function methods:isDiagonalTo(other) return self:getX()~=other:getX() and self:getY()~=other:getY() end
function methods:getEdgeElement(edge,read,source)
    if edge==edges.NORTH then return read(self,facing.NORTH_SOUTH) end
    if edge==edges.WEST then return read(self,facing.EAST_WEST) end
    if edge==edges.SOUTH then
        local sq=self:getSouth(source)
        if sq then return read(sq,facing.NORTH_SOUTH) end
    elseif edge==edges.EAST then
        local sq=self:getEast(source)
        if sq then return read(sq,facing.EAST_WEST) end
    end
    return nil
end
function methods:isEdgeElement(edge,predicate,source) return self:getEdgeElement(edge,predicate,source)==true end
function methods:getEdgeElementTo(other,read,source)
    if not other or self==other then return nil end
    local result
    if self:isEastOf(other) then
        result=read(self,edges.WEST,source) or read(other,edges.EAST,source)
    elseif self:isWestOf(other) then
        result=read(other,edges.WEST,source) or read(self,edges.EAST,source)
    end
    if result then return result end
    if self:isNorthOf(other) then
        return read(other,edges.NORTH,source) or read(self,edges.SOUTH,source)
    elseif self:isSouthOf(other) then
        return read(self,edges.NORTH,source) or read(other,edges.SOUTH,source)
    end
    return nil
end
function methods:isEdgeElementTo(other,predicate,source) return self:getEdgeElementTo(other,predicate,source)==true end
local function facingQuery(name)
    return function(s,edge,source)
        if edge==facing.NORTH_SOUTH or edge==facing.EAST_WEST then
            return s:findObject(IsoObject,function(obj) return obj[name] and obj[name](obj,edge) end)
        end
        return s:getEdgeElement(edge,function(sq,f)
            return sq:findObject(IsoObject,function(obj) return obj[name] and obj[name](obj,f) end)
        end,source)
    end
end
methods.getWallHoppable=facingQuery('isHoppable')
methods.getBendable=facingQuery('isUnbentObject')
function methods:getBendableTo(other)
    return self:getEdgeElementTo(other,methods.getBendable)
end
methods.getHoppableOrWindowFrame=facingQuery('isHoppableOrWindowFrame')
function methods:getHoppable(north)
    return self:getHoppableOrWindowFrame(north and facing.NORTH_SOUTH or facing.EAST_WEST)
end
function methods:getWallHoppableTo(other,source) return self:getEdgeElementTo(other,methods.getWallHoppable,source) end
function methods:getHoppableTo(other,source)
    return self:getEdgeElementTo(other,methods.getHoppableOrWindowFrame,source)
end
function methods:isHoppable(edge,source) return self:getHoppableOrWindowFrame(edge,source)~=nil end
function methods:isHoppableTo(other,source)
    return other~=nil and not self:isDiagonalTo(other) and self:isEdgeElementTo(other,methods.isHoppable,source)
end
function methods:isWindow(edge,source)
    if edge==facing.NORTH_SOUTH then return self:hasProperty(flags.windowN) end
    if edge==facing.EAST_WEST then return self:hasProperty(flags.windowW) end
    return self:isEdgeElement(edge,methods.isWindow,source)
end
function methods:isWall(edge,source)
    if edge==facing.NORTH_SOUTH then return self:hasProperty(flags.collideN) and not self:isWindow(edge) end
    if edge==facing.EAST_WEST then return self:hasProperty(flags.collideW) and not self:isWindow(edge) end
    return self:isEdgeElement(edge,methods.isWall,source)
end
function methods:isWallTo(other,source) return self:isEdgeElementTo(other,methods.isWall,source) end
function methods:getTransparentWallTo(other)
    if not other or self==other or not self:isWallTo(other) then return end
    local function transparent(sq,window)
        return sq:has(flags.SpearOnlyAttackThrough) and not sq:has(window)
    end
    local dx,dy=other:getX()-self:getX(),other:getY()-self:getY()
    local ew,ns=dx>0 and other or self,dy>0 and other or self
    if dx~=0 and transparent(ew,flags.WindowW) then return ew:getWall() end
    if dy~=0 and transparent(ns,flags.WindowN) then return ns:getWall() end
    if dx~=0 and dy~=0 and self:getCell()==other:getCell() then
        local cell=self:getCell()
        local a=cell:getGridSquare(other:getX(),self:getY(),self:getZ())
        local b=cell:getGridSquare(self:getX(),other:getY(),self:getZ())
        return self:getTransparentWallTo(a) or self:getTransparentWallTo(b)
            or other:getTransparentWallTo(a) or other:getTransparentWallTo(b)
    end
end
function methods:isWindowTo(other,source) return self:isEdgeElementTo(other,methods.isWindow,source) end
local function facingOf(obj)
    if obj.getGridSquareEdgeFacingDirection then return obj:getGridSquareEdgeFacingDirection() end
    local t=obj.getType and obj:getType()
    if t==types.doorN or t==types.windowFN then return facing.NORTH_SOUTH end
    if t==types.doorW or t==types.windowFW then return facing.EAST_WEST end
    if obj.isNorth then return obj:isNorth() and facing.NORTH_SOUTH or facing.EAST_WEST end
end
local function kind(obj)
    if api.edgeKind and api.edgeKind(obj) then return api.edgeKind(obj) end
    local t=obj.getType and obj:getType()
    if t==types.doorN or t==types.doorW then return 'door' end
    if t==types.windowFN or t==types.windowFW then return 'window' end
    local name=obj.getObjectName and obj:getObjectName()
    if name=='Door' or name=='IsoDoor' then return 'door' end
    if name=='Window' or name=='IsoWindow' then return 'window' end
    if name=='Thumpable' or name=='IsoThumpable' then return 'thumpable' end
end
local function sameDoor(obj,side)
    local t=kind(obj)
    return (t=='door' or t=='thumpable' and obj.isDoor and obj:isDoor()) and facingOf(obj)==side
end
local function blocked(obj,side,door)
    local t=kind(obj)
    if door and t=='thumpable' and obj.isBlockedDoor then return obj:isBlockedDoor(side) end
    if door then
        if not sameDoor(obj,side) then return false end
    elseif t~='window' or facingOf(obj)~=side then return false end
    if obj.isBlocked then return obj:isBlocked(side) end
    if not obj.isBarricaded or obj:isBarricaded() then return true end
    if not door and obj.isDestroyed and obj:isDestroyed() then return false end
    local open=obj.IsOpen or obj.isOpen
    return not open or not open(obj)
end
IsoGridSquare=IsoGridSquare or {}
do
    local slow=false
    function IsoGridSquare.isbDoSlowPathfinding() return slow end
    function IsoGridSquare.setbDoSlowPathfinding(enabled) slow=enabled==true end
    local function first(list,query)
        for i=0,list:size()-1 do
local v=list:get(i)
if v and query(v) then return v end
        end
        return nil
    end
    local function zombie(o) return instanceof(o,'IsoZombie') or o.isZombie and o:isZombie() end
    local function player(o) return instanceof(o,'IsoPlayer') end
    local function character(o) return instanceof(o,'IsoGameCharacter') or api.isDetachedAnimal and api.isDetachedAnimal(o) end
    local function barricade(o) return instanceof(o,'IsoBarricade') end
    local function fire(o) return instanceof(o,'IsoFire') end
    local function ore(o) return o.isOre and o:isOre() end
    local function grave(o) return o.isGrave and o:isGrave() end
    local function can(o)
        local s=o.getSprite and o:getSprite()
        local p=s and s:getProperties()
        return p and p:has('IsTrashCan')
    end
    local function garbage(o)
        local s=o.getSprite and o:getSprite()
        local name=s and s:getName()
        return name and name:find('trash',1,true) or can(o)
    end
    local function bin(o) return can(o) and o:getContainer()~=nil end
    local function fence(o)
        if o.isHoppable and o:isHoppable() then return true end
        local name=o.getSpriteName and o:getSpriteName()
        name=name and name:lower()
        return name and (name:find('fence',1,true) or name:find('fencing',1,true))
    end
    local function hearth(o)
        local c=o.getContainer and o:getContainer()
        return c and c:getType()=='fireplace'
    end
    function methods:HasNoCharacters()
        return not first(self:getMovingObjects(),character) and not first(self:getSpecialObjects(),barricade)
    end
    function methods:getZombie() return first(self:getMovingObjects(),zombie) end
    function methods:getPlayer() return first(self:getMovingObjects(),player) end
    function methods:getZombieCount()
        local moving,count=self:getMovingObjects(),0
        for i=0,moving:size()-1 do
local o=moving:get(i)
if o and zombie(o) then count=count+1 end
        end
        return count
    end
    function methods:getFire() return first(self:getObjects(),fire) end
    function methods:haveFire() return self:getFire()~=nil end
    function IsoGridSquare.isEdgeElement(obj,side)
        return obj~=nil and obj.getGridSquareEdgeFacingDirection~=nil and obj:getGridSquareEdgeFacingDirection()==side
    end
    function IsoGridSquare.toBoolean(data)
        if not data then return false end
        local b=data[1]
        return b~=nil and b~=0
    end
    local function transfer(matrix,io,index,store)
        if index==nil and io.remaining then assert(io:remaining()>=27,'truncated square matrix') end
        local nextIndex=(index or 0)+1
        for x=1,3 do for y=1,3 do
local row=matrix[x][y]
for z=1,3 do
    if store then
        local value=row[z] and 1 or 0
        if index~=nil then io[nextIndex]=value
        elseif io.writeBoolean then io:writeBoolean(value==1)
        else io:put(value) end
    else
        local value
        if index~=nil then value=io[nextIndex] else value=io:get() end
        assert(value~=nil,'truncated square matrix')
        row[z]=value~=0
    end
    nextIndex=nextIndex+1
end
        end end
        if index~=nil then return nextIndex-1 end
    end
    function IsoGridSquare.savematrix(matrix,out,index) return transfer(matrix,out,index,true) end
    function IsoGridSquare.loadmatrix(matrix,input,index) return transfer(matrix,input,index,false) end
    function methods:savematrix(matrix,out,index) return transfer(matrix,out,index,true) end
    function methods:loadmatrix(matrix,input,index) return transfer(matrix,input,index,false) end
    function methods:HasPushable()
        return first(self:getMovingObjects(),function(o) return instanceof(o,'IsoPushableObject') end)~=nil
    end
    function methods:containsVegetation()
        return first(self:getObjects(),function(o)
local s=o.getSprite and o:getSprite()
local name=s and s:getName()
return name and name:find('vegetation',1,true)
        end)~=nil
    end
    function methods:isCommonGrass()
        local objects=self:getObjects()
        if objects:isEmpty() then return false end
        local o=objects:get(0)
        local s=o and o.getSprite and o:getSprite()
        if not s or not s:getProperties():has(flags.solidfloor) then return false end
        local name=o:getTile()
        return name=='TileFloorExt_3' or name=='TileFloorExt_4'
    end
    function methods:getDeviceData()
        local vehicle=self:getVehicleContainer()
        if vehicle then
for i=0,vehicle:getPartCount()-1 do
    local part=vehicle:getPartByIndex(i)
    local device=part and part.getDeviceData and part:getDeviceData()
    if device then return device end
end
        else
local receiver=first(self:getObjects(),api.isWaveReceiver)
if receiver then return receiver:getDeviceData() end
        end
    end
    local function dung(drop)
        local item=drop and drop.getItem and drop:getItem()
        local script=item and item:getScriptItem()
        if script and script.isDung then return item end
    end
    function methods:checkHaveDung() return first(self:getWorldObjects(),dung)~=nil end
    function methods:removeAllDung()
        local found,world=ArrayList.new(),self:getWorldObjects()
        local i=0
        while i<world:size() do
local drop=world:get(i)
local item=dung(drop)
if item and self.removeWorldObject then self:removeWorldObject(drop) end
if item and (i==world:size() or world:get(i)~=drop) then found:add(item)
else i=i+1 end
        end
        return found
    end
    function methods:disableErosion()
        local data=self:getErosionData()
        if data then data.doNothing=true end
    end
    local function collectPaths(sq,depth,visited)
        if depth>5 or not sq or visited[sq] then return 0 end
        visited[sq]=true
        local n=1
        for _,dir in ipairs({'n','s','e','w'}) do
n=n+collectPaths(sq[dir],depth+1,visited)
        end
        return n
    end
    local choices={}
    function methods:isSafeToSpawn(sq,depth)
        if sq then collectPaths(sq,depth,choices); return end
        choices={}
        local count=collectPaths(self,0,choices)
        choices={}
        return count>7
    end
    local defaultColor
    function IsoGridSquare.getDefColorInfo()
        if not defaultColor then defaultColor=ColorInfo.new() end
        return defaultColor
    end
    function methods:getDeferedCharacters() return list(self,'deferedCharacters') end
    function methods:addDeferredCharacter(actor)
        local entries=self:getDeferedCharacters()
        local tick=self:getCell().deferredCharacterTick or 0
        if tick~=(self.deferredCharacterTick or 0) then
entries:clear()
self.deferredCharacterTick=tick
        end
        entries:add(actor)
    end
    function methods:getRoofHideBuilding() return self.roofHideBuilding end
    function methods:isSpriteOnSouthOrEastWall(o)
        if barricade(o) then return o:getDir()==IsoDirections.S or o:getDir()==IsoDirections.E end
        if instanceof(o,'IsoCurtain') then return o:getType()==types.curtainS or o:getType()==types.curtainE end
        local props=o:getProperties()
        return props~=nil and (props:has(flags.attachedS) or props:has(flags.attachedE))
    end
    function methods:isWindowOrWindowFrame(o,north)
        local sprite=o and o.getSprite and o:getSprite()
        if not sprite then return false end
        if sprite:getProperties():has(north and flags.windowN or flags.windowW) then return true end
        return (instanceof(o,'IsoThumpable') and o:isWindow() or instanceof(o,'IsoWindowFrame')) and o:isNorth()==north
    end
    function methods:getGarageDoor(north)
        return first(self:getObjects(),function(o)
return o.isNorth and IsoDoor.getGarageDoorIndex(o)~=-1 and o:isNorth()==north
        end)
    end
    local function cutawayWall(sq,north)
        if not sq or sq:has(flags.WallSE) then return false end
        local window=sq:has(north and flags.WindowN or flags.WindowW)
        return window or sq:getWall(north)~=nil and (sq:has(flags.WallNW)
or sq:has(north and flags.WallN or flags.WallW)
or sq:has(north and flags.DoorWallN or flags.DoorWallW))
or sq:getGarageDoor(north)~=nil
    end
    function IsoGridSquare.hasCutawayCapableWallNorth(sq) return cutawayWall(sq,true) end
    function IsoGridSquare.hasCutawayCapableWallWest(sq) return cutawayWall(sq,false) end
    local function cutaway(sq,index)
        assert(index>=0 and index<4 and index%1==0,'invalid player index')
        local players=sq.cutawayPlayers
        if not players then players={}; sq.cutawayPlayers=players end
        local state=players[index]
        if not state then
state={active=0,target=0,untilTime=0,dissolved=false,desired=false,dissolveUntil=0}
players[index]=state
        end
        return state
    end
    function methods:setPlayerCutawayFlag(index,value,now)
        local p=cutaway(self,index)
        p.target=value%4
        if now>p.untilTime and p.active~=p.target then p.active,p.untilTime=p.target,now+750 end
    end
    local function mask(sq,index,flag,now,set)
        local current=cutaway(sq,index).target
        for bit=1,2 do
if math.floor(flag/bit)%2==1 and (math.floor(current/bit)%2==1)~=set then
    current=current+(set and bit or -bit)
end
        end
        sq:setPlayerCutawayFlag(index,current,now)
    end
    function methods:addPlayerCutawayFlag(index,flag,now) mask(self,index,flag,now,true) end
    function methods:clearPlayerCutawayFlag(index,flag,now) mask(self,index,flag,now,false) end
    function methods:getPlayerCutawayFlag(index,now)
        local p=cutaway(self,index)
        if not PerformanceSettings or PerformanceSettings.fboRenderChunk~=false or now>p.untilTime then return p.target end
        return p.active
    end
    function methods:setIsDissolved(index,value,now)
        local p=cutaway(self,index)
        p.desired=value==true
        if now>p.dissolveUntil and p.dissolved~=p.desired then p.dissolved,p.dissolveUntil=p.desired,now+750 end
    end
    function methods:getIsDissolved(index,now)
        local p=cutaway(self,index)
        if now>p.dissolveUntil then return p.desired end
        return p.dissolved
    end
    function methods:getOre() return first(self:getObjects(),ore) end
    function methods:hasGrassLike() return not self:getGrassLike():isEmpty() end
    function methods:HasTree() return self:getTree()~=nil end
    function methods:IsOnScreen(halfTileBorder)
        local frame=IsoCamera.frameState
        local x,y,z=self:getX(),self:getY(),self:getZ()
        local sx=single(IsoUtils.XToScreen(x,y,z,0)-frame.offX)
        local sy=single(IsoUtils.YToScreen(x,y,z,0)-frame.offY)
        local tree=self:HasTree()
        local radius,height,border=tree and 384 or 64,tree and 960 or 192,halfTileBorder and 64 or 0
        return sx+radius > -border and sy+64 > -border
and sx-radius < frame.offscreenWidth+border and sy-height < frame.offscreenHeight+border
    end
    function methods:interpolateLight(out,x,y)
        x=math.min(1,math.max(0,single(x)))
        y=math.min(1,math.max(0,single(y)))
        local player=IsoCamera.frameState.playerIndex
        local function corner(index)
local c=Color.new()
Color.abgrToColor(self:getVertLight(index,player) or 0,c)
return c
        end
        local top,bottom,result=Color.new(),Color.new(),Color.new()
        corner(0):interp(corner(1),x,top)
        corner(3):interp(corner(2),x,bottom)
        top:interp(bottom,y,result)
        out.r,out.g,out.b,out.a=result.r,result.g,result.b,result.a
    end
    local function manhattan(square,actor)
        local dx=math.abs(single(square:getX()-actor:getX()))
        local dy=math.abs(single(square:getY()-actor:getY()))
        local dz=math.abs(single(square:getZ()-actor:getZ()))
        return single(single(dx+dy)+dz)
    end
    function methods:FindFriend(actor,range,enemies)
        local list,follow=actor:getLocalList(),actor:getFollowingTarget()
        local nearest,best=nil,1000000
        for i=0,list:size()-1 do
local v=list:get(i)
if v~=actor and v~=follow and instanceof(v,'IsoGameCharacter')
    and not instanceof(v,'IsoZombie') and not enemies:contains(v) then
    local d=manhattan(self,v)
    if d<best then nearest,best=v,d end
    if v==IsoPlayer.getInstance() then nearest=v end
end
        end
        if best<=range then return nearest end
    end
    function methods:FindEnemy(actor,range,enemies,other,maxRange)
        local nearest,best=nil,1000000
        for i=0,enemies:size()-1 do
local v=enemies:get(i)
local d=manhattan(self,v)
if d<best and (not other or d<range and v:DistTo(other)<maxRange) then nearest,best=v,d end
        end
        if best<=range then return nearest end
    end
    function methods:hasTrashReceptacle() return first(self:getObjects(),can)~=nil end
    function methods:hasTrash() return first(self:getObjects(),garbage)~=nil end
    function methods:getTrashReceptacle() return first(self:getObjects(),bin) end
    function methods:hasFence() return first(self:getObjects(),fence)~=nil end
    function methods:hasFenceInVicinity()
        local cell=self.getCell and self:getCell() or getCell()
        for dx=-1,0 do for dy=-1,0 do
local ch=cell:getChunkForGridSquare(self:getX()+dx*8,self:getY()+dy*8,self:getZ())
if ch and ch:hasFence() then return true end
        end end
        return false
    end
    function methods:hasFireplace() return first(self:getObjects(),hearth)~=nil end
    function methods:hasGrave() return first(self:getObjects(),grave)~=nil end
    function methods:isGoodOutsideSquare() return self:isOutside() and self:isGoodSquare() end
    function methods:getLootZone()
        local grid=api.squareGrid(self)
        local zones=grid and grid:getZonesAt(self:getX(),self:getY(),0)
        if not zones then return nil end
        for i=0,zones:size()-1 do
local v=zones:get(i)
if v.type=='LootZone' then return v.name end
        end
        return nil
    end
    function methods:getNextNonItemObjectIndex(index)
        local list=self:getObjects()
        for i=index,list:size()-1 do
local o=list:get(i)
if not (instanceof(o,'IsoWorldInventoryObject') or o and o.getItem and o:getItem()
        and o:getItem():getWorldItem()==o) then return i end
        end
        return -1
    end
    function IsoGridSquare.isCharacterInSameRoom(actor,edge)
        if not actor or not edge then return false end
        local a,b=actor:getCurrentSquare(),edge:getSquareFacingCharacter(actor)
        return a~=nil and b~=nil and a:getRoom()~=nil and a:getRoom()==b:getRoom()
    end
    local function systemObject(sq,name)
        local system=SGlobalObjects.getSystemByName(name)
        return system and system:getObjectAt(sq)
    end
    function methods:getFarmingPlant() return systemObject(self,'farming') end
    function methods:hasFarmingPlant() return self:getFarmingPlant()~=nil end
    function methods:isVehicleIntersectingCrops()
        if not self:hasFarmingPlant() then return false end
        local cell,x,y=self:getCell(),self:getX(),self:getY()
        if not cell or not cell.getChunk then return false end
        for cy=math.floor((y-4)/8),math.ceil((y+4)/8)-1 do
for cx=math.floor((x-4)/8),math.ceil((x+4)/8)-1 do
    local chunk=cell:getChunk(cx,cy)
    local vehicles=chunk and chunk.vehicles
    if vehicles then
        for i=0,vehicles:size()-1 do
            local v=vehicles:get(i)
            if v:isIntersectingSquare(self) and not v:notKillCrops() then return true end
        end
    end
end
        end
        return false
    end
    function methods:checkForIntersectingCrops(v)
        if api.scratchSquare(self) and self:hasFarmingPlant() and not v:notKillCrops()
        and v:isIntersectingSquare(self) then self:destroyFarmingPlant() end
    end
    function methods:destroyFarmingPlant()
        local plant=self:getFarmingPlant()
        if plant then plant:destroyThisObject() end
    end
    function methods:getCampfire() return systemObject(self,'campfire') end
    function methods:hasLitCampfire()
        local v=self:getCampfire()
        local lit=v and rawget(v:getModData(),'isLit')
        return lit==true or lit=='true'
    end
    function methods:putOutCampfire()
        local v=self:getCampfire()
        if v then v:destroyThisObject() end
    end
    function methods:flagForHotSave()
        local chunk=self:getChunk()
        if chunk then chunk:flagForHotSave() end
    end
    function methods:invalidateRenderChunkLevel(mask)
        local chunk=self:getChunk()
        if chunk then chunk:invalidateRenderChunkLevel(self:getZ(),mask) end
    end
    function methods:hasFlies() return self.flyInfestation==true end
    function methods:setHasFlies(value)
        if self:hasFlies()~=value then self:invalidateRenderChunkLevel(value and 64 or 128) end
        self.flyInfestation=value==true
    end
    ObjectAmbientEmitters=ObjectAmbientEmitters or {}
    ObjectAmbientEmitters.ChunkData={}
    local ambient={}
    function ObjectAmbientEmitters.ChunkData.new()
        return setmetatable({objects={}},{__index=ambient,__metatable=false})
    end
    function ambient:hasObject(obj) return self.objects[obj]~=nil end
    function ambient:addObject(obj,logic)
        if not self:hasObject(obj) then self.objects[obj]=logic end
    end
    function ambient:removeObject(obj) self.objects[obj]=nil end
    function ambient:reset() self.objects={} end
    do
        local apiClass=ObjectAmbientEmitters
        local logic,manager,slot={},{},{}
        local instance,policy
        local function reset(record)
record.parameterValues[0],record.parameterValues[1]=0/0,0/0
        end
        function logic:init(obj)
self.object=obj
reset(self)
return self
        end
        function logic:stopPlaying() reset(self) end
        function logic:setParameterValue(index,emitter,id,key,value)
if self.parameterValues[index]~=value then
    self.parameterValues[index]=value
    emitter:setParameterValue(id,key,value)
end
        end
        local function derived(name,init)
local methods=setmetatable({},{__index=logic})
apiClass[name]={new=function()
    local obj=setmetatable({parameterValues={[0]=0,[1]=0}},{__index=methods,__metatable=false})
    if init then init(obj) end
    return obj
end}
return methods
        end
        for _,name in ipairs({'DoorLogic','WindowLogic','OpenWallLogic'}) do
local mt=derived(name)
local door,window=name=='DoorLogic',name=='WindowLogic'
local key=door and 'DOOR_AMBIANCE' or window and 'WINDOW_AMBIANCE' or 'OPEN_WALL_AMBIENCE'
if not door and not window then
    function mt:init(square,north)
        logic.init(self,nil)
        self.square,self.north=square,north
        return self
    end
end
function mt:getSoundName() return api.soundKeyName(key) end
function mt:isReachableSquare()
    local obj=self.object
    if obj then
        local sq=obj:getSquare()
        return sq~=nil and ParameterInside.isAdjacentToReachableSquare(sq,obj:isNorth())
    end
    return self.square~=nil and ParameterInside.isAdjacentToReachableSquare(self.square,self.north)
end
function mt:shouldPlaySound()
    return AmbientStreamManager.instance:isParameterInsideTrue() and self:isReachableSquare()
end
function mt:checkParameters(out,id)
    local v=1
    if door then
        v=self.object:IsOpen() and 1 or 0
    elseif window then
        local obj=self.object
        if not obj:IsOpen() and not obj:isDestroyed() then v=0
        else
            local a,b=obj:getBarricadeOnSameSquare(),obj:getBarricadeOnOppositeSquare()
            if a and a:isMetal() or b and b:isMetal() then v=0
            else v=1-math.max(a and a:getNumPlanks() or 0,b and b:getNumPlanks() or 0)/4 end
        end
    end
    self:setParameterValue(0,out,id,'DoorWindowOpen',v)
end
        end
        local function newManager()
policy=api.enumClass('zombie.audio.ObjectAmbientEmitters$PowerPolicy')
local data={powerPolicyMap=HashMap.new(),slots={},objects=ArrayList.new(),added=HashMap.new()}
data.powerPolicyMap:put('FactoryMachineAmbiance',policy.InteriorHydro)
data.powerPolicyMap:put('HotdogMachineAmbiance',policy.InteriorHydro)
data.powerPolicyMap:put('PayPhoneAmbiance',policy.ExteriorOK)
data.powerPolicyMap:put('StreetLightAmbiance',policy.StreetLight)
data.powerPolicyMap:put('NeonLightAmbiance',policy.ExteriorOK)
data.powerPolicyMap:put('NeonSignAmbiance',policy.ExteriorOK)
data.powerPolicyMap:put('JukeboxAmbiance',policy.InteriorHydro)
data.powerPolicyMap:put('ControlStationAmbiance',policy.InteriorHydro)
data.powerPolicyMap:put('ClockAmbiance',policy.InteriorHydro)
data.powerPolicyMap:put('GasPumpAmbiance',policy.ExteriorOK)
data.powerPolicyMap:put('LightBulbAmbiance',policy.ExteriorOK)
data.powerPolicyMap:put('ArcadeMachineAmbiance',policy.InteriorHydro)
data.powerPolicyMap:put('PylonTowerAmbience',policy.ExteriorOK)
data.powerPolicyMap:put('WaterTowerAmbience',policy.NotRequired)
for i=0,15 do data.slots[i]=setmetatable({instance=0,playing=false},{__index=slot,__metatable=false}) end
return setmetatable(data,{__index=manager,__metatable=false})
        end
        function apiClass.getInstance()
if not instance then instance=newManager() end
return instance
        end
        function apiClass.Reset()
if not instance then return end
for i=0,15 do
    local v=instance.slots[i]
    v:stopPlaying()
    v.object,v.playing=nil,false
end
        end
        function manager:shouldPlay(obj,rule)
return obj~=nil and obj:getObjectIndex()~=-1 and rule:shouldPlaySound()
        end
        function manager:getExistingSlot(obj)
for i=0,15 do if self.slots[i].object==obj then return i end end
return -1
        end
        function manager:getFreeSlot()
for i=0,15 do if not self.slots[i].playing then return i end end
return -1
        end
        function manager:stopNotPlaying()
for i=0,15 do
    local v=self.slots[i]
    if not v.playing then v:stopPlaying() v.object=nil end
end
        end
        function slot:playSound(obj,rule)
if not api.scratchSquare(obj:getSquare()) then return end
if not self.emitter then self.emitter=DummySoundEmitter.new() end
local out=self.emitter
local point=obj:getFacingPosition(Vector2.new())
out:setPos(point.x,point.y,obj:getZ())
self.object,self.logic=obj,rule
local name=rule:getSoundName()
if not out:isPlaying(name) then
    out:stopAll()
    self.instance=out:playSoundImpl(name,nil)
    if rule.startPlaying then rule:startPlaying(out,self.instance) end
end
if rule.checkParameters then rule:checkParameters(out,self.instance) end
self.playing=true
out:tick()
        end
        function slot:stopPlaying()
if self.emitter and self.instance~=0 then
    self.logic:stopPlaying(self.emitter,self.instance)
    if self.emitter:hasSustainPoints(self.instance) then self.emitter:triggerCue(self.instance)
    else self.emitter:stopAll() end
    self.instance=0
end
        end
        local pool={}
        local function release(record)
record.object,record.logic=nil,nil
if #pool<256 then pool[#pool+1]=record end
        end
        function apiClass.addObjectLambda(obj,rule)
apiClass.getInstance():addObject(obj,rule)
return true
        end
        function manager:addObject(obj,rule)
if isServer() or self.added:containsKey(obj) or obj:getObjectIndex()==-1 or not api.scratchSquare(obj:getSquare()) then return end
local edge=rule.edge
local limit=edge and 10 or rule.powerPolicy and rule.powerPolicy~=policy.NotRequired and 30 or 15
for i=0,(IsoPlayer.numPlayers or 0)-1 do
    local p=getSpecificPlayer(i)
    if api.isPreviewPlayer(p) and p:getCell()==obj:getCell() and (not edge or math.floor(p:getZ())==obj:getZ()) then
        local dx,dy=p:getX()-obj:getX()-0.5,p:getY()-obj:getY()-0.5
        if dx*dx+dy*dy<=limit*limit then
            local record=table.remove(pool) or {}
            record.object,record.logic=obj,rule
            self.objects:add(record)
            self.added:put(obj,record)
            return
        end
    end
end
        end
        function manager:removeObject(obj)
if isServer() then return end
local record=self.added:remove(obj)
if record then self.objects:remove(record) release(record) end
        end
        function manager:addObjectsFromChunks()
local mid=math.floor(IsoChunkMap.chunkGridWidth/2)
for i=0,(IsoPlayer.numPlayers or 0)-1 do
    local p=getSpecificPlayer(i)
    local cell=api.isPreviewPlayer(p) and p:getCell()
    local map=api.scratchCell(cell) and cell:getChunkMap(i)
    if map and not map.ignore then
        for y=mid-3,mid+3 do for x=mid-3,mid+3 do
            local ch=map:getChunk(x,y)
            local data=ch and ch.objectEmitterData
            if data then for obj,rule in pairs(data.objects) do apiClass.addObjectLambda(obj,rule) end end
        end end
    end
end
        end
        function manager:update()
if isServer() then return end
self:addObjectsFromChunks()
for i=0,15 do self.slots[i].playing=false end
local ordered={}
for i=0,self.objects:size()-1 do
    local row=self.objects:get(i)
    local obj=row.object
    if self:shouldPlay(obj,row.logic) then
        local pos=obj:getFacingPosition(Vector2.new())
        row.distSq=FMODParameterUtils.getClosestListenerDistanceSquared(pos.x,pos.y,obj:getZ())
        row.order=i
        ordered[#ordered+1]=row
    end
end
table.sort(ordered,function(a,b) return a.distSq<b.distSq or a.distSq==b.distSq and a.order<b.order end)
local count=math.min(#ordered,16)
for pass=1,2 do
    for i=1,count do
        local row=ordered[i]
        if self:shouldPlay(row.object,row.logic) then
            local idx=self:getExistingSlot(row.object)
            if pass==1 and idx>=0 then self.slots[idx]:playSound(row.object,row.logic)
            elseif pass==2 and idx<0 then
                local current=self.slots[self:getFreeSlot()]
                if current.object then current:stopPlaying() current.object=nil end
                current:playSound(row.object,row.logic)
            end
        end
    end
end
self:stopNotPlaying()
self.added:clear()
for i=0,self.objects:size()-1 do release(self.objects:get(i)) end
self.objects:clear()
        end
        local keyed=derived('AmbientSoundLogic',function(v)
apiClass.getInstance()
v.powerPolicy,v.hasGeneratorParameter=policy.NotRequired,false
        end)
        function keyed:init(obj)
logic.init(self,obj)
local name=self:getSoundName()
self.powerPolicy=apiClass.getInstance().powerPolicyMap:get(name) or policy.NotRequired
if self.powerPolicy~=policy.NotRequired then
    local sound=GameSounds.getSound(name)
    self.hasGeneratorParameter=sound~=nil and sound:numClipsUsingParameter(false,'Generator')>0
end
return self
        end
        function keyed:getSoundName() return self.object:getProperty(IsoPropertyType.AMBIENT_SOUND) end
        function keyed:shouldPlaySound()
local obj,mode=self.object,self.powerPolicy
local square=obj:getSquare()
if not square then return false end
if instanceof(obj,'IsoLightSwitch') then
    if not obj:isActivated() then return false end
    local grid=obj:getSpriteGrid()
    if grid and (grid:getSpriteGridPosX(obj:getSprite())~=0 or grid:getSpriteGridPosY(obj:getSprite())~=0) then return false end
end
if mode==policy.InteriorHydro then
    if not (square:haveElectricity() or obj:hasGridPower() and (square:isInARoom() or square.associatedBuilding)) then return false end
elseif mode==policy.ExteriorOK then
    if not (square:haveElectricity() or obj:hasGridPower()) then return false end
elseif mode==policy.StreetLight then
    if not obj:hasGridPower() or getGameTime():getNight()<0.5 then return false end
end
if mode~=policy.NotRequired and not obj:hasGridPower() and not self.hasGeneratorParameter then return false end
return obj:hasProperty(IsoPropertyType.AMBIENT_SOUND)
        end
        local function power(self,out,id)
self:setParameterValue(0,out,id,'Generator',self.object:hasGridPower() and 0 or 1)
        end
        function keyed:checkParameters(out,id)
if self.powerPolicy~=policy.NotRequired then power(self,out,id) end
if instanceof(self.object,'IsoLightSwitch') then self:setParameterValue(1,out,id,'LightSwitch',self.object:isActivated() and 1 or 0) end
        end
        local fridge=derived('FridgeHumLogic',function(v) v.choice=-1 end)
        local names={'FRIDGE_HUM_A','FRIDGE_HUM_B','FRIDGE_HUM_C','FRIDGE_HUM_D','FRIDGE_HUM_E','FRIDGE_HUM_F'}
        function fridge:init(obj)
logic.init(self,obj)
self.choice=ZombRand(#names)
return self
        end
        function fridge:shouldPlaySound()
local stock=self.object:getContainerByEitherType('fridge','freezer')
return stock~=nil and stock:isPowered()
        end
        function fridge:getSoundName() return api.soundKeyName(names[self.choice+1]) end
        fridge.checkParameters=power
        local tent=derived('TentAmbianceLogic')
        function tent:shouldPlaySound()
local sprite=self.object:getSprite()
local name=sprite and sprite:getName()
return name~=nil and name:sub(1,10)=='camping_01' and (sprite.tileSheetIndex==0 or sprite.tileSheetIndex==3)
        end
        function tent:getSoundName() return api.soundKeyName('TENT_AMBIANCE') end
        local drip=derived('WaterDripLogic')
        function drip:shouldPlaySound()
local sprite=self.object:getSprite()
return sprite~=nil and sprite:getProperties():has(IsoFlagType.waterPiped) and self.object:getFluidAmount()>0
        end
        function drip:getSoundName() return api.soundKeyName('WATER_DRIP') end
        function drip:startPlaying(out,id)
local value=self.object:getProperty(IsoPropertyType.SINK_TYPE)
if value then
    local sink=ParameterSinkType.SinkType
    self:setParameterValue(0,out,id,'SinkType',sink.fromString(value,sink.GENERIC):getValue())
end
        end
        local tree=derived('TreeAmbianceLogic')
        function tree:getSoundName() return api.soundKeyName('TREE_AMBIANCE') end
        function tree:startPlaying(out) out:playAmbientLoopedImpl('BirdInTree') end
        function tree:stopPlaying(out) out:stopOrTriggerSoundByName('BirdInTree') end
        function tree:shouldPlaySound() return true end
    end
    local function emitters(chunk)
        if not chunk.objectEmitterData then chunk.objectEmitterData=ObjectAmbientEmitters.ChunkData.new() end
        return chunk.objectEmitterData
    end
    function api.installChunkQueries(chunk)
        api.installLevelQueries(chunk)
        api.installOcclusion(chunk)
        function chunk:hasObjectAmbientEmitter(obj) return emitters(self):hasObject(obj) end
        function chunk:IsOnScreen(halfTileBorder)
local frame=IsoCamera.frameState
local x,y,lo,hi=self.wx*8,self.wy*8,self:getMinLevel(),self:getMaxLevel()
local x0,x1,y0,y1=math.huge,-math.huge,math.huge,-math.huge
for _,z in ipairs({lo,hi+1}) do
    for i=x,x+8,8 do for j=y,y+8,8 do
        local sx,sy=IsoUtils.XToScreen(i,j,z,0),IsoUtils.YToScreen(i,j,z,0)
        x0,x1=math.min(x0,sx),math.max(x1,sx)
        y0,y1=math.min(y0,sy),math.max(y1,sy)
    end end
end
y0=y0-FBORenderLevels.extraHeightForJumboTrees(lo,hi)
if lo==0 then y0=math.min(y0,IsoUtils.YToScreen(x,y,0,0)-960) end
return x1>frame.offX and y1>frame.offY and x0<frame.offX+frame.offscreenWidth
    and y0<frame.offY+frame.offscreenHeight
        end
        function chunk:addObjectAmbientEmitter(obj,logic) emitters(self):addObject(obj,logic) end
        function chunk:removeObjectAmbientEmitter(obj) emitters(self):removeObject(obj) end
        function chunk:isNewChunk() return self.addZombies==true end
        function chunk:flagForHotSave() if not self.preventHotSave then self.requiresHotSave=true end end
        function chunk:containsPoint(x,y)
x,y=single(x),single(y)
return x>=self.wx*8 and x<(self.wx+1)*8 and y>=self.wy*8 and y<(self.wy+1)*8
        end
        function chunk:hasFence()
for y=0,7 do for x=0,7 do
    local sq=self:getGridSquare(x,y,0)
    if sq and sq:hasFence() then return true end
end end
return false
        end
        function chunk:getVehicleWithSqlId(id)
if self.vehicles then return first(self.vehicles,function(car) return car.sqlId==id end) end
        end
        function chunk:hasVehicleWithSqlId(id) return self:getVehicleWithSqlId(id)~=nil end
    end
end
function IsoGridSquare.isBlockedDoor(obj,side) return blocked(obj,side,true) end
function methods:hasBlockedDoor(side)
    return self:findObject(IsoObject,IsoGridSquare.isBlockedDoor,side)~=nil
end
function methods:hasBlockedWindow(side)
    return self:findObject(IsoObject,function(obj) return blocked(obj,side,false) end)~=nil
end
function methods:isBlockedWindow(edge,source)
    return self:isEdgeElement(edge,methods.hasBlockedWindow,source)
end
function methods:isBlockedDoor(edge,source)
    return self:isEdgeElement(edge,methods.hasBlockedDoor,source)
end
function methods:isWindowBlockedTo(other,source)
    return self:isEdgeElementTo(other,methods.isBlockedWindow,source)
end
function methods:isDoorBlockedTo(other,source)
    return self:isEdgeElementTo(other,methods.isBlockedDoor,source)
end
function methods:isDoor(side,source)
    if side==facing.NORTH_SOUTH then return self:hasProperty(flags.doorN) end
    if side==facing.EAST_WEST then return self:hasProperty(flags.doorW) end
    return self:isEdgeElement(side,methods.isDoor,source)
end
function methods:isDoorTo(other,source) return self:isEdgeElementTo(other,methods.isDoor,source) end
function methods:isSomethingTo(other,source)
    return self:isWallTo(other,source) or self:isWindowTo(other,source) or self:isDoorTo(other,source)
end
local function onAxis(obj,side) return facingOf(obj)==side end
function methods:findEdgeObject(class,side)
    return self:findObject(class,onAxis,side)
end
function methods:findEdgeSpecialObject(class,side)
    return self:findSpecialObject(class,onAxis,side)
end
function methods:getCurtain(t)
    return self:findSpecialObject(IsoCurtain,function(c) return c:getType()==t end)
end
function methods:getThumpable(north)
    return self:findEdgeSpecialObject(IsoThumpable,north and facing.NORTH_SOUTH or facing.EAST_WEST)
end
local function asWindow(v,side) return v:isWindow() and onAxis(v,side) end
local function asHoppable(v,side) return v:isHoppable() and onAxis(v,side) end
local function along(read)
    return function(s,side,source)
        if side==facing.NORTH_SOUTH or side==facing.EAST_WEST then return read(s,side) end
        return s:getEdgeElement(side,read,source)
    end
end
methods.getDoor=along(function(s,side) return s:findSpecialObject(IsoObject,sameDoor,side) end)
methods.getThumpableWindow=along(function(s,side) return s:findSpecialObject(IsoThumpable,asWindow,side) end)
methods.getHoppableThumpable=along(function(s,side) return s:findSpecialObject(IsoThumpable,asHoppable,side) end)
methods.getWindowFrame=along(function(s,side) return s:findEdgeObject(IsoWindowFrame,side) end)
local readWindow=along(function(s,side) return s:findEdgeSpecialObject(IsoWindow,side) end)
function methods:getWindow(side,source)
    if side==nil then return self:findSpecialObject(IsoWindow) end
    return readWindow(self,side,source)
end
function methods:getDoorTo(other,source) return self:getEdgeElementTo(other,methods.getDoor,source) end
function methods:getWindowTo(other,source) return self:getEdgeElementTo(other,methods.getWindow,source) end
function methods:getWindowThumpableTo(other,source)
    return self:getEdgeElementTo(other,methods.getThumpableWindow,source)
end
function methods:IsWindow(dx,dy,dz)
    local sq=self:getCell():getGridSquare(self:getX()+dx,self:getY()+dy,self:getZ()+dz)
    return sq~=nil and (self:getWindowTo(sq)~=nil or self:getWindowThumpableTo(sq)~=nil)
end
function methods:HasDoor(north)
    return self:getDoor(north and facing.NORTH_SOUTH or facing.EAST_WEST)~=nil
end
function methods:connectedWithFloor()
    if self:getZ()==0 then return true end
    local cell=self:getCell()
    for _,dir in ipairs({IsoDirections.W,IsoDirections.E,IsoDirections.N,IsoDirections.S}) do
        local sq=self:getAdjacentSquare(dir)
        if sq and sq:hasProperty(flags.solidfloor) then return true end
        local below=cell:getGridSquare(self:getX()+dir:dx(),self:getY()+dir:dy(),self:getZ()-1)
        if below and below:getSlopedSurfaceHeight(dir:Rot180())==1 then return true end
    end
    return false
end
function methods:getWindowFrameTo(other,source) return self:getEdgeElementTo(other,methods.getWindowFrame,source) end
function methods:getHoppableThumpableTo(other)
    return self:getEdgeElementTo(other,methods.getHoppableThumpable)
end
function methods:isAdjacentToEdgeElement(read)
    for _,edge in ipairs({edges.NORTH,edges.WEST,edges.EAST,edges.SOUTH}) do
        if type(read)=='function' then
            if read(self,edge)~=nil then return true end
        elseif read:apply(self,edge)~=nil then return true end
    end
    return false
end
function methods:isAdjacentToWindow()
    return self:isAdjacentToEdgeElement(methods.getWindow) or self:isAdjacentToEdgeElement(methods.getThumpableWindow)
        or self:isAdjacentToEdgeElement(methods.getWindowFrame)
end
function methods:isAdjacentToHoppable()
    return self:isAdjacentToEdgeElement(methods.getHoppableOrWindowFrame)
        or self:isAdjacentToEdgeElement(methods.getHoppableThumpable)
end
function methods:getDoorOrWindow(north)
    local list=self:getSpecialObjects()
    for i=list:size()-1,0,-1 do
        local obj=list:get(i)
        local t=obj and kind(obj)
        if t and facingOf(obj)==(north and facing.NORTH_SOUTH or facing.EAST_WEST)
            and (t=='door' or t=='window' or t=='thumpable' and
                (obj.isDoor and obj:isDoor() or obj.isWindow and obj:isWindow())) then return obj end
    end
end
function methods:getDoorOrWindowOrWindowFrame(dir,ignoreOpen)
    local list=self:getObjects()
    for i=list:size()-1,0,-1 do
        local obj=list:get(i)
        local t=obj and kind(obj)
        if (t=='door' or t=='thumpable') and obj.getSpriteEdge and obj:getSpriteEdge(ignoreOpen)==dir then
            return obj
        elseif t=='window' or t=='frame' then
            local side=facingOf(obj)
            if side==facing.NORTH_SOUTH and dir==IsoDirections.N or side==facing.EAST_WEST and dir==IsoDirections.W then
                return obj
            end
        end
    end
end
function methods:getOpenDoor(dir)
    return self:findSpecialObject(IsoObject,function(obj)
        local t=kind(obj)
        return (t=='door' or t=='thumpable') and obj.isOpen and obj:isOpen()
            and obj.getSpriteEdge and obj:getSpriteEdge(false)==dir
    end)
end
function methods:haveDoor()
    return self:findObject(IsoObject,function(v) return kind(v)=='door' end)~=nil
end
local function doorOnEdge(s,dir,ignore,opened)
    local list=s:getSpecialObjects()
    for i=0,list:size()-1 do
        local v=list:get(i)
        local t=v and kind(v)
        if t=='door' or t=='thumpable' then
            local open=v.IsOpen or v.isOpen
            if opened==nil or open and open(v)==opened then
                if v.getSpriteEdge then
                    if v:getSpriteEdge(ignore)==dir then return true end
                elseif (ignore or open and not open(v)) and
                    (dir==IsoDirections.N and facingOf(v)==facing.NORTH_SOUTH
                     or dir==IsoDirections.W and facingOf(v)==facing.EAST_WEST) then return true end
            end
        end
    end
    return false
end
function methods:hasDoorOnEdge(dir,ignore) return doorOnEdge(self,dir,ignore) end
function methods:hasClosedDoorOnEdge(dir) return doorOnEdge(self,dir,false,false) end
function methods:hasOpenDoorOnEdge(dir) return doorOnEdge(self,dir,false,true) end
function methods:isStairBlockedTo(other)
    return other~=nil and (self:isEastOf(other) and self:HasStairTopWest()
        or self:isSouthOf(other) and self:HasStairTopNorth())
end
function methods:isBlockedTo(other,source)
    return self:isWallTo(other,source) or self:isWindowBlockedTo(other,source)
        or self:isDoorBlockedTo(other,source) or self:isStairBlockedTo(other)
end
function methods:getWallExcludingList(north,excluded)
    return self:findObject(IsoObject,function(obj)
        local sprite=obj.getSprite and obj:getSprite()
        if not sprite or sprite:isWallSE() or excluded and excluded:contains(sprite:getName()) then return false end
        if obj:hasProperty(north and flags.DoorWallN or flags.DoorWallW) then return false end
        if north then return sprite.cutN or obj:hasProperty(flags.WallN) end
        return sprite.cutW or obj:hasProperty(flags.WallW)
    end)
end
-- Sparse storage snapshots might omit an intervening wall, window or door.
-- They can establish a known obstruction but cannot establish a clear route.
local function observed(s)
    if not s or not s.getObjects then return false end
    local rows=s:getObjects()
    if rows:isEmpty() then return false end
    for i=0,rows:size()-1 do
        local obj=rows:get(i)
        if not obj or not obj.getSprite or not obj:getSprite() then return false end
        local t=kind(obj)
        if (t=='door' or t=='window') and not facingOf(obj) then return false end
        if t=='thumpable' and not obj.isBlockedDoor then return false end
    end
    for _,side in ipairs({facing.NORTH_SOUTH,facing.EAST_WEST}) do
        if s:isDoor(side) and not s:findObject(IsoObject,sameDoor,side) then return false end
        if s:isWindow(side) and not s:findObject(IsoObject,function(v)
            return kind(v)=='window' and facingOf(v)==side
        end) then return false end
    end
    return true
end
local function routeObserved(a,b)
    if not observed(a) or not observed(b) then return false end
    if not a:isDiagonalTo(b) then return true end
    local cell,z=a:getCell(),a:getZ()
    return cell and observed(cell:getGridSquare(a:getX(),b:getY(),z))
        and observed(cell:getGridSquare(b:getX(),a:getY(),z))
end
api.observedTile=observed
function methods:canReachTo(other)
    if self==other then return true end
    if not other or self:getZ()~=other:getZ() or math.abs(self:getX()-other:getX())>1
        or math.abs(self:getY()-other:getY())>1 or not routeObserved(self,other)
        or self:isBlockedTo(other) then return false end
    local except=IsoGridSquare.ignoreBlockingSprites
    if self:isSouthOf(other) and self:getWallExcludingList(true,except)
        or self:isNorthOf(other) and other:getWallExcludingList(true,except)
        or self:isEastOf(other) and self:getWallExcludingList(false,except)
        or self:isWestOf(other) and other:getWallExcludingList(false,except) then return false end
    return true
end
if not IsoGridSquare.ignoreBlockingSprites then IsoGridSquare.ignoreBlockingSprites=ArrayList.new() end
function methods:getRadius(radius)
    local half=radius<0 and math.ceil(radius/2) or math.floor(radius/2)
    return api.craftRegion(self,-half,half)
end
function methods:hasFireObject()
    return self:findObject(IsoObject,api.litCookingFire)~=nil
end
function methods:hasAdjacentFireObject()
    for i=0,7 do
        local other=self:getAdjacentSquare(IsoDirections.fromIndex(i))
        if other and routeObserved(self,other) and not self:isBlockedTo(other) and other:hasFireObject() then
            return true
        end
    end
    return false
end
return methods
"#;

const ZONE_GEOMETRY: &str = r#"
local api,f=...
local min,max,floor,sqrt,abs=math.min,math.max,math.floor,math.sqrt,math.abs
local shape,hit=ZoneGeometryType,Zone.PolygonHit
local liang={}
local clipMeta={__index=liang,__metatable=false}
LiangBarsky={}
function LiangBarsky.new() return setmetatable({},clipMeta) end
function liang:lineRectIntersect(x,y,dx,dy,left,top,right,bottom,out)
    local lo,hi=0,1
    local function edge(p,q)
        if p==0 then return q>=0 end
        local t=q/p
        if p<0 then lo=max(lo,t) else hi=min(hi,t) end
        return lo<hi
    end
    if not edge(-dx,f(x-left)) or not edge(dx,f(right-x))
        or not edge(-dy,f(y-top)) or not edge(dy,f(bottom-y)) then return false end
    if out then out[1],out[2]=lo,hi end
    return true
end
local clip=LiangBarsky.new()
local preferred={DeepForest=true,Farm=true,FarmLand=true,Forest=true,Vegitation=true,Nav=true,
    TownZone=true,TrailerPark=true}
function Zone.isPreferredZoneForSquare(kind) return preferred[kind]==true end
local zone={}
local zoneMeta={__index=zone,__metatable=false}
local instances=setmetatable({},{__mode='k'})
function api.isZone(value) return instances[value]==true end
local function copyPoints(source)
    local list=ArrayList.new()
    if source and source.size then
        for i=0,source:size()-1 do list:add(source:get(i)) end
    elseif source then
        for _,v in ipairs(source) do list:add(v) end
    end
    assert(list:size()%2==0,'zones require complete coordinate pairs')
    return list
end
local function newZone(name,kind,x,y,z,w,h,geometry,points,width,id)
    local v=setmetatable({name=name,type=kind,originalName=name,x=x or 0,y=y or 0,z=z or 0,
        w=w or 0,h=h or 0,geometryType=geometry or shape.INVALID,points=copyPoints(points),
        polylineWidth=points and width or 0,id=id,hourLastSeen=0,lastActionTimestamp=0,
        pickedXForZoneStory=0,pickedYForZoneStory=0,haveConstruction=false,totalArea=0,
        isPreferredZoneForSquare=geometry~=nil and Zone.isPreferredZoneForSquare(kind)},zoneMeta)
    instances[v]=true
    return v
end
function Zone.new(name,kind,x,y,z,w,h,geometry,points,width)
    local id=x~=nil and getRandomUUID() or nil
    return newZone(name,kind,x,y,z,w,h,geometry,points,width,id)
end
function api.zoneView(row)
    local kind=row.points and shape.Polygon or shape.INVALID
    local v=newZone(row.name,row.kind,row.x,row.y,0,row.w,row.h,kind,row.points,0,row.uuid)
    v.originalName=row.originalName
    v.hourLastSeen,v.haveConstruction,v.lastActionTimestamp=row.seen,row.construction,row.lastAction
    return v
end
local function field(key,getter,setter)
    if getter then zone[getter]=function(self) return self[key] end end
    if setter then zone[setter]=function(self,value) self[key]=value end end
end
field('name','getName','setName')
field('originalName','getOriginalName','setOriginalName')
field('type','getType','setType')
field('lastActionTimestamp','getLastActionTimestamp','setLastActionTimestamp')
field('x','getX','setX')
field('y','getY','setY')
field('z','getZ')
field('w','getWidth','setW')
field('h','getHeight','setH')
field('pickedXForZoneStory',nil,'setPickedXForZoneStory')
field('pickedYForZoneStory',nil,'setPickedYForZoneStory')
field('haveConstruction','haveCons','setHaveConstruction')
function zone:isPoint() return self.geometryType==shape.Point end
function zone:isPolygon() return self.geometryType==shape.Polygon end
function zone:isPolyline() return self.geometryType==shape.Polyline end
function zone:isRectangle() return self.geometryType==shape.INVALID end
function zone:getHoursSinceLastSeen() return f(f(getGameTime():getWorldAgeHours())-f(self.hourLastSeen)) end
function zone:setHourSeenToCurrent()
    if self.type~='Ranch' then self.hourLastSeen=math.modf(getGameTime():getWorldAgeHours()) end
end
function zone:getPointsToLua() return copyPoints(self.points) end
function zone:getPolylineLength()
    local length=0
    if not self:isPolyline() then return length end
    local values=self.points
    for i=0,values:size()-4,2 do
        local x,y=f(values:get(i+2)-values:get(i)),f(values:get(i+3)-values:get(i+1))
        length=f(length+f(sqrt(f(f(x*x)+f(y*y)))))
    end
    return length
end
function zone:toString()
    return string.format("Zone{name='%s', type='%s', x=%d, y=%d, w=%d, h=%d, id=%s}",
        self.name or 'null',self.type or 'null',self.x,self.y,self.w,self.h,self.id or 'null')
end
zoneMeta.__tostring=zone.toString
function zone:Dispose()
    self.pickedRzStory=nil
    self.points:clear()
    self.polylineOutlinePoints,self.triangles=nil,nil
    if self.spawnedZombies then self.spawnedZombies:clear() self.spawnedZombies=nil end
end
local function points(list)
    local out={}
    for i=0,list:size()-1 do out[i+1]=list:get(i) end
    return out
end
local function side(ax,ay,bx,by,x,y)
    return f(f(f(bx-ax)*f(y-ay))-f(f(x-ax)*f(by-ay)))
end
local function winding(p,x,y)
    if not p or #p<6 then return hit.Outside end
    local count=0
    local a,b=p[#p-1],p[#p]
    for i=1,#p,2 do
        local c,d=p[i],p[i+1]
        if b<=y and d>y and side(a,b,c,d,x,y)>0 then count=count+1
        elseif b>y and d<=y and side(a,b,c,d,x,y)<0 then count=count-1 end
        a,b=c,d
    end
    return count==0 and hit.Outside or hit.Inside
end
local function crosses(points,x,y,x2,y2)
    if not points or #points<6 then return false end
    local dx,dy=x2-x,y2-y
    local a,b=points[#points-1],points[#points]
    for i=1,#points,2 do
        local c,d=points[i],points[i+1]
        local u,v=c-a,d-b
        local den=dx*v-dy*u
        if den~=0 then
local t=(u*(y-b)-v*(x-a))/den
local s=(dx*(y-b)-dy*(x-a))/den
if t>=0 and t<=1 and s>=0 and s<=1 then return true end
        end
        a,b=c,d
    end
    return winding(points,(x+x2)/2,(y+y2)/2)~=hit.Outside
end
local function outline(zone,offset)
    if zone.polylineOutlinePoints then return zone.polylineOutlinePoints end
    local width=zone.polylineWidth
    if width<=0 then return nil end
offset=offset or (width%2)*0.5
    local source,segments={},{}
    for i=0,zone.points:size()-2,2 do
        local x,y=zone.points:get(i)+offset,zone.points:get(i+1)+offset
        local last=source[#source]
        if not last or x~=last.x or y~=last.y then
if last then
    local dx,dy=x-last.x,y-last.y
    local len=sqrt(dx*dx+dy*dy)
    segments[#segments+1]={x=-dy/len,y=dx/len}
end
source[#source+1]={x=x,y=y}
        end
    end
    if #source<2 then return nil end
    -- Butt ends and mitered vertices for simple supplied lines. A reversal
    -- has no unique join. It cannot establish a positive spatial match.
    local contour={}
    local function edge(i,sign)
        local a,b=segments[i-1] or segments[1],segments[i] or segments[#segments]
        local denominator=1+a.x*b.x+a.y*b.y
        if denominator<=0.000001 then return false end
        local distance=sign*width/(2*denominator)
        contour[#contour+1]=f(source[i].x+(a.x+b.x)*distance)
        contour[#contour+1]=f(source[i].y+(a.y+b.y)*distance)
        return true
    end
    for i=1,#source do if not edge(i,1) then return nil end end
    for i=#source,1,-1 do if not edge(i,-1) then return nil end end
    zone.polylineOutlinePoints=contour
    return contour
end
local function geometry(zone)
    if zone:isPolygon() then return points(zone.points) end
    if zone:isPolyline() and zone.polylineWidth>0 then return outline(zone) end
end
api.zoneOutline=outline
function zone:getZombieDensity() return api.scriptData.getZombieDensity(self,getWorld()) end
zone.getRandomUnseenSquareInZone=api.scriptData.getRandomUnseenSquareInZone
zone.getSquares=api.scriptData.getSquares
function zone:contains(x,y,z)
    if z~=self.z or x<self.x or y<self.y or x>=self.x+self.w or y>=self.y+self.h then return false end
    if self:isRectangle() then return true end
    if self:isPoint() then return false end
    return winding(geometry(self),f(x+0.5),f(y+0.5))==hit.Inside
end
function zone:isClockwise()
    if not self:isPolygon() then return false end
    local p,total=points(self.points),0
    for i=1,#p,2 do
        local j=(i+1)%#p+1
        total=f(total+f((p[j]-p[i])*(p[j+1]+p[i+1])))
    end
    return total>0
end
local function triangleArea(ax,ay,bx,by,cx,cy)
    local function length(dx,dy) return f(sqrt(f(f(dx*dx)+f(dy*dy)))) end
    local a,b,c=length(bx-ax,by-ay),length(cx-bx,cy-by),length(ax-cx,ay-cy)
    local s=f(f(f(a+b)+c)/2)
    return f(sqrt(max(0,f(f(f(s*f(s-a))*f(s-b))*f(s-c)))))
end
local function initTriangleAreas(self)
    local p=self.triangles
    local areas={}
    local total=0
    for i=1,#p,6 do
        local area=triangleArea(p[i],p[i+1],p[i+2],p[i+3],p[i+4],p[i+5])
        areas[#areas+1]=area
        total=f(total+area)
    end
    self.triangleAreas,self.totalArea=areas,total
end
-- Triangulate simple rings in local vertex order. Reject degenerate rings
-- and crossing segments before using any triangle as a sampling source.
local function tessellate(p)
    if not p or #p<6 or #p>768 then return nil end
    local ring={}
    local function equal(a,b) return a and a.x==b.x and a.y==b.y end
    for i=1,#p,2 do
        local v={x=p[i],y=p[i+1]}
        if not equal(ring[#ring],v) then ring[#ring+1]=v end
    end
    if equal(ring[#ring],ring[1]) then table.remove(ring) end
    local n=#ring
    if n<3 then return nil end
    local function cross(a,b,c) return (b.x-a.x)*(c.y-a.y)-(b.y-a.y)*(c.x-a.x) end
    local function on(a,b,c)
        return c.x>=min(a.x,b.x) and c.x<=max(a.x,b.x) and c.y>=min(a.y,b.y) and c.y<=max(a.y,b.y)
    end
    local area=0
    for i,a in ipairs(ring) do
        local b=ring[i%n+1]
        area=area+a.x*b.y-a.y*b.x
        for j=i+2,n do
if i~=1 or j~=n then
    local c,d=ring[j],ring[j%n+1]
    local ac,ad,ca,cb=cross(a,b,c),cross(a,b,d),cross(c,d,a),cross(c,d,b)
    if ac*ad<0 and ca*cb<0 or ac==0 and on(a,b,c) or ad==0 and on(a,b,d)
        or ca==0 and on(c,d,a) or cb==0 and on(c,d,b) then return nil end
end
        end
    end
    if area==0 then return nil end
    if area<0 then
        for i=1,floor(n/2) do ring[i],ring[n+1-i]=ring[n+1-i],ring[i] end
    end
    local triangles={}
    while n>2 do
        local removed=false
        for i,b in ipairs(ring) do
local a,c=ring[(i-2)%n+1],ring[i%n+1]
local turn=cross(a,b,c)
if turn==0 and on(a,c,b) then
    table.remove(ring,i)
    removed=true
    break
end
if turn>0 then
    local empty=true
    for _,v in ipairs(ring) do
        if v~=a and v~=b and v~=c and cross(a,b,v)>=0 and cross(b,c,v)>=0
            and cross(c,a,v)>=0 then empty=false break end
    end
    if empty then
        local k=#triangles
        triangles[k+1],triangles[k+2]=a.x,a.y
        triangles[k+3],triangles[k+4]=b.x,b.y
        triangles[k+5],triangles[k+6]=c.x,c.y
        table.remove(ring,i)
        removed=true
        break
    end
end
        end
        if not removed then return nil end
        n=n-1
    end
    if #triangles>0 then return triangles end
end
api.tessellateAnimalZone=tessellate
api.triangulateOutline=tessellate
local function triangles(self)
    if self.triangles then return self.triangles end
    if self.triangulateFailed then return nil end
    local result=tessellate(geometry(self))
    if not result then self.triangulateFailed=true return nil end
    self.triangles=result
    initTriangleAreas(self)
    return result
end
function zone:getPolygonTriangles()
    if self:isPolygon() then return triangles(self) end
end
function zone:getPolylineOutlineTriangles()
    if self:isPolyline() and self.polylineWidth>0 then return triangles(self) end
end
local function pickRandomTriangle(self)
    local data=self:getPolygonTriangles() or self:getPolylineOutlineTriangles()
    if not data or self.totalArea<=0 then return -1 end
    local choice,total=ZombRandFloat(0,self.totalArea),0
    for i,area in ipairs(self.triangleAreas) do
        total=f(total+area)
        if total>=choice then return i-1 end
    end
    return ZombRand(#self.triangleAreas)
end
local function pickRandomPointInTriangle(self,i,out)
    local p,k=self.triangles,i*6
    local s,t=ZombRandFloat(0,1),ZombRandFloat(0,1)
    if f(s+t)>1 then s,t=f(1-s),f(1-t) end
    local function coordinate(a,b,c) return f(a+f(f(s*f(b-a))+f(t*f(c-a)))) end
    return out:set(coordinate(p[k+1],p[k+3],p[k+5]),coordinate(p[k+2],p[k+4],p[k+6]))
end
function zone:pickRandomLocation(out)
    if self:isRectangle() and self.w>0 and self.h>0 then
        return out:set(self.x+ZombRand(self.w),self.y+ZombRand(self.h),self.z)
    end
    local i=pickRandomTriangle(self)
    if i<0 then return nil end
    local v=Vector2.new()
    for _=1,20 do
        pickRandomPointInTriangle(self,i,v)
        local a,b=math.modf(v.x),math.modf(v.y)
        if self:contains(a,b,self.z) then return out:set(a,b,self.z) end
    end
end
function zone:getRandomSquareInZone()
    local p=self:pickRandomLocation(Location.new())
    if p then return api.scopedSquare(self,p.x,p.y,p.z) end
end
function zone:getTotalArea()
    if self:isRectangle() or self:isPoint() or self:isPolyline() and self.polylineWidth<=0 then
        return f(self.w*self.h)
    end
    triangles(self)
    return self.totalArea
end
function zone:isFullyStreamed()
    return api.scopedSquare(self,self.x,self.y,self.z)~=nil
        and api.scopedSquare(self,self.x+self.w-1,self.y+self.h-1,self.z)~=nil
end
function zone:getRandomFreeSquareInZone()
    local out=Location.new()
    for _=1,100 do
        local v=self:pickRandomLocation(out)
        if not v then return nil end
        local sq=api.scopedSquare(self,v.x,v.y,v.z)
        if sq and sq:isFree(true) then return sq end
    end
end
local function lineClip(zone,x,y,right,bottom,out,shift)
    local p=zone.points
    for i=0,p:size()-4,2 do
        local a,b=p:get(i),p:get(i+1)
        if clip:lineRectIntersect(a+shift,b+shift,p:get(i+2)-a,p:get(i+3)-b,x,y,right,bottom,out) then
return i/2
        end
    end
    return -1
end
function zone:getClippedSegmentOfPolyline(x,y,right,bottom,out)
    if not self:isPolyline() then return -1 end
    return lineClip(self,x,y,right,bottom,out,self.polylineWidth%2*0.5)
end
function zone:intersects(x,y,z,w,h)
    if z~=2147483647 and z~=self.z then return false end
    if x+w<=self.x or y+h<=self.y or x>=self.x+self.w or y>=self.y+self.h then return false end
    if self:isRectangle() or self:isPoint() then return true end
    if self:isPolyline() and self.polylineWidth<=0 then return lineClip(self,x,y,x+w,y+h,nil,0)>=0 end
    local p=geometry(self)
    if not p then return false end
    if self.x>=x and self.x+self.w<=x+w and self.y>=y and self.y+self.h<=y+h then return true end
    return crosses(p,x,y,x+w,y) or crosses(p,x+w,y,x+w,y+h)
        or crosses(p,x+w,y+h,x,y+h) or crosses(p,x,y+h,x,y)
end
function zone:hasWaterSquare()
    local loX,loY=floor(self.x/8)*8,floor(self.y/8)*8
    local hiX,hiY=(floor((self.x+self.w-1)/8)+1)*8,(floor((self.y+self.h-1)/8)+1)*8
    for _,sq in ipairs(api.scopedBox(self,loX,loY,hiX,hiY,0,0)) do
        if sq:has(IsoFlagType.water) then return true end
    end
    return false
end
-- Subtract the cell rectangle from a simple polygon. Splitting all faces on
-- the same four lines keeps shared edges aligned even at concave notches.
local function polygonDifference(self,x,y,right,bottom)
    local triangles=tessellate(geometry(self))
    if not triangles then return end
    local byX,vertices={},{}
    local function vertex(a,b)
        a,b=f(a),f(b)
        local row=byX[a]
        if not row then row={} byX[a]=row end
        local v=row[b]
        if not v then
v={a,b}
vertices[#vertices+1]=v
row[b]=v
        end
        return v
    end
    local function split(ring,axis,line,out)
        local lo,hi={},{}
        local a=ring[#ring]
        for _,b in ipairs(ring) do
local sa,sb=a[axis]-line,b[axis]-line
if sa*sb<0 then
    local c,d=a,b
    if sa>0 then c,d=d,c end
    local other=3-axis
    local v=c[other]+(d[other]-c[other])*((line-c[axis])/(d[axis]-c[axis]))
    local cut=axis==1 and vertex(line,v) or vertex(v,line)
    lo[#lo+1],hi[#hi+1]=cut,cut
end
if sb<=0 then lo[#lo+1]=b end
if sb>=0 then hi[#hi+1]=b end
a=b
        end
        if #lo>=3 then out[#out+1]=lo end
        if #hi>=3 then out[#out+1]=hi end
    end
    local kept={}
    local cuts={{1,x},{1,right},{2,y},{2,bottom}}
    for i=1,#triangles,6 do
        local faces={{vertex(triangles[i],triangles[i+1]),vertex(triangles[i+2],triangles[i+3]),
vertex(triangles[i+4],triangles[i+5])}}
        for _,cut in ipairs(cuts) do
local nextFaces={}
for _,face in ipairs(faces) do split(face,cut[1],cut[2],nextFaces) end
faces=nextFaces
        end
        for _,face in ipairs(faces) do
local outside=false
for _,v in ipairs(face) do
    if v[1]<x or v[1]>right or v[2]<y or v[2]>bottom then outside=true break end
end
if outside then
    kept[#kept+1]=face
    local prev=face[#face]
    for _,v in ipairs(face) do
        if prev~=v then
            if v[prev] then v[prev]=nil else prev[v]=true end
        end
        prev=v
    end
end
        end
    end
    local function flat(face)
        local ring={}
        for _,v in ipairs(face) do
local a,b=math.modf(v[1]),math.modf(v[2])
if ring[#ring-1]~=a or ring[#ring]~=b then ring[#ring+1],ring[#ring+2]=a,b end
        end
        local n=#ring
        if n>2 and ring[1]==ring[n-1] and ring[2]==ring[n] then ring[n],ring[n-1]=nil,nil end
        if #ring>=6 then return ring end
    end
    -- Zone has no hole field. Preserve the disjoint faces if the boundary
    -- contains a hole or touches itself at a rectangle corner.
    local function fragments()
        local out={}
        for _,face in ipairs(kept) do
local p=flat(face)
if p then out[#out+1]=p end
        end
        return out
    end
    local nextPoint={}
    for _,v in ipairs(vertices) do
        for dest in pairs(v) do
if type(dest)=='table' then
    if nextPoint[v] then return fragments() end
    nextPoint[v]=dest
end
        end
    end
    local rings={}
    for _,first in ipairs(vertices) do
        if nextPoint[first] then
local v,area,face=first,0,{}
repeat
    local dest=nextPoint[v]
    if not dest then return fragments() end
    nextPoint[v]=nil
    area=area+v[1]*dest[2]-dest[1]*v[2]
    face[#face+1]=v
    v=dest
until v==first
if area<0 then return fragments() end
for i=#face,1,-1 do
    local a,b,c=face[(i-2)%#face+1],face[i],face[i%#face+1]
    if (b[1]-a[1])*(c[2]-a[2])==(b[2]-a[2])*(c[1]-a[1]) then table.remove(face,i) end
end
local p=flat(face)
if p then
    if not tessellate(p) then return fragments() end
    rings[#rings+1]=p
end
        end
    end
    return rings
end
function zone:difference(x,y,z,w,h,out)
    out:clear()
    if not self:intersects(x,y,z,w,h) then return false end
    local function add(a,b,c,d,p)
        local v=Zone.new(self.name,self.type,a,b,self.z,c,d)
        if p then v.geometryType,v.points=shape.Polygon,copyPoints(p) end
        if api.copyZoneScope then api.copyZoneScope(self,v) end
        out:add(v)
    end
    local right,bottom=self.x+self.w,self.y+self.h
    if self:isRectangle() then
        local top,low=max(y,self.y),min(y+h,bottom)
        if self.x<x then add(self.x,top,x-self.x,low-top) end
        if right>x+w then add(x+w,top,right-x-w,low-top) end
        if self.y<y then add(self.x,self.y,self.w,y-self.y) end
        if bottom>y+h then add(self.x,y+h,self.w,bottom-y-h) end
    elseif self:isPolygon() then
        local parts=polygonDifference(self,x,y,x+w,y+h)
        if not parts then return false end
        for _,part in ipairs(parts) do add(self.x,self.y,self.w,self.h,part) end
    end
    return true
end
-- The VM represents a UUID by the same canonical text used in ModData.
-- Encode the two big-endian halves bytewise to preserve all 128 bits on
-- Lua runtimes whose numbers cannot store arbitrary signed longs.
GameWindow=GameWindow or {}
local function digits(id)
    assert(type(id)=='string' and #id==36 and id:sub(9,9)=='-' and id:sub(14,14)=='-'
        and id:sub(19,19)=='-' and id:sub(24,24)=='-','invalid UUID')
    local raw=id:gsub('%-','')
    assert(#raw==32 and not raw:find('[^%x]'),'invalid UUID')
    return raw
end
function GameWindow.WriteUUID(output,id)
    local raw=digits(id)
    for i=1,32,2 do output:put((tonumber(raw:sub(i,i+1),16)+128)%256-128) end
end
function GameWindow.ReadUUID(input)
    local bytes={}
    for i=1,16 do
        if i==5 or i==7 or i==9 or i==11 then bytes[#bytes+1]='-' end
        bytes[#bytes+1]=string.format('%02x',input:get()%256)
    end
    return table.concat(bytes)
end
SharedStrings={}
function SharedStrings.new()
    local values={}
    local t={}
    function t:get(s)
        if s==nil then return nil end
        if values[s]==nil then values[s]=s end
        return values[s]
    end
    function t:clear() values={} end
    return t
end
local function readData(input)
    local d={}
    d.x,d.y,d.z=input:getInt(),input:getInt(),input:get()
    d.w,d.h=input:getInt(),input:getInt()
    d.points,d.polylineWidth=ArrayList.new(),0
    d.geometryType=shape.values()[input:get()+1] or shape.INVALID
    if d.geometryType~=shape.INVALID then
        if d.geometryType==shape.Polyline then d.polylineWidth=max(0,min(input:get(),255)) end
        local n=input:getShort()
        assert(n>=0 and n%2==0 and n*4<=input:remaining(),'invalid zone vertices')
        for i=1,n do d.points:add(input:getInt()) end
    end
    d.hourLastSeen,d.haveConstruction,d.lastActionTimestamp=input:getInt(),input:get()~=0,input:getInt()
    return d
end
local function applyData(self,d)
    for k,v in pairs(d) do self[k]=v end
    self.isPreferredZoneForSquare=Zone.isPreferredZoneForSquare(self.type)
    self.triangles,self.triangleAreas,self.polylineOutlinePoints=nil,nil,nil
    self.totalArea,self.triangulateFailed=0,false
end
function zone:loadData(input,version) applyData(self,readData(input)) end
local function checkedSize(self)
    local count=self.points:size()
    assert(count%2==0 and count<=32767 and self.z>=-128 and self.z<=127,'unrepresentable zone')
    return count
end
function zone:saveData(output)
    local count=checkedSize(self)
    output:putInt(self.x)
    output:putInt(self.y)
    output:put(self.z)
    output:putInt(self.w)
    output:putInt(self.h)
    output:put(self.geometryType:ordinal())
    if not self:isRectangle() then
        if self:isPolyline() then output:put((self.polylineWidth+128)%256-128) end
        output:putShort(count)
        for i=0,count-1 do output:putInt(self.points:get(i)) end
    end
    output:putInt(self.hourLastSeen)
    output:put(self.haveConstruction and 1 or 0)
    output:putInt(self.lastActionTimestamp)
end
function zone:load(input,version,map,shared)
    local function readString()
        if not map then return GameWindow.ReadString(input) end
        local value=map:get(input:getShort())
        assert(type(value)=='string','unknown zone string')
        return value
    end
    local name,kind=readString(),readString()
    local data=readData(input)
    data.originalName=readString()
    if version>=215 then data.id=GameWindow.ReadUUID(input)
    else input:getDouble() data.id=getRandomUUID() end
    data.name,data.type=name,kind
    if shared then data.name,data.type=shared:get(name),shared:get(kind) end
    applyData(self,data)
    return self
end
function zone:save(output,map)
    checkedSize(self)
    digits(self.id)
    local function encode(s)
        if not map then return s end
        local index=map:get(s)
        assert(index and index>=0 and index<=32767,'missing zone string')
        return index
    end
    local function write(value)
        if map then output:putShort(value) else GameWindow.WriteString(output,value) end
    end
    local name,kind,original=encode(self.name),encode(self.type),encode(self.originalName)
    write(name)
    write(kind)
    self:saveData(output)
    write(original)
    GameWindow.WriteUUID(output,self.id)
end
"#;

const META_CHUNKS: &str = r#"
local api,f=...
local floor,max,min=math.floor,math.max,math.min
local chunk,cell={},{}
local chunkMeta,cellMeta={__index=chunk,__metatable=false},{__index=cell,__metatable=false}
IsoMetaChunk={zombiesMinPerChunk=f(0.06),zombiesFullPerChunk=12}
function IsoMetaChunk.new()
    return setmetatable({zones={},rooms={},intensity=0},chunkMeta)
end
function chunk:setZombieIntensity(n) self.intensity=math.modf(n)%256 end
function chunk:getUnadjustedZombieIntensity() return self.intensity end
local function density(n)
    local delta=f(n/255)
    return f(f(0.06)+f(f(11.94)*delta)),f(delta*10)
end
function chunk:getZombieIntensity(random)
    local options=getSandboxOptions()
    local level=options:getOptionByName('Zombies'):getValue()
    local uniform=options:getOptionByName('Distribution'):getValue()==2
    local scale=({4,3,2,1,f(0.35),0})[level] or 1
    local value,chance=density(f((uniform and 128 or self.intensity)*0.5*scale))
    if random==false then return value end
    if ZombRand(3)==0 then return 0 end
    local limit=({500,588,666,1000,1500})[level] or 1000
    if ZombRand(limit)<chance*0.5 and IsoWorld.getZombiesEnabled() then return 12 end
    return value
end
function chunk:getLootZombieIntensity()
    local value,chance=density(self.intensity)
    if ZombRand(300)<=chance then value=120 end
    return IsoWorld.getZombiesDisabled() and 400 or value
end
local function removeFirst(values,v)
    for n,value in ipairs(values) do
        if value==v then table.remove(values,n) return end
    end
end
local function compact(values)
    local out={}
    for _,v in ipairs(values) do out[#out+1]=v end
    return out
end
function chunk:getZonesSize() return #self.zones end
function chunk:getRoomsSize() return #self.rooms end
function chunk:getZone(i) return self.zones[i+1] end
function chunk:addZone(v) self.zones[#self.zones+1]=v end
function chunk:addRoom(v) self.rooms[#self.rooms+1]=v end
function chunk:removeZone(v) removeFirst(self.zones,v) end
function chunk:removeRoom(v) removeFirst(self.rooms,v) end
function chunk:clearZones() self.zones={} end
function chunk:clearRooms() self.rooms={} end
function chunk:compactZoneArray() self.zones=compact(self.zones) end
function chunk:compactRoomDefArray() self.rooms=compact(self.rooms) end
function chunk:Dispose()
    self:clearZones()
    self:clearRooms()
end
function chunk:doesHaveZone(kind)
    for _,z in ipairs(self.zones) do
        if z.type==kind or z.type and kind and z.type:lower()==kind:lower() then return true end
    end
    return false
end
function chunk:doesHaveForaging(map)
    if #self.zones==0 then return false end
    map=map or getWorld():getBiomeMap()
    if not map then return end
    local names=map:getForagingZones()
    for _,z in ipairs(self.zones) do if z and names:contains(z.type) then return true end end
    return false
end
function chunk:getZonesAt(x,y,z,out)
    out=out or ArrayList.new()
    for _,v in ipairs(self.zones) do if v:contains(x,y,z) then out:add(v) end end
    return out
end
function chunk:getZoneAt(x,y,z,kind)
    if kind~=nil then
        for _,v in ipairs(self.zones) do
if v.type==kind and v:contains(x,y,z) then return v end
        end
        return nil
    end
    local top
    for n=#self.zones,1,-1 do
        local v=self.zones[n]
        if v:contains(x,y,z) then
if v.isPreferredZoneForSquare then return v end
top=top or v
        end
    end
    return top
end
function chunk:getZonesUnique(out)
    for _,v in ipairs(self.zones) do out:add(v) end
end
function chunk:getZonesIntersecting(x,y,z,w,h,out)
    for _,v in ipairs(self.zones) do
        if not out:contains(v) and v:intersects(x,y,z,w,h) then out:add(v) end
    end
end
function chunk:getRoomAt(x,y,z)
    local first
    for n=#self.rooms,1,-1 do
        local r=self.rooms[n]
        if r.level==z and not r:isEmptyOutside() and r:contains(x,y) then
if r:isUserDefined() then return r end
first=first or r
        end
    end
    return first
end
function chunk:getEmptyOutsideAt(x,y,z)
    for _,r in ipairs(self.rooms) do
        if r.level==z and r:isEmptyOutside() and r:contains(x,y) then return r end
    end
end
function chunk:getAssociatedBuildingAt(x,y)
    for _,r in ipairs(self.rooms) do
        local b=r:getBuilding()
        if b and b:getMaxLevel()>=0 then
for _,span in ipairs(r.spans) do
    if x>=span.x-1 and x<=span:getX2() and y>=span.y-1 and y<=span:getY2() then return b end
end
        end
    end
end
local function queryRooms(rooms,buildings,x,y,w,h,include,out)
    if out==nil then include,out=false,include end
    for _,r in ipairs(rooms) do
        local b=r:getBuilding()
        local target=r
        if buildings then target=b end
        if target and (include or not r:isEmptyOutside() or b and b:getRooms():isEmpty())
and not out:contains(target) and r:intersects(x,y,w,h) then out:add(target) end
    end
end
function chunk:getBuildingsIntersecting(...) queryRooms(self.rooms,true,...) end
function chunk:getRoomsIntersecting(...) queryRooms(self.rooms,false,...) end
IsoMetaCell={}
function IsoMetaCell.new(wx,wy)
    return setmetatable({wx=wx,wy=wy,chunkMap={},buildings=ArrayList.new(),roomList=ArrayList.new(),
        animalZonesGenerated=false,rooms=HashMap.new(),isoRooms=HashMap.new(),isoBuildings=HashMap.new(),
        roomByMetaId=HashMap.new(),buildingByMetaId=HashMap.new(),
        triggers=ArrayList.new(),roomTones=ArrayList.new(),vehicleZones=ArrayList.new(),
        mannequinZones=ArrayList.new(),animalZones=ArrayList.new()},cellMeta)
end
function cell:getAnimalZonesSize() return self.animalZones:size() end
function cell:checkAnimalZonesGenerated(chunkX,chunkY)
    if self.animalZonesGenerated then return end
    local generator=api.cellZoneGenerator(self) or getWorld():getZoneGenerator()
    if not generator or not generator.genAnimalsPath then return end
    self.animalZonesGenerated=true
    generator:genAnimalsPath(chunkX,chunkY)
end
function cell:getAnimalZone(index) return self.animalZones:get(index) end
function cell:addAnimalZone(v) self.animalZones:add(v) end
function cell:clearAnimalZones() self.animalZones:clear() end
function cell:save(output) output:put(self.animalZonesGenerated and 1 or 0) end
function cell:load(grid,input,version) self.animalZonesGenerated=input:get()~=0 end
function cell:addTrigger(def,range,exclusion,kind)
    self.triggers:add(Trigger.new(def,range,exclusion,kind))
end
function cell:checkTriggers(actor)
    if actor then
        if not api.isPreviewActor or not api.isPreviewActor(actor) then return end
    elseif IsoCamera and IsoCamera.getCameraCharacter then actor=IsoCamera.getCameraCharacter() end
    if not actor then return end
    local x,y=floor(actor:getX()),floor(actor:getY())
    for i=0,self.triggers:size()-1 do
        local tr=self.triggers:get(i)
        local b,pad=tr.def,tr.triggerRange
        if x>=b.x-pad and x<=b.x2+pad and y>=b.y-pad and y<=b.y2+pad then
if not tr.triggered then api.fire('OnTriggerNPCEvent',tr.type,tr.data,b) end
api.fire('OnMultiTriggerNPCEvent',tr.type,tr.data,b)
tr.triggered=true
        end
    end
end
function cell:getX() return self.wx end
function cell:getY() return self.wy end
local function index(x,y)
    if y==nil then
        if x>=0 and x<1024 then return x end
    elseif x>=0 and x<32 and y>=0 and y<32 then return y*32+x end
end
function cell:hasChunk(x,y) return self.chunkMap[index(x,y)]~=nil end
function cell:getChunk(x,y)
    local i=index(x,y)
    if not i then return nil end
    local v=self.chunkMap[i]
    if not v then
        v=IsoMetaChunk.new()
        if self.info then
local amount=LotHeader.getZombieIntensityForChunk(self.info,i%32,floor(i/32))
v:setZombieIntensity(max(0,amount))
        end
        self.chunkMap[i]=v
    end
    return v
end
function cell:clearChunk(i)
    local v=self.chunkMap[i]
    if v and v:getRoomsSize()==0 and v:getZonesSize()==0 then
        v:Dispose()
        self.chunkMap[i]=nil
    end
end
local function each(self,x,y,w,h,ox,oy,apply)
    local left,top=max(0,floor((x-ox)/8)),max(0,floor((y-oy)/8))
    local right,bottom=min(31,floor((x+w-1-ox)/8)),min(31,floor((y+h-1-oy)/8))
    for cy=top,bottom do
        for cx=left,right do
local i=cy*32+cx
apply(i,self.chunkMap[i],ox+cx*8,oy+cy*8)
        end
    end
end
function cell:addZone(v,ox,oy)
    each(self,v.x,v.y,v.w,v.h,ox,oy,function(i,_,x,y)
        if v:intersects(x,y,v.z,8,8) then self:getChunk(i):addZone(v) end
    end)
end
function cell:removeZone(v)
    each(self,v.x,v.y,v.w,v.h,self.wx*256,self.wy*256,function(i,c)
        if c then c:removeZone(v) self:clearChunk(i) end
    end)
end
function cell:addRoom(r,ox,oy)
    each(self,r.x,r.y,r:getW(),r:getH(),ox,oy,function(i) self:getChunk(i):addRoom(r) end)
end
function cell:removeRoom(r)
    each(self,r.x,r.y,r:getW(),r:getH(),self.wx*256,self.wy*256,function(_,c)
        if c then c:removeRoom(r) end
    end)
end
function cell:addRooms(rooms,ox,oy)
    for i=0,rooms:size()-1 do self:addRoom(rooms:get(i),ox,oy) end
end
function cell:removeRooms(rooms,filter)
    for i=0,rooms:size()-1 do
        local r=rooms:get(i)
        if filter==nil or filter==-1 or filter==(r:isUserDefined() and 1 or 0) then self:removeRoom(r) end
    end
end
local function count(list,excludeUserDefined)
    if not excludeUserDefined then return list:size() end
    local n=0
    for i=0,list:size()-1 do if not list:get(i):isUserDefined() then n=n+1 end end
    return n
end
function cell:getBuildingCount(exclude) return count(self.buildings,exclude) end
function cell:getRoomCount(exclude) return count(self.roomList,exclude) end
function cell:getZonesUnique(out)
    for i=0,1023 do
        local c=self.chunkMap[i]
        if c then c:getZonesUnique(out) end
    end
end
function cell:getZonesIntersecting(x,y,z,w,h,out)
    each(self,x,y,w,h,self.wx*256,self.wy*256,function(_,c)
        if c then c:getZonesIntersecting(x,y,z,w,h,out) end
    end)
end
function cell:getRoomsIntersecting(x,y,w,h,include,out)
    each(self,x,y,w,h,self.wx*256,self.wy*256,function(_,c)
        if c then c:getRoomsIntersecting(x,y,w,h,include,out) end
    end)
end
function cell:getBuildingsIntersecting(x,y,w,h,include,out)
    each(self,x,y,w,h,self.wx*256,self.wy*256,function(_,c)
        if c then c:getBuildingsIntersecting(x,y,w,h,include,out) end
    end)
end
function cell:Dispose()
    for _,c in pairs(self.chunkMap) do c:Dispose() end
    self.chunkMap={}
    self.roomList:clear()
    self.rooms:clear()
    self.isoRooms:clear()
    self.isoBuildings:clear()
    self.roomByMetaId:clear()
    self.buildingByMetaId:clear()
    self.buildings:clear()
    self.triggers:clear()
    self.animalZones:clear()
    self.vehicleZones:clear()
    self.mannequinZones:clear()
    self.roomTones:clear()
    if self.worldGenZones then self.worldGenZones:clear() end
end
"#;

const ZONE_KINDS: &str = r#"
local api,f=...
local min,max,sqrt=math.min,math.max,math.sqrt
ZoneHandler={}
function ZoneHandler.new()
    local data
    local function mapping()
        if not data then data=HashMap.new() end
        return data
    end
    local h={}
    function h:Dispose() if data then data:clear() end end
    function h:getZone(id) if data then return data:get(id) end end
    function h:addZone(v) mapping():put(v.id,v) end
    function h:getZones() return mapping():values() end
    return h
end
local function property(props,key)
    local v=props and props[key]
    if type(v)=='string' then return v end
end
local function direction(props)
    local name=property(props,'Direction')
    if name then return IsoDirections.valueOf(name) end
end
VehicleZone={VZF_FaceDirection=1}
function VehicleZone.new(name,kind,x,y,z,w,h,props)
    local v=Zone.new(name,kind,x,y,z,w,h)
    v.dir=direction(props)
    v.flags=props and props.FaceDirection==true and 1 or 0
    function v:isFaceDirection() return self.flags%2~=0 end
    return v
end
WorldGenZone={}
function WorldGenZone.new(name,kind,x,y,z,w,h,props)
    local v=Zone.new(name,kind,x,y,z,w,h)
    v.rocks=not props or props.Rocks~=false
    function v:getRocks() return self.rocks end
    return v
end
RoomTone={}
function RoomTone.new() return {x=0,y=0,z=0,entireBuilding=false} end
IsoMannequin=IsoMannequin or {}
IsoMannequin.MannequinZone={}
function IsoMannequin.MannequinZone.new(name,kind,x,y,z,w,h,props)
    local v=Zone.new(name,kind,x,y,z,w,h)
    v.female=-1
    if props and type(props.Female)=='boolean' then v.female=props.Female and 1 or 0 end
    v.dir=direction(props)
    v.outfit=property(props,'Outfit')
    v.mannequinScript=property(props,'Script')
    v.skin=property(props,'Skin')
    v.pose=property(props,'Pose')
    return v
end
local animal,junction={},{}
local animalInstances=setmetatable({},{__mode='k'})
local jmt={__index=junction,__metatable=false}
AnimalZoneJunction={}
function AnimalZoneJunction.new(a,i,b,j)
    assert(animalInstances[a] and animalInstances[b] and i>=0 and i<a.points:size()/2 and j>=0
        and j<b.points:size()/2,'unknown or out-of-range zone junction')
    return setmetatable({zoneSelf=a,pointIndexSelf=i,zoneOther=b,pointIndexOther=j,
        distanceFromStart=a:getDistanceOfPointFromStart(i)},jmt)
end
function junction:getX() return self.zoneSelf.points:get(self.pointIndexSelf*2) end
function junction:getY() return self.zoneSelf.points:get(self.pointIndexSelf*2+1) end
function junction:isFirstPointOnZone1() return self.pointIndexSelf==0 end
function junction:isLastPointOnZone1() return self.pointIndexSelf==self.zoneSelf.points:size()/2-1 end
function junction:isFirstPointOnZone2() return self.pointIndexOther==0 end
function junction:isLastPointOnZone2() return self.pointIndexOther==self.zoneOther.points:size()/2-1 end
function junction:getJunctionsAtSamePoint(out)
    out:clear()
    local list=self.zoneSelf.junctions
    if list then
        for i=0,list:size()-1 do
local v=list:get(i)
if v.pointIndexSelf==self.pointIndexSelf then out:add(v) end
        end
    end
end
function junction:save(out)
    out:putInt(self.pointIndexSelf)
    out:putInt(self.pointIndexOther)
    GameWindow.WriteUUID(out,self.zoneSelf.id)
    GameWindow.WriteUUID(out,self.zoneOther.id)
end
local function readJunction(input,handler)
    local i,j=input:getInt(),input:getInt()
    local a,b=handler:getZone(GameWindow.ReadUUID(input)),handler:getZone(GameWindow.ReadUUID(input))
    return AnimalZoneJunction.new(a,i,b,j)
end
function AnimalZoneJunction.load(input,version) return readJunction(input,api.metaGrid.animalZoneHandler) end
local function segment(p,i)
    local x,y=f(p:get(i)+0.5),f(p:get(i+1)+0.5)
    local dx,dy=f(f(p:get((i+2)%p:size())+0.5)-x),f(f(p:get((i+3)%p:size())+0.5)-y)
    return f(sqrt(f(f(dx*dx)+f(dy*dy)))),x,y,dx,dy
end
function animal:getClosedPolylineLength()
    if not self:isPolyline() or self.points:size()<6 then return 0 end
    return self:getDistanceOfPointFromStart(self.points:size()/2)
end
function animal:getDistanceOfPointFromStart(index)
    local d=0
    for i=0,index*2-2,2 do d=f(d+segment(self.points,i)) end
    return d
end
function animal:getPolylineSegment(t)
    local length=self:getPolylineLength()
    if length<=0 then return -1 end
    local target=f(length*max(0,min(1,t)))
    local d=0
    for i=0,self.points:size()-4,2 do
        local n=segment(self.points,i)
        if f(d+n)>=target then return i,f(target-d) end
        d=f(d+n)
    end
    return -1
end
function animal:getPointOnPolyline(t,out)
    out:set(0,0)
    local i,d=self:getPolylineSegment(t)
    if i<0 then return false end
    local length,x,y,dx,dy=segment(self.points,i)
    if length<=0 then return false end
    local ratio=f(d/length)
    out:set(f(x+f(dx*ratio)),f(y+f(dy*ratio)))
    return true
end
function animal:pickRandomPointOnPolyline(out) return self:getPointOnPolyline(ZombRandFloat(0,1),out) end
function animal:getDirectionOnPolyline(t,out)
    local i=self:getPolylineSegment(t)
    if i<0 then return false end
    local length,_,_,dx,dy=segment(self.points,i)
    if length<=0 then return false end
    out:set(f(dx/length),f(dy/length))
    return true
end
function animal:getClosestPointOnPolyline(px,py,out)
    if not self:isPolyline() and self.points:size()<6 then return -1 end
    local best,d,total=math.huge,0,0
    for i=0,self.points:size()-4,2 do
        local n,x,y,dx,dy=segment(self.points,i)
        if n>0 then
local u=max(0,min(1,f(f(f(px-x)*dx)+f(f(py-y)*dy))/(dx*dx+dy*dy)))
local a,b=f(x+dx*u),f(y+dy*u)
local dist=f(f((px-a)^2)+f((py-b)^2))
if dist<best then
    best,d=dist,f(total+f(u*n))
    out:set(a,b)
end
        end
        total=f(total+n)
    end
    if total<=0 then return -1 end
    return f(d/total)
end
function animal:getIndexOfPoint(x,y)
    for i=0,self.points:size()-2,2 do
        if self.points:get(i)==x and self.points:get(i+1)==y then return i/2 end
    end
    return -1
end
function animal:getAction() return self.action end
function animal:hasJunction(i,other,j)
    if not self.junctions then return false end
    for n=0,self.junctions:size()-1 do
        local v=self.junctions:get(n)
        if v.pointIndexSelf==i and v.zoneOther==other and v.pointIndexOther==j then return true end
    end
    return false
end
function animal:addJunction(i,other,j)
    local value=i
    if type(i)=='number' then
        if not animalInstances[other] or other==self or i<0 or i>=self.points:size()/2
or j<0 or j>=other.points:size()/2 or self:hasJunction(i,other,j) then return end
        value=AnimalZoneJunction.new(self,i,other,j)
    end
    if value.zoneSelf~=self then return end
    self.junctions=self.junctions or ArrayList.new()
    if not self.junctions:contains(value) then self.junctions:add(value) end
end
function animal:addJunctionsWithOtherZone(other)
    for i=0,self.points:size()-2,2 do
        local n=other:getIndexOfPoint(self.points:get(i),self.points:get(i+1))
        if n>=0 then
self:addJunction(i/2,other,n)
other:addJunction(n,self,i/2)
        end
    end
end
function animal:getJunctionsBetween(first,last,out)
    out:clear()
    local length=self:getPolylineLength()
    if length<=0 or not self.junctions then return end
    for i=0,self.junctions:size()-1 do
        local v=self.junctions:get(i)
        local t=f(v.distanceFromStart/length)
        if t>=first and t<=last then out:add(v) end
    end
end
AnimalZone={}
function api.isAnimalZone(zone) return animalInstances[zone]==true end
function AnimalZone.new(name,kind,x,y,z,w,h,props,animalType,spawn)
    local v=Zone.new(name,kind,x,y,z,w,h)
    local save,load,dispose,toString=v.save,v.load,v.Dispose,v.toString
    animalInstances[v]=true
    for k,method in pairs(animal) do v[k]=method end
    v.spawnedAnimals=false
    if type(props)=='table' then
        v.action=property(props,'Action')
        v.animalType=property(props,'AnimalType')
        v.spawnAnimal=props.SpawnAnimals~=false
    else
        v.action,v.animalType,v.spawnAnimal=props,animalType,spawn~=false
    end
    function v:save(output,map)
        save(self,output,map)
        GameWindow.WriteString(output,self.action)
        GameWindow.WriteString(output,self.animalType)
        output:put(self.spawnAnimal and 1 or 0)
        output:put(self.spawnedAnimals and 1 or 0)
    end
    function v:load(input,version,map,shared)
        local staged=load(Zone.new(),input,version,map,shared)
        staged.action,staged.animalType=GameWindow.ReadString(input),GameWindow.ReadString(input)
        staged.spawnAnimal,staged.spawnedAnimals=input:get()~=0,input:get()~=0
        for k,value in pairs(staged) do self[k]=value end
        self.triangles,self.triangleAreas,self.polylineOutlinePoints,self.junctions=nil,nil,nil,nil
        return self
    end
    function v:Dispose()
        dispose(self)
        self.animalType,self.action,self.junctions=nil,nil,nil
        self.spawnedAnimals,self.spawnAnimal=false,true
    end
    function v:toString()
        return toString(self).."{action='"..(self.action or 'null').."', animal_type="..(self.animalType or 'null').."'}"
    end
    return v
end
local extras=setmetatable({},{__mode='k'})
local function state(self)
    if not extras[self] then
        extras[self]={vehicleZones={},mannequinZones={},worldGenZones={},roomTones={}}
    end
    return extras[self]
end
function api.typedCell(self,c,cx,cy)
    local x,y=cx*256,cy*256
    local function include(v)
        return v.x<x+256 and v.y<y+256 and v.x+v.w>x and v.y+v.h>y
    end
    local data=extras[self]
    if data then
        for _,name in ipairs({'vehicleZones','mannequinZones','worldGenZones','roomTones'}) do
for _,v in ipairs(data[name]) do
    local matches
    if name=='roomTones' then matches=math.modf(v.x/256)==cx and math.modf(v.y/256)==cy
    else matches=include(v) end
    if matches then
        c=c or IsoMetaCell.new(cx,cy)
        c[name]=c[name] or ArrayList.new()
        c[name]:add(v)
    end
end
        end
    end
    local iter=self.animalZoneHandler:getZones():iterator()
    while iter:hasNext() do
        local v=iter:next()
        if include(v) then
c=c or IsoMetaCell.new(cx,cy)
c:addAnimalZone(v)
        end
    end
    return c
end
function api.typedBounds(self,include)
    local data=extras[self]
    if data then
        for _,list in pairs(data) do
for _,v in ipairs(list) do
    include(v.x,v.y)
    if v.w then include(v.x+v.w-1,v.y+v.h-1) end
end
        end
    end
    local iter=self.animalZoneHandler:getZones():iterator()
    while iter:hasNext() do
        local v=iter:next()
        include(v.x,v.y)
        include(v.x+v.w-1,v.y+v.h-1)
    end
end
function api.clearTypedGrid(self)
    extras[self]=nil
    self.animalZoneHandler:Dispose()
end
function api.removeTypedOverlaps(self,x,y)
    local data=extras[self]
    if not data then return end
    for _,name in ipairs({'vehicleZones','mannequinZones','worldGenZones'}) do
        local list=data[name]
        for i=#list,1,-1 do
if list[i]:intersects(x,y,2147483647,300,300) then table.remove(list,i) end
        end
    end
    api.refreshTypedCells(self)
end
function api.installTypedZones(grid)
    local function register(self,key,v)
        if api.bindGridScope and not api.bindGridScope(self,v) then return end
        local list=state(self)[key]
        list[#list+1]=v
        api.refreshTypedCells(self)
        return v
    end
    function grid:registerVehiclesZone(name,kind,...)
        if kind=='Vehicle' or kind=='ParkingStall' then
return register(self,'vehicleZones',VehicleZone.new(name,kind,...))
        end
    end
    function grid:registerMannequinZone(name,kind,...)
        if kind=='Mannequin' then
return register(self,'mannequinZones',IsoMannequin.MannequinZone.new(name,kind,...))
        end
    end
    function grid:registerWorldGenZone(name,kind,...)
        if kind=='WorldGen' then return register(self,'worldGenZones',WorldGenZone.new(name,kind,...)) end
    end
    function grid:registerRoomTone(name,kind,x,y,z,w,h,props)
        if kind~='RoomTone' then return end
        local tone=RoomTone.new()
        tone.x,tone.y,tone.z=x,y,z
        tone.enumValue=property(props,'RoomTone')
        tone.entireBuilding=props and props.EntireBuilding==true or false
        register(self,'roomTones',tone)
    end
    function grid:getVehicleZoneAt(x,y,z)
        for _,v in ipairs(state(self).vehicleZones) do if v:contains(x,y,z) then return v end end
    end
    function grid:checkVehiclesZones()
        local list=state(self).vehicleZones
        local i=1
        while i<=#list do
local a=list[i]
local duplicate=false
for j=1,i-1 do
    local b=list[j]
    if a.x==b.x and a.y==b.y and a.w==b.w and a.h==b.h then duplicate=true break end
end
if duplicate then table.remove(list,i) else i=i+1 end
        end
        api.refreshTypedCells(self)
    end
    function grid:registerAnimalZone(name,kind,...)
        local v=name
        if not animalInstances[v] then
if kind~='Animal' then return nil end
v=AnimalZone.new(name,kind,...)
        end
        if not v.id or api.bindGridScope and not api.bindGridScope(self,v) then return nil end
        self.animalZoneHandler:addZone(v)
        api.refreshTypedCells(self)
        if kind~=false then api.markAnimalCells(self,v) end
        return v
    end
    function grid:saveAnimalZones(out)
        out:putInt(1515146821)
        out:putInt(251)
        local zones=ArrayList.new()
        local iter=self.animalZoneHandler:getZones():iterator()
        while iter:hasNext() do zones:add(iter:next()) end
        local labels=self:saveStringMap(out,zones)
        local links=HashSet.new()
        out:putInt(zones:size())
        for i=0,zones:size()-1 do
local v=zones:get(i)
v:save(out,labels)
if v.junctions then
    for j=0,v.junctions:size()-1 do links:add(v.junctions:get(j)) end
end
        end
        out:putInt(links:size())
        iter=links:iterator()
        while iter:hasNext() do iter:next():save(out) end
    end
    function grid:loadAnimalZones(input,version)
        if version==-1 then
if input:getInt()~=1515146821 then return end
version=input:getInt()
        end
        local labels=self:loadStringMap(input)
        local n=input:getInt()
        assert(n>=0 and n*(version>=215 and 55 or 47)<=input:remaining(),'invalid animal zone count')
        local staged,shared=ZoneHandler.new(),SharedStrings.new()
        for i=1,n do
local v=AnimalZone.new():load(input,version,labels,shared)
assert(not staged:getZone(v.id),'duplicate animal zone id')
staged:addZone(v)
        end
        local count=input:getInt()
        assert(count>=0 and count*40<=input:remaining(),'invalid junction count')
        for i=1,count do
local v=readJunction(input,staged)
v.zoneSelf:addJunction(v)
        end
        local previous=self.animalZoneHandler
        local it=previous:getZones():iterator()
        while it:hasNext() do it:next():Dispose() end
        previous:Dispose()
        it=staged:getZones():iterator()
        while it:hasNext() do
local v=it:next()
if api.bindGridScope then api.bindGridScope(self,v) end
previous:addZone(v)
        end
        api.refreshTypedCells(self)
    end
end
"#;

const CONTEXT_ACTIONS: &str = r#"
local api=...
local function record(class,value) return setmetatable(value,{__index=class,__metatable=false}) end
local function wipe(t) for k in pairs(t) do rawset(t,k,nil) end end
local function number(n) if n==nil then return 0 end assert(type(n)=='number') return n end
local function flag(b) if b==nil then return false end assert(type(b)=='boolean') return b end
local function text(s) if s==nil then return '' end assert(type(s)=='string') return s end
local helper={castDouble=number,castBoolean=flag,castString=text}
LuaHelpers=helper
function helper.new() return record(helper,{}) end
local function callbackResult(ok,...)
    if ok and select('#',...)>0 then return {n=select('#',...),...} end
end
function helper.callLuaClassReturnMultiple(class,key,context,...)
    local fn=LuaManager.getFunctionObject(class..'.'..key)
    if not fn then return end
    if key=='new' and context==nil then context=rawget(_G,class) end
    if context then return callbackResult(api.protectedCall(fn,context,...)) end
    return callbackResult(api.protectedCall(fn,...))
end
function helper.callLuaClass(...)
    local values=helper.callLuaClassReturnMultiple(...)
    if values then return values[1] end
end
function helper.getJoypadState(index)
    local players=JoypadState and JoypadState.players
    if players then return players[index+1] end
end
function helper.getPlayerData(index) if ISPlayerData then return ISPlayerData[index+1] end end
function helper.getPlayerContextMenu(index)
    local row=helper.getPlayerData(index)
    if row then return row.contextMenu end
end
function helper.tableContainsKey(t,key) return t~=nil and rawget(t,key)~=nil end
function helper.tableContainsValue(t,v)
    if t then for _,n in pairs(t) do if rawequal(n,v) then return true end end end
    return false
end
local entry={}
function entry:getKey() return self.key end
function entry:getValue() return self.value end
function helper.tableSort(t,comparator)
    local entries={}
    for k,v in pairs(t) do entries[#entries+1]=record(entry,{key=k,value=v,order=#entries+1}) end
    table.sort(entries,function(a,b)
        local cmp
        if type(comparator)=='function' then cmp=comparator(a,b) else cmp=comparator:compare(a,b) end
        if type(cmp)=='boolean' then return cmp end
        if cmp==0 then return a.order<b.order end
        return cmp<0
    end)
    wipe(t)
    for _,pair in ipairs(entries) do rawset(t,pair.key,pair.value) end
end

-- Private UI tables only. Registration and focus use a per-VM stack.
local element,object={},{}
local panel,scroll=record(element,{}),record(element,{})
local menu,tooltip=record(panel,{}),record(panel,{})
ISUIElementWrapper,ISPanelWrapper,ISScrollBarWrapper=element,panel,scroll
ISContextMenuWrapper,ISToolTipWrapper=menu,tooltip
local stack,serial={},0
local function attach(t,name)
    local prototype=rawget(_G,name)
    if type(prototype)=='table' then
        rawset(prototype,'__index',prototype)
        setmetatable(t,prototype)
    end
end
local function anchor(t)
    t.anchorLeft,t.anchorRight,t.anchorTop,t.anchorBottom=true,false,true,false
end
local function rgba(t,r,g,b,a)
    t=t or {}
    t.r,t.g,t.b,t.a=r,g,b,a
    return t
end
function element:setRGBA(t,...) return rgba(t,...) end
local function construct(class,x,y,w,h)
    if type(x)=='table' then return record(class,{table=x}) end
    local t={x=x,y=y,width=w,height=h,dock='none',minimumWidth=0,minimumHeight=0,scrollwidth=0,removed=false}
    anchor(t)
    if class~=element then
        t.background,t.moveWithMouse=true,false
        t.backgroundColor=rgba({},0,0,0,0.5)
        t.borderColor=rgba({},0.4,0.4,0.4,1)
    end
    attach(t,class==element and 'ISUIElement' or class==panel and 'ISPanel' or class==menu and 'ISContextMenu' or 'ISToolTip')
    return record(class,{table=t})
end
function element.new(...) return construct(element,...) end
function panel.new(...) return construct(panel,...) end
function panel:noBackground() self.table.background=false end
function scroll.new(t) return record(scroll,{table=t}) end
function element:getTable() return self.table end
function element:getJavaObject() return rawget(self.table,'javaObject') end
function element:initialise()
    local t=self.table
    t.children={}
    local id=ISUIElement and ISUIElement.IDMax or serial
    t.ID,serial=id,id+1
    if ISUIElement then ISUIElement.IDMax=serial end
end
for _,name in ipairs({'X','Y','Width','Height','XScroll','YScroll','ScrollHeight','AnchorLeft','AnchorRight',
    'AnchorTop','AnchorBottom','WantKeyEvents','WantExtraMouseEvents','ForceCursorVisible','Visible'}) do
    local key=name:sub(1,1):lower()..name:sub(2)
    object['get'..name]=function(self) return self[key] end
    object['set'..name]=function(self,value) self[key]=value end
end
function object:bringToTop()
    for i,v in ipairs(stack) do
        if v==self then table.remove(stack,i) stack[#stack+1]=self return end
    end
end
function element:instantiate()
    local t=self.table
    local obj=record(object,{xScroll=0,yScroll=0,scrollHeight=0,visible=true})
    t.javaObject=obj
    for _,key in ipairs({'x','y','width','height'}) do obj[key]=number(rawget(t,key)) end
    for _,key in ipairs({'anchorLeft','anchorRight','anchorTop','anchorBottom','wantKeyEvents','wantExtraMouseEvents','forceCursorVisible'}) do
        obj[key]=flag(rawget(t,key))
    end
    if type(t.createChildren)=='function' then api.protectedCall(t.createChildren,t) end
end
local function identify(self)
    if not self:getJavaObject() then self:instantiate() end
    return self:getJavaObject()
end
function element:addToUIManager()
    local obj=identify(self)
    if not helper.tableContainsValue(stack,obj) then stack[#stack+1]=obj end
end
function element:setVisible(on)
    identify(self):setVisible(on)
    local t=self.table
    if t.visibleTarget and t.visibleFunction then api.protectedCall(t.visibleFunction,t.visibleTarget,t) end
end
function element:bringToTop() local obj=self:getJavaObject() if obj then obj:bringToTop() end end
function element:setForceCursorVisible(on)
    local obj=self:getJavaObject()
    if obj then self.table.forceCursorVisible=nil obj:setForceCursorVisible(on)
    else self.table.forceCursorVisible=on end
end
function element:getKeepOnScreen()
    if rawget(self.table,'keepOnScreen')~=nil then return flag(self.table.keepOnScreen) end
    return rawget(self.table,'parent')==nil
end
for _,name in ipairs({'X','Y','Width','Height','XScroll','YScroll'}) do
    local key='get'..name
    element[key]=function(self) local obj=identify(self) return obj[key](obj) end
end
for axis,extent in pairs({X='Width',Y='Height'}) do
    local name,width=axis:lower(),extent:lower()
    local set,setExtent='set'..axis,'set'..extent
    element[set]=function(self,value)
        if self:getKeepOnScreen() then
            local core=getCore()
            value=math.max(0,math.min(value,core['getScreen'..extent](core)-number(self.table[width])))
        end
        self.table[name]=value
        local obj=self:getJavaObject()
        if obj then obj[set](obj,value) end
    end
    element[setExtent]=function(self,n)
        self.table[width]=n
        local obj=self:getJavaObject()
        if obj then obj[setExtent](obj,n) end
        self[set](self,number(self.table[name]))
    end
end
function element:getScrollWidth() return number(self.table.scrollwidth) end
function element:getScrollHeight()
    local obj=self:getJavaObject()
    return obj and obj:getScrollHeight() or 0
end
function element:isVScrollBarVisible()
    local v=self.table.vscroll
    return v~=nil and scroll.new(v):getHeight()<self:getScrollHeight()
end
function element:getScrollAreaWidth()
    return self:getWidth()-(self:isVScrollBarVisible() and scroll.new(self.table.vscroll):getWidth() or 0)
end
function element:getScrollAreaHeight()
    local h=self.table.hscroll
    return self:getHeight()-(h and scroll.new(h):getHeight() or 0)
end
function scroll:updatePos()
    local t=self.table
    if not t.parent then return end
    local parent=element.new(t.parent)
    local axis=t.vertical and 'Height' or 'Width'
    local range=parent['getScroll'..axis](parent)-parent['getScrollArea'..axis](parent)
    if range>0 then
        local offset=t.vertical and parent:getYScroll() or parent:getXScroll()
        t.pos=math.min(1,math.max(0,-offset/range))
    end
end
function element:updateScrollbars()
    local v,h=self.table.vscroll,self.table.hscroll
    if v then
        scroll.new(v):updatePos()
        local obj=identify(self)
        obj:setYScroll(math.min(0,math.max(obj:getYScroll(),self:getScrollAreaHeight()-self:getScrollHeight())))
    end
    if h then scroll.new(h):updatePos() end
end
function element:setScrollHeight(h)
    local obj=self:getJavaObject()
    if obj then obj:setScrollHeight(h) self:updateScrollbars() end
end

local function measure(font,value)
    local service=TextManager and TextManager.instance
    return service and service:MeasureStringX(font,value) or 0
end
local function fontHeight(font)
    local service=TextManager and TextManager.instance
    if service then return service:getFontHeight(font) end
    if font==UIFont.Large then return 24 end
    if font==UIFont.Small then return 14 end
    return 18
end
function menu.new(x,y,w,h,zoom)
    local self=construct(menu,x,y,w,h)
    if type(x)=='table' then return self end
    local t=self.table
    local pad=number(rawget(t,'padY'))
    t.zoom,t.font,t.padY,t.padTopBottom=zoom,UIFont.Medium,6,0
    t.fontHgt=fontHeight(t.font)
    t.itemHgt=t.fontHgt+pad*2
    t.borderColor=rgba(t.borderColor,1,1,1,0.15)
    t.backgroundColor=rgba(t.backgroundColor,0.1,0.1,0.1,0.7)
    t.backgroundColorMouseOver=rgba({},0.3,0.3,0.3,1)
    t.parent,t.keepOnScreen,t.options,t.numOptions,t.optionPool={},true,{},1,{}
    t.visibleCheck,t.forceVisible,t.subOptionNums,t.player,t.scrollIndicatorHgt=false,true,0,0,14
    t.arrowUp=Texture.getSharedTexture('media/ui/ArrowUp.png')
    t.arrowDown=Texture.getSharedTexture('media/ui/ArrowDown.png')
    t.tickTexture=Texture.getSharedTexture('media/ui/inventoryPanes/Tickbox_Tick.png')
    t.subMenuPool,t.instanceMap={},{}
    return self
end
function menu:getOptions() return self.table.options end
function menu:getOptionPool() return self.table.optionPool end
function menu:getNumOptions() return self.table.numOptions end
function menu:setNumOptions(n) self.table.numOptions=n end
function menu:clear()
    local options,pool=self:getOptions(),self:getOptionPool()
    for _,v in ipairs(options) do pool[#pool+1]=v end
    wipe(options)
    self:setNumOptions(1)
    self.table.mouseOver,self.table.subMenu,self.table.addedDefaultOptions=-1,nil,false
    self:setHeight(0)
end
function menu:allocOption(name,target,fn,...)
    local pool=self:getOptionPool()
    local option=table.remove(pool) or {}
    wipe(option)
    option.id,option.name,option.target,option.onSelect=self:getNumOptions(),name,target,fn
    for i=1,select('#',...) do option['param'..i]=select(i,...) end
    return option
end
function menu:addSubMenu(option,sub) option.subOption=sub.subOptionNums end
function menu:getOptionFromName(name)
    for _,option in ipairs(self:getOptions()) do if option.name==name then return option end end
end
function menu:calcHeight()
    local t=self.table
    local h=(t.numOptions-1)*t.itemHgt
    local screen=getCore():getScreenHeight()
    local pad=t.padTopBottom*2
    if h+pad>screen then
        pad=pad+t.scrollIndicatorHgt*2
        t.scrollAreaHeight=math.floor((screen-pad)/t.itemHgt)*t.itemHgt
    else t.scrollAreaHeight=h end
    self:setHeight(t.scrollAreaHeight+pad)
    self:setScrollHeight(h)
end
function menu:calcWidth()
    local t,maximum=self.table,0
    for _,option in ipairs(t.options) do maximum=math.max(maximum,measure(t.font,option.name)) end
    return math.max(100,t.itemHgt-12+6+maximum+24+measure(t.font,'>')+4)
end
function menu:addOption(name,target,fn,...)
    if getCore():isTutorial() and self:getOptionFromName(name) then return end
    local option=self:allocOption(name,target,fn,...)
    self:getOptions()[self:getNumOptions()]=option
    self:setNumOptions(self:getNumOptions()+1)
    self:calcHeight()
    self:setWidth(self:calcWidth())
    return option
end
function menu:addDebugOption(...)
    if DebugOptions.instance:getBoolean('UI.HideDebugContextMenuOptions') then return end
    local option=self:addOption(...)
    if option then option.iconTexture=Texture.getSharedTexture('media/textures/Item_Plumpabug_Left.png') end
    return option
end
function menu:addGetUpOption(name,target,fn,...)
    return self:addOption(name,self.table,rawget(self.table,'onGetUpAndThen'),fn,target,...)
end
function menu:addActionsOption(label,fn,...)
    local actor=getSpecificPlayer(self.table.player)
    return self:addOption(label,actor,LuaManager.getFunctionObject('ISTimedActionQueue.queueActions'),fn,{...})
end
function menu:getContextFromOption(name)
    local option=self:getOptionFromName(name)
    if option then return self.table.instanceMap[option.subOption] end
end
function menu:isOptionSingleMenu() return getCore():getOptionSingleContextMenu(self.table.player) end
for _,axis in ipairs({'X','Y'}) do
    local key='slideGoal'..axis
    menu['setSlideGoal'..axis]=function(self,start,finish)
        local t=self.table
        local set=self['set'..axis]
        set(self,finish)
        t[key]=nil
        if self:isOptionSingleMenu() and helper.getJoypadState(t.player) then
            set(self,start)
            t[key],t.slideGoalTime=finish,getTimestampMs()
            if axis=='Y' then t.slideGoalDY=finish-start end
        end
    end
end
function menu:removeLastOption()
    local options,pool,t=self:getOptions(),self:getOptionPool(),self.table
    if #options==0 then return end
    pool[#pool+1]=table.remove(options)
    self:setNumOptions(self:getNumOptions()-1)
    if t.requestX and t.requestY then
        self:setSlideGoalX(t.requestX+20,t.requestX)
        self:setSlideGoalY(t.requestY-10,t.requestY)
    end
    self:calcHeight()
    self:setWidth(self:calcWidth())
end
function menu:setFont(font)
    local t=self.table
    t.font,t.fontHgt=font,fontHeight(font)
    t.itemHgt=t.fontHgt+t.padY*2
end
function menu:setFontFromOption()
    local name=getCore():getOptionContextMenuFont()
    self:setFont(name=='Large' and UIFont.Large or name=='Small' and UIFont.Small or UIFont.Medium)
end
function menu.getNew(parent)
    local player=number(parent.table.player)
    local context=helper.getPlayerContextMenu(player) or parent.table
    context.subMenuPool,context.instanceMap=context.subMenuPool or {},context.instanceMap or {}
    local reuse=table.remove(context.subMenuPool)
    local child=reuse and menu.new(reuse) or menu.new(0,0,1,1,1.5)
    context.subInstance=child.table
    child:initialise()
    child:instantiate()
    child:addToUIManager()
    child:clear()
    child:setFontFromOption()
    child:setX(parent:getX())
    child:setY(parent:getY())
    child.table.parent,child.table.forceVisible=parent:getTable(),true
    child:setVisible(false)
    child:bringToTop()
    child.table.player=player
    menu.new(context):setForceCursorVisible(player==0)
    context.subOptionNums=number(context.subOptionNums)+1
    child.table.subOptionNums=context.subOptionNums
    context.instanceMap[context.subOptionNums]=child.table
    return child
end
local function resetTip(self)
    local t=self.table
    self:noBackground()
    t.name,t.description,t.width,t.height=nil,'',0,0
    t.borderColor=rgba(t.borderColor,0.4,0.4,0.4,1)
    t.backgroundColor=rgba(t.backgroundColor,0,0,0,0)
    anchor(t)
    local desc=t.descriptionPanel
    desc.marginLeft,desc.marginRight=0,0
    desc.backgroundColor=rgba(desc.backgroundColor,0,0,0,0.3)
    desc.borderColor=rgba(desc.borderColor,1,1,1,0.1)
    t.owner,t.contextMenu,t.followMouse=nil,nil,true
end
function tooltip.new(value)
    if value then return construct(tooltip,value) end
    local self=construct(tooltip,0,0,0,0)
    local rich=helper.callLuaClass('ISRichTextPanel','new',nil,0,0,0,0)
    local desc=rich and panel.new(rich) or panel.new(0,0,0,0)
    self.table.descriptionPanel=desc:getTable()
    desc:initialise()
    desc:instantiate()
    desc:noBackground()
    resetTip(self)
    self.table.nameMarginX,self.table.defaultMyWidth=50,220
    return self
end
function tooltip:setName(name) self.table.name=name end
function tooltip:reset()
    self:setVisible(false)
    resetTip(self)
    local t=self.table
    t.texture,t.footNote,t.maxLineWidth,t.desiredX,t.desiredY=nil,nil,nil,nil,nil
end

local finder={}
AdjacentFreeTileFinder=finder
function finder.new() return record(finder,{}) end
function finder.privCanStand(sq)
    if not sq or sq:has(IsoFlagType.solid) then return false end
    if sq:has(IsoFlagType.solidtrans) and not (sq:isAdjacentToWindow() or sq:isAdjacentToHoppable()) then return false end
    return sq:TreatAsSolidFloor()
end
function finder.privTrySquareForWalls2(from,x,y,z)
    local cell=from.getCell and from:getCell() or getWorld():getCell()
    return finder.privTrySquareForWalls(from,cell:getGridSquare(x,y,z))
end
function finder.privTrySquareForWalls(a,b)
    if not a or not b then return false end
    local x,y,r,s=a:getX(),a:getY(),b:getX(),b:getY()
    if x==r and y==s then return true end
    if x==r or y==s then
        local edge=x==r and 'N' or 'W'
        local source,target=a,b
        if x<r or y<s then source,target=b,a end
        if source:has('DoorWall'..edge) and not source:isDoorBlockedTo(target) then return true end
        return not source:has(IsoFlagType['cut'..edge]) and not source:has(IsoFlagType['collide'..edge])
    end
    local z,check=a:getZ(),finder.privTrySquareForWalls2
    return check(a,r,y,z) and check(a,x,s,z) and check(b,r,y,z) and check(b,x,s,z)
end
function finder.privTrySquare(a,b,exclude)
    if not a or not b or a:getZ()~=b:getZ() then return false end
    if exclude then
        for _,v in pairs(exclude) do
            if v:getX()==b:getX() and v:getY()==b:getY() and v:getZ()==b:getZ() then return false end
        end
    end
    return finder.privTrySquareForWalls(a,b) and finder.privCanStand(b)
end
function finder.isTileOrAdjacent(a,b)
    if a==b then return true end
    return a~=nil and b~=nil and math.abs(a:getX()-b:getX())<=1 and math.abs(a:getY()-b:getY())<=1 and finder.privTrySquare(a,b)
end
function finder.Find(square,actor,exclude)
    local choices={}
    for _,order in ipairs({{'W','E','N','S'},{'NW','NE','SW','SE'}}) do
        for _,key in ipairs(order) do
            local nextSquare=square:getAdjacentSquare(IsoDirections[key])
            if finder.privTrySquare(square,nextSquare,exclude) then choices[#choices+1]=nextSquare end
        end
        if #choices>0 then break end
    end
    local best,distance=nil,100000
    for _,sq in ipairs(choices) do
        local d=sq:DistToProper(actor)
        if d<distance and sq:canReachTo(square) then best,distance=sq,d end
    end
    return best
end

local logic={}
ISWorldObjectContextMenuLogic=logic
function logic.new() return record(logic,{}) end
function logic.getAllObjectOnSquare(square,doneSquares,doneObjects,objects)
    if not square or not doneSquares:add(square) then return end
    local list=square:getObjects()
    for i=0,list:size()-1 do
        local item=list:get(i)
        if doneObjects:add(item) then objects[#objects+1]=item end
    end
end
function logic.getAllObjects(objects)
    local squares,seen,out=HashSet.new(),HashSet.new(),{}
    for _,item in pairs(objects) do
        if not seen:contains(item) then
            logic.getAllObjectOnSquare(item:getSquare(),squares,seen,out)
            if seen:add(item) then out[#out+1]=item end
        end
    end
    return out
end
function logic.getBestWindowFrame(actor)
    local square,dir=actor:getCurrentSquare(),actor:getCardinalDirection()
    for _,d in ipairs({dir,dir:Rot180(),dir:RotRight(2),dir:RotLeft(2)}) do
        local frame=square:getWindowThumpableTo(square:getAdjacentSquare(d))
        if frame then return frame end
    end
end
function logic.getSquaresInRadius(x,y,z,radius,done,squares)
    local left,right=math.floor(x-radius),math.ceil(x+radius)
    local top,bottom=math.floor(y-radius),math.ceil(y+radius)
    assert((right-left+1)*(bottom-top+1)<=1048576,'context search too large')
    local cell=getWorld():getCell()
    for v=top,bottom do for u=left,right do
        local square=cell:getGridSquare(u,v,z)
        if square and not helper.tableContainsKey(done,square) then done[square]=true squares[#squares+1]=square end
    end end
end
function logic.getWorldObjectsInRadius(player,x,y,squares,radius,objects)
    local core=getCore()
    radius=48/(core.getZoom and core:getZoom(player) or 1)
    for _,sq in pairs(squares) do
        local items=sq:getWorldObjects()
        for i=0,items:size()-1 do
            local item=items:get(i)
            local dx,dy=x-item:getScreenPosX(player),y-item:getScreenPosY(player)
            if dx*dx+dy*dy<=radius*radius then objects[#objects+1]=item end
        end
    end
end
function logic.getFarmingSystem()
    if not CGlobalObjects then return end
    for i=0,CGlobalObjects.getSystemCount()-1 do
        local system=CGlobalObjects.getSystemByIndex(i)
        if system:getName()=='CFarmingSystem' then return system end
    end
end
function logic.farmingSystem_getLuaObjectOnSquare(sq)
    if not sq then return end
    local system=logic.getFarmingSystem()
    local object=system and system:getObjectAt(sq:getX(),sq:getY(),sq:getZ())
    if object then
        local value=object:getModData()
        helper.callLuaClass('CGlobalObject','updateFromIsoObject',value)
        return value
    end
end
local soils={}
do
    for _,name in ipairs({'floors_exterior_natural_01_13','blends_street_01_55','blends_street_01_54','blends_street_01_53','blends_street_01_48'}) do soils[name]='gravel' end
    for _,name in ipairs({'blends_natural_01_0','blends_natural_01_5','blends_natural_01_6','blends_natural_01_7','floors_exterior_natural_01_24'}) do soils[name]='sand' end
    for _,name in ipairs({'blends_natural_01_96','blends_natural_01_103','blends_natural_01_101','blends_natural_01_102'}) do soils[name]='clay' end
end
function logic.getDirtGravelSand(sq)
    local items=sq:getObjects()
    local index=sq:getNextNonItemObjectIndex(0)
    while index>=0 and index<items:size() do
        local object=items:get(index)
        index=sq:getNextNonItemObjectIndex(index+1)
        if (not object:hasModData() or not object:getModData().shovelled) and
            (isServer() or not logic.farmingSystem_getLuaObjectOnSquare(sq)) then
            local sprite=object:getSprite()
            local name=sprite and sprite:getName()
            if name then
                local kind=soils[name]
                if not kind and (name:match('^blends_natural_01_') or name:match('^floors_exterior_natural')) then kind='dirt' end
                if kind then return {[kind]=object} end
            end
        end
    end
end
function logic.isGraveFilledIn(obj)
    if not obj or obj:getName()~='EmptyGraves' then return false end
    if obj:getModData().filled==true then return true end
    local sprite=obj:getSprite()
    local name=sprite and sprite:getName()
    return name~=nil and name:match('^location_community_cemetary_01_4[0-3]$')~=nil
end
function logic.isGraveFullOfCorpses(obj)
    if not obj or obj:getName()~='EmptyGraves' then return false end
    local capacity=helper.callLuaClass('ISEmptyGraves','getMaxCorpses',nil,obj)
    return number(obj:getModData().corpses)>=number(capacity)
end
function logic.isForceDropHeavyItem(item) return item~=nil and item:isForceDropHeavyItem() end
function logic.compareType(wanted,value)
    if type(value)=='table' then
        if wanted and not wanted:find('.',1,true) then return logic.compareType(wanted,value:getType()) end
        return logic.compareType(wanted,value:getFullType()) or logic.compareType(wanted,value:getType())
    end
    if not wanted or not wanted:find('/',1,true) then return wanted==value end
    local first,last=wanted:find(value,1,true)
    return first~=nil and (first==1 or wanted:sub(first-1,first-1)=='/') and (last==#wanted or wanted:sub(last+1,last+1)=='/')
end
function logic.getMoveableDisplayName(obj)
    local sprite=obj and obj:getSprite()
    local props=sprite and sprite:getProperties()
    if props and props:has('CustomName') then
        local name=props:get('CustomName')
        if props:has('GroupName') then name=props:get('GroupName')..' '..name end
        return Translator.getMoveableDisplayName(name)
    end
end
function logic.isSomethingTo(object,actor)
    local location=object and object:getSquare()
    if not location then return false end
    local from=actor:getCurrentSquare()
    if not finder.isTileOrAdjacent(from,location) then from=finder.Find(location,actor) end
    return from~=nil and location:isSomethingTo(from)
end
function logic.formatWaterAmount(object,amount,capacity)
    local name=object:getFluidUiName()
    if capacity>=9999 then return name..': '..getText('Tooltip_WaterUnlimited') end
    return string.format('%s: %.2fL / %.2fL',name,amount,capacity)
end
function logic.predicateCleaningLiquid(item)
    if not item or not item:hasComponent(ComponentType.FluidContainer) then return false end
    local vessel=item:getFluidContainer()
    local minimum=ZomboidGlobals and (ZomboidGlobals.CleanBloodBleachAmount or ZomboidGlobals.cleanBloodBleachAmount) or 0
    return vessel~=nil and (vessel:contains(Fluid.Bleach) or vessel:contains(Fluid.CleaningLiquid)) and vessel:getAmount()>=minimum
end
local function cleanTool(item) return not item:isBroken() and item:hasTag(ItemTag.CLEAN_STAINS) end
function logic.canCleanBlood(actor,sq)
    local inv=actor:getInventory()
    return sq~=nil and sq:haveStains() and inv:getFirstRecurse(logic.predicateCleaningLiquid)~=nil and inv:getFirstRecurse(cleanTool)~=nil
end
function logic.canCleanGraffiti(actor,sq)
    local inv=actor:getInventory()
    local function cleaner(item)
        local v=item:getFluidContainer()
        return v~=nil and v:getAmount()>=1.25 and v:contains(Fluid.Petrol)
    end
    return sq~=nil and sq:haveGraffiti() and inv:getFirstRecurse(cleaner)~=nil and inv:getFirstRecurse(cleanTool)~=nil
end
function logic.predicateStoreFuel(item)
    local v=item:getFluidContainer()
    return v~=nil and (v:isEmpty() or v:contains(Fluid.Petrol) and v:getAmount()<v:getCapacity() and not item:isBroken())
end
function logic.addToolTip()
    local context=ISWorldObjectContextMenu
    local previous=table.remove(context.tooltipPool)
    local tip=tooltip.new(previous)
    context.tooltipsUsed[#context.tooltipsUsed+1]=tip:getTable()
    tip:reset()
    return tip
end
function logic.doContextConfigOptionsFromFetch(context,fetch,actor)
    logic.doContextConfigOptions(context,fetch.entityContext,actor)
end
function logic.doContextConfigOptions(context,entity,actor)
    local entries=entity:getComponent(ComponentType.ContextMenuConfig):getEntries()
    for i=0,entries:size()-1 do
        local action=entries:get(i)
        local label=getText('ContextMenu_'..action:getMenu())
        local submenu=action:getCustomSubmenu()
        if submenu then
            local args={option=context:addOption(label,nil,nil),entity=entity,playerObj=actor,extraParam=action:getExtraParam()}
            local fn=LuaManager.getFunctionObject(submenu)
            if fn then api.protectedCall(fn,context:getTable(),args) end
        end
        if action:getCustomFunction() then
            local fn=LuaManager.getFunctionObject('ISWorldObjectContextMenu.onCustomFunction')
            local option=context:addGetUpOption(label,context,fn,entity,actor,action)
            if option then option.iconTexture=action:getIcon() and TexturePackPage.getTexture(action:getIcon()) end
        end
    end
end
function logic.callCustomFunction(action,a,b,c)
    local fn=LuaManager.getFunctionObject(action:getCustomFunction())
    if not fn then return end
    if c~=nil then api.protectedCall(fn,a,b,c,action:getExtraParam())
    else api.protectedCall(fn,a,b,action:getExtraParam()) end
end
"#;

const META_AREAS: &str = r#"
local api=...
-- These records exist in the script VM only. Neither loading an archive nor
-- editing the lists changes host permissions, membership or player spawns.
local floor,min,max=math.floor,math.min,math.max
local function int(n)
    assert(type(n)=='number' and n%1==0 and n>=-2147483648 and n<=2147483647,'invalid coordinate')
    return n
end
local function signed(v) return (v+2147483648)%4294967296-2147483648 end
local function user(v) if type(v)=='string' then return v end return v:getUsername() end
local function first(list,p)
    for i=0,list:size()-1 do local v=list:get(i) if p(v) then return v end end
end
local function access(t,k,integer)
    t['get'..k]=function(self) return self[k] end
    t['set'..k]=function(self,v) self[k]=integer and int(v) or v end
end
local zones,houses=ArrayList.new(),ArrayList.new()
local n,h={},{}
local nm,hm={__index=n,__metatable=false},{__index=h,__metatable=false}
local kind=setmetatable({},{__mode='k'})
local N,H={nonPvpZoneList=zones},{}
NonPvpZone,SafeHouse=N,H
function N.new(name,x,y,x2,y2)
    local v=setmetatable({X=0,Y=0,X2=0,Y2=0,Size=0,Title=name},nm)
    if x then
        v.X,v.Y,v.X2,v.Y2=min(int(x),int(x2)),min(int(y),int(y2)),max(x,x2),max(y,y2)
        v.Size=signed(math.abs(signed(v.X-v.X2+v.Y-v.Y2)))
    end
    kind[v]=n
    return v
end
for _,k in ipairs({'X','Y','X2','Y2','Size','Title'}) do access(n,k,k~='Title') end
function N.addNonPvpZone(name,x,y,x2,y2)
    local v=N.new(name,x,y,x2,y2)
    zones:add(v)
    return v
end
function api.projectPeaceZones(entries)
    local fresh={}
    for i,row in ipairs(entries) do fresh[i]=N.new(row.title,row[1],row[2],row[3],row[4]) end
    zones:clear()
    for _,zone in ipairs(fresh) do zones:add(zone) end
end
function N.getAllZones() return zones end
function N.getZoneByTitle(name) return first(zones,function(v) return v.Title==name end) end
function N.removeNonPvpZone(name)
    local v=N.getZoneByTitle(name)
    if v then zones:remove(v) end
end
function N.getNonPvpZone(x,y)
    return first(zones,function(v) return x>=v.X and x<v.X2 and y>=v.Y and y<v.Y2 end)
end
function N.isInNonPvpZone(actor) return N.getNonPvpZone(floor(actor:getX()),floor(actor:getY()))~=nil end
n.syncNonPvpZone=api.scriptData.syncNonPvpZone
function n:save(out)
    out:putInt(self.X) out:putInt(self.Y) out:putInt(self.X2) out:putInt(self.Y2)
    out:putInt(self.Size) out:putUTF(self.Title)
end
function n:load(input,version)
    assert(version<=251 and kind[self]==n)
    local b=api.bufferCursor(input)
    local x,y,x2,y2,size,name=b:getInt(),b:getInt(),b:getInt(),b:getInt(),b:getInt(),b:getUTF()
    self.X,self.Y,self.X2,self.Y2,self.Size,self.Title=x,y,x2,y2,size,name
    input:position(b:position())
end
function H.getOnlineID(x,y)
    local sum=signed(int(x)+int(y))
    local low=sum%65536
    local product=signed(low*(low+1)+(sum-low)*(2*low+1)%4294967296)
    return signed(product/2+x)
end
function H.new(x,y,w,height,owner)
    local v=setmetatable({X=int(x),Y=int(y),W=int(w),H=int(height),Owner=owner,Title='Safehouse',
        Players=ArrayList.new(),respawn=ArrayList.new(),LastVisited=0,DatetimeCreated=0,
        HitPoints=0,OpenTimer=0,PlayerConnected=0,OnlineID=H.getOnlineID(x,y)},hm)
    v.id=string.format('%d,%d at %.0f',x,y,getTimeInMillis())
    v.Players:add(owner)
    kind[v]=h
    return v
end
for _,k in ipairs({'X','Y','W','H','HitPoints','OnlineID','OpenTimer','PlayerConnected'}) do access(h,k,true) end
for _,k in ipairs({'LastVisited','DatetimeCreated','Location','Title','Players'}) do access(h,k,false) end
function h:getId() return self.id end
function h:getX2() return signed(self.X+self.W) end
function h:getY2() return signed(self.Y+self.H) end
function h:containsLocation(x,y) return x>=self.X and y>=self.Y and x<self:getX2() and y<self:getY2() end
function h:getDatetimeCreatedStr() return SimpleDateFormat.new('yyyy-MM-dd HH:mm:ss'):format(self.DatetimeCreated) end
function h:getOwner() return self.Owner end
function h:setOwner(name) self.Owner=name self.Players:remove(name) end
function h:isOwner(v) return self.Owner==user(v) end
function h:getPlayersRespawn() return self.respawn end
function h:setRespawnInSafehouse(on,name)
    if on then
        if not self.respawn:contains(name) then self.respawn:add(name) end
    else self.respawn:remove(name) end
end
function h:isRespawnInSafehouse(name) return self.respawn:contains(name) end
local function member(v,name) return v.Owner==name or v.Players:contains(name) end
function h:updatePlayersConnected()
    local players=getOnlinePlayers()
    local count=0
    for i=0,players:size()-1 do
        if member(self,players:get(i):getUsername()) then count=count+1 end
    end
    self.PlayerConnected=count
end
function H.updateSafehousePlayersConnected()
    for i=0,houses:size()-1 do houses:get(i):updatePlayersConnected() end
end
function h:addPlayer(name)
    if not self.Players:contains(name) then self.Players:add(name) H.updateSafehousePlayersConnected() end
end
function h:removePlayer(name)
    if self.Players:contains(name) then self.Players:remove(name) self.respawn:remove(name) end
end
function H.clearSafehouseList() houses:clear() end
H.init=H.clearSafehouseList
function H.getSafehouseList() return houses end
function H.addSafeHouse(x,y,w,height,owner)
    if type(x)=='table' then
        if not api.scratchSquare(x) or not api.isPreviewActor(y) or not y.getUsername then return end
        local b=x:getBuilding()
        local d=b and b:getDef()
        if not api.detachedDefinition(d) then return end
        x,y,w,height,owner=d:getX()-2,d:getY()-2,d:getW()+4,d:getH()+4,y:getUsername()
    end
    local v=H.new(x,y,w,height,owner)
    v:setOwner(owner)
    v.LastVisited=getTimeInMillis()
    houses:add(v)
    H.updateSafehousePlayersConnected()
    return v
end
function H.getSafeHouse(x,y,w,height)
    if type(x)=='table' then return first(houses,function(v) return v:containsLocation(x:getX(),x:getY()) end) end
    if type(x)=='string' then return first(houses,function(v) return v.Title==x end) end
    if y==nil then return first(houses,function(v) return v.OnlineID==x end) end
    return first(houses,function(v) return v.X==x and v.Y==y and v.W==w and v.H==height end)
end
function H.getSafehouseOverlapping(x,y,x2,y2,ignore)
    return first(houses,function(v)
        return v~=ignore and x<v:getX2() and y<v:getY2() and x2>v.X and y2>v.Y
    end)
end
function H.intersects(x,y,x2,y2) return x2>x and y2>y and H.getSafehouseOverlapping(x,y,x2,y2)~=nil end
function H.getSafehouseByOwner(name) return first(houses,function(v) return v.Owner==name end) end
function H.hasSafehouse(value)
    local name=user(value)
    return first(houses,function(v) return member(v,name) end)
end
function H.isInSameSafehouse(a,b) return first(houses,function(v) return member(v,a) and member(v,b) end)~=nil end
-- Replace only the host projections. Independently loaded records
-- belong to the caller. No VM change is an input to the host roster.
local projected={}
-- VM records are snapshots. Mutating them cannot send a reply or change access.
local W,war,wars,visible={},{},{},ArrayList.new()
WarManager=W
local warTable={__index=war,__metatable=false}
local function states() return api.enumClass('zombie.network.WarManager$State') end
W.State=setmetatable({},{__index=function(_,key) return states()[key] end,__metatable=false})
function W.State.valueOf(id)
    if type(id)=='number' then
        local enum=states()
        if id>=0 and id<=6 and id%1==0 then return enum.values()[id+1] end
        return enum.Ended
    end
    return states().valueOf(id)
end
function war:getOnlineID() return self.id end
function war:getAttacker() return self.attacker end
function war:getDefender()
    local house=H.getSafeHouse(self.id)
    return house and house:getOwner() or ''
end
function war:getState() return self.state end
function war:getTimestamp() return self.timestamp end
function war:getTime()
    local now=GameTime.getServerTimeMills()
    if now<=0 or now>=self.timestamp then return '00:00:00' end
    local seconds=floor((self.timestamp-now)/1000)
    return string.format('%02d:%02d:%02d',floor(seconds/3600),floor(seconds/60)%60,seconds%60)
end
function war:isRelevant(name)
    if name==nil then return false end
    if name==self.attacker or Faction.isInSameFaction(self.attacker,name) then return true end
    local house=H.getSafeHouse(self.id)
    return house~=nil and (member(house,name) or Faction.isInSameFaction(house.Owner,name))
end
function W.getWarDuration() return (getServerOptions():getInteger('WarDuration') or 3600)*1000 end
function W.getStartDelay() return (getServerOptions():getInteger('WarStartDelay') or 600)*1000 end
function W.getWar(id,name)
    for _,item in ipairs(wars) do
        if item.id==id and item.attacker==name then return item end
    end
end
function W.isWarClaimed(key)
    -- The numeric overload checks availability. The string overload checks ownership.
    local byId=type(key)=='number'
    for _,item in ipairs(wars) do
        if byId and item.id==key then return false end
        if not byId and item.attacker==key then return true end
    end
    return byId
end
function W.isWarStarted(id,name)
    for _,item in ipairs(wars) do
        if item.id==id and item.state==states().Started then return item:isRelevant(name) end
    end
    return false
end
function api.projectSafehouses(rows)
    local nextSet={}
    wars={}
    for _,v in pairs(projected) do houses:remove(v) end
    for _,row in ipairs(rows) do
        local v=projected[row.channel] or H.new(row.x,row.y,row.width,row.height,row.owner)
        nextSet[row.channel]=v
        v.X,v.Y,v.W,v.H=row.x,row.y,row.width,row.height
        v.Owner,v.Title,v.OnlineID,v.LastVisited=row.owner,row.title,row.id,row.visited
        v.PlayerConnected,v.HitPoints,v.OpenTimer=row.connected,row.points,0
        v.Players,v.respawn,v.invites=ArrayList.new(),ArrayList.new(),{}
        for _,name in ipairs(row.members) do v.Players:add(name) end
        for _,name in ipairs(row.respawn) do v.respawn:add(name) end
        for _,name in ipairs(row.invites) do v.invites[name]=true end
        for _,record in ipairs(row.wars) do
wars[#wars+1]=setmetatable({
    id=v.OnlineID,attacker=record.account,state=W.State.valueOf(record.ordinal),
    timestamp=GameTime.getServerTimeMills()+record.remaining
},warTable)
        end
        houses:add(v)
    end
    projected=nextSet
end
function h:hasInvite(name) return self.invites~=nil and self.invites[name]==true end
function h:addInvite(name) self.invites=self.invites or {} self.invites[name]=true end
function h:removeInvite(name) if self.invites then self.invites[name]=nil end end
local function option(key,default)
    local v=getServerOptions():getBoolean(key)
    if v==nil then return default end
    return v
end
local function allowed(player,cap)
    local role=type(player)=='table' and player.getRole and player:getRole()
    return role and role.hasCapability and role:hasCapability(cap) or false
end
function W.getWarRelevent(player)
    visible:clear()
    local all=allowed(player,Capability.CanGoInsideSafehouses)
    for _,item in ipairs(wars) do
        if all or item:isRelevant(user(player)) then visible:add(item) end
    end
    return visible
end
function W.getWarNearest(player)
    local list,earliest=W.getWarRelevent(player),nil
    for i=0,list:size()-1 do
        local item=list:get(i)
        if not earliest or item.timestamp<earliest.timestamp then earliest=item end
    end
    return earliest
end
function H.isSafehouseAllowClaimWar(house,player)
    if not option('War',false) or not house or not player then return false end
    local name=user(player)
    return not W.isWarClaimed(name) and not member(house,name)
end
function h:playerAllowed(player)
    return member(self,user(player)) or allowed(player,Capability.CanGoInsideSafehouses)
end
function h:alreadyHaveSafehouse(player)
    if option('PlayerSafehouse',false) then return H.hasSafehouse(player) end
end
function H.allowSafeHouse(player)
    if option('AdminSafehouse',false) then return allowed(player,Capability.CanSetupSafehouses) end
    return option('PlayerSafehouse',false) and H.hasSafehouse(player)==nil and
        player:getHoursSurvived()>=(getServerOptions():getInteger('SafehouseDaySurvivedToClaim') or 0)*24
end
function H.removeSafeHouse(house) houses:remove(house) end
function H.isSafeHouse(square,name,disable)
    local v=square and H.getSafeHouse(square)
    if not v or (name~=nil and member(v,name)) then return nil end
    if disable and option('DisableSafehouseWhenOwnerConnected',false)
        and (v.PlayerConnected>0 or v.OpenTimer>0) then return nil end
    return v
end
function H.isPlayerAllowedOnSquare(player,square)
    return option('SafehouseAllowTrepass',true) or H.isSafeHouse(square,player:getUsername(),true)==nil
end
function H.isSafehouseAllowTrepass(square,player)
    if not square or not player or allowed(player,Capability.CanGoInsideSafehouses)
        or H.isPlayerAllowedOnSquare(player,square) then return true end
    local house=H.getSafeHouse(square)
    return house~=nil and W.isWarStarted(house.OnlineID,user(player))
end
function H.isSafehouseAllowInteract(square,player)
    local v=square and H.getSafeHouse(square)
    return not v or not player or v:playerAllowed(player) or W.isWarStarted(v.OnlineID,user(player))
end
function H.isSafehouseAllowLoot(square,player)
    return option('SafehouseAllowLoot',true) or H.isSafehouseAllowInteract(square,player)
end
local function names(out,list)
    out:putInt(list:size())
    for i=0,list:size()-1 do out:putUTF(list:get(i)) end
end
function h:save(out)
    out:putInt(self.X) out:putInt(self.Y) out:putInt(self.W) out:putInt(self.H)
    out:putUTF(self.Owner) out:putInt(self.HitPoints)
    names(out,self.Players)
    out:putLong(self.LastVisited) out:putUTF(self.Title)
    out:putLong(self.DatetimeCreated) out:putUTF(self.Location)
    names(out,self.respawn)
end
local function readNames(b,list,unique)
    local count=b:getInt()
    assert(count>=0 and count<=floor(b:remaining()/2),'invalid resident count')
    for i=1,count do
        local name=b:getUTF()
        if not unique or not list:contains(name) then list:add(name) end
    end
end
local function readHouse(input,version)
    assert(version<=251)
    local b=api.bufferCursor(input)
    local v=H.new(b:getInt(),b:getInt(),b:getInt(),b:getInt(),b:getUTF())
    if version>=216 then v.HitPoints=b:getInt() end
    readNames(b,v.Players,true)
    v.LastVisited,v.Title=b:getLong(),b:getUTF()
    if version>=223 then v.DatetimeCreated,v.Location=b:getLong(),b:getUTF() end
    readNames(b,v.respawn,false)
    input:position(b:position())
    return v
end
function H.load(input,version)
    local v=readHouse(input,version)
    houses:add(v)
    return v
end
function api.stageMetaAreas(input,version)
    local safe,areas={},{}
    local function count()
        local n=input:getInt()
        assert(n>=0 and n*22<=input:remaining(),'invalid area record count')
        return n
    end
    for i=1,count() do safe[i]=readHouse(input,version) end
    for i=1,count() do
        local area=N.new()
        area:load(input,version)
        areas[i]=area
    end
    return function()
        houses:clear()
        zones:clear()
        for _,v in ipairs(safe) do houses:add(v) end
        for _,v in ipairs(areas) do zones:add(v) end
    end
end
"#;

pub(super) fn install_world_stories(lua: &Lua,api:&mlua::Table) -> mlua::Result<()> {
    lua.load(WORLD_STORIES).set_mode(ChunkMode::Text)
        .call::<()>((lua.create_function(|_,n:f32| Ok(n))?,api.clone()))
}
const WORLD_STORIES: &str = r#"
local float,api=...
local base,building,vehicle,zone={},{},{},{baseChance=15,zoneStory='ZoneStory',totalChance=0}
base.s_tempVector2=Vector2.new()
RandomizedWorldBase,RandomizedBuildingBase,RandomizedVehicleStoryBase,RandomizedZoneStoryBase=base,building,vehicle,zone
function zone.cleanSquareForStory(sq)
    if sq then sq:cleanSquareForStory() end
end
for _,kind in ipairs({building,vehicle,zone}) do setmetatable(kind,{__index=base}) end
-- Coordinate-based story actions require an explicitly supplied private cell.
-- Unscoped stories retain read-only access to the shared terrain view.
local scopes=setmetatable({},{__mode='k'})
local function story(kind,cell)
    local value=setmetatable({minimumDays=0,maximumDays=0,minimumRooms=0,unique=false,rat=false,
        debugLine='',reallyAlwaysForce=false,vehicleKeyAdded=false},{__index=kind})
    scopes[value]=cell and api.scratchCell(cell) and cell or false
    return value
end
function base.new(cell) return story(base,cell) end
function base:getName() return self.name end
function base:getDebugLine() return self.debugLine end
function base:setDebugLine(line) self.debugLine=line end
function base:getMaximumDays() return self.maximumDays end
function base:setMaximumDays(n) self.maximumDays=n end
function base:isUnique() return self.unique end
function base:isRat() return self.rat end
function base:setUnique(value) self.unique=value end
function base:isTimeValid(force)
    if self.minimumDays==0 and self.maximumDays==0 then return true end
    local day=float(getGameTime():getWorldAgeDaysSinceBegin())
    return (self.minimumDays<=0 or day>=self.minimumDays) and (self.maximumDays<=0 or day<=self.maximumDays)
end
function base.getSq(x,y,z) return getCell():getGridSquare(x,y,z) end
do
local function matches(self,sq)
    local c=scopes[self]
    return api.scratchSquare(sq) and (not c or c==sq:getCell()) and api.terrainCell(sq:getChunk())==sq:getCell()
end
local function scopeFor(self,zone)
    local explicit=scopes[self]
    local grid=zone and api.definitionGrid(zone)
    local owner=grid and api.terrainOwner(grid)
    if grid and (not owner or explicit and explicit~=owner) then return end
    return explicit or owner
end
function base:checkRadiusForCarSpawn(sq,radius)
    -- The reference loops query the original tile on each iteration.
    return radius>=1 and (not sq or sq:isVehicleIntersecting() or sq:isSolid() or sq:isSolidTrans() or sq:HasTree())
end
function base:checkAreaForCarsSpawn(sq) return self:checkRadiusForCarSpawn(sq,2) end
local function publish(v,crashed,key)
    if not IsoChunk.doSpawnedVehiclesInInvalidPosition(v) then return end
    if key then v.keySpawned=true end
    v:addToWorld(crashed==true)
    if v.addedToWorld then VehiclesDB2.instance:addVehicle(v)
    else IsoChunk.removeFromCheckedVehicles(v) end
end
local function place(self,sq,zone,x,y,z,angle,name,script,skin,distribution,crashed,flipped,choose)
    if not matches(self,sq) or type(angle)~='number' or not (math.abs(angle)<1e9) then return end
    if zone and api.definitionGrid(zone) and scopeFor(self,zone)~=sq:getCell() then return end
    if not name or name=='' then name='junkyard' end
    local v=BaseVehicle.new(sq:getCell())
    v.specificDistributionId=distribution
    local kind=VehicleType.getRandomVehicleType(name,false)
    if script and script~='' then
        local template=getScriptManager():getVehicle(script)
        if not template then return end
        v:setScriptName(template:getFullName())
        v:setScript()
        if skin~=nil then v:setSkinIndex(skin) end
    else
        if not kind then return end
        v:setVehicleType(kind.name)
        if choose and not sq:getChunk():RandomizeModel(v,zone,name,kind) then return end
    end
    if not v:getScript() then return end
    if kind and kind.isSpecialCar then v:setDoColor(false) end
    v:setDir(IsoDirections.fromAngle(angle))
    local yaw=float(angle-float(math.pi/2))
    if yaw>math.pi*2 then yaw=float(yaw%(math.pi*2)) end
    local sine,cosine=float(math.sin(-yaw/2)),float(math.cos(-yaw/2))
    local height
    if flipped then
        local tilt=float(math.pi)/2
        local sz,cz=float(math.sin(tilt)),float(math.cos(tilt))
        v.pose={float(sine*sz),float(sine*cz),float(cosine*sz),float(cosine*cz)}
        height=math.max(float(float(z*3)*float(0.8164967)),
float(float(math.floor(z)+v:getScript():getExtents().y)+float(0.1)))
        v.savedPhysicsZ,v.physicsHeight=height,height
        z=float(height/float(2.44949))
    else v.pose={0,sine,0,cosine} end
    v:setX(x)
    v:setY(y)
    v:setZ(z)
    publish(v,flipped or crashed,false)
    if flipped then v.savedPhysicsZ=height end
    v:setGeneralPartCondition(float(0.2),70)
    v.rust=ZombRand(100)<70 and 1 or 0
    if not flipped then
        v:setPreviouslyMoved(true)
        v:setAlarmed(false)
    end
    return v
end
local function fromSquare(self,flipped,choose,zone,sq,ch,name,script,skin,dir,distribution,crashed)
    if not matches(self,sq) or ch and api.terrainCell(ch)~=sq:getCell() then return end
    if type(skin)=='table' and not dir then skin,dir=nil,skin end
    local vector=(dir or IsoDirections.getRandom()):ToVector()
    if not flipped then vector:rotate(ZombRandFloat(-0.5,0.5)) end
    return place(self,sq,zone,sq:getX(),sq:getY(),sq:getZ(),vector:getDirection(),name,script,skin,
        distribution,crashed,flipped,choose)
end
local function coordinates(self,flipped,choose,zone,x,y,z,angle,name,script,skin,distribution,crashed)
    local cell=scopeFor(self,zone)
    if not api.scratchCell(cell) then return end
    local sq=cell:getGridSquare(math.floor(x),math.floor(y),math.floor(z))
    return place(self,sq,zone,float(x),float(y),float(z),float(angle),name,script,skin,
        distribution,crashed,flipped,choose)
end
function base:addVehicle(first,second,...)
    if type(first)=='number' then return coordinates(self,false,false,nil,first,second,...) end
    if type(second)=='number' then return coordinates(self,false,true,first,second,...) end
    if api.scratchSquare(first) then return fromSquare(self,false,false,nil,first,second,...) end
    return fromSquare(self,false,true,first,second,...)
end
function base:addVehicleFlipped(zone,value,...)
    if type(value)=='number' then return coordinates(self,true,true,zone,value,...) end
    return fromSquare(self,true,true,zone,value,...)
end
function base:spawnCar(name,sq,crashed)
    if not matches(self,sq) then return end
    local script=getScriptManager():getVehicle(name)
    if not script then return end
    local v=BaseVehicle.new(sq:getCell())
    v:setScriptName(script:getFullName())
    v:setX(sq:getX()+0.5)
    v:setY(sq:getY()+0.5)
    v:setZ(0)
    local half=ZombRandFloat(0,float(math.pi*2))/2
    v.pose={0,float(math.sin(half)),0,float(math.cos(half))}
    publish(v,crashed,true)
    v:setGeneralPartCondition(float(0.3),70)
    return v
end
local scans={{1,0},{-1,0},{0,1},{0,-1}}
function base:spawnCarOnNearestNav(name,def,distribution)
    if not api.detachedDefinition(def) then return end
    local cell=scopeFor(self,def)
    if not api.scratchCell(cell) then return end
    local cx,cy=math.modf((def.x+def.x2)/2),math.modf((def.y+def.y2)/2)
    for side,step in ipairs(scans) do
        for n=0,19 do
local sq=cell:getGridSquare(cx+step[1]*n,cy+step[2]*n,0)
if sq and sq:getZoneType()=='Nav' and not self:checkAreaForCarsSpawn(sq) then
    if side<3 then return self:spawnCar(name,sq) end
    if side==4 and distribution==nil then return self:spawnCar(name,sq,true) end
    return self:addVehicle(nil,sq,nil,nil,name,nil,nil,distribution,side==4)
end
        end
    end
end
function base.removeAllVehiclesOnZone(zone)
    local cell=zone and api.terrainOwner(api.definitionGrid(zone))
    if not api.scratchCell(cell) then return end
    for _,sq in ipairs(api.scopedBox(cell,zone.x,zone.y,zone.x+zone.w,zone.y+zone.h,0,0)) do
        local v=sq:getVehicleContainer()
        if api.previewCar(v) and cell:getVehicles():contains(v) then v:permanentlyRemove() end
    end
end
function base:addZombiesOnVehicle(count,outfit,female,v)
    local result=ArrayList.new()
    local sq=api.previewCar(v) and v:getSquare()
    if not matches(self,sq) or count>4096 then return result end
    local cell=sq:getCell()
    for i=1,count do
        local placed=false
        for attempt=1,100 do
local x=ZombRand(sq:getX()-4,sq:getX()+4)
local y=ZombRand(sq:getY()-4,sq:getY()+4)
local target=cell:getGridSquare(x,y,sq:getZ())
if target and not target:getVehicleContainer() then
    local added=self:addZombiesOnSquare(1,outfit,female,target)
    if added then result:addAll(added) end
    placed=true
    break
end
        end
        if not placed then break end
    end
    if not self.vehicleKeyAdded and not result:isEmpty() and v:getScript() and not v:getScript():neverSpawnKey() then
        local actor=result:get(ZombRand(result:size()))
        local key=v:createVehicleKey()
        if key then actor:addItemToSpawnAtDeath(key) self.vehicleKeyAdded=true end
    end
    return result
end
function base:addTrailer(v,zone,ch,name,distribution,script)
    local sq=api.previewCar(v) and v:getSquare()
    if not matches(self,sq) then return end
    local dir=v:getDir()
    local dx,dy=0,0
    if dir:isCardinal() then dx,dy=-dir:dx()*3,-dir:dy()*3 end
    local target=sq:getCell():getGridSquare(sq:getX()+dx,sq:getY()+dy,sq:getZ())
    local trailer=self:addVehicle(zone,target,ch,name,script,nil,dir,distribution)
    if trailer then v:positionTrailer(trailer) end
    return trailer
end
end
function base:getRandomRoom(def,area) return def:getRandomRoom(area,false) end
function base:getRandomRoomNoKids(def,area) return def:getRandomRoom(area,true) end
function base:getRoom(def,name) return def:getRoom(name) end
function base:getRoomNoKids(def,name) return def:getRoom(name,true) end
function base:getLivingRoomOrKitchen(def) return def:getRoom('livingroom') or def:getRoom('kitchen') end
function base.getClutterItem(entries)
    if entries and entries:size()>0 then return entries:get(ZombRand(entries:size())) end
end
function base:getClutterCopy(entries,copy)
    copy=copy or HashMap.new()
    copy:clear()
    for i=0,entries:size()-1 do
        local item=entries:get(i)
        if item~=nil then copy:put(i+1,item) end
    end
    return copy
end
-- Each VM owns one shared list per pool. Scripts populate the lists through the world singleton.
local drawNames={MedicalClutter='MedicallutterItem',FootballNightDrinks='FootballNightDrinkItem',
    FootballNightSnacks='FootballNightSnackItem',HenDoDrinks='HenDoDrinkItem',HenDoSnacks='HenDoSnackItem'}
for label in string.gmatch([[
BBQClutter BarnClutter BathroomSinkClutter BeachPartyClutter BedClutter
CarpentryToolClutter CafeClutter DeadEndClutter DormClutter FarmStorageClutter
FootballNightDrinks FootballNightSnacks GarageStorageClutter GigamartClutter GroceryClutter
HairSalonClutter HallClutter HenDoDrinks HenDoSnacks HoedownClutter
HousePartyClutter JudgeClutter KidClutter KitchenCounterClutter KitchenSinkClutter
KitchenStoveClutter LaundryRoomClutter LivingroomClutter MedicalClutter MurderSceneClutter
NastyMattressClutter OldShelterClutter OfficeCarDealerClutter OfficePaperworkClutter OfficePenClutter
OfficeOtherClutter OfficeTreatClutter OvenFoodClutter PillowClutter PokerNightClutter
RichJerkClutter SadCampsiteClutter SidetableClutter SurvivalistCampsiteClutter TwiggyClutter
UtilityToolClutter VanCampClutter WatchClutter WoodcraftClutter
]],'%S+') do
    local entries=ArrayList.new()
    base['get'..label]=function() return entries end
    local pool=label
    base['get'..(drawNames[label] or label..'Item')]=function(self)
        if entries:size()==0 then return nil end
        if pool=='KidClutter' and ZombRand(100)==0 then return 'Base.SpiffoBig' end
        if pool=='SidetableClutter' and ZombRand(10)==0 then return self:getWatchClutterItem() end
        return base.getClutterItem(entries)
    end
end

VirtualZombieManager=VirtualZombieManager or {}
VirtualZombieManager.instance=VirtualZombieManager.instance or {}
local manager=VirtualZombieManager.instance
local axis={{'N',0,-1,1},{'S',0,1,2},{'W',-1,0,4},{'E',1,0,8}}
local function bit(bits,value) return bits%(2*value)>=value end
function manager:getBlockedBits(sq)
    if not sq then return 0 end
    local mask=0
    for _,side in ipairs(axis) do
        if not sq:getAdjacentSquare(IsoDirections[side[1]]) then mask=mask+side[4]*16
        elseif sq:getPathMatrix(side[2],side[3],0) then mask=mask+side[4] end
    end
    return mask
end
for _,side in ipairs(axis) do
    local name,flag=side[1],side[4]
    local a,b=4,8
    if flag>=4 then a,b=1,2 end
    manager['canPathOnly'..name]=function(self,sq)
        local visited={}
        while sq and not visited[sq] do
visited[sq]=true
local bits=self:getBlockedBits(sq)
if not bit(bits,a) or not bit(bits,b) or bit(bits,16*flag) then return false end
if bit(bits,flag) then return true end
sq=sq:getAdjacentSquare(IsoDirections[name])
        end
        return false
    end
end
local function canSpawnOn(self,sq)
    if not sq or not sq:isFree(false) then return false end
    local bits=self:getBlockedBits(sq)
    if bits==15 then return false end
    if bit(bits,1) and bit(bits,2) and self:canPathOnlyW(sq) and self:canPathOnlyE(sq) then return false end
    return not (bit(bits,4) and bit(bits,8) and self:canPathOnlyN(sq) and self:canPathOnlyS(sq))
end
function manager:canSpawnAt(x,y,z) return canSpawnOn(self,base.getSq(x,y,z)) end
function manager:isBlockedInAllDirections(x,y,z,cell)
    local sq
    if not cell then sq=base.getSq(x,y,z)
    elseif api.scratchCell(cell) then sq=cell:getGridSquare(x,y,z) end
    return self:getBlockedBits(sq)==15
end
do
local settings={0,0.05,0.2,0.6,1,2,2.4}
function VirtualZombieManager.doKeySandboxSettings(value) return float(settings[value] or 0.6) end
-- Keep the room search order even for the final default-accept cases.
-- getRandomRoom may advance the building's room selection.
local workplaces={
    {{'Trader'},{'bank'}},
    {{'OfficeWorker','Trader'},{'cardealershipoffice','office'}},
    {{'Priest'},{'church'}},
    {{'Teacher'},{'classroom'}},
    {{'ConstructionWorker','Foreman','Mechanic','MetalWorker'},{'construction'}},
    {{'Biker','Punk','Redneck','Thug','Veteran'},{'druglab','drugshack'}},
    {{'Farmer'},{'farmstorage','producestorage'}},
    {{'Fireman'},{'firestorage'}},
    {{'Fossoil'},{'fossoil'}},
    {{'Gas2Go','ThunderGas'},{'gasstore'}},
    {{'GigaMart','Cook_Generic'},{'gigamart'}},
    {{'McCoys','Foreman'},{'loggingfactory','loggingwarehouse'}},
    {{'Mechanic','MetalWorker'},{'mechanic'}},
    {{'Doctor','Nurse'},{'medical'}},
    {{'Doctor'},{'morgue'}},
    {{'Generic','Dress','Golfer','Classy','Tourist'},{'motelroom'}},
    {{'Waiter_PileOCrepe','Chef'},{'pileocrepe'}},
    {{'Waiter_PizzaWhirled','Cook_Generic'},{'pizzawhirled'}},
    {{'Pharmacist'},{'pharmacy'}},
    {{'Postal'},{'post'}},
    {{'Waiter_Restaurant','Cook_Generic'},{'chineserestaurant','italianrestaurant','restaurant'},true},
    {{'Spiffo'},{'spiffoskitchen'}},
    {{'WaiterStripper'},{'stripclub'}},
    {{'ConstructionWorker','Foreman','Mechanic','MetalWorker'},{'batfactory','batteryfactory','brewery','cabinetfactory','dogfoodfactory','factory','fryshipping','metalshop','radiofactory','warehouse','warehouse'}},
}
local function any(look,names)
    for _,part in ipairs(names) do if look:find(part,1,true) then return true end end
    return false
end
function manager:checkZombieKeyForBuilding(look,square)
    if type(look)~='string' or not square then return false end
    local house=square:getBuilding()
    if not house then return false end
    if look:find('Survivalist',1,true) or look=='Security' then return true end
    local function room(name) return house:getRandomRoom(name)~=nil end
    local function residential() return room('bedroom') and room('livingroom') and room('kitchen') end
    if look=='Young' or look=='Student' or any(look,{'Generic','Dress'}) then return residential() end
    if any(look,{'Army','Ghillie'}) and (room('armyhanger') or room('armystorage')) then return true end
    if look:find('Police',1,true) and room('policestorage') then return true end
    if look:find('PrisonGuard',1,true) and room('prisoncells') then return true end
    if any(look,{'AmbulanceDriver','Doctor','Nurse','Pharmacist'}) and room('hospitalroom') then return true end
    if any(look,{'Fireman','Police','Ranger','AmbulanceDriver','Ghillie','PrisonGuard','Tourist'}) then return false end
    if look:find('Army',1,true) then return room('bedroom') end
    if room('prisoncells') or room('policestorage') then return false end
    if residential() or room('storageunit') then return true end
    for _,rule in ipairs(workplaces) do
        if any(look,rule[1]) then
local all=rule[3]
for _,name in ipairs(rule[2]) do
    if room(name) then
        if not rule[3] then return true end
    elseif all then all=false break end
end
if all then return true end
        end
    end
    return true
end
local function keyCell(actor)
    if not api.isPreviewZombie(actor) then return end
    local cell,sq=actor:getCell(),actor:getSquare()
    if api.scratchCell(cell) and api.scratchSquare(sq) and sq:getCell()==cell then return cell,sq end
end
local function carFits(car,actor)
    return car and api.previewCar(car) and not car:isPreviouslyMoved() and not car:getKeySpawned()
        and car:checkZombieKeyForVehicle(actor,car:getScriptName())
end
local function attachCarKey(cell,actor,inv,key)
    local vehicles=cell:getVehicles()
    if not vehicles or vehicles:isEmpty() then return end
    local car=actor:getNearVehicle()
    if not vehicles:contains(car) or not carFits(car,actor) then
        local index,it=ZombRand(vehicles:size()),vehicles:iterator()
        for i=0,index do car=it:next() end
    end
    if car and api.previewCar(car) and car:getScript() and not car:getScript():neverSpawnKey()
        and carFits(car,actor) then api.bundleZombieVehicleKey(car,cell,inv,key) end
end
function manager:spawnBuildingKeyOnZombie(actor,def)
    local cell,sq=keyCell(actor)
    if not cell then return false end
    def=def or sq:getBuildingDef()
    if not def or not api.detachedDefinition(def) or api.definitionGrid(def)~=api.terrainGrid(cell)
        or not def.getKeyId or def:getKeyId()==-1 then return false end
    local chance=self:getKeySpawnChanceD100()
    local ring,inv,key
    if ZombRand(100)>=chance then
        key=InventoryItemFactory.CreateItem('Base.Key1')
    else
        ring=InventoryItemFactory.CreateItem('Base.KeyRing')
        inv=ring and ring.getInventory and ring:getInventory()
        if not api.isScratchContainer(inv) then return false end
        key=inv:AddItem('Base.Key1')
    end
    if not key or inv and key:getContainer()~=inv then return false end
    key:setKeyId(def:getKeyId())
    local home=def:getFreeSquareInRoom()
    if api.scratchSquare(home) and home:getCell()==cell then KeyNamer.nameKey(key,home) end
    if inv and ZombRand(100)<chance then attachCarKey(cell,actor,inv,key) end
    actor:addItemToSpawnAtDeath(ring or key)
    return true
end
function manager:checkAndSpawnZombieForBuildingKey(actor,bandits)
    local cell,sq=keyCell(actor)
    if not cell or not actor:shouldZombieHaveKey(bandits==true) then return false end
    local inside=actor:getBuilding()
    local def=inside and inside:getDef()
    local outside=not def or def:getKeyId()==-1
    if outside then
        def=AmbientStreamManager.getNearestBuilding(actor:getX(),actor:getY(),cell)
        if not def or not api.detachedDefinition(def) or def:isAllExplored() then return false end
        sq=def:getFreeSquareInRoom()
    end
    if not api.scratchSquare(sq) or sq:getCell()~=cell then return false end
    local look=actor:getOutfitName()
    if not self:checkZombieKeyForBuilding(look,sq) then return false end
    local room=not outside and sq:getRoom()
    local name=room and room:getName()
    if name=='cells' or name=='prisoncells' and not look:find('Police',1,true) and look~='PrisonGuard' then return false end
    return self:spawnBuildingKeyOnZombie(actor,def)
end
function manager:trySpawnBuildingKey(actor)
    if math.min(ZombRand(100),ZombRand(100))<self:getKeySpawnChanceD100() then
        self:checkAndSpawnZombieForBuildingKey(actor)
    end
end
end
do
local denied=setmetatable({},{__mode='k'})
local spawning=false
function api.preventIndoorSpawn(cell,def)
    if api.scratchCell(cell) and api.detachedDefinition(def) then denied[def]=cell end
end
local function roomCell(def)
    if not api.detachedDefinition(def) or def:isEmptyOutside() or IsoWorld.getZombiesDisabled()
        or isClient() or getCore():isTutorial() then return end
    local grid=api.definitionGrid(def)
    local cell=api.terrainOwner(grid)
    local building=def:getBuilding()
    if not cell or not api.detachedDefinition(building) or denied[building]==cell
        or grid:getRoomDefByID(def.id)~=def or not api.bindGridScope(grid,def,building) then return end
    return cell,grid,building
end
local function watched(sq,cell)
    if not sq.isSeen then return false end
    local seen=false
    api.eachInventoryConnection(cell,function(_,player,index)
        if sq:isSeen(index) then seen=true end
    end)
    return seen
end
-- Each scripted spawn borrows the singleton choice list. Restore the caller's
-- entries even when a script raises an error during OnZombieCreate.
local function withChoices(run)
    if spawning then return end
    local choices,prior=manager.choices,ArrayList.new()
    prior:addAll(choices)
    spawning=true
    choices:clear()
    local ok,result=api.protectedCall(run,choices)
    choices:clear()
    choices:addAll(prior)
    spawning=false
    if not ok then error(result,0) end
    return result
end
local function available(sq,cell)
    return api.scratchSquare(sq) and (not cell or sq:getCell()==cell) and not sq:isWaterSquare()
        and denied[sq:getBuildingDef()]~=sq:getCell()
end
local function spawn(sq,dir)
    if not available(sq) or IsoWorld.getZombiesDisabled() or isClient() then return end
    local cell=sq:getCell()
    local actor=withChoices(function(list)
        list:add(sq)
        return manager:createRealZombieAlways(dir or IsoDirections.getRandom(),false)
    end)
    if api.isPreviewZombie(actor) and actor:getCell()==cell and actor:getSquare()==sq
        and available(sq,cell) then return actor end
end
function manager:addDeadZombiesToMap(count,def)
    local cell=roomCell(def)
    if not cell or count<=0 then return end
    withChoices(function(list)
        for i=0,def.rects:size()-1 do
local r=def.rects:get(i)
for _,sq in ipairs(api.scopedBox(def,r.x,r.y,r:getX2(),r:getY2(),def.level,def.level)) do
    if available(sq,cell) and sq:isFree(false) then list:add(sq) end
end
        end
        for i=1,math.min(count,list:size()) do
if list:isEmpty() or roomCell(def)~=cell then break end
self:createRealZombie(IsoDirections.getRandom(),true)
        end
    end)
end
function manager:pickEatingZombieSquare(x,y,u,v,z,cell)
    if cell and not api.scratchCell(cell) then return end
    local sq=(cell or getCell()):getGridSquare(math.floor(u),math.floor(v),z)
    if not canSpawnOn(self,sq) or sq:HasStairs() then return end
    local graph=cell and api.pathMapFor(cell,true) or PolygonalMap2.instance
    if graph and not graph:lineClearCollide(x,y,u,v,z,nil,false,true) then return sq end
end
local around={{-0.5,0},{0.5,0},{0,-0.5},{0,0.5}}
function manager:createEatingZombies(body,n)
    if not api.isPreviewBody(body) or IsoWorld.getZombiesDisabled() or n>4096 then return end
    local cell=body:getCell()
    for i=1,n do
        if not api.scratchSquare(body:getSquare()) or body:getSquare():getCell()~=cell
or not body:getSquare():getStaticMovingObjects():contains(body) then return end
        local x,y,z=body:getX(),body:getY(),body:getZ()
        local offset=around[i]
        local u,v=float(x+(offset and offset[1] or 0)),float(y+(offset and offset[2] or 0))
        local sq=self:pickEatingZombieSquare(x,y,u,v,math.floor(z),cell)
        local actor=sq and spawn(sq,IsoDirections.NW)
        if actor then
actor:setDressInRandomOutfit(true)
actor:setPosition(u,v,z)
actor:faceLocationF(x,y)
if body:getCell()==cell and api.scratchSquare(body:getSquare()) then actor:setEatBodyTarget(body,true) end
        end
    end
end
function api.placeRoadSurvivors(ch,zone,cell)
    if not api.scratchCell(cell) or api.terrainCell(ch)~=cell or api.definitionGrid(zone)~=api.terrainGrid(cell) then return end
    local x,y=ch.wx*8,ch.wy*8
    local left,top=math.max(x,zone.x),math.max(y,zone.y)
    local u=left+(math.min(x+8,zone.x+zone.w)-left)/2
    local v=top+(math.min(y+8,zone.y+zone.h)-top)/2
    local function square(i,j)
        local sq=ch:getGridSquare(math.modf(u+i)-x,math.modf(v+j)-y,0)
        if available(sq,cell) and sq:getChunk()==ch and not sq:getBuilding()
and not sq:isVehicleIntersecting() and sq:isGoodSquare() then return sq end
    end
    withChoices(function(list)
        for i=-3,2 do
for j=-3,2 do
    local sq=square(i,j)
    if sq then list:add(sq) end
end
        end
        if list:isEmpty() then return end
        local function create()
if api.terrainCell(ch)~=cell or list:isEmpty() then return end
local actor=manager:createRealZombieAlways(IsoDirections.getRandom(),false)
if api.isPreviewZombie(actor) and actor:getCell()==cell and available(actor:getSquare(),cell) then return actor end
        end
        for i=1,ZombRand(15,20) do
local actor=create()
if actor then actor:dressInRandomOutfit() end
        end
        list:clear()
        local center=square(0,0)
        if center then
list:add(center)
local actor=create()
if actor then actor:setAsSurvivor() end
        end
    end)
end
function manager:AddBloodToMap(count,ch)
    if not api.terrainCell(ch) or count>4096 then return end
    for i=1,count do
        local sq
        for attempt=1,100 do
sq=ch:getGridSquare(ZombRand(10),ZombRand(10),0)
if sq and sq:isFree(false) then break end
        end
        if api.scratchSquare(sq) and sq:getChunk()==ch then
local n=ZombRand(10)==0 and 10 or 5
if ZombRand(40)==0 then n=20 end
for j=1,n do
    local dx,dy=float(float(ZombRand(3000)/1000)-1.5),float(float(ZombRand(3000)/1000)-1.5)
    ch:addBloodSplat(float(sq:getX()+dx),float(sq:getY()+dy),sq:getZ(),ZombRand(12)+8)
end
        end
    end
end
do
    local function trail(self,count,x,y,z,velocity,cell)
        cell=cell or scopes[self]
        if not api.scratchCell(cell) or scopes[self] and scopes[self]~=cell or count<1 or count>4096 then return end
        local sq=cell:getGridSquare(math.floor(x),math.floor(y),math.floor(z))
        if not api.scratchSquare(sq) or api.terrainCell(sq:getChunk())~=cell then return end
        local kind=api.enumClass('zombie.iso.objects.IsoZombieGiblets$GibletType').A
        local available=4096-cell:getObjectList():size()-cell:getAddList():size()
        for i=1,math.min(count,available) do
local vx,vy=velocity()
IsoZombieGiblets.new(kind,cell,x,y,float(z+float(0.2)),vx,vy)
        end
    end
    function base:addTraitOfBlood(dir,count,x,y,z,cell)
        trail(self,count,x,y,z,function()
if dir==IsoDirections.S then return 0,ZombRandFloat(-2,0.5) end
if dir==IsoDirections.N then return 0,ZombRandFloat(-0.5,2) end
if dir==IsoDirections.E then return ZombRandFloat(-2,0.5),0 end
if dir==IsoDirections.W then return ZombRandFloat(-0.5,2),0 end
return 0,0
        end,cell)
    end
    function base:addTrailOfBlood(x,y,z,angle,count,cell)
        local vector=Vector2.new()
        trail(self,count,x,y,z,function()
local speed=ZombRandFloat(-0.5,2)
vector:setLengthAndDirection(speed<0 and float(angle+float(math.pi)) or angle,math.abs(speed))
return vector.x,vector.y
        end,cell)
    end
end
function base:addBloodSplat(sq,count)
    if not api.scratchSquare(sq) or scopes[self] and scopes[self]~=sq:getCell() or count>4096 then return end
    for i=1,count do
        local x,y=float(sq:getX()+ZombRandFloat(-0.5,0.5)),float(sq:getY()+ZombRandFloat(-0.5,0.5))
        sq:getChunk():addBloodSplat(x,y,sq:getZ(),ZombRand(8))
    end
end
local function configureActor(z,outfit,female,randomNow)
    if female~=nil then z:setFemaleEtc(ZombRand(100)<female) end
    if outfit then
        z:dressInPersistentOutfit(outfit)
        z:setDressInRandomOutfit(false)
    elseif randomNow then
        z:dressInRandomOutfit()
        z:setDressInRandomOutfit(false)
    else z:setDressInRandomOutfit(true) end
end
building.HumanCorpse={new=function(cell,x,y,z) return api.newStoryHuman(cell,x,y,z) end}
local function newStoryHuman(sq)
    if not api.scratchSquare(sq) then return end
    local actor=building.HumanCorpse.new(sq:getCell(),sq:getX(),sq:getY(),sq:getZ())
    if not actor then return end
    local descriptor=actor:getDescriptor()
    actor:setFemale(descriptor:isFemale())
    actor:setForwardIsoDirection(IsoDirections.getRandom())
    local outfit=actor:getRandomDefaultOutfit()
    if outfit then actor:dressInNamedOutfit(outfit.name) end
    actor:initSpritePartsEmpty()
    actor:Dressup(descriptor)
    return actor
end
local function localSquare(cell,x,y,z)
    if api.scratchCell(cell) then
        return cell:getGridSquare(math.floor(x),math.floor(y),math.floor(z))
    end
end
function base.createRandomZombie(first,...)
    local owner
    if scopes[first]~=nil then owner=first first=select(1,...) end
    local y,z,cell
    if owner then y,z,cell=select(2,...) else y,z,cell=... end
    local scope=scopes[owner] or cell
    local sq
    if type(first)=='number' then sq=localSquare(scope,first,y,z)
    elseif api.detachedDefinition(first) then sq=base.getRandomSpawnSquare(first) end
    if sq and (not scope or sq:getCell()==scope) then return newStoryHuman(sq) end
end
function base.createRandomZombieForCorpse(room)
    if not api.detachedDefinition(room) then return end
    local sq=base.getRandomSquareForCorpse(room)
    local actor=sq and newStoryHuman(sq)
    if actor then base.alignCorpseToSquare(actor,sq) end
    return actor
end
function base.createBodyFromZombie(actor)
    if IsoWorld.getZombiesDisabled() or not api.canMakeStoryBody(actor) then return end
    for i=1,6 do actor:splatBlood(ZombRand(1,4),float(0.3)) end
    if api.canMakeStoryBody(actor) then return IsoDeadBody.new(actor,true) end
end
local function createAt(sq,x,y,angle,align,blood,crawler,outfit,female)
    if not api.scratchSquare(sq) or type(angle)~='number' or angle~=angle or math.abs(angle)==math.huge
        or type(blood)~='number' or blood>4096 then return end
    local actor=spawn(sq,IsoDirections.fromAngle(angle))
    if not actor then return end
    configureActor(actor,outfit,female,true)
    if ZombRand(100)<(crawler or 0) then
        actor:setFakeDead(true)
        actor:setCrawler(true)
        actor:setCanWalk(false)
        actor:setCrawlerType(1)
    else
        actor:setFakeDead(false)
        actor:setHealth(0)
    end
    local visual=actor:getHumanVisual()
    visual.zombieRotStage=visual:pickRandomZombieRotStage()
    for i=1,blood do actor:addBlood(nil,false,true,true) end
    actor:DoCorpseInventory()
    actor:setX(x)
    actor:setY(y)
    actor:getForwardDirection():setLengthAndDirection(angle,1)
    if align or actor:isSkeleton() then base.alignCorpseToSquare(actor,sq) end
    if not api.canMakeStoryBody(actor) then return end
    local body=IsoDeadBody.new(actor,true)
    if not body:isFakeDead() and not body:isSkeleton() and ZombRand(20)==0 then
        body:setFakeDead(true)
        if ZombRand(5)==0 then body:setCrawling(true) end
    end
    if isServer() then GameServer.sendCorpse(body) end
    return body
end
local function randomBody(scope,first,b,c,d,e,f,g,h,cell)
    if IsoWorld.getZombiesDisabled() or not first then return end
    local sq,dir,align,blood,crawler,outfit,female
    if type(first)=='number' then
        if type(e)=='boolean' then
sq=localSquare(scope or cell,first,b,c)
return createAt(sq,float(first),float(b),float(d),e,f,g,h)
        end
        if api.scratchCell(f) then g,f=f,nil end
        sq=localSquare(scope or g,first,b,c)
        dir,blood,crawler=d,e,f
    elseif api.detachedDefinition(first) then
        sq=base.getRandomSquareForCorpse(first)
        blood,crawler=b,0
    elseif type(c)=='boolean' then sq,dir,align,blood,crawler,outfit,female=first,b,c,d,e,f,g
    else sq,dir,blood,crawler,outfit=first,b,c,d,e end
    if not api.scratchSquare(sq) or scope and scope~=sq:getCell() then return end
    if align==nil then align=not dir end
    if type(c)~='boolean' then dir=dir or IsoDirections.getRandom() end
    local x=float(sq:getX()+ZombRandFloat(0.05,0.95))
    local y=float(sq:getY()+ZombRandFloat(0.05,0.95))
    dir=dir or IsoDirections.getRandom()
    return createAt(sq,x,y,dir:ToVector():getDirection(),align,blood,crawler,outfit,female)
end
function base.createRandomDeadBody(first,...)
    if scopes[first]~=nil then return randomBody(scopes[first],...) end
    return randomBody(nil,first,...)
end
local function populateSquare(self,count,outfit,female,sq,indoors)
    local result=ArrayList.new()
    if indoors and (IsoWorld.getZombiesDisabled() or getCore():isTutorial()) then return end
    if IsoWorld.getZombiesDisabled() or not available(sq,scopes[self]) or count>4096 then return result end
    for i=1,count do
        local actor=spawn(sq)
        if actor then
if indoors and (outfit=='Kate' or outfit=='Bob' or outfit=='Raider') then actor.doDirtBloodEtc=false end
configureActor(actor,outfit,female,not indoors)
result:add(actor)
        end
    end
    return result
end
function base:addZombiesOnSquare(n,outfit,female,sq) return populateSquare(self,n,outfit,female,sq,false) end
function building:addZombiesOnSquare(n,outfit,female,sq) return populateSquare(self,n,outfit,female,sq,true) end
function building:addZombies(def,n,outfit,female,room)
    local result=ArrayList.new()
    if not api.detachedDefinition(def) or n<0 or n>4096 then return result end
    local random=not room
    room=room or self:getRandomRoom(def,6)
    local cell=room and roomCell(room)
    if not cell or room:getBuilding()~=def or scopes[self] and scopes[self]~=cell then return result end
    if n==0 then
        local density=getSandboxOptions():getOptionByName('Zombies'):getValue()
        local limit=math.min(8,math.floor(room:getArea()/2)+(({[1]=4,[2]=3,[3]=2,[5]=-4})[density] or 0))
        if limit<2 then limit=3 end
        n=limit==2 and 2 or ZombRand(2,limit)
    end
    for i=1,n do
        if not room or roomCell(room)~=cell or room:getBuilding()~=def then break end
        local sq=base.getRandomSpawnSquare(room)
        if not available(sq,cell) then break end
        local actor=spawn(sq)
        if actor then
configureActor(actor,outfit,female,false)
result:add(actor)
if random then room=self:getRandomRoom(def,6) end
        end
    end
    return result
end
function base:createCorpse(target,option)
    if not target then return end
    local sq=target
    if api.detachedDefinition(target) and target.getRandomSquare then
        sq=target:getRandomSquare(base.is2x1or1x2AreaClear)
    end
    if not api.scratchSquare(sq) or scopes[self] and scopes[self]~=sq:getCell() then return end
    if option==nil then option=false end
    if type(option)=='boolean' or api.isPreviewZombie(option) then return sq:createCorpse(option) end
end
function base:createSkeletonCorpse(target) return self:createCorpse(target,true) end
local function collectSquares(def,cell,ch,preferUnseen)
    local rows,preferred=ArrayList.new(),ArrayList.new()
    for i=0,def.rects:size()-1 do
        local r=def.rects:get(i)
        for _,sq in ipairs(api.scopedBox(def,r.x,r.y,r:getX2(),r:getY2(),def.level,def.level)) do
if api.scratchSquare(sq) and sq:getCell()==cell and (not ch or sq:getChunk()==ch)
    and canSpawnOn(manager,sq) then
    rows:add(sq)
    if preferUnseen and not watched(sq,cell) then preferred:add(sq) end
end
        end
    end
    local available=rows:size()
    if not preferred:isEmpty() then rows:addAll(preferred) rows:addAll(preferred) end
    return rows,available
end
local function generate(amount,def,allowDead,ch,indoor,result)
    local cell,grid,building=roomCell(def)
    if not cell or amount<=0 or spawning or ch and api.terrainCell(ch)~=cell then return end
    local rows,available=collectSquares(def,cell,ch,not ch and not indoor)
    if available==0 then return end
    local choices=manager.choices
    local old=ArrayList.new()
    old:addAll(choices)
    spawning=true
    local ok,err=api.protectedCall(function()
        for i=1,math.min(amount,available) do
if rows:isEmpty() or not api.scratchCell(cell) or denied[building]==cell then break end
building:setAlarmed(false)
choices:clear()
choices:addAll(rows)
local z=manager:createRealZombie(IsoDirections.getRandom(),allowDead and ZombRand(4)==0 or false)
local sq=z and z:getSquare()
if api.isPreviewZombie(z) and api.scratchSquare(sq) and sq:getCell()==cell and rows:contains(sq) then
    if indoor then z.indoorZombie=true end
    z:setX(float(math.floor(z:getX())+float(ZombRand(2,8)/10)))
    z:setY(float(math.floor(z:getY())+float(ZombRand(2,8)/10)))
    for n=1,(ch and 1 or 3) do if rows:contains(sq) then rows:remove(sq) end end
    result:add(z)
end
        end
    end)
    choices:clear()
    choices:addAll(old)
    spawning=false
    if not ok then error(err,0) end
end
function manager:addZombiesToMap(n,def,allowDead)
    local result=ArrayList.new()
    generate(n,def,allowDead~=false,nil,false,result)
    return result
end
function manager:addIndoorZombies(n,def,allowDead)
    generate(n,def,allowDead,nil,true,ArrayList.new())
end
local chances={[1]=3,[2]=4,[3]=6,[5]=15}
local largeBonus={[1]=10,[2]=7,[3]=5,[5]=-10}
local smallBonus={[1]=3,[2]=2,[3]=1,[5]=-2}
function manager:getZombieCountForRoom(room)
    if not api.isDetachedRoom(room) then return 0 end
    local def=room:getRoomDef()
    local cell,grid,building=roomCell(def)
    if not cell then return 0 end
    local rate=getSandboxOptions():getOptionByName('Zombies'):getValue()
    local chance=chances[rate] or 7
    local meta=grid:getChunkData(math.modf(def.x/8),(math.modf(def.y/8)))
    local density=meta and meta:getLootZombieIntensity() or 0
    if density>4 then chance=math.modf(chance-(density/2-2)) end
    local area=def:getArea()
    chance=math.max(2,chance-(area>100 and 2 or 0))
    local n=room:getBuilding() and room:getBuilding():getRoomsNumber() or building:getRoomsNumber()
    if n>100 and area>=20 then
        local amount=math.min(20,n-95)+(largeBonus[rate] or 0)
        if area<30 then amount=amount-6 end
        if area<50 then amount=amount-10 end
        if area<70 then amount=amount-13 end
        return ZombRand(amount,amount+10)
    end
    if ZombRand(chance)~=0 then return 0 end
    local amount=math.modf(density/2-1)+(smallBonus[rate] or 0)
    if area<30 then amount=amount-4 end
    if area>85 then amount=amount+2 end
    if n<7 then amount=amount-2 end
    amount=math.max(0,math.min(7,amount))
    return ZombRand(amount,amount+2)
end
local function countFor(room,def)
    if def.spawnCount==-1 then def.spawnCount=manager:getZombieCountForRoom(room) end
    return def.spawnCount
end
function manager:addIndoorZombiesToChunk(ch,room,n,output)
    if not api.isDetachedRoom(room) or not api.terrainCell(ch) then return end
    local def=room:getRoomDef()
    if roomCell(def)~=api.terrainCell(ch) then return end
    n=n or countFor(room,def)
    if n>0 then
        local amount=math.ceil(float(n*def:getAreaOverlapping(ch)))
        generate(amount,def,false,ch,false,output or ArrayList.new())
    end
end
local function markSpotted(def,ch)
    if api.terrainCell(ch) then ch:addSpawnedRoom(def.id) end
end
function manager:roomSpotted(room)
    if not api.isDetachedRoom(room) then return end
    local def=room:getRoomDef()
    local cell,grid,building=roomCell(def)
    if not cell then return end
    def:forEachChunk(markSpotted)
    local count=countFor(room,def)
    if count<=0 then return end
    if building:isFullyStreamedIn() then self:addZombiesToMap(count,def,false)
    else
        local result=ArrayList.new()
        def:forEachChunk(function(_,ch) self:addIndoorZombiesToChunk(ch,room,count,result) end)
    end
end
function api.spawnChunkRooms(ch,buildings)
    local cell=api.terrainCell(ch)
    if not cell then return end
    local grid=api.terrainGrid(cell)
    local rooms=ArrayList.new()
    grid:getRoomsIntersecting(ch.wx*8,ch.wy*8,8,8,rooms)
    for i=0,(buildings and buildings:size() or 0)-1 do
        local b=buildings:get(i)
        if api.isDetachedBuilding(b) and api.definitionGrid(b:getDef())==grid then
for j=0,b.rooms:size()-1 do
    local room=b.rooms:get(j)
    local def=api.isDetachedRoom(room) and room:getRoomDef()
    if api.detachedDefinition(def) and api.definitionGrid(def)==grid and not rooms:contains(def)
        and def:intersects(ch.wx*8,ch.wy*8,8,8) then rooms:add(def) end
end
        end
    end
    for i=0,rooms:size()-1 do
        local def=rooms:get(i)
        if api.detachedDefinition(def) and def.doneSpawn and not ch:isSpawnedRoom(def.id)
and manager:shouldSpawnZombiesOnLevel(def.level,cell) then
local room=grid:getRoomByID(def.id)
if room and roomCell(def)==cell then
    ch:addSpawnedRoom(def.id)
    manager:addIndoorZombiesToChunk(ch,room)
end
        end
    end
end
local odds={shed=4,garage=7,garagestorage=4,storageunit=7,farmstorage=4}
local changes={[2]=20,[3]=3,[4]=2,[6]=-2,[7]=-3}
function api.populateSpottedRoom(cell,room,def)
    if not api.scratchCell(cell) or not api.isDetachedRoom(room) or not api.detachedDefinition(def)
        or room:getRoomDef()~=def or api.terrainOwner(api.definitionGrid(def))~=cell then return end
    manager:roomSpotted(room)
    local chance=odds[def.name]
    if not chance or isClient() then return end
    local rate=getSandboxOptions():getOptionByName('GeneratorSpawning'):getValue()
    if rate==1 then return end
    chance=chance+(changes[rate] or 0)
    if room:isRural() and ZombRand(chance)==0 then room:spawnRandomWorkstation() end
    if ZombRand(chance)==0 then
        local sq=room:getRandomDoorFreeSquare()
        if api.scratchSquare(sq) and sq:getCell()==cell then sq:spawnRandomGenerator() end
    end
end
end
local function spawnable(sq)
    return sq~=nil and not sq:HasStairs() and canSpawnOn(manager,sq)
end
local function clear(sq)
    return spawnable(sq) and not sq:HasTree() and not sq:has(IsoFlagType.bed) and not sq:has(IsoFlagType.waterPiped)
end
local function neighbor(sq,dir)
    local adj=sq:getAdjacentSquare(dir)
    return clear(adj) and not sq:isSomethingTo(adj) and sq:getRoomID()==adj:getRoomID()
end
base.is1x1AreaClear=clear
function base.is1x2AreaClear(sq) return clear(sq) and neighbor(sq,IsoDirections.N) end
function base.is2x1AreaClear(sq) return clear(sq) and neighbor(sq,IsoDirections.W) end
function base.is2x1or1x2AreaClear(sq)
    return clear(sq) and (neighbor(sq,IsoDirections.W) or neighbor(sq,IsoDirections.N))
end
function base.is2x2AreaClear(sq)
    return base.is1x2AreaClear(sq) and neighbor(sq,IsoDirections.W) and neighbor(sq,IsoDirections.NW)
end
function base.alignCorpseToSquare(actor,sq)
    local x,y=sq:getX(),sq:getY()
    local dir=IsoDirections.getRandom()
    local vertical,horizontal=base.is1x2AreaClear(sq),base.is2x1AreaClear(sq)
    if vertical and horizontal then
        vertical=ZombRand(2)==0
        horizontal=not vertical
    end
    if base.is2x2AreaClear(sq) then
        actor:setX(x) actor:setY(y)
    elseif vertical then
        actor:setX(x+0.5) actor:setY(y)
        dir=ZombRand(2)==0 and IsoDirections.N or IsoDirections.S
    elseif horizontal then
        actor:setX(x) actor:setY(y+0.5)
        dir=ZombRand(2)==0 and IsoDirections.W or IsoDirections.E
    elseif base.is1x2AreaClear(sq:getAdjacentSquare(IsoDirections.S)) then
        actor:setX(x+0.5) actor:setY(float(y+float(0.99)))
        dir=ZombRand(2)==0 and IsoDirections.N or IsoDirections.S
    elseif base.is2x1AreaClear(sq:getAdjacentSquare(IsoDirections.E)) then
        actor:setX(float(x+float(0.99))) actor:setY(y+0.5)
        dir=ZombRand(2)==0 and IsoDirections.W or IsoDirections.E
    end
    actor:setForwardIsoDirection(dir)
    actor:setLastX(actor:setNextX(actor:getX()))
    actor:setLastY(actor:setNextY(actor:getY()))
end
function base.getRandomSpawnSquare(room)
    if room then return room:getRandomSquare(spawnable) end
end
function base.getRandomSquareForCorpse(room)
    local large=room:getRandomSquare(base.is2x2AreaClear)
    local narrow=room:getRandomSquare(base.is2x1or1x2AreaClear)
    if not large or (narrow and ZombRand(4)==0) then return narrow end
    return large
end

building.maximumRoomCount=500
function building.new(cell)
    local o=story(building,cell)
    o.alwaysDo,o.chance=false,0
    return o
end
function building:isValid(def,force)
    self.debugLine=''
    if StashSystem.isStashBuilding(def) then self.debugLine='Stash buildings are invalid' return false end
    if not force then
        if def:isAllExplored() then return false end
        local players=getOnlinePlayers()
        for i=0,players:size()-1 do
local player=players:get(i)
local sq=player:getSquare()
if sq and sq:getBuildingDef()==def then return false end
        end
    end
    if not def:containsRoom('bedroom') then self.debugLine=self.debugLine..'no bedroom ' end
    if not def:containsRoom('bathroom') then self.debugLine=self.debugLine..'no bathroom ' end
    if not (def:containsRoom('kitchen') or def:containsRoom('livingroom')) then
        self.debugLine=self.debugLine..'no living room or kitchen '
    end
    return self.debugLine==''
end
function building:getMinimumRooms() return self.minimumRooms end
function building:setMinimumRooms(n) self.minimumRooms=n end
function building:isAlwaysDo() return self.alwaysDo end
function building:setAlwaysDo(v) self.alwaysDo=v end
function building:getChance(sq)
    if self.name=='Rat Infested House' then
        local factor=math.modf(getSandboxOptions():getCurrentRatIndex()/10)
        return factor<0 and 1 or factor
    end
    if self.name=='Trashed Building' then return getSandboxOptions():getCurrentLootedChance(sq) end
    return self.chance
end

for _,kind in ipairs({building,vehicle}) do
    kind.getMinimumDays=function(self) return self.minimumDays end
    kind.setMinimumDays=function(self,n) self.minimumDays=n end
    kind.setChance=function(self,n) self.chance=n end
end
vehicle.baseChance=25
function vehicle.new(cell)
    local o=story(vehicle,cell)
    o.chance,o.horizontalZone,o.zoneWidth=0,false,0
    o.minX,o.maxX,o.minY,o.maxY,o.minZoneWidth,o.minZoneHeight=0,0,0,0,0,0
    o.needsPavement,o.needsDirt,o.needsRegion,o.needsFarmland,o.needsRuralVegetation,o.notTown=false,false,false,false,false,false
    return o
end
function vehicle:getChance() return self.chance end
function vehicle:getMinZoneWidth() return self.minZoneWidth>0 and self.minZoneWidth or 10 end
function vehicle:getMinZoneHeight() return self.minZoneHeight>0 and self.minZoneHeight or 5 end
function zone.new(cell)
    local o=story(zone,cell)
    o.alwaysDo,o.chance,o.minZoneWidth,o.minZoneHeight,o.zoneType=false,0,0,0,ArrayList.new()
    return o
end
function zone:getMinimumWidth() return self.minZoneWidth end
function zone:getMinimumHeight() return self.minZoneHeight end
function zone:isValid(...)
    if select('#',...)==0 then return true end
    local z=...
    for x=z.x,z.x+z.w-1 do
        for y=z.y,z.y+z.h-1 do
local sq=api.scopedSquare(z,x,y,z.z)
if sq and sq:isWaterSquare() then return false end
        end
    end
    return self.zoneType:contains(z.name) and z.w>=self.minZoneWidth and z.h>=self.minZoneHeight
end

local world=getWorld()
local basic=building.new()
basic.name='RBBasic'
basic.getUniqueRDSSpawned=RBBasic.getUniqueRDSSpawned
local common=base.new()
local zones,houses,vehicles=ArrayList.new(),ArrayList.new(),ArrayList.new()
local function lookup(entries,name)
    if not name then return end
    local key=name:lower()
    for i=0,entries:size()-1 do
        local candidate=entries:get(i)
        local label=candidate:getName()
        if label and label:lower()==key then return candidate end
    end
end
function world:getRandomizedWorldBase() return common end
function world:getRBBasic() return basic end
function world:getRandomizedZoneList() return zones end
function world:getRandomizedBuildingList() return houses end
function world:getRandomizedVehicleStoryList() return vehicles end
function world:getRandomizedZoneStoryByName(name) return lookup(zones,name) end
function world:getRandomizedVehicleStoryByName(name) return lookup(vehicles,name) end

local function firstOfType(sq,kind)
    local objects=sq:getObjects()
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        if instanceof(obj,kind) then return obj end
    end
end
function building:getWindow(sq) return firstOfType(sq,'IsoWindow') end
function building:getDoor(sq) return firstOfType(sq,'IsoDoor') end
function building:isTableFor3DItems(obj,sq)
    if not sq:hasAdjacentCanStandSquare() or obj:getSurfaceOffsetNoTable()<=0 or obj:getContainer()
        or sq:hasWater() or obj:hasFluid() then return false end
    local props=obj:getProperties()
    return props~=nil and props:get('BedType')==nil
end
function building.getBuildingObjectsSimple(def) return def:getObjects() end

local function half(n) return (math.modf(n/2)) end
local function bounds(o,x,y,pad)
    local w,h=half(o.minZoneWidth)+pad,half(o.minZoneHeight)+pad
    return x-w,y-h,x+w,y+h
end
local function available(o,z,countMoving,extra,avoid,whole)
    local x1,y1,x2,y2=bounds(o,z.pickedXForZoneStory,z.pickedYForZoneStory,0)
    if whole then x1,y1,x2,y2=z.x,z.y,z.x+z.w,z.y+z.h end
    for i=1,1000 do
        local sq=api.scopedSquare(z,ZombRand(x1,x2),ZombRand(y1,y2),z.z)
        if sq and sq:isFree(countMoving) and sq~=avoid and (not extra or sq:getObjects():size()<2)
and (whole or not sq:isVehicleIntersecting()) then return sq end
    end
end
function zone:getRandomFreeSquare(o,z,avoid) return available(o,z,false,false,avoid,false) end
function zone:getRandomExtraFreeSquare(o,z) return available(o,z,false,true,nil,false) end
function zone.getRandomFreeUnoccupiedSquare(o,z) return available(o,z,true,false,nil,false) end
function zone.getRandomExtraFreeUnoccupiedSquare(o,z) return available(o,z,true,true,nil,false) end
function zone:getRandomFreeSquareFullZone(o,z) return available(o,z,false,false,nil,true) end
function vehicle.getRandomFreeUnoccupiedSquare(o,z,origin)
    local cell=origin and origin:getCell()
    if not cell then return end
    local x1,y1,x2,y2=bounds(o,origin:getX(),origin:getY(),0)
    for i=1,1000 do
        local x,y=ZombRand(x1,x2),ZombRand(y1,y2)
        local sq,free=nil,true
        for dx=-1,0 do
for dy=-1,0 do
    sq=cell:getGridSquare(x+dx,y+dy,z.z)
    if not sq or not sq:isFree(true) or sq:isVehicleIntersecting() then free=false end
end
        end
        if free then return sq end
    end
end
function vehicle:getCenterOfChunk(z,chunk)
    local x,y=chunk.wx*8,chunk.wy*8
    local cx,cy=half(2*z.x+z.w),half(2*z.y+z.h)
    if self.horizontalZone then cx=half(math.max(z.x,x)+math.min(z.x+z.w,x+8))
    else cy=half(math.max(z.y,y)+math.min(z.y+z.h,y+8)) end
    local cell=api.terrainCell(chunk) or scopes[self] or getCell()
    return cell:getGridSquare(cx,cy,z.z)
end
local function loaded(wx,wy,cell)
    local chunk=(cell or getCell()):getChunk(wx,wy)
    return chunk~=nil and chunk.loaded==true
end
function vehicle:isChunkLoaded(wx,wy) return loaded(wx,wy,scopes[self]) end
local function streamed(x1,y1,x2,y2,owner,cell)
    for wy=math.modf(y1/8),math.modf(y2/8) do
        for wx=math.modf(x1/8),math.modf(x2/8) do
if cell then
    if not loaded(wx,wy,cell) then return false end
elseif owner then
    if not owner:isChunkLoaded(wx,wy) then return false end
elseif not loaded(wx,wy) then return false end
        end
    end
    return true
end
function vehicle:isFullyStreamedIn(x1,y1,x2,y2)
    return streamed(x1,y1,x2-1,y2-1,self)
end
local function ready(z)
    local grid=api.definitionGrid(z)
    if not grid then return false end
    local x1,y1,x2,y2=bounds(z.pickedRzStory,z.pickedXForZoneStory,z.pickedYForZoneStory,2)
    for wy=math.modf(y1/8),math.modf(y2/8) do
        for wx=math.modf(x1/8),math.modf(x2/8) do
local ch=api.gridChunk(grid,wx,wy)
if not ch or not ch.loaded then return false end
        end
    end
    return true
end

local function weighted(kind)
    local entries,weights={},{}
    kind.totalChance=0
    local function add(o,n)
        if weights[o]==nil then entries[#entries+1]=o end
        weights[o]=n
        kind.totalChance=kind.totalChance+n
    end
    local function reset()
        entries,weights,kind.totalChance={},{},0
    end
    local function draw()
        if kind.totalChance<=0 then return end
        local roll=ZombRand(kind.totalChance)
        for _,o in ipairs(entries) do
roll=roll-weights[o]
if roll<0 then return o end
        end
    end
    return add,reset,draw
end
local putHouse,_,drawHouse=weighted(building)
function building.initAllRBMapChance()
    for i=0,houses:size()-1 do
        local o=houses:get(i)
        putHouse(o,o:getChance())
    end
end
building.getRandomStory=drawHouse
local putZone,resetZones,drawZone=weighted(zone)
function zone.initAllRZSMapChance(z)
    resetZones()
    for i=0,zones:size()-1 do
        local o=zones:get(i)
        if o:isValid(z,false) and o:isTimeValid(false) then putZone(o,o.chance) end
    end
end
zone.getRandomStory=drawZone
local zoneChance={0,2,6,12,20,40,100}
local function schedule(z)
    z.hourLastSeen=z.hourLastSeen+1
    local probability=zoneChance[getSandboxOptions():getOptionByName('ZoneStoryChance'):getValue()] or 6
    if probability==0 then return false end
    local selected
    for i=0,zones:size()-1 do
        local o=zones:get(i)
        if o.alwaysDo and o:isValid(z,false) and o:isTimeValid(false) then selected=o end
    end
    if not selected then
        if ZombRand(100)>=probability then return false end
        zone.initAllRZSMapChance(z)
        selected=drawZone()
        if not selected then return false end
    end
    z.pickedXForZoneStory=ZombRand(z.x,z.x+z.w-half(selected.minZoneWidth)+1)
    z.pickedYForZoneStory=ZombRand(z.y,z.y+z.h-half(selected.minZoneHeight)+1)
    z.pickedRzStory=selected
    return true
end
function zone.isValidForStory(z,force)
    if z.pickedXForZoneStory>0 and z.pickedYForZoneStory>0 and z.pickedRzStory and ready(z) then
        local pending=z.pickedRzStory
        if pending.randomizeZoneStory then
pending:randomizeZoneStory(z)
z.pickedRzStory,z.pickedXForZoneStory,z.pickedYForZoneStory=nil,0,0
        end
    end
    if (not force and (z.hourLastSeen~=0 or z.haveConstruction)) or z.type~=zone.zoneStory then return false end
    schedule(z)
    return true
end

local pi=float(math.pi)
local angle=Vector2.getDirection
local function clamp(n,a,b) return math.max(a,math.min(n,b)) end
function vehicle:getRectangleSpawnPoint(z,chunk,out)
    if not z:isRectangle() then return false end
    local w,h=self:getMinZoneWidth(),self:getMinZoneHeight()
    if z.w>30 and z.h<15 then
        self.horizontalZone,self.zoneWidth=true,z.h
    elseif z.h>30 and z.w<15 then
        self.horizontalZone,self.zoneWidth=false,z.w
    else self.debugLine='Zone too small or too large' return false end
    local horizontal=self.horizontalZone
    local neededX,neededY=horizontal and h or w,horizontal and w or h
    if z.w<neededX or z.h<neededY then
        self.debugLine=string.format('%s street is too small, WxH = %dx%d, required = %dx%d',
horizontal and 'Horizontal' or 'Vertical',z.w,z.h,neededX,neededY)
        return false
    end
    if out then
        if horizontal then
out[1]=float(clamp(chunk.wx*8+4,z.x+h/2,z.x+z.w-h/2))
out[2],out[3]=float(z.y+z.h/2),angle(z.w,0)
        else
out[1]=float(z.x+z.w/2)
out[2],out[3]=float(clamp(chunk.wy*8+4,z.y+h/2,z.y+z.h-h/2)),angle(0,-z.h)
        end
    end
    return true
end
function vehicle:getPolylineSpawnPoint(z,chunk,out)
    if not z:isPolyline() or z.polylineWidth<=0 then return false end
    local w,h=self:getMinZoneWidth(),self:getMinZoneHeight()
    if z.polylineWidth<w then
        self.debugLine=string.format('Polyline zone is too narrow, width=%d required=%d',z.polylineWidth,w)
        return false
    end
    local cx,cy,bounds=chunk.wx*8,chunk.wy*8,{}
    local segment=z:getClippedSegmentOfPolyline(cx,cy,cx+8,cy+8,bounds)
    if segment<0 then return false end
    local pos=2*segment
    local offset=(z.polylineWidth%2)/2
    local x,y=float(z.points:get(pos)+offset),float(z.points:get(pos+1)+offset)
    local dx,dy=float(float(z.points:get(pos+2)+offset)-x),float(float(z.points:get(pos+3)+offset)-y)
    local length=float(math.sqrt(float(float(dx*dx)+float(dy*dy))))
    if length<h then
        self.debugLine=string.format('Polyline segment too short, length: %.2f required: %d',length,h)
        return false
    end
    self.zoneWidth=z.polylineWidth
    if out then
        local margin=float(h/2/length)
        local lo=math.max(float(float(bounds[1])-margin),margin)
        local hi=math.min(float(float(bounds[2])+margin),float(1-margin))
        local t=ZombRandFloat(0,1)
        local function slide(v,d)
local a,b=float(v+float(d*lo)),float(v+float(d*hi))
return float(a+float(float(b-a)*t))
        end
        out[1],out[2],out[3]=slide(x,dx),slide(y,dy),angle(dx,dy)
    end
    return true
end
function vehicle:getSpawnPoint(z,chunk,out)
    if z:isRectangle() or (z:isPolyline() and z.polylineWidth>0) then
        return self:getRectangleSpawnPoint(z,chunk,out) or self:getPolylineSpawnPoint(z,chunk,out)
    end
    self.debugLine=self.debugLine.."Zone isn't a rectangle or a polyline"
    return false
end
local function roadAt(center,z)
    for dx=-5,4 do for dy=-5,4 do
        local sq=base.getSq(center:getX()+dx,center:getY()+dy,center:getZ())
        local floor=sq and sq:getZone()==z and sq:getFloor()
        if floor then
local props=floor:getProperties()
local surface=props and props:get('FootstepMaterial')
if surface=='Gravel' or surface=='Sand' or (floor:getSpriteName() or ''):find('street',1,true) then return true end
        end
    end end
    return false
end
local function paved(center)
    local floor=center:getFloor()
    local name=floor and floor:getSpriteName() or ''
    if not name:find('^blends_street') then return false end
    local shape=name:match('^blends_street_01_(%d%d)')
    return not ({['16']=true,['21']=true,['48']=true,['53']=true,['54']=true,['55']=true})[shape]
end
local function nearby(center,kinds,ranch)
    if not center then return false end
    for dx=-15,14 do for dy=-15,14 do
        local sq=center:getCell():getGridSquare(center:getX()+dx*10,center:getY()+dy*10,0)
        local kind=sq and sq:getZoneType()
        if kind and (kinds[kind] or ranch and ItemPickerJava.squareHasZone(sq,'Ranch')) then return true end
    end end
    return false
end
function vehicle:isValid(z,c,force)
    self.horizontalZone,self.zoneWidth,self.debugLine=false,0,''
    local function reject(reason) self.debugLine=reason return false end
    if not force and (z.hourLastSeen~=0 or z.haveConstruction) then return false end
    if z.type~='Nav' then return reject("Not a 'Nav' zone.") end
    self.minX,self.minY=math.max(z.x,c.wx*8),math.max(z.y,c.wy*8)
    self.maxX,self.maxY=math.min(z.x+z.w,c.wx*8+8),math.min(z.y+z.h,c.wy*8+8)
    if not self:getSpawnPoint(z,c,nil) then return false end
    local center=self:getCenterOfChunk(z,c)
    if center and not roadAt(center,z) then return reject('Requires a paved, gravel or sand road') end
    if not center and (self.needsPavement or self.needsDirt or self.needsRegion) then return false end
    if self.needsPavement and not paved(center) then return reject('Requires pavement') end
    if self.needsDirt and paved(center) then return reject('Requires dirt') end
    if self.needsRegion and ItemPickerJava.getSquareRegion(center)=='General' then return reject('Requires a municipal region') end
    if self.needsFarmland and not nearby(center,{Farm=true,FarmLand=true,Ranch=true},true) then
        return reject('Requires nearby farmland')
    end
    if self.needsRuralVegetation and not nearby(center,{Farm=true,FarmLand=true,Forest=true,DeepForest=true}) then
        return reject('Requires nearby rural vegetation')
    end
    if self.notTown and nearby(center,{TownZone=true,TrailerPark=true}) then return reject('Requires rural location') end
    return true
end

local putVehicle,resetVehicles,drawVehicle=weighted(vehicle)
function vehicle.initAllRVSMapChance(z,chunk)
    resetVehicles()
    for i=0,vehicles:size()-1 do
        local o=vehicles:get(i)
        if o:isValid(z,chunk,false) and o:isTimeValid(false) then putVehicle(o,o:getChance()) end
    end
end
vehicle.getRandomStory=drawVehicle
local spawnData={}
VehicleStorySpawnData=spawnData
function spawnData.new(o,z,x,y,d,x1,y1,x2,y2)
    return setmetatable({story=o,zone=z,spawnX=float(x),spawnY=float(y),direction=float(d),
        x1=x1,y1=y1,x2=x2,y2=y2},{__index=spawnData})
end
function spawnData:isValid(z,c)
    local cell=api.terrainCell(c)
    if z~=self.zone or cell and scopes[self.story] and scopes[self.story]~=cell
        or not streamed(self.x1,self.y1,self.x2-1,self.y2-1,self.story,cell) then return false end
    c:setRandomVehicleStoryToSpawnLater(nil)
    return not z:hasWaterSquare() and self.story:isValid(z,c,false)
end
local vehicleChance={-1,2000,1000,600,350,100,0}
function vehicle.doRandomStory(z,c,force)
    if c.vehicles:size()>0 or c:hasWaterSquare() then return false end
    local limit=vehicleChance[getSandboxOptions():getOptionByName('VehicleStoryChance'):getValue()] or 1000
    if limit<0 or limit>0 and ZombRand(limit)>vehicle.baseChance or z:hasWaterSquare() then return false end
    vehicle.initAllRVSMapChance(z,c)
    local selected=drawVehicle()
    if not selected then return false end
    c:setRandomVehicleStoryToSpawnLater(selected:initSpawnDataForChunk(z,c))
    return true
end

local spawner,element={},{}
VehicleStorySpawner=spawner
spawner.Element=element
local singleton,pool=nil,{}
local forward,right=Vector2.new(),Vector2.new()
local scratchBounds={0,0,0,0}
function element.new()
    return setmetatable({position=Vector2.new(),direction=0,width=0,height=0,z=0},{__index=element})
end
function element:init(id,x,y,orientation,width,height)
    self.id,self.direction,self.width,self.height=id,float(orientation),float(width),float(height)
    self.position:set(x,y)
    self.z,self.square=0,nil
    return self
end
function spawner.new()
    return setmetatable({elements=ArrayList.new(),storyParams=HashMap.new()},{__index=spawner})
end
function spawner.getInstance()
    if not singleton then singleton=spawner.new() end
    return singleton
end
function spawner:clear()
    for i=0,self.elements:size()-1 do pool[#pool+1]=self.elements:get(i) end
    self.elements:clear()
    self.storyParams:clear()
end
function spawner:addElement(id,x,y,d,w,h)
    local e=table.remove(pool) or element.new()
    self.elements:add(e:init(id,x,y,d,w,h))
    return e
end
function spawner:setParameter(key,value)
    if type(value)=='number' and value%1~=0 then value=float(value) end
    self.storyParams:put(key,value)
end
function spawner:getParameter(key,kind)
    local v=self.storyParams:get(key)
    if kind==nil then return v end
    if kind=='Boolean' then if type(v)=='boolean' then return v end
    elseif kind=='Integer' then
        if type(v)=='number' and v%1==0 and v>=-2147483648 and v<2147483648 then return v end
    elseif kind=='Float' then if type(v)=='number' then return float(v) end
    elseif kind=='String' then if type(v)=='string' then return v end
    elseif v~=nil and instanceof(v,kind) then return v end
end
for _,kind in ipairs({'Boolean','Float','Integer','String'}) do
    local target=kind
    spawner['getParameter'..kind]=function(self,key) return self:getParameter(key,target) end
end
function spawner:rotate(cx,cy,v,a)
    local x,y,c,s=v.x,v.y,math.cos(a),math.sin(a)
    v.x,v.y=float(cx+float(x*c-y*s)),float(cy+float(x*s+y*c))
    return v
end
function spawner:spawn(cx,cy,z,a,callback,cell)
    if cell and not api.scratchCell(cell) then return end
    local i=0
    while i<self.elements:size() do
        local e=self.elements:get(i)
        forward:setLengthAndDirection(e.direction,1):add(e.position)
        self:rotate(cx,cy,forward,a)
        local v=self:rotate(cx,cy,e.position,a)
        e.direction=angle(float(forward.x-v.x),float(forward.y-v.y))
        e.z=float(z)
        e.square=(cell or getCell()):getGridSquare(math.floor(v.x),math.floor(v.y),math.floor(e.z))
        if type(callback)=='function' then callback(self,e) else callback:spawn(self,e) end
        i=i+1
    end
end
function spawner:getAABB(cx,cy,w,h,a,out)
    forward:setLengthAndDirection(a,1)
    right:set(forward):tangent()
    forward:mul(float(h*0.5))
    right:mul(float(w*0.5))
    local function span(c,along,across)
        local lo,hi=float(c-math.abs(along)),float(c+math.abs(along))
        return math.floor(float(lo-math.abs(across))),math.ceil(float(hi+math.abs(across)))
    end
    out[1],out[3]=span(cx,forward.x,right.x)
    out[2],out[4]=span(cy,forward.y,right.y)
end
function vehicle:initSpawnDataForChunk(z,c)
    local placement={}
    if not self:getSpawnPoint(z,c,placement) then return end
    local x,y,a=placement[1],placement[2],placement[3]
    spawner.getInstance():getAABB(x,y,self:getMinZoneWidth(),self:getMinZoneHeight(),a,scratchBounds)
    return spawnData.new(self,z,x,y,a,scratchBounds[1],scratchBounds[2],scratchBounds[3],scratchBounds[4])
end
local placingVehicle=false
vehicle.initVehicleStorySpawner=api.base_story_spawner
function vehicle:callVehicleStorySpawner(z,c,extra)
    local owner=api.terrainCell(c)
    if placingVehicle or owner and scopes[self] and scopes[self]~=owner then return false end
    local placement={}
    if not self:getSpawnPoint(z,c,placement) or not self.initVehicleStorySpawner or not self.spawnElement then return false end
    if not self:initVehicleStorySpawner(z,c,false) then return false end
    local a=placement[3]
    if ZombRand(2)==0 then a=float(a+pi) end
    a=float(float(a+extra)+float(math.pi/2))
    local before=scopes[self]
    placingVehicle,scopes[self]=true,owner or before
    local ok,err=api.protectedCall(function()
        spawner.getInstance():spawn(placement[1],placement[2],0,a,function(s,e) self:spawnElement(s,e) end,owner)
    end)
    placingVehicle,scopes[self]=false,before
    if not ok then error(err,0) end
    return true
end

-- Keep independent per-instance lists while sharing subtype methods.
local function register(parent,list,defaults,rule)
    local class=setmetatable({},{__index=parent})
    rule=rule or {}
    if rule.utility then
        class.Params={new=function() return {nbrOfItem=0,addTrailer=false} end}
    end
    function class.new(cell)
        local o=setmetatable(parent.new(cell),{__index=class})
        for key,value in pairs(defaults) do
if type(value)=='table' then
    local entries=o[key] or ArrayList.new()
    for _,entry in ipairs(value) do entries:add(entry) end
    o[key]=entries
else o[key]=value end
        end
        if rule.utility then o.params=class.Params.new() end
        return o
    end
    if rule.rooms then
        local rooms={}
        for _,name in ipairs(rule.rooms) do rooms[name]=true end
        function class:roomValid(sq)
local room=sq:getRoom()
return room~=nil and rooms[room:getName()]==true
        end
    end
    if rule.required then
        function class:isValid(def,force)
if rule.canForce and force then return true end
if rule.exclude and def:getRoom(rule.exclude) then return false end
for _,key in ipairs(rule.required) do
    if def:getRoom(key) then return true end
end
return false
        end
    elseif rule.restriction=='coordinates' then
        function class:isValid(def,force)
local valid=def.x==10744 and def.y==9409
self.debugLine=valid and '' or 'Need to be the K&B house'
return valid
        end
    elseif rule.restriction=='university' then
        function class:isValid(def,force)
local sq=base.getSq(def.x,def.y,0)
return sq~=nil and def:getRoom('livingroom')~=nil and ItemPickerJava.getSquareZombiesType(sq)=='University'
        end
    elseif rule.restriction=='rectangle' then
        function class:isValid(z,c,force)
return vehicle.isValid(self,z,c,force) and z:isRectangle()
        end
    end
    list:add(class.new())
    return class
end
RBSafehouse=register(building,houses,{name="Safehouse",chance=10})
RBBurnt=register(building,houses,{name="Burnt",chance=3})
RBOther=register(building,houses,{name="Other",chance=1,unique=true})
RBLooted=register(building,houses,{name="Looted",chance=10})
RBBurntFireman=register(building,houses,{name="Burnt Fireman",chance=2})
RBBurntCorpse=register(building,houses,{name="Burnt with corpses",chance=3})
RBShopLooted=register(building,houses,{name="Looted Shop",chance=2,alwaysDo=true,buildingList={"conveniencestore","warehouse","medclinic","grocery","zippeestore","gigamart","fossoil","spiffo_dining","pizzawhirled","bookstore","grocers","library","toolstore","bar","pharmacy","gunstore","mechanic","bakery","aesthetic","clothesstore","restaurant","poststorage","generalstore","furniturestore","fishingstorage","cornerstore","housewarestore","shoestore","sportstore","giftstore","candystore","toystore","electronicsstore","sewingstore","medical","medicaloffice","jewelrystore","musicstore","departmentstore","gasstore","gardenstore","farmstorage","hunting","camping","butcher","optometrist","knoxbutcher"}})
RBKateAndBaldspot=register(building,houses,{name="K&B story",chance=0,unique=true},{restriction="coordinates"})
RBStripclub=register(building,houses,{name="Stripclub",alwaysDo=true},{required={"stripclub"}})
RBSchool=register(building,houses,{name="School",alwaysDo=true},{rooms={"classroom"},required={"classroom"},canForce=true})
RBSpiffo=register(building,houses,{name="Spiffo Restaurant",alwaysDo=true},{rooms={"spiffo_dining","burgerkitchen"},required={"spiffo_dining","burgerkitchen"},canForce=true})
RBPizzaWhirled=register(building,houses,{name="Pizza Whirled Restaurant",alwaysDo=true},{rooms={"pizzawhirled","italianrestaurant"},required={"pizzawhirled","italianrestaurant"},canForce=true})
RBPileOCrepe=register(building,houses,{name="PileOCrepe Restaurant",alwaysDo=true},{rooms={"pileocrepe","kitchen_crepe"},required={"pileocrepe","kitchen_crepe"},canForce=true})
RBCafe=register(building,houses,{name="Cafe (Seahorse..)",alwaysDo=true},{rooms={"cafe"},required={"cafe"},canForce=true})
RBBar=register(building,houses,{name="Bar",alwaysDo=true},{rooms={"bar"},required={"bar"},canForce=true,exclude="stripclub"})
RBOffice=register(building,houses,{name="Offices",alwaysDo=true},{rooms={"office","cardealershipoffice"},required={"office","cardealershipoffice"},canForce=true})
RBHairSalon=register(building,houses,{name="Hair Salon",alwaysDo=true},{rooms={"aesthetic"},required={"aesthetic"},canForce=true})
RBClinic=register(building,houses,{name="Clinic (Vet, Doctor..)",alwaysDo=true},{rooms={"hospitalroom","clinic","medical"},required={"medical","clinic"},canForce=true})
RBPoliceSiege=register(building,houses,{name="Barricaded Police Station",chance=5,unique=true})
RBHeatBreakAfternoon=register(building,houses,{name="Bank Robbery",chance=10,unique=true})
RBTrashed=register(building,houses,{name="Trashed Building",chance=5,alwaysDo=true})
RBBarn=register(building,houses,{name="Barn",alwaysDo=true},{rooms={"barn","stables","farmstorage"},required={"barn","stables","farmstorage"}})
RBDorm=register(building,houses,{name="Dorm",alwaysDo=true},{rooms={"livingroom"},restriction="university"})
RBNolans=register(building,houses,{name="Nolans",reallyAlwaysForce=true,alwaysDo=true},{rooms={"nolansoffice"},required={"nolansoffice"}})
RBJackieJaye=register(building,houses,{name="JackieJaye",reallyAlwaysForce=true,alwaysDo=true},{rooms={"jackiejayestudio"},required={"jackiejayestudio"}})
RBJoanHartford=register(building,houses,{name="JoanHartford",reallyAlwaysForce=true,alwaysDo=true},{rooms={"joanstudio"},required={"joanstudio"}})
RBMayorWestPoint=register(building,houses,{name="MayorWestPoint",reallyAlwaysForce=true,alwaysDo=true},{rooms={"mayorwestpointoffice"},required={"mayorwestpointoffice"}})
RBTwiggy=register(building,houses,{name="Twiggy",reallyAlwaysForce=true,alwaysDo=true},{rooms={"barcountertwiggy"},required={"barcountertwiggy"}})
RBWoodcraft=register(building,houses,{name="Woodcraft",reallyAlwaysForce=true,alwaysDo=true},{rooms={"woodcraftset"},required={"woodcraftset"}})
RVSUtilityVehicle=register(vehicle,vehicles,{name="Utility Vehicle",minZoneWidth=8,minZoneHeight=9,chance=70},{utility=true})
RVSConstructionSite=register(vehicle,vehicles,{name="Construction Site",minZoneWidth=6,minZoneHeight=6,chance=30,tools={"Base.PickAxe","Base.Shovel","Base.Shovel2","Base.Hammer","Base.LeadPipe","Base.PipeWrench","Base.Sledgehammer","Base.Sledgehammer2"},needsPavement=true})
RVSBurntCar=register(vehicle,vehicles,{name="Burnt Car",minZoneWidth=2,minZoneHeight=5,chance=130})
RVSPoliceBlockadeShooting=register(vehicle,vehicles,{name="Police Blockade Shooting",minZoneWidth=8,minZoneHeight=8,chance=10,maximumDays=30},{restriction="rectangle"})
RVSPoliceBlockade=register(vehicle,vehicles,{name="Police Blockade",minZoneWidth=8,minZoneHeight=8,chance=30,maximumDays=30})
RVSCarCrash=register(vehicle,vehicles,{name="Basic Car Crash",minZoneWidth=5,minZoneHeight=7,chance=250})
RVSAmbulanceCrash=register(vehicle,vehicles,{name="Ambulance Crash",minZoneWidth=5,minZoneHeight=7,chance=50})
RVSCarCrashCorpse=register(vehicle,vehicles,{name="Basic Car Crash Corpse",minZoneWidth=6,minZoneHeight=11,chance=100})
RVSChangingTire=register(vehicle,vehicles,{name="Changing Tire",minZoneWidth=5,minZoneHeight=5,chance=30})
RVSFlippedCrash=register(vehicle,vehicles,{name="Flipped Crash",minZoneWidth=8,minZoneHeight=8,chance=40})
RVSBanditRoad=register(vehicle,vehicles,{name="Bandits on Road",minZoneWidth=7,minZoneHeight=9,minimumDays=30,chance=30})
RVSTrailerCrash=register(vehicle,vehicles,{name="Trailer Crash",minZoneWidth=5,minZoneHeight=12,chance=45})
RVSCrashHorde=register(vehicle,vehicles,{name="Crash Horde",minZoneWidth=8,minZoneHeight=8,chance=10,minimumDays=60})
RVSCarCrashDeer=register(vehicle,vehicles,{name="Car Crash Deer",minZoneWidth=5,minZoneHeight=11,chance=10,needsRuralVegetation=true,notTown=true})
RVSDeadEnd=register(vehicle,vehicles,{name="Dead End",minZoneWidth=5,minZoneHeight=5,chance=10})
RVSRegionalProfessionVehicle=register(vehicle,vehicles,{name="Regional Profession Vehicle - Will not always spawn a vehicle due to unique vehicle control",minZoneWidth=2,minZoneHeight=5,chance=30,needsRegion=true})
RVSRoadKill=register(vehicle,vehicles,{name="Roadkill - Large Farm Animal Struck By Vehicle",minZoneWidth=5,minZoneHeight=11,chance=10,minimumDays=30,needsFarmland=true})
RVSRoadKillSmall=register(vehicle,vehicles,{name="Roadkill - Small Animal Run Over By Vehicle",minZoneWidth=4,minZoneHeight=11,chance=10,needsRuralVegetation=true,notTown=true})
RVSAnimalOnRoad=register(vehicle,vehicles,{name="Animal On Road",minZoneWidth=2,minZoneHeight=2,chance=10,minimumDays=30,needsFarmland=true})
RVSHerdOnRoad=register(vehicle,vehicles,{name="Herd On Road",minZoneWidth=4,minZoneHeight=4,chance=10,minimumDays=30,needsFarmland=true})
RVSAnimalTrailerOnRoad=register(vehicle,vehicles,{name="Livestock Trailer On Road",minZoneWidth=5,minZoneHeight=12,chance=45})
RVSRichJerk=register(vehicle,vehicles,{name="Rich Jerk",minZoneWidth=5,minZoneHeight=5,chance=10,unique=true})
RVSPlonkies=register(vehicle,vehicles,{name="Plonkies",minZoneWidth=5,minZoneHeight=5,chance=1,unique=true})
RZSAttachedAnimal=register(zone,zones,{name="Attached Animal",chance=5,minZoneHeight=8,minZoneWidth=8,zoneType={"Forest"},minimumDays=30})
RZSBBQParty=register(zone,zones,{name="BBQ Party",chance=10,minZoneHeight=12,minZoneWidth=12,zoneType={"Beach","Lake"}})
RZSBaseball=register(zone,zones,{name="Baseball",chance=100,zoneType={"Baseball"},minZoneWidth=20,minZoneHeight=20,alwaysDo=true})
RZSBeachParty=register(zone,zones,{name="Beach Party",chance=10,minZoneHeight=13,minZoneWidth=13,zoneType={"Beach","Lake"}})
RZSBurntWreck=register(zone,zones,{name="Burnt Wreck",chance=5,minZoneHeight=4,minZoneWidth=4,zoneType={"Forest"}})
RZSBuryingCamp=register(zone,zones,{name="Burying Camp",chance=7,minZoneHeight=6,minZoneWidth=6,minimumDays=20,zoneType={"Forest"}})
RZSCampsite=register(zone,zones,{name="Campsite",chance=5,minZoneHeight=9,minZoneWidth=9,zoneType={"Forest"}})
RZSCharcoalBurner=register(zone,zones,{name="Charcoal Burner",chance=1,minZoneHeight=9,minZoneWidth=9,zoneType={"Forest"},unique=true})
RZSDean=register(zone,zones,{name="Dean",chance=1,minZoneHeight=10,minZoneWidth=10,zoneType={"Forest"},unique=true})
RZSDuke=register(zone,zones,{name="Duke",chance=100,zoneType={"Duke"},alwaysDo=true})
RZSEscapedAnimal=register(zone,zones,{name="Escaped Animal",chance=10,minZoneHeight=2,minZoneWidth=2,zoneType={"Forest"},minimumDays=30})
RZSEscapedHerd=register(zone,zones,{name="Escaped Herd",chance=5,minZoneHeight=8,minZoneWidth=8,zoneType={"Forest"},minimumDays=30})
RZSFishingTrip=register(zone,zones,{name="Fishing Trip",chance=10,minZoneHeight=8,minZoneWidth=8,zoneType={"Beach","Lake"}})
RZSForestCamp=register(zone,zones,{name="Basic Forest Camp",chance=10,minZoneHeight=6,minZoneWidth=6,zoneType={"Forest"}})
RZSForestCampEaten=register(zone,zones,{name="Forest Camp Eaten",chance=10,minZoneHeight=6,minZoneWidth=10,minimumDays=30,zoneType={"Forest"}})
RZSFrankHemingway=register(zone,zones,{name="Frank Hemingway",chance=100,zoneType={"FrankHemingway"},alwaysDo=true})
RZSHermitCamp=register(zone,zones,{name="Hermit Campsite",chance=2,minZoneHeight=4,minZoneWidth=4,zoneType={"Forest"},unique=true})
RZSHillbillyHoedown=register(zone,zones,{name="Hillbilly Hoedown",chance=10,minZoneHeight=6,minZoneWidth=6,zoneType={"Forest"}})
RZSHogWild=register(zone,zones,{name="Hog Wild",chance=1,minZoneHeight=2,minZoneWidth=2,zoneType={"Forest"},unique=true})
RZSHunterCamp=register(zone,zones,{name="Hunter Forest Camp",chance=5,minZoneHeight=6,minZoneWidth=6,zoneType={"Forest"}})
RZJackieJaye=register(zone,zones,{name="JackieJaye",chance=100,zoneType={"JackieJaye"},alwaysDo=true})
RZSKirstyKormick=register(zone,zones,{name="Kirsty Cormick",chance=100,zoneType={"KirstyKormick"},alwaysDo=true})
RZSMurderScene=register(zone,zones,{name="Murder Scene",chance=1,minZoneHeight=4,minZoneWidth=4,zoneType={"Forest"},unique=true})
RZSMusicFest=register(zone,zones,{name="Music Festival",chance=100,zoneType={"MusicFest"},alwaysDo=true})
RZSMusicFestStage=register(zone,zones,{name="Music Festival Stage",chance=100,zoneType={"MusicFestStage"},alwaysDo=true})
RZSNastyMattress=register(zone,zones,{name="Nasty Mattress",chance=3,minZoneHeight=4,minZoneWidth=4,zoneType={"Forest"},unique=true})
RZSOccultActivity=register(zone,zones,{name="Occult Activity",chance=1,minZoneHeight=6,minZoneWidth=6,zoneType={"Forest"},unique=true})
RZSOldFirepit=register(zone,zones,{name="Old Firepit",chance=10,minZoneHeight=5,minZoneWidth=5,zoneType={"Forest"}})
RZSOldShelter=register(zone,zones,{name="OldShelter",chance=5,minZoneHeight=4,minZoneWidth=4,zoneType={"Forest"}})
RZSOrphanedFawn=register(zone,zones,{name="Orphaned Fawn",chance=2,minZoneHeight=8,minZoneWidth=8,zoneType={"Forest"},unique=true})
RZSRangerSmith=register(zone,zones,{name="Ranger Smith",chance=1,minZoneHeight=4,minZoneWidth=4,zoneType={"Forest"},unique=true})
RZSRockerParty=register(zone,zones,{name="Rocker Kids Partying",chance=5,minZoneHeight=6,minZoneWidth=6,zoneType={"Forest","Beach","Lake"},unique=true})
RZSSadCamp=register(zone,zones,{name="Sad Campsite",chance=5,minZoneHeight=4,minZoneWidth=4,zoneType={"Forest"}})
RZSSexyTime=register(zone,zones,{name="Sexy Time",chance=5,minZoneHeight=5,minZoneWidth=5,zoneType={"Beach","Forest","Lake"},shoesItems={"Base.Shoes_Random","Base.Shoes_TrainerTINT"},pantsMaleItems={"Base.TrousersMesh_DenimLight","Base.Trousers_DefaultTEXTURE_TINT","Base.Trousers_Denim"},pantsFemaleItems={"Base.Skirt_Knees","Base.Skirt_Long","Base.Skirt_Short","Base.Skirt_Normal"},topItems={"Base.Shirt_FormalWhite","Base.Shirt_FormalWhite_ShortSleeve","Base.Tshirt_DefaultTEXTURE_TINT","Base.Tshirt_PoloTINT","Base.Tshirt_WhiteLongSleeveTINT","Base.Tshirt_WhiteTINT"}})
RZSSirTwiggy=register(zone,zones,{name="SirTwiggy",chance=100,zoneType={"SirTwiggy"},alwaysDo=true})
RZSSurvivalistCamp=register(zone,zones,{name="Survivalist Campsite",chance=2,minZoneHeight=4,minZoneWidth=4,zoneType={"Forest"}})
RZSTragicPicnic=register(zone,zones,{name="Tragic Picnic",chance=2,minZoneHeight=6,minZoneWidth=6,zoneType={"Forest"},unique=true})
RZSTrapperCamp=register(zone,zones,{name="Trappers Forest Camp",chance=7,minZoneHeight=6,minZoneWidth=6,zoneType={"Forest"}})
RZSVanCamp=register(zone,zones,{name="Van Camp",chance=2,minZoneHeight=6,minZoneWidth=6,zoneType={"Lake"},unique=true})
RZSWasteDump=register(zone,zones,{name="Waste Dump",chance=1,minZoneHeight=6,minZoneWidth=6,zoneType={"Forest"},unique=true})
RZSWaterPump=register(zone,zones,{name="Water Pump",chance=5,minZoneHeight=5,minZoneWidth=5,zoneType={"Forest"}})

do
local survivor=setmetatable({},{__index=building})
RandomizedDeadSurvivorBase=survivor
function survivor.new(cell) return setmetatable(building.new(cell),{__index=survivor}) end
local function occupied(def)
    local cell=api.terrainOwner(api.definitionGrid(def))
    if cell then
        local found=false
        api.eachInventoryConnection(cell,function(_,player)
local sq=player:getSquare()
if sq and sq:getBuildingDef()==def then found=true end
        end)
        return found
    end
    local players=getOnlinePlayers()
    for i=0,players:size()-1 do
        local sq=players:get(i):getSquare()
        if sq and sq:getBuildingDef()==def then return true end
    end
    return false
end
local function reject(self,msg) self.debugLine=msg return false end
function survivor:isValid(def,force)
    if not force and occupied(def) then return false end
    local home=GameServer.isSpawnBuilding(def)
    if home then self.debugLine='Spawn houses are invalid' end
    if StashSystem.isStashBuilding(def) then return reject(self,'Stash buildings are invalid') end
    return not home
end
local function checkStory(self,def,force,rule)
    if rule=='enabled' then return IsoWorld.getZombiesEnabled() and survivor.isValid(self,def,force) end
    self.debugLine=''
    if isClient() or rule=='king' and not force and ZombRand(100)~=0 then return false end
    local small=rule=='small' or rule=='king' or rule=='rat'
    if not small and not force and def:isAllExplored() then return false end
    if rule=='rural' and not def:isRural() then return reject(self,'Needs to be rural') end
    if GameServer.isSpawnBuilding(def) then return reject(self,'Spawn houses are invalid') end
    if StashSystem.isStashBuilding(def) then return reject(self,'Stash buildings are invalid') end
    if small then
        if def:isAllExplored() and not force then return false end
        if rule~='rat' and not def:getRoom('kitchen') and not def:getRoom('bedroom') then return false end
    end
    if not force and occupied(def) then return false end
    if rule=='living' then return def:getRoom('livingroom')~=nil or reject(self,'No living room') end
    if rule=='kitchen' then return def:getRoom('kitchen')~=nil or reject(self,'No kitchen') end
    local rooms=def:getRooms()
    if small then return rooms:size()<=100 or reject(self,'Building is too large') end
    for i=0,rooms:size()-1 do
        local room=rooms:get(i)
        local name=room:getName()
        if room:getArea()>=9 and (name=='garagestorage' or name=='shed' or name=='garage'
or rule=='rural' and name=='farmstorage') then return true end
    end
    return reject(self,'No shed/garage or is too small')
end
local profiles=ArrayList.new()
local function profile(defaults,rule)
    local cls=register(survivor,profiles,defaults)
    if rule then function cls:isValid(def,force) return checkStory(self,def,force,rule) end end
    return cls
end
RDSBanditRaid=profile({name="Bandit Raid",chance=1,minimumDays=30},'small')
RDSBandPractice=profile({name="Band Practice",chance=10,maximumDays=60,instrumentsList={"GuitarAcoustic","GuitarElectric","GuitarElectric","GuitarElectric","GuitarElectricBass","GuitarElectricBass","GuitarElectricBass","Harmonica","Microphone","Bag_ProtectiveCaseBulky_Audio","Speaker"}},'garage')
RDSBathroomZed=profile({name="Bathroom Zed",chance=12,items={"Base.BathTowel","Base.Razor","Base.Lipstick","Base.Comb","Base.Hairspray2","Base.Toothbrush","Base.Cologne","Base.Perfume","Base.HairDryer","Base.StraightRazor"}})
RDSBedroomZed=profile({name="Bedroom Zed",chance=7,shoesItems={"Base.Shoes_Random","Base.Shoes_TrainerTINT"},pantsMaleItems={"Base.TrousersMesh_DenimLight","Base.Trousers_DefaultTEXTURE_TINT","Base.Trousers_Denim"},pantsFemaleItems={"Base.Skirt_Knees","Base.Skirt_Long","Base.Skirt_Short","Base.Skirt_Normal"},topItems={"Base.Shirt_FormalWhite","Base.Shirt_FormalWhite_ShortSleeve","Base.Tshirt_DefaultTEXTURE_TINT","Base.Tshirt_PoloTINT","Base.Tshirt_WhiteLongSleeveTINT","Base.Tshirt_WhiteTINT"}})
RDSBleach=profile({name="Suicide by Bleach",chance=10,minimumDays=60})
RDSCorpsePsycho=profile({name="Corpse Psycho",chance=1,minimumDays=120,unique=true})
RDSDeadDrunk=profile({name="Dead Drunk",chance=10,alcoholList={"Base.Whiskey","Base.WhiskeyEmpty","Base.Wine","Base.WineEmpty","Base.Wine2","Base.Wine2Empty","Base.WineBox"}})
RDSDevouredByRats=profile({name="Devoured By Rats",rat=true,chance=1,minimumDays=30,unique=true})
RDSFootballNight=profile({name="Football Night",chance=5,maximumDays=60},'living')
RDSGrouchos=profile({name="Grouchos",chance=1,unique=true,maximumDays=30},'living')
RDSHenDo=profile({name="Hen Do",chance=2,maximumDays=60},'living')
RDSHockeyPsycho=profile({name="Hockey Psycho (friday 13th!)",unique=true,chance=1})
RDSHouseParty=profile({name="House Party",chance=4},'living')
RDSPokerNight=profile({name="Poker Night",money="Base.Money",card="Base.CardDeck",chance=4,maximumDays=60},'kitchen')
RDSPoliceAtHouse=profile({name="Police at House",chance=4})
RDSPrisonEscape=profile({name="Prison Escape",chance=3,maximumDays=90,unique=true})
RDSPrisonEscapeWithPolice=profile({name="Prison Escape with Police",chance=2,maximumDays=90,unique=true})
RDSRatInfested=profile({name="Rat Infested",rat=true,chance=1},'rat')
RDSRatKing=profile({name="Rat King",rat=true,chance=1,unique=true},'king')
RDSRatWar=profile({name="Rat War",rat=true,chance=0,unique=true},'small')
RDSResourceGarage=profile({name="Resource Garage",chance=10},'rural')
RDSRPGNight=profile({name="RPG Night",manual="Base.RPGmanual",diceBag="Base.DiceBag",pencil="Base.Pencil",chance=1,unique=true,maximumDays=30,items={"Base.Calculator","Base.Eraser","Base.Crisps","Base.Crisps2","Base.Crisps3","Base.Pop","Base.Pop2","Base.Pop3","Base.Magazine_Gaming","Base.RPGmanual","Base.ComicBook","Base.Hat_Wizard","Base.Paperback_Fantasy"},dice={"Base.Dice_00","Base.Dice_10","Base.Dice_12","Base.Dice_20","Base.Dice_4","Base.Dice_6","Base.Dice_8","Base.DiceBag"},paper={"Base.Notebook","Base.SheetPaper2","Base.GraphPaper","Base.Journal","Base.Note"}},'living')
RDSSkeletonPsycho=profile({name="Skeleton Psycho",chance=1,minimumDays=120,unique=true})
RDSSpecificProfession=profile({specificProfessionDistribution={"Carpenter","Electrician","Farmer","Nurse","Chef"}})
RDSStagDo=profile({name="Stag Do",chance=2,maximumDays=60,otherItems={"Base.CigaretteSingle","Base.Whiskey","Base.Wine","Base.Wine2","Base.WineBox","Base.Cigar","Base.Cigar"},items={"Base.Crisps","Base.Crisps2","Base.Crisps3","Base.Pop","Base.Pop2","Base.Pop3"},outfits={"NakedVeil","StripperBlack","StripperNaked","StripperPink"}},'living')
RDSStudentNight=profile({name="Student Night",chance=4,maximumDays=60,otherItems={"Base.CigaretteSingle","Base.Whiskey","Base.Wine","Base.Wine2","Base.WineBox","Base.CigaretteRollingPapers"},items={"Base.Crisps","Base.Crisps2","Base.Crisps3","Base.Pop","Base.Pop2","Base.Pop3"},shoesItems={"Base.Shoes_Random","Base.Shoes_TrainerTINT"},pantsMaleItems={"Base.TrousersMesh_DenimLight","Base.Trousers_DefaultTEXTURE_TINT","Base.Trousers_Denim"},pantsFemaleItems={"Base.Skirt_Knees","Base.Skirt_Long","Base.Skirt_Short","Base.Skirt_Normal"},topItems={"Base.Shirt_FormalWhite","Base.Shirt_FormalWhite_ShortSleeve","Base.Tshirt_DefaultTEXTURE_TINT","Base.Tshirt_PoloTINT","Base.Tshirt_WhiteLongSleeveTINT","Base.Tshirt_WhiteTINT"}})
RDSSuicidePact=profile({name="Suicide Pact",chance=7,minimumDays=60})
RDSTinFoilHat=profile({name="Tin foil hat family",unique=true,chance=2})
RDSZombieLockedBathroom=profile({name="Locked in Bathroom",chance=5})
RDSZombiesEating=profile({name="Eating zombies",chance=7,maximumDays=60},'enabled')

local order={
    RDSBleach,RDSZombieLockedBathroom,RDSDeadDrunk,RDSSpecificProfession,RDSZombiesEating,
    RDSBanditRaid,RDSBandPractice,RDSBathroomZed,RDSBedroomZed,RDSFootballNight,
    RDSHenDo,RDSStagDo,RDSStudentNight,RDSPokerNight,RDSSuicidePact,
    RDSPrisonEscape,RDSPrisonEscapeWithPolice,RDSSkeletonPsycho,RDSCorpsePsycho,RDSPoliceAtHouse,
    RDSHouseParty,RDSTinFoilHat,RDSHockeyPsycho,RDSDevouredByRats,RDSRPGNight,
    RDSRatKing,RDSRatInfested,RDSResourceGarage,RDSGrouchos
}
local function configure(o,cell)
    o.name='RBBasic'
    o.deadSurvivorsStory=ArrayList.new()
    for _,cls in ipairs(order) do o.deadSurvivorsStory:add(cls.new(cell)) end
    o.specificProfessionDistribution=ArrayList.new()
    o.specificProfessionRoomDistribution=HashMap.new()
    for _,name in ipairs({'Carpenter','Electrician','Farmer','Nurse','Chef'}) do
        o.specificProfessionDistribution:add(name)
        o.specificProfessionRoomDistribution:put(name,name=='Nurse' and 'kitchen;bathroom' or 'kitchen')
    end
    o.plankStash=HashMap.new()
    for _,n in ipairs({40,41,42,43,44,45,46,47,52}) do
        o.plankStash:put('floors_interior_tilesandwood_01_'..n,'floors_interior_tilesandwood_01_'..(n+16))
    end
    o.totalChanceRds,o.rdsMap=0,{}
    return setmetatable(o,{__index=RBBasic})
end
setmetatable(RBBasic,{__index=building})
function RBBasic.new(cell) return configure(building.new(cell),cell) end
function RBBasic:getSurvivorStories() return self.deadSurvivorsStory end
function RBBasic:getSurvivorProfession() return self.specificProfessionDistribution end
function RBBasic:initRDSMap(def)
    local entries,total={},0
    local noRats=getSandboxOptions():getOptionByName('MaximumRatIndex'):getValue()<=0
    local used=RBBasic.getUniqueRDSSpawned()
    for i=0,self.deadSurvivorsStory:size()-1 do
        local candidate=self.deadSurvivorsStory:get(i)
        if candidate:isValid(def,false) and candidate:isTimeValid(false)
and (not candidate:isUnique() or not used:contains(candidate:getName()))
and not (noRats and candidate:isRat()) then
total=total+candidate:getChance()
entries[#entries+1]={story=candidate,last=total}
        end
    end
    self.totalChanceRds,self.rdsMap=total,entries
end
local function storyCell(self,def)
    if not api.detachedDefinition(def) then return end
    local cell=api.terrainOwner(api.definitionGrid(def))
    if cell and (not scopes[self] or scopes[self]==cell) then return cell end
end
function RBBasic:doRandomDeadSurvivorStory(def,story)
    local cell=storyCell(self,def)
    if cell and storyCell(story,def)==cell and story.randomizeDeadSurvivor then
        story:randomizeDeadSurvivor(def)
    end
end
function RBBasic:addRandomDeadSurvivorStory(def)
    if not storyCell(self,def) then return end
    self:initRDSMap(def)
    if self.totalChanceRds<=0 then return end
    local draw=ZombRand(self.totalChanceRds)
    for _,entry in ipairs(self.rdsMap) do
        if draw<entry.last then
local story=entry.story
if not story.randomizeDeadSurvivor then return end
self:doRandomDeadSurvivorStory(def,story)
if story:isUnique() then RBBasic.getUniqueRDSSpawned():add(story:getName()) end
return
        end
    end
end
local function distribution(key)
    local rooms=ItemPickerJava and ItemPickerJava.rooms
    return rooms and rooms:get(key)
end
local function containerType(profile,key)
    local containers=profile and profile.containers
    if containers then
        if containers.get then return containers:get(key) end
        return containers[key]
    end
end
function building:spawnItemsInContainers(def,roomName,chance)
    local cell=storyCell(self,def)
    local room=distribution(roomName)
    if not cell or not room then return end
    local pending={}
    for _,sq in ipairs(api.scopedBox(cell,def.x-1,def.y-1,def.x2+1,def.y2+1,-32,30)) do
        local objects=sq:getObjects()
        for i=0,objects:size()-1 do
local obj=objects:get(i)
if ZombRand(100)<=chance and api.isDetachedTileObject(obj) and obj:getSquare()==sq then
    local inv=obj:getContainer()
    if inv and api.isScratchContainer(inv) and inv:getParent()==obj and sq:getRoom()
        and sq:getRoom():getName() and containerType(room,inv:getType()) then
        inv:clear()
        inv:setExplored(true)
        pending[#pending+1]=inv
    end
end
        end
    end
    for _,inv in ipairs(pending) do
        local obj=inv:getParent()
        if api.isDetachedTileObject(obj) and obj:getContainer()==inv
and api.scratchSquare(obj:getSquare()) and obj:getSquare():getCell()==cell then
ItemPickerJava.fillContainerType(room,inv,'',nil)
ItemPickerJava.updateOverlaySprite(obj)
if isServer() and not inv:getItems():isEmpty() then GameServer.sendAddItemsToContainer(inv,inv:getItems()) end
        end
    end
end
local function action(cls,run)
    function cls:randomizeDeadSurvivor(def)
        if storyCell(self,def) then run(self,def) end
    end
end
local function random(list)
    if list and not list:isEmpty() then return list:get(ZombRand(list:size())) end
end
local function garage(def)
    return def:getRoom('garagestorage') or def:getRoom('shed') or def:getRoom('garage')
end
action(RDSResourceGarage,function(self,def)
    local room=garage(def) or def:getRoom('farmstorage')
    local view=room and room:getIsoRoom()
    if api.isDetachedRoom(view) then view:spawnRandomWorkstation() end
end)
action(RDSBandPractice,function(self,def)
    self:spawnItemsInContainers(def,'BandPractice',90)
    local room=garage(def)
    self:addZombies(def,ZombRand(2,4),'Rocker',20,room)
    local sq=base.getRandomSpawnSquare(room)
    if not sq then return end
    for i=1,3 do
        if i==1 or ZombRand(4)==0 then
base.trySpawnStoryItem(random(self.instrumentsList),sq,ZombRandFloat(0,0.5),ZombRandFloat(0,0.5),0)
        end
    end
    def:setAlarmed(false)
end)
action(RDSSpecificProfession,function(self,def)
    local profile=distribution(random(self.specificProfessionDistribution))
    if not profile then return end
    local sq=def:getFreeSquareInRoom()
    if not api.scratchSquare(sq) then return end
    local outfit=profile.outfit and ZombRand(2)==0 and profile.outfit or nil
    local body=base.createRandomDeadBody(sq,nil,0,0,outfit)
    local inv=body and body:getContainer()
    local dist=containerType(profile,'body')
    if dist and inv and api.isScratchContainer(inv) then ItemPickerJava.rollItem(dist,inv,true,nil,nil) end
end)
action(RDSDeadDrunk,function(self,def)
    local room=self:getLivingRoomOrKitchen(def)
    local body=room and base.createRandomDeadBody(room,0)
    if not body then return end
    for i=1,ZombRand(2,4) do
        local item=InventoryItemFactory.CreateItem(random(self.alcoholList))
        if item then base.trySpawnStoryItem(item,body:getSquare(),ZombRandFloat(0.5,1),ZombRandFloat(0.5,1),0) end
        def:setAlarmed(false)
    end
    body:setPrimaryHandItem(InventoryItemFactory.CreateItem('Base.WhiskeyEmpty'))
end)
action(RDSZombiesEating,function(self,def)
    local room=self:getLivingRoomOrKitchen(def)
    local function place(r)
        local body=r and base.createRandomDeadBody(r,ZombRand(5,10))
        if body then manager:createEatingZombies(body,ZombRand(1,3)) return true end
    end
    if not place(room) then return end
    local other
    if room:getName()=='livingroom' then other=def:getRoom('kitchen')
    elseif room:getName()=='kitchen' then other=def:getRoom('livingroom') end
    if other and ZombRand(3)==0 and not place(other) then return end
    def:setAlarmed(false)
end)
action(RDSTinFoilHat,function(self,def)
    self:addZombies(def,ZombRand(2,5),'TinFoilHat',nil,self:getLivingRoomOrKitchen(def))
end)
action(RDSPrisonEscape,function(self,def)
    self:addZombies(def,ZombRand(2,4),'InmateEscaped',0,self:getLivingRoomOrKitchen(def))
    def:setAlarmed(false)
end)
local function police(self,def,escaped)
    local room=self:getLivingRoomOrKitchen(def)
    self:addZombies(def,ZombRand(2,4),escaped and 'InmateEscaped' or nil,0,room)
    local zeds=self:addZombies(def,escaped and ZombRand(2,4) or ZombRand(1,3),'Police',nil,room)
    local car=self:spawnCarOnNearestNav('Base.CarLightsPolice',def)
    local sq=car and car:getSquare()
    if not api.scratchSquare(sq) then return end
    if escaped then car:setAlarmed(false) end
    local outfit=car:getZombieType() and car:getRandomZombieType() or 'Police'
    local other=sq:getCell():getGridSquare(sq:getX()-2,sq:getY()-2,0)
    local outside=self:addZombiesOnSquare(escaped and 3 or 2,outfit,nil,other)
    if not escaped and room then for i=1,2 do base.createRandomDeadBody(room,ZombRand(7,10)) end end
    if not zeds:isEmpty() then
        if outside then zeds:addAll(outside) end
        random(zeds):addItemToSpawnAtDeath(car:createVehicleKey())
        def:setAlarmed(false)
    end
end
action(RDSPoliceAtHouse,function(self,def) police(self,def,false) end)
action(RDSPrisonEscapeWithPolice,function(self,def) police(self,def,true) end)
local function garments(self,room,male)
    local sq=base.getRandomSpawnSquare(room)
    self:addRandomItemOnGround(sq,self.shoesItems)
    self:addRandomItemOnGround(sq,self.topItems)
    self:addRandomItemOnGround(sq,male and self.pantsMaleItems or self.pantsFemaleItems)
end
RDSBedroomZed.addItemsOnGround,RDSStudentNight.addItemsOnGround=garments,garments
local function couple(self,def,room)
    self:addZombies(def,1,'Naked',0,room)
    self:addItemsOnGround(room,true)
    self:addZombies(def,1,'Naked',100,room)
    self:addItemsOnGround(room,false)
end
action(RDSBedroomZed,function(self,def)
    local room=self:getRoomNoKids(def,'bedroom')
    if not room then return end
    local male,female=ZombRand(7)==0,ZombRand(7)==0
    if not male and not female then couple(self,def,room) return end
    self:addZombies(def,2,'Naked',male and 0 or 100,room)
    self:addItemsOnGround(room,male)
    self:addItemsOnGround(room,male)
end)
action(RDSBathroomZed,function(self,def)
    local room=def:getRoom('bathroom')
    if not room then return end
    local n=room:getArea()>6 and ZombRand(1,3) or 1
    self:addZombies(def,n,ZombRand(2)==0 and 'Bathrobe' or 'Naked',nil,room)
    self:addRandomItemsOnGround(room,self.items,ZombRand(2,5))
end)
action(RDSStudentNight,function(self,def)
    local room=self:getLivingRoomOrKitchen(def)
    self:addZombies(def,ZombRand(2,5),nil,nil,room)
    local bedroom=self:getRoomNoKids(def,'bedroom')
    if not bedroom or not room then return end
    couple(self,def,bedroom)
    self:addRandomItemsOnGround(room,self.items,ZombRand(3,7))
    self:addRandomItemsOnGround(room,self.otherItems,ZombRand(2,6))
    def:setAlarmed(false)
end)
local function gathering(cls,run)
    action(cls,function(self,def)
        local room=def:getRoom(cls==RDSPokerNight and 'kitchen' or 'livingroom')
        if not room then return end
        run(self,def,room)
        def:setAlarmed(false)
    end)
end
gathering(RDSGrouchos,function(self,def,room)
    local outfit=ZombRand(2)==0 and 'Groucho_Tshirt' or 'Groucho'
    self:addZombies(def,ZombRand(4,6),outfit,50,room)
end)
gathering(RDSFootballNight,function(self,def,room)
    self:addZombies(def,ZombRand(3,6),'SportsFan',10,room)
    self:addRandomItemsOnGround(room,self:getFootballNightSnacks(),ZombRand(3,7))
    self:addRandomItemsOnGround(room,self:getFootballNightDrinks(),ZombRand(2,6))
end)
gathering(RDSHenDo,function(self,def,room)
    self:addZombies(def,ZombRand(5,7),nil,100,room)
    self:addZombies(def,1,'Naked',0,room)
    self:addRandomItemsOnGround(room,self:getHenDoSnacks(),ZombRand(3,7))
    self:addRandomItemsOnGround(room,self:getHenDoDrinks(),ZombRand(2,6))
end)
gathering(RDSStagDo,function(self,def,room)
    self:addZombies(def,ZombRand(5,7),nil,0,room)
    self:addZombies(def,1,random(self.outfits),100,room)
    self:addRandomItemsOnGround(room,self.items,ZombRand(3,7))
    self:addRandomItemsOnGround(room,self.otherItems,ZombRand(2,6))
end)
gathering(RDSHouseParty,function(self,def,room)
    self:addZombies(def,ZombRand(5,8),'Party',nil,room)
    self:addRandomItemsOnGround(room,self:getHousePartyClutter(),ZombRand(4,7))
end)
gathering(RDSPokerNight,function(self,def,room)
    self:addZombies(def,ZombRand(3,5),nil,10,room)
    self:addZombies(def,1,'PokerDealer',0,room)
    self:addRandomItemsOnGround(room,self:getPokerNightClutter(),ZombRand(3,7))
    self:addRandomItemsOnGround(room,self.money,ZombRand(8,13))
    self:addRandomItemsOnGround(room,self.card,1)
end)
gathering(RDSRPGNight,function(self,def,room)
    self:addZombies(def,ZombRand(4,6),'Hobbyist',10,room)
    self:addRandomItemsOnGround(room,self.items,ZombRand(8,13))
    self:addRandomItemsOnGround(room,self.dice,ZombRand(8,13))
    self:addRandomItemsOnGround(room,self.paper,ZombRand(4,6))
    self:addRandomItemsOnGround(room,self.manual,1)
    self:addRandomItemsOnGround(room,self.diceBag,1)
    self:addRandomItemsOnGround(room,self.pencil,ZombRand(4,6))
end)
configure(basic)
end
do
local animalTypes={
    rhodeisland={'hen','cockerel'},
    leghorn={'hen','cockerel'},
    angus={'cow','bull'},
    simmental={'cow','bull'},
    holstein={'cow','bull'},
    landrace={'sow','boar'},
    largeblack={'sow','boar'},
    suffolk={'ewe','ram'},
    rambouillet={'ewe','ram'},
    friesian={'ewe','ram'},
}
local function breedList(names)
    return function()
        local result=ArrayList.new()
        for _,name in ipairs(names) do result:add(name) end
        return result
    end
end
RVSAnimalOnRoad.getBreeds=breedList({'rhodeisland','leghorn','angus','simmental','holstein','landrace','largeblack','suffolk','rambouillet','friesian'})
RVSHerdOnRoad.getBreeds=breedList({'rhodeisland','leghorn','angus','simmental','holstein','landrace','largeblack','suffolk','rambouillet','friesian'})
RVSRoadKill.getBreeds=breedList({'angus','simmental','holstein','landrace','largeblack'})
RVSRoadKillSmall.getBreeds=breedList({'appalachian','cottontail','swamp','grey','meleagris'})
local function pick(list)
    if list and not list:isEmpty() then return list:get(ZombRand(list:size())) end
end
local function orientation(dir,debug,n)
    local bound=debug and 0 or float(math.pi/(n or 6))
    local vector=dir:ToVector()
    vector:rotate(ZombRandFloat(-bound,bound))
    return vector:getDirection()
end
local function layout(cls,make)
    function cls:initVehicleStorySpawner(zone,ch,debug)
        local s=spawner.getInstance()
        s:clear()
        make(self,s,debug,zone,ch)
        s:setParameter('zone',zone)
        return true
    end
end
local function single(cls,burn)
    layout(cls,function(self,s,debug)
        s:addElement('vehicle1',0,0,orientation(IsoDirections.N,debug),2,5)
        if burn then s:setParameter('burnt',ZombRand(5)==0) end
    end)
end
single(RVSBurntCar)
single(RVSRegionalProfessionVehicle)
single(RVSFlippedCrash,true)
single(RVSCrashHorde,true)
local function pair(cls,y1,y2)
    layout(cls,function(self,s,debug)
        local first=orientation(IsoDirections.N,debug)
        s:addElement('vehicle1',0,y1,first,2,5)
        if cls==RVSTrailerCrash then s:addElement('trailer',0,4,first,2,4) end
        local east=ZombRand(2)==0
        local second=orientation(east and IsoDirections.E or IsoDirections.W,debug)
        s:addElement('vehicle2',0,y2,second,2,5)
        if cls==RVSAnimalTrailerOnRoad then s:addElement('animals',0,8.5,second,2,4) end
        if cls==RVSCarCrash then s:setParameter('smashed',ZombRand(3)==0) end
        if cls~=RVSAmbulanceCrash and cls~=RVSBanditRoad then s:setParameter('east',east) end
        if cls==RVSBanditRoad then
for i=1,ZombRand(3,6) do
    s:addElement('corpse',ZombRandFloat(-3,3),ZombRandFloat(-4.5,1.5),ZombRandFloat(0,float(2*math.pi)),1,2)
end
        end
    end)
end
pair(RVSAmbulanceCrash,1,-2.5)
pair(RVSCarCrash,1,-2.5)
pair(RVSTrailerCrash,-1.5,-5)
pair(RVSAnimalTrailerOnRoad,-1.5,-5)
pair(RVSBanditRoad,2,-1.5)
local function collision(cls)
    layout(cls,function(self,s,debug)
        local direction=IsoDirections.N:ToVector():getDirection()
        if cls~=RVSRoadKillSmall then s:addElement('vehicle1',0,2.5,direction,2,5) end
        s:addElement('corpse',0,2.5-(debug and 7 or ZombRand(4,7)),float(direction+pi),1,2)
        if cls.getBreeds then s:setParameter('breed',pick(cls.getBreeds())) end
    end)
end
collision(RVSCarCrashCorpse)
collision(RVSCarCrashDeer)
collision(RVSRoadKill)
collision(RVSRoadKillSmall)
layout(RVSAnimalOnRoad,function(self,s)
    s:addElement('animal',0,0,0,1,1)
    s:setParameter('breed',pick(self.getBreeds()))
end)
layout(RVSPoliceBlockade,function(self,s,debug)
    local x,y=1.5,1
    if self.zoneWidth>=10 then x,y=2.5,0 end
    local dir=ZombRand(2)==0 and IsoDirections.W or IsoDirections.E
    s:addElement('vehicle1',-x,y,orientation(dir,debug,18),2,5)
    s:addElement('vehicle2',x,-y,orientation(dir:Rot180(),debug,18),2,5)
    s:setParameter('script',ZombRand(3)==0 and 'Base.PickUpVanLightsPolice' or 'Base.CarLightsPolice')
end)
layout(RVSChangingTire,function(self,s,debug)
    local right=ZombRand(2)==0 or debug==true
    local r=right and 1 or -1
    s:addElement('vehicle1',-r*1.5,0,IsoDirections.N:ToVector():getDirection(),2,5)
    s:addElement('tire1',0,0,0,1,1)
    s:addElement('tool1',r*0.8,-0.2,0,1,1)
    s:addElement('tool2',r*1.2,0.2,0,1,1)
    s:addElement('tire2',r*2,0,0,1,1)
    s:setParameter('removeRightWheel',right)
end)
local function roadside(cls)
    layout(cls,function(self,s,debug)
        local r=(ZombRand(2)==0 or debug) and 1 or -1
        local construction=cls==RVSConstructionSite
        local damage=not construction and ZombRand(2)==0
        s:addElement('vehicle1',-r*2,0,orientation(IsoDirections.N,debug),2,5)
        if construction then s:addElement('manhole',r*1.5,1.5,0,3,3) end
        local function scatter(id)
s:addElement(id,r*ZombRandFloat(0,3),-ZombRandFloat(0.7,2.3),0,1,1)
        end
        for i=1,construction and ZombRand(0,3) or ZombRand(2,5) do scatter(construction and 'tool' or 'bag') end
        if cls==RVSRichJerk or cls==RVSDeadEnd and ZombRand(4)==0 then scatter('bag2') end
        if not construction then s:setParameter('damageRightWheel',damage) end
    end)
end
roadside(RVSConstructionSite)
roadside(RVSDeadEnd)
roadside(RVSRichJerk)
roadside(RVSPlonkies)
function RVSUtilityVehicle:doUtilityVehicle(zone,ch,name,script,outfit,female,distribution,items,n,trailer)
    local p=self.params
    p.zoneName,p.scriptName,p.outfits,p.femaleChance=name,script,outfit,female
    p.vehicleDistrib,p.items,p.nbrOfItem,p.addTrailer=distribution,items,n,trailer
end
local utility={{'police','Police'},{'fire','Fireman'},{'ranger','Ranger'},[5]={'postal','Postal'},[6]={'fossoil','Fossoil'}}
layout(RVSUtilityVehicle,function(self,s,debug,zone,ch)
    local k=ZombRand(7)
    if k==0 then
        self:doUtilityVehicle(zone,ch,nil,'Base.VanUtility','ConstructionWorker',0,'ConstructionWorker',
self:getUtilityToolClutter(),ZombRand(0,3),true)
    elseif k==4 then
        self:doUtilityVehicle(zone,ch,'carpenter',nil,'ConstructionWorker',0,'Carpenter',
self:getCarpentryToolClutter(),ZombRand(2,6),true)
    else
        self:doUtilityVehicle(zone,ch,utility[k][1],nil,utility[k][2],nil,nil,nil,0,k==3)
    end
    local d=orientation(IsoDirections.N,debug)
    s:addElement('vehicle1',0,-2,d,2,5)
    if self.params.addTrailer and ZombRand(7)==0 then s:addElement('trailer',0,3,d,2,3) end
    if self.params.items then
        for i=1,self.params.nbrOfItem do s:addElement('tool',ZombRandFloat(-3.5,3.5),ZombRandFloat(-3.5,3.5),0,1,1) end
    end
end)
function vehicle:addSmashedOverlay(a,b,dx,dy,horizontal,blood)
    if not api.previewCar(a) or not api.previewCar(b) then return end
    local first,second=a:getSquare(),b:getSquare()
    if not api.scratchSquare(first) or not api.scratchSquare(second) or first:getCell()~=second:getCell() then return end
    local south,west=a:getDir()==IsoDirections.S,b:getDir()==IsoDirections.W
    local x,y='Front','Front'
    if horizontal then x=(south and dx>0 or not south and dx<0) and 'Left' or 'Right'
    else y=west==south and 'Right' or 'Left' end
    a,b=a:setSmashed(x),b:setSmashed(y)
    if blood then a:setBloodIntensity(x,1) b:setBloodIntensity(y,1) end
    return {[0]=a,[1]=b,length=2}
end
local function run(cls,rotated,handler)
    function cls:randomizeVehicleStory(zone,ch)
        local cell=api.terrainCell(ch)
        if not cell or scopes[self] and scopes[self]~=cell then return end
        local bound=float(math.pi/6)
        self:callVehicleStorySpawner(zone,ch,rotated and ZombRandFloat(-bound,bound) or 0)
    end
    function cls:spawnElement(s,e)
        local sq=e.square
        if not api.scratchSquare(sq) or scopes[self] and scopes[self]~=sq:getCell() then return end
        local zone=s:getParameter('zone')
        local grid=zone and api.definitionGrid(zone)
        if grid and api.terrainOwner(grid)~=sq:getCell() then return end
        handler(self,s,e,sq,zone)
    end
end
local function car(self,s,e,kind,script,distribution,crashed)
    local v=self:addVehicle(s:getParameter('zone'),e.position.x,e.position.y,e.z,e.direction,
        kind,script,nil,distribution,crashed)
    if v then v:setAlarmed(false) end
    return v
end
local function occupant(v,default)
    if v:getZombieType() then return v:getRandomZombieType() end
    return default
end
local function dropItem(name,sq,e)
    if not name then return end
    local x=math.max(float(e.position.x-sq:getX()),float(0.001))
    local y=math.max(float(e.position.y-sq:getY()),float(0.001))
    return base.trySpawnStoryItem(name,sq,x,y,0)
end
local function damage(v,location)
    local nextCar=v:setSmashed(location)
    nextCar:setBloodIntensity(location,1)
    return nextCar
end
run(RVSBurntCar,false,function(self,s,e)
    if e.id~='vehicle1' then return end
    local v=car(self,s,e,'normalburnt',nil,nil,true)
    if v then v:setSmashed('right') end
end)
run(RVSRegionalProfessionVehicle,false,function(self,s,e,sq)
    if e.id~='vehicle1' then return end
    local callback=ProfessionVehicles and ProfessionVehicles.OnCreateRegion
    if callback then api.protectedCall(callback,ItemPickerJava.getSquareRegion(sq),sq,IsoDirections.fromAngle(e.direction)) end
end)
run(RVSCarCrash,false,function(self,s,e)
    if e.id~='vehicle1' and e.id~='vehicle2' then return end
    local v=car(self,s,e,'bad',nil,nil,true)
    if not v then return end
    if s:getParameterBoolean('smashed') then
        v=damage(v,e.id=='vehicle1' and 'Front' or s:getParameterBoolean('east') and 'Right' or 'Left')
    end
    if e.id=='vehicle1' and ZombRand(10)<4 then
        local outfit=occupant(v,nil)
        self:addZombiesOnVehicle(ZombRand(2,5),outfit,nil,v)
    end
end)
run(RVSAmbulanceCrash,false,function(self,s,e)
    if e.id=='vehicle2' then car(self,s,e,'bad',nil,nil,false) return end
    if e.id~='vehicle1' then return end
    local v=car(self,s,e,nil,'Base.VanAmbulance',nil,true)
    if not v then return end
    self:addZombiesOnVehicle(ZombRand(1,3),'AmbulanceDriver',nil,v)
    local patients=self:addZombiesOnVehicle(ZombRand(1,3),'HospitalPatient',nil,v)
    for i=0,patients:size()-1 do
        for j=1,7 do
if ZombRand(2)==0 then patients:get(i):addVisualBandage(BodyPartType.getRandom(),true) end
        end
    end
end)
run(RVSPoliceBlockade,false,function(self,s,e)
    if e.id~='vehicle1' and e.id~='vehicle2' then return end
    local v=car(self,s,e,nil,s:getParameterString('script'),nil,true)
    if not v then return end
    if ZombRand(3)==0 then
        v:setHeadlightsOnSilently(true)
        v:setLightbarLightsMode(2)
        local battery=v:getBattery()
        if battery then battery:setLastUpdated(0) end
    end
    local outfit=occupant(v,'Police')
    self:addZombiesOnVehicle(ZombRand(2,4),outfit,nil,v)
end)
run(RVSConstructionSite,false,function(self,s,e,sq)
    if e.id=='manhole' then
        self:addTileObject(sq,'street_decoration_01_15')
        for _,name in ipairs({'E','W','S','N'}) do
local other=sq:getAdjacentSquare(IsoDirections[name])
if other then self:addTileObject(other,'street_decoration_01_26') end
        end
    elseif e.id=='tool' then dropItem(pick(self.tools),sq,e)
    elseif e.id=='vehicle1' then
        local name=ZombRand(2)==0 and 'Base.PickUpTruck' or 'Base.VanUtility'
        local v=car(self,s,e,nil,name,'ConstructionWorker',true)
        if v then
local outfit=occupant(v,'ConstructionWorker')
self:addZombiesOnVehicle(ZombRand(2,5),outfit,0,v)
self:addZombiesOnVehicle(1,'Foreman',0,v)
s:setParameter('vehicle1',v)
        end
    end
end)
run(RVSUtilityVehicle,false,function(self,s,e,sq,zone)
    local v=s:getParameter('vehicle1')
    local p=self.params
    if e.id=='vehicle1' then
        v=car(self,s,e,p.zoneName,p.scriptName,p.vehicleDistrib,true)
        if v then
local outfit=occupant(v,p.outfits)
self:addZombiesOnVehicle(ZombRand(2,5),outfit,p.femaleChance,v)
        end
    elseif e.id=='tool' and v then dropItem(pick(p.items),sq,e)
    elseif e.id=='trailer' and v then
        self:addTrailer(v,zone,sq:getChunk(),p.zoneName,p.vehicleDistrib,
ZombRand(1)==0 and 'Base.Trailer' or 'Base.TrailerCover')
    end
end)
local function secondVehicle(self,s,e)
    local v=car(self,s,e,'bad',nil,nil,false)
    if v then s:setParameter('vehicle2',damage(v,s:getParameterBoolean('east') and 'Right' or 'Left')) end
end
run(RVSTrailerCrash,false,function(self,s,e,sq,zone)
    if e.id=='vehicle2' then secondVehicle(self,s,e) return end
    if e.id~='vehicle1' then return end
    local v=car(self,s,e,nil,'Base.PickUpVan',nil,true)
    if not v then return end
    v=v:setSmashed('Front')
    local trailerType=({'Base.Trailer','Base.TrailerCover','Base.Trailer_Livestock'})[ZombRand(3)+1]
    if ZombRand(6)==0 then trailerType='Base.TrailerAdvert' end
    local trailer=self:addTrailer(v,zone,sq:getChunk(),nil,nil,trailerType)
    if trailer and ZombRand(3)==0 then
        trailer:setAngles(trailer:getAngleX(),ZombRandFloat(90,110),trailer:getAngleZ())
    end
    if ZombRand(10)<4 then self:addZombiesOnVehicle(ZombRand(2,5),nil,nil,v) end
    s:setParameter('vehicle1',v)
end)
local function animalAt(sq,kind,breed)
    if not api.scratchSquare(sq) or not kind then return end
    local def=AnimalDefinitions.getDef(kind)
    if not def or breed~='' and not def:getBreedByName(breed) then return end
    local animal=IsoAnimal.new(sq:getCell(),sq:getX(),sq:getY(),sq:getZ(),kind,breed)
    if api.isDetachedAnimal(animal) then return animal end
end
run(RVSAnimalOnRoad,false,function(self,s,e,sq)
    if e.id~='animal' then return end
    local breed=s:getParameterString('breed')
    local pair=animalTypes[breed]
    local animal=pair and animalAt(sq,pair[ZombRand(5)==0 and 2 or 1],breed)
    if animal and animal:addToWorld() then animal:randomizeAge() end
end)
local live=RVSAnimalTrailerOnRoad
live.AnimalSpawn={new=function(male,female,lo,hi)
    return {male=male,female=female,minNbOfAnimals=lo,maxNbOfAnimals=hi}
end}
live.FoodSpawn={new=function(kind,lo,hi) return {type=kind,min=lo,max=hi} end}
function live.getAnimalType()
    local list=ArrayList.new()
    for _,row in ipairs({{'bull','cow',1,2},{'ram','ewe',2,4},{'boar','sow',2,4},
        {'cockerel','hen',3,10},{'gobblers','turkeyhen',3,6},{'rabdoe','rabbuck',3,10}}) do
        list:add(live.AnimalSpawn.new(row[1],row[2],row[3],row[4]))
    end
    return list
end
function live.getFoodType()
    local list=ArrayList.new()
    list:add(live.FoodSpawn.new('AnimalFeedBag',2,5))
    list:add(live.FoodSpawn.new('HayTuft',15,50))
    list:add(live.FoodSpawn.new('GrassTuft',15,50))
    return list
end
function live:getRandomSquare(x,y,z,cell)
    cell=cell or scopes[self] or getCell()
    local sq
    for i=1,20 do
        sq=cell:getGridSquare(ZombRand(x-5,x+5),ZombRand(y-5,y+5),z)
        if sq and sq:isFree(false) then return sq end
    end
    return sq
end
function live:randomizeAnimal(animal,male)
    if not api.looseAnimal(animal) or not api.scratchCell(animal:getCell())
        or scopes[self] and scopes[self]~=animal:getCell() or animal:isDead() then return end
    if not api.placedAnimal(animal) and not animal:addToWorld() then return end
    animal:randomizeAge()
    animal:setWild(false)
    animal:setHealth(ZombRandFloat(0.5,1))
    animal:setDebugStress(ZombRandFloat(30,70))
    if ZombRand(5)==0 and animal:isFemale() and api.looseAnimal(male) and male:getCell()==animal:getCell()
        and animal:getData():getDaysSurvived()>=animal:getMinAgeForBaby() then
        animal:fertilize(male,true)
        animal:getData():setPregnancyTime(ZombRand(20,60))
        animal:getData():setFertilizedTime(ZombRand(20,60))
    end
    return animal
end
local function trailerStorage(self,v,name)
    local sq=api.previewCar(v) and v:getSquare()
    if not api.scratchSquare(sq) or scopes[self] and scopes[self]~=sq:getCell() then return end
    local part=v:getPartById(name)
    local inv=part and part:getItemContainer()
    if inv and api.isScratchContainer(inv) and inv:getParent()==v and inv:getVehiclePart()==part then return inv end
end
function live:spawnFood(v)
    local inv=trailerStorage(self,v,'TrailerAnimalFood')
    if not inv then return end
    local row=pick(live.getFoodType())
    inv:AddItems(row.type,ZombRand(row.min,row.max))
end
function live:spawnEggs(v,male,females)
    if not females or females:isEmpty() then return end
    local first=females:get(0)
    local kind=api.looseAnimal(first) and first:getAdef().eggType
    if not kind or kind=='' then return end
    local inv=trailerStorage(self,v,'TrailerAnimalEggs')
    if not inv then return end
    for i=1,ZombRand(3,10) do
        local hen=pick(females)
        if api.looseAnimal(hen) and hen:getCell()==v:getSquare():getCell() then
local egg=hen:createEgg()
if egg then egg:setFertilizedTime(ZombRand(2,20)) inv:AddItem(egg) end
        end
    end
end
function live:spawnAnimals(s,sq)
    if not api.scratchSquare(sq) or scopes[self] and scopes[self]~=sq:getCell() then return end
    local row=pick(live.getAnimalType())
    local remaining=ZombRand(row.minNbOfAnimals,row.maxNbOfAnimals)
    local family,females,breed=ArrayList.new(),ArrayList.new(),''
    local function add(kind,male)
        local target=self:getRandomSquare(sq:getX(),sq:getY(),sq:getZ(),sq:getCell())
        local animal=target and animalAt(target,kind,breed)
        if animal and self:randomizeAnimal(animal,male) then
family:add(animal)
breed=animal:getBreed():getName()
return animal
        end
    end
    local male=add(row.male)
    if male then remaining=remaining-1 end
    while remaining>0 do
        remaining=remaining-1
        local female=add(row.female,male)
        if female then
females:add(female)
if female:getData():getDaysSurvived()>=female:getMinAgeForBaby() and ZombRand(6)==0 then
    local baby=female:addBaby()
    if baby and self:randomizeAnimal(baby,nil) then family:add(baby) remaining=remaining-1 end
end
        end
    end
    local v=s:getParameter('trailer')
    if not api.previewCar(v) or not api.scratchSquare(v:getSquare()) or v:getSquare():getCell()~=sq:getCell() then return end
    local opened=ZombRand(3)==0
    if opened then
        local p=v:getPartById('TrunkDoorOpened')
        if p and p:getDoor() then p:getDoor():setOpen(true) end
    end
    for i=0,family:size()-1 do
        local a=family:get(i)
        if opened and (ZombRand(100)<=30 or not v:canAddAnimalInTrailer(a)) then
if ZombRand(10)==0 then a:setHealth(0) end
        else v:addAnimalInTrailer(a) end
    end
    self:spawnFood(v)
    self:spawnEggs(v,male,females)
end
run(live,false,function(self,s,e,sq,zone)
    if e.id=='animals' then self:spawnAnimals(s,sq)
    elseif e.id=='vehicle2' then secondVehicle(self,s,e)
    elseif e.id=='vehicle1' then
        local v=car(self,s,e,nil,'Base.PickUpVan','Rancher',true)
        if not v then return end
        v=v:setSmashed('Front')
        local name=ZombRand(2)==0 and 'Base.Trailer_Livestock' or 'Base.Trailer_Horsebox'
        local trailer=self:addTrailer(v,zone,sq:getChunk(),nil,nil,name)
        s:setParameter('vehicle1',v)
        s:setParameter('trailer',trailer)
        if ZombRand(100)<80 then self:addZombiesOnVehicle(1,'Farmer',nil,v) end
    end
end)
do
    local small={appalachian={'rabdoe','rabbuck'},cottontail={'rabdoe','rabbuck'},
        swamp={'rabdoe','rabbuck'},meleagris={'turkeyhen','gobblers'}}
    local function impact(cls)
        run(cls,true,function(self,s,e,sq)
if e.id=='vehicle1' and cls~=RVSRoadKillSmall then
    local v=car(self,s,e,'bad',nil,nil,true)
    if v then s:setParameter('vehicle1',damage(v,'Front')) end
    return
end
if e.id~='corpse' or cls~=RVSRoadKillSmall and not s:getParameter('vehicle1') then return end
local cell,x,y=sq:getCell(),e.position.x,e.position.y
if cls==RVSCarCrashCorpse then
    base.createRandomDeadBody(x,y,e.z,e.direction,false,35,30,nil,cell)
else
    local breed,kind=s:getParameterString('breed')
    if cls==RVSCarCrashDeer then
        kind,breed=ZombRand(2)==0 and 'buck' or 'doe','whitetailed'
    elseif cls==RVSRoadKillSmall then
        local pair=small[breed]
        kind=pair and pair[Rand.NextBool(2) and 2 or 1]
    else
        local pair=animalTypes[breed]
        kind=pair and pair[ZombRand(5)==0 and 2 or 1]
    end
    local tile=cell:getGridSquare(x<0 and math.ceil(x) or math.floor(x),y<0 and math.ceil(y) or math.floor(y),0)
    local animal=animalAt(tile,kind,breed)
    if not animal or not animal:addToWorld() then return end
    animal:randomizeAge()
    animal:setHealth(0)
end
self:addTrailOfBlood(x,y,e.z,e.direction,cls==RVSRoadKillSmall and 1 or 15,cell)
        end)
    end
    for _,cls in ipairs({RVSCarCrashCorpse,RVSCarCrashDeer,RVSRoadKill,RVSRoadKillSmall}) do impact(cls) end
end
do
    local sides={'Front','Rear','Left','Right'}
    local function overturned(cls,horde)
        run(cls,false,function(self,s,e,sq,zone)
if e.id~='vehicle1' then return end
local burnt=s:getParameterBoolean('burnt')
local v=self:addVehicleFlipped(zone,e.position.x,e.position.y,float(e.z+0.25),e.direction,
    burnt and 'normalburnt' or 'bad',nil,nil,nil)
if not v then return end
v:setAlarmed(false)
v=v:setSmashed(sides[ZombRand(4)+1])
for _,side in ipairs(sides) do v:setBloodIntensity(side,ZombRandFloat(horde and 0.7 or 0.3,1)) end
local outfit
if horde then outfit=occupant(v,nil) end
local list=self:addZombiesOnVehicle(ZombRand(2,4),outfit,nil,v)
if not list then return end
for i=0,list:size()-1 do
    local actor=list:get(i)
    if api.canMakeStoryBody(actor) and actor:getCell()==sq:getCell() then
        self:addBloodSplat(actor:getSquare(),ZombRand(10,20))
        if burnt then
            actor:setSkeleton(true)
            actor:getHumanVisual():setSkinTextureIndex(0)
        else
            actor:DoCorpseInventory()
            if Rand.NextBool(10) then
                actor:setFakeDead(true)
                actor:setCrawler(true)
                actor:setCanWalk(false)
                actor:setCrawlerType(1)
            end
        end
        IsoDeadBody.new(actor,false)
    end
end
if horde then self:addZombiesOnVehicle(ZombRand(12,20),nil,nil,v) end
        end)
    end
    overturned(RVSCrashHorde,true)
    overturned(RVSFlippedCrash,false)
    local function setup(self,s,e,kind,model,dist,wheel)
        local v=car(self,s,e,kind,model,dist,true)
        if not v then return end
        v:setGeneralPartCondition(float(0.7),40)
        v:setRust(0)
        local part=v:getPartById(s:getParameterBoolean(wheel) and 'TireRearRight' or 'TireRearLeft')
        return v,part
    end
    local models={'Base.CarNormal','Base.CarStationWagon','Base.CarStationWagon2','Base.SUV'}
    local function stranded(cls,model,dist)
        run(cls,false,function(self,s,e,sq)
if e.id=='vehicle1' then
    local v,part=setup(self,s,e,nil,model or models[ZombRand(#models)+1],dist,'damageRightWheel')
    if not v then return end
    if part then part:setCondition(0) end
    local gas=v:getPartById('GasTank')
    if gas then gas:setContainerContentAmount(0) end
    if cls==RVSDeadEnd then self:addZombiesOnVehicle(ZombRand(1,4),'Evacuee',nil,v)
    elseif cls==RVSPlonkies then self:addZombiesOnVehicle(1,'PlonkiesGuy',0,v)
    else self:addZombiesOnVehicle(1,Rand.NextBool(2) and 'Gaudy' or 'Classy',0,v) end
    s:setParameter('vehicle1',v)
    v:addKeyToWorld()
    return
end
local v=s:getParameter('vehicle1')
if not api.previewCar(v) or not api.scratchSquare(v:getSquare()) or v:getSquare():getCell()~=sq:getCell() then return end
if cls==RVSPlonkies then
    if e.id=='bag' then self:addItemOnGround(sq,'Base.Plonkies') end
    return
end
local item
if e.id=='bag' then
    if cls==RVSDeadEnd then item=self:getDeadEndClutterItem() else item=self:getRichJerkClutterItem() end
elseif e.id=='bag2' then item=cls==RVSDeadEnd and 'FirstAidKit' or 'Base.Briefcase_Money'
else return end
local bag=self:addItemOnGround(sq,item,false)
if bag and api.isScratchContainer(bag:getInventory()) then
    local entries=ItemPickerJava.getItemPickerContainers():get(bag:getType())
    if entries then ItemPickerJava.rollContainerItem(bag,nil,entries) end
end
self:addBloodSplat(sq,ZombRand(10,20))
        end)
    end
    stranded(RVSDeadEnd,nil,'Evacuee')
    stranded(RVSPlonkies,'StepVan_Plonkies')
    stranded(RVSRichJerk,'CarLuxury','Rich')
    run(RVSChangingTire,true,function(self,s,e,sq)
        if e.id=='vehicle1' then
local v,part=setup(self,s,e,'good',nil,nil,'removeRightWheel')
if not v then return end
if part then
    -- Dedicated servers update the mounted item and wheel parameters.
    part:setModelVisible('InflatedTirePlusWheel',false)
    part:setInventoryItem(nil)
    v:updateBulletStats()
end
self:addZombiesOnVehicle(2,nil,nil,v)
s:setParameter('vehicle1',v)
        elseif e.id=='tool1' then dropItem(ZombRand(2)==0 and 'Base.LugWrench' or 'Base.TireIron',sq,e)
        elseif e.id=='tool2' then dropItem('Base.Jack',sq,e)
        else
local v=s:getParameter('vehicle1')
if not api.previewCar(v) or not api.scratchSquare(v:getSquare()) or v:getSquare():getCell()~=sq:getCell() or not v:getScript() then return end
local kind=v:getScript():getMechanicType()
if e.id=='tire1' then
    local value=dropItem('Base.ModernTire'..kind,sq,e)
    if value then value:setItemCapacity(value:getMaxCapacity()) end
    self:addBloodSplat(sq,ZombRand(10,20))
elseif e.id=='tire2' then
    local value=dropItem('Base.OldTire'..kind,sq,e)
    if value then value:setCondition(0,false) end
end
        end
    end)
end
function RVSHerdOnRoad:randomizeVehicleStory(zone,ch)
    local cell=api.terrainCell(ch)
    if not cell or scopes[self] and scopes[self]~=cell then return end
    local breed=pick(self.getBreeds())
    local center=self:getCenterOfChunk(zone,ch)
    if not api.scratchSquare(center) or not animalTypes[breed] then return end
    local function add(kind)
        local sq=vehicle.getRandomFreeUnoccupiedSquare(self,zone,center)
        local animal=animalAt(sq,kind,breed)
        if animal and animal:addToWorld() then
animal:randomizeAge()
if ZombRand(2)==0 then animal:setStateEventDelayTimer(0) end
        end
    end
    add(animalTypes[breed][2])
    for i=1,ZombRand(1,6) do add(animalTypes[breed][1]) end
end
end
-- Region parsing only builds VM-local spawn candidates. Login placement remains host-owned.
local spawn={}
spawn.__index=spawn
SpawnPoints=spawn
function spawn.new()
    return setmetatable({spawnPoints=ArrayList.new(),spawnBuildings=ArrayList.new(),
        tempLocation=Location.new(-1,-1,-1)},spawn)
end
function spawn:init()
    self.spawnRegions={}
    self.spawnPoints:clear()
    self.spawnBuildings:clear()
end
function spawn:initSpawnRegions()
    local provider=SpawnRegionMgr
    if type(provider)~='table' then return end
    local fn=rawget(provider,'getSpawnRegions')
    if type(fn)~='function' then return end
    local ok,regions=api.protectedCall(fn)
    if ok and type(regions)=='table' then self.spawnRegions=regions end
end
local function coordinate(value)
    if type(value)~='number' then return nil end
    if value~=value then return 0 end
    return (math.modf(math.min(2147483647,math.max(-2147483648,value))))
end
local function wrap32(v) return (v+2147483648)%4294967296-2147483648 end
local function parseCoordinate(text)
    local value=text:match('^%s*([+-]?%d+)%s*$')
    local n=value and tonumber(value)
    if n and n>=-2147483648 and n<=2147483647 then return n end
end
function spawn:parseServerSpawnPoint()
    if not isServer() then return false end
    local option=getServerOptions():getOption('SpawnPoint')
    if not option or option=='' then return false end
    local sx,sy,sz=option:match('^([^,]*),([^,]*),([^,]*),*$')
    if not sx then return false end
    local x,y,z=parseCoordinate(sx),parseCoordinate(sy),parseCoordinate(sz)
    if not x or not y or not z or x==0 and y==0 then return false end
    self.spawnPoints:add(Location.new(x,y,z))
    return true
end
function spawn:parsePoint(record,map)
    local x,y,z
    local position=rawget(record,'position')
    if type(position)=='string' then
        if position:lower()~='center' or not map:getMinX() or not map:getMinY() then return end
        x=wrap32((map:getMinX()+half(map:getMaxX()-map:getMinX()))*256+ZombRand(32))
        y=wrap32((map:getMinY()+half(map:getMaxY()-map:getMinY()))*256+ZombRand(32))
        z=0
    else
        x,y=coordinate(rawget(record,'posX')),coordinate(rawget(record,'posY'))
        if not x or not y then return end
        z=coordinate(rawget(record,'posZ')) or 0
        if rawget(record,'worldX')~=nil then
local wx,wy=coordinate(rawget(record,'worldX')),coordinate(rawget(record,'worldY'))
if not wx or not wy then return end
x,y=wrap32(wx*300+x),wrap32(wy*300+y)
        end
    end
    self.tempLocation:set(x,y,z)
    for i=0,self.spawnPoints:size()-1 do
        local v=self.spawnPoints:get(i)
        if v.x==x and v.y==y and v.z==z then return end
    end
    self.spawnPoints:add(Location.new(x,y,z))
end
local function visit(owner,entries,map,fn)
    if type(entries)~='table' then return end
    for _,row in pairs(entries) do
        if type(row)=='table' then fn(owner,row,map) end
    end
end
function spawn:parseProfession(profession,map) visit(self,profession,map,self.parsePoint) end
function spawn:parseRegion(region,map) visit(self,rawget(region,'points'),map,self.parseProfession) end
function spawn:parseSpawnRegions(map) visit(self,self.spawnRegions,map,self.parseRegion) end
function spawn:initSpawnBuildings(cell)
    local grid
    if cell~=nil then
        if not api.scratchCell(cell) then return end
        grid=api.terrainGrid(cell)
        if not grid then return end
    else grid=getWorld():getMetaGrid() end
    for i=0,self.spawnPoints:size()-1 do
        local p=self.spawnPoints:get(i)
        local r=grid:getRoomAt(p.x,p.y,p.z)
        if r and r:getBuilding() then self.spawnBuildings:add(r:getBuilding()) end
    end
end
function spawn:isSpawnBuilding(def) return self.spawnBuildings:contains(def) end
function spawn:getSpawnRegions() return self.spawnRegions end
function spawn:getSpawnPoints() return self.spawnPoints end
function spawn:initServer1() self:init() self:initSpawnRegions() end
function spawn:initServer2(map)
    if self:parseServerSpawnPoint() then return end
    self:parseSpawnRegions(map)
    self:initSpawnBuildings()
end
function spawn:initSinglePlayer(map)
    self:initServer1()
    self:parseSpawnRegions(map)
    self:initSpawnBuildings()
end
spawn.instance=spawn.new()

function GameServer.isSpawnBuilding(def)
    return spawn.instance:isSpawnBuilding(def)
end
function GameServer.preventIndoorZombies(x,y,z,cell)
    if not api.scratchCell(cell) then return end
    local grid=api.terrainGrid(cell)
    local room=grid and grid:getRoomAt(x,y,z)
    if not api.detachedDefinition(room) then return end
    local def=room:getBuilding()
    if not api.detachedDefinition(def) then return end
    local all=GameServer.isSpawnBuilding(def)
    def:setAllExplored(true)
    def:setAlarmed(false)
    api.preventIndoorSpawn(cell,def)
    local zombies=cell:getZombieList()
    for i=zombies:size()-1,0,-1 do
        local zed=zombies:get(i)
        if api.isPreviewZombie(zed) and zed:getCell()==cell and (all or zed.indoorZombie) then
local square=zed:getCurrentSquare()
local at=square and square:getRoomDef()
if at and at:getBuilding()==def then
    VirtualZombieManager.instance:removeZombieFromWorld(zed)
end
        end
    end
end
local function eligible(o,def)
    if GameServer.isSpawnBuilding(def) then o.debugLine='Spawn houses are invalid' return false end
    return true
end
local function ordinaryBuilding(o,def)
    if StashSystem.isStashBuilding(def) then o.debugLine='Stash buildings are invalid' return false end
    return true
end
local function occupied(def)
    local players=getOnlinePlayers()
    for i=0,players:size()-1 do
        local sq=players:get(i):getSquare()
        if sq and sq:getBuildingDef()==def then return true end
    end
    return false
end
local function roomLimit(o,def,force)
    local sandbox=getSandboxOptions()
    if not force and sandbox:getCurrentLootedChance()<1 then return false end
    local max=sandbox:getOptionByName('MaximumLootedBuildingRooms'):getValue()
    if def:getRooms():size()<=max then return true end
    o.debugLine='Building is too large, maximum '..max..' rooms'
    return false
end
for _,kind in ipairs({RBSafehouse,RBBurnt,RBBurntFireman,RBBurntCorpse,RBOther,RBLooted}) do
    local class=kind
    function class:isValid(def,force)
        if not building.isValid(self,def,force) then return false end
        if class~=RBLooted and def:getRooms():size()>(class==RBOther and 10 or 20) then return false end
        if not eligible(self,def) or not ordinaryBuilding(self,def) then return false end
        if class==RBSafehouse and (def:getRoom('derelict') or def:getRoom('empty')) then
self.debugLine='Buildings with derelict or empty rooms as invalid'
return false
        end
        return class~=RBLooted or roomLimit(self,def,force)
    end
end
function RBPoliceSiege:isValid(def,force)
    return eligible(self,def) and def:getRooms():size()<=30 and def:getRoom('policestorage')~=nil
end
function RBHeatBreakAfternoon:isValid(def,force)
    return eligible(self,def) and def:getRoom('bank')~=nil
end
function RBTrashed:isValid(def,force)
    self.debugLine=''
    if not ordinaryBuilding(self,def) or not eligible(self,def) then return false end
    if not force then
        if def:isAllExplored() then return false end
        local chance=self:getChance(base.getSq(def.x,def.y,0))
        if ZombRand(100)>chance or occupied(def) then return false end
    end
    return roomLimit(self,def,force)
end
function RBShopLooted:isValid(def,force)
    self.debugLine=''
    if not eligible(self,def) or not ordinaryBuilding(self,def) then return false end
    local rooms=def:getRooms()
    if not rooms or rooms:size()<2 then self.debugLine='Not enough rooms' return false end
    if not self:isTimeValid(force) then return false end
    if not force and (def:isAllExplored() or ZombRand(100)>self:getChance() or occupied(def)) then return false end
    if def:isShop() then return true end
    for i=0,rooms:size()-1 do
        if self.buildingList:contains(rooms:get(i):getName()) then return true end
    end
    if roomLimit(self,def,force) then self.debugLine='Not a shop' end
    return false
end
do
    local function localSquare(self,sq)
        return api.scratchSquare(sq) and (not scopes[self] or scopes[self]==sq:getCell())
    end
    local function byCoordinate(self,x,y,z)
        local cell=scopes[self]
        if cell and api.scratchCell(cell) then return cell:getGridSquare(x,y,z) end
    end
    function base:addTileObject(target,value,dirt,sprite,stamp)
        local sq=target
        if type(target)=='number' then
sq=byCoordinate(self,target,value,dirt)
value,dirt=sprite,stamp
        end
        if not localSquare(self,sq) then return end
        local obj=value
        if type(value)=='string' then
local tile=IsoSpriteManager.instance:getNamedMap():get(value)
if not tile then return end
obj=IsoObject.getNew(sq,value,nil,false)
        elseif not api.isDetachedTileObject(obj) or obj:getObjectIndex()~=-1
or obj:getSquare() and obj:getSquare()~=sq then return end
        zone.cleanSquareForStory(sq)
        if dirt then sq:dirtStamp() end
        if isServer() then sq:transmitAddObjectToSquare(obj,-1)
        else sq:AddTileObject(obj) end
        if not sq:getObjects():contains(obj) then return end
        MapObjects.newGridSquare(sq)
        MapObjects.loadGridSquare(sq)
        return obj
    end
    function base:cleanSquareAndNeighbors(sq)
        if not localSquare(self,sq) then return end
        zone.cleanSquareForStory(sq)
        for _,name in ipairs({'S','SE','E','NE','N','NW','W','SW'}) do
local other=sq:getAdjacentSquare(IsoDirections[name])
if localSquare(self,other) then zone.cleanSquareForStory(other) end
        end
    end
    function base:dirtBomb(sq)
        if localSquare(self,sq) then self:cleanSquareAndNeighbors(sq) sq:dirtStamp() end
    end
    -- Multi-tile placements use offsets relative to the selected end tile.
    -- Each shelter roll selects a pair. Large tents share one color variant.
    local layouts={
        addTentNorthSouth={'camping_01_',false,1,0,{{0,-1,1},{0,0,0}}},
        addTentWestEast={'camping_01_',false,1,0,{{-1,0,2},{0,0,3}}},
        addMattressNorthSouth={'carpentry_02_',true,1,0,{{0,-1,79},{0,0,78}}},
        addMattressWestEast={'carpentry_02_',true,1,0,{{-1,0,76},{0,0,77}}},
        addShelterNorthSouth={'camping_03_',true,3,0,{{0,-1,5},{0,0,4},{0,-1,13},{0,0,12},{-1,0,26},{0,0,27}}},
        addShelterWestEast={'camping_03_',true,3,0,{{-1,0,2},{0,0,3},{-1,0,14},{0,0,15},{0,-1,25},{0,0,24}}},
        addTentNorthSouthNew={'camping_04_',false,1,32,{{-1,0,0},{-1,-1,1},{-1,-2,2},{-1,-3,3},{0,0,4},{0,-1,5},{0,-2,6},{0,-3,7}}},
        addTentWestEastNew={'camping_04_',false,1,32,{{-3,-1,16},{-2,-1,17},{-1,-1,18},{0,-1,19},{-3,0,20},{-2,0,21},{-1,0,22},{0,0,23}}},
    }
    for name,layout in pairs(layouts) do
        base[name]=function(self,x,y,z)
local first=layout[3]==1 and 1 or math.floor(ZombRand(layout[3]))*2+1
local variant=layout[4]==0 and 0 or math.floor(ZombRand(4))*layout[4]
local tiles=layout[5]
for i=first,layout[3]==1 and #tiles or first+1 do
    local a=tiles[i]
    self:addTileObject(x+a[1],y+a[2],z,layout[1]..(a[3]+variant),layout[2])
end
        end
    end
    for _,axis in ipairs({'NorthSouth','WestEast'}) do
        local ns=axis=='NorthSouth'
        local dx,dy=ns and 0 or 1,ns and 1 or 0
        base['addSleepingBag'..axis]=function(self,x,y,z)
local start=math.floor(ZombRand(10))*8+(ns and 3 or 0)+(ZombRand(2)==0 and 4 or 0)
self:addTileObject(x-dx,y-dy,z,'camping_02_'..start)
self:addTileObject(x,y,z,'camping_02_'..(start+(ns and -1 or 1)))
        end
        base['addRandomTent'..axis]=function(self,x,y,z)
if ZombRand(5)==0 then self['addTent'..axis](self,x-dx,y-dy,z)
else self['addTent'..axis..'New'](self,x,y,z) end
        end
        base['addSleepingBagOrTent'..axis]=function(self,x,y,z)
if ZombRand(2)==0 then self['addRandomTent'..axis](self,x,y,z)
else self['addSleepingBag'..axis](self,x+dx,y+dy,z) end
        end
        base['addRandomShelter'..axis]=function(self,x,y,z)
if ZombRand(2)==0 then self['addSleepingBagOrTent'..axis](self,x,y,z)
elseif ns then self:addShelterWestEast(x,y,z)
else self:addShelterNorthSouth(x,y,z) end
        end
    end
    local function addStation(obj,sq,def)
        local commit=api.prepareObjectEntity(obj,def,true)
        if not commit then return end
        commit()
        sq:AddSpecialObject(obj)
        if sq:getObjects():contains(obj) then obj:transmitCompleteItemToClients() end
    end
    function base:addWorkstationEntity(a,b,c,d)
        local obj,sq,def=a,b,c
        if api.scratchSquare(a) then
if not localSquare(self,a) or not b or not IsoSpriteManager.instance:getNamedMap():get(c) then return end
obj,sq,def=IsoThumpable.new(a:getCell(),a,c,false,nil),a,b
        end
        if not def or not localSquare(self,sq) or api.edgeKind(obj)~='thumpable'
or obj:getSquare()~=sq or obj:getObjectIndex()~=-1 then return end
        obj:setHealth(obj:getMaxHealth())
        obj:setBreakSound('BreakObject')
        addStation(obj,sq,def)
    end
    local drums={{'DarkGreenBarrel',50},{'LightGreenBarrel',48},{'OrangeBarrel',49},{'MetalDrum',51}}
    function base:addCharcoalBurner(sq)
        if not localSquare(self,sq) then return end
        self:dirtBomb(sq)
        local variant=drums[ZombRand(#drums)+1]
        local def=getScriptManager():getGameEntityScript('Base.Charcoal_Burner_'..variant[1])
        local sprite=IsoSpriteManager.instance:getNamedMap():get('crafted_02_'..variant[2])
        if def and sprite then addStation(IsoBarbecue.new(sq:getCell(),sq,sprite),sq,def) end
    end
    local function approved(value)
        local name,def
        if type(value)=='string' and value:find('%S') then name,def=value,getScriptManager():FindItem(value)
        elseif type(value)=='table' and api.editablePreview(value) then name,def=value:getFullType(),value:getScriptItem() end
        if not def or def:isItemType(ItemType.WEAPON) or def:isItemType(ItemType.WEAPON_PART) then return false end
        return not getSandboxOptions():getOptionByName('RemoveStoryLoot'):getValue() or ItemPickerJava.getLootModifier(name)~=0
    end
    function building:addWorldItem(name,square,x,y,z,rotation)
        if not localSquare(self,square) or not approved(name) then return end
        local surface=type(x)~='number'
        if surface and not square:hasAdjacentCanStandSquare() then return end
        local item=InventoryItemFactory.CreateItem(name)
        if not item or not api.editablePreview(item) then return end
        item:setAutoAge()
        if surface then
local obj=x
if obj and obj:getSquare()~=square then return end
if y then item:randomizeWorldZRotation() end
z=obj and float(obj:getSurfaceOffsetNoTable()/96) or 0
x,y=ZombRandFloat(0.3,0.9),ZombRandFloat(0.3,0.9)
        else
if type(rotation)=='boolean' then rotation=rotation and ZombRand(360) or 0 end
item:setWorldZRotation(rotation or 0)
if item.food and item:hasTag(ItemTag.SPAWN_COOKED) then api.prepareCookedStoryFood(item) end
if not api.editablePreview(item) then return end
if item:hasTag(ItemTag.SHOW_CONDITION) or item.hasSharpness and item:hasSharpness() then
    item:randomizeGeneralCondition()
end
item:unsealIfNotFull()
if item:IsInventoryContainer() then item:getItemContainer():setExplored(true) end
        end
        return ItemSpawner.spawnItem(item,square,x,y,z)
    end
    function building.trySpawnStoryItem(a,b,c,d,...)
        if scopes[a]~=nil and type(b)=='string' and api.scratchSquare(c) and type(d)~='number' then
-- This overload uses the requested type as a loot filter only.
if approved(b) then return a:addWorldItem('PlasticFork',c,d) end
return
        end
        return base.trySpawnStoryItem(a,b,c,d,...)
    end
    function building.setWorldRotation(item,x,y,z)
        if not api.editablePreview(item) then return end
        local drop=item:getWorldItem()
        if drop and not api.scratchSquare(drop:getSquare()) then return end
        item:setWorldXRotation(float(x))
        item:setWorldYRotation(float(y))
        item:setWorldZRotation(float(z))
        if isServer() and drop then drop:transmitCompleteItemToClients() end
    end
    local function placeItem(value,target,x,y,z,fill)
        if not target or not approved(value) then return end
        if api.isScratchContainer(target) then return target:addItem(value) end
        if api.scratchSquare(target) then return ItemSpawner.spawnItem(value,target,x,y,z,fill) end
        if api.isDetachedTileObject(target) and api.scratchSquare(target:getSquare()) and target:getObjectIndex()>=0 then
return target:spawnItemToObjectSurface(value,x)
        end
    end
    function base.trySpawnStoryItem(a,b,c,d,e,f,g)
        if scopes[a]~=nil or a==base then return placeItem(b,c,d,e,f,g) end
        return placeItem(a,b,c,d,e,f)
    end
    function base:addItemToObjectSurface(value,obj) return placeItem(value,obj,false) end
    local function ground(square,value,fill)
        if not api.scratchSquare(square) or not approved(value) then return end
        return ItemSpawner.spawnItem(value,square,ZombRandFloat(0.2,0.8),ZombRandFloat(0.2,0.8),0,fill)
    end
    function base:addItemOnGround(square,value,fill)
        if localSquare(self,square) then return ground(square,value,fill~=false) end
    end
    function base:addItemOnGroundNoLoot(square,value)
        if localSquare(self,square) then return ground(square,value,false) end
    end
    function base.addItemOnGroundStatic(square,value) return ground(square,value) end
    function base:addRandomItemOnGround(square,types)
        if localSquare(self,square) and not types:isEmpty() then
return self:addItemOnGround(square,types:get(ZombRand(types:size())))
        end
    end
    function base:addRandomItemsOnGround(room,types,count)
        assert(count<=65536,'too many story drops')
        for _=1,count do
local square=base.getRandomSpawnSquare(room)
if type(types)=='string' then self:addItemOnGround(square,types)
else self:addRandomItemOnGround(square,types) end
        end
    end
    function base:trashSquare(sq)
        if not localSquare(self,sq) then return end
        local room=sq:getRoomDef()
        if room and room:isKidsRoom() then return end
        local roll=math.floor(ZombRand(51))
        local obj=IsoObject.new(sq:getCell(),sq,'trash_01_'..(roll>12 and roll+12 or roll))
        sq:getObjects():add(obj)
        sq:RecalcProperties()
        if isServer() then obj:transmitCompleteItemToClients() end
    end
    function base:isValidGraffSquare(sq,north,recursive)
        if not sq or not sq:hasRoomDef() or sq:getRoomDef():isKidsRoom() or sq:isOutside() or sq:getObjects():size()>2 then return false end
        local f,p=IsoFlagType,sq:getProperties()
        local dir=north and GridSquareEdgeFacingDirection.NORTH_SOUTH or GridSquareEdgeFacingDirection.EAST_WEST
        if not p:has(north and f.WallN or f.WallW) or not p:has(north and f.WallNTrans or f.WallWTrans)
or sq:has(north and f.HoppableN or f.HoppableW) or p:has(north and f.DoorWallN or f.DoorWallW)
or p:has(north and f.WindowN or f.WindowW) or not sq:getWall(north) or sq:getDoor(dir) or sq:getWindow(dir)
or recursive and sq:getWall(not north) then return false end
        return not recursive or self:isValidGraffSquare(sq:getAdjacentSquare(north and IsoDirections.W or IsoDirections.S),north,false)
    end
    local marks={{10,85,86},{103}}
    function base:graffSquare(sq,sprite,north)
        if type(sprite)=='boolean' then north,sprite=sprite,nil end
        if not localSquare(self,sq) then return end
        if not sprite then
local options=marks[north and 2 or 1]
sprite='overlay_graffiti_wall_01_'..options[ZombRand(#options)+1]
        end
        if sprite=='overlay_graffiti_wall_01_40' or sprite=='overlay_graffiti_wall_01_85' then sq=sq:getAdjacentSquare(IsoDirections.S) end
        if not localSquare(self,sq) then return end
        local spr=IsoSpriteManager.instance:getNamedMap():get(sprite)
        local props=spr and spr:getProperties()
        if props and props:has(IsoFlagType.WallOverlay) and props:has(north and IsoFlagType.attachedN or IsoFlagType.attachedW) then
local wall=sq:getWall(north)
if api.isDetachedTileObject(wall) then
    if not wall.attachedAnimSprite then wall.attachedAnimSprite=ArrayList.new() end
    wall.attachedAnimSprite:add(IsoSpriteInstance.get(spr))
end
        end
        sq:RecalcAllWithNeighbours(true)
    end
end
do
    local function pool(text)
        return function()
local list=ArrayList.new()
for word in text:gmatch('%S+') do list:add(word) end
return list
        end
    end
    RZSAttachedAnimal.getBreeds=pool('angus simmental holstein landrace largeblack suffolk rambouillet friesian')
    RZSEscapedAnimal.getBreeds=pool('rhodeisland leghorn angus simmental holstein landrace largeblack suffolk rambouillet friesian')
    RZSEscapedHerd.getBreeds=pool('rhodeisland leghorn angus simmental holstein landrace largeblack suffolk rambouillet friesian')
    RZSFishingTrip.getFishes=pool('Base.BlueCatfish Base.ChannelCatfish Base.FlatheadCatfish Base.LargemouthBass Base.SmallmouthBass Base.WhiteBass Base.StripedBass Base.SpottedBass Base.YellowPerch Base.WhiteCrappie Base.BlackCrappie Base.BaitFish')
    RZSForestCamp.getCoolerClutter=pool('Base.Pop Base.Pop2 Base.BeefJerky Base.Ham Base.WaterBottle Base.BeerCan Base.BeerCan Base.BeerCan Base.BeerCan Base.Smore Base.WineBox Base.Marshmallows Base.HotdogPack Base.BunsHotdog')
    RZSForestCamp.getFireClutter=pool('Base.WaterPotRice Base.Pot Base.WaterSaucepanRice Base.WaterSaucepanPasta Base.PotOfStew')
    RZSHermitCamp.getFireClutter=pool('Base.WaterPot Base.PotForged Base.PotOfStew Base.OpenBeans Base.DogfoodOpen Base.PanForged Base.PotForged Base.PanForged')
    RZSRockerParty.getBagClutter=pool('Base.Whiskey Base.BeerCan Base.BeerBottle Base.CigaretteSingle Base.LighterDisposable Base.CigaretteRollingPapers')
    RZSSadCamp.getOutfits=pool('Evacuee Retiree Student Generic01 Generic02 Generic03 Generic04 Generic05')
    RZSVanCamp.getBriefcaseClutter=pool('Base.HottieZ Base.Socks_Ankle_Black Base.Boxers_White Base.Whiskey Base.BeerCan Base.BeerBottle Base.BeefJerky Base.TVDinner Base.BeefJerky Base.Hotdog Base.Burger Base.BaloneySlice Base.Mustard Base.Coffee2 Base.Suit_Jacket Base.Suit_JacketTINT Base.Trousers_Suit Base.Tie_Full Base.ToiletPaper Base.Shirt_FormalWhite_ShortSleeve Base.Shirt_FormalWhite Base.Paperwork Base.Paperback_SelfHelp Base.PokerChips')
    RZSHillbillyHoedown.getBagClutter=pool('Base.Whiskey Base.BeerCan Base.BeerBottle Base.CigaretteSingle Base.Matches Base.ChickenFried')
    local families={
        rhodeisland={'hen','cockerel'},
        leghorn={'hen','cockerel'},
        angus={'cow','bull'},
        simmental={'cow','bull'},
        holstein={'cow','bull'},
        landrace={'sow','boar'},
        largeblack={'sow','boar'},
        suffolk={'ewe','ram'},
        rambouillet={'ewe','ram'},
        friesian={'ewe','ram'}
    }
    local function install(class,run)
        function class:randomizeZoneStory(z)
local cell=api.terrainOwner(api.definitionGrid(z))
if not cell or scopes[self] and scopes[self]~=cell then return end
local prior=scopes[self]
scopes[self]=cell
local ok,err=api.protectedCall(run,self,z,cell)
scopes[self]=prior
if not ok then error(err,0) end
        end
    end
    local function cleanup(list,remove)
        for i=list:size()-1,0,-1 do
if i<list:size() then remove(list:get(i)) end
        end
    end
    function zone:cleanAreaForStory(selected,z)
        local cell=api.terrainOwner(api.definitionGrid(z))
        if not cell or scopes[self] and scopes[self]~=cell then return end
        local x1,y1,x2,y2=bounds(selected,z.pickedXForZoneStory,z.pickedYForZoneStory,1)
        assert((x2-x1)*(y2-y1)<=65536 and x2-x1<=8192 and y2-y1<=8192,'story area too large')
        for x=x1,x2-1 do for y=y1,y2-1 do
local sq=cell:getGridSquare(x,y,z.z)
if api.scratchSquare(sq) then
    sq:removeBlood(false,false)
    cleanup(sq:getObjects(),function(obj)
        local sprite=obj:getSprite()
        if not sprite or obj==sq:getFloor() then return end
        local name,props=sprite:getName(),sprite:getProperties()
        if name and name:find('vegetation',1,true) or props and props:get('tree')~=nil then
            sq:RemoveTileObject(obj)
        end
    end)
    cleanup(sq:getSpecialObjects(),function(obj) sq:RemoveTileObject(obj) end)
    cleanup(sq:getStaticMovingObjects(),function(obj)
        if api.isPreviewBody(obj) or api.isPreviewAnimalBody(obj) then sq:removeCorpse(obj,false) end
    end)
    sq:RecalcProperties()
    sq:RecalcAllWithNeighbours(true)
end
        end end
    end
    local function center(z) return api.scopedSquare(z,z.pickedXForZoneStory,z.pickedYForZoneStory,z.z) end
    local function pickAnimal(self,z,herd)
        local breeds=self.getBreeds()
        local breed=breeds:get(ZombRand(breeds:size()))
        local types=families[breed]
        return breed,types[(herd or ZombRand(5)==0) and 2 or 1],types[1]
    end
    local function addAnimal(sq,kind,breed)
        if not api.scratchSquare(sq) then return end
        local animal=IsoAnimal.new(sq:getCell(),sq:getX(),sq:getY(),sq:getZ(),kind,breed)
        if not animal or not api.isDetachedAnimal(animal) or not animal:addToWorld() then return end
        animal:randomizeAge()
        return animal
    end
    install(RZSAttachedAnimal,function(self,z)
        local breed,kind=pickAnimal(self,z,false)
        local target=zone.getRandomExtraFreeUnoccupiedSquare(self,z)
        local anchor=zone.getRandomExtraFreeUnoccupiedSquare(self,z)
        if target and anchor then
local animal=addAnimal(target,kind,breed)
if animal then
    local stake=self:addTileObject(anchor,'location_community_cemetary_01_31')
    if stake then animal:getData():setAttachedTree(stake) end
end
        end
    end)
    install(RZSEscapedAnimal,function(self,z)
        local breed,kind=pickAnimal(self,z,false)
        local animal=addAnimal(zone.getRandomExtraFreeUnoccupiedSquare(self,z),kind,breed)
        if animal and ZombRand(3)==0 then animal:setStateEventDelayTimer(0) end
    end)
    install(RZSEscapedHerd,function(self,z)
        local breed,male,female=pickAnimal(self,z,true)
        if not addAnimal(zone.getRandomExtraFreeUnoccupiedSquare(self,z),male,breed) then return end
        for _=1,ZombRand(1,6) do
local a=addAnimal(zone.getRandomExtraFreeUnoccupiedSquare(self,z),female,breed)
if not a then return end
if ZombRand(2)==0 then a:setStateEventDelayTimer(0) end
        end
    end)
    local dumps={'crafted_01_32','industry_01_22','industry_01_23','location_military_generic_01_6',
        'location_military_generic_01_7','location_military_generic_01_14','location_military_generic_01_15','construction_01_5'}
    install(RZSWasteDump,function(self,z)
        self:cleanAreaForStory(self,z)
        for _=1,ZombRand(6,14) do
local sq=self:getRandomExtraFreeSquare(self,z)
if sq then self:addTileObject(sq,dumps[ZombRand(8)+1],true) end
        end
    end)
    install(RZSWaterPump,function(self,z)
        self:cleanAreaForStory(self,z)
        local sq=center(z)
        if not sq then return end
        self:dirtBomb(sq)
        self:addTileObject(sq,'camping_01_6'..math.floor(4+ZombRand(4)))
        if ZombRand(2)==0 then self:addItemOnGround(sq,'Base.MetalCup')
        elseif ZombRand(2)==0 then self:addItemOnGround(sq,'Base.Bucket')
        elseif ZombRand(2)==0 then self:addItemOnGround(sq,'Base.BucketWood') end
    end)
    local drinks={'Base.BeerCan','Base.BeerBottle','Base.BeerCanEmpty','Base.BeerEmpty'}
    install(RZSMusicFest,function(self,z)
        for _=1,ZombRand(20,50) do
local id=ZombRand(4)+1
self:addItemOnGround(self:getRandomFreeSquareFullZone(self,z),drinks[id])
        end
    end)
    install(RZSNastyMattress,function(self,z)
        self:cleanAreaForStory(self,z)
        local across=ZombRand(2)==0
        local x,y=z.pickedXForZoneStory+ZombRand(-1,2),z.pickedYForZoneStory+ZombRand(-1,2)
        if across then self:addMattressWestEast(x-3,y,z.z)
        else self:addMattressNorthSouth(x,y-3,z.z) end
        for _=1,ZombRand(3,7) do
self:addItemOnGround(self:getRandomExtraFreeSquare(self,z),self:getNastyMattressClutterItem())
        end
    end)
    function base:addCampfire(sq)
        if not api.scratchSquare(sq) or scopes[self] and scopes[self]~=sq:getCell() then return end
        sq:dirtStamp()
        self:addTileObject(sq,'camping_01_6',true)
    end
    for name,tile in pairs({addSimpleCookingPit='camping_03_16',addCookingPit='camping_03_19',addBrazier='crafted_02_42'}) do
        base[name]=function(self,sq)
if not api.scratchSquare(sq) or scopes[self] and scopes[self]~=sq:getCell() then return end
local sprite=IsoSpriteManager.instance:getNamedMap():get(tile)
if not sprite then return end
sq:dirtStamp()
self:addTileObject(sq,IsoFireplace.new(sq:getCell(),sq,sprite),true)
        end
    end
    local simple={base.addCampfire,base.addSimpleCookingPit}
    local all={base.addCampfire,base.addSimpleCookingPit,base.addCookingPit}
    local camp={base.addCampfire,base.addCookingPit}
    function base:addSimpleFire(sq) simple[ZombRand(2)+1](self,sq) end
    function base:addRandomFirepit(sq) all[ZombRand(3)+1](self,sq) end
    function base:addCampfireOrPit(sq) camp[ZombRand(2)+1](self,sq) end
    local function cookware() return ZombRand(2)==0 and 'Base.PanForged' or 'Base.PotForged' end
    install(RZSOldFirepit,function(self,z)
        self:cleanAreaForStory(self,z)
        local sq=center(z)
        if not sq then return end
        self:cleanSquareAndNeighbors(sq)
        self:addRandomFirepit(sq)
        local adj=sq:getRandomAdjacent()
        if adj and ZombRand(2)==0 then self:addItemOnGround(adj,'Base.TinCanEmpty') end
        if ZombRand(2)~=0 then
adj=sq:getRandomAdjacent()
if adj then self:addItemOnGround(adj,cookware()) end
        end
    end)
    install(RZSOldShelter,function(self,z)
        local sq=center(z)
        self:cleanAreaForStory(self,z)
        local fire=ZombRand(2)==0
        if fire and sq then self:cleanSquareAndNeighbors(sq) self:addSimpleFire(sq) end
        local x,y=z.pickedXForZoneStory+ZombRand(0,1),z.pickedYForZoneStory+ZombRand(0,1)
        if ZombRand(2)==0 then self:addRandomShelterWestEast(x-2,y,z.z)
        else self:addRandomShelterNorthSouth(x,y-2,z.z) end
        if ZombRand(4)~=0 then
if ZombRand(2)==0 then self:addItemOnGround(sq,'Base.TinCanEmpty') end
if fire and ZombRand(2)==0 then self:addItemOnGround(sq,cookware()) end
if ZombRand(3)~=0 then self:addItemOnGround(self:getRandomFreeSquare(self,z),self:getOldShelterClutterItem()) end
        end
    end)
end
do
    local weighted={}
    WeightedList=weighted
    local listMT={__index=weighted,__metatable=false}
    function weighted.new()
        return setmetatable({list=ArrayList.new(),weight=ArrayList.new(),totalChance=0},listMT)
    end
    function weighted:add(obj,n)
        assert(type(n)=='number' and n%1==0 and n>=-2147483648 and n<=2147483647,'invalid weight')
        self.list:add(obj)
        self.weight:add(n)
        self.totalChance=self.totalChance+n
        return self
    end
    function weighted:isEmpty() return self.list:isEmpty() end
    function weighted:getRandom()
        local roll=ZombRand(self.totalChance)
        local sum=0
        for i=0,self.list:size()-1 do
sum=sum+self.weight:get(i)
if roll<sum then return self.list:get(i) end
        end
        error('no weighted entry available')
    end
    local tables=setmetatable({ALL_STORIES=weighted.new(),tableObjects=ArrayList.new()},{__index=building})
    RBTableStoryBase=tables
    local catalog={
        {'RBTSBreakfast',10,'livingroom kitchen hall',true,true},
        {'RBTSDinner',10,'livingroom kitchen hall',true,true},
        {'RBTSSoup',10,'livingroom kitchen hall',true,true},
        {'RBTSSewing',5,'livingroom kitchen bedroom hall',false,false},
        {'RBTSElectronics',5,'livingroom kitchen bedroom hall',false,false},
        {'RBTSFoodPreparation',8,'livingroom kitchen hall',false,true},
        {'RBTSButcher',3,'livingroom kitchen hall',false,true},
        {'RBTSSandwich',10,'livingroom kitchen hall',false,true},
        {'RBTSDrink',7,'livingroom kitchen hall',false,false},
    }
    function tables.new(cell)
        local obj=setmetatable(building.new(cell),{__index=tables})
        obj.rooms,obj.need2Tables,obj.ignoreAgainstWall,obj.westTable=ArrayList.new(),false,false,false
        return obj
    end
    for _,row in ipairs(catalog) do
        local class=setmetatable({},{__index=tables})
        function class.new(cell)
local story=setmetatable(tables.new(cell),{__index=class})
for room in row[3]:gmatch('%S+') do story.rooms:add(room) end
story.need2Tables,story.ignoreAgainstWall=row[4],row[5]
if row[1]=='RBTSDinner' then
    story.hasPlate,story.foodType,story.foodCooked=true,'Base.Chicken',true
end
return story
        end
        row.class=class
        _G[row[1]]=class
    end
    function tables.initStories()
        local list=tables.ALL_STORIES
        if list:isEmpty() then
for _,entry in ipairs(catalog) do list:add(entry.class.new(),entry[2]) end
        end
    end
    function tables.getRandomStory(obj)
        if isServer() then tables.initStories() end
        return tables.ALL_STORIES:getRandom()
    end
    function tables:checkForTable(sq,first,related)
        if not sq or sq:isSomethingTo(first:getSquare()) then return end
        local list=sq:getObjects()
        for i=0,list:size()-1 do
local o=list:get(i)
local p=o and o:getProperties()
if o~=first and (related:isEmpty() or related:contains(o)) and p and p:isTable()
    and not o:getContainer() then return o end
        end
    end
    function tables:getSecondTable(first)
        self.westTable=true
        local sq=first:getSquare()
        if not sq or self.ignoreAgainstWall and sq:getWallFull() then return end
        local linked=first:getSpriteGridObjects(tables.tableObjects,false)
        for _,dir in ipairs({IsoDirections.W,IsoDirections.E,IsoDirections.N,IsoDirections.S}) do
if dir==IsoDirections.N then self.westTable=false end
local other=sq:getAdjacentSquare(dir)
local found=self:checkForTable(other,first,linked)
if found then
    if self.ignoreAgainstWall and other:getWallFull() then return end
    return found
end
        end
    end
    function tables:initTables(first)
        self.table1,self.table2=first,self:getSecondTable(first)
    end
    function tables:isValid(sq,force)
        if force then return true end
        if not sq then return false end
        local room=sq:getRoom()
        if self.rooms and room and not self.rooms:contains(room:getName()) then return false end
        if self.need2Tables and not self.table2 then return false end
        return not self.ignoreAgainstWall or not sq:getWallFull()
    end
    basic.tablesDone,basic.doneTable=ArrayList.new(),false
    function RBBasic:checkForTable(square,first)
        local done=self.tablesDone
        if not square or done:contains(first) then return end
        local list=square:getObjects()
        for i=0,list:size()-1 do
local obj=list:get(i)
local p=obj and obj:getProperties()
if obj~=first and not done:contains(obj) and p and p:isTable() and p:getSurface()==34
    and not obj:getContainer() then return obj end
        end
    end
    function RBBasic:checkForTableSpawn(def,first)
        local square=first:getSquare()
        if not api.scratchSquare(square) or not square:getRoom() or ZombRand(10)~=0 then return end
        local selected=tables.getRandomStory(first)
        selected:initTables(first)
        if selected:isValid(square,false) and selected.randomizeBuilding then
selected:randomizeBuilding(def)
self.doneTable=true
        end
    end
    basic.checkForTable,basic.checkForTableSpawn=RBBasic.checkForTable,RBBasic.checkForTableSpawn
    -- Rows encode table index, surface x/y and optional rotation bounds.
    -- Both leaves use the first table's height for a continuous setting.
    local settings={
        RBTSBreakfast={
{{1,0.6875,0.7437},{1,0.3359,0.8765,260,275},{1,0.6719,0.4531},{1,0.375,0.2656,75,95},{2,0.6484,0.7353},{2,0.8468,0.7906,260,275},{2,0.5859,0.3941},{2,0.7965,0.2343,75,95},{2,0.3281,0.6406,0,360},{1,0.96,0.694,0,360},{2,0.6328,0.6484,0,360}},
{{1,0.906,0.718},{1,0.945,0.336,165,185},{1,0.406,0.562},{1,0.265,0.299,0,15},{2,0.929,0.726},{2,0.976,0.46,165,185},{2,0.382,0.78},{2,0.273,0.82,0,15},{2,0.7,0.273,0,360},{2,0.648,0.539,0,360},{1,0.703,0.765,0,360}},
        },
        RBTSSoup={
{{1,0.6875,0.8437},{1,0.3359,0.9765,260,275},{1,0.6719,0.4531},{1,0.375,0.2656,75,95},{2,0.6484,0.8353},{2,0.8468,0.8906,260,275},{2,0.5859,0.3941},{2,0.7965,0.2343,75,95},{2,0.289,0.585},{2,0.132,0.835,0,35},{1,0.992,0.726}},
{{1,0.906,0.718},{1,0.945,0.336,165,185},{1,0.406,0.562},{1,0.265,0.299,0,15},{2,0.929,0.726},{2,0.976,0.46,165,185},{2,0.382,0.78},{2,0.273,0.82,0,15},{2,0.679,0.289},{2,0.937,0.187,85,110},{1,0.679,0.882}},
        },
        RBTSDrink={
{{1,0.539,0.742,0,360},{1,0.734,0.797,0,360},{1,0.554,0.57,0,360},{1,0.695,0.336,0,360},{1,0.875,0.687,0,360},{1,0.476,0.273,0,360},{1,0.843,0.531,0,360},{1,0.87,0.86,0,360},{1,0.406,0.843,0,360},{1,0.578,0.953,0,360}},
        },
        RBTSElectronics={
{{1,0.36,0.789},{1,0.71,0.82},{1,0.36,0.421},{1,0.695,0.43}},
        },
        RBTSSewing={
{{1,0.476,0.767},{1,0.656,0.775},{1,0.437,0.469},{1,0.835,0.476,75,95},{1,0.945,0.586,75,95},{1,0.899,0.914,75,95},{1,0.945,0.586,75,95},{1,0.531,0.625},{1,0.687,0.687},{1,0.633,0.96},{1,0.875,0.91,1}},
        },
    }
    local function setAt(self,layout,index,item,spawn)
        local pos=layout[index]
        local table1=self.table1
        local source=pos[1]==1 and table1 or self.table2
        local square=source and source:getSquare()
        if not api.scratchSquare(square) or not table1 or square:getCell()~=table1:getCell() then return end
        local height=float(table1:getSurfaceOffsetNoTable()/96)
        if spawn then return base.trySpawnStoryItem(item,square,float(pos[2]),float(pos[3]),height) end
        local rotation=pos[5] and ZombRand(pos[4],pos[5]) or pos[4] or 0
        return self:addWorldItem(item,square,float(pos[2]),float(pos[3]),height,rotation)
    end
    function RBTSBreakfast:getBowlOrMug()
        return ZombRand(2)==0 and ZombRand(4)~=0 and 'Base.CerealBowl' or 'Base.Bowl'
    end
    local function meals(self,breakfast)
        if not self.table1 or not self.table2 then return end
        local layout=(breakfast and settings.RBTSBreakfast or settings.RBTSSoup)[self.westTable and 1 or 2]
        for i=1,4 do
if i<=2 or ZombRand(100)<(i==3 and 70 or 50) then
    local food
    if breakfast then food=self:getBowlOrMug()
    else food=ZombRand(2)==0 and 'Base.SoupBowl' or 'Base.Bowl' end
    setAt(self,layout,i*2-1,food,breakfast and self.westTable and i==1)
    if ZombRand(3)==0 then setAt(self,layout,i*2,'Base.Spoon') end
end
        end
        if breakfast then
setAt(self,layout,9,'Base.Cereal')
setAt(self,layout,10,'Base.Milk')
local fruit={'Base.Orange','Base.Banana','Base.Apple','Base.Coffee2'}
setAt(self,layout,11,fruit[ZombRand(4)+1])
        else
setAt(self,layout,9,ZombRand(2)==0 and 'Base.PotOfSoup' or 'Base.PotOfStew')
setAt(self,layout,10,'Base.Spoon')
if ZombRand(3)==0 then setAt(self,layout,11,'Base.Salad') end
        end
    end
    function RBTSBreakfast:randomizeBuilding(def) meals(self,true) end
    function RBTSSoup:randomizeBuilding(def) meals(self,false) end
    local foods={'Chicken','PorkChop','Steak','Salmon','Pizza','MuttonChop','FishFillet'}
    function RBTSDinner:generateFood()
        self.foodCooked=true
        self.hasPlate=ZombRand(4)~=0
        if not self.hasPlate then self.foodType='Base.TVDinner' return end
        self.plate=self.plate or 'Base.Plate'
        self.foodType='Base.'..foods[ZombRand(#foods)+1]
    end
    function RBTSDrink:getDrink() return 'Base.PlasticCup' end
    function RBTSDrink:randomizeBuilding(def)
        local layout=settings.RBTSDrink[1]
        setAt(self,layout,1,self:getDrink())
        for i=2,6 do
if ZombRand(70)<100 then setAt(self,layout,i,self:getDrink()) end
        end
        setAt(self,layout,7,'Base.PlasticCup')
        if ZombRand(3)==0 then
local chips={'Crisps2','Crisps3','Crisps4','Crisps'}
setAt(self,layout,8,'Base.'..chips[ZombRand(4)+1])
        end
        for i=9,10 do if ZombRand(70)<100 then setAt(self,layout,i,'Base.CigaretteSingle') end end
    end
    local devices={'Torch','Remote','VideoGame','CordlessPhone','Headphones','HairDryer','HomeAlarm','CDplayer'}
    function RBTSElectronics:randomizeBuilding(def)
        local layout=settings.RBTSElectronics[1]
        local mags={2,3,5,1}
        setAt(self,layout,1,'Base.ElectronicsMag'..mags[ZombRand(4)+1])
        setAt(self,layout,2,'Base.ElectronicsScrap')
        setAt(self,layout,3,'Base.Screwdriver')
        setAt(self,layout,4,'Base.'..devices[ZombRand(8)+1])
    end
    local jumpers={'TankTopDiamondTINT','PoloNeck','VNeck','RoundNeck'}
    function RBTSSewing:randomizeBuilding(def)
        local layout=settings.RBTSSewing[1]
        if ZombRand(2)==0 then
for i=1,3 do
    if i<3 or ZombRand(3)==0 then
        setAt(self,layout,i,ZombRand(2)==0 and 'Base.Socks_Ankle' or 'Base.Socks_Long')
    end
end
setAt(self,layout,4,'Base.SewingKit')
for i,name in ipairs({'Scissors','Thread','Needle'}) do
    if ZombRand(2)==0 then setAt(self,layout,i+4,'Base.'..name) end
end
        else
local jumper='Base.Jumper_'..jumpers[ZombRand(4)+1]
setAt(self,layout,8,'Base.KnittingNeedles')
setAt(self,layout,9,jumper)
setAt(self,layout,10,'Base.Yarn')
setAt(self,layout,11,'Base.RippedSheets')
        end
    end
end
do
local function visit(sq,fn)
    if not api.scratchSquare(sq) then return end
    local objects=sq:getObjects()
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        if api.isDetachedTileObject(obj) and obj:getSquare()==sq and fn(obj,objects:size()) then return end
    end
end
local function visitRoom(self,def,fn)
    local cell=api.terrainOwner(api.definitionGrid(def))
    if not cell or scopes[self] and scopes[self]~=cell then return end
    for _,sq in ipairs(api.scopedBox(def,def.x-1,def.y-1,def.x2+1,def.y2+1,-32,30)) do
        if api.scratchSquare(sq) and sq:getCell()==cell and self:roomValid(sq) then fn(sq) end
    end
end
local function bed(obj)
    local p=obj:getProperties()
    return p and p:get('BedType')~=nil
end
local function eligible(obj,kind)
    local container=obj:getContainer()
    if kind=='*' then return container~=nil end
    return not bed(obj) and (not container or container:getType()==kind)
end
local function scatter(sq,obj,item)
    base.trySpawnStoryItem(item,sq,ZombRandFloat(0.4,0.8),ZombRandFloat(0.4,0.8),float(obj:getSurfaceOffsetNoTable()/96))
end
-- Object budget, container rule and independent first and repeat rolls differ by room.
local surfaces={
    NolansOffice={first=80,again=50,count=2,draw=base.getOfficeCarDealerClutterItem,kind='desk',pair=false},
    Cafe={first=40,again=40,count=1,draw=base.getCafeClutterItem,kind='desk',pair=true},
    Gigamart={first=30,again=40,count=1,draw=base.getGigamartClutterItem,kind='*',pair=true},
    Grocery={first=20,again=40,count=1,draw=base.getGroceryClutterItem,kind='*',pair=true},
    Judge={first=80,again=50,count=2,draw=base.getJudgeClutterItem,kind='desk',pair=false},
    Twiggy={first=50,again=30,count=1,draw=base.getTwiggyClutterItem,kind='counter',pair=false},
    Woodcraft={first=80,again=50,count=2,draw=base.getWoodcraftClutterItem,kind='desk',pair=false},
}
for room,rule in pairs(surfaces) do
    local name='do'..room..'Stuff'
    RBBasic[name]=function(a,b)
        local sq=b or a
        visit(sq,function(obj)
if not obj:isTableSurface() then return end
if room=='Cafe' and ZombRand(3)==0 then scatter(sq,obj,'MugWhite') end
if ZombRand(100)<rule.first and (not rule.pair or sq:getObjects():size()==2) and eligible(obj,rule.kind) then
    scatter(sq,obj,rule.draw(basic))
    if ZombRand(100)<rule.again then
        for i=1,rule.count do scatter(sq,obj,rule.draw(basic)) end
    end
end
        end)
    end
    basic[name]=RBBasic[name]
end
local deskItems={'OfficePen','OfficePaperwork','OfficeOther','OfficeTreat'}
function RBBasic.doOfficeStuff(a,b)
    local sq=b or a
    visit(sq,function(obj,count)
        if obj:isTableSurface() and ZombRand(2)==0 and count==2 and eligible(obj,'desk') then
for i,label in ipairs(deskItems) do
    if ZombRand(100)<(i==4 and 20 or 66) then scatter(sq,obj,base['get'..label..'ClutterItem'](basic)) end
end
        end
    end)
end
function RBBasic.doGeneralRoom(sq,clutter,entries)
    if sq==RBBasic or scopes[sq]~=nil then sq,clutter=clutter,entries end
    visit(sq,function(obj,count)
        if obj:isTableSurface() and count<=3 and ZombRand(3)==0 then
base.trySpawnStoryItem(base.getClutterItem(clutter),obj,true)
        end
    end)
end
function RBBasic:doLivingRoomStuff(sq,clutter)
    if not api.scratchSquare(sq) or not sq:hasAdjacentCanStandSquare() then return end
    local selected
    visit(sq,function(obj)
        if instanceof(obj,'IsoRadio') or instanceof(obj,'IsoTelevision') then selected=nil return true end
        local height=obj:getSurfaceOffsetNoTable()
        if not bed(obj) and height>0 and height<30 and ZombRand(5)==0 then selected=obj end
    end)
    if selected then base.trySpawnStoryItem(base.getClutterItem(clutter or base.getLivingroomClutter()),selected,true) end
end
function RBBasic:getFacing(sprite)
    if sprite then return sprite:getFacing() end
end
RBDorm.getFacing=RBBasic.getFacing
basic.getFacing,basic.doLivingRoomStuff=RBBasic.getFacing,RBBasic.doLivingRoomStuff
basic.doOfficeStuff,basic.doGeneralRoom=RBBasic.doOfficeStuff,RBBasic.doGeneralRoom
function RBCafe:randomizeBuilding(def) visitRoom(self,def,RBBasic.doCafeStuff) end
function RBOffice:randomizeBuilding(def) visitRoom(self,def,RBBasic.doOfficeStuff) end
local function drySurface(obj,sq)
    return obj:getSurfaceOffsetNoTable()>0 and not sq:hasWater() and not obj:hasFluid() and obj:hasAdjacentCanStandSquare()
end
function RBHairSalon:randomizeBuilding(def)
    visitRoom(self,def,function(sq)
        visit(sq,function(obj)
if ZombRand(3)==0 and drySurface(obj,sq) and not bed(obj) then
    base.trySpawnStoryItem(base.getHairSalonClutterItem(),sq,0.5,0.5,float(obj:getSurfaceOffsetNoTable()/96))
end
        end)
    end)
end
function RBClinic:randomizeBuilding(def)
    visitRoom(self,def,function(sq)
        visit(sq,function(obj)
if ZombRand(2)==0 and not obj:getContainer() and drySurface(obj,sq) then
    for i=1,ZombRand(1,3) do
        base.trySpawnStoryItem(base.getMedicallutterItem(),sq,ZombRandFloat(0.4,0.6),ZombRandFloat(0.4,0.6),
            float(obj:getSurfaceOffsetNoTable()/96))
    end
end
        end)
    end)
end
local function dormItem(sq,obj,facing)
    local name=base.getDormClutterItem()
    local x,y
    if facing==IsoDirections.E or facing==IsoDirections.W then
        x,y=facing==IsoDirections.E and 0.42 or 0.64,ZombRandFloat(0.34,0.74)
    elseif facing==IsoDirections.N or facing==IsoDirections.S then
        x,y=ZombRandFloat(0.44,0.64),facing==IsoDirections.N and 0.67 or 0.42
    else return scatter(sq,obj,name) end
    base.trySpawnStoryItem(name,sq,x,y,float(obj:getSurfaceOffsetNoTable()/96))
end
function RBDorm:randomizeBuilding(def)
    visitRoom(self,def,function(sq)
        if sq:getObjects():size()>3 then return end
        visit(sq,function(obj,count)
if obj:isTableSurface() and count<=3 and ZombRand(3)==0 then
    local facing=self:getFacing(obj:getSprite())
    dormItem(sq,obj,facing)
    if ZombRand(3)==0 then dormItem(sq,obj,facing) end
end
        end)
    end)
end
local function pillowEnd(sprite,facing)
    local grid=sprite:getSpriteGrid()
    if not grid or not facing then return false end
    local x,y=grid:getSpriteGridPosX(sprite),grid:getSpriteGridPosY(sprite)
    if (x~=0 and x~=1) or (y~=0 and y~=1) then return false end
    return facing==IsoDirections.E and x==0 or facing==IsoDirections.W and x==1
        or facing==IsoDirections.N and y==1 or facing==IsoDirections.S and y==0
end
local function bedroom(self,sq,kids)
    visit(sq,function(obj)
        local sprite=obj:getSprite()
        local name=sprite and sprite:getName()
        if not name then return end
        local facing=self:getFacing(sprite)
        local bedding=name:find('bedding',1,true) and bed(obj)
        local pillow=bedding and pillowEnd(sprite,facing)
        local container=obj:getContainer()
        if bedding and ZombRand(pillow and 3 or 7)==0 then
if not pillow then
    local item=self:getBedClutterItem()
    if kids and ZombRand(3)==0 then item=self:getKidClutterItem() end
    base.trySpawnStoryItem(item,obj,true)
    return true
end
local item='Base.Pillow'
if ZombRand(kids and 20 or 100)==0 then
    if kids then item=self:getKidClutterItem() else item=self:getPillowClutterItem() end
end
local x,y,turn
if facing==IsoDirections.E or facing==IsoDirections.W then
    x=facing==IsoDirections.E and 0.42 or 0.64
    y=ZombRandFloat(kids and 0.34 or 0.19,kids and 0.74 or 0.34)
    turn=facing==IsoDirections.E and 90 or 270
else
    x,y=ZombRandFloat(0.44,0.64),facing==IsoDirections.N and 0.67 or 0.42
    turn=facing==IsoDirections.N and 360 or 180
end
self:addWorldItem(item,sq,x,y,float(obj:getSurfaceOffsetNoTable()/96),ZombRand(turn-5,turn+5))
return true
        elseif container and container:getType()=='sidetable' and ZombRand(7)==0 then
local item
if kids then item=self:getKidClutterItem() else item=self:getSidetableClutterItem() end
if item and facing then base.trySpawnStoryItem(item,obj,true) return true end
        end
    end)
end
function RBBasic:doBedroomStuff(sq) bedroom(self,sq,false) end
function RBBasic:doKidsBedroomStuff(sq) bedroom(self,sq,true) end
-- Coordinates are local to the object tile. Each optional pair is a jitter interval.
local points={
    KitchenStove={
        [IsoDirections.W]={{0.5703125,0.8046875},{0.5703125,0.2578125}},
        [IsoDirections.E]={{0.5,0.7890625},{0.5,0.1875}},
        [IsoDirections.S]={{0.3125,0.53125},{0.875,0.53125}},
        [IsoDirections.N]={{0.3203,0.523475},{0.8907,0.523475}},
    },
    Counter={
        [IsoDirections.S]={{0.138,{0.2,0.523}},{0.383,{0.2,0.523}},{0.633,{0.2,0.523}},{0.78,{0.2,0.523}}},
        [IsoDirections.N]={{0.133,{0.53125,0.9375}},{0.38,{0.53125,0.9375}},{0.625,{0.53125,0.9375}},{0.92,{0.53125,0.9375}}},
        [IsoDirections.E]={{{0.226,0.593},0.14},{{0.226,0.593},0.33},{{0.226,0.593},0.64},{{0.226,0.593},0.92}},
        [IsoDirections.W]={{{0.5859375,0.9},0.21875},{{0.5859375,0.9},0.421875},{{0.5859375,0.9},0.71},{{0.5859375,0.9},0.9175}},
    },
    Sink={
        [IsoDirections.S]={{0.71875,0.125},{0.0935,0.21875},{0.1328125,0.589375},{0.7890625,0.589375}},
        [IsoDirections.N]={{0.921875,0.921875},{0.1640625,0.8984375},{0.021875,0.5},{0.8671875,0.5}},
        [IsoDirections.E]={{0.234375,0.859375},{0.59375,0.875},{0.53125,0.125},{0.210937,0.1328125}},
        [IsoDirections.W]={{0.515625,0.109375},{0.578125,0.890625},{0.8828125,0.8984375},{0.8671875,0.1653125}},
    },
}
local function coordinate(point)
    if type(point)=='number' then return float(point) end
    return ZombRandFloat(point[1],point[2])
end
local function supportsItem(self,obj,sq)
    return api.scratchSquare(sq) and (not scopes[self] or scopes[self]==sq:getCell())
        and api.isDetachedTileObject(obj) and obj:getSquare()==sq and obj:getObjectIndex()>=0
end
function RBBasic:generateKitchenStoveClutter(facing,obj,sq,items)
    local layout=points.KitchenStove[facing]
    if not layout or not supportsItem(self,obj,sq) then return end
    items=items or self:getClutterCopy(self:getKitchenStoveClutter())
    local pos=layout[ZombRand(1,3)]
    local n=items:size()
    if n<1 then return end
    local item=items:get(n==1 and 1 or ZombRand(1,n))
    self:addWorldItem(item,sq,float(pos[1]),float(pos[2]),float(obj:getSurfaceOffsetNoTable()/96),true)
end
local function populate(self,kind,facing,obj,sq,items)
    local layout=points[kind][facing]
    if not layout or not items or not supportsItem(self,obj,sq) then return end
    local n=items:size()
    if n<1 then return end
    local positions,used={},{}
    for i=1,ZombRand(1,math.min(kind=='Sink' and 4 or 5,n+1)) do
        local p=ZombRand(1,5)
        for attempt=1,16 do
if not used[p] then break end
p=ZombRand(1,5)
        end
        while used[p] do p=p%4+1 end
        positions[i],used[p]=layout[p],true
    end
    -- Duplicate and empty entries in script-supplied pools must not cause an endless reroll.
    local picked={}
    for _,pos in ipairs(positions) do
        local item
        for attempt=1,16 do
item=items:get(ZombRand(1,n+1))
if item and not picked[item] then break end
        end
        if not item or picked[item] then
item=nil
for index=1,n do
    local name=items:get(index)
    if name and not picked[name] then item=name break end
end
if not item then return end
        end
        picked[item]=true
        local x,y,z=coordinate(pos[1]),coordinate(pos[2]),float(obj:getSurfaceOffsetNoTable()/96)
        if kind=='Counter' and facing~=IsoDirections.S then base.trySpawnStoryItem(item,sq,x,y,z,true)
        else self:addWorldItem(item,sq,x,y,z,true) end
    end
end
function RBBasic:generateCounterClutter(facing,obj,sq,items) populate(self,'Counter',facing,obj,sq,items) end
function RBBasic:generateSinkClutter(facing,obj,sq,items) populate(self,'Sink',facing,obj,sq,items) end
local function otherAppliance(sq)
    local found=false
    visit(sq,function(obj)
        local sprite=obj:getSprite()
        local name=sprite and sprite:getName()
        if name and name:find('sink',1,true) or instanceof(obj,'IsoStove') or instanceof(obj,'IsoRadio') then
found=true
return true
        end
    end)
    return found
end
local function coffee(container)
    if not api.isScratchContainer(container) then return false end
    local mug=InventoryItemFactory.CreateItem('Base.Mugl')
    local vessel=mug and api.editablePreview(mug) and mug:getFluidContainer()
    if not vessel or not FluidType.Coffee then return false end
    vessel:addFluid(FluidType.Coffee,vessel:getCapacity())
    if not container:isEmpty() then container:removeAllItems() end
    return container:addItem(mug)~=nil
end
local function bathroomFloor(sq,facing)
    local item=ZombRand(2)==0 and 'Base.ToiletBrush' or 'Base.Plunger'
    if ZombRand(10)==0 then item='Base.ToiletPaper' end
    local x,y
    if facing==IsoDirections.E then x,y=0.16,0.84
    elseif facing==IsoDirections.W then x,y=0.84,ZombRand(2)==0 and 0.84 or 0.16
    elseif facing==IsoDirections.N then x,y=ZombRand(2)==0 and 0.84 or 0.16,0.84
    elseif facing==IsoDirections.S then x,y=0.84,0.16
    else return false end
    base.trySpawnStoryItem(item,sq,x,y,0)
    return true
end
local function utilityRoom(self,sq,kind,counters,sinks,stoves)
    local bathroom,kitchen=kind=='Bathroom',kind=='Kitchen'
    local sink,counter,microwave=false,false,false
    visit(sq,function(obj,count)
        local sprite=obj:getSprite()
        local name=sprite and sprite:getName()
        if not name then return end
        local facing=self:getFacing(sprite)
        local container=obj:getContainer()
        local storage=container and container:getType()
        if bathroom then
local custom=sprite:getProperties():get(IsoPropertyType.CUSTOM_NAME)
if custom and custom:find('Toilet',1,true) and ZombRand(5)==0 and bathroomFloor(sq,facing) then return true end
        elseif kitchen and not microwave and storage=='microwave' and ZombRand(4)==0 then
microwave=coffee(container)
        end
        if not sink and (not bathroom or not counter) and name:find('sink',1,true)
and ZombRand(bathroom and 5 or 4)==0 and (not bathroom or obj:getSurfaceOffsetNoTable()>0) then
if facing then
    if not kitchen or ZombRand(100)==0 then self:generateSinkClutter(facing,obj,sq,sinks) end
    sink=true
end
        elseif not counter and (not bathroom or not sink) and storage=='counter' and ZombRand(bathroom and 5 or 6)==0 then
if facing and not otherAppliance(sq) then
    self:generateCounterClutter(facing,obj,sq,counters)
    counter=true
end
        elseif kitchen and instanceof(obj,'IsoStove') and storage=='stove' and ZombRand(4)==0 then
if facing then self:generateKitchenStoveClutter(facing,obj,sq,stoves) end
        elseif kind=='Laundry' and storage~='counter' and obj:isTableSurface() and count<=3 and ZombRand(3)==0 then
base.trySpawnStoryItem(self:getLaundryRoomClutterItem(),obj,true)
        end
    end)
end
function RBBasic:doKitchenStuff(sq,...)
    local counters,sinks,stoves=...
    counters=counters or self:getClutterCopy(self:getKitchenCounterClutter())
    sinks=sinks or self:getClutterCopy(self:getKitchenSinkClutter())
    stoves=stoves or self:getClutterCopy(self:getKitchenStoveClutter())
    if select('#',...)==0 and ZombRand(100)==0 then sinks:put(sinks:size()+1,'Base.PotScrubberFrog') end
    utilityRoom(self,sq,'Kitchen',counters,sinks,stoves)
end
function RBBasic:doBathroomStuff(sq,sinks)
    sinks=sinks or self:getClutterCopy(self:getBathroomSinkClutter())
    utilityRoom(self,sq,'Bathroom',sinks,sinks)
end
function RBBasic:doLaundryStuff(sq)
    local items=self:getClutterCopy(self:getLaundryRoomClutter())
    utilityRoom(self,sq,'Laundry',items,items)
end
for _,name in ipairs({'doBedroomStuff','doKidsBedroomStuff','generateKitchenStoveClutter','generateCounterClutter',
    'generateSinkClutter','doKitchenStuff','doBathroomStuff','doLaundryStuff'}) do
    basic[name]=RBBasic[name]
end
end
do
    -- Room dispatch is shared by the default story and room-specific callbacks.
    local routes={
        kitchen=function(self,sq) self:doKitchenStuff(sq) end,
        barcountertwiggy=function(self,sq) RBBasic.doTwiggyStuff(sq) end,
        bathroom=function(self,sq) self:doBathroomStuff(sq) end,
        bedroom=function(self,sq) self:doBedroomStuff(sq) end,
        cafe=function(self,sq) RBBasic.doCafeStuff(sq) end,
        gigamart=function(self,sq) RBBasic.doGroceryStuff(sq) end,
        grocery=function(self,sq) RBBasic.doGroceryStuff(sq) end,
        livingroom=function(self,sq) self:doLivingRoomStuff(sq) end,
        office=function(self,sq) RBBasic.doOfficeStuff(sq) end,
        jackiejayestudio=function(self,sq) RBBasic.doOfficeStuff(sq) end,
        judgematthassset=function(self,sq) RBBasic.doJudgeStuff(sq) end,
        mayorwestpointoffice=function(self,sq) RBBasic.doOfficeStuff(sq) end,
        nolansoffice=function(self,sq) RBBasic.doNolansOfficeStuff(sq) end,
        woodcraftset=function(self,sq) RBBasic.doWoodcraftStuff(sq) end,
        laundry=function(self,sq) self:doLaundryStuff(sq) end,
        hall=function(self,sq) RBBasic.doGeneralRoom(sq,self:getHallClutter()) end,
        garage=function(self,sq) RBBasic.doGeneralRoom(sq,self:getGarageStorageClutter()) end,
    }
    routes.garageStorage=routes.garage
    local function owner(self,def)
        if not api.detachedDefinition(def) or not def.getRooms then return end
        local cell=api.terrainOwner(api.definitionGrid(def))
        if cell and (not scopes[self] or scopes[self]==cell) then return cell end
    end
    local function pet(self,def,cell)
        local kitchen,hall=self:getRoom(def,'kitchen'),self:getRoom(def,'hall')
        if kitchen and hall or not Rand.NextBool(20) then return end
        local room=Rand.NextBool(2) and hall or kitchen
        if not room or api.definitionGrid(room)~=api.terrainGrid(cell) then return end
        local sq=room:getExtraFreeSquare()
        if not api.scratchSquare(sq) or sq:getCell()~=cell then return end
        self:addItemOnGround(sq,'Base.WaterDish')
        if Rand.NextBool(3) then
sq=room:getExtraFreeSquare()
if api.scratchSquare(sq) and sq:getCell()==cell then
    local items={'CatFoodBag','CatTreats','DogChew','DogFoodBag','Leash','DogTag_Pet'}
    self:addItemOnGround(sq,'Base.'..items[ZombRand(#items)+1])
end
        end
    end
    local function conceal(self,sq)
        local floor=sq:getFloor()
        local sprite=floor and floor:getSprite()
        local name=sprite and self.plankStash:get(sprite:getName())
        if not name then return false end
        local obj=IsoThumpable.new(sq:getCell(),sq,name,false,nil)
        if not obj then return false end
        obj:setIsThumpable(false)
        obj:setContainer(ItemContainer.new('plankstash',sq,nil))
        if not obj:getContainer() then return false end
        sq:AddSpecialObject(obj)
        if obj:getObjectIndex()<0 then return false end
        sq:RecalcAllWithNeighbours(true)
        return true
    end
    local function fixture(self,def,obj,decorate)
        local props=obj:getProperties()
        local name=obj:getObjectName()
        if ZombRand(100)<=65 and name=='Door' and obj.ToggleDoorSilent and props
and not props:has(IsoPropertyType.DOUBLE_DOOR) and not props:has(IsoPropertyType.GARAGE_DOOR)
and not obj:isExterior() then
obj:ToggleDoorSilent()
obj:sync(1)
        end
        if name=='Window' and obj.ToggleWindow then
if Rand.NextBool(80) then def:setAlarmed(false) obj:ToggleWindow(nil) end
local curtain=obj:HasCurtains()
if curtain and Rand.NextBool(15) then curtain:ToggleDoorSilent() end
        end
        if not decorate then return end
        local inv=obj:getContainer()
        if ZombRand(100)<15 and api.isScratchContainer(inv) and inv:getType()=='stove' then
local item=self:getOvenFoodClutterItem()
local food=item and inv:AddItem(item)
if food and api.editablePreview(food) and food.setCooked then
    food:setCooked(true)
    food:setAutoAge()
end
        end
        if not self.tablesDone:contains(obj) and props and props:isTable() and not inv
and not self.doneTable and obj:hasAdjacentCanStandSquare() then self:checkForTableSpawn(def,obj) end
    end
    function RBBasic:randomizeBuilding(def)
        local cell=owner(self,def)
        if not cell then return end
        self.tablesDone,self.doneTable=ArrayList.new(),false
        local stash,fireplace=Rand.NextBool(100),false
        pet(self,def,cell)
        local decorate=getSandboxOptions():getOptionByName('SurvivorHouseChance'):getValue()~=1
        local roomDef,kids=nil,false
        for _,sq in ipairs(api.scopedBox(cell,def.x-1,def.y-1,def.x2+1,def.y2+1,-32,30)) do
if api.scratchSquare(sq) and sq:getCell()==cell then
    if stash and conceal(self,sq) then stash=false end
    if not fireplace and sq:hasFireplace() then
        for _,item in ipairs({'Base.Tongs','Base.Bellows','Base.FireplacePoker'}) do
            if Rand.NextBool(4) then self:addItemOnGround(sq,item) fireplace=true end
        end
    end
    local list=sq:getObjects()
    for i=0,list:size()-1 do
        if i>=list:size() then break end
        local obj=list:get(i)
        if api.isDetachedTileObject(obj) and obj:getSquare()==sq then fixture(self,def,obj,decorate) end
    end
    local room=sq:getRoom()
    if decorate and api.isDetachedRoom(room) then
        local current,name=room:getRoomDef(),room:getName()
        if not roomDef and current then roomDef=current
        elseif current and current~=roomDef then
            roomDef=current
            kids=name=='kidsbedroom' or name=='bedroom' and roomDef:isKidsRoom()
        end
        if kids then self:doKidsBedroomStuff(sq)
        elseif routes[name] then routes[name](self,sq) end
    end
end
        end
        if ZombRand(100)<25 then
self:addRandomDeadSurvivorStory(def)
def:setAllExplored(true)
def:setAlarmed(false)
        end
        self.doneTable=false
    end
    function RBBasic:randomizeContainer(part,room)
        if isClient() or not room or not part or not api.previewCar(part.owner) then return end
        local inv=part:getItemContainer()
        if api.isScratchContainer(inv) and part:isEntityValid() then ItemPickerJava.fillContainerType(room,inv,'',nil) end
    end
    function RBBasic:forceVehicleDistribution(v,name)
        if not api.previewCar(v) or type(name)~='string' then return end
        local row=ItemPickerJava.VehicleDistributions:get(name)
        if not row or not row.normal then return end
        for i=0,v:getPartCount()-1 do
local part=v:getPartByIndex(i)
local inv=part and part:getItemContainer()
if api.isScratchContainer(inv) and part:getVehicle()==v then
    if isServer() and GameServer.softReset then inv:setExplored(false) end
    if not inv:isExplored() then
        inv:clear()
        self:randomizeContainer(part,row.normal)
        inv:setExplored(true)
    end
end
        end
    end
    do
        local function tiles(self,def,fn)
local cell=owner(self,def)
if not cell then return end
for _,sq in ipairs(api.scopedBox(cell,def.x-1,def.y-1,def.x2+1,def.y2+1,-32,30)) do
    if api.scratchSquare(sq) and sq:getCell()==cell then fn(sq,sq:getObjects()) end
end
return cell
        end
        local function objects(sq,list,visit)
for i=0,list:size()-1 do
    if i>=list:size() then break end
    local obj=list:get(i)
    if api.isDetachedTileObject(obj) and obj:getSquare()==sq and visit(obj) then break end
end
        end
        local function curtains(obj)
if not obj.addSheet or not obj.HasCurtains or obj:getObjectName()~='Window' then return end
local sq,other=obj:getSquare(),obj:getOppositeSquare()
if not api.scratchSquare(other) or sq:getCell()~=other:getCell() then return end
if sq:getRoom() and other:isOutside() or sq:isOutside() and other:getRoom() then
    obj:addSheet(nil)
    local curtain=obj:HasCurtains()
    if curtain then curtain:ToggleDoor(nil) end
end
        end
        local function named(cls,decorate,area,outfit,female,first,last,document,label)
function cls:randomizeBuilding(def)
    local cell=tiles(self,def,function(sq,rows)
        if self:roomValid(sq) then decorate(sq) end
        if cls==RBJackieJaye then objects(sq,rows,curtains) end
    end)
    if not cell then return end
    local room=area and def:getRoom(area)
    if cls==RBJackieJaye and not room then return end
    local list=self:addZombies(def,1,outfit,female,room)
    if not list or list:isEmpty() then return end
    local z=list:get(0)
    if not api.isPreviewZombie(z) or z:getCell()~=cell then return end
    z:getHumanVisual():setSkinTextureIndex(1)
    local desc=z:getDescriptor()
    if not desc then return end
    desc:setForename(first)
    desc:setSurname(last)
    if not document then return end
    if cls==RBJackieJaye then
        local sq=room:getFreeSquare()
        if not sq then return end
        for _,name in ipairs({'Microphone','Notepad','Pen'}) do self:addItemOnGround(sq,name) end
    end
    local item=InventoryItemFactory.CreateItem(document)
    if not item or not api.editablePreview(item) then return end
    if label then item:setName(getText(label)) else item:nameAfterDescriptor(desc) end
    z:addItemToSpawnAtDeath(item)
    if cls==RBJackieJaye and api.scratchSquare(cell:getGridSquare(12482,3910,0)) then
        local scoped=base.new(cell)
        scoped:addSleepingBagWestEast(12482,3910,0)
    end
end
        end
        named(RBNolans,RBBasic.doNolansOfficeStuff,nil,"Nolan",0,"Nolan","Nolan",nil,nil)
        named(RBMayorWestPoint,RBBasic.doOfficeStuff,nil,"Mayor_West_point",0,"Richard","Rosenwald",nil,nil)
        named(RBJoanHartford,RBBasic.doOfficeStuff,"joanstudio","Joan",100,"Joan","Hartford","Base.PressID",nil)
        named(RBTwiggy,RBBasic.doTwiggyStuff,"barcountertwiggy","Sir_Twiggy",0,"Ted","Wigginton","Base.OfficialDocument","IGUI_Document_Twiggys")
        named(RBJackieJaye,RBBasic.doOfficeStuff,"jackiejayestudio","Jackie_Jaye",100,"Jackie","Jaye","Base.PressID",nil)
        function RBOther:randomizeBuilding(def)
if not owner(self,def) then return end
def:setAlarmed(false)
def:setHasBeenVisited(true)
def:setAllExplored(true)
tiles(self,def,function(sq,list)
    objects(sq,list,function(obj)
        local inv=obj:getContainer()
        if not api.isScratchContainer(inv) or inv:getParent()~=obj then return end
        inv:emptyIt()
        inv:AddItems('Base.ToiletPaper',ZombRand(10,30))
        ItemPickerJava.updateOverlaySprite(obj)
    end)
end)
        end
        local function meal(cls,odds,fill)
function cls:randomizeBuilding(def)
    tiles(self,def,function(sq,list)
        if not self:roomValid(sq) then return end
        objects(sq,list,function(obj)
            if Rand.NextBool(odds) and self:isTableFor3DItems(obj,sq) then return fill(self,sq,obj) end
        end)
    end)
end
        end
        meal(RBSpiffo,2,function(self,sq,obj)
for i,name in ipairs({'Burger','Fries','Ketchup','PlasticFork','PlasticKnife'}) do
    if Rand.NextBool(i<=3 and 2 or 3) then self:addWorldItem(name,sq,obj) end
end
return true
        end)
        meal(RBPileOCrepe,3,function(self,sq,obj)
self:addWorldItem(ZombRandFloat(0,100)<=float(58.54) and 'PancakesRecipe' or 'WafflesRecipe',sq,obj)
if Rand.NextBool(3) then self:addWorldItem('Fork',sq,obj) end
if Rand.NextBool(3) then self:addWorldItem('ButterKnife',sq,obj) end
        end)
        meal(RBPizzaWhirled,2,function(self,sq,obj)
self:trySpawnStoryItem('Pizza',sq,obj)
if Rand.NextBool(3) then self:trySpawnStoryItem('PlasticFork',sq,obj) end
if Rand.NextBool(3) then self:trySpawnStoryItem('PlasticKnife',sq,obj) end
        end)
        RBBarn.getFacing=RBBasic.getFacing
        function RBBarn:randomizeBuilding(def)
tiles(self,def,function(sq,list)
    if not self:roomValid(sq) or list:size()>3 then return end
    local name=sq:getRoom():getName()
    local draw=(name=='barn' or name=='stables') and base.getBarnClutterItem or base.getFarmStorageClutterItem
    objects(sq,list,function(obj)
        if obj:isTableSurface() and list:size()<=3 and Rand.NextBool(3) then
            base.trySpawnStoryItem(draw(self),obj,true)
        end
    end)
end)
        end
        function RBSchool:randomizeBuilding(def)
local pens={'Pen','Pencil','Crayons','RedPen','BluePen','Eraser','CorrectionFluid'}
local books={'DoodleKids','Book_SchoolTextbook','Notebook','SheetPaper2'}
tiles(self,def,function(sq,list)
    if not self:roomValid(sq) then return end
    local function drop(name,height)
        if name then base.trySpawnStoryItem(name,sq,ZombRandFloat(0.4,0.8),ZombRandFloat(0.4,0.8),height) end
    end
    objects(sq,list,function(obj)
        if Rand.NextBool(3) and self:isTableFor3DItems(obj,sq) and obj:hasAdjacentCanStandSquare() then
            local height=float(obj:getSurfaceOffsetNoTable()/96)
            drop(pens[ZombRand(8)+1],height)
            drop(books[ZombRand(6)+1],height)
        end
    end)
    if sq:getRoom() and sq:getRoom():getName()=='classroom' and sq:hasAdjacentCanStandSquare() then
        if Rand.NextBool(50) then
            local roll=ZombRand(10)+1
            drop(books[roll] or pens[roll-4],0)
        end
        if Rand.NextBool(120) then drop('Bag_Schoolbag_Kids',0) end
    end
end)
        end
        function RBShopLooted:randomizeBuilding(def)
if not owner(self,def) then return end
def:setAlarmed(false)
def:setAllExplored(true)
local room
for i=0,def.rooms:size()-1 do
    local r=def.rooms:get(i)
    if self.buildingList:contains(r.name) or r:isShop() then room=r break end
end
if not room then return end
local outfit=Rand.NextBool(3) and 'PrivateMilitia' or 'Bandit_Early'
for i=1,ZombRand(3,8) do self:addZombiesOnSquare(1,outfit,nil,room:getFreeSquare()) end
self:addZombiesOnSquare(2,'Police',nil,room:getFreeSquare())
for i=1,ZombRand(3,8) do
    local sq=base.getRandomSquareForCorpse(room)
    base.createRandomDeadBody(sq,nil,ZombRand(5,10),5,nil)
end
        end
        function RBLooted:randomizeBuilding(def)
local removed=ArrayList.new()
if not tiles(self,def,function(sq,list)
    objects(sq,list,function(obj)
        local name=obj:getObjectName()
        if name=='Door' and obj.isExterior then
            if obj:isExterior() and ZombRand(100)>=85 and not obj:isBarricaded() then obj:destroy()
            else obj:setLocked(false) end
        end
        if ZombRand(100)>=85 and name=='Window' and obj.smashWindow then obj:smashWindow(true,false) end
        for i=0,obj:getContainerCount()-1 do self:lootContainer(obj,obj:getContainerByIndex(i),removed) end
    end)
end) then return end
def:setAllExplored(true)
def:setAlarmed(false)
        end
        function RBLooted:lootContainer(obj,inv,removed)
if not api.isDetachedTileObject(obj) or not api.isScratchContainer(inv) or inv:getParent()~=obj then return end
local sq=obj:getSquare()
if not api.scratchSquare(sq) or scopes[self] and scopes[self]~=sq:getCell() then return end
removed:clear()
local entries=inv:getItems()
for i=0,entries:size()-1 do
    local v=entries:get(i)
    if ZombRand(100)<80 and api.editablePreview(v) and v:getContainer()==inv then removed:add(v) end
end
if removed:isEmpty() then return end
if isServer() then GameServer.sendRemoveItemsFromContainer(inv,removed) end
for i=0,removed:size()-1 do inv:DoRemoveItem(removed:get(i)) end
ItemPickerJava.updateOverlaySprite(obj)
inv:setExplored(true)
        end
    end
    local function apply(candidate,def,cell)
        if not candidate or not candidate.randomizeBuilding or scopes[candidate] and scopes[candidate]~=cell then return end
        local prior=scopes[candidate]
        scopes[candidate]=cell
        local ok,message=api.protectedCall(candidate.randomizeBuilding,candidate,def)
        scopes[candidate]=prior
        if not ok then DebugLog.log(tostring(message)) end
    end
    function building.ChunkLoaded(view)
        if isClient() or not api.isDetachedBuilding(view) then return end
        local def=view:getDef()
        local cell=owner(basic,def)
        if not cell or def.seen or not def:isFullyStreamedIn() then return end
        if isServer() then
local ready=false
api.eachInventoryConnection(cell,function() ready=true end)
if not ready then return end
        end
        local count=view.rooms:size()
        for i=0,count-1 do
local room=view.rooms:get(i)
if not api.isDetachedRoom(room) or room:getBuilding()~=view then return end
local r=room:getRoomDef()
if not api.detachedDefinition(r) or r:isExplored() then return end
        end
        def.seen=true
        if not def:isAnyChunkNewlyLoaded() or count>building.maximumRoomCount then return end
        local forced={}
        for i=0,houses:size()-1 do
local candidate=houses:get(i)
if candidate.reallyAlwaysForce and candidate:isValid(def,false) then apply(candidate,def,cell)
elseif candidate:isAlwaysDo() and candidate:isValid(def,false) then forced[#forced+1]=candidate end
        end
        if def.x==10744 and def.y==9409 and ZombRand(100)<31 then
apply(RBKateAndBaldspot.new(cell),def,cell)
return
        end
        for _,candidate in ipairs(forced) do apply(candidate,def,cell) end
        if GameServer.isSpawnBuilding(def) or getCore():isTutorial() then return end
        local setting=getSandboxOptions():getOptionByName('SurvivorHouseChance'):getValue()
        if setting==1 then return end
        local chance=({0,5,10,15,20,30})[setting] or 10
        local candidate=basic
        if setting==7 or ZombRand(100)<=chance then
if not building.totalChance or building.totalChance==0 then building.initAllRBMapChance() end
candidate=drawHouse()
        end
        if candidate and candidate:isValid(def,false) and candidate:isTimeValid(false) then apply(candidate,def,cell) end
    end
end
"#;

const META_GRID: &str = r#"
local api,square=...
local floor,ceil,min,max=math.floor,math.ceil,math.min,math.max
local registered=setmetatable({},{__mode='k'})
local maps=setmetatable({},{__mode='k'})
local leases=setmetatable({},{__mode='k'})
local views=setmetatable({},{__mode='v'})
local source=setmetatable({},{__mode='k'})
local grid={}
local mt={__index=grid,__metatable=false}
IsoMetaGrid={}
function IsoMetaGrid.new()
    local v=setmetatable({animalZoneHandler=ZoneHandler.new()},mt)
    registered[v]={}
    maps[v]={cells={},pending={}}
    return v
end
local primary=IsoMetaGrid.new()
api.metaGrid=primary
api.installTypedZones(grid)
-- A lease represents the area covered by a projected square. A zone view
-- is detached from picker authority, even when it originated in a native row.
local revision=0
local cache
function api.retainMetaSquare(sq,room,geometry)
    revision=revision+1
    leases[sq]={x=sq:getX(),y=sq:getY(),order=revision,defined=room and geometry~=nil,
        covered=sq.lootIntensity~=nil}
    cache=nil
end
local function snapshot(self)
    if self~=primary then
        local data={owner=self,zones=registered[self],rooms={},buildings={},sites={}}
        local seen={}
        local function append(target,v)
if v and not seen[v] then target[#target+1]=v seen[v]=true end
        end
        for _,row in pairs(maps[self].cells) do
for _,c in pairs(row) do
    for i=0,c.roomList:size()-1 do append(data.rooms,c.roomList:get(i)) end
    for i=0,c.buildings:size()-1 do append(data.buildings,c.buildings:get(i)) end
end
        end
        return data
    end
    local members={}
    for sq,l in pairs(leases) do members[#members+1]={sq=sq,l=l} end
    if cache and cache.n==#members and cache.picker==api.groundZones then return cache end
    maps[self].cells={}
    maps[self].pending={}
    table.sort(members,function(a,b) return a.l.order<b.l.order end)
    local data={owner=self,n=#members,picker=api.groundZones,zones={},rooms={},buildings={},sites={}}
    local order,seen,rooms,buildings={},{},{},{}
    local function addRoom(r)
        if not r or not r.x or not r.level then return end
        local id=r.id
        if not id or id=='-1' then id=r end
        if not rooms[id] then data.rooms[#data.rooms+1]=r rooms[id]=true end
    end
    for _,member in ipairs(members) do
        local sq,l=member.sq,member.l
        local ys=data.sites[l.x]
        if not ys then ys={} data.sites[l.x]=ys end
        if not ys[l.y] then
ys[l.y]=true
if data.picker then
    for _,row in ipairs(data.picker(l.x,l.y,true)) do
        if not seen[row.ordinal] then
            local z=views[row.ordinal]
            if not z or z.id~=row.uuid then
                z=api.zoneView(row)
                views[row.ordinal]=z
                source[z]=true
            end
            seen[row.ordinal]=z
            order[#order+1]=row.ordinal
        end
    end
end
        end
        if l.defined then
local r=sq:getRoomDef()
local b=r and r:getBuilding()
if b and b.x then
    local id=b.id
    if not id or id=='-1' then id=b end
    if not buildings[id] then
        buildings[id]=true
        data.buildings[#data.buildings+1]=b
        for _,def in ipairs(b.defs) do addRoom(def) end
    end
else addRoom(r) end
        end
    end
    table.sort(order)
    for _,id in ipairs(order) do data.zones[#data.zones+1]=seen[id] end
    for _,v in ipairs(registered[self]) do data.zones[#data.zones+1]=v end
    cache=data
    return data
end
local function list(values)
    local out=ArrayList.new()
    for _,value in ipairs(values) do out:add(value) end
    return out
end
function grid:getZones() return list(snapshot(self).zones) end
function grid:getBuildings() return list(snapshot(self).buildings) end
function grid:getRoomDefByID(id)
    if self~=primary and id~=nil then
        local c=self:getCellData(RoomID.getCellX(id),RoomID.getCellY(id))
        if c then
local found=c.rooms:get(id)
if found then return found end
        end
    end
    if type(id)=='number' then
        if math.abs(id)>9007199254740991 then return nil end
        id=string.format('%.0f',id)
    end
    if id and id~='-1' then
        for _,room in ipairs(snapshot(self).rooms) do if room.id==id then return room end end
    end
end
function grid:getRoomByID(id)
    local def=self:getRoomDefByID(id)
    if def and self~=primary and not api.detachedDefinition(def) then return end
    if def and self~=primary and api.detachedDefinition(def) then
        if api.bindGridScope and not api.bindGridScope(self,def,def:getBuilding()) then return end
        local view=api.detachedIsoRoom(def)
        if api.bindGridScope and not api.bindGridScope(self,def,def:getBuilding()) then return end
        local cell=self:getCellData(RoomID.getCellX(id),RoomID.getCellY(id))
        if cell and view then
cell.isoRooms:put(id,view)
if view:getBuilding() then cell.isoBuildings:put(def:getBuilding():getID(),view:getBuilding()) end
        end
        return view
    end
    if def then return def:getIsoRoom() end
end
local function isValid(v)
    return api.isZone(v) and not source[v] and v.z>=-32 and v.z<=31
        and v.w>0 and v.h>0 and v.w<=1202 and v.h<=1202
end
function grid:addZone(v)
    if not isValid(v) then return end
    if api.bindGridScope and not api.bindGridScope(self,v) then return end
    local installed=registered[self]
    installed[#installed+1]=v
    for cy,row in pairs(maps[self].cells) do
        for cx,c in pairs(row) do c:addZone(v,cx*256,cy*256) end
    end
    if self==primary then cache=nil end
end
-- ByteBuffer-only records. Decoding can replace a detached grid or the
-- primary VM's script registrations, never the signed geographic inputs.
local groups=setmetatable({},{__mode='k'})
local function spawned(self)
    if not groups[self] then groups[self]=HashMap.new() end
    return groups[self]
end
function api.scriptSpawnZones() return spawned(primary) end
function grid:saveStringMap(output,zones)
    local unique=HashSet.new()
    for i=0,zones:size()-1 do
        local z=zones:get(i)
        unique:add(z:getName())
        unique:add(z:getOriginalName())
        unique:add(z:getType())
    end
    assert(unique:size()<=32767,'too many distinct zone labels')
    local ids=HashMap.new()
    output:putInt(unique:size())
    local it=unique:iterator()
    while it:hasNext() do
        local v=it:next()
        ids:put(v,ids:size())
        GameWindow.WriteString(output,v)
    end
    return ids
end
function grid:loadStringMap(input)
    local count=input:getInt()
    assert(count>=0 and count<=32767 and count*2<=input:remaining(),'invalid zone label count')
    local map=HashMap.new()
    for i=0,count-1 do map:put(i,GameWindow.ReadString(input)) end
    return map
end
function grid:saveZone(output)
    local zones=self:getZones()
    output:put(90)
    output:put(79)
    output:put(78)
    output:put(69)
    output:putInt(251)
    local map=self:saveStringMap(output,zones)
    output:putInt(zones:size())
    for i=0,zones:size()-1 do zones:get(i):save(output,map) end
    local values=spawned(self)
    output:putInt(values:size())
    local it=values:keySet():iterator()
    while it:hasNext() do
        local name=it:next()
        local ids=values:get(name)
        GameWindow.WriteString(output,name)
        output:putInt(ids:size())
        for i=0,ids:size()-1 do GameWindow.WriteUUID(output,ids:get(i)) end
    end
end
function grid:loadZone(input,version)
    if version==-1 then
        if input:getInt()~=1515146821 then return end
        version=input:getInt()
    end
    local labels=self:loadStringMap(input)
    local shared=SharedStrings.new()
    local count=input:getInt()
    local minimum=version>=215 and 49 or 41
    assert(count>=0 and count*minimum<=input:remaining(),'invalid zone count')
    local nextZones,seen={},{}
    if self==primary then
        for _,v in ipairs(snapshot(self).zones) do if source[v] then seen[v.id]=true end end
    end
    for i=1,count do
        local v=Zone.new():load(input,version,labels,shared)
        if v.type:lower()~='worldgen' and isValid(v) and not seen[v.id] then nextZones[#nextZones+1]=v end
    end
    local size=input:getInt()
    assert(size>=0 and size*6<=input:remaining(),'invalid named zone count')
    local named=HashMap.new()
    for i=1,size do
        local name=GameWindow.ReadString(input)
        local n=input:getInt()
        assert(n>=0 and (version>=215 and n*16<=input:remaining() or version<215 and n<=65536),
'invalid named zone identifier count')
        local ids=ArrayList.new()
        for j=1,n do ids:add(version>=215 and GameWindow.ReadUUID(input) or getRandomUUID()) end
        named:put(name,ids)
    end
    local old=registered[self]
    registered[self]=nextZones
    if api.bindGridScope then for _,v in ipairs(nextZones) do api.bindGridScope(self,v) end end
    for cy,row in pairs(maps[self].cells) do
        for cx,c in pairs(row) do
for _,v in ipairs(old) do c:removeZone(v) end
for _,v in ipairs(nextZones) do c:addZone(v,cx*256,cy*256) end
        end
    end
    if self==primary then cache=nil end
    for _,v in ipairs(old) do v:Dispose() end
    local current=spawned(self)
    current:clear()
    current:putAll(named)
end
function grid:registerZone(name,kind,x,y,z,w,h,geometry,points,width)
    local v=name
    if not api.isZone(v) then
        v=Zone.new(name,kind,x,y,z,w,h,geometry or ZoneGeometryType.INVALID,points,width)
    end
    self:addZone(v)
    return v
end
function grid:registerZoneNoOverlap(name,kind,x,y,z,w,h)
    if z>=0 and z<8 and w>0 and h>0 and w<=601 and h<=601 then
        return self:registerZone(name,kind,x,y,z,w,h)
    end
end
function grid:removeZone(v)
    local installed=registered[self]
    for i,z in ipairs(installed) do
        if z==v then
table.remove(installed,i)
for _,row in pairs(maps[self].cells) do
    for _,cell in pairs(row) do cell:removeZone(v) end
end
if self==primary then cache=nil end
return
        end
    end
end
function grid:getLotDirectories(name,out) return MapFiles.getLotDirectories(name,out) end
function grid:removeZonesForLotDirectory(name) api.dropLotZones(self,name) end
function grid:initIncompleteCells(dir) api.initIncompleteCells(dir) end
function grid:isChunkLoaded(x,y)
    local ch=api.gridChunk(self,x,y)
    return ch~=nil and ch.loaded==true
end
function grid:isInside(zone,building)
    return building.x>=zone.x and building.y>=zone.y and building:getW()>0 and building:getH()>0
        and building.x+building:getW()<=zone.x+zone.w and building.y+building:getH()<=zone.y+zone.h
end
function grid:isAdjacent(a,b)
    return a~=b and a.x-2<b.x+b.w and b.x-2<a.x+a.w and a.y-2<b.y+b.h and b.y-2<a.y+a.h
end
function grid:removeZonesForCell(cx,cy)
    -- Only caller-owned grids may replace a set of registrations in bulk.
    if self==primary then return end
    local x,y=cx*300,cy*300
    local current=self:getZonesIntersecting(x,y,2147483647,300,300)
    local out=ArrayList.new()
    local changes={}
    for i=0,current:size()-1 do
        local v=current:get(i)
        if v:difference(x,y,2147483647,300,300,out) then
local parts={}
for j=0,out:size()-1 do parts[#parts+1]=out:get(j) end
changes[#changes+1]={v,parts}
        end
    end
    for _,change in ipairs(changes) do
        self:removeZone(change[1])
        for _,v in ipairs(change[2]) do self:addZone(v) end
    end
    api.removeTypedOverlaps(self,x,y)
end
local function bounds(values)
    local left,top,right,bottom=values[1],values[2],values[1],values[2]
    for i=3,#values,2 do
        left,top=min(left,values[i]),min(top,values[i+1])
        right,bottom=max(right,values[i]),max(bottom,values[i+1])
    end
    return floor(left),floor(top),ceil(right),ceil(bottom)
end
function grid:registerGeometryZone(name,kind,z,geometry,points,props,width)
    local shape=ZoneGeometryType
    if type(geometry)=='string' then
        geometry=({point=shape.Point,polygon=shape.Polygon,polyline=shape.Polyline})[geometry]
    end
    if not geometry or geometry==shape.INVALID or not points then return nil end
    local data={}
    if points.size then
        for n=0,points:size()-1 do data[#data+1]=math.modf(points:get(n)) end
    else
        for _,n in ipairs(points) do data[#data+1]=math.modf(n) end
    end
    if #data<2 or #data%2~=0 then return nil end
    width=width or (props and type(props.LineWidth)=='number' and math.modf(props.LineWidth)) or 0
    if geometry~=shape.Polyline then width=0 end
    local path=data
    if width>0 then
        path=api.zoneOutline({polylineWidth=width,points=list(data)})
        if not path then return nil end
    end
    local a,b,c,d=bounds(path)
    local special=({Animal=self.registerAnimalZone,Vehicle=self.registerVehiclesZone,
        ParkingStall=self.registerVehiclesZone,WorldGen=self.registerWorldGenZone})[kind]
    if special then
        local v=special(self,name,kind,a,b,z,c-a+1,d-b+1,props)
        if v then v.geometryType,v.points,v.polylineWidth=geometry,list(data),width end
        return v
    end
    local v=self:registerZone(name,kind,a,b,z,c-a+1,d-b+1,geometry,data,width)
    if points.size and points.clear then points:clear() end
    return v
end
local function intersects(a,b,w,h,x,y,right,bottom)
    return a<right and b<bottom and a+w>x and b+h>y
end
local function cells(data,x,y,w,h)
    -- Visit only intersections with observed footprints. Even an unbounded
    -- caller box cannot turn a sparse query into a scan of the whole world.
    local pending,known={},{}
    local function include(cx,cy)
        local row=known[cy]
        if not row then row={} known[cy]=row end
        if row[cx] then return end
        row[cx]=true
        pending[#pending+1]={cx,cy}
    end
    local function cover(a,b,right,bottom)
        local left,top=max(a,x),max(b,y)
        right,bottom=min(right,x+w),min(bottom,y+h)
        if left>=right or top>=bottom then return end
        -- Native spans can cover many cells. Bound iteration by the retained
        -- shape extent, and use the direct query for unusually large spans.
        if right-left>4096 or bottom-top>4096 then return false end
        for cy=floor(top/256),floor((bottom-1)/256) do
for cx=floor(left/256),floor((right-1)/256) do include(cx,cy) end
        end
    end
    for _,r in ipairs(data.rooms) do if cover(r.x,r.y,r.x2,r.y2)==false then return nil end end
    for _,v in ipairs(data.zones) do if cover(v.x,v.y,v.x+v.w,v.y+v.h)==false then return nil end end
    table.sort(pending,function(a,b) return a[2]<b[2] or a[2]==b[2] and a[1]<b[1] end)
    return pending
end
local function metaCell(data,cx,cy)
    local x,y=cx*256,cy*256
    local right,bottom=x+256,y+256
    local c
    for _,v in ipairs(data.zones) do
        if intersects(v.x,v.y,v.w,v.h,x,y,right,bottom) then
c=c or IsoMetaCell.new(cx,cy)
c:addZone(v,x,y)
        end
    end
    for _,r in ipairs(data.rooms) do
        if intersects(r.x,r.y,r:getW(),r:getH(),x,y,right,bottom) then
c=c or IsoMetaCell.new(cx,cy)
c:addRoom(r,x,y)
c.roomList:add(r)
c.rooms:put(r:getID(),r)
local b=r:getBuilding()
if b and not c.buildings:contains(b) then c.buildings:add(b) end
        end
    end
    if not c then
        for a,ys in pairs(data.sites) do
if a>=x and a<right then
    for b in pairs(ys) do if b>=y and b<bottom then return IsoMetaCell.new(cx,cy) end end
end
        end
    end
    return c
end
local function cached(self,cx,cy)
    local row=maps[self].cells[cy]
    return row and row[cx]
end
local function retainCell(self,cx,cy,c)
    local cells=maps[self].cells
    if not cells[cy] then cells[cy]={} end
    cells[cy][cx]=c
    return c
end
function api.refreshTypedCells(self)
    for cy,row in pairs(maps[self].cells) do
        for cx,c in pairs(row) do
c.animalZones:clear()
c.vehicleZones:clear()
c.mannequinZones:clear()
c.roomTones:clear()
if c.worldGenZones then c.worldGenZones:clear() end
api.typedCell(self,c,cx,cy)
        end
    end
end
function api.markAnimalCells(self,v)
    if v.w<=0 or v.h<=0 or v.w>1202 or v.h>1202 then return end
    for cy=floor(v.y/256),floor((v.y+v.h-1)/256) do
        for cx=floor(v.x/256),floor((v.x+v.w-1)/256) do
local cell=self:getCellData(cx,cy)
if cell then self:addCellToSave(cell) end
        end
    end
end
function grid:addCellToSave(c)
    if c and cached(self,c:getX(),c:getY())==c then maps[self].pending[c]=true end
end
function grid:getCellData(cx,cy)
    local data=snapshot(self)
    local c=cached(self,cx,cy)
    if c then return c end
    c=api.typedCell(self,metaCell(data,cx,cy),cx,cy)
    if c then return retainCell(self,cx,cy,c) end
end
function grid:setCellData(cx,cy,c)
    -- Explicit cells belong only to caller-created grids.
    if self==primary then return end
    if c and (c:getX()~=cx or c:getY()~=cy) then return end
    local old=cached(self,cx,cy)
    if old==c then return end
    if old then maps[self].pending[old]=nil end
    retainCell(self,cx,cy,c)
    if c then
        for _,v in ipairs(registered[self]) do c:addZone(v,cx*256,cy*256) end
        api.typedCell(self,c,cx,cy)
    end
end
-- A retained grid's envelope is not evidence for the space between its
-- samples. Validate a host tile only when the exact site has been retained.
local function extent(self)
    local data=snapshot(self)
    local a,b,c,d
    local bounds=maps[self].bounds
    if bounds then a,b,c,d=bounds[1],bounds[2],bounds[3],bounds[4] end
    local function cell(x,y)
        a,b=min(a or x,x),min(b or y,y)
        c,d=max(c or x,x),max(d or y,y)
    end
    local function tile(x,y) cell(floor(x/256),floor(y/256)) end
    if self==primary then
        for x,ys in pairs(data.sites) do for y in pairs(ys) do tile(x,y) end end
    else
        for cy,row in pairs(maps[self].cells) do for cx in pairs(row) do cell(cx,cy) end end
        for _,z in ipairs(data.zones) do tile(z.x,z.y) tile(z.x+z.w-1,z.y+z.h-1) end
        api.typedBounds(self,tile)
    end
    return a,b,c,d
end
function grid:getMinX() local x=extent(self) return x end
function grid:getMinY() local _,y=extent(self) return y end
function grid:getMaxX() local _,_,x=extent(self) return x end
function grid:getMaxY() local _,_,_,y=extent(self) return y end
function grid:getWidth() local a,_,b=extent(self) if a then return b-a+1 end end
function grid:getHeight() local _,a,_,b=extent(self) if a then return b-a+1 end end
grid.gridX,grid.gridY=grid.getWidth,grid.getHeight
-- Version 251 server metadata belongs to an explicit grid inside this VM.
-- The projected streaming grid and its retained host objects are read-only.
do
    local stash={possibleStashes=ArrayList.new(),buildingsToDo=ArrayList.new()}
    local readMaps,stories=ArrayList.new(),ArrayList.new()
    local stashReady=false
    local metaBuilding={}
    StashSystem,StashBuilding=stash,{}
    RBBasic=RBBasic or {}
    function RBBasic.getUniqueRDSSpawned() return stories end
    function StashBuilding.new(name,x,y)
        return setmetatable({stashName=name,buildingX=x,buildingY=y},{__index=metaBuilding})
    end
    function metaBuilding:getName() return self.stashName end
    function api.hasStashMetadata() return stashReady end
    function api.resetStashMetadata()
        stash.possibleStashes,stash.buildingsToDo=ArrayList.new(),ArrayList.new()
        readMaps,stashReady=ArrayList.new(),false
    end
    function stash.getAlreadyReadMap() return readMaps end
    function stash.getPossibleStashes()
        if stash.init then stash.init() end
        return stash.possibleStashes
    end
    local function inside(v,def)
        return v.buildingX>def.x and v.buildingX<def.x2 and v.buildingY>def.y and v.buildingY<def.y2
    end
    function stash.isStashBuilding(def)
        if stash.init then stash.init() end
        for _,rows in ipairs({stash.possibleStashes,stash.buildingsToDo}) do
for i=0,rows:size()-1 do if inside(rows:get(i),def) then return true end end
        end
        return false
    end
    function stash.visitedBuilding(def)
        local rows=stash.getPossibleStashes()
        for i=rows:size()-1,0,-1 do if inside(rows:get(i),def) then rows:remove(i) end end
    end
    local function count(input,stride)
        local n=input:getInt()
        assert(n>=0 and n*stride<=input:remaining(),'invalid metadata count')
        return n
    end
    local function readStash(input,version)
        assert(version==251,'unsupported stash version')
        local function entries()
local list=ArrayList.new()
for i=1,count(input,10) do
    list:add(StashBuilding.new(input:getUTF(),input:getInt(),input:getInt()))
end
return list
        end
        local possible,pending=entries(),entries()
        local names=ArrayList.new()
        for i=1,count(input,2) do names:add(input:getUTF()) end
        return function()
stash.possibleStashes,stash.buildingsToDo,readMaps=possible,pending,names
stashReady=true
        end
    end
    function stash.load(input,version)
        local b=api.bufferCursor(input)
        local commit=readStash(b,version)
        commit()
        input:position(b:position())
    end
    local function sequence(out,list,write)
        out:putInt(list:size())
        for i=0,list:size()-1 do write(list:get(i),out) end
    end
    local function writeName(value,out) out:putUTF(value) end
    local function writeStash(v,out)
        out:putUTF(v.stashName)
        out:putInt(v.buildingX)
        out:putInt(v.buildingY)
    end
    function stash.save(out)
        if stashReady or stash.possibleStashes:size()+stash.buildingsToDo:size()+readMaps:size()>0 then
sequence(out,stash.possibleStashes,writeStash)
sequence(out,stash.buildingsToDo,writeStash)
sequence(out,readMaps,writeName)
        end
    end
    local function supported(self)
        assert(self~=primary and maps[self] and not maps[self].creation,'expected a detached grid')
        return maps[self]
    end
    local function writeRoom(r,b)
        b:putLong(r.metaId)
        b:putShort((r:isExplored() and 1 or 0)+(r.lightsActive and 2 or 0)
+(r.doneSpawn and 4 or 0)+(r:isRoofFixed() and 8 or 0))
    end
    local function writeBuilding(def,b)
        b:putLong(def.metaId)
        b:putBoolean(def:isAlarmed())
        b:putInt(def:getKeyId())
        b:putBoolean(def.seen==true)
        b:putBoolean(def:isHasBeenVisited())
        b:putInt(def.lootRespawnHour)
        b:putInt(def.alarmDecay)
    end
    local function index(rows,out,writer)
        local ids={}
        if rows then
for i=0,rows:size()-1 do
    local v=rows:get(i)
    if not v:isUserDefined() then
        local id=v.metaId
        assert(id~=nil and not ids[id],'missing or ambiguous metadata id')
        ids[id]=v
        if writer then writer(v,out) end
    end
end
        end
        return ids
    end
    local function dimensions(x1,y1,x2,y2,b)
        local n=(x2-x1+1)*(y2-y1+1)
        assert(x2>=x1 and y2>=y1 and n*8<=b:remaining(),'invalid grid extent')
    end
    local function writeCells(self,b)
        local x1,y1,x2,y2=extent(self)
        assert(x1,'empty grid')
        b:putInt(0x4d455441) b:putInt(251)
        b:putInt(x1) b:putInt(y1) b:putInt(x2) b:putInt(y2)
        dimensions(x1,y1,x2,y2,b)
        for x=x1,x2 do for y=y1,y2 do
local cell=cached(self,x,y)
if cell and cell.info then
    b:putInt(cell:getRoomCount(true))
    index(cell.roomList,b,writeRoom)
    b:putInt(cell:getBuildingCount(true))
    index(cell.buildings,b,writeBuilding)
else b:putInt(0) b:putInt(0) end
        end end
    end
    local function writeRecord(v,b) v:save(b) end
    local function writeTail(self,b,base)
        sequence(b,SafeHouse.getSafehouseList(),writeRecord)
        sequence(b,NonPvpZone.getAllZones(),writeRecord)
        sequence(b,maps[self].factions or Faction.getFactions(),writeRecord)
        sequence(b,DesignationZone.allZones,writeRecord)
        local at=b:position()
        b:putInt(0)
        stash.save(b)
        b:putInt(at,base+b:position())
        sequence(b,stories,writeName)
    end
    local function writeMeta(self,out,part)
        supported(self)
        local b=api.itemBuffer()
        if part==nil or part==0 then writeCells(self,b) end
        if part==nil or part==1 then writeTail(self,b,out:position()) end
        b:flip()
        out:put(b)
    end
    function grid:savePart(out,part,fromServer)
        assert(part==0 or part==1,'invalid grid part')
        writeMeta(self,out,part)
    end
    local function readRoom(b,def)
        local flags=b:getShort()
        assert(flags>=0 and flags<16,'unknown room flags')
        return function()
def:setExplored(flags%2==1)
def.lightsActive=floor(flags/2)%2==1
def.doneSpawn=floor(flags/4)%2==1
def:setRoofFixed(flags>=8)
        end
    end
    local function readBuilding(b,def)
        local alarm,key,seen,visited=b:getBoolean(),b:getInt(),b:getBoolean(),b:getBoolean()
        local hour,decay=b:getInt(),b:getInt()
        return function()
def:setAlarmed(alarm)
def:setKeyId(key)
def.seen=seen
def:setHasBeenVisited(visited)
def.lootRespawnHour,def.alarmDecay=hour,decay
        end
    end
    local function stageCells(self,b)
        local x1,y1,x2,y2=b:getInt(),b:getInt(),b:getInt(),b:getInt()
        dimensions(x1,y1,x2,y2,b)
        local actions={}
        local function stage(rows,size,read)
local n=count(b,size)
if n==0 then return end
local ids=index(rows)
for i=1,n do
    local id=b:getLong()
    local def=assert(ids[id],'unknown or repeated metadata id')
    ids[id]=nil
    actions[#actions+1]=read(b,def)
end
        end
        for x=x1,x2 do for y=y1,y2 do
local c=cached(self,x,y)
stage(c and c.info and c.roomList,10,readRoom)
stage(c and c.info and c.buildings,23,readBuilding)
        end end
        return actions
    end
    local function stageTail(self,b,version)
        local areas=api.stageMetaAreas(b,version)
        local factions=ArrayList.new()
        for i=1,count(b,9) do
local f=Faction.new()
f:load(b,version)
factions:add(f)
        end
        local zones,seen={},{}
        for i=1,count(b,36) do
local commit,id=api.stageDesignation(b,version)
assert(not seen[id],'duplicate designation')
seen[id]=true
zones[i]=commit
        end
        local limit=b:getInt()
        assert(limit>=b:position() and limit<=b:limit(),'invalid stash offset')
        local apply
        if limit>b:position() then
apply=readStash(b,version)
assert(b:position()==limit,'unknown stash data')
        end
        local names={}
        for i=1,count(b,2) do names[i]=b:getUTF() end
        return function()
maps[self].factions=factions
areas()
for _,commit in ipairs(zones) do commit() end
if apply then apply()
else
    stash.possibleStashes:clear()
    stash.buildingsToDo:clear()
    readMaps:clear()
    stashReady=false
end
stories:clear()
for _,name in ipairs(names) do stories:add(name) end
        end
    end
    function grid:wasLoaded() return maps[self].loaded==true end
    function grid:load(input)
        local state=supported(self)
        if not input then
local map=state.saved
if not map or not map:get('map_meta.bin') then return end
input=map:get('map_meta.bin'):slice()
        end
        local b=api.bufferCursor(input)
        assert(b:getInt()==0x4d455441 and b:getInt()==251,'unsupported map metadata')
        local changes=stageCells(self,b)
        local tail=stageTail(self,b,251)
        tail()
        for _,commit in ipairs(changes) do commit() end
        input:position(b:position())
        state.loaded=true
    end
    local function store(images,name,write,record)
        local b=api.itemBuffer()
        write(record,b)
        images[#images+1]={name,b}
    end
    local function cells(self,images,path,format,writer)
        local pending={}
        for cell in pairs(maps[self].pending) do pending[#pending+1]=cell end
        table.sort(pending,function(a,b)
if a:getX()==b:getX() then return a:getY()<b:getY() end
return a:getX()<b:getX()
        end)
        for _,cell in ipairs(pending) do
local name=path..'/'..string.format(format,cell:getX(),cell:getY())
store(images,name,writer,cell)
        end
        return pending
    end
    local function publish(self,map,images,pending)
        api.putSaveImages(map,images)
        for _,cell in ipairs(pending) do maps[self].pending[cell]=nil end
    end
    function grid:saveToSaveBufferMap(map,name,writer)
        supported(self)
        local b=api.itemBuffer()
        if type(writer)=='function' then writer(b) else writer:accept(b) end
        api.putSaveImages(map,{{name,b}})
    end
    function grid:saveCellsToSaveBufferMap(map,path,format,writer)
        supported(self)
        assert(format:match('^[%w_.-]*%%d[%w_.-]*%%d[%w_.-]*$'),'invalid cell name pattern')
        local images={}
        local pending=cells(self,images,path,format,function(c,b)
if type(writer)=='function' then writer(c,b) else writer:accept(c,b) end
        end)
        publish(self,map,images,pending)
    end
    function grid:saveToBufferMap(map)
        supported(self)
        local images={}
        store(images,'map_meta.bin',writeMeta,self)
        store(images,'map_zone.bin',grid.saveZone,self)
        store(images,'map_animals.bin',grid.saveAnimalZones,self)
        local pending=cells(self,images,'metagrid','metacell_%d_%d.bin',function(c,b) c:save(b) end)
        publish(self,map,images,pending)
    end
    function grid:save(output)
        local state=supported(self)
        if output then writeMeta(self,output)
        else
local map=SaveBufferMap.new()
self:saveToBufferMap(map)
state.saved=map
        end
    end
end
function grid:getCell(x,y)
    local a,b,c,d=extent(self)
    if a and x>=0 and y>=0 and a+x<=c and b+y<=d then return self:getCellData(a+x,b+y) end
end
grid.getCellDataAbs=grid.getCell
function grid:hasCell(x,y) return self:getCell(x,y)~=nil end
function grid:setCell(x,y,c)
    local a,b=extent(self)
    if a then self:setCellData(x+a,y+b,c)
    elseif c and x==0 and y==0 then self:setCellData(c:getX(),c:getY(),c) end
end
function grid:getCellOrCreate(x,y)
    local c=self:getCell(x,y)
    if c or self==primary then return c end
    local a,b=extent(self)
    local cx,cy=(a or 0)+x,(b or 0)+y
    c=IsoMetaCell.new(cx,cy)
    self:setCellData(cx,cy,c)
    return c
end
function grid:hasCellData(cx,cy)
    if self:getCellData(cx,cy) then return MetaCellPresence.LOADED end
    if self==primary then return nil end
    local a,b,c,d=extent(self)
    if not a or cx<a or cy<b or cx>c or cy>d then return MetaCellPresence.OUT_OF_BOUNDS end
    return MetaCellPresence.NOT_LOADED
end
function grid:isValidSquare(x,y)
    if self==primary then
        local row=snapshot(self).sites[x]
        if row and row[y] then return true end
        return nil
    end
    local a,b,c,d=extent(self)
    return a~=nil and x>=a*256 and x<(c+1)*256 and y>=b*256 and y<(d+1)*256
end
function grid:isValidChunk(x,y)
    if self==primary then
        if api.retainedChunk(x,y) then return true end
        return nil
    end
    return self:isValidSquare(x*8,y*8)
end
function grid:getRemovedBuildings()
    local state=maps[self]
    if not state.removed then state.removed=ArrayList.new() end
    return state.removed
end
function grid:processZones()
    for _,row in pairs(maps[self].cells) do
        for _,c in pairs(row) do
for _,chunk in pairs(c.chunkMap) do
    chunk:compactZoneArray()
    chunk:compactRoomDefArray()
end
        end
    end
end
local function adjacent(self,x,y,right,bottom,apply)
    for cy,row in pairs(maps[self].cells) do
        if cy>=y and cy<=bottom then
for cx,c in pairs(row) do
    if cx>=x and cx<=right and (cx~=x or cy~=y) then apply(c,cx*256,cy*256) end
end
        end
    end
end
-- Metadata creation applies only to script-owned grids. Scanning consumes
-- the supplied MapFiles archives, with no directory or host-world access.
local createdCells=setmetatable({},{__mode='k'})
function api.cellZoneGenerator(c)
    local d=maps[createdCells[c]]
    if d and d.generation then return d.generation.ZoneGenerator end
end
function api.cellTerrain(c,kind)
    local d=maps[api.terrainGrid(c)]
    if d and d.generation then return d.generation[kind] end
end
function grid:CreateStep1()
    if self==primary then return end
    local d=maps[self]
    if d.creation or d.created or d.loaded then return end
    local lots=api.stageMapLots(self)
    if not lots then return end
    local params=WorldGenParams.INSTANCE
    local left,top,right,bottom=params:getMinXCell(),params:getMinYCell(),params:getMaxXCell(),params:getMaxYCell()
    for _,value in ipairs({left,top,right,bottom}) do
        if type(value)~='number' or value%1~=0 or math.abs(value)>=8388608 then return end
    end
    if left>right or top>bottom then return end
    local biome=BiomeMap.new()
    d.generation={WgChunk=WorldGenChunk.new(params:getSeed(),nil,self),BiomeMap=biome,
        ZoneGenerator=ZoneGenerator.new(biome,self),Blending=Blending.new(),AttachmentsHandler=AttachmentsHandler.new()}
    d.bounds={min(lots.x,left),min(lots.y,top),max(lots.x2,right),max(lots.y2,bottom)}
    d.creation=lots
end
local function consolidate(self,lots)
    local buildings={}
    for _,row in ipairs(lots) do
        local c=row.value
        if row.existing then
c=row.existing
c.info,c.rooms,c.roomList,c.buildings=row.value.info,row.value.rooms,row.value.roomList,row.value.buildings
        else self:setCellData(row.x,row.y,c) end
        createdCells[c]=self
        for i=0,c.buildings:size()-1 do
local b=c.buildings:get(i)
c:addRooms(b:getRooms(),row.x*256,row.y*256)
c:addRooms(b:getEmptyOutside(),row.x*256,row.y*256)
buildings[#buildings+1]=b
        end
        for n,chunk in pairs(c.chunkMap) do
chunk:setZombieIntensity(max(0,LotHeader.getZombieIntensityForChunk(c.info,n%32,floor(n/32))))
        end
    end
    return buildings
end
function grid:CreateStep2()
    if self==primary then return end
    local d=maps[self]
    local lots=d.creation
    if not lots then return end
    for _,row in ipairs(lots) do
        local old=cached(self,row.x,row.y)
        if old~=row.existing or old and (old.info or old.roomList:size()>0 or old.buildings:size()>0)
or IsoLot.getHeader(row.x,row.y)~=row.value.info then
d.creation,d.bounds,d.generation=nil,nil,nil
return
        end
    end
    local buildings=consolidate(self,lots)
    self:initIncompleteCells()
    local sandbox=getSandboxOptions()
    local alarm=sandbox:getOptionByName('Alarm')
    local decay=sandbox:getOptionByName('AlarmDecay')
    local rate=alarm and alarm:getValue() or 4
    local adjust=({[2]=5,[3]=3,[5]=-3,[6]=-5})[rate] or 0
    local chance=(sandbox:doesPowerGridExist() and 9 or 11)+adjust
    for _,b in ipairs(buildings) do
        self:addRoomsToAdjacentCells(b)
        if b.rooms:size()>2 and rate~=1 then
b:setAlarmed(ZombRand(chance)==0)
if b:isAlarmed() then b.alarmDecay=sandbox:randomAlarmDecay(decay and decay:getValue() or 2) end
        end
    end
    d.created,d.creation=true,nil
    if api.loadGridBasements then api.loadGridBasements(self) end
end
function grid:Create()
    if self~=primary and not maps[self].loaded then
        self:CreateStep1()
        self:CreateStep2()
    end
end
function grid:addRoomsToAdjacentCells(b,defs)
    if self==primary or not api.detachedDefinition(b) then return end
    adjacent(self,b:getCellX(),b:getCellY(),b:getCellX2(),b:getCellY2(),function(c,x,y)
        c:addRooms(defs or b:getRooms(),x,y)
        if not defs then c:addRooms(b:getEmptyOutside(),x,y) end
    end)
end
function grid:removeRoomsFromAdjacentCells(defs,x,y,right,bottom,filter)
    if self==primary then return end
    if x==nil then
        if not api.detachedDefinition(defs) then return end
        x,y,right,bottom=defs:getCellX(),defs:getCellY(),defs:getCellX2(),defs:getCellY2()
        self:removeRoomsFromAdjacentCells(defs:getRooms(),x,y,right,bottom,-1)
        self:removeRoomsFromAdjacentCells(defs:getEmptyOutside(),x,y,right,bottom,-1)
    else
        adjacent(self,x,y,right,bottom,function(c) c:removeRooms(defs,filter) end)
    end
end
function grid:Dispose()
    if self==primary then return end
    for _,row in pairs(maps[self].cells) do for _,c in pairs(row) do c:Dispose() end end
    for _,v in ipairs(registered[self]) do v:Dispose() end
    registered[self]={}
    if maps[self].removed then maps[self].removed:clear() end
    maps[self]={cells={},pending={}}
    api.clearTypedGrid(self)
end
function grid:getMetaGridFromTile(x,y) return self:getCellData(math.modf(x/256),math.modf(y/256)) end
local function currentMeta(self)
    local map=api.currentChunkMap(self)
    if not map then return end
    local x,y=map.worldX,map.worldY
    local cx,cy=floor(x/32),floor(y/32)
    if x<0 then cx=cx-1 end
    if y<0 then cy=cy-1 end
    return self:getCellData(cx,cy),x-32*cx,y-32*cy
end
function grid:getCurrentCellData()
    local c=currentMeta(self)
    return c
end
function grid:getCurrentChunkData()
    local c,x,y=currentMeta(self)
    if c then return c:getChunk(x,y) end
end
function grid:AddToMeta(actor)
    local cell=api.terrainOwner(self)
    if not cell or not api.isPreviewActor(actor) or actor:getCell()~=cell then return end
    local d=maps[self]
    if not d.characters then d.characters=HashSet.new() end
    cell:getAddList():remove(actor)
    cell:Remove(actor)
    d.characters:add(actor)
end
function grid:RemoveFromMeta(actor)
    local cell=api.terrainOwner(self)
    if not cell or not api.isPreviewActor(actor) or actor:getCell()~=cell then return end
    local d=maps[self]
    if d.characters then d.characters:remove(actor) end
    cell:getRemoveList():remove(actor)
    cell:getAddList():remove(actor)
    cell:getObjectList():add(actor)
end
function grid:getChunkData(cx,cy)
    local x,y=cx*8,cy*8
    local out
    local data=snapshot(self)
    local cell=cached(self,floor(cx/32),floor(cy/32))
    if cell then return cell:getChunk(cx%32,cy%32) end
    for _,v in ipairs(data.zones) do
        if v:intersects(x,y,v.z,8,8) then
out=out or IsoMetaChunk.new()
out:addZone(v)
        end
    end
    for _,r in ipairs(data.rooms) do
        if intersects(r.x,r.y,r:getW(),r:getH(),x,y,x+8,y+8) then
out=out or IsoMetaChunk.new()
out:addRoom(r)
        end
    end
    if not out and self==primary and api.retainedChunk and api.retainedChunk(cx,cy) then
        out=IsoMetaChunk.new()
    end
    return out
end
function grid:getChunkDataFromTile(x,y) return self:getChunkData(floor(x/8),floor(y/8)) end
function grid:getZonesAt(x,y,z,out)
    local c=self:getChunkDataFromTile(x,y)
    if c then return c:getZonesAt(x,y,z,out) end
    return out or ArrayList.new()
end
function grid:getZoneAt(x,y,z)
    local c=self:getChunkDataFromTile(x,y)
    if c then return c:getZoneAt(x,y,z) end
end
function grid:isZoneAbove(v,other,x,y,z)
    if not v or v==other then return false end
    local ordered=self:getZonesAt(x,y,z)
    return ordered:indexOf(v)>ordered:indexOf(other)
end
function grid:getZonesIntersecting(x,y,z,w,h,out)
    out=out or ArrayList.new()
    local data=snapshot(self)
    local order=cells(data,x,y,w,h)
    if not order then
        local all=IsoMetaChunk.new()
        all.zones=data.zones
        all:getZonesIntersecting(x,y,z,w,h,out)
    else
        for _,key in ipairs(order) do
local c=cached(self,key[1],key[2]) or metaCell(data,key[1],key[2])
if c then c:getZonesIntersecting(x,y,z,w,h,out) end
        end
    end
    return out
end
function grid:getZoneWithBoundsAndType(x,y,z,w,h,kind)
    local zones=self:getZonesIntersecting(x,y,z,w,h)
    for i=0,zones:size()-1 do
        local v=zones:get(i)
        if v.x==x and v.y==y and v.z==z and v.w==w and v.h==h and
(v.type==kind or v.type and kind and v.type:lower()==kind:lower()) then return v end
    end
end
function grid:getRoomAt(x,y,z)
    local c=self:getChunkDataFromTile(x,y)
    if c then return c:getRoomAt(x,y,z) end
end
function grid:getEmptyOutsideAt(x,y,z)
    local c=self:getChunkDataFromTile(x,y)
    if c then return c:getEmptyOutsideAt(x,y,z) end
end
local function matching(self,method,x,y,w,h,include,out)
    local data=snapshot(self)
    local order=cells(data,x,y,w,h)
    if not order then
        local all=IsoMetaChunk.new()
        all.rooms=data.rooms
        all[method](all,x,y,w,h,include,out)
    else
        for _,key in ipairs(order) do
local c=cached(self,key[1],key[2]) or metaCell(data,key[1],key[2])
if c then c[method](c,x,y,w,h,include,out) end
        end
    end
end
function grid:getRoomsIntersecting(...) matching(self,'getRoomsIntersecting',...) end
function grid:getBuildingsIntersecting(...) matching(self,'getBuildingsIntersecting',...) end
function grid:countRoomsIntersecting(x,y,w,h)
    local out=ArrayList.new()
    self:getRoomsIntersecting(x,y,w,h,out)
    return out:size()
end
function grid:countNearbyBuildingsRooms(player)
    return self:countRoomsIntersecting(floor(player:getX())-20,floor(player:getY())-20,40,40)
end
local function buildingBounds(self,x,y,padding)
    for _,b in ipairs(snapshot(self).buildings) do
        if x>=b.x-padding and y>=b.y-padding and x<b.x2+padding and y<b.y2+padding then return b end
    end
end
function grid:getBuildingAt(x,y,z)
    if z==nil then return buildingBounds(self,x,y,0) end
    local r=self:getRoomAt(x,y,z) or self:getEmptyOutsideAt(x,y,z)
    if r then return r:getBuilding() end
end
function grid:getBuildingAtRelax(x,y) return buildingBounds(self,x,y,1) end
function grid:getAssociatedBuildingAt(x,y,dir)
    local function at(dx,dy)
        local c=self:getChunkDataFromTile(x+dx,y+dy)
        if c then return c:getAssociatedBuildingAt(x,y) end
    end
    if dir then return at(dir:dx(),dir:dy()) end
    local a,b=x%8,y%8
    return at(0,0) or a==7 and at(1,0) or a==0 and at(-1,0) or b==0 and at(0,-1)
        or (a==0 or b==0) and at(-1,-1) or (a==7 or b==7) and at(1,1)
        or (a==0 or b==7) and at(-1,1) or (a==7 or b==0) and at(1,-1) or nil
end
function getZone(x,y,z) return primary:getZoneAt(x,y,z) end
function getZones(x,y,z) return primary:getZonesAt(x,y,z) end
function square:getZone()
    local grid=api.squareGrid(self)
    if grid then return grid:getZoneAt(self:getX(),self:getY(),self:getZ()) end
end
local function ground(sq)
    local site=leases[sq]
    if site and api.groundZones then
        local matches=api.groundZones(site.x,site.y,false)
        if not site.covered then matches.complete=false end
        return matches
    end
end
local function eachZone(sq,apply)
    if api.privateSquare and api.privateSquare(sq) then
        local grid=api.squareGrid(sq)
        if not grid then return end
        local zones=grid:getZonesAt(sq:getX(),sq:getY(),0)
        for i=0,zones:size()-1 do
local v=zones:get(i)
if apply(v.type,v.name) then return true end
        end
        return false
    end
    local native=ground(sq)
    if native then
        for _,row in ipairs(native) do if apply(row.kind,row.name) then return true end end
    end
    for _,v in ipairs(registered[primary]) do
        if v:contains(sq:getX(),sq:getY(),0) and apply(v.type,v.name) then return true end
    end
    if native and native.complete then return false end
end
function api.previewZoneMatches(x,y,name)
    for _,v in ipairs(registered[primary]) do
        if (v.name==name or v.type==name) and v:contains(x,y,0) then return true end
    end
    return false
end
function api.privateZoneMatches(sq,expected)
    return eachZone(sq,function(kind,name) return kind==expected or name==expected end)==true
end
function api.zoneSelectorIDs(sq,ids,out)
    if not leases[sq] and not (api.privateSquare and api.privateSquare(sq)) then return false end
    local found=false
    local function append(s)
        local id=s and s:find('%S') and ids[s]
        if id and id>=0 then out[#out+1]=id end
        return #out>=32
    end
    local complete=eachZone(sq,function(kind,name)
        found=true
        return append(kind) or append(name)
    end)
    return found or complete~=nil
end
function api.utilityZones(sq,water)
    local target=water and 'NoWater' or 'NoPower'
    return eachZone(sq,function(kind) return kind=='NoPowerOrWater' or kind==target end)
end
local function zoneName(sq,expected,default)
    local value
    local complete=eachZone(sq,function(kind,name)
        if kind==expected then value=name return true end
    end)
    if value~=nil then return value end
    if complete==false then return default end
end
function square:getSquareZombiesType() return zoneName(self,'ZombiesType') end
function square:getZombiesType()
    local result
    eachZone(self,function(kind,name)
        if kind and kind:lower()=='zombiestype' then result=name return true end
    end)
    return result
end
function square:isNoGas() return eachZone(self,function(kind) return kind=='NoGas' end) end
function square:getZoneType()
    local zone=self:getZone()
    if zone then return zone:getType() end
end
function square:hasRoomDef() return self:getRoom()~=nil and self:getRoomDef()~=nil end
function square:isRuralExtraFussy()
    local kind=self:getZoneType()
    if kind=='TownZone' or kind=='TownZones' or kind=='TrailerPark' then return false end
    local value=self:getSquareRegion()
    if value~=nil then return value=='General' end
end
function square:getSquareRegion()
    if api.privateSquare and api.privateSquare(self) then return zoneName(self,'Region','General') end
    local site=leases[self]
    if not site then return nil end
    local native=api.groundZoneName and api.groundZoneName(site.x,site.y,true)
    if native and (native~='General' or site.covered) then return native end
    for _,v in ipairs(registered[primary]) do
        if v.type=='Region' and v:contains(site.x,site.y,0) then return v.name end
    end
end
function square:isRural()
    local region=self:getSquareRegion()
    if region~=nil then return region=='General' end
end
do
    local variants={'Base.Generator','Base.Generator_Blue','Base.Generator_Yellow','Base.Generator_Old'}
    local function spawn(sq,count)
        if not api.scratchSquare(sq) then return end
        local owner=sq:getCell()
        if not api.scratchCell(owner) or owner:getGridSquare(sq:getX(),sq:getY(),sq:getZ())~=sq then return end
        local item=InventoryItemFactory.CreateItem(variants[1+ZombRand(count)])
        if item and api.editablePreview(item) then IsoGenerator.new(item,owner,sq) end
    end
    function square:spawnRandomNewGenerator() spawn(self,3) end
    function square:spawnRandomGenerator()
        if not api.scratchSquare(self) then return end
        if self:isRural() then spawn(self,4) else self:spawnRandomNewGenerator() end
    end
end
"#;

const TILE_LIGHTING: &str = r#"
local square,f,channel,api=...
local grid=IsoGridSquare
local darkStep,recalcTime,lightcache=f(0.06),0,0
function grid.getDarkStep() return darkStep end
function grid.setDarkStep(value) darkStep=f(value) end
function grid.getRecalcLightTime() return recalcTime end
function grid.setRecalcLightTime(value) recalcTime=f(value) end
function grid.getLightcache() return lightcache end
function grid.setLightcache(value) lightcache=value end
local result={}
local rmt={__index=result,__metatable=false}
grid.ResultLight={RLF_NONE=0,RLF_ROOMLIGHT=1,RLF_TORCH=2}
function grid.ResultLight.new()
    return setmetatable({id=0,x=0,y=0,z=0,radius=0,r=0,g=0,b=0,flags=0},rmt)
end
function result:copyFrom(source)
    self.id,self.x,self.y,self.z=source.id,source.x,source.y,source.z
    self.radius,self.r,self.g,self.b,self.flags=source.radius,source.r,source.g,source.b,source.flags
    return self
end
local lighting={}
local mt={__index=lighting,__metatable=false}
local function make(server)
    return setmetatable({server=server,los=0,verts={},components={},lights={},lightsCount=0},mt)
end
function lighting:resultLightCount() return self.lightsCount end
function lighting:getResultLight(index) return self.lights[index] end
grid.Lighting={new=function() return make(false) end}
ServerLOS=ServerLOS or {}
ServerLOS.ServerLighting={new=function() return make(true) end}
local sharedColor
function lighting:lightInfo()
    if self.server then
        if not sharedColor then sharedColor=ColorInfo.new() end
        sharedColor.r,sharedColor.g,sharedColor.b=1,1,1
        return sharedColor
    end
    if not self.color then self.color=ColorInfo.new() end
    return self.color
end
function lighting:lightverts(i,value)
    if self.server then return value==nil and 0 or nil end
    assert(i>=0 and i<8 and i%1==0,'invalid lighting vertex')
    if value==nil then return self.verts[i] or 0 end
    if not self.server then self.verts[i]=value end
end
function lighting:reset()
    self.los=0
    self.lights,self.lightsCount={},0
    if not self.server then
        self.components={}
        self:lightInfo():set(0,0,0,1)
    end
end
local function visibility(key,mask)
    local function flag(v,value)
        local old=math.floor(v.los/mask)%2==1
        if value==nil then return old end
        if old~=value then v.los=v.los+(value and mask or -mask) end
    end
    lighting['b'..key]=flag
    local function get(sq,i)
        local record=sq.lighting and sq.lighting[i+1]
        return record~=nil and grid.ILighting['b'..key](record)
    end
    square['is'..key]=get
    if key~='CouldSee' then square['get'..key]=get end
    square[key=='Seen' and 'setIsSeen' or 'set'..key]=function(sq,i,value)
        if not sq.lighting then sq.lighting={ServerLOS.ServerLighting.new()} end
        local record=sq.lighting[i+1]
        if record then grid.ILighting['b'..key](record,value==true) end
    end
end
visibility('Seen',1)
visibility('CouldSee',2)
visibility('CanSee',4)
function square:CalcVisibility(index,actor,visibilityData)
    if not api.scratchSquare(self) or not api.isPreviewActor(actor) or actor:getCell()~=self:getCell()
        or index<0 or index>=4 or index%1~=0 then return end
    self.lighting=self.lighting or {}
    if not self.lighting[index+1] then self.lighting[index+1]=make(isServer()) end
    local lamp=self.lighting[index+1]
    lamp:bCanSee(false)
    lamp:bCouldSee(false)
    if not isServer() and actor:isDead() and not actor.reanimatedCorpse then
        lamp:bSeen(true)
        lamp:bCanSee(true)
        lamp:bCouldSee(true)
        return
    end
    local info=actor:getLightInfo2()
    local origin=info.square
    if not origin or not self:getChunk() then return end
    local dx,dy=f(info.x-f(self:getX()+0.5)),f(info.y-f(self:getY()+0.5))
    local delta,dir=Vector2.new(dx,dy),Vector2.new(info.angleX,info.angleY)
    local dist=delta:getLength()
    delta:normalize()
    dir:normalize()
    local dot=origin==self and -1 or delta:dot(dir)
    if not isServer() and dist<f(visibilityData:getNoiseDistance()*f(1-visibilityData:getFatigue()))
        and not actor:hasTrait(CharacterTrait.DEAF) then dot=-1 end
    local see=LosUtil.lineClearCached(self:getCell(),self:getX(),self:getY(),self:getZ(),
        math.floor(info.x),math.floor(info.y),math.floor(info.z),false,index)~=LosUtil.TestResults.Blocked
    lamp:bCouldSee(see)
    if not see or dot>visibilityData:getCone() then return end
    local room=self:getRoom()
    if room and room.def then
        local radius=origin:getBuilding()==room:getBuilding() and 50 or 10
        if not room.def:isExplored() and not (isServer() and actor.isGhostMode and actor:isGhostMode())
and IsoUtils.DistanceManhatten(info.x,info.y,self:getX(),self:getY())<radius
and self:getZ()==math.floor(info.z) then
room.def:setExplored(true)
room:onSee()
room.seen=0
        end
        lamp:bCanSee(true)
        lamp:bSeen(true)
        lamp:targetDarkMulti(1)
    end
end
local function light(sq,i)
    if not sq.lighting then sq.lighting={ServerLOS.ServerLighting.new()} end
    return sq.lighting[i+1]
end
local function component(name)
    local key=name:sub(1,1):lower()..name:sub(2)
    local function property(self,value)
        if value==nil then return self.components[key] or 0 end
        if not self.server then self.components[key]=f(value) end
    end
    lighting[key]=property
    return property
end
local function darkness(name)
    component(name)
    local member=name:sub(1,1):lower()..name:sub(2)
    square['get'..name]=function(self,i)
        local record=light(self,i)
        if record then return grid.ILighting[member](record) end
    end
    square['set'..name]=function(self,i,value)
        local record=light(self,i)
        if record then grid.ILighting[member](record,value) end
    end
end
darkness('DarkMulti')
darkness('TargetDarkMulti')
local function rgb(name,bit)
    local field='lightInfluence'..name
    component('LampostTotal'..name)
    square['getLampostTotal'..name]=function(self) return grid.ILighting['lampostTotal'..name](light(self,0)) end
    square['setLampostTotal'..name]=function(self,value) grid.ILighting['lampostTotal'..name](light(self,0),value) end
    square['getLightInfluence'..name]=function(self) return self[field] end
    square['setLightInfluence'..name]=function(self,list) self[field]=list end
    square['Get'..name..'LightLevel']=function(self) return math.floor((self.lightLevel or 0)/2^bit)%256 end
    square['Set'..name..'LightLevel']=function(self,value)
        self.lightLevel=channel(self.lightLevel or 0,bit,value)
    end
end
rgb('R',16)
rgb('G',8)
rgb('B',0)
do
    -- Keep one dispatch surface for server, editable and cached lighting.
    -- Each backend owns its own visibility bit order and mutation rules.
    grid.ILighting={}
    for _,name in ipairs({'bCanSee','bCouldSee','bSeen','darkMulti','getResultLight','lampostTotalB','lampostTotalG','lampostTotalR','lightverts','reset','resultLightCount','targetDarkMulti','lightInfo'}) do
        grid.ILighting[name]=function(backend,...) return backend[name](backend,...) end
    end
    local cache,room={},{}
    local class={ROOM_SPAWN_DIST=50,JNILighting=cache,VisibleRoom=room}
    LightingJNI=class
    local visible,torches,counters={},{},{[0]=0,0,0,0}
    setmetatable(visible,{__index=function(t,i)
        local list=ArrayList.new()
        t[i]=list
        return list
    end})
    function class.new() return setmetatable({},{__index=class,__metatable=false}) end
    function class.doInvalidateGlobalLights(i)
        Core.dirtyGlobalLightsCount=(Core.dirtyGlobalLightsCount or 0)+1
    end
    function class.getUpdateCounter(i) return counters[i] end
    function class.getTorches(out)
        for _,t in ipairs(torches) do out:add(t) end
    end
    function class.getTorchIndexById(id)
        for i,t in ipairs(torches) do if t.id==id then return i-1 end end
        return -1
    end
    do
        local torch={}
        IsoGameCharacter=IsoGameCharacter or {}
        IsoGameCharacter.TorchInfo=torch
        local meta={__index=torch,__metatable=false}
        local pool
        local function entries()
if not pool then pool=ObjectPool.new(torch.new,'TorchInfo.TorchInfoPool') end
return pool
        end
        function torch.new()
return setmetatable({id=0,x=0,y=0,z=0,r=0,g=0,b=0,angleX=0,angleY=0,
    dist=0,strength=0,cone=false,dot=0,focusing=0},meta)
        end
        function torch.alloc() return entries():alloc() end
        function torch.release(item) entries():release(item) end
        function torch:set(source,item)
if item then
    local facing=source:getLookVector(Vector2.new())
    self.x,self.y,self.z=source:getX(),source:getY(),source:getZ()
    self.r,self.g,self.b=1,f(0.8235294),f(0.7058824)
    self.angleX,self.angleY=facing.x,facing.y
    self.dist,self.strength=item:getLightDistance(),item:getLightStrength()
    self.cone,self.dot,self.focusing=item:isTorchCone(),item:getTorchDot(),0
else
    local car,lamp=source:getVehicle(),source:getLight()
    local script=car and car:getScript()
    -- A parked cabin has no physics pose. Do not invent a world
    -- position or direction for a light whose transform is absent.
    if not lamp or not script or not script.getExtents or not car.getWorldPos or not car.getForwardVector then return end
    local size=script:getExtents()
    local v=Vector3f.new()
    v:set(f(f(lamp.offset.x*size.x)/2),0,f(f(lamp.offset.y*size.z)/2))
    car:getWorldPos(v,v)
    self.x,self.y,self.z=v.x,v.y,v.z
    self.r,self.g,self.b=lamp.r,lamp.g,lamp.b
    local dir=car:getForwardVector(v)
    local sign=source:getId():find('Rear',1,true) and -1 or 1
    self.angleX,self.angleY=sign*dir.x,sign*dir.z
    self.dist,self.strength=source:getLightDistance(),source:getLightIntensity()
    self.cone,self.dot,self.focusing=true,lamp.dot,math.modf(source:getLightFocusing())
end
return self
        end
        local function retire(index)
local entry=table.remove(torches,index+1)
entry.id=0
torch.release(entry)
        end
        function class.checkTorch(source,item,id)
local part=id==nil
if part then id,item=item,nil end
local index=class.getTorchIndexById(id)
if part then
    local lamp=source:getLight()
    if not lamp or not lamp:getActive() then
        if index~=-1 then retire(index) end
        return
    end
end
local entry=index==-1 and torch.alloc() or torches[index+1]
if not entry:set(source,item) then
    if index==-1 then torch.release(entry) else retire(index) end
    return
end
if entry.id==0 then entry.id=id end
if index==-1 then torches[#torches+1]=entry end
        end
        function class.checkPlayerTorches(player,i)
local items=ArrayList.new()
player:getActiveLightItems(items)
local count=math.min(4,items:size())
for j=0,count-1 do class.checkTorch(player,items:get(j),i*4+j+1) end
return count
        end
        function class.clearPlayerTorches(i,count)
for j=count,3 do
    local k=class.getTorchIndexById(i*4+j+1)
    if k~=-1 then retire(k) break end
end
        end
    end
    local roomMeta={__index=room,__metatable=false}
    local known=setmetatable({},{__mode='k'})
    local pool
    local function rooms()
        if not pool then pool=ObjectPool.new(room.new,'VisibleRoom.pool') end
        return pool
    end
    function room.new()
        local value=setmetatable({cellX=0,cellY=0,metaId=0},roomMeta)
        known[value]=true
        return value
    end
    function room:set(x,y,id)
        if known[x] then x,y,id=x.cellX,x.cellY,x.metaId end
        self.cellX,self.cellY,self.metaId=x,y,id
        return self
    end
    function room:equals(x,y,id)
        if y==nil then
if not known[x] then return false end
x,y,id=x.cellX,x.cellY,x.metaId
        end
        return x==self.cellX and y==self.cellY and id==self.metaId
    end
    function room.alloc() return rooms():alloc() end
    function room:release() rooms():release(self) end
    function room.releaseAll(list) rooms():releaseAll(list) end
    function class.getVisibleRooms(i) return visible[i] end
    function class.isRoomVisible(i,x,y,id)
        local list=visible[i]
        for k=0,list:size()-1 do if list:get(k):equals(x,y,id) then return true end end
        local player=getSpecificPlayer(i)
        local def=player and player:getCurrentRoomDef()
        local building=def and def:getBuilding()
        return building~=nil and x==building:getCellX() and y==building:getCellY() and id==def.metaId
    end
    local cacheMeta={__index=cache,__metatable=false}
    local function vertexArray()
        local values={}
        for i=0,7 do values[i]=-16777216 end
        return values
    end
    function cache.new(index,sq)
        return setmetatable({playerIndex=index,square=sq,color=ColorInfo.new(),vis=0,cacheDarkMulti=0,
cacheTargetDarkMulti=0,verts=vertexArray(),updateTick=-1,lightsCount=0,lights={},lightLevel=0},cacheMeta)
    end
    function cache:reset()
        self.updateTick,self.vis,self.lightLevel,self.lightsCount=-1,0,0,0
        self.verts=vertexArray()
        self.cacheDarkMulti,self.cacheTargetDarkMulti=0,0
        self.color:set(0,0,0,1)
    end
    local function requireRead(value)
        if value~=nil then error('cached lighting cannot be written directly') end
    end
    function cache:lightverts(i,value)
        requireRead(value)
        return assert(self.verts[i],'invalid lighting vertex')
    end
    for _,c in ipairs({'R','G','B'}) do
        cache['lampostTotal'..c]=function(self,value) requireRead(value) return 0 end
    end
    function cache:bSeen(value)
        local old=self.vis%2==1
        if value==nil then return old end
        if old~=value then self.vis=self.vis+(value and 1 or -1) end
    end
    function cache:bCanSee(value) requireRead(value) return math.floor(self.vis/2)%2==1 end
    function cache:bCouldSee(value) requireRead(value) return math.floor(self.vis/4)%2==1 end
    function cache:darkMulti(value) requireRead(value) return self.cacheDarkMulti end
    function cache:targetDarkMulti(value) requireRead(value) return self.cacheTargetDarkMulti end
    function cache:lightInfo() return self.color end
    function cache:resultLightCount() return self.lightsCount end
    function cache:getResultLight(i) return self.lights[i] end
    -- Decode a complete packed CPU snapshot. A missing native provider
    -- leaves an instance at its last published values.
    function cache:readSnapshot(data,tick)
        assert(type(data)=='table' and #data>=14,'short square lighting snapshot')
        local count=data[14]
        assert(count>=0 and count<=6 and count%1==0 and #data>=14+6*count,'invalid square light count')
        local function rgb(v)
return f((v%256)/255),f((math.floor(v/256)%256)/255),f((math.floor(v/65536)%256)/255)
        end
        local verts=vertexArray()
        local player=self.playerIndex>=0 and getSpecificPlayer(self.playerIndex)
        local dz=player and self.square:getZ()-math.floor(player:getZ()) or 0
        for i=0,7 do
local packed=data[6+i]
local gain=dz< -1 or dz==-1 and i<4
local color=-16777216
for shift=0,2 do
    local v=math.floor(packed/256^shift)%256
    if gain then v=math.floor(f(v*f(0.85))) end
    color=color+v*256^shift
end
verts[i]=color
        end
        local rows={}
        for i=0,count-1 do
local k=15+i*6
local item=grid.ResultLight.new()
item.id,item.x,item.y,item.z,item.radius=data[k],data[k+1],data[k+2],data[k+3]-32,data[k+4]
item.r,item.g,item.b=rgb(data[k+5])
item.flags=math.floor(data[k+5]/16777216)%256
rows[i]=item
        end
        local r,g,b=rgb(data[2])
        self.color:set(r,g,b,1)
        self.vis,self.verts,self.lightLevel=data[1]%8,verts,data[5]
        self.cacheDarkMulti,self.cacheTargetDarkMulti=f(data[3]/100000),f(data[4]/100000)
        self.lightsCount,self.lights,self.updateTick=count,rows,tick
        if self.playerIndex>=0 then counters[self.playerIndex]=tick end
    end
    local smoothCone,smoothLuma=0,0
    function class.coneToDegrees(cone) return f(180+f(cone*180)) end
    function class.degreesToCone(degrees) return f(f(degrees-180)/180) end
    function class.getLumaInverted(player)
        local sq=player:getSquare()
        local dir=player:getDir()
        local i=IsoPlayer.getPlayerIndex()
        local function luminance(tile)
local color=tile and tile:getLightInfo(i)
if not color then return 0 end
return f(f(f(color.r*f(0.299))+f(color.g*f(0.587)))+f(color.b*f(0.114)))
        end
        return f(1-math.max(luminance(sq),luminance(sq and dir and sq:getAdjacentSquare(dir))))
    end
    function class.calculateVisionCone(player)
        local daylight=getClimateManager():getDayLightStrength()
        local dark=f(1-daylight)
        local stats,mood,v=player:getStats(),player:getMoodles(),player:getVehicle()
        local cone=v and f(324-f(540*dark)) or math.min(144,f(144-f(72*stats:get(CharacterStat.FATIGUE))))
        if stats:isAtMaximum(CharacterStat.FATIGUE) then cone=f(cone-36) end
        if mood:getMoodleLevel(MoodleType.DRUNK)>=2 then cone=f(cone-f(f(0.36)*stats:get(CharacterStat.INTOXICATION))) end
        if mood:getMoodleLevel(MoodleType.PANIC)==4 then cone=f(cone-36) end
        if not v then
local luma=class.getLumaInverted(player)
if not PZMath.equal(smoothLuma,luma,0.1) then smoothLuma=PZMath.lerp(smoothLuma,luma,0.1) end
local low=player:isInARoom() and smoothLuma or math.min(dark,smoothLuma)
cone=math.max(18,math.min(180,f(cone-f(126*low))))
if player:hasTrait(CharacterTrait.EAGLE_EYED) then cone=f(cone+f(36*daylight)) end
        end
        if player:hasTrait(CharacterTrait.NIGHT_VISION) then cone=f(cone+f(36*dark)) end
        if v and v:getHeadlightsOn() and v:getHeadlightCanEmmitLight() then cone=math.max(36,cone) end
        cone=math.max(18,math.min(360,f(cone*player:getWornItemsVisionMultiplier())))
        if not PZMath.equal(smoothCone,cone,0.033) then smoothCone=PZMath.lerp(smoothCone,cone,0.033) end
        return class.degreesToCone(smoothCone)
    end
end
function square:getVertLight(i,player)
    local v=light(self,player)
    if v then return v:lightverts(i) end
end
function square:setVertLight(i,value,player)
    local v=light(self,player)
    if v then v:lightverts(i,value) end
end
function square:getLightInfo(i)
    if self.lightInfo then return self.lightInfo[i+1] end
end
function square:cacheLightInfo()
    self.lightInfo=self.lightInfo or {}
    self.lightInfo[1]=light(self,0):lightInfo()
end
function square:setLightInfoServerGUIOnly(value)
    self.lightInfo=self.lightInfo or {}
    self.lightInfo[1]=value
end
function square:getLightLevel2()
    local sample=LightingJNI.JNILighting.new(-1,self)
    local info=sample:lightInfo()
    return math.max(info.r,info.g,info.b)
end
function square:getLightLevel(player)
    local v=light(self,player)
    if v then
        local info=v:lightInfo()
        return math.max(info.r,info.g,info.b)
    end
end
do
    local function emitter(sq)
        return getWorld():getFreeEmitter(f(sq:getX()+0.5),f(sq:getY()+0.5),sq:getZ())
    end
    function square:playSound(file,...)
        return emitter(self):playSound(file,...)
    end
    function square:playSoundLocal(file) return emitter(self):playSoundImpl(file,self) end
    local manager={}
    FishSplashSoundManager=manager
    local function distance(sq)
        return FMODParameterUtils.getClosestListenerDistanceSquared(f(sq:getX()+0.5),f(sq:getY()+0.5),sq:getZ())
    end
    local function compare(a,b)
        local u,v=distance(a),distance(b)
        return u>v and 1 or (u<v and -1 or 0)
    end
    function manager.new()
        return setmetatable({squares={},soundTime={0,0,0,0,0,0},comp=compare},{__index=manager,__metatable=false})
    end
    manager.instance=manager.new()
    function manager:addSquare(sq)
        for _,v in ipairs(self.squares) do if v==sq then return end end
        self.squares[#self.squares+1]=sq
    end
    function manager:getFreeSoundSlot(now)
        local oldest=1
        for i=2,6 do if self.soundTime[i]<self.soundTime[oldest] then oldest=i end end
        return now-self.soundTime[oldest]<3000 and -1 or oldest-1
    end
    function manager:update()
        if #self.squares==0 then return end
        local order={}
        for i,sq in ipairs(self.squares) do order[sq]=i end
        table.sort(self.squares,function(a,b)
local relation=self.comp(a,b)
return relation<0 or relation==0 and order[a]<order[b]
        end)
        local now=getTimestampMs()
        for i=1,math.min(6,#self.squares) do
local sq=self.squares[i]
if distance(sq)<=400 then
    local index=self:getFreeSoundSlot(now)
    if index<0 then break end
    sq:playSoundLocal('FishBreath')
    self.soundTime[index+1]=now
end
        end
        self.squares={}
    end
    local splash,images={},{}
    grid.WaterSplashData=splash
    function grid.initWaterSplashCache()
        for i=0,79 do
local kind=i<16 and 'Small0' or i<48 and 'Big0' or 'Big1'
images[i]=Texture.getSharedTexture('media/textures/waterSplashes/WaterSplash'..kind..'_'..i..'.png')
        end
        grid.isWaterSplashCacheInitialised=true
    end
    function splash.new()
        return setmetatable({dx=0,dy=0,frame=-1,size=0,isBigSplash=false,frameCount=0,
frameCacheShift=0,unPausedAccumulator=0},{__index=splash,__metatable=false})
    end
    function splash:getTexture()
        if not grid.isWaterSplashCacheInitialised then grid.initWaterSplashCache() end
        return images[math.modf(f(self.frame*(self.frameCount-1)))+self.frameCacheShift]
    end
    function splash:init(count,shift,random,dx,dy)
        self.frame,self.frameCount,self.frameCacheShift=0,count,shift
        self.unPausedAccumulator=IsoCamera.frameState.unPausedAccumulator
        self.dx,self.dy,self.size=f(dx),f(dy),random and ZombRandFloat(0.25,0.75) or 0.5
    end
    function splash:initSmallSplash(dx,dy)
        self:init(16,0,true,dx,dy)
        self.isBigSplash=false
    end
    function splash:initBigSplash(dx,dy)
        self:init(32,16+32*ZombRand(2),false,dx,dy)
        self.isBigSplash=true
    end
    local function elapsed(self,now)
        if now<self.unPausedAccumulator then self.unPausedAccumulator=0 end
        return f(self.frame+f(f(0.0166)*f(now-self.unPausedAccumulator)))
    end
    function splash:update()
        local state=IsoCamera.frameState
        local now=state.unPausedAccumulator
        local frame=elapsed(self,now)
        if not state.paused and now>self.unPausedAccumulator then
if frame>1 then self.frame,self.unPausedAccumulator=-1,0
else self.frame,self.unPausedAccumulator=frame,now end
        end
    end
    function splash:isSplashNow()
        if not IsoCamera.frameState.paused and self.frame>=0 and self.frame<=1
        and elapsed(self,IsoCamera.frameState.unPausedAccumulator)>1.5 then self.frame=-1 end
        return self.frame>=0 and self.frame<=1
    end
    function square:startWaterSplash(big,dx,dy)
        if dx==nil then dx,dy=f(ZombRandFloat(0,0.5)-0.25),f(ZombRandFloat(0,0.5)-0.25) end
        if not self:isSeenByAnyLocalPlayer() then return end
        local data=self.waterSplashData or splash.new()
        self.waterSplashData=data
        if data:isSplashNow() then return end
        if big then data:initBigSplash(dx,dy) else data:initSmallSplash(dx,dy) end
        manager.instance:addSquare(self)
    end
    function square:shouldRenderFishSplash(i)
        local objects=self:getObjects()
        if objects:size()~=1 then return false end
        local first=objects:get(0)
        if first.hasAttachedAnimSprites and first:hasAttachedAnimSprites() then return false end
        return self:getChunk()~=nil and self:isCouldSee(i) and self.waterSplashData~=nil and self.waterSplashData:isSplashNow()
    end
end
"#;

const WATER_FLOW: &str = r#"
local tiles,f=...
local max,min,sqrt,abs,floor=math.max,math.min,math.sqrt,math.abs,math.floor
local pi,halfPi,tau=f(math.pi),f(math.pi/2),f(math.pi*2)
local deg,rad,correction=f(180/pi),f(math.pi/180),f(0.28086)
local sine={}
for i=0,359 do sine[i]=f(math.sin(f(i*rad))) end
FastTrig360={}
function FastTrig360.sin(angle)
    return sine[floor(PZMath.wrap(f(angle*deg),0,360))%360]
end
function FastTrig360.cos(angle) return FastTrig360.sin(f(angle+halfPi)) end
function FastTrig360.approximateAtan2(y,x)
    if x==0 then return y>0 and halfPi or y<0 and -halfPi or 0 end
    local z=f(y/x)
    if abs(z)<1 then
        local r=f(z/f(1+f(f(correction*z)*z)))
        if x<0 then return f(r+(y<0 and -pi or pi)) end
        return r
    end
    local r=f(halfPi-f(z/f(f(z*z)+correction)))
    return y<0 and f(r-pi) or r
end
local point,lookup={},{}
local pmt,lmt={__index=point,__metatable=false},{__index=lookup,__metatable=false}
WaterFlowObject,WaterFlowLookup={},{}
function WaterFlowObject.new(x,y,radians,speed)
    return setmetatable({x=x or 0,y=y or 0,radians=f(radians or 0),speed=f(speed or 0),distance=0},pmt)
end
function point:distSq(other)
    return IsoUtils.DistanceToSquared(f(self.x),f(self.y),f(other.x),f(other.y))
end
function point:isLeaf() return self.kdLeft==nil and self.kdRight==nil end
function point:compareTo(other)
    if other.distance==self.distance then return 0 end
    return other.distance<self.distance and -1 or 1
end
function WaterFlowLookup.new() return setmetatable({},lmt) end
function lookup:clear() self.root=nil end
function lookup:insert(p)
    if not self.root then self.root=p return end
    local node,axis,seen=self.root,'x',{}
    while node and node~=p and not seen[node] do
        seen[node]=true
        local side=p[axis]<node[axis] and 'kdLeft' or 'kdRight'
        if not node[side] then node[side]=p return end
        node,axis=node[side],axis=='x' and 'y' or 'x'
    end
end
-- Visit the near subtree first and defer each far partition until the
-- nearest distance is known. An ordered river can produce a deep tree.
local function visit(root,q,offer,check)
    if not root then return end
    local stack,seen={{root,'x'}},{}
    while #stack>0 do
        local job=table.remove(stack)
        local node,axis,limit=job[1],job[2],job[3]
        if not seen[node] and (not limit or check(limit)) then
seen[node]=true
local dist=q:distSq(node)
if offer(node,dist) then break end
local delta=q[axis]-node[axis]
local close,far=node.kdLeft,node.kdRight
if delta>=0 then close,far=far,close end
local nextAxis=axis=='x' and 'y' or 'x'
if far then stack[#stack+1]={far,nextAxis,delta*delta} end
if close then stack[#stack+1]={close,nextAxis} end
        end
    end
end
function lookup:nearest(query)
    local best,distance
    visit(self.root,query,function(node,dist)
        if node.x==query.x and node.y==query.y then best=node return true end
        if not best or dist<distance then best,distance=node,dist end
    end,function(limit) return distance>=f(limit) end)
    return best
end
local function push(heap,item)
    local i=#heap+1
    while i>1 do
        local parent=floor(i/2)
        if item:compareTo(heap[parent])>=0 then break end
        heap[i]=heap[parent]
        i=parent
    end
    heap[i]=item
end
local function pop(heap)
    local top=heap[1]
    local last=table.remove(heap)
    if #heap>0 then
        local i=1
        while 2*i<=#heap do
local child=i*2
if child<#heap and heap[child]:compareTo(heap[child+1])>0 then child=child+1 end
if last:compareTo(heap[child])<=0 then break end
heap[i],i=heap[child],child
        end
        heap[i]=last
    end
    return top
end
function lookup:nearestMultiple(query,count,out)
    local heap={}
    if count>0 then
        visit(self.root,query,function(node,dist)
node.distance=dist
if #heap<count then push(heap,node)
elseif dist<heap[1].distance then pop(heap) push(heap,node) end
        end,function(limit) return #heap<count or limit<heap[1].distance end)
    end
    local reversed={}
    while #heap>0 do reversed[#reversed+1]=pop(heap) end
    out:clear()
    for i=#reversed,1,-1 do out:add(reversed[i]) end
    return out
end
local points,zones,tree=ArrayList.new(),{},WaterFlowLookup.new()
local query,nearest=WaterFlowObject.new(),ArrayList.new()
local revision=0
local flow={}
IsoWaterFlow=flow
function flow.Reset()
    points:clear()
    zones={}
    tree:clear()
    nearest:clear()
    revision=revision+1
end
function flow.addFlow(x,y,degrees,speed)
    local angle=(315-math.modf(f(degrees)))%360
    local p=WaterFlowObject.new(math.modf(f(x)),math.modf(f(y)),math.rad(angle),speed)
    points:add(p)
    tree:insert(p)
end
function flow.addZone(x1,y1,x2,y2,shore,ground)
    zones[#zones+1]={f(x1),f(y1),f(x2),f(y2),f(shore),f(ground)}
    revision=revision+1
end
function flow.getShore(x,y)
    for _,z in ipairs(zones) do
        if x>=z[1] and y>=z[2] and x<=z[3] and y<=z[4] then return (math.modf(z[5])) end
    end
    return 1
end
function flow.getPoints() return points end
function flow.getNearest(x,y)
    query.x,query.y=x,y
    return tree:nearest(query)
end
function flow.getNearestMultiple(x,y,count)
    query.x,query.y=x,y
    return tree:nearestMultiple(query,count,nearest)
end
local function blend(a,b)
    local near,far=max(f(0.1),a.d),max(f(0.1),b.d)
    local sum=f(near+far)
    local u,v=f(1-f(near/sum)),f(1-f(far/sum))
    local function weighted(x,y) return f(f(u*x)+f(v*y)) end
    local x=weighted(FastTrig360.cos(a.r),FastTrig360.cos(b.r))
    local y=weighted(FastTrig360.sin(a.r),FastTrig360.sin(b.r))
    return {r=PZMath.wrap(FastTrig360.approximateAtan2(y,x),0,tau),s=weighted(a.s,b.s),d=weighted(near,far)}
end
local function sample(i)
    local p=nearest:get(i)
    return {r=p.radians,s=p.speed,d=f(sqrt(p.distance))}
end
function flow.getFlow(sq,ax,ay,out)
    if points:isEmpty() then return out:set(0,0) end
    local x,y=sq:getX()+ax,sq:getY()+ay
    flow.getNearestMultiple(x,y,3)
    if nearest:isEmpty() then return out:set(0,0) end
    local a=sample(0)
    if nearest:size()>1 then
        local b=sample(1)
        if f(a.d*10)>=b.d then
if nearest:size()>2 then
    local c=sample(2)
    if f(b.d*10)>=c.d then b=blend(b,c) end
end
a=blend(a,b)
        end
    end
    local cell,speed=sq:getCell(),1
    for dx=-5,4 do
        for dy=-5,4 do
local other=cell:getGridSquare(x+dx,y+dy,0)
if not other or not other:has(IsoFlagType.water) then speed=f(min(speed,sqrt(dx*dx+dy*dy)/4)) end
        end
    end
    return out:set(a.r,f(a.s*speed))
end
local water={}
local wmt={__index=water,__metatable=false}
IsoWaterGeometry={}
function IsoWaterGeometry.new()
    return setmetatable({wet=false,shore=false,depth={0,0,0,0},renderInit=false},wmt)
end
local function hideObjects(sq)
    local objects=sq:getObjects()
    for i=0,objects:size()-1 do
        local obj=objects:get(i)
        local sprite=obj and obj.getSprite and obj:getSprite()
        local name=sprite and sprite:getName()
        if name and name:find('blends_natural_02',1,true)==1 then
local n=name:match('_(%d+)$')
if n and tonumber(n)<=12 and n==tostring(tonumber(n)) then sprite:setHideForWaterRender() end
        end
    end
end
function water:init(sq)
    self.square,self.wet,self.shore,self.renderInit=sq,sq:has(IsoFlagType.water),false,false
    self.isExternal=sq:has(IsoFlagType.exterior) and 1 or 0
    self.revision=revision
    for i=1,4 do self.depth[i]=self.wet and 1 or 0 end
    local base=sq:getFloor()
    local sprite=base and base:getSprite()
    local name=sprite and sprite:getName()
    if not self.wet and flow.getShore(sq:getX(),sq:getY())==1 and name and name:find('blends_natural',1,true)==1 then
        local ring={}
        for i=0,7 do
local adjacent=sq:getAdjacentSquare(IsoDirections.fromIndex(i))
if not adjacent then return nil end
ring[i]=adjacent:has(IsoFlagType.water)
        end
        for corner=1,4 do
local i=2*corner-2
if ring[i] or ring[i+1] or ring[(i+2)%8] then
    self.shore,self.depth[corner]=true,1
end
        end
    end
    hideObjects(sq)
    return self
end
function water:isShore() return flow.getShore(self.square:getX(),self.square:getY())==0 end
function water:isActualShore() return self.shore end
water.isbShore=water.isActualShore
function water:isValid() return self.wet or self.shore end
function water:hasWater() return self.wet end
local vector={set=function(self,x,y) self.x,self.y=x,y return self end}
function water:getFlow() return flow.getFlow(self.square,0,0,vector).x end
function water:getSpeed() return flow.getFlow(self.square,0,0,vector).y end
local corners={{0,0},{0,1},{1,1},{1,0}}
function water:initRenderIfNeeded()
    if self.renderInit or not self.square then return end
    local sq=self.square
    local dx,dy=0,0
    if self.shore then
        local w,s=sq:getAdjacentSquare(IsoDirections.W),sq:getAdjacentSquare(IsoDirections.S)
        if w and w:has(IsoFlagType.water) then dx=f(-0.02) end
        if s and s:has(IsoFlagType.water) then dy=f(0.02) end
    end
    self.x,self.y,self.flow,self.speed={},{},{},{}
    for i,corner in ipairs(corners) do
        local x=f(sq:getX()+(corner[1]==0 and dx or 1))
        local y=f(sq:getY()+(corner[2]==0 and 0 or 1+dy))
        self.x[i]=IsoUtils.XToScreen(x,y,sq:getZ(),0)
        self.y[i]=IsoUtils.YToScreen(x,y,sq:getZ(),0)
        local v=flow.getFlow(sq,corner[1],corner[2],vector)
        self.flow[i],self.speed[i]=v.x,v.y
    end
    self.renderInit=true
end
function tiles:getWater()
    local v=self.waterGeometry
    if not v or v.revision~=revision or v.wet~=self:has(IsoFlagType.water) or not v.wet then
        v=(v or IsoWaterGeometry.new()):init(self)
        self.waterGeometry=v
    end
    return v
end
function tiles:clearWater() self.waterGeometry=nil end
local puddle={}
local pmt={__index=puddle,__metatable=false}
IsoPuddlesGeometry={}
function IsoPuddlesGeometry.new()
    return setmetatable({x={},y={},pdne={},pdnw={},pda={},pnon={},color={0,0,0,0},
        recalc=true,interiorCalc=false},pmt)
end
local function setFlags(t,i,a,b,c)
    local function bit(n) return (a==n or b==n or c==n) and 1 or 0 end
    t.pdne[i],t.pdnw[i],t.pda[i],t.pnon[i]=bit(2),bit(4),bit(8),0
end
function puddle:init(sq)
    self.square,self.interiorCalc=sq,false
    local z=sq:getZ()
    local exterior=sq:has(IsoFlagType.exterior) and not sq:has(IsoFlagType.water) and not sq:hasSlopedSurface()
    for i,corner in ipairs(corners) do
        local x,y=sq:getX()+corner[1]-3*z,sq:getY()+corner[2]-3*z
        local layer=i==1 and z or 0
        self.x[i]=f(IsoUtils.XToScreen(x,y,layer,layer)-1)
        self.y[i]=IsoUtils.YToScreen(x,y,layer,layer)
        setFlags(self,i,exterior and 8 or 0)
    end
    if not exterior then return self end
    local ring={}
    for i=0,7 do
        local side=IsoDirections.fromIndex(i)
        local next=sq:getCell():getGridSquare(sq:getX()+side:dx(),sq:getY()+side:dy(),z)
        if not next then return self end
        ring[i]=next:getPuddlesDir()
    end
    for i=1,4 do
        local n=i*2-2
        setFlags(self,i,ring[n],ring[n+1],ring[(n+2)%8])
    end
    return self
end
function puddle:recalcIfNeeded()
    if self.recalc and self.square then
        self.recalc=false
        self:init(self.square)
    end
end
function puddle:updateLighting(player)
    if not self.square then return end
    for i,index in ipairs({0,3,2,1}) do
        local light=self.square:getVertLight(index,player)
        if light~=nil then self.color[i]=light end
    end
end
function puddle:shouldRender()
    if not self.square then return false end
    self:recalcIfNeeded()
    for i=1,4 do
        if self.pdne[i]+self.pdnw[i]+self.pda[i]+self.pnon[i]>0 then return true end
    end
    local sq,flags=self.square,IsoFlagType
    if sq:has(flags.water) or not IsoPuddles.leakingPuddlesInTheRoom or self.interiorCalc then return false end
    local ring={}
    for i=0,7 do
        local next=sq:getAdjacentSquare(IsoDirections.fromIndex(i))
        if not next then return false end
        ring[i]=next
    end
    local n,nw,w,sw,s,se,e,ne=ring[0],ring[1],ring[2],ring[3],ring[4],ring[5],ring[6],ring[7]
    local function outside(v) return v:has(flags.exterior) end
    if not (outside(n) or outside(w) or outside(s) or outside(e)) then return false end
    local function open(i,a,b,corner,blocked)
        self.pnon[i]=((a or b) and outside(corner) and not blocked) and 0 or 1
    end
    local west=outside(w) and not sq:has(flags.collideW)
    local south=outside(s) and not s:has(flags.collideN)
    local east=outside(e) and not e:has(flags.collideW)
    local north=outside(n) and not sq:has(flags.collideN)
    open(1,north,west,nw,n:has(flags.collideW) or w:has(flags.collideN))
    open(2,west,south,sw,s:has(flags.collideW) or sw:has(flags.collideN))
    open(3,south,east,se,se:has(flags.collideW) or se:has(flags.collideN))
    open(4,east,north,ne,ne:has(flags.collideW) or e:has(flags.collideN))
    local mark=west or south or east or north
        or not (outside(nw) and outside(sw) and outside(se) and outside(ne))
        or n:has(flags.collideW) or w:has(flags.collideN) or s:has(flags.collideW)
        or sw:has(flags.collideN) or se:has(flags.collideW) or se:has(flags.collideN)
        or ne:has(flags.collideW) or e:has(flags.collideN)
    if mark then for i=1,4 do self.pda[i]=1 end end
    self.interiorCalc=true
    return true
end
function tiles:getPuddles()
    if not self.puddleGeometry then
        self.puddleGeometry=IsoPuddlesGeometry.new()
        self.puddleGeometry.square=self
    end
    return self.puddleGeometry
end
function tiles:clearPuddles()
    if self.puddleGeometry then self.puddleGeometry.square=nil self.puddleGeometry=nil end
end
local current={time=0,rain=0,wind=0,x=0,y=0}
IsoWater={}
function IsoWater.getInstance() return current end
function current:update(climate)
    local angle=f(climate:getCorrectedWindAngleIntensity()*6)
    self.wind=f(climate:getWindIntensity()*5)
    self.rain=climate:getRainIntensity()
    local multiplier=getGameTime():getMultiplier()
    self.time=f(self.time+f(f(0.0166)*multiplier))
    local step=f(multiplier/f(1.6))
    self.x=f(self.x+f(f(f(f(math.sin(angle))*self.wind)*f(0.05))*step))
    self.y=f(self.y+f(f(f(f(math.cos(angle))*self.wind)*f(0.15))*step))
end
function current:getShaderTime() return self.time end
function current:getRainIntensity() return self.rain end
function current:getWaterWindX() return self.x end
function current:getWaterWindY() return self.y end
function current:getWaterWindSpeed() return f(self.wind*2) end
"#;

const GRID_CONTACTS: &str = r#"
local api,square,f=...
local flags,types,dir=IsoFlagType,IsoObjectType,IsoDirections
local abs,floor=math.abs,math.floor
local function mask(x,y,z)
    return 2^((x+3*y+9*z)%32)
end
function IsoGridSquare.getMatrixBit(value,x,y,z)
    return floor(value/mask(x,y,z))%2==1
end
function IsoGridSquare.setMatrixBit(value,x,y,z,on)
    local m=mask(x,y,z)
    if (floor(value/m)%2==1)~=(on==true) then value=value+(on and m or -m) end
    return (value+2147483648)%4294967296-2147483648
end
local records=setmetatable({},{__mode='k'})
function api.resetGridContacts(sq) records[sq]=nil end
local function record(sq)
    local value=records[sq]
    if not value then
        value={collide=134217727,path=134217727,vision=0}
        records[sq]=value
    end
    return value
end
local function coordinates(a,b)
    return b:getX()-a:getX(),b:getY()-a:getY(),b:getZ()-a:getZ()
end
local function neighbor(dx,dy,dz) return abs(dx)<=1 and abs(dy)<=1 and abs(dz)<=1 end
local function at(source,x,y,z)
    local sq=source:getGridSquare(x,y,z)
    if sq and sq:getX()==x and sq:getY()==y and sq:getZ()==z then return sq end
end
local function facing(dx,dy)
    if dx==0 and dy~=0 then return dy<0 and dir.N or dir.S end
    if dy==0 and dx~=0 then return dx<0 and dir.W or dir.E end
end
function square:hasSlopedSurfaceToLevelAbove(edge)
    return self:getSlopedSurfaceDirection()~=nil and self:getSlopedSurfaceHeight(edge)==1
end
local function isHorizontal(dx,dy) return dx~=0 and dy==0 end
local function isVertical(dx,dy) return dx==0 and dy~=0 end
local function northSequence(up,down)
    return up==types.stairsTN and down==types.stairsMN or up==types.stairsMN and down==types.stairsBN
end
local function westSequence(left,right)
    return left==types.stairsMW and right==types.stairsTW or left==types.stairsBW and right==types.stairsMW
end
local function adjacentStair(sq,edge,kind)
    local target=sq:getAdjacentSquare(edge)
    return target~=nil and target:has(kind)
end
local function joinedStairs(a,b,dx,dy,dz)
    local current,target=a:getStairs(),b:getStairs()
    if current==types.MAX and target==types.MAX then return false end
    if current==target and dz==0 then
        if a:HasStairsNorth() and isHorizontal(dx,dy) or a:HasStairsWest() and isVertical(dx,dy) then
return true
        end
    end
    if dx==0 or dy==0 then return false end
    local l,r=dx>0 and a or b,dx>0 and b or a
    local u,d=dy>0 and a or b,dy>0 and b or a
    local left,right,up,down=l:getStairs(),r:getStairs(),u:getStairs(),d:getStairs()
    if dz==0 then
        if northSequence(up,down) or westSequence(left,right) then return true end
        if up==types.stairsBN and adjacentStair(u,left==up and dir.E or dir.W,up) then return true end
        if right==types.stairsBW and adjacentStair(r,left==right and dir.S or dir.N,right) then return true end
    end
    if down==types.stairsTN and d:getZ()==u:getZ()-1
        and adjacentStair(d,left==down and dir.E or dir.W,down) then return true end
    return left==types.stairsTW and l:getZ()==u:getZ()-1 and adjacentStair(l,left==up and dir.S or dir.N,left)
end
local function hopping(sq) return sq and (sq:has(flags.HoppableN) or sq:has(flags.HoppableW)) end
local function northWindow(sq) return sq and (sq:has(flags.windowN) or sq:has(flags.WindowN)) end
local function westWindow(sq) return sq and (sq:has(flags.windowW) or sq:has(flags.WindowW)) end
local function hasOpening(sq,source,z)
    if hopping(sq) or northWindow(sq) or westWindow(sq) then return true end
    local x,y=sq:getX(),sq:getY()
    local s,e=at(source,x,y+1,z),at(source,x+1,y,z)
    return hopping(s) or hopping(e) or northWindow(s) or westWindow(e)
end
local function edgeBlocks(sq,north,path,leaving)
    local wall=north and flags.collideN or flags.collideW
    if not sq:has(wall) then return false end
    if path then return not sq:has(north and flags.canPathN or flags.canPathW) end
    return not leaving or not sq:has(north and types.stairsTN or types.stairsTW)
end
local function stepsBlock(a,b,dx,dy,path,below)
    local n,w=types.stairsTN,types.stairsTW
    if b:has(n) and (dx~=0 or dy>0) and (path or not below or not below:has(n)) then return true end
    if b:has(w) and (dy~=0 or dx>0) and (path or not below or not below:has(w)) then return true end
    if dx~=0 and (a:HasStairsNorth() or b:has(types.stairsMN) or b:has(types.stairsBN)) then return true end
    return dy~=0 and (a:HasStairsWest() or b:has(types.stairsMW) or b:has(types.stairsBW))
end
local function bridges(a,b,source)
    local z=a:getZ()
    return at(source,a:getX(),b:getY(),z),at(source,b:getX(),a:getY(),z)
end
function square:CalculateCollide(other,vision,path,skipTrans,skipSolid,source)
    if not other then return path==true end
    source=source or self:getCell()
    local dx,dy,dz=coordinates(self,other)
    if not neighbor(dx,dy,dz) or not api.observedTile(self) or not api.observedTile(other) then return true end
    if self:has(flags.water) and not self:hasFloorOverWater()
        or other:has(flags.water) and not other:hasFloorOverWater() then return true end
    local x,y,z=other:getX(),other:getY(),self:getZ()
    local diagonal=dx~=0 and dy~=0
    local across=facing(dx,dy)
    local fromTop=across==dir.N and self:HasStairTopNorth() or across==dir.W and self:HasStairTopWest()
    if not skipSolid and other:isSolid() then return path or dz~=0 or not fromTop end
    if not skipTrans and other:isSolidTrans() then
        if fromTop and not path and dz==0 then return false end
        if not hasOpening(other,source,z) then return true end
    end
    if path then
        if diagonal and dz~=0 then return true end
        if dz<0 and not self:TreatAsSolidFloor() then return other:HasStairTop() end
        if dz==0 and across and (across==dir.E and other:has(flags.windowW)
or across==dir.S and other:has(flags.windowN) or across==dir.W and self:has(flags.windowW)
or across==dir.N and self:has(flags.windowN)) then return false end
    end
    if dz<0 and (dx>0 and other:HasStairTopWest() or dy>0 and other:HasStairTopNorth()) then return false end
    local transition=self:HasStairTop() and not other:HasStairs() or other:HasStairTop() and not self:HasStairs()
    if dz==0 and not transition and self:isWallTo(other,source) then return true end
    if joinedStairs(self,other,dx,dy,dz) then return false end
    if dz~=0 then
        if dz>0 and (fromTop or across and self:hasSlopedSurfaceToLevelAbove(across)) then return false end
        if dz<0 and across and other:hasSlopedSurfaceToLevelAbove(across:Rot180()) then return false end
        return dz>0 or dx~=0 or dy~=0 or self:TreatAsSolidFloor()
    end
    local below=at(source,x,y,z-1)
    if stepsBlock(self,other,dx,dy,path,below) then return true end
    if across and not self:hasSlopedSurfaceToLevelAbove(across)
        and (self:isSlopedSurfaceEdgeBlocked(across) or other:isSlopedSurfaceEdgeBlocked(across:Rot180())) then
        return true
    end
    if not other:TreatAsSolidFloor() and (path or z>0 and not below) then return true end
    if dy<0 and edgeBlocks(self,true,path,true) or dx<0 and edgeBlocks(self,false,path,true)
        or dy>0 and edgeBlocks(other,true,path,false) or dx>0 and edgeBlocks(other,false,path,false) then return true end
    if not diagonal then return false end
    local a,b=bridges(self,other,source)
    if not a or not b or a==b then return true end
    if dx==dy and (dx>0 and a:has(flags.windowN) and b:has(flags.windowW)
        or dx<0 and a:has(flags.windowW) and b:has(flags.windowN)) then return true end
    local function blocked(origin,target)
        return origin:CalculateCollide(target,vision,path,skipTrans,false,source)
    end
    return blocked(self,a) or blocked(self,b) or blocked(other,a) or blocked(other,b)
end
local function opaqueFloor(sq) return sq:has(flags.solidfloor) and not sq:has(flags.transparentFloor) end
local function opaqueEdge(sq,north)
    if north then return sq:has(flags.collideN) and not sq:has(flags.transparentN) and not sq:has(flags.doorN) end
    return sq:has(flags.collideW) and not sq:has(flags.transparentW) and not sq:has(flags.doorW)
end
function square:CalculateVisionBlocked(other,source)
    if not other then return false end
    local dx,dy,dz=coordinates(self,other)
    if abs(dx)>1 or abs(dy)>1 or not api.observedTile(self) or not api.observedTile(other) then return true end
    if self:has(flags.trans) or other:has(flags.trans) then return false end
    source=source or self:getCell()
    if dz~=0 then
        local upper,lower=dz>0 and other or self,dz>0 and self or other
        if opaqueFloor(upper) or self:has(flags.noStart) then return true end
        local above=at(source,lower:getX(),lower:getY(),upper:getZ())
        if not above or opaqueFloor(above) then return true end
    end
    if dy<0 and opaqueEdge(self,true) or dx<0 and opaqueEdge(self,false)
        or dy>0 and opaqueEdge(other,true) or dx>0 and opaqueEdge(other,false)
        or other:isSolid() or other:has(flags.blocksight) then return true end
    if dx==0 or dy==0 then return false end
    local a,b=bridges(self,other,source)
    if not a or not b then return true end
    return self:CalculateVisionBlocked(a,source) or self:CalculateVisionBlocked(b,source)
        or other:CalculateVisionBlocked(a,source) or other:CalculateVisionBlocked(b,source)
end
local function channel(name,field,getter)
    square[getter]=function(self,x,y,z)
        return IsoGridSquare.getMatrixBit(record(self)[field],1+x,1+y,1+z)
    end
    square['ReCalculate'..name]=function(self,other,source)
        if not other then return end
        local dx,dy,dz=coordinates(self,other)
        if not neighbor(dx,dy,dz) then return end
        local blocked
        if field=='vision' then blocked=self:CalculateVisionBlocked(other,source)
        else blocked=self:CalculateCollide(other,false,field=='path',false,false,source) end
        local r=record(self)
        r[field]=IsoGridSquare.setMatrixBit(r[field],1+dx,1+dy,1+dz,blocked)
    end
end
channel('Collide','collide','getCollideMatrix')
channel('PathFind','path','getPathMatrix')
channel('VisionBlocked','vision','getVisionMatrix')
do
    local slow=false
    function IsoGridSquare.setCollisionMode() slow=not slow end
    local function neighborSquare(self,dx,dy,dz)
        if not neighbor(dx,dy,dz) or record(self).collide==-1 or not api.observedTile(self) then return end
        local cell=self:getCell()
        local other=at(cell,self:getX()+dx,self:getY()+dy,self:getZ()+dz)
        if other and other:getCell()==cell and api.observedTile(other) then return other end
    end
    function api.canCheckContact(square,dx,dy,dz)
        return neighborSquare(square,dx,dy,dz)~=nil
    end
    local function doorContact(obj)
        local kind=api.edgeKind(obj)
        return kind=='door' or kind=='thumpable' and obj:isDoor()
    end
    function IsoGridSquare.testCollideSpecialObjects(actor,from,to)
        if not api.isPreviewActor(actor) or not from or not to or actor:getCell()~=from:getCell()
or from:getCell()~=to:getCell() then return false end
        local list=to:getSpecialObjects()
        for i=0,list:size()-1 do
local obj=list:get(i)
if obj.TestCollide and obj:TestCollide(actor,from,to) then
    if doorContact(obj) then actor:setCollidedWithDoor(true) end
    actor:setCollidedObject(obj)
    return true
end
        end
        return false
    end
    function square:testCollideSpecialObjects(other)
        if not other or other==self or self:getCell()~=other:getCell() then return end
        local dx,dy=other:getX()-self:getX(),other:getY()-self:getY()
        if dx==0 and dy==0 then return end
        if dx==0 or dy==0 then
local north=dx==0
local from=dx<0 or dy<0
if from and self:getZ()==other:getZ() and (self:has(north and IsoObjectType.stairsTN or IsoObjectType.stairsTW)
    or self:hasSlopedSurfaceToLevelAbove(north and IsoDirections.N or IsoDirections.W)) then return end
local wall=(from and self or other):getSpecialWall(north)
if wall then return wall end
if not self:isBlockedTo(other) then return other:getSpecialSolid() end
return
        end
        local wall=dy<0 and self:getSpecialWall(true) or nil
        if not wall and dx<0 then wall=self:getSpecialWall(false) end
        if wall then return wall end
        local vertical=self:getAdjacentSquare(dy<0 and IsoDirections.N or IsoDirections.S)
        local horizontal=self:getAdjacentSquare(dx<0 and IsoDirections.W or IsoDirections.E)
        local function between(tile,forward,north,checkOther)
if not tile then return end
local w=forward and tile:getSpecialWall(north)
if w then return w end
if self:isBlockedTo(tile) then return end
w=tile:getSpecialSolid()
if not w and checkOther then w=tile:getSpecialWall(not north) end
return w,true
        end
        local a,clearA=between(vertical,dy>0,true,dx<0 and dy<0)
        if a then return a end
        local b,clearB=between(horizontal,dx>0,false,dy<0)
        if b then return b end
        if not clearA or not clearB then return end
        wall=dx>0 and other:getSpecialWall(false) or nil
        if not wall and dy>0 then wall=other:getSpecialWall(true) end
        if wall then return wall end
        if not vertical:isBlockedTo(other) and not horizontal:isBlockedTo(other) then return other:getSpecialSolid() end
    end
    local function special(from,to)
        if from:getZ()==to:getZ() then
if from:isDoorBlockedTo(to) then return from:getDoorTo(to),true end
if from:isWindowBlockedTo(to) then return from:getWindowTo(to),false end
        end
        for _,sq in ipairs({to,from}) do
local objects=sq:getSpecialObjects()
for i=0,objects:size()-1 do
    local obj=objects:get(i)
    if obj.TestCollide and obj:TestCollide(nil,from,to) then return obj,false end
end
        end
    end
    local function solid(self,other,dx,dy,dz)
        if slow then return self:CalculateCollide(other,false,false,false,false,self:getCell()) end
        return self:getCollideMatrix(dx,dy,dz)
    end
    function square:testCollideAdjacent(actor,dx,dy,dz)
        local other=neighborSquare(self,dx,dy,dz)
        if not other then return true end
        if actor and api.isPreviewActor(actor) then
if actor:getCell()~=self:getCell() then return true end
if actor:shouldIgnoreCollisionWithSquare(other) then return false end
local obj=self:testCollideSpecialObjects(other)
if obj then
    actor:collideWith(obj)
    if doorContact(obj) then actor:setCollidedWithDoor(true) end
    actor:setCollidedObject(obj)
    return true
end
        end
        return solid(self,other,dx,dy,dz)
    end
    function square:testCollideAdjacentAdvanced(dx,dy,dz,ignoreDoors)
        local other=neighborSquare(self,dx,dy,dz)
        if not other then return true end
        if special(self,other) then return true end
        return solid(self,other,dx,dy,dz)
    end
end
function square:testPathFindAdjacent(mover,dx,dy,dz,source)
    if not neighbor(dx,dy,dz) then return true end
    local sq=at(source or self:getCell(),self:getX()+dx,self:getY()+dy,self:getZ()+dz)
    if not sq or not api.observedTile(sq) then return true end
    if dz==0 and (dy<0 and self:HasStairTopNorth() or dx<0 and self:HasStairTopWest()) then return true end
    return self:getPathMatrix(dx,dy,dz)
end
function square:doGridNav(source)
    source=source or self:getCell()
    for i=0,7 do
        local side=dir.fromIndex(i)
        local sq=at(source,self:getX()+side:dx(),self:getY()+side:dy(),self:getZ())
        self:setAdjacentSquare(side,sq)
        if sq then sq:setAdjacentSquare(side:Rot180(),self) end
    end
    return self
end
function square:setBlockedGridPointers(source)
    source=source or self:getCell()
    local x,y,z=self:getX(),self:getY(),self:getZ()
    for i=0,7 do
        local side=dir.fromIndex(i)
        local dx,dy=side:dx(),side:dy()
        local sq=at(source,x+dx,y+dy,z)
        if sq and self:testPathFindAdjacent(nil,dx,dy,0,source) then sq=nil end
        self[side:name():lower()]=sq
    end
    local u,d=at(source,x,y,z+1),at(source,x,y,z-1)
    if u and (u:has(flags.solidfloor) or u:isSolid()) then u=nil end
    if d and (self:has(flags.solidfloor) or self:isSolid()) then d=nil end
    self.u,self.d=u,d
end
local function refresh(sq,other,source)
    sq:ReCalculateCollide(other,source)
    sq:ReCalculatePathFind(other,source)
    sq:ReCalculateVisionBlocked(other,source)
    sq:setBlockedGridPointers(source)
end
function square:ReCalculateAll(reverse,other,source)
    if type(reverse)~='boolean' then reverse,other,source=true,reverse,other end
    if not other or other==self then return end
    source=source or self:getCell()
    self:RecalcPropertiesIfNeeded()
    if reverse then other:RecalcPropertiesIfNeeded() end
    refresh(self,other,source)
    if reverse then refresh(other,self,source) end
end
function square:ReCalculateMineOnly(other)
    self:RecalcProperties()
    self:ReCalculateAll(false,other,self:getCell())
end
local function eachAdjacent(sq,source,reverse,own)
    local x,y,z=sq:getX(),sq:getY(),sq:getZ()
    for a=x-1,x+1 do
        for b=y-1,y+1 do
for c=math.max(own and 0 or -32,z-1),math.min(31,z+1) do
    local other=at(source,a,b,c)
    if other and other~=sq then sq:ReCalculateAll(reverse,other,source) end
end
        end
    end
end
function square:RecalcAllWithNeighbours(reverse,source)
    source=source or self:getCell()
    eachAdjacent(self,source,reverse==true,false)
    self:doGridNav(source)
    for _,vertical in ipairs({dir.N,dir.S}) do
        local a=self:getAdjacentSquare(vertical)
        if a then
for _,horizontal in ipairs({dir.W,dir.E}) do
    local b=self:getAdjacentSquare(horizontal)
    if b then a:ReCalculateAll(b,source) end
end
        end
    end
end
function square:RecalcAllWithNeighboursMineOnly()
    self:RecalcProperties()
    eachAdjacent(self,self:getCell(),false,true)
end
do
    -- Java enum tables are bound after the square methods during VM startup.
    local function members(path)
        return setmetatable({},{__index=function(t,key)
local value=api.enumClass(path)[key]
rawset(t,key,value)
return value
        end})
    end
    local results=members('zombie.iso.LosUtil$TestResults')
    local vision=members('zombie.iso.IsoObject$VisionResult')
    local collision={}
    IsoGridSquareCollisionData=collision
    function collision.new() return {hitPosition=Vector3.new(),testResults=results.Clear} end
    local function objects(sq,a,b,ignoreDoors,value)
        local list=sq:getSpecialObjects()
        for i=0,list:size()-1 do
local obj=list:get(i)
if not obj then return results.Clear end
local state=obj.TestVision and obj:TestVision(a,b)
local kind=api.edgeKind and api.edgeKind(obj)
if state==vision.Unblocked then
    if kind=='door' then
        value=obj:IsOpen() and results.ClearThroughOpenDoor or results.ClearThroughClosedDoor
    elseif kind=='thumpable' and obj:isDoor() then value=results.ClearThroughOpenDoor
    elseif kind=='window' then value=results.ClearThroughWindow end
elseif state==vision.Blocked then
    if not ignoreDoors and (kind=='door' or kind=='thumpable' and obj:isDoor())
        or kind=='curtain' or kind=='window' or kind=='thumpable' and obj:isWindow()
        or obj.isBlockVision and obj:isBlockVision() then return results.Blocked end
end
        end
        return value
    end
    local function diagonal(sq,x,y,z,ignore)
        local h=sq:testVisionAdjacent(x,0,z,false,ignore)
        if h==results.Blocked then return h end
        local v=sq:testVisionAdjacent(0,y,z,false,ignore)
        if v==results.Blocked then return v end
        if h==results.ClearThroughWindow or v==results.ClearThroughWindow then return results.ClearThroughWindow end
        return sq:testVisionAdjacent(x,y,z,false,ignore)
    end
    function square:DoDiagnalCheck(...)
        if select('#',...)==4 then return diagonal(self,...) end
        local hit,x,y,z,ignore=...
        hit.testResults=diagonal(self,x,y,z,ignore)
        return hit
    end
    function square:testVisionAdjacent(dx,dy,dz,corner,ignore)
        if not neighbor(dx,dy,dz) then return results.Blocked end
        local cell,x,y,z=self:getCell(),self:getX(),self:getY(),self:getZ()
        local nextSq=at(cell,x+dx,y+dy,z+dz)
        if dx~=0 or dy~=0 then
if dz==1 and self:HasElevatedFloor() then
    local up=at(cell,x,y,z+1)
    if up then return up:testVisionAdjacent(dx,dy,0,corner,ignore) end
elseif dz==-1 and nextSq and nextSq:HasElevatedFloor() then
    return self:testVisionAdjacent(dx,dy,0,corner,ignore)
end
        end
        if corner and dx~=0 and dy~=0 then
local value=diagonal(self,dx,dy,dz,ignore)
if value~=results.Blocked and nextSq and not isServer() then
    return diagonal(nextSq,-dx,-dy,-dz,ignore)
end
return value
        end
        local value=results.Clear
        if nextSq and dz==0 then
value=objects(self,self,nextSq,ignore,value)
if value==results.Blocked then return value end
value=objects(nextSq,self,nextSq,ignore,value)
        elseif nextSq and dz>0 and z~=-1 and nextSq:has(flags.exterior) and not self:has(flags.exterior) then
value=results.Blocked
        end
        if self:getVisionMatrix(dx,dy,dz) then return results.Blocked end
        return value
    end
    function square:getFirstBlocking(hit,x,y,z,corner,ignore)
        hit.testResults=self:testVisionAdjacent(x,y,z,corner,ignore)
        return hit
    end
    local los={sizeX=200,sizeY=200,sizeZ=16,cachedresults={},cachecleared={},TestResults=results}
    LosUtil=los
    local cache={}
    los.PerPlayerData=cache
    function los.new() return setmetatable({},{__index=los,__metatable=false}) end
    function los.init(width,height)
        los.sizeX,los.sizeY=math.min(200,width),math.min(200,height)
    end
    function cache.new() return setmetatable({},{__index=cache,__metatable=false}) end
    function cache:checkSize()
        if self.w~=los.sizeX or self.h~=los.sizeY or self.d~=los.sizeZ then
self.w,self.h,self.d=los.sizeX,los.sizeY,los.sizeZ
self.cachedresults={}
        end
    end
    for i=0,3 do los.cachedresults[i],los.cachecleared[i]=cache.new(),true end
    local function level(cell,x,y,z,srcZ)
        if z==srcZ-1 then
local sq=at(cell,x,y,z)
if sq and sq:HasElevatedFloor() then return srcZ end
        end
        return z
    end
    -- Walk the longest axis exactly once. Match Java float rounding after
    -- each increment, including ties on the vertical axis.
    local function walk(cell,x,y,z,u,v,w,visit)
        local p,d={x,y,z},{u-x,v-y,w-z}
        local a,b,c
        if abs(d[1])>abs(d[2]) and abs(d[1])>abs(d[3]) then a,b,c=1,2,3
        elseif abs(d[2])>=abs(d[1]) and abs(d[2])>abs(d[3]) then a,b,c=2,1,3
        else a,b,c=3,1,2 end
        local distance=abs(d[a])
        if distance==0 then return end
        local step=d[a]<0 and -1 or 1
        local db,dc=f(d[b]/distance),f(d[c]/distance)
        local fb,fc=f(p[b]+0.5),f(p[c]+0.5)
        local previous=at(cell,x,y,z)
        for i=1,distance do
fb,fc=f(fb+db),f(fc+dc)
p[a],p[b],p[c]=p[a]+step,floor(fb),floor(fc)
local nextSq=at(cell,p[1],p[2],p[3])
if visit(nextSq,previous,a,i,p) then return end
previous=nextSq
        end
    end
    local function trace(cell,x,y,z,u,v,w,ignore,limit,hit)
        w=level(cell,u,v,w,z)
        local state=results.Clear
        local last=1
        walk(cell,x,y,z,u,v,w,function(a,b,axis,i)
if not a or not b then return end
local dx,dy,dz=coordinates(a,b)
local value
if hit then value=a:getFirstBlocking(hit,dx,dy,dz,true,ignore).testResults
else value=a:testVisionAdjacent(dx,dy,dz,true,ignore) end
if state==results.Clear or value==results.Blocked or state==results.ClearThroughOpenDoor
and (value==results.ClearThroughWindow or value==results.ClearThroughClosedDoor) then state=value end
local beyond=value==results.ClearThroughWindow and i-last>limit
if value==results.ClearThroughWindow then last=i end
if state==results.Blocked or beyond then
    state=results.Blocked
    if hit then
        local forward=not beyond and (axis==1 and dx<0 or axis==2 and dy<0)
        hit.isoGridSquare=forward and a or b
        local sx,sy,sz=f((a:getX()+b:getX())*0.5),f((a:getY()+b:getY())*0.5),f((a:getZ()+b:getZ())*0.5)
        if forward then sx,sy,sz=sx-dx,sy-dy,sz-dz end
        hit.hitPosition:set(sx,sy,sz)
    end
    return true
end
        end)
        if hit then hit.testResults=state end
        return state
    end
    function los.lineClear(cell,x,y,z,u,v,w,ignore,limit)
        return trace(cell,x,y,z,u,v,w,ignore,limit or 10000)
    end
    function los.getFirstBlockingIsoGridSquare(cell,x,y,z,u,v,w,ignore)
        local hit=collision.new()
        trace(cell,x,y,z,u,v,w,ignore,10000,hit)
        return hit
    end
    function los.lineClearCollide(u,v,w,x,y,z,ignore)
        local cell,blocked=getCell(),false
        walk(cell,x,y,z,u,v,w,function(a,b,axis)
if a and b then
    blocked=a:CalculateCollide(b,false,false,true,true,cell) or axis~=3 and not ignore and a:isDoorBlockedTo(b)
    return blocked
end
        end)
        return blocked
    end
    function los.lineClearCollideCount(actor,cell,u,v,w,x,y,z)
        local count=0
        walk(cell,x,y,z,u,v,w,function(a,b)
if a and b and b:testCollideAdjacent(actor,coordinates(b,a)) then return true end
count=count+1
        end)
        return count
    end
    function los.lineClearCached(cell,u,v,w,x,y,z,ignore,index)
        w=level(cell,u,v,w,z)
        local slot=los.cachedresults[index]
        if not slot then return results.Blocked end
        slot:checkSize()
        local function key(a,b,c)
local i,j,k=a-x+floor(slot.w/2),b-y+floor(slot.h/2),c-z+floor(slot.d/2)
if i<0 or j<0 or k<0 or i>=slot.w or j>=slot.h or k>=slot.d then return end
return i+slot.w*(j+slot.h*k)
        end
        local target=key(u,v,w)
        if not target then return results.Blocked end
        if los.cachecleared[index] or slot.cell~=cell or slot.x~=x or slot.y~=y or slot.z~=z or slot.ignore~=ignore then
slot.cell,slot.x,slot.y,slot.z,slot.ignore=cell,x,y,z,ignore
slot.cachedresults={}
los.cachecleared[index]=false
        end
        local data=slot.cachedresults
        local values={results.Clear,results.ClearThroughOpenDoor,results.ClearThroughWindow,results.Blocked,results.ClearThroughClosedDoor}
        if data[target] then return values[data[target]] end
        local code=1
        walk(cell,x,y,z,u,v,w,function(a,b,axis,i,p)
if a and b and code~=4 then
    local dx,dy,dz=coordinates(a,b)
    if a:testVisionAdjacent(dx,dy,dz,true,ignore)==results.Blocked then code=4 end
end
local k=key(p[1],p[2],p[3])
if k and not data[k] then data[k]=code end
        end)
        data[target]=code
        return values[code]
    end
end
"#;

const SQUARES: &str = r#"
local api,definitions,nav=...
local coords={}
local cm={__index=coords,__metatable=false}
local function triple(x,y,z) return setmetatable({x,y,z},cm) end
function coords:x() return self[1] end
function coords:y() return self[2] end
function coords:z() return self[3] end
function coords:save(out)
    out:putInt(self[1]); out:putInt(self[2]); out:putInt(self[3])
end
function coords.load(input) return triple(input:getInt(),input:getInt(),input:getInt()) end
SquareCoord={new=triple,load=coords.load}
function coords:equals(other)
    return type(other)=='table' and other.x==coords.x
        and self[1]==other[1] and self[2]==other[2] and self[3]==other[3]
end
function coords:hashCode()
    return ((self[1]*31+self[2])*31+self[3]+2147483648)%4294967296-2147483648
end
function coords:toString()
    return string.format('SquareCoord[x=%d, y=%d, z=%d]',self[1],self[2],self[3])
end
cm.__eq,cm.__tostring=coords.equals,coords.toString
function nav:getCoords() return triple(self:getX(),self:getY(),self:getZ()) end
local function neighbor(dx,dy,dz)
    return function(self,provider)
        local source=provider or self:getCell()
        return source:getGridSquare(self:getX()+dx,self:getY()+dy,self:getZ()+dz)
    end
end
nav.getEast,nav.getWest=neighbor(1,0,0),neighbor(-1,0,0)
nav.getSouth,nav.getNorth=neighbor(0,1,0),neighbor(0,-1,0)
nav.getSquareAbove,nav.getSquareBelow=neighbor(0,0,1),neighbor(0,0,-1)
function nav:getOppositeSquare(edge)
    if edge==GridSquareEdgeFacingDirection.NORTH_SOUTH then return self:getNorth() end
    if edge==GridSquareEdgeFacingDirection.EAST_WEST then return self:getWest() end
end
-- Adjacency describes retained tiles. A neighboring tile alone does
-- not imply traversability. Only explicit path pointers can say that.
function nav:getAdjacentSquare(dir)
    if not dir or dir:ordinal()>=8 then return nil end
    if self.neighbors and self.neighbors[dir]~=nil then return self.neighbors[dir] or nil end
    return self:getTileInDirection(dir)
end
function nav:setAdjacentSquare(dir,sq)
    assert(dir and dir:ordinal()<8)
    if sq and api.privateSquare and (api.privateSquare(self) or api.privateSquare(sq))
        and self:getCell()~=sq:getCell() then return end
    if not self.neighbors then self.neighbors={} end
    self.neighbors[dir]=sq or false
end
function nav:getSurroundingSquares()
    local ring={}
    for i=0,7 do ring[i+1]=self:getAdjacentSquare(IsoDirections.fromIndex(i)) end
    return ring
end
function nav:isAdjacentTo(other)
    if self==other then return true end
    if not other then return false end
    for i=0,7 do
        if self:getAdjacentSquare(IsoDirections.fromIndex(i))==other then return true end
    end
    return false
end
local function path(name)
    local key=name:lower()
    nav['get'..name]=function(self) return self[key] end
    nav['set'..name]=function(self,sq) self[key]=sq end
end
for _,name in ipairs({'N','E','S','W'}) do path(name) end
function nav:getAdjacentPathSquare(dir)
    if dir and dir:ordinal()<8 then return self[dir:name():lower()] end
end
function nav:isShop()
    local room=self:getRoom()
    return room~=nil and room:isShop()
end
function nav:getRoomSize()
    local room=self:getRoom()
    return room and room:getSquares():size() or -1
end
local rooms=setmetatable({},{__mode='v'})
local exitMethods={}
local exitMeta={__index=exitMethods,__metatable=false}
local links=setmetatable({},{__mode='k'})
function IsoRoomExit.new(origin,...)
    local a,b,c,d=...
    local room,other,x,y,z=origin,nil,a,b,c
    if select('#',...)==4 then other,x,y,z=a,b,c,d
    elseif links[origin] then other,room=origin,nil end
    assert(type(x)=='number' and type(y)=='number' and type(z)=='number'
        and (not other or links[other]),'invalid room exit')
    local e=setmetatable({from=room,to=other,x=x,y=y,layer=z,type=IsoRoomExit.ExitType.Door},exitMeta)
    links[e]=true
    if other then other.to=e end
    return e
end
local function isDoor(obj)
    local kind=obj and api.edgeKind and api.edgeKind(obj)
    return kind=='door' or kind=='thumpable' and obj:isDoor()
end
local function doorOn(sq)
    if not sq then return nil end
    local list=sq:getSpecialObjects()
    if list:isEmpty() then return nil end
    local first=list:get(0)
    if isDoor(first) then return first end
end
function exitMethods:getDoor(cell)
    return doorOn(cell:getGridSquare(self.x,self.y,self.layer))
        or doorOn(cell:getGridSquare(self.x,self.y+1,self.layer))
        or doorOn(cell:getGridSquare(self.x+1,self.y,self.layer))
end
local function sameRoom(left,right)
    if left==right then return true end
    if left and right and left.getRoomDef and right.getRoomDef then
        local a,b=left:getRoomDef(),right:getRoomDef()
        return a~=nil and b~=nil and a.id~='-1' and a.id==b.id
    end
    return false
end
local function getExitAt(list,x,y,z)
    for _,e in ipairs(list) do
        if e.x==x and e.y==y and e.layer==z then return e end
    end
end
-- A door with an unobserved opposite square cannot establish an
-- outdoor exit. Recompute from current special objects after edits.
local function roomExits(room)
    local exits,seen={},{}
    local list=room:getSquares()
    for i=0,list:size()-1 do
        local sq=list:get(i)
        local function scan(owner)
            if not owner then return end
            local objects=owner:getSpecialObjects()
            for j=0,objects:size()-1 do
                local obj=objects:get(j)
                if isDoor(obj) and not seen[obj] then
                    local far=obj:getOppositeSquare()
                    if far and (owner==sq or far==sq) then
                        seen[obj]=true
                        local other=owner==sq and far or owner
                        local dest=other:getRoom()
                        if not sameRoom(room,dest) then
                            local e=IsoRoomExit.new(room,sq:getX(),sq:getY(),sq:getZ())
                            IsoRoomExit.new(dest,e,other:getX(),other:getY(),other:getZ())
                            exits[#exits+1]=e
                        end
                    end
                end
            end
        end
        scan(sq)
        scan(sq:getEast())
        scan(sq:getSouth())
    end
    return exits
end
function api.roomHasExits(room) return #roomExits(room)>0 end
local function drawSquare(room,filter,...)
    local def=room.getRoomDef and room:getRoomDef()
    if def then
        if def:getW()<=0 or def:getH()<=0 then return nil end
        for _=1,100 do
            local sq=api.scopedSquare(def,def:getX()+ZombRand(def:getW()),
                def:getY()+ZombRand(def:getH()),def:getZ())
            if sq and (sq:getRoom()==room or sq:getRoomIDString()==def:getIDString())
                and sq:isFree(true) and (not filter or filter(sq,...)) then return sq end
        end
    else
        local list=room:getSquares()
        if list:isEmpty() then return nil end
        for _=1,100 do
            local sq=list:get(ZombRand(list:size()))
            if sq:isFree(true) and (not filter or filter(sq,...)) then return sq end
        end
    end
end
local function interior(sq) return not sq:isWallSquare() and sq:isGoodSquare() end
local function empty(sq) return not sq:isDoorOrWallSquare() and sq:getObjects():size()<2 end
local function wall(sq) return sq:isFreeWallSquare() and not sq:isDoorSquare() end
local function bindRoom(square,room)
    function room:isRural()
        local b=self:getBuilding()
        if not b or not b.getDef or not b:getDef() then return false end
        return b:getDef():isRural()
    end
    local id=square and square:getRoomIDString()
    local index=id and id~='-1' and rooms[id]
    if not index then
        index=setmetatable({},{__mode='v'})
        if id and id~='-1' then rooms[id]=index end
    end
    if square then index[square:getCoords():toString()]=square end
    function room:isShop()
        return self:getName()~=nil and ItemPickerJava~=nil and ItemPickerJava.isShop~=nil
            and ItemPickerJava.isShop(self:getName(),nil)==true
    end
    function room:getSquares()
        local ordered={}
        for _,sq in pairs(index) do ordered[#ordered+1]=sq end
        table.sort(ordered,function(a,b)
            if a:getZ()~=b:getZ() then return a:getZ()<b:getZ() end
            if a:getY()~=b:getY() then return a:getY()<b:getY() end
            return a:getX()<b:getX()
        end)
        local list=ArrayList.new()
        for _,sq in ipairs(ordered) do list:add(sq) end
        return list
    end
    room.getTileList=room.getSquares
    function room:getFreeTile()
        local list=self:getTileList()
        if list:isEmpty() then return nil end
        local exits=roomExits(self)
        for _=1,100 do
            local sq=list:get(ZombRand(list:size()))
            if not getExitAt(exits,sq:getX(),sq:getY(),sq:getZ()) and sq:isFree(true) then return sq end
        end
    end
    function room:getRandomSquare()
        local list=self:getSquares()
        if not list:isEmpty() then return list:get(ZombRand(list:size())) end
    end
    function room:getRandomFreeSquare() return drawSquare(self) end
    function room:getRandomDoorFreeSquare() return drawSquare(self,nav.isGoodSquare) end
    function room:getRandomWallFreeSquare() return drawSquare(self,interior) end
    function room:getRandomWallFreePairSquare(dir,both)
        return drawSquare(self,nav.isFreeWallPair,dir,both)
    end
    function room:getRandomWallSquare() return drawSquare(self,wall) end
    function room:getRandomDoorAndWallFreeSquare() return drawSquare(self,empty) end
    function room:add2TileBench(name,one,two,three,four,both)
        local north=ZombRand(2)==0
        local sq=north and self:getRandomWallFreePairSquare(IsoDirections.N,both)
        if not sq then sq=self:getRandomWallFreePairSquare(IsoDirections.E,both) end
        if not north and not sq then
            north=true
            sq=self:getRandomWallFreePairSquare(IsoDirections.N,both)
        end
        if not sq then return false end
        local dir=north and IsoDirections.N or IsoDirections.E
        return api.pairedStation(sq,sq:getAdjacentSquare(dir),name,north and one or three,north and two or four)
    end
    function room:addMetalWorkbench()
        return self:add2TileBench('Base.Metalworkbench','crafted_02_2','crafted_02_3',
            'crafted_02_0','crafted_02_1',true)
    end
    function room:addOldPotteryWheel()
        return self:add2TileBench('Base.Pottery_Wheel','crafted_01_64','crafted_01_65',
            'crafted_01_66','crafted_01_67',false)
    end
    function room:addModernPotteryWheel()
        local start=ZombRand(2)==0 and 92 or 88
        local function tile(i) return 'crafted_01_'..(start+i) end
        return self:add2TileBench('Base.Pottery_Wheel_Modern',tile(0),tile(1),tile(2),tile(3),false)
    end
    function room:addPotteryWheel()
        if ZombRand(2)==0 then return self:addOldPotteryWheel() end
        return self:addModernPotteryWheel()
    end
    function room:spawnRandomWorkstation()
        local sq=self:getRandomWallSquare() or self:getRandomDoorFreeSquare()
        if not sq then return false end
        sq:spawnRandomWorkstation()
        return true
    end
    function room:spawnRandom2TileWorkstation()
        if ZombRand(3)==0 then
            local success
            if ZombRand(2)==0 then success=self:addMetalWorkbench() else success=self:addPotteryWheel() end
            if success then return true end
        end
        return self:spawnRandomWorkstation()
    end
end
local buildingInstances,nextId={},0
local function bindBuilding(view,id)
    local state=id and buildingInstances[id]
    if not state then
        state={id=nextId,toxic=false}
        if id then buildingInstances[id]=state end
        nextId=nextId+1
    end
    function view:getID() return state.id end
    function view:isToxic() return state.toxic end
    function view:setToxic(value) state.toxic=value==true end
    function view:isAllExplored()
        local def=self:getDef()
        if def then return def:isAllExplored() end
        return false
    end
    function view:isEntirelyEmptyOutside()
        local def=self:getDef()
        return def~=nil and def:isEntirelyEmptyOutside()
    end
    function view:setAllExplored(value,exception)
        local def=self:getDef()
        if not def then return end
        def:setAlarmed(false)
        def:setAllExplored(value)
        if not id then return end
        for _,room in ipairs(def.defs) do
            for _,sq in ipairs(api.scopedBox(room,room.x,room.y,room.x2+1,room.y2+1,room.level,room.level)) do
                sq:setHourSeenToCurrent()
            end
        end
    end
    function view:isResidential() return self:containsRoom('bedroom') end
    function view:hasRoom(name) return self:containsRoom(name) end
    local function collectRooms(name,skip)
        local list={}
        if not id then
            for i=0,view.rooms:size()-1 do
                local r=view.rooms:get(i)
                if (not name or name==r:getName()) and (not skip or not skip:contains(r:getName())) then
                    list[#list+1]=r
                end
            end
            return list
        end
        for _,def in ipairs(view:getDef().defs) do
            if (not name or name==def:getName()) and (not skip or not skip:contains(def:getName())) then
                local room=def:getIsoRoom()
                if room then list[#list+1]=room end
            end
        end
        return list
    end
    local function choose(list)
        if #list>0 then return list[1+ZombRand(#list)] end
    end
    function view:getRandomRoom(name) return choose(collectRooms(name)) end
    function view:getRandomRoomExcluding(skip) return choose(collectRooms(nil,skip)) end
    function view:getFreeTile()
        local rooms=collectRooms()
        while #rooms>0 do
            local candidate=table.remove(rooms,1+ZombRand(#rooms)):getFreeTile()
            if candidate then return candidate end
        end
    end
    function view:CalculateExits()
        local all=ArrayList.new()
        for _,room in ipairs(collectRooms()) do
            if room:getRoomDef() and room:getRoomDef():getZ()==0 then
                for _,e in ipairs(roomExits(room)) do
                    if not e.to.from then all:add(e) end
                end
            end
        end
        self.exits=all
    end
    function view:CalculateWindows()
        local all=ArrayList.new()
        local total=0
        for _,room in ipairs(collectRooms()) do
            local count=0
            local function scan(sq,north,check)
                if not sq then return end
                local def=check and sq:getBuildingDef()
                if not def or def:getIDString()~=id then
                    local collide=north and IsoFlagType.collideN or IsoFlagType.collideW
                    local glass=north and IsoFlagType.transparentN or IsoFlagType.transparentW
                    if sq:has(collide) and sq:has(glass) then count=count+1 end
                end
                if north or check then
                    local list=sq:getSpecialObjects()
                    for j=0,list:size()-1 do
                        local obj=list:get(j)
                        if obj and api.edgeKind(obj)=='window' then all:add(obj) end
                    end
                end
            end
            local squares=room:getTileList()
            for i=0,squares:size()-1 do
                local sq=squares:get(i)
                scan(sq,true,false)
                scan(sq,false,false)
                scan(sq:getSouth(),true,true)
                scan(sq:getEast(),false,true)
            end
            room.transparentWalls=count
            total=total+count
        end
        self.windows,self.transparentWalls=all,total
    end
    function view:getRandomFirstFloorWindow()
        self:CalculateWindows()
        local choices={}
        for i=0,self.windows:size()-1 do
            local obj=self.windows:get(i)
            if obj:getZ()<=0 then choices[#choices+1]=obj end
        end
        return choose(choices)
    end
    function view:hasWater()
        for _,room in ipairs(collectRooms()) do
            if room.hasWater and room:hasWater() then return true end
            local squares=room:getSquares()
            for i=0,squares:size()-1 do
                local objects=squares:get(i):getObjects()
                for j=0,objects:size()-1 do
                    local obj=objects:get(j)
                    if obj and obj.hasWater and obj:hasWater() then return true end
                end
            end
        end
        return false
    end
    local function containers()
        local found=ArrayList.new()
        for _,room in ipairs(collectRooms()) do
            local list=room.getContainer and room:getContainer()
            if list then
                for i=0,list:size()-1 do
                    local inv=list:get(i)
                    if inv and not found:contains(inv) then found:add(inv) end
                end
            end
            local squares=room:getSquares()
            for i=0,squares:size()-1 do squares:get(i):getObjectContainers(nil,nil,found) end
        end
        return found
    end
    function view:getContainerWith(kind)
        local list=containers()
        for i=0,list:size()-1 do
            local inv=list:get(i)
            if inv.HasType and inv:HasType(kind) then return inv end
        end
    end
    local function selectContainer(types)
        local list,choices=containers(),{}
        for i=0,list:size()-1 do
            local inv=list:get(i)
            if not types or types[inv:getType()] then choices[#choices+1]=inv end
        end
        return choose(choices)
    end
    function view:getRandomContainerSingle(name)
        return selectContainer(name and {[name]=true})
    end
    function view:getRandomContainer(names)
        local allowed
        if names then
            allowed={}
            for name in names:gmatch('[^,]+') do allowed[name]=true end
        end
        return selectContainer(allowed)
    end
end
local detachedRooms,detachedBuildings=setmetatable({},{__mode='k'}),setmetatable({},{__mode='k'})
function api.isDetachedRoom(r) return detachedRooms[r]==true end
function api.isDetachedBuilding(b) return detachedBuildings[b]==true end
VirtualZombieManager=VirtualZombieManager or {}
VirtualZombieManager.instance=VirtualZombieManager.instance or {}
function VirtualZombieManager.instance:shouldSpawnZombiesOnLevel(z,cell)
    if api.scratchCell(cell) then
        local nearby=false
        api.eachInventoryConnection(cell,function(_,player)
            if math.abs(z-math.floor(player:getZ()))<=1 then nearby=true end
        end)
        return nearby
    end
    local players=getOnlinePlayers()
    for i=0,players:size()-1 do
        local p=players:get(i)
        if p and math.abs(z-math.floor(p:getZ()))<=1 then return true end
    end
    return false
end
local function buildingCell(def,fallback)
    local grid=def and api.definitionGrid(def)
    if grid then return api.terrainOwner(grid) or (grid==api.metaGrid and getCell() or nil) end
    if fallback and api.scratchCell(fallback) then return fallback end
    if not def or not api.detachedDefinition(def) then return getCell() end
end
local function seeRoom(self)
    local b=self:getBuilding()
    if not detachedBuildings[b] then return end
    local def=b:getDef()
    if def and StashSystem.isStashBuilding(def) then StashSystem.visitedBuilding(def) end
    local cell=buildingCell(def)
    for i=0,b.rooms:size()-1 do
        local r=b.rooms:get(i)
        if detachedRooms[r] and r.def and VirtualZombieManager.instance:shouldSpawnZombiesOnLevel(r.def.level,cell) then
            if not r.def:isExplored() then r.def:setExplored(true) end
            if cell then cell:roomSpotted(r) end
        end
    end
end
BuildingScore={}
function BuildingScore.new(b)
    return {food=0,wood=0,weapons=0,defense=0,size=0,safety=0,building=b}
end
IsoRoom={MAXIMUM_DAYS=1000000000}
IsoBuilding={poorBuildingScore=10,goodBuildingScore=100}
function IsoRoom.new()
    local r={roomDef='none',seen=1000000000,visited=1000000000,layer=0,transparentWalls=0}
    detachedRooms[r]=true
    for _,key in ipairs({'beds','exits','tileList','rects','squares'}) do r[key]=ArrayList.new() end
    bindRoom(nil,r)
    function r:getRoomDef() return self.def end
    function r:getName() return self.roomDef end
    function r:getBuilding() return self.building end
    function r:getSquares() return self.squares end
    function r:getTileList() return self.tileList end
    function r:getRectsBounds()
        if self.rectsBounds then return self.rectsBounds end
        if self.rects:isEmpty() then return nil end
        local x,y,right,bottom=math.huge,math.huge,-math.huge,-math.huge
        for i=0,self.rects:size()-1 do
            local rect=self.rects:get(i)
            x,y=math.min(x,rect:getX()),math.min(y,rect:getY())
            right,bottom=math.max(right,rect:getX2()),math.max(bottom,rect:getY2())
        end
        self.rectsBounds={x=x,y=y,width=right-x,height=bottom-y}
        return self.rectsBounds
    end
    function r:isInside(x,y,z)
        if self.layer~=z then return false end
        for i=0,self.rects:size()-1 do if self.rects:get(i):contains(x,y) then return true end end
        return false
    end
    function r:addSquare(sq)
        if sq and not self.squares:contains(sq) then self.squares:add(sq) end
    end
    function r:getExitAt(x,y,z)
        for i=0,self.exits:size()-1 do
            local v=self.exits:get(i)
            if v.x==x and v.y==y and v.layer==z then return v end
        end
    end
    function r:addExitTo(a,b)
        if not a or not b then return end
        local first,second=a:getRoom(),b:getRoom()
        local use=first or second
        if not detachedRooms[use] or second and not detachedRooms[second] then return end
        local e=IsoRoomExit.new(use,a:getX(),a:getY(),a:getZ())
        if use==first and second then
            local other=second:getExitAt(b:getX(),b:getY(),b:getZ())
            if not other then
                other=IsoRoomExit.new(second,b:getX(),b:getY(),b:getZ())
                second.exits:add(other)
            end
            e.to=other
        else
            if not detachedBuildings[use.building] then return end
            use.building.exits:add(e)
            IsoRoomExit.new(e,b:getX(),b:getY(),b:getZ())
        end
        use.exits:add(e)
    end
    function r:removeSquare(sq)
        self.squares:remove(sq)
        local e=self:getExitAt(sq:getX(),sq:getY(),sq:getZ())
        if e then
            self.exits:remove(e)
            if e.to then e.from=nil end
            if detachedBuildings[self.building] then self.building.exits:remove(e) end
        end
        local objects=sq:getObjects()
        for i=0,objects:size()-1 do
            local v=objects:get(i)
            if v and self.lightSwitches:contains(v) then self.lightSwitches:remove(v) end
        end
    end
    function r:refreshSquares()
        self.windows:clear()
        self.containers:clear()
        self.waterSources:clear()
        self.exits:clear()
        local copy=ArrayList.new()
        copy:addAll(self.squares)
        self.squares:clear()
        for i=0,copy:size()-1 do self:addSquare(copy:get(i)) end
    end
    function r:AddToBuilding(b)
        if not detachedBuildings[b] then return end
        self.building=b
        b:AddRoom(self)
        for i=0,self.exits:size()-1 do
            local other=self.exits:get(i).to
            local adjacent=other and other.from
            if detachedRooms[adjacent] and not adjacent.building then adjacent:AddToBuilding(b) end
        end
    end
    r.onSee=seeRoom
    function r:spawnZombies()
        if detachedRooms[self] and self.def then
            VirtualZombieManager.instance:addZombiesToMap(1,self.def,false)
        end
    end
    function r:CreateBuilding(cell)
        local b=IsoBuilding.new(cell)
        self:AddToBuilding(b)
        return b
    end
    function r:clear(loading)
        if self.def and self.def:getIsoRoom()==self then api.attachDefinitionView(self.def,nil) end
        self.building,self.def,self.rectsBounds=nil,nil,nil
        self.lightSwitches:clear()
        self.rects:clear()
        if not loading then
            for i=0,self.roomLights:size()-1 do
                local lamp=self.roomLights:get(i)
                lamp.active,lamp.id=false,0
            end
        end
        self.roomLights:clear()
        self.squares:clear()
    end
    api.attachDetachedRoomLights(r)
    return r
end
local function fromRoom(def)
    if not api.detachedDefinition(def) then return nil end
    local existing=def:getIsoRoom()
    if existing then return existing end
    local r=IsoRoom.new()
    r.def,r.roomDef,r.layer=def,def:getName(),def:getZ()
    r.rects:addAll(def:getRects())
    api.attachDefinitionView(def,r)
    return r
end
function IsoBuilding.new(cell)
    local b={isResidence=true,scoreUpdate=-120+ZombRand(120),transparentWalls=0}
    detachedBuildings[b]=true
    for _,key in ipairs({'exits','container','rooms','windows','lights'}) do b[key]=ArrayList.new() end
    bindBuilding(b,nil)
    function b:getDef() return self.def end
    function b:getRoomsNumber() return self.rooms:size() end
    function b:FillContainers()
        for i=0,self.rooms:size()-1 do
            local room=self.rooms:get(i)
            if detachedRooms[room] then
                if room:getName():find('shop',1,true) then self.isResidence=false end
                local tiles=room:getTileList()
                for j=0,tiles:size()-1 do
                    local sq=tiles:get(j)
                    local objects=sq:getObjects()
                    for k=0,objects:size()-1 do
                        local obj=objects:get(k)
                        if obj and obj.hasWater and obj:hasWater() then room:getWaterSources():add(obj) end
                        local c=obj and obj.getContainer and obj:getContainer()
                        if c then self.container:add(c); room:getContainer():add(c) end
                    end
                    if sq:has(IsoFlagType.bed) then room.beds:add(sq) end
                end
            end
        end
    end
    local function addOutsideLight(obj,other,...)
        local from,owner=...
        local sq
        if other or select('#',...)==0 then sq=obj:getSquare() else sq=from end
        if not sq or sq:getRoom() then return end
        local ownerCell=buildingCell(b.def,cell)
        if not ownerCell or sq:getCell()~=ownerCell then return end
        -- Per-player ambient remains at its zero initialization on this host.
        local lamp=IsoLightSource.new(sq:getX(),sq:getY(),sq:getZ(),0,0,0,7,owner)
        b.lights:add(lamp)
        ownerCell:getLamppostPositions():add(lamp)
    end
    function b:addWindow(obj,other,...)
        self.windows:add(obj)
        addOutsideLight(obj,other,...)
    end
    function b:addDoor(obj,other,...) addOutsideLight(obj,other,...) end
    function b:forceAwake()
        local def=self:getDef()
        if not def then return end
        for _,sq in ipairs(api.scopedBox(def,def.x,def.y,def.x2+1,def.y2+1,0,4)) do
            local occupants=sq:getMovingObjects()
            for i=0,occupants:size()-1 do
                local v=occupants:get(i)
                if api.isPreviewActor(v) and v.forceAwake then v:forceAwake() end
            end
        end
    end
    function b:ScoreBuildingGeneral(score)
        score.food,score.weapons,score.wood=0,0,0
        score.building=self
        score.defense=(self.exits:size()-1)*140-self.transparentWalls*40
        score.size=(self.rooms:size()+self.container:size())*10
        return score
    end
    function b:ScoreBuildingPersonSpecific(desc,farGood)
        local score=self.rooms:size()*5+self.exits:size()*15-self.transparentWalls*10
        for i=0,self.container:size()-1 do score=score+self.container:get(i):getItems():size()*3 end
        local current=buildingCell(self.def,cell)
        local scores=current and current:getBuildingScores()
        local id=self:getID()
        local saved=scores and scores:get(id)
        if not saved then
            saved=self:ScoreBuildingGeneral(BuildingScore.new(self))
            if scores and id~=nil then scores:put(id,saved) end
        end
        score=score+(saved.defense+saved.food+saved.size+saved.weapons+saved.wood)*10
        local x,y=-10000,-10000
        if not self.exits:isEmpty() then
            local first=self.exits:get(0)
            x,y=first.x,first.y
        end
        local actor=desc:getInstance()
        local distance=IsoUtils.DistanceManhatten(actor:getX(),actor:getY(),x,y)
        if distance>0 then
            if farGood then score=score*(distance*0.5) else score=score/(distance*0.5) end
        end
        return score
    end
    function b:update()
        if self.exits:isEmpty() then return end
        self.scoreUpdate=self.scoreUpdate-1
        if self.scoreUpdate>0 then return end
        self.scoreUpdate=self.scoreUpdate+120
        local current=buildingCell(self.def,cell)
        if not current then return end
        local scores,id=current:getBuildingScores(),self:getID()
        local score=self:ScoreBuildingGeneral(scores:get(id) or BuildingScore.new(self))
        -- The reference has no per-tile safety accrual.
        self.safety=0
        scores:put(id,score)
    end
    function b:containsRoom(name)
        for i=0,self.rooms:size()-1 do if self.rooms:get(i):getName()==name then return true end end
        return false
    end
    function b:AddRoom(room)
        if not detachedRooms[room] then return end
        self.rooms:add(room)
        local rect=room.bounds or room:getRectsBounds()
        if not rect then return end
        local old=self.bounds or rect
        local x,y=math.min(old.x,rect.x),math.min(old.y,rect.y)
        self.bounds={x=x,y=y,width=math.max(old.x+old.width,rect.x+rect.width)-x,
            height=math.max(old.y+old.height,rect.y+rect.height)-y}
    end
    function b:CreateFrom(building,meta)
        if not api.detachedDefinition(building) then return end
        self.def=building
        for i=0,building.rooms:size()-1 do
            local r=fromRoom(building.rooms:get(i))
            if r then
                r.building=self
                if not self.rooms:contains(r) then self:AddRoom(r) end
            end
        end
    end
    return b
end
function api.detachedIsoRoom(def)
    local room=fromRoom(def)
    if not room or room.building then return room end
    local b=def:getBuilding()
    if not b then
        b=BuildingDef.new()
        b.rooms:add(def)
        def:setBuilding(b)
        b:CalculateBounds()
    end
    if api.detachedDefinition(b) then IsoBuilding.new():CreateFrom(b) end
    return room
end
local function distance(self,x,y,proper)
    local a,b=self:getCenterX(),self:getCenterY()
    local other=type(x)=='table'
    if other then
        local target=x
        if target.getCenterX and target.getCenterY then
            x,y=target:getCenterX(),target:getCenterY()
        else x,y=target:getX(),target:getY() end
    else
        x,y=x+0.5,y+0.5
        if not proper then a,b=self:getX(),self:getY() end
    end
    if proper and other then return math.sqrt((x-a)^2+(y-b)^2) end
    return math.abs(x-a)+math.abs(y-b)
end
function api.projectSquare(square,geometry)
    if api.installOverlayFlags then api.installOverlayFlags(square) end
    if api.erosionSquare then api.erosionSquare(square) end
    for name,method in pairs(nav) do if not square[name] then square[name]=method end end
    function square:getCenterX() return self:getX()+0.5 end
    function square:getCenterY() return self:getY()+0.5 end
    function square:isInsideRectangle(x,y,w,h)
        local a,b=self:getX(),self:getY()
        return a>=x and a<x+w and b>=y and b<y+h
    end
    function square:DistTo(x,y) return distance(self,x,y,false) end
    function square:DistToProper(x,y) return distance(self,x,y,true) end
    if api.privateSquare and api.privateSquare(square) then return end
    local room=square:getRoom()
    if not square.isInARoom then function square:isInARoom() return room~=nil end end
    if geometry then
        function square:getRoomID() return api.spatialId(geometry.roomId) end
        function square:getRoomIDString() return geometry.roomId end
    elseif not square.getRoomID then
        function square:getRoomID() if not room then return -1 end end
    end
    if not square.getRoomIDString then
        function square:getRoomIDString()
            local key=self:getRoomID()
            if key then return string.format('%.0f',key) end
        end
    end
    local previous=square.getBuilding and square:getBuilding()
    local building=previous
    if room and geometry then
        local def,binding
        local function ready()
            if not def then def,binding=definitions(geometry) end
        end
        function room:getRoomDef() ready(); return def end
        function room:isInside(x,y,z) ready(); return def:isInside(x,y,z) end
        function room:getRectsBounds()
            ready()
            if not self.bounds then
                self.bounds={x=def.x,y=def.y,width=def:getW(),height=def:getH()}
            end
            return self.bounds
        end
        if geometry.buildingId then
            building=building or {}
            function building:getDef() ready(); return binding end
            function building:getRoomsNumber() return self:getDef():getRoomsNumber() end
            function building:containsRoom(name) return self:getDef():containsRoom(name) end
            bindBuilding(building,geometry.buildingId)
        end
        function room:getBuilding() return building end
        function square:getRoomDef() return room:getRoomDef() end
    elseif not square.getRoomDef then
        function square:getRoomDef() if room and room.getRoomDef then return room:getRoomDef() end end
    end
    function square:getBuilding() return building end
    function square:getBuildingDef()
        if building and building.getDef then return building:getDef() end
    end
    if room then bindRoom(square,room) end
    if api.retainCellSpace then api.retainCellSpace(square,room,building,geometry) end
    api.retainMetaSquare(square,room,geometry)
end
"#;
