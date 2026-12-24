//! Inventory callbacks receive their own view of the object that owns a
//! compartment. Only locally constructed objects can adopt scratch containers.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let single = lua.create_function(|_, n: f64| Ok(n as f32))?;
    let decimal = lua.create_function(|_, channel: f32| Ok(channel_string(channel)))?;
    lua.load(COLOR_INFO).set_mode(ChunkMode::Text).call::<()>((single.clone(), decimal))?;
    let methods = lua.load(FIELDS).set_mode(ChunkMode::Text).call::<Table>(single)?;
    let snapshot = lua.load(TILE_SNAPSHOT).set_mode(ChunkMode::Text).call::<mlua::Function>(())?;
    lua.load(OBJECTS).set_mode(ChunkMode::Text).call::<()>((api, methods, snapshot))
}

pub(super) fn channel_string(value: f32) -> String {
    if value.is_infinite() {
        return (if value.is_sign_negative() { "-Infinity" } else { "Infinity" }).to_owned();
    }
    if value.is_finite() && value != 0.0 && !(0.001..10_000_000.0).contains(&value.abs()) {
        let s = format!("{value:E}");
        if let Some((base, exp)) = s.split_once('E') {
            return format!("{base}{}E{exp}", if base.contains('.') { "" } else { ".0" });
        }
    }
    format!("{value:?}")
}

const COLOR_INFO: &str = r#"
local f,decimal=...
local c={}
local mt={__index=c,__metatable=false}
local known=setmetatable({},{__mode='k'})
ColorInfo={}
function ColorInfo.new(r,g,b,a)
    local v=setmetatable({},mt)
    known[v]=true
    if r==nil then return v:set(1,1,1,1) end
    return v:set(r,g,b,a)
end
function c:set(r,g,b,a)
    if known[r] then r,g,b,a=r.r,r.g,r.b,r.a end
    self.r,self.g,self.b,self.a=f(r),f(g),f(b),f(a)
    return self
end
function c:setRGB(r,g,b) return self:set(r,g or r,b or r,self.a) end
function c:setABGR(n)
    local function byte(divisor) return f((math.floor(n/divisor)%256)/255) end
    return self:set(byte(1),byte(256),byte(65536),byte(16777216))
end
function c:min(r,g,b,a)
    local min=math.min
    return self:set(min(self.r,r),min(self.g,g),min(self.b,b),min(self.a,a))
end
function c:minRGB(r,g,b) return self:min(r,g or r,b or r,1) end
function c:getR() return self.r end
function c:getG() return self.g end
function c:getB() return self.b end
function c:getA() return self.a end
function c:toColor() return Color.new(self.r,self.g,self.b,self.a) end
function c:toImmutableColor() return ImmutableColor.new(self.r,self.g,self.b,self.a) end
function c:desaturate(amount)
    local s=f(amount)
    local gray=f(f(f(self.r*f(0.3086))+f(self.g*f(0.6094)))+f(self.b*f(0.082)))
    local function mix(v) return f(f(gray*s)+f(v*f(1-s))) end
    self.r,self.g,self.b=mix(self.r),mix(self.g),mix(self.b)
end
function c:interp(to,delta,dest)
    local d=f(delta)
    local function mix(a,b) return f(a+f(f(b-a)*d)) end
    dest:set(mix(self.r,to.r),mix(self.g,to.g),mix(self.b,to.b),mix(self.a,to.a))
end
function c:equals(o)
    return known[o]==true and self.r==o.r and self.g==o.g and self.b==o.b and self.a==o.a
end
function c:toString()
    return 'Color ('..decimal(self.r)..','..decimal(self.g)..','..decimal(self.b)..','..decimal(self.a)..')'
end
mt.__tostring=c.toString
"#;

const FIELDS: &str = r#"
local float=...
local methods={}
local function bind(method,key,kind,default,write)
    if not write then
        methods[method]=function(self)
            if self[key]~=nil then return self[key] end
            return default
        end
        return
    end
    methods[method]=function(self,v)
        if kind=='String' then assert(v==nil or type(v)=='string')
        elseif kind=='boolean' then assert(type(v)=='boolean')
        elseif kind=='float' then
            assert(type(v)=='number' and math.abs(v)<=3.4028234663852886e38)
            v=float(v)
        else
            local bound=kind=='short' and 32768 or 2147483648
            assert(type(v)=='number' and v%1==0 and v>=-bound and v<bound)
        end
        self[key]=v
    end
end
bind('SetName','name','String',nil,true)
bind('getDamage','damage','short',100,false)
function methods:getThumpCondition() return float(math.max(0,math.min(self:getDamage(),100))/100) end
function methods:GetVehicleSlowFactor(vehicle)
    local props=self:getProperties()
    if not props or not props:has('CarSlowFactor') then return 0 end
    local value=props:get('CarSlowFactor')
    local n=tonumber(value)
    assert(n and tostring(value):match('^[+-]?%d+$') and n>=-2147483648 and n<=2147483647,'invalid CarSlowFactor')
    return float(33-float((10-n+2147483648)%4294967296-2147483648))
end
bind('getDoRender','doRender','boolean',true,false)
bind('getKeyId','keyId','int',-1,false)
bind('getName','name','String',nil,false)
bind('getOffsetX','offsetX','float',64.0,false)
bind('getOffsetY','offsetY','float',192.0,false)
bind('getRenderYOffset','renderYOffset','float',0,false)
bind('getTile','tile','String',nil,false)
bind('getUsesExternalWaterSource','usesExternalWaterSource','boolean',false,false)
bind('haveSpecialTooltip','specialTooltip','boolean',false,false)
bind('isAnimating','animating','boolean',false,false)
bind('isMovedThumpable','movedThumpable','boolean',false,false)
bind('isNoPicking','noPicking','boolean',false,false)
bind('isOutlineOnMouseover','outlineOnMouseover','boolean',false,false)
bind('isSatChair','satChair','boolean',false,false)
bind('setSatChair','satChair','boolean',false,true)
bind('isSceneCulled','sceneCulled','boolean',false,false)
bind('setSceneCulled','sceneCulled','boolean',false,true)
bind('getOutlineThickness','outlineThickness','float',1,false)
bind('setOutlineThickness','outlineThickness','float',1,true)
bind('setAnimating','animating','boolean',false,true)
bind('setDamage','damage','short',100,true)
bind('setDoRender','doRender','boolean',true,true)
bind('setKeyId','keyId','int',-1,true)
bind('setMovedThumpable','movedThumpable','boolean',false,true)
bind('setName','name','String',nil,true)
bind('setNoPicking','noPicking','boolean',false,true)
bind('setOffsetX','offsetX','float',64.0,true)
bind('setOffsetY','offsetY','float',192.0,true)
bind('setOutlineOnMouseover','outlineOnMouseover','boolean',false,true)
bind('setSpecialTooltip','specialTooltip','boolean',false,true)
bind('setTile','tile','String',nil,true)
bind('setUsesExternalWaterSource','usesExternalWaterSource','boolean',false,true)
return methods
"#;

// Interpret the tile attributes of the selected compartment in source order.
// This is a local snapshot. Authority for traversal stays in the host terrain.
const TILE_SNAPSHOT: &str = r#"
local manager=IsoSpriteManager.instance
local f,t=IsoFlagType,IsoObjectType
local fields={ForceAmbient='forceAmbient',solidfloor='solidfloor',canBeRemoved='canBeRemoved',
    attachedFloor='attachedFloor',cutW='cutW',cutN='cutN',solid='solid',solidtrans='solidTrans',
    invisible='invisible',alwaysDraw='alwaysDraw',forceRender='forceRender',
    MoveWithWind='moveWithWind',TreatAsWallOrder='treatAsWallOrder'}
local function cut(sprite,p,side,collision,transparent,canPath)
    sprite['cut'..side]=true
    p:set(f['cut'..side])
    if collision then p:set(f['collide'..side]) end
    if transparent then p:set(f['transparent'..side]) end
    if canPath then p:set(f['canPath'..side]) end
end
local function attribute(sprite,p,k,v)
    local kind=t.FromString(k)
    if kind~=t.MAX then
        if kind~=t.wall or (sprite.tileType~=t.doorW and sprite.tileType~=t.doorN) then sprite:setTileType(kind) end
        if kind==t.doorW or kind==t.doorN then p:set(f[k]) end
        if kind==t.tree then
            if sprite.name=='e_riverbirch_1_1' then v='1' end
            p:set('tree',v)
            if sprite.name:match('^vegetation_trees') or (tonumber(v) or 1)>2 then p:set(f.blocksight)
            else p:unset(f.blocksight) end
            p:set('MaterialType','Wood_Solid')
        end
    elseif k=='firerequirement' or k=='fireRequirement' then
        sprite.firerequirement=tonumber(v)
    elseif k=='BurntTile' then sprite.burntTile=v
    elseif k=='FloorHeight' then
        if v=='OneThird' or v=='TwoThirds' then p:set(f['FloorHeight'..v]) end
    else
        if fields[k] then sprite[fields[k]]=true end
        if k=='WindType' then sprite.windType=tonumber(v) end
        if k=='RenderLayer' then sprite.renderLayer=v=='Floor' and 1 or 0 end
        if k=='name' then sprite:setParentObjectName(v) end
        p:set(k,v)
    end
    if k=='interior' and v=='false' then p:set(f.exterior) end
    if IsoPropertyType.CONTAINER:isProperty(k) then p:set(k,v,false) end
    if k=='WallSE' then
        cut(sprite,p,'W',false,false,false)
        p:set(f.WallSE)
    elseif k=='WallNW' or k=='WallNWTrans' or k=='UnbreakableWindowNW' then
        cut(sprite,p,'N',true,k~='WallNW',false)
        cut(sprite,p,'W',true,k=='WallNWTrans',false)
        sprite:setTileType(t.wall)
        if k~='UnbreakableWindowNW' then p:set(k,'',false) end
    else
        local side=k:match('([NW])Trans$') or k:match('([NW])$')
        if not side then return end
        if k=='Hoppable'..side then
            p:set(f['collide'..side]); p:set(f['canPath'..side]); p:set(f['transparent'..side])
        elseif k=='window'..side then
            p:set(f['Window'..side])
            p:set(f['transparent'..side])
            p:set('Window'..side,'Window'..side,false)
        elseif k=='Window'..side then
            p:set(k,v,false)
            cut(sprite,p,side,true,true,true)
            sprite:setTileType(t['windowF'..side])
            p:unset(f['Hoppable'..side])
        elseif k=='UnbreakableWindow'..side then
            cut(sprite,p,side,true,true,true)
            sprite:setTileType(t.wall)
        elseif k=='Wall'..side or k=='Wall'..side..'Trans' then
            cut(sprite,p,side,true,k:sub(-5)=='Trans',false)
            sprite:setTileType(t.wall)
            p:set(k,'',false)
        elseif k=='DoorWall'..side or k=='DoorWall'..side..'Trans' then
            cut(sprite,p,side,false,k:sub(-5)=='Trans',false)
            p:set(k,'',false)
        end
    end
end
return function(obj,rows)
    if rows.tileId then
        local sprite=IsoSprite.new(manager)
        sprite.id=rows.tileId
        if rows.tileName then
            local name=rows.tileName
            sprite:setName(name)
            sprite.textureName=name
            sprite.tilesetName,sprite.tileSheetIndex=name:match('^(.*)_(%d+)$')
            sprite.tileSheetIndex=tonumber(sprite.tileSheetIndex)
            local p=sprite:getProperties()
            local entries=rows.tileProperties
            for i=1,#entries,2 do attribute(sprite,p,entries[i],entries[i+1]) end
            if p:has('StopCar') and sprite:getTileType()~=t.tree then sprite:setTileType(t.isMoveAbleObject) end
            obj:getSquare():getProperties():AddProperties(p)
            obj.tile=name
            manager.namedMap:put(name,sprite)
        end
        manager.intMap:put(sprite.id,sprite)
        obj.sprite=sprite
    end
    if rows.overlay and rows.overlay~='' then obj:setOverlaySprite(rows.overlay,false) end
end
"#;

const OBJECTS: &str = r#"
local api,m,snapshot=...
api.installSpriteGrid(m)
api.installObjectFrames(m)
api.bindActorVisibility(m)
local mt={__index=m,__metatable=false}
local localObject=setmetatable({},{__mode='k'})
local shared=IsoSpriteManager.instance
local function standalone(name)
    local sprite=IsoSprite.new(shared)
    sprite:setName(name)
    sprite.textureName=name
    return sprite
end
IsoObject={}
api.installWater(m,localObject)
api.installPower(m)
api.bindObjectEntity(m,localObject)
api.installObjectStream(m,localObject)
function IsoObject.new(a,b,c,d)
    local self=setmetatable({dir=IsoDirections.N,secondary={}},mt)
    localObject[self]=true
    if api.bindObjectComponents then api.bindObjectComponents(self) end
    api.rememberObjectCell(self,a)
    if type(b)=='string' then
        self.square=a
        if type(c)=='boolean' then d,c=c,nil end
        if d~=nil then
            self.sprite=d and standalone(b) or shared.namedMap:get(b)
            self.tile,self.name=b,c
        elseif c~=nil then
            self.sprite,self.tile,self.spriteName,self.name=shared:getSprite(b),b,b,c
        else self.sprite=standalone(b) end
    elseif b~=nil then
        self.square=b
        if type(c)=='string' then self.sprite,self.tile=shared:getSprite(c),c
        else self.sprite=c end
    end
    return self
end
function IsoObject.getNew(...)
    if select('#',...)==0 and api.takeTerrainObject then
        local value=api.takeTerrainObject(false)
        if value then return value end
    end
    return IsoObject.new(...)
end
local lastRendered,lastRenderedRendered
function IsoObject.getLastRendered() return lastRendered end
function IsoObject.setLastRendered(obj) lastRendered=obj end
function IsoObject.getLastRenderedRendered() return lastRenderedRendered end
function IsoObject.setLastRenderedRendered(obj) lastRenderedRendered=obj end
function m:isItemAllowedInContainer(container,item) return true end
function m:isRemoveItemAllowedFromContainer(container,item) return true end
function m:TestCollide(actor,from,to) return false end
m.HasTooltip=api.object_has_tooltip
m.TestPathfindCollide=api.object_pathfind_collide
m.isLit=api.ordinary_object_lit
m.isZombie=api.ordinary_object_zombie
function m:getECSComponentMap()
    if not self.ecsComponentMap then self.ecsComponentMap=HashMap.new() end
    return self.ecsComponentMap
end
function m:addChild(child)
    if not self.children then self.children=ArrayList.new(4) end
    self.children:add(child)
end
function m:getRerouteCollide() return self.rerouteCollide end
function m:setRerouteCollide(obj) self.rerouteCollide=obj end
function m:getRerouteMask() return self.rerouteMask end
m.getRerouteMaskObject=m.getRerouteMask
function m:setRerouteMask(obj) self.rerouteMask=obj end
function api.decorateObject(obj,slot,corpse,rows)
    obj.dir=IsoDirections.N
    obj.secondary={}
    setmetatable(obj,mt)
    api.retainObject(obj,slot,corpse)
    snapshot(obj,rows)
    return obj
end
function m:getModData()
    if not self.modData then self.modData={} end
    return self.modData
end
function m:setModData(t)
    assert(t==nil or type(t)=='table')
    self.modData=t
end
function m:hasModData() return self.modData~=nil and next(self.modData)~=nil end
function m:getTable() return self.modData end
m.setTable=m.setModData
function m:getChunk()
    local sq=self:getSquare()
    if sq then return sq:getChunk() end
end
function m:getPosition(out)
    out:set(self:getX(),self:getY(),self:getZ())
    return out
end
function m:getRenderSquare() return self.renderSquareOverride or self:getSquare() end
ObjectRenderInfo={}
function ObjectRenderInfo.new(obj)
    return {object=obj,layer=api.enumClass('zombie.iso.fboRenderChunk.ObjectRenderLayer').None,targetAlpha=1,cutawayOutline=false,cutaway=false,
        renderX=0,renderY=0,renderWidth=0,renderHeight=0,renderScaleX=0,renderScaleY=0,renderAlpha=0}
end
function m:getRenderInfo(index)
    local info=ObjectRenderInfo.new(self)
    info.targetAlpha=0
    return info
end
function m:isOnScreen()
    local sq=self:getSquare()
    return sq~=nil and sq:IsOnScreen()
end
function m:DoSpecialTooltip(tooltip,sq)
    if not self:haveSpecialTooltip() then return end
    tooltip:setHeight(0)
    api.fire('DoSpecialTooltip',tooltip,sq)
    if tooltip:getHeight()==0 then tooltip:hide() end
end
function m:onAnimationFinished() self:setAnimating(false) end
local modelByObject=setmetatable({},{__mode='k'})
function m:getSpriteModel()
    local sprite=self:getSprite()
    local name=self.spriteModelName
    if name==nil and not (sprite and sprite.spriteModel) then return end
    local cache=modelByObject[self]
    if cache and cache.sprite==sprite then return cache.model end
    local model
    if name~=nil then model=getScriptManager():getSpriteModel(name)
    else model=sprite.spriteModel end
    modelByObject[self]={sprite=sprite,model=model}
    return model
end
function m:isUnbentObject(side) return BentFences.getInstance():isUnbentObject(self,side) end
function m:invalidateVispolyChunkLevel()
    local sq=self:getSquare()
    if sq then sq:invalidateVispolyChunkLevel() end
end
function m:isExistInTheWorld()
    local sq=self:getSquare()
    return sq~=nil and sq:getObjects():contains(self)
end
function m:isCharacter() return instanceof(self,'IsoLivingCharacter') end
function m:setType(kind)
    local sprite=self:getSprite()
    if sprite and sprite.setTileType then sprite:setTileType(kind) end
end
function m:invalidateRenderChunkLevel(mask)
    local sq=self:getSquare()
    if not sq then return end
    sq:invalidateRenderChunkLevel(mask)
    local overlay=self:getRenderSquare()
    if overlay and overlay~=sq then overlay:invalidateRenderChunkLevel(mask) end
end
function m:flagForHotSave()
    local chunk=self:getChunk()
    if chunk then chunk:flagForHotSave() end
end
function m:hasObjectAmbientEmitter()
    local chunk=self:getChunk()
    return chunk~=nil and chunk:hasObjectAmbientEmitter(self)
end
function m:addObjectAmbientEmitter(logic)
    local chunk=self:getChunk()
    if chunk then chunk:addObjectAmbientEmitter(self,logic) end
end
function m:checkAmbientSound()
    if not localObject[self] or not api.scratchSquare(self:getSquare()) then return end
    local props=self:getProperties()
    if props and props:has('AmbientSound') and self:getChunk() and not self:hasObjectAmbientEmitter() then
        self:addObjectAmbientEmitter(ObjectAmbientEmitters.AmbientSoundLogic.new():init(self))
    end
end
function m:checkHaveElectricity()
    if isServer() or not localObject[self] or not api.scratchSquare(self:getSquare()) then return end
    local stock=self:getContainerByEitherType('fridge','freezer')
    if stock and stock:isPowered() then
        self:getCell():addToProcessIsoObject(self)
        if self:getChunk() and not self:hasObjectAmbientEmitter() then
            self:addObjectAmbientEmitter(ObjectAmbientEmitters.FridgeHumLogic.new():init(self))
        end
    end
    self:checkAmbientSound()
    self:checkLightSourceActive()
end
function m:getMasterObject()
    local config=self:getSpriteConfig()
    if config then return config:getMultiSquareMaster() end
    return self
end
function m:getCell()
    local sq=self:getSquare()
    if sq and api.privateSquare and api.privateSquare(sq) then return sq:getCell() end
    return api.objectCell(self) or getCell()
end
function m:getSquare() return self.square end
function m:setSquare(sq) if localObject[self] then self.square=sq end end
function m:getX() return self:getSquare():getX() end
function m:getY() return self:getSquare():getY() end
function m:getZ() return self:getSquare():getZ() end
function m:getXi() return math.floor(self:getX()) end
function m:getYi() return math.floor(self:getY()) end
function m:getZi() return math.floor(self:getZ()) end
function m:getGameEntityType() return GameEntityType.IsoObject end
local function index(self,method)
    local sq=self:getSquare()
    local list=sq and sq[method] and sq[method](sq)
    return list and list:indexOf(self) or -1
end
function m:getObjectIndex() return index(self,'getObjects') end
function m:isFurnitureOccupied(actor)
    local sq=self:getSquare()
    local moving=sq and sq:getMovingObjects()
    if not moving then return false end
    for i=0,moving:size()-1 do
        local other=moving:get(i)
        if other~=actor and api.isPreviewActor(other) and other:getSitOnFurnitureObject()==self and
           other:getVariableString('SitOnFurnitureAnim')=='Idle' then return true end
    end
    return false
end
function m:removeFromSquare()
    if localObject[self] and api.unlinkTileProjection then api.unlinkTileProjection(self) end
end
function m:getSpecialObjectIndex() return index(self,'getSpecialObjects') end
function m:getStaticMovingObjectIndex() return index(self,'getStaticMovingObjects') end
function m:getMovingObjectIndex() return index(self,'getMovingObjects') end
function m:getWorldObjectIndex() return index(self,'getWorldObjects') end
function m:getEntityNetID()
    local i=self:getObjectIndex()
    local id=i<0 and -1 or self:getX()+self:getY()*65536+self:getZ()*4294967296+i*1099511627776
    api.entityIdChanged(self,id)
    return id
end
function m:getForwardIsoDirection() return self.dir end
function m:setForwardIsoDirection(dir)
    self.dir=type(dir)=='number' and IsoDirections.fromIndex(dir) or dir
end
m.getDir,m.setDir=m.getForwardIsoDirection,m.setForwardIsoDirection
function m:getForwardMovementIsoDirection() return self:getForwardIsoDirection() end
function m:hasAdjacentCanStandSquare()
    local sq=self:getSquare()
    return sq~=nil and sq.hasAdjacentCanStandSquare~=nil and sq:hasAdjacentCanStandSquare()
end
function m:getSprite() return self.sprite end
function m:getTextureName() if self.sprite then return self.sprite:getName() end end
function m:getCurrentFrameTex()
    if self.sprite then return self.sprite:getTextureForCurrentFrame(self:getForwardIsoDirection(),self) end
end
function m:isType(kind) return self:getType()==kind end
function m:getOverlaySprite() return self.overlaySprite end
function m:getOverlaySpriteColor() return self.overlayColor end
function m:setOverlaySpriteColor(r,g,b,a) self.overlayColor=ColorInfo.new(r,g,b,a) end
-- VM-local color and texture changes cannot cause a second host publication.
function m:setOverlaySprite(name,r,g,b,a,transmit)
    local color
    if type(r)=='number' and r> -1 then color=ColorInfo.new(r,g,b,a) end
    if not name or name:match('^%s*$') then
        if not self.overlaySprite then return false end
        self.overlaySprite=nil
    else
        local old=self.overlayColor
        local same=(not old and not color) or (old and old:equals(color))
        if self.overlaySprite and self.overlaySprite:getName()==name and same then return false end
        self.overlaySprite=shared:getSprite(name)
        self.overlaySprite:setName(name)
    end
    self.overlayColor=color
    return true
end
function m:setSprite(value)
    if type(value)=='string' then
        self.sprite,self.tile,self.spriteName=standalone(value),value,value
    else self.sprite=value end
end
function m:setSpriteFromName(name) self:setSprite(shared:getSprite(name)) end
function m:getSpriteName()
    if self.spriteName~=nil then return self.spriteName end
    if self.sprite then return self.sprite:getName() end
end
function m:getObjectName()
    return self:getName() or self.sprite and self.sprite:getParentObjectName() or 'IsoObject'
end
function m:toString()
    local sprite=self:getSprite()
    local name='UNKNOWN'
    if sprite then name=sprite:getName() or 'null' end
    return (self:getName() or 'null')..':'..(self:getSpriteName() or 'null')..':'..name
        ..':zombie.iso.IsoObject@'..string.format('%x',api.tileIdentity(self))
end
function m:getProperties()
    if self.sprite then return self.sprite:getProperties() end
end
function m:getType()
    local sprite=self:getSprite()
    if sprite and sprite.getTileType then return sprite:getTileType() end
    return sprite and sprite.tileType or IsoObjectType.MAX
end
function m:hasProperty(key)
    local props=self:getProperties()
    return props~=nil and props:has(key)
end
function m:getProperty(key)
    local props=self:getProperties()
    if props then return props:get(key) end
end
function m:propertyEquals(key,value)
    local p=self:getProperties()
    return p~=nil and p:propertyEquals(key,value)
end
m.propertyEqualsIgnoreCase=m.propertyEquals
function m:isCanPath()
    return self:getSquare()~=nil and self:getSprite()~=nil
        and (self:hasProperty(IsoFlagType.canPathW) or self:hasProperty(IsoFlagType.canPathN))
end
function m:isSpriteInvisible() return self:hasProperty(IsoFlagType.invisible) end
function m:isGrave()
    local label=self:getProperty(IsoPropertyType.CUSTOM_NAME)
    if label and (label:find('Grave',1,true) or label:find('grave',1,true)) then return true end
    local tex=self:getTextureName()
    return tex~=nil and tex:find('cemetary',1,true)~=nil
end
function m:isGrassLike()
    local tex=self:getTextureName()
    return tex~=nil and (self:isGrass() or tex:find('d_plants_',1,true)==1
        or tex:find('d_generic_1_',1,true)==1 or tex:find('d_floorleaves_',1,true)==1
        or tex:find('vegetation_groundcover_',1,true)==1)
end
function m:isOres()
    local tex=self:getTextureName()
    return tex~=nil and (tex:find('boulders_',1,true)==1 or tex:find('crafting_ore_',1,true)==1)
end
function m:isOre()
    local label=self:getProperty('CustomName')
    return label~=nil and (label:find('ironOre',1,true)~=nil or label:find('copperOre',1,true)~=nil
        or label:find('FlintBoulder',1,true)~=nil or label:find('LimestoneBoulder',1,true)~=nil)
end
function m:getFacing()
    local sprite=self:getSprite()
    if sprite then return sprite:getFacing() end
end
local function shelter(name)
    return type(name)=='string' and (name:find('Tent',1,true)~=nil or name:find('tent',1,true)~=nil
        or name:find('Shelter',1,true)~=nil or name:find('shelter',1,true)~=nil)
end
function m:isTent()
    return shelter(self:getProperty(IsoPropertyType.CUSTOM_NAME)) or shelter(self:getName())
end
function m:isBush()
    local sprite=self:getSprite()
    return sprite~=nil and (sprite.tilesetName=='f_bushes_1' or sprite:getProperties():get('Bush')~=nil)
end
function m:isGrass()
    local sprite=self:getSprite()
    local name=sprite and sprite:getName()
    return name~=nil and (name:find('e_newgrass_',1,true)==1 or name:find('blends_grassoverlays_',1,true)==1)
end
function m:isStump()
    local name=self:getProperty('CustomName')
    return name=='Small Stump' or name=='Tree Stump' or name=='Stump'
end
function m:isTableSurface()
    local props=self:getProperties()
    return props~=nil and props:isTable()
end
function m:isTableTopObject()
    local props=self:getProperties()
    return props~=nil and props:isTableTop()
end
function m:getSurfaceOffsetNoTable()
    local props=self:getProperties()
    return self:getRenderYOffset()+(props and props:getSurface()+props:getItemHeight() or 0)
end
function m:getSurfaceOffset() return self:isTableSurface() and self:getProperties():getSurface() or 0 end
function m:isGenericCraftingSurface()
    local sprite=self:getSprite()
    local props=sprite and sprite:getProperties()
    if not props then return false end
    local setting=props:get('GenericCraftingSurface')
    if setting=='true' then return true elseif setting=='false' then return false end
    local height=props:getSurface()
    return height>=24 and height<=47 and not props:isSurfaceOffset()
end
local types,edge,flag=IsoObjectType,GridSquareEdgeFacingDirection,IsoFlagType
local edgeFlags={'collide','window','door','transparent','cut','table','climbSheet','climbSheetTop',
    'Hoppable','attached','Window','TallHoppable','DoorWall','Wall','FloorAttachment'}
function m:getBlockedEdgeDirection()
    local p=self:getProperties()
    if not p then return nil end
    for _,suffix in ipairs({'N','W'}) do
        for _,name in ipairs(edgeFlags) do
            local f=flag[name..suffix]
            if f and p:has(f) then return suffix=='N' and edge.NORTH_SOUTH or edge.EAST_WEST end
        end
    end
end
function m:isStairsNorth()
    local t=self:getType()
    return t==types.stairsTN or t==types.stairsMN or t==types.stairsBN
end
function m:isStairsWest()
    local t=self:getType()
    return t==types.stairsTW or t==types.stairsMW or t==types.stairsBW
end
function m:isStairsObject() return self:isStairsNorth() or self:isStairsWest() end
function m:isWallN() return self:hasProperty(flag.WallN) or self:hasProperty(flag.WallNTrans) end
function m:isWallW() return self:hasProperty(flag.WallW) or self:hasProperty(flag.WallWTrans) end
function m:isWall() return self:isWallN() or self:isWallW() end
function m:isWallSE() return self.sprite~=nil and self.sprite:isWallSE() end
function m:getHoppableDirection()
    if self:hasProperty(flag.HoppableN) then return edge.NORTH_SOUTH end
    if self:hasProperty(flag.HoppableW) then return edge.EAST_WEST end
end
function m:isHoppable(...)
    if select('#',...)==0 then return self:getHoppableDirection()~=nil end
    local facing=...
    if facing==edge.NORTH_SOUTH then return self:hasProperty(flag.HoppableN) end
    return facing==edge.EAST_WEST and self:hasProperty(flag.HoppableW)
end
function m:isNorthHoppable() return self:isHoppable(edge.NORTH_SOUTH) end
function m:isTallHoppable() return self:hasProperty(flag.TallHoppableN) or self:hasProperty(flag.TallHoppableW) end
function m:getIsSurfaceNormalOffset()
    local props=self:getProperties()
    return props~=nil and props:isSurfaceOffset()
end
function m:getSurfaceNormalOffset()
    return self:getIsSurfaceNormalOffset() and self:getProperties():getSurface() or 0
end
function m:getWindowFrameDirection()
    if self:hasProperty(flag.WindowN) then return edge.NORTH_SOUTH end
    if self:hasProperty(flag.WindowW) then return edge.EAST_WEST end
end
function m:isWindow() return self:getWindowFrameDirection()~=nil end
function m:isWindowFrame(facing) return self:getWindowFrameDirection()==facing end
function m:isHoppableOrWindowFrame(facing) return self:isHoppable(facing) or self:isWindowFrame(facing) end
function m:getTileName()
    local p=self:getProperties()
    if p and p:has(IsoPropertyType.CUSTOM_NAME) then
        local name=p:get(IsoPropertyType.CUSTOM_NAME)
        if p:has(IsoPropertyType.GROUP_NAME) then return p:get(IsoPropertyType.GROUP_NAME)..' '..name end
        return name
    end
    return self:getName()
end
function m:isFloor()
    local props=self:getProperties()
    return props~=nil and props:has(IsoFlagType.solidfloor)
end
function m:isDestroyed() return self:getDamage()<=0 end
function m:getStressModFromThumping()
    local props=self:getProperties()
    if props and props:has(IsoPropertyType.FENCE_TYPE_HIGH) then
        if props:has(IsoPropertyType.WALL_N_TRANS) or props:has(IsoPropertyType.WALL_W_TRANS)
or props:has(IsoPropertyType.DOOR_TRANS) then return 0 end
        return 7
    end
    return instanceof(self,'IsoThumpable') and 15 or 25
end
local function ordinaryThumpable(self,actor)
    if self:isDestroyed() then return nil end
    if self:isMovedThumpable() then return self end
    if not actor or not instanceof(actor,'IsoZombie') then return nil end
    local fences=BentFences.getInstance()
    if not self:isHoppable() and fences:isEnabled() and fences:isUnbentObject(self) then
        if actor.getTarget and actor:getTarget() or actor.isRespondingToPlayerSound and actor:isRespondingToPlayerSound() then
return self
        end
    end
    if BrokenFences.getInstance():isBreakableObject(self) and actor.isCrawling and actor:isCrawling() then return self end
end
function m:getThumpableFor(actor,...)
    if select('#',...)>0 then return api.scoped_thumpable(ordinaryThumpable,self,actor,...) end
    return ordinaryThumpable(self,actor)
end
function m:isPropaneBBQ() return api.scoped_propane(instanceof(self,'IsoBarbecue'),self:getSprite()) end
function m:destroyFence(dir) BrokenFences.getInstance():destroyFence(self,dir) end
function m:Thump(z,count)
    local n=count or 1
    local sq=api.privateThumpSquare(self,z,n)
    if not sq then return end
    local target=self:getThumpableFor(z)
    if not target then return end
    if target~=self then
        if api.privateThumpObject(target) then target:Thump(z) end
        return
    end
    BentFences.getInstance():objectThump(self,sq,z,n)
end
function api.ordinaryThumpObject(obj)
    return localObject[obj] and obj.Thump==m.Thump and not api.edgeKind(obj)
end
function m:getFacingPosition(pos)
    if not self:getSquare() then return pos:set(0,0) end
    local p,x,y=self:getProperties(),self:getX(),self:getY()
    if p then
        if self:getType()==IsoObjectType.wall then
            if p:has(IsoFlagType.collideN) and p:has(IsoFlagType.collideW) then return pos:set(x,y) end
            if p:has(IsoFlagType.collideN) then return pos:set(x+0.5,y) end
            if p:has(IsoFlagType.collideW) then return pos:set(x,y+0.5) end
            if p:has(IsoFlagType.DoorWallN) then return pos:set(x+0.5,y) end
            if p:has(IsoFlagType.DoorWallW) then return pos:set(x,y+0.5) end
        else
            if p:has(IsoFlagType.attachedN) then return pos:set(x+0.5,y) end
            if p:has(IsoFlagType.attachedS) then return pos:set(x+0.5,y+1) end
            if p:has(IsoFlagType.attachedW) then return pos:set(x,y+0.5) end
            if p:has(IsoFlagType.attachedE) then return pos:set(x+1,y+0.5) end
        end
    end
    return pos:set(x+0.5,y+0.5)
end
m.getFacingPositionAlt=m.getFacingPosition
function m:getContainer() return self.container end
function m:getItemContainer() return self:getContainer() end
local function accept(obj,inv)
    return localObject[obj] and api.isScratchContainer(inv) and (not inv:getParent() or inv:getParent()==obj)
        and obj:getContainerIndex(inv)==-1
end
function m:setContainer(inv)
    if not accept(self,inv) then return end
    if self.container then self.container:setParent(nil) end
    self.container=inv
    inv:setParent(self)
end
function m:addSecondaryContainer(inv)
    if not accept(self,inv) then return end
    self.secondary[#self.secondary+1]=inv
    inv:setParent(self)
end
function m:removeAllContainers()
    if not localObject[self] then return end
    if self.container then self.container:setParent(nil) end
    for _,inv in ipairs(self.secondary) do inv:setParent(nil) end
    self.container,self.secondary=nil,{}
end
function m:getContainerCount() return (self.container and 1 or 0)+#self.secondary end
function m:setExplored(value)
    if not localObject[self] or type(value)~='boolean' then return end
    for i=0,self:getContainerCount()-1 do
        local v=self:getContainerByIndex(i)
        if not api.isScratchContainer(v) or v:getParent()~=self then return end
    end
    for i=0,self:getContainerCount()-1 do self:getContainerByIndex(i):setExplored(value) end
end
function m:getContainerByIndex(i)
    if self.container then
        if i==0 then return self.container end
        return self.secondary[i]
    end
    return self.secondary[i+1]
end
function m:getContainerIndex(inv)
    for i=0,self:getContainerCount()-1 do if self:getContainerByIndex(i)==inv then return i end end
    return -1
end
function m:getContainerByEitherType(a,b)
    for i=0,self:getContainerCount()-1 do
        local inv=self:getContainerByIndex(i)
        if inv and (inv:getType()==a or inv:getType()==b) then return inv end
    end
end
m.getContainerByType=m.getContainerByEitherType
local excluded={fruitbusha=true,fruitbushb=true,fruitbushc=true,fruitbushd=true,fruitbushe=true,corn=true}
local function capacity(p,key,fallback)
    if not p:has(key) then return fallback end
    local value=tonumber((p:get(key)))
    assert(value and value%1==0 and value>=0 and value<=2147483647,'invalid tile capacity')
    return value
end
function m:createContainersFromSpriteProperties()
    if not localObject[self] or self.container or not self.sprite then return end
    if api.isTrough and api.isTrough(self) and self:getMasterTrough()~=self then return end
    local p=self.sprite:getProperties()
    local name=p:get(IsoPropertyType.CONTAINER)
    if excluded[name] then return end
    local main,freezer
    if p:has(flag.container) and type(name)=='string' then
        main=ItemContainer.new(name,self:getSquare(),nil)
        local n=capacity(p,IsoPropertyType.CONTAINER_CAPACITY)
        if n then main:setCapacity(n) end
        if p:has(IsoPropertyType.CONTAINER_POSITION) then
            main:setContainerPosition(p:get(IsoPropertyType.CONTAINER_POSITION))
        end
    end
    if p:has('Freezer') then
        freezer=ItemContainer.new('freezer',self:getSquare(),nil)
        freezer:setCapacity(capacity(p,'FreezerCapacity',15))
        if p:has('FreezerPosition') then freezer:setFreezerPosition(p:get('FreezerPosition')) end
    end
    if main then self:setContainer(main) self:setOutlineOnMouseover(true) end
    if freezer then
        if main then self:addSecondaryContainer(freezer) else self:setContainer(freezer) end
    end
end
function m:isObjectNoContainerOrEmpty()
    for i=0,self:getContainerCount()-1 do
        local inv=self:getContainerByIndex(i)
        if inv and (not inv:isExplored() or inv:getItems() and not inv:getItems():isEmpty()) then return false end
    end
    local entries,config=ArrayList.new(),self:getSpriteConfig()
    if config then
        if not config:getAllMultiSquareObjects(entries) then return false end
    else entries:add(self) end
    for i=0,entries:size()-1 do
        local obj=entries:get(i)
        for j=0,obj:componentSize()-1 do
            local part=obj:getComponentForIndex(j)
            if part then
                local empty=part.isNoContainerOrEmpty or api.component_no_container_or_empty
                if not empty(part) then return false end
            end
        end
    end
    return true
end
function m:getContainers(param,predicate,result)
    local inv=self:getContainer()
    if inv and (not predicate or predicate(param,inv)) and not result:contains(inv) then result:add(inv) end
    return result
end
api.installObjectGoods(m)
"#;
