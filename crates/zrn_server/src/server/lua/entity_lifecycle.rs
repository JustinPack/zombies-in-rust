//! Entity membership is private to a single restricted VM. Registration
//! never inserts an item into a host inventory or a terrain page.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let events = lua.load(EVENTS).set_mode(ChunkMode::Text).call::<Table>(())?;
    let buckets = lua.load(BUCKETS).set_mode(ChunkMode::Text).call::<Table>(api.clone())?;
    let systems = lua.load(SYSTEMS).set_mode(ChunkMode::Text)
        .call::<mlua::Function>((api.clone(), buckets.clone()))?;
    let step = lua.create_function(|_, (update, stage, finish): (mlua::Function, mlua::String, mlua::Function)| {
        let result = update.call::<()>(stage);
        finish.call::<()>(())?;
        result
    })?;
    lua.load(LIFECYCLE).set_mode(ChunkMode::Text).call::<()>((api, events, buckets, step, systems))
}

// Registered objects in the private script cell can exchange stock
// component frames without acquiring a host connection or a peer ID.
pub(super) fn install_packets(lua: &Lua, api: &Table) -> mlua::Result<()> {
    lua.load(PACKETS).set_mode(ChunkMode::Text).call::<()>(api)
}

const PACKETS: &str = r#"
local api=...
local types=api.enumClass('zombie.entity.network.EntityPacketType')
local groups=api.enumClass('zombie.entity.network.PacketGroup')
local groupOf,ids,byId={},{},{}
local function register(token,id,group)
    assert(not byId[id] and not ids[token] and group,'duplicate entity packet type')
    groupOf[token],ids[token],byId[id]=group,id,token
    function token:getGroup() return groupOf[self] end
    function token:isEntityPacket() return groupOf[self]==groups.GameEntity end
    function token:isComponentPacket() return groupOf[self]~=groups.GameEntity end
    function token:saveToByteBuffer(target)
        local out=target.bb or target
        out:putShort(ids[self])
    end
end
for i,kind in ipairs(types.values()) do
    local name=kind:name()
    local group=name:find('^CraftLogic') and groups.CraftLogic or name:find('^MashingLogic')
        and groups.MashingLogic or name=='ResourcesSync' and groups.Resources or groups.GameEntity
    register(kind,999+i,group)
end
function types.FromByteBuffer(reader)
    local input=reader.bb or reader
    return byId[input:getShort()]
end

-- Buffer memory stays private. A returned frame owns a separate image.
local data={}
local mt={__index=data,__metatable=false}
function data:reset() self.bb:clear() self.kind=nil end
function data:getEntityPacketType() return self.kind end
local pool=api.entityPool(function()
    return setmetatable({bb=api.entityBuffer(1000000)},mt)
end,1,4)
local function alloc(kind)
    local v=pool:obtain()
    v.kind=kind
    kind:saveToByteBuffer(v.bb)
    return v
end
local function release(v)
    assert(v.kind,'duplicate packet release')
    pool:free(v)
end
local function active(obj)
    if not obj or not api.fluidObjectSet[obj] or obj:getGameEntityType()~=GameEntityType.IsoObject
        or not api.scratchSquare(obj:getSquare()) or not obj:isValidEngineEntity() then return end
    local id=obj:getEntityNetID()
    if type(id)=='number' and id>=0 and id<=9007199254740991 and id%1==0
        and GameEntityManager.GetEntity(id)==obj then return id end
end
api.activeEntityId=active
local function close(obj,actor)
    return api.isPreviewPlayer(actor) and not actor:isDead() and actor:getOnlineID()>=0
       and actor:getCell()==obj:getSquare():getCell()
       and actor:getOnlineID()<=32767 and actor:getZ()==obj:getZ()
       and math.abs(actor:getX()-obj:getX())<=10 and math.abs(actor:getY()-obj:getY())<=10
end
local function setData(d,obj,part)
    local id=active(obj)
    if not id or d:getEntityPacketType():isComponentPacket()~=(part~=nil) then return end
    if part and (part:getOwner()~=obj or not obj:containsComponent(part)
        or obj:getComponent(part:getComponentType())~=part) then return end
    return {id=id,data=d,entity=obj,component=part}
end
local function write(packet,out)
    local d,part=packet.data,packet.component
    out:putLong(packet.id)
    out:putShort(-1) -- No private negative item handle is an online inventory.
    out:putShort(part and part:getComponentType():GetID() or -1)
    d.bb:flip()
    out:put(d.bb)
end
-- Requests and replies are local to this interpreter. Each receiving
-- player retains a bounded queue of immutable images, never a reference
-- to the pooled writer. Recheck both identities before delivering one.
local inbox=setmetatable({},{__mode='k'})
local function pop(queue)
    local first=table.remove(queue,1)
    queue.size=queue.size-first.size
    return first
end
local function enqueue(actor,packet,image)
    if not close(packet.entity,actor) then return end
    local queue=inbox[actor]
    if not queue then queue={size=0} inbox[actor]=queue end
    local size=image:remaining()
    while #queue>0 and (#queue>=32 or queue.size+size>2097152) do pop(queue) end
    local part=packet.component
    queue[#queue+1]={id=packet.id,component=part and part:getComponentType(),
        owner=setmetatable({packet.entity,part},{__mode='v'}),online=actor:getOnlineID(),
        kind=packet.data:getEntityPacketType(),size=size,bytes=image:asReadOnlyBuffer()}
    queue.size=queue.size+size
end
function api.takeEntityPacket(actor)
    local queue=inbox[actor]
    while queue and #queue>0 do
        local row=pop(queue)
        local obj,part=row.owner[1],row.owner[2]
        if active(obj)==row.id and close(obj,actor) and actor:getOnlineID()==row.online
            and (not row.component or part and obj:getComponent(row.component)==part) then
            return row.bytes,row.kind,obj,part
        end
    end
end
local function sendPacketData(packet,fill,request,actor,ignore)
    if not packet then return end
    local obj,d=packet.entity,packet.data
    if actor and not close(obj,actor) then return end
    fill(d.bb)
    local out=api.entityBuffer(d.bb:position()+12)
    write(packet,out)
    out:flip()
    if not request then
        if actor then enqueue(actor,packet,out)
        else
            api.eachPreviewPlayer(obj:getSquare():getCell(),function(player)
                if player~=ignore then enqueue(player,packet,out) end
            end)
        end
    end
    return out:asReadOnlyBuffer()
end
local function frame(obj,part,kind,fill,request,actor,ignore)
    local d=alloc(kind)
    local ok,value=api.protectedCall(sendPacketData,setData(d,obj,part),fill,request,actor,ignore)
    release(d)
    if not ok then error(value) end
    return value
end
function GameEntityManager.takeLocalPacket(actor) return api.takeEntityPacket(actor) end
local function selected(part)
    local pending=part:getCraftTestData()
    local recipe=pending and pending:getRecipe()
    return recipe and recipe:getName() or ''
end
local function user(out,obj,full)
    local actor=obj:getUsingPlayer()
    out:putBoolean(actor~=nil)
    if actor then
        assert(api.isPreviewPlayer(actor),'unregistered station user')
        if not full then GameWindow.WriteString(out,actor:getUsername()) end
        out:putShort(actor:getOnlineID())
    end
end
function api.entitySnapshot(obj,recipient,ignore)
    return frame(obj,nil,types.SyncGameEntity,function(out)
        user(out,obj,true)
        local count=obj:componentSize()
        assert(count<=127,'too many components')
        out:put(count)
        for i=0,count-1 do
            local part=obj:getComponentForIndex(i)
            out:putShort(part:getComponentType():GetID())
            part:saveSyncData(out)
        end
    end,false,recipient,ignore)
end
function api.entityUserSnapshot(obj)
    return frame(obj,nil,types.UpdateUsingPlayer,function(out) user(out,obj,false) end)
end
function api.craftSnapshot(part)
    return frame(part:getOwner(),part,types.CraftLogicSync,function(out)
        part:save(out)
        GameWindow.WriteString(out,selected(part))
    end)
end

-- Only local player objects can issue a request. Decode the player slot
-- against that same actor and validate the complete message before any
-- recipe selection, reservation or start/stop flag is changed.
local function command(part,begin)
    local kind=part:getComponentType()
    if kind==ComponentType.MashingLogic then
        return begin and types.MashingLogicStartRequest or types.MashingLogicStopRequest
    end
    if kind==ComponentType.CraftLogic or kind==ComponentType.DryingCraftLogic
        or kind==ComponentType.FurnaceLogic or kind==ComponentType.DryingLogic then
        return begin and types.CraftLogicStartRequest or types.CraftLogicStopRequest
    end
end
local function includesRecipe(part)
    local k=part:getComponentType()
    return k==ComponentType.CraftLogic or k==ComponentType.DryingCraftLogic
end
local function receiveEntityPacket(owner,kind,input,actor)
    if kind==types.SyncGameEntity then
        -- Only a client consumes full entity images. Do not consume
        -- the sender's fields or replace local components here.
        DebugLog.log('Entity synchronization images are client-only')
        return false
    end
    if kind==types.RequestSyncGameEntity and not input:hasRemaining() then
        return api.entitySnapshot(owner,actor)
    end
    if kind==types.UpdateUsingPlayer then
        local present=input:getBoolean()
        if present and (GameWindow.ReadString(input)~=actor:getUsername() or input:getShort()~=actor:getOnlineID()) then
            return false
        end
        if input:hasRemaining() or owner:getUsingPlayer() and not owner:isUsingPlayer(actor) then return false end
        owner.usingPlayer=present and actor or nil
        return api.entityUserSnapshot(owner)
    end
    return false
end
local function receiveComponentPacket(owner,kind,input,actor,key)
    if key<0 or not kind:isComponentPacket() or not owner:isUsingPlayer(actor) then return false end
    local part=owner:getComponentFromID(key)
    if not part or not part:isValid() or part:getOwner()~=owner then return false end
    -- Attributes have no incoming component packet type. Only
    -- the owning entity's state can supply an attribute image.
    if part:getComponentType()==ComponentType.Attributes then return false end
    local begin=kind==command(part,true)
    if not begin and kind~=command(part,false) then return false end
    local connection={}
    function connection:getPlayerAt(i) if i==actor:getIndex() then return actor end end
    local requester=ConnectionPlayer.new()
    requester:readRequestingPlayer(input,connection)
    if requester:getPlayer()~=actor then return false end
    local choice
    if begin and includesRecipe(part) then
        local name=GameWindow.ReadString(input)
        if name~='' then
            local recipes=part:getRecipes()
            for i=0,recipes:size()-1 do
                local recipe=recipes:get(i)
                if recipe:getName()==name then choice=recipe break end
            end
            if not choice then return false end
        end
    end
    if input:hasRemaining() then return false end
    if begin then
        if choice then part:setRecipe(choice) end
        part:start(actor)
    else part:stop(actor) end
    return true
end
local function parse(source,actor,owner)
    local input=api.bufferCursor(source)
    local id,online,key=input:getLong(),input:getShort(),input:getShort()
    local kind=types.FromByteBuffer(input)
    if online~=-1 or not kind or id~=active(owner) or not close(owner,actor) then return false end
    if key==-1 and kind:isEntityPacket() then return receiveEntityPacket(owner,kind,input,actor) end
    return receiveComponentPacket(owner,kind,input,actor,key)
end
function api.entityRequest(owner,actor,claim)
    if not active(owner) or not close(owner,actor) then return end
    local kind=claim==nil and types.RequestSyncGameEntity or types.UpdateUsingPlayer
    local bytes=frame(owner,nil,kind,function(out)
        if claim==nil then return end
        out:putBoolean(claim)
        if claim then
            GameWindow.WriteString(out,actor:getUsername())
            out:putShort(actor:getOnlineID())
        end
    end,true,actor)
    if bytes then return parse(bytes,actor,owner) end
end
function api.craftRequest(part,actor,begin)
    local owner=part:getOwner()
    if not active(owner) or not close(owner,actor) or not owner:isUsingPlayer(actor) then return false end
    local index=actor:getIndex()
    if index<0 or index>3 then return false end
    local bytes=frame(owner,part,command(part,begin),function(out)
        out:putBoolean(true)
        out:putShort(index)
        if begin and includesRecipe(part) then GameWindow.WriteString(out,selected(part)) end
    end,true,actor)
    return bytes and parse(bytes,actor,owner) or false
end
"#;

const EVENTS: &str = r#"
local function pool(accessor)
    local available,live={},setmetatable({},{__mode='k'})
    local event={}
    local mt={__index=event,__metatable=false}
    local function alloc(kind,source)
        local obj=table.remove(available) or setmetatable({},mt)
        live[obj]=true
        obj.kind,obj.source=kind,source
        return obj
    end
    function event:getEventType() return self.kind end
    event[accessor]=function(self) return self.source end
    function event:release()
        assert(live[self],'released event')
        live[self],self.source=nil,nil
        if #available<64 then available[#available+1]=self end
    end
    return {Alloc=alloc},live
end
local current,parts
EntityEvent,current=pool('getEntity')
ComponentEvent,parts=pool('getSender')
local function each(owner,action,param,skip)
    local i=0
    while i<owner:componentSize() do
        local part=owner:getComponentForIndex(i)
        local fn=part and part[action]
        if part~=skip and fn then
            if param==nil then fn(part) else fn(part,param) end
        end
        i=i+1
    end
end
local dispatch={}
function dispatch.connect(owner) each(owner,'onConnectComponents') end
function dispatch.first(owner) each(owner,'onFirstCreation') end
function dispatch.component(owner,sender,kind)
    local event=parts[kind] and kind or ComponentEvent.Alloc(kind,sender)
    each(owner,'onComponentEvent',event,sender)
    event:release()
end
function dispatch.entity(owner,kind)
    local event=current[kind] and kind or EntityEvent.Alloc(kind,owner)
    each(owner,'onEntityEvent',event)
    event:release()
end
return dispatch
"#;

const BUCKETS: &str = r#"
local api=...
local Family,build,cache={}, {}, {}
local empty,count=BitSet.new(),0
function build:reset()
    self.required,self.any,self.excluded=empty,empty,empty
    return self
end
local function clause(field)
    return function(self,...)
        self[field]=ComponentType.getBitsFor(...)
        return self
    end
end
build.all,build.one,build.exclude=clause('required'),clause('any'),clause('excluded')
function Family.all(...) return build:reset():all(...) end
function Family.one(...) return build:reset():one(...) end
function Family.exclude(...) return build:reset():exclude(...) end
local match={}
function match:getIndex() return self.index end
match.hashCode=match.getIndex
function match:equals(other) return self==other end
function match:matches(obj)
    local bits=obj:getComponentBits()
    return bits~=nil and bits:containsAll(self.required)
        and (self.any:length()==0 or bits:intersects(self.any)) and not bits:intersects(self.excluded)
end
local mt={__index=match,__metatable=false}
local function signature(key,set)
    if set:length()==0 then return '' end
    local parts={}
    for i=0,set:length()-1 do parts[i+1]=set:get(i) and '1' or '0' end
    return '{'..key..':'..table.concat(parts)..'}'
end
function build:get()
    local key=signature('all',self.required)..signature('one',self.any)..signature('exclude',self.excluded)
    if not cache[key] then
        cache[key]=setmetatable({index=count,required=self.required,any=self.any,excluded=self.excluded},mt)
        count=count+1
    end
    return cache[key]
end
local manager={updating=false,groups={},families=ObjectMap.new(),byName={},all={}}
local function remove(entries,obj)
    for i=1,#entries do
        if entries[i]==obj then
            entries[i]=entries[#entries]
            entries[#entries]=nil
            return true
        end
    end
    return false
end
local function bucket(predicate)
    local entries,callbacks={},SnapshotArray.new()
    local listeners=ObjectSet.new(4)
    local view=api.immutableEntities(entries)
    local group={index=#manager.groups}
    manager.groups[group.index+1]=group
    function group:getIndex() return self.index end
    function group:getEntities() return view end
    function group:addListener(priority,listener)
        if not listeners:add(listener) then return end
        local insertion=callbacks.size
        for i=0,callbacks.size-1 do
            local row=callbacks:get(i)
            if row[1]>priority and i<insertion then insertion=i end
        end
        callbacks:insert(insertion,{priority,listener})
    end
    function group:removeListener(listener)
        local registered=listeners:get(listener)
        if not registered then return end
        listeners:remove(registered)
        for i=0,callbacks.size-1 do
            if callbacks:get(i)[2]==registered then callbacks:removeIndex(i); return end
        end
    end
    function group:updateMembership(obj)
        local flags=obj:getBucketBits()
        local before=flags:get(self.index)
        local after=not obj:isRemovingFromEngine() and predicate(obj)
        if before==after then return end
        if after then
            entries[#entries+1]=obj
            flags:set(self.index)
        else
            remove(entries,obj)
            flags:clear(self.index)
        end
        local subscribers=callbacks:begin()
        for i=1,callbacks.size do
            local handler=subscribers[i][2]
            if after then handler:onBucketEntityAdded(self,obj)
            else handler:onBucketEntityRemoved(self,obj) end
        end
        callbacks['end'](callbacks)
    end
    for _,obj in ipairs(manager.all) do group:updateMembership(obj) end
    return group
end
function manager:getBucket(family)
    local g=self.families:get(family)
    if not g then
        g=bucket(function(obj) return family:matches(obj) end)
        self.families:put(family,g)
    end
    return g
end
function manager:update(obj)
    assert(not self.updating,'recursive bucket change')
    self.updating,self.current=true,obj
    for _,group in ipairs(self.groups) do group:updateMembership(obj) end
    self.current,self.updating=nil,false
end
function manager:insert(obj)
    self.all[#self.all+1]=obj
    self:update(obj)
end
function manager:erase(obj)
    if remove(self.all,obj) then self:update(obj) end
end
manager.render=bucket(function(obj) return obj:hasRenderers() end)
manager.objects=bucket(function(obj) return obj:getGameEntityType()==GameEntityType.IsoObject end)
manager.inventory=bucket(function(obj) return obj:getGameEntityType()==GameEntityType.InventoryItem end)
function manager:vehicleParts()
    if not self.vehicle then
        self.vehicle=bucket(function(obj) return obj:getGameEntityType()==GameEntityType.VehiclePart end)
    end
    return self.vehicle
end
function manager:custom(id,validator)
    assert(not self.byName[id],'duplicate custom entity bucket')
    local result=bucket(function(obj) return validator:acceptsEntity(obj) end)
    self.byName[id]=result
    return result
end
local nonMetaCraft=Family.all(ComponentType.CraftLogic):get()
function manager:initializeCustomBuckets(engine)
    local function register(name,accepts)
        engine:registerCustomBucket(name,{acceptsEntity=function(_,obj) return accepts(obj) end})
    end
    register('NonMetaRenderers',function(obj)
        return obj:hasRenderers() and not api.isMetaEntity(obj)
    end)
    register('NonMetaEntities',function(obj) return not api.isMetaEntity(obj) end)
    register('NonMetaCraftLogic',function(obj)
        return nonMetaCraft:matches(obj) and not api.isMetaEntity(obj)
    end)
    register('MetaEntities',function(obj) return api.isMetaEntity(obj) end)
end
manager.fluidFamily=Family.all(ComponentType.FluidContainer):get()
manager.vessels=manager:getBucket(manager.fluidFamily)
manager.stationFamily=Family.all(ComponentType.Resources)
    :one(ComponentType.CraftLogic,ComponentType.DryingCraftLogic):get()
manager.slotFamily=Family.all(ComponentType.FurnaceLogic,ComponentType.Resources):get()
manager.dryingFamily=Family.all(ComponentType.DryingLogic,ComponentType.Resources):get()
manager.resourceFamily=Family.all(ComponentType.Resources):get()
manager.mashFamily=Family.all(ComponentType.MashingLogic,ComponentType.Resources):get()
return manager
"#;

// Both work lists and component assignments change during callbacks.
// Apply membership flags at the start of a pass and flush entity mutations
// between systems. A stock engine disallows replacing systems mid-pass.
const SYSTEMS: &str = r#"
local api,buckets=...
return function(isProcessing,flush,unregister)
    local engine,system={},{}
    local registered,byType,pending={},ObjectMap.new(),{}
    local data=setmetatable({},{__mode='k'})
    local groups={update={},updateSimulation={},renderLast={}}
    local all=api.immutableEntities(registered)
    local entities=api.immutableEntities(buckets.all)
    local updaters=api.immutableEntities(groups.update)
    local simulation=api.immutableEntities(groups.updateSimulation)
    local renderers=api.immutableEntities(groups.renderLast)
    function engine:getSystems() return all end
    function engine:getSystem(kind) return byType:get(kind) end
    function engine:getEntities() return entities end
    function engine:getUpdaterSystems() return updaters end
    function engine:getSimulationUpdaterSystems() return simulation end
    function engine:getRendererSystems() return renderers end
    function engine:getRendererBucket() return buckets.render end
    function engine:getIsoObjectBucket() return buckets.objects end
    function engine:getInventoryItemBucket() return buckets.inventory end
    function engine:getVehiclePartBucket() return buckets:vehicleParts() end
    function engine:getBucket(family) return buckets:getBucket(family) end
    function engine:getCustomBucket(id) return buckets.byName[id] end
    function engine:registerCustomBucket(id,validator) return buckets:custom(id,validator) end
    engine.isProcessing=isProcessing

    local function new(kind,obj,updater,simulator,priority,renderer,last)
        data[obj]={kind=kind,enabled=true,update=updater==true,updateSimulation=simulator==true,
            renderLast=renderer==true,priority=priority or 2147483647,last=last or 2147483647}
        return setmetatable(obj,{__index=system,__metatable=false})
    end
    function system:getEngine() return data[self].engine end
    function system:getUpdatePriority() return data[self].priority end
    system.getUpdateSimulationPriority=system.getUpdatePriority
    function system:getRenderLastPriority() return data[self].last end
    local function flag(name,key)
        system['is'..name]=function(self) return data[self][key] end
        system['set'..name]=function(self,value)
            local d=data[self]
            value=value==true
            if d[key]==value then return end
            d[key]=value
            if d.engine and not d.pending then
                d.pending=true
                pending[#pending+1]=self
            end
        end
    end
    flag('Enabled','enabled')
    flag('Updater','update')
    flag('SimulationUpdater','updateSimulation')
    flag('Renderer','renderLast')
    local function locate(list,value)
        for i=1,#list do if list[i]==value then return i end end
    end
    local function membership(obj)
        local d=data[obj]
        for event,list in pairs(groups) do
            local index=locate(list,obj)
            if d.engine and d.enabled and d[event] then
                if not index then
                    local field=event=='renderLast' and 'last' or 'priority'
                    local slot=#list+1
                    while slot>1 and data[list[slot-1]][field]>d[field] do slot=slot-1 end
                    table.insert(list,slot,obj)
                end
            elseif index then table.remove(list,index) end
        end
    end
    function engine:removeSystem(obj)
        assert(not isProcessing(),'cannot remove a system while updating')
        local index=locate(registered,obj)
        if not index then return end
        registered[index]=registered[#registered]
        registered[#registered]=nil
        local d=data[obj]
        byType:remove(d.kind)
        d.engine=nil
        membership(obj)
        if obj.removedFromEngine then obj:removedFromEngine(self) end
    end
    function engine:removeAllSystems()
        while #registered>0 do self:removeSystem(registered[1]) end
    end
    function engine:addSystem(obj)
        assert(not isProcessing(),'cannot add a system while updating')
        local d=data[obj]
        local old=self:getSystem(d.kind)
        if old==obj then membership(obj); return obj end
        if old then self:removeSystem(old) end
        byType:put(d.kind,obj)
        registered[#registered+1]=obj
        d.engine=self
        membership(obj)
        if obj.addedToEngine then obj:addedToEngine(self) end
        return obj
    end
    function engine:hasPendingOperations() return #pending>0 end
    function engine:processPendingOperations()
        for i,obj in ipairs(pending) do
            data[obj].pending=nil
            membership(obj)
        end
        pending={}
    end
    local function run(event)
        if event~='renderLast' and engine:hasPendingOperations() then engine:processPendingOperations() end
        local view=event=='update' and engine:getUpdaterSystems() or
            event=='updateSimulation' and engine:getSimulationUpdaterSystems() or engine:getRendererSystems()
        for i=0,view:size()-1 do
            local obj=view:get(i)
            obj[event](obj)
            flush()
        end
    end
    local using=new('UsingPlayerUpdateSystem',{},true,false,0)
    function using:addedToEngine(e) self.objects=e:getIsoObjectBucket() end
    function using:update()
        local list=self.objects:getEntities()
        for i=0,list:size()-1 do
            local obj=list:get(i)
            local player=obj:isValidEngineEntity() and obj:getUsingPlayer()
            if player and (math.abs(player:getX()-obj:getX())>10 or math.abs(player:getY()-obj:getY())>10
                or player:getZ()~=obj:getZ() or player:isDead()) then obj:setUsingPlayer(nil) end
        end
    end
    local inventory=new('InventoryItemSystem',{},true,false,1)
    function inventory:addedToEngine(e) self.items=e:getInventoryItemBucket() end
    function inventory:update()
        local list=self.items:getEntities()
        for i=0,list:size()-1 do
            local item=list:get(i)
            local parent=item:getEquipParent()
            if not parent or parent:isDead() then unregister(item) end
        end
    end
    local fluids=new('FluidContainerUpdateSystem',{},false,true,2)
    function fluids:addedToEngine(e) self.vessels=e:getBucket(buckets.fluidFamily) end
    function fluids:updateSimulation() api.fluidSystem:updateSimulation(self.vessels:getEntities()) end
    local function processor(kind,family,priority,work,perFrame)
        local obj=new(kind,{},perFrame,not perFrame,priority)
        function obj:addedToEngine(host)
            assert(host==data[self].engine,'foreign recipe engine')
            data[self].members=host:getBucket(family)
        end
        function obj:removedFromEngine() data[self].members=nil end
        obj[perFrame and 'update' or 'updateSimulation']=function(self)
            local bucket=data[self].members
            if bucket then work(bucket:getEntities()) end
        end
        return obj
    end
    local logistics=processor('LogisticsSystem',buckets.resourceFamily,3,api.advanceLogistics)
    local craft=processor('CraftLogicSystem',buckets.stationFamily,4,api.advanceCraftStations)
    local furnace=processor('FurnaceLogicSystem',buckets.slotFamily,5,api.advanceCraftSlots)
    -- The stock engine installs the furnace processor. DryingLogicSystem
    -- has its own membership, ordering and independently registered tick.
    DryingLogicSystem={}
    function DryingLogicSystem.new(priority)
        assert(type(priority)=='number' and priority%1==0 and priority>=-2147483648 and priority<=2147483647,
            'invalid drying priority')
        local obj=processor('DryingLogicSystem',buckets.dryingFamily,priority,api.advanceDryingSlots)
        function obj:getDryingFactor(logic) return api.dryingFactor(logic) end
        return obj
    end
    data[furnace].monitor=CraftRecipeMonitor.Create()
    data[furnace].monitor:setPrintToConsole(true)
    -- Mashing samples absolute world hours on the regular engine pass.
    local mashing=processor('MashingLogicSystem',buckets.mashFamily,6,api.advanceCraftMashing,true)
    local resources=processor('ResourceUpdateSystem',buckets.resourceFamily,8,api.advanceCraftResources)
    local unloaded=new('MetaEntitySystem',{},false,false)
    buckets:initializeCustomBuckets(engine)
    function unloaded:addedToEngine(host)
        self.members=host:getCustomBucket('MetaEntities')
    end
    engine:addSystem(unloaded)
    engine:addSystem(craft)
    engine:addSystem(using)
    engine:addSystem(inventory)
    engine:addSystem(logistics)
    engine:addSystem(resources)
    engine:addSystem(mashing)
    engine:addSystem(furnace)
    engine:addSystem(fluids)
    return engine,run
end
"#;

const LIFECYCLE: &str = r#"
local api,events,buckets,step,makeEngine=...
local items=api.itemMethods
local records=setmetatable({},{__mode='k'})
local byId,ops=LongMap.new(),{}
local processing=false

local meta,tag={},{}
local metadata=setmetatable({},{__mode='k'})
local tags=setmetatable({},{__mode='k'})
local metaMT,tagMT={__index=meta,__metatable=false},{__index=tag,__metatable=false}
local minimumId='-9223372036854775808'
function api.isMetaEntity(obj) return metadata[obj]~=nil end
-- Only dispatch through receivers created by the corresponding
-- constructor. A matching script method alone grants no identity.
local function entityClass()
    return {DEFAULT_ENTITY_DISPLAY_NAME='EC_Entity_DisplayName_Default'},BitSet.new()
end
local entity,dummyBits=entityClass()
GameEntity=entity
local function virtual(name)
    return function(obj)
        assert(metadata[obj] or api.knownItemViews[obj]
            or (api.fluidObjectSet and api.fluidObjectSet[obj])
            or (api.isEntityPart and api.isEntityPart(obj)), 'expected GameEntity')
        return obj[name](obj)
    end
end
for _,name in ipairs({'getGameEntityType','getEntityNetID','getSquare',
        'getX','getY','getZ','isEntityValid'}) do entity[name]=virtual(name) end
function api.validSystemEntity(obj)
    return entity.isEntityValid(obj) and obj:isValidEngineEntity()
end
function api.emptyBucketBits()
    dummyBits:clear()
    return dummyBits
end
function api.isUnloadedVessel(value)
    for obj in pairs(metadata) do if obj.fluid==value then return true end end
    return false
end
function tag:setStoredID(id)
    assert(not self.entity and tags[self]~=nil,'attached meta reference')
    tags[self]=id
end
function tag:getStoredID() return tags[self] end
function tag:reset() tags[self]=minimumId end
function tag:save(out) out:putLong(self:getStoredID()) end
function tag:load(input,version) self:setStoredID(input:getLong()) end
tag.saveSyncData=tag.save
function tag:loadSyncData(input) self:load(input,251) end
local function makeTag()
    local value=setmetatable({},tagMT)
    value:reset()
    return value
end
local function allocMeta(obj)
    local value=setmetatable({},metaMT)
    metadata[value]=obj and {id=entity.getEntityNetID(obj),kind=entity.getGameEntityType(obj),
        cell=entity.getSquare(obj):getCell(),
        x=entity.getX(obj),y=entity.getY(obj),z=entity.getZ(obj),outside=entity.getSquare(obj):isOutside()}
        or {id=minimumId,x=0,y=0,z=0,outside=false}
    return value
end
function meta:getGameEntityType() return GameEntityType.MetaEntity end
function meta:getOriginalGameEntityType() return metadata[self].kind end
function meta:isEntityValid() return metadata[self]~=nil end
function meta:isMeta() return true end
function meta:getSquare() return nil end
function meta:isOutside() return metadata[self].outside end
function meta:getEntityNetID() return metadata[self].id end
function meta:getX() return metadata[self].x end
function meta:getY() return metadata[self].y end
function meta:getZ() return metadata[self].z end
function meta:getFluidContainer() return self.fluid end
function meta:getUsingPlayer() return nil end
function meta:isUsingPlayer() return false end
function meta:saveMetaEntity(out)
    local row=assert(metadata[self],'released meta entity')
    out:putLong(row.id)
    out:put(row.kind:getByteId())
    out:putFloat(row.x)
    out:putFloat(row.y)
    out:putFloat(row.z)
    out:put(row.outside and 1 or 0)
    self:saveEntity(out)
end
function meta:loadMetaEntity(source,version)
    assert(not self:isAddedOrScheduledForEngine() and not self:hasComponents(),'meta entity already in use')
    local input=api.bufferCursor(source)
    local id=input:getLong()
    local kind=GameEntityType.FromID(input:get())
    local x,y,z=input:getFloat(),input:getFloat(),input:getFloat()
    local outside=version>=233 and input:get() or 0
    assert(kind==GameEntityType.IsoObject and type(id)=='number' and id~=-1 and id%1==0
        and x%1==0 and y%1==0 and z%1==0 and x>=0 and x<=65535 and y>=0 and y<=65535
        and z>=-32 and z<32 and (outside==0 or outside==1),'invalid meta object fields')
    local index=(id-x-y*65536-z*4294967296)/1099511627776
    assert(index%1==0 and index>=0 and index<=127,'invalid meta object identity')
    local apply=api.stageMetaComponents(self,input,version)
    metadata[self]={id=id,kind=kind,x=x,y=y,z=z,outside=outside==1}
    apply()
    assert(self:hasComponents() and not self:hasComponent(ComponentType.MetaTag),'invalid meta contents')
    source:position(input:position())
end
function meta:reset()
    assert(not self:hasComponents() and not self:isAddedOrScheduledForEngine(),'meta entity still owned')
    metadata[self]={id=minimumId,x=0,y=0,z=0,outside=false}
end
local function releaseMeta(obj)
    obj:reset()
    -- Lua references to an unloaded entity must never acquire a new owner's data.
    metadata[obj],records[obj]=nil,nil
end
local restoreMeta,offloadMeta
GameEntityManager={}
function GameEntityManager.isEngineProcessing() return processing end
function GameEntityManager.GetEntity(id)
    local value=byId:get(id)
    if value and value:getEntityNetID()~=id then return byId:get(id) end
    return value
end
local function state(entity)
    local r=records[entity]
    if not r then r={}; records[entity]=r end
    return r
end
local function detached(obj)
    return api.isMetaEntity(obj) or (api.fluidObjectSet and api.fluidObjectSet[obj])
        or (api.editablePreview and api.editablePreview(obj))
end
local function rekey(obj,id)
    local r=records[obj]
    if not r or not r.registered or r.id==id then return end
    if r.id and byId:get(r.id)==obj then byId:remove(r.id) end
    if id~=-1 and not byId:containsKey(id) then byId:put(id,obj) end
    r.id=id
end
api.entityIdChanged=rekey
local engine,run
local function newComponentHandler(delayed,updating,changed)
    local pending=Array.new()
    local operation={}
    local mt={__index=operation,__metatable=false}
    function operation:make(owner) self.entity=owner end
    function operation:reset() self.entity=nil end
    local pool=api.entityPool(function() return setmetatable({},mt) end)
    pool:fill(4)
    local handler={}
    local function queue(_,obj)
        assert(not updating(),'component change while buckets are updating')
        local r=records[obj]
        if not r or not r.inEngine or r.pendingRemove or r.dirty then return end
        if not delayed() then changed(obj) return end
        r.dirty=true
        local op=pool:obtain()
        op:make(obj)
        pending:add(op)
    end
    handler.add,handler.remove=queue,queue
    function handler:hasOperationsToProcess() return pending.size>0 end
    function handler:processOperations()
        local i=0
        while i<pending.size do
            local obj=pending:get(i).entity
            local r=records[obj]
            if r and r.dirty then
                if r.inEngine and not r.pendingRemove then changed(obj) end
                r.dirty=nil
            end
            i=i+1
        end
        pool:freeAll(pending)
        pending:clear()
    end
    function handler:reset()
        assert(pending.size==0,'pending component operations')
        pool:clear()
    end
    return handler
end
local function updating() return buckets.updating end
function api.canChangeComponents() return not updating() end
local changes=newComponentHandler(GameEntityManager.isEngineProcessing,updating,function(obj) buckets:update(obj) end)
local entities={}
function entities:getBucketManager() return buckets end
local members=api.immutableEntities(buckets.all)
function entities:getEntities() return members end
function entities:hasPendingOperations() return #ops>0 end
local function perform(obj,op)
    local r=state(obj)
    if op=='add' then
        r.pendingAdd=nil
        if not r.registered or r.inEngine then return end
        if obj.setComponentOperationHandler then obj:setComponentOperationHandler(changes) end
        r.inEngine=true
        entities:getBucketManager():insert(obj)
        engine:onEntityAdded(obj)
    elseif op=='remove' then
        r.pendingRemove=nil
        if not r.inEngine then return end
        r.removing=true
        entities:getBucketManager():erase(obj)
        if obj.setComponentOperationHandler then obj:setComponentOperationHandler(nil) end
        r.removing,r.inEngine,r.dirty=nil,nil,nil
        engine:onEntityRemoved(obj)
    end
end
local function enqueue(obj,op)
    if processing or buckets.updating then
        ops[#ops+1]={obj,op}
    else
        perform(obj,op)
    end
end
local function flush()
    while changes:hasOperationsToProcess() or entities:hasPendingOperations() do
        changes:processOperations()
        local i=1
        while i<=#ops do
            local row=ops[i]
            if row then perform(row[1],row[2]) end
            i=i+1
        end
        ops={}
    end
end
local function register(obj)
    if not detached(obj) or not obj:hasComponents() then return end
    if obj:componentSize()==1 and obj:hasComponent(ComponentType.Script) then return end
    local r=state(obj)
    local id=entity.getEntityNetID(obj)
    if r.registered or r.pendingRemove or id==-1 then return end
    local restored=entity.getGameEntityType(obj)==GameEntityType.IsoObject and obj:hasComponent(ComponentType.MetaTag)
    if restored and not restoreMeta(obj,id) then return end
    if byId:containsKey(id) then return end
    r.id,r.registered,r.pendingAdd=id,true,true
    byId:put(id,obj)
    enqueue(obj,'add')
    if restored then api.connectComponents(obj,false) end
end
local function unregister(obj)
    local r=records[obj]
    if not r or not r.registered then return end
    r.registered=nil
    if byId:get(r.id)==obj then byId:remove(r.id) end
    if r.pendingAdd then
        for i,op in ipairs(ops) do if op and op[1]==obj then ops[i]=false end end
        r.pendingAdd=nil
    elseif not r.pendingRemove then
        r.pendingRemove=true
        enqueue(obj,'remove')
    end
end
-- A meta record belongs to the cell it was moved out of. A record
-- loaded from an image has no cell until its matching tag is rebound.
function api.detachDryingStation(obj)
    local r=records[obj]
    if not r or not r.registered or r.pendingRemove or r.removing then return true end
    local row=metadata[obj]
    if row then
        local cell=row.cell
        if not cell then return false end
        local sq=cell:getGridSquare(math.floor(row.x),math.floor(row.y),math.floor(row.z))
        if not api.scratchSquare(sq) or sq:getCell()~=cell then return false end
        -- A loaded counterpart must claim its parts through restoreMeta
        -- outside the engine pass. Keep the original registration intact.
        local objects=sq:getObjects()
        for i=0,objects:size()-1 do
            local candidate=objects:get(i)
            if api.fluidObjectSet[candidate] then
                local marker=candidate:getComponent(ComponentType.MetaTag)
                if marker and marker:getStoredID()==row.id then return true end
            end
        end
    else
        if not api.fluidObjectSet[obj] or entity.getGameEntityType(obj)~=GameEntityType.IsoObject then
            return false
        end
        local sq=entity.getSquare(obj)
        if api.scratchSquare(sq) and sq:getObjects():contains(obj) then
            local cell=sq:getCell()
            if cell:getGridSquare(math.floor(entity.getX(obj)),math.floor(entity.getY(obj)),
                math.floor(entity.getZ(obj)))==sq then return false end
        end
    end
    -- Never strand a queued recipe, a resource claim, or an operation
    -- scheduled by an earlier system during this same engine pass.
    if updating() or r.pendingAdd or r.dirty or byId:get(r.id)~=obj then return true end
    local logic,store=obj:getDryingCraftLogic(),obj:getResources()
    if not logic or not store or logic:isRunning() or logic:isStartRequested() or logic:isStopRequested()
        or api.hasCraftReservations(logic) or api.hasCraftReservations(store) then return true end
    r.present,r.explicitlyRemoved=nil,true
    unregister(obj)
    return true
end
function api.componentChange(obj,removed)
    local r=records[obj]
    if not r then return end
    if not r.registered then
        if r.present then register(obj) end
    elseif r.inEngine and not r.removing then
        if removed then changes:remove(obj) else changes:add(obj) end
    end
end
function api.releasePreviewEntity(obj)
    if records[obj] then
        records[obj].present=nil
        unregister(obj)
    end
end
function api.mayResetPreview(obj)
    if processing or buckets.updating or not api.editablePreview(obj) then return false end
    local r=records[obj]
    if r and (r.removing or r.pendingRemove) then return false end
    return api.canReleaseItemParts(obj)
end
function api.resetPreview(obj)
    assert(api.mayResetPreview(obj),'inventory reserved')
    api.releasePreviewEntity(obj)
    records[obj]=nil
    obj.usingPlayer=nil
    api.releaseItemParts(obj)
end
local common={}
function common:isAddedOrScheduledForEngine()
    local r=records[self]
    return r~=nil and (r.inEngine==true or r.pendingAdd==true)
end
function common:isRemovingFromEngine() local r=records[self]; return r~=nil and r.removing==true end
function common:isScheduledForEngineRemoval() local r=records[self]; return r~=nil and r.pendingRemove==true end
function common:isScheduledForBucketUpdate() local r=records[self]; return r~=nil and r.dirty==true end
function common:isValidEngineEntity()
    local r=records[self]
    return r~=nil and r.inEngine==true and not r.pendingRemove and not r.removing
end
function common:isOutside()
    local sq=self:getSquare()
    return sq~=nil and sq.isOutside~=nil and sq:isOutside()==true
end
function common:getDurabilityComponent() return self:getComponent(ComponentType.Durability) end
function GameEntity.getDefaultEntityDisplayName() return entity.DEFAULT_ENTITY_DISPLAY_NAME end
-- Ordinary entities have no fluid side effect. Troughs override
-- this notification after the container has changed.
function common:onFluidContainerUpdate() end
function common:getEntityDisplayName()
    local config=self:getComponent(ComponentType.UiConfig)
    if config then return config:getEntityDisplayName() end
    local key=GameEntity.getDefaultEntityDisplayName()
    return getText and getText(key) or key
end
function api.dispatchComponent(part,kind)
    local owner=part:getOwner()
    if owner and detached(owner) then events.component(owner,part,kind) end
end
function api.connectComponents(obj,first)
    if not detached(obj) or not obj:hasComponents() then return end
    events.connect(obj)
    if first then events.first(obj) end
end
function items:connectComponents() api.connectComponents(self,false) end
function items:sendComponentEvent(sender,kind)
    if detached(self) and (not sender or self:containsComponent(sender)) then
        events.component(self,sender,kind)
    end
end
function api.firstCreation(obj,first)
    if not api.editablePreview(obj) then return end
    api.registerPreviewFluid(obj)
    if not api.createFromDefinition(obj,obj:getScriptItem(),first~=false) then
        api.connectComponents(obj,first~=false)
    end
end
function items:setEquipParent(parent,shouldRegister)
    if not detached(self) then return end
    if parent then
        local inv=self:getContainer()
        if not inv or not api.isScratchContainer(inv) or inv:getParent()~=parent
            or not parent.isHandItem or not parent:isHandItem(self) then return end
        self[21]=true
        items.onEquip(self,shouldRegister)
    else
        self[21]=false
        items.onUnEquip(self)
    end
end
function items:onEquip(shouldRegister)
    if not detached(self) then return end
    if shouldRegister~=false then register(self) end
    state(self).present=true
end
function items:onUnEquip()
    if not detached(self) then return end
    unregister(self)
    state(self).present=nil
end
for k,fn in pairs(common) do items[k]=fn end
function api.bindObjectEntity(m,objects)
    api.registerComponentKind(ComponentType.MetaTag,tag,makeTag,function(v) return tags[v]~=nil end,tag.reset)
    for k,fn in pairs(common) do m[k]=fn end
    function api.idleWorldObject(obj)
        if not objects[obj] or processing or buckets.updating then return false end
        local r=records[obj]
        return not r or not (r.present or r.registered or r.inEngine or r.pendingAdd
            or r.removing or r.pendingRemove or r.dirty)
    end
    for _,k in ipairs({'hasComponent','hasComponentAny','getComponentFromID','getComponentAny',
        'hasRenderers','getSpriteConfig','getEntityScript','getEntityFullTypeDebug',
        'getUsingPlayer','setUsingPlayer','isUsingPlayer','isMeta'}) do m[k]=items[k] end
    function m:isEntityValid() return self:getGameEntityType()==GameEntityType.IsoObject end
    function m:sendSyncEntity(ignore) return api.entitySnapshot(self,nil,ignore) end
    function m:receiveSyncEntityResource(input) return api.applyResourceSync(self,input) end
    function m:sendUpdateUsingPlayer() return api.entityUserSnapshot(self) end
    function m:sendRequestSyncGameEntity(actor)
        if self:hasComponent(ComponentType.MetaTag) then
            return api.entityRequest(self,actor or self:getUsingPlayer(),nil)
        end
    end
    function m:setUsingPlayer(actor)
        if actor==self.usingPlayer then return end
        if actor and api.isPreviewPlayer(actor) and self:isValidEngineEntity() then
            return api.entityRequest(self,actor,true)
        end
        self.usingPlayer=actor
    end
    function m:getComponent(key)
        if key==ComponentType.FluidContainer then return self:getFluidContainer() end
    end
    api.bindExtraComponents(m,objects)
    function m:getComponentBits()
        local r=state(self)
        if not r.bits and not self:hasComponents() then return nil end
        if not r.bits then r.bits=BitSet.new() else r.bits:clear() end
        if self:getFluidContainer() then r.bits:set(ComponentType.FluidContainer:GetID()) end
        for i=0,self:componentSize()-1 do
            local part=self:getComponentForIndex(i)
            if part.getComponentType then r.bits:set(part:getComponentType():GetID()) end
        end
        return r.bits
    end
    function m:getBucketBits()
        local r=state(self)
        if not r.buckets and not r.bits and not self:hasComponents() then return api.emptyBucketBits() end
        if not r.buckets then r.buckets=BitSet.new() end
        return r.buckets
    end
    for k,fn in pairs(common) do if not meta[k] then meta[k]=fn end end
    for _,k in ipairs({'getComponent','componentSize','hasComponents','containsComponent','getComponentForIndex',
        'getResources','attrib','getComponentBits','getBucketBits','hasComponent','hasComponentAny',
        'getComponentFromID','getComponentAny','hasRenderers','getSpriteConfig','getEntityScript',
        'getEntityFullTypeDebug','saveEntity','connectComponents','sendComponentEvent'}) do
        meta[k]=m[k]
    end
    api.installCraftAccessors(meta)
    function m:addToWorld()
        if not objects[self] then return end
        local r=state(self)
        r.present,r.explicitlyRemoved=true,nil
        register(self)
        events.entity(self,EntityEventType.AddedToWorld)
    end
    function m:removeFromWorldToMeta()
        if not offloadMeta(self) then self:removeFromWorld() end
    end
    function m:removeFromWorld(offload)
        if not objects[self] then return end
        if offload and offloadMeta(self) then return end
        local r=state(self)
        r.present,r.explicitlyRemoved=nil,true
        unregister(self)
    end
end
-- Keep the script cell's list and the entity buckets in sync even when a
-- script sets its own vessel after adding an object to the square.
function api.prepareVessels(objects)
    for obj in pairs(objects) do
        local r=records[obj]
        if obj.getEntityNetID and obj.hasComponents and obj:getSquare()
            and not obj.removeProcess and obj:getObjectIndex()>=0 and obj:hasComponents() then
            if not r or not r.explicitlyRemoved then
                if r and r.registered then rekey(obj,obj:getEntityNetID()) else register(obj) end
            end
        elseif r and r.registered then unregister(obj) end
    end
    flush()
end
local function finish()
    processing=false
    flush()
end
engine,run=makeEngine(GameEntityManager.isEngineProcessing,flush,unregister)
local manager=GameEntityManager
local listener
function engine:setEntityListener(value) listener=value end
function engine:onEntityAdded(obj)
    if listener then listener:onEntityAddedToEngine(obj) end
end
function engine:onEntityRemoved(obj)
    if listener then listener:onEntityRemovedFromEngine(obj) end
end
local function changedListener()
    return {
        onEntityAddedToEngine=function(_,owner)
            -- Identifiers may be rebound between queuing and insertion.
            rekey(owner,owner:getEntityNetID())
        end,
        onEntityRemovedFromEngine=function(_,owner)
            local r=records[owner]
            if r and not r.registered and byId:get(r.id)==owner then byId:remove(r.id) end
        end
    }
end
engine:setEntityListener(changedListener())
function entities:removeAllEntities(view)
    if not view then return self:removeAllEntities(self:getEntities()) end
    local snapshot={}
    for i=0,view:size()-1 do snapshot[i+1]=view:get(i) end
    for _,owner in ipairs(snapshot) do
        local r=records[owner]
        if r then r.present=nil end
        unregister(owner)
    end
end
function engine:removeAllEntities() entities:removeAllEntities() end
local system=assert(engine:getSystem('MetaEntitySystem'))
local function idle()
    return not processing and not buckets.updating and not entities:hasPendingOperations()
        and not changes:hasOperationsToProcess()
end
local function qualifies(obj)
    for i=0,obj:componentSize()-1 do
        local part=obj:getComponentForIndex(i)
        if part:getComponentType():isRunInMeta() and part:isQualifiesForMetaStorage() then return true end
    end
    return false
end
offloadMeta=function(obj)
    if not idle() or not api.fluidObjectSet[obj] or not api.scratchSquare(obj:getSquare()) then return false end
    local r=records[obj]
    if not r or not r.inEngine or not r.registered or r.pendingRemove or obj:hasComponent(ComponentType.MetaTag)
        or obj:getGameEntityType()~=GameEntityType.IsoObject or obj:getObjectIndex()<0 or obj:getObjectIndex()>127
        or obj:getEntityNetID()~=r.id or byId:get(r.id)~=obj or not qualifies(obj) then return false end
    local copy=allocMeta(obj)
    local marker=ComponentType.MetaTag:CreateComponent()
    marker:setStoredID(copy:getEntityNetID())
    r.present,r.explicitlyRemoved=nil,true
    unregister(obj)
    api.moveMetaParts(obj,copy,marker)
    api.connectComponents(copy,false)
    register(copy)
    return true
end
restoreMeta=function(obj,id)
    if not idle() or not api.fluidObjectSet[obj] or not api.scratchSquare(obj:getSquare())
        or obj:componentSize()~=1 then return false end
    local marker=obj:getComponent(ComponentType.MetaTag)
    local saved=marker and marker:getStoredID()
    local prior=saved and byId:get(saved)
    if not prior or not api.isMetaEntity(prior) or not prior:isValidEngineEntity()
        or id~=saved or prior:getOriginalGameEntityType()~=obj:getGameEntityType()
        or obj:getX()~=prior:getX() or obj:getY()~=prior:getY() or obj:getZ()~=prior:getZ() then return false end
    unregister(prior)
    marker.entity=nil
    marker:reset()
    api.moveMetaParts(prior,obj)
    releaseMeta(prior)
    return true
end
local chunk=1048576
function manager.ensureCapacity(buffer,required)
    assert(type(required)=='number' and required%1==0 and required>=0 and required<=chunk*7,'entity buffer limit')
    local capacity=math.max(required,chunk)+chunk
    if buffer and buffer:capacity()>=capacity then return buffer end
    local result=api.entityBuffer(capacity)
    if buffer then result:put(buffer:array(),0,buffer:position()) end
    return result
end
function system:saveMetaEntities(output)
    local values=self.members:getEntities()
    local count=values:size()
    assert(idle() and count<=4096,'private entity store unavailable')
    output=manager.ensureCapacity(output,(output and output:position() or 0)+count*1024)
    output:putInt(count)
    for i=0,count-1 do
        local row=values:get(i)
        assert(metadata[row] and byId:get(row:getEntityNetID())==row,'unowned meta entity')
        row:saveMetaEntity(output)
        if output:position()>output:capacity()-chunk then
            output=manager.ensureCapacity(output,output:capacity()+chunk)
        end
    end
    return output
end
function system:loadMetaEntities(source,version)
    assert(idle(),'entity engine busy')
    local input=api.bufferCursor(source)
    local count=input:getInt()
    assert(count>=0 and count<=4096 and count*22<=input:remaining(),'invalid meta entity count')
    local rows,seen={},{}
    for i=1,count do
        local row=allocMeta()
        row:loadMetaEntity(input,version)
        local id=row:getEntityNetID()
        assert(not seen[id] and not byId:containsKey(id) and qualifies(row),'duplicate or inactive meta entity')
        rows[i],seen[id]=row,true
    end
    assert(input:remaining()==0,'trailing meta entity data')
    for _,row in ipairs(rows) do register(row) end
    source:position(input:position())
end
function manager.saveToBufferMap(map)
    local output=system:saveMetaEntities(nil)
    api.putSaveImages(map,{{'entity_data.bin',output}})
end
local savedImage
function manager.Reset()
    assert(idle(),'entity manager is busy')
    engine:removeAllEntities()
    changes:reset()
    records=setmetatable({},{__mode='k'})
    byId,savedImage=LongMap.new(),nil
end
function manager.Save()
    local nextImage=SaveBufferMap.new()
    manager.saveToBufferMap(nextImage)
    savedImage=nextImage
end
function manager.load(version,image)
    local data=(image or savedImage)
    local part=data and data:get('entity_data.bin')
    if not part then return false end
    system:loadMetaEntities(part:slice(),version)
    return true
end
local function process(stage)
    assert(not processing,'recursive entity simulation')
    processing=true
    step(run,stage,finish)
end
function engine:update() process('update') end
function engine:updateSimulation() process('updateSimulation') end
function api.runEntityFrame()
    if api.fluidObjectSet then api.prepareVessels(api.fluidObjectSet) end
    if engine:getEntities():size()>0 or engine:hasPendingOperations() then engine:update() end
end
function api.runEntityStep()
    if engine:getEntities():size()>0 then engine:updateSimulation() end
end
"#;
