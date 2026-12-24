//! Script-local container references round trip through the v251 item codec.
//! A decoded reference can target only its own private cell or a detached
//! player from the supplied connection. No operation touches host inventories.
use super::{ChunkMode,Lua,Table};

pub(super) fn install(lua:&Lua,api:&Table) -> mlua::Result<()> {
    lua.load(REFERENCES).set_mode(ChunkMode::Text).call::<()>(api)?;
    lua.load(INSPECTION).set_mode(ChunkMode::Text).call::<()>(api)
}

const REFERENCES:&str=r#"
local api=...
local K=api.enumClass('zombie.network.fields.ContainerID$ContainerType')
local ID={ContainerType=K}
local mt={__index=ID,__metatable=false,__tostring=function(v) return v:toString() end}
local owned=setmetatable({},{__mode='k'})
local copied={'containerType','x','y','z','index','containerIndex','vid','worldItemId','object','container','cell'}
function ID.new(cell)
    assert(not cell or api.scratchCell(cell),'expected private container cell')
    local obj=setmetatable({player=ConnectionPlayer.new(),containerType=K.Undefined,x=0,y=0,z=0,
        index=-1,containerIndex=-1,vid=-1,worldItemId=-1,cell=cell},mt)
    owned[obj]=true
    return obj
end
function ID:copy(other)
    assert(owned[other],'invalid container reference')
    self.player:copy(other.player)
    for _,k in ipairs(copied) do self[k]=other[k] end
    self.floorXY=nil
    if other.floorXY then
        self.floorXY={}
        for i,v in ipairs(other.floorXY) do self.floorXY[i]=v end
    end
end
function ID:getContainerType() return self.containerType end
function ID:getContainer() return self.container end
function ID:getObject() return self.object end
local function carFor(self)
    if not api.scratchCell(self.cell) or self.vid==-1 then return end
    local cars=self.cell:getVehicles():iterator()
    local vehicle
    while cars:hasNext() do
        local v=cars:next()
        if api.soundPreviewVehicle(v,self.cell) and v:getId()==self.vid then
            if vehicle then return end
            vehicle=v
        end
    end
    return vehicle
end
function ID:getVehicle() if self.containerType==K.Vehicle then return carFor(self) end end
function ID:getPart()
    local v=self:getVehicle()
    if v and self.index>=0 and self.index<v:getPartCount() then return v:getPartByIndex(self.index) end
end
function ID:contains(list,x,y)
    for i=1,#list,2 do if list[i]==x and list[i+1]==y then return true end end
    return false
end
function ID:addFloorXY(x,y,list)
    if not list then return {x,y} end
    if self:contains(list,x,y) then return list end
    assert(#list<254,'too many floor squares')
    local result={}
    for i,value in ipairs(list) do result[i]=value end
    result[#list+1],result[#list+2]=x,y
    return result
end
function ID:getFloorContainer(inv)
    if inv:getType()=='floor' then return inv end
    local outer=inv:getOutermostContainer()
    if outer and outer:getType()=='floor' then return outer end
end
local function dropSquare(v)
    local obj=v:getWorldItem()
    return obj and obj:getItem()==v and obj:getSquare()
end
function ID:getFloorSquare(inv)
    local it=inv:getItems():iterator()
    while it:hasNext() do
        local sq=dropSquare(it:next())
        if sq then return sq end
    end
end
function ID:calculateFloorXY(inv)
    local it=inv:getItems():iterator()
    self.floorXY=nil
    while it:hasNext() do
        local sq=dropSquare(it:next())
        if sq then
            assert(api.scratchSquare(sq) and sq:getCell()==self.cell and sq:getZ()==self.z,'mixed floor sources')
            self.floorXY=self:addFloorXY(sq:getX(),sq:getY(),self.floorXY)
        end
    end
end
local function locate(self,inv,sq)
    assert(api.scratchSquare(sq) and (not self.cell or self.cell==sq:getCell()),'invalid private container square')
    self.x,self.y,self.z=sq:getX(),sq:getY(),sq:getZ()
    self.cell,self.container=sq:getCell(),inv
end
function ID:setFloor(inv,sq)
    locate(self,inv,sq)
    self:calculateFloorXY(inv)
    self.containerType=K.Floor
end
function ID:setObject(inv,owner,sq)
    locate(self,inv,sq)
    self.containerType=owner and K.ObjectContainer or K.IsoObject
    self.index=owner and sq:getObjects():indexOf(owner) or -1
    self.containerIndex=owner and owner:getContainerIndex(inv) or -1
end
function ID:setObjectInVehicle(inv,v,sq,partInv)
    locate(self,inv,sq)
    assert(api.soundPreviewVehicle(v,self.cell),'invalid vehicle owner')
    local part=assert(partInv:getVehiclePart(),'part container required')
    assert(part:getItemContainer()==partInv and part:getOwner()==v,'stale vehicle part')
    self.index,self.vid,self.containerType=part:getIndex(),v:getId(),K.ObjectInVehicle
    local holder=inv:getContainingItem()
    self.worldItemId=holder and api.savedPreviewId(holder) or -1
end
function ID:setInventoryContainer(inv,actor)
    assert(api.isPreviewPlayer(actor),'expected scratch player')
    locate(self,inv,actor:getSquare())
    self.containerType=K.InventoryContainer
    self.player:set(actor)
    self.worldItemId=api.savedPreviewId(assert(inv:getContainingItem(),'bag required'))
end
local function onObject(self,inv,obj)
    if api.isPreviewPlayer(obj) then
        self.player:set(obj)
        self.containerType,self.container=K.PlayerInventory,inv
        if obj:getSquare() then locate(self,inv,obj:getSquare()) end
        return
    end
    local sq=obj:getSquare()
    locate(self,inv,sq)
    if sq:getStaticMovingObjects():contains(obj) and obj:getContainer()==inv then
        self.containerType=K.DeadBody
        self.index=sq:getStaticMovingObjects():indexOf(obj)
    elseif sq:getWorldObjects():contains(obj) and obj:getItem() then
        self.containerType=K.WorldObject
        self.worldItemId=api.savedPreviewId(obj:getItem())
    elseif api.soundPreviewVehicle(obj,self.cell) then
        self:setObjectInVehicle(inv,obj,sq,inv)
        self.containerType=K.Vehicle
    else
        self:setObject(inv,obj,sq)
        if self.containerIndex==-1 then self.containerType=K.IsoObject end
    end
end
function ID:set(inv,obj)
    local nextID=ID.new(self.cell)
    if inv then
        if obj then onObject(nextID,inv,obj)
        else
            local owner,holder=inv:getParent(),inv:getContainingItem()
            local outer=not api.isPreviewPlayer(owner) and holder and holder:getOutermostContainer()
            if outer then
                owner=outer:getParent()
                if api.isPreviewPlayer(owner) then nextID:setInventoryContainer(inv,owner)
                elseif api.previewCar(owner) then nextID:setObjectInVehicle(inv,owner,owner:getSquare(),outer)
                else nextID:setObject(inv,owner,assert(outer:getSquare(),'missing container square')) end
            else
                owner=holder and holder:getWorldItem() or owner
                if owner then onObject(nextID,inv,owner)
                else
                    local floor=assert(nextID:getFloorContainer(inv),'missing container owner')
                    local sq=nextID:getFloorSquare(floor)
                    if sq then nextID:setFloor(floor,sq) end
                end
            end
        end
    end
    self:copy(nextID)
end
function ID:isContainerTheSame(id,source)
    if source:getType()~='floor' then return self.container==source end
    if self.containerType==K.WorldObject then
        local it=source:getItems():iterator()
        while it:hasNext() do if api.savedPreviewId(it:next())==self.worldItemId then return true end end
    end
    return false
end
local function borrowed(sq)
    local view=api.newContainer()
    view.square,view.kind=sq,'floor'
    return view
end
local function borrow(view,item)
    -- References in floor listings never replace the world object's custody.
    if item and not view.byID[item:getID()] then
        view.items[#view.items+1]=item
        view.byID[item:getID()]=item
    end
end
function ID:collectFloorItems(sq)
    if api.scratchSquare(sq) and sq:getCell()==self.cell then
        local it=sq:getWorldObjects():iterator()
        while it:hasNext() do
            local obj=it:next()
            if obj:getSquare()==sq then borrow(self.container,obj:getItem()) end
        end
    end
end
local function bySavedId(inv,id,deep)
    if not api.isScratchContainer(inv) then return nil end
    local seen,found,visited={},nil,0
    local function walk(parent,depth)
        if seen[parent] or depth>16 then return false end
        seen[parent]=true
        local it=parent:getItems():iterator()
        while it:hasNext() do
            local v=it:next()
            visited=visited+1
            if visited>4096 or not api.editablePreview(v) or v:getContainer()~=parent then return false end
            if api.savedPreviewId(v)==id then
                if found then return false end
                found=v
            end
            if deep and v:IsInventoryContainer() and not walk(api.bagPocket(v),depth+1) then return false end
        end
        return true
    end
    if walk(inv,0) then return found end
end
local function inner(v) if v and v:IsInventoryContainer() then return api.bagPocket(v) end end
local function at(list,index)
    if index>=0 and index<list:size() then return list:get(index) end
end
local function square(self,x,y)
    if api.scratchCell(self.cell) then
        local sq=self.cell:getGridSquare(x,y,self.z)
        if api.scratchSquare(sq) and sq:getCell()==self.cell then return sq end
    end
end
function ID:findObject()
    local k=self.containerType
    self.object,self.container=nil,nil
    if k==K.PlayerInventory or k==K.InventoryContainer then
        local actor=self.player:getPlayer()
        if api.isPreviewPlayer(actor) and (not self.cell or actor:getCell()==self.cell) then
            local inv=actor:getInventory()
            if k==K.InventoryContainer then inv=inner(bySavedId(inv,self.worldItemId,true)) end
            if api.isScratchContainer(inv) then self.container=inv end
        end
        return
    end
    local sq=square(self,self.x,self.y)
    if not sq or k==K.Undefined then return end
    if k==K.Floor then
        self.object=IsoWorldInventoryObject.new(nil,sq,0,0,0)
        self.container=borrowed(sq)
        if self.floorXY then
            for i=1,#self.floorXY,2 do self:collectFloorItems(square(self,self.floorXY[i],self.floorXY[i+1])) end
        else self:collectFloorItems(sq) end
        return
    elseif k==K.DeadBody then
        local body=at(sq:getStaticMovingObjects(),self.index)
        if body and body:getSquare()==sq and body.getContainer then self.object,self.container=body,body:getContainer() end
    elseif k==K.WorldObject then
        local it=sq:getWorldObjects():iterator()
        while it:hasNext() do
            local obj=it:next()
            local v=obj:getItem()
            if v and obj:getSquare()==sq and dropSquare(v)==sq and api.savedPreviewId(v)==self.worldItemId then
                if self.object then self.object,self.container=nil,nil return end
                self.object,self.container=obj,inner(v)
                if not self.container then self.container=borrowed(sq) borrow(self.container,v) end
            end
        end
        return
    elseif k==K.IsoObject or k==K.ObjectContainer then
        local owner=at(sq:getObjects(),self.index)
        if owner and owner:getSquare()==sq and owner.getContainerByIndex then
            self.object,self.container=owner,owner:getContainerByIndex(self.containerIndex)
        elseif not owner then
            self.object=IsoObject.new(sq)
            if k==K.IsoObject then self.container=ItemContainer.new('object',sq,self.object) end
        end
    elseif k==K.Vehicle or k==K.ObjectInVehicle then
        local v=carFor(self)
        if not v or v:getSquare()~=sq or self.index<0 or self.index>=v:getPartCount() then return end
        local part=v:getPartByIndex(self.index)
        local inv=part and part:getItemContainer()
        if inv and inv:getVehiclePart()==part and inv:getParent()==v then
            if k==K.Vehicle then self.object,self.container=v,inv
            else self.container=inner(bySavedId(inv,self.worldItemId,false)) end
        end
    end
    if not api.isScratchContainer(self.container) then self.container=nil end
end
local fields={
    [K.DeadBody]={'index'},[K.WorldObject]={'worldItemId'},[K.IsoObject]={'index'},
    [K.ObjectContainer]={'index','containerIndex'},[K.Vehicle]={'vid','index'},
    [K.ObjectInVehicle]={'vid','index','worldItemId'}
}
function ID:write(out)
    local b=api.entityBuffer(1030)
    local k=self.containerType
    b:putEnum(k)
    if k==K.PlayerInventory or k==K.InventoryContainer then
        self.player:write(b)
        if k==K.InventoryContainer then b:putInt(self.worldItemId) end
    elseif k~=K.Undefined then
        b:putInt(self.x) b:putInt(self.y) b:putByte(self.z)
        if k==K.Floor then
            local coords=self.floorXY
            if coords and #coords>2 then
                assert(#coords%2==0 and #coords<=254,'invalid floor square list')
                b:putByte(#coords/2)
                for _,v in ipairs(coords) do b:putInt(v) end
            else b:putByte(0) end
        else
            for _,key in ipairs(assert(fields[k],'invalid container kind')) do
                if key=='worldItemId' then b:putInt(self[key]) else b:putShort(self[key]) end
            end
        end
    end
    out:put(b:flip())
end
function ID:parse(input,connection,asClient)
    local b,staged=api.bufferCursor(input),ID.new(self.cell)
    local k=b:getEnum(K)
    staged.containerType=k
    if k==K.PlayerInventory or k==K.InventoryContainer then
        if asClient then
            local id=b:getShort()
            staged.player:setId(id)
            if id>=0 and api.soundConnectionIndex(connection) then
                for slot=0,3 do
                    local actor=connection:getPlayerAt(slot)
                    if api.isPreviewPlayer(actor) and actor:getOnlineID()==id
                        and (not staged.cell or staged.cell==actor:getCell()) then
                        staged.player:setPlayer(actor)
                        staged.cell=actor:getCell()
                        break
                    end
                end
            end
        else
            staged.player:parse(b,connection)
            local owner=staged.player:getPlayer()
            if owner and not staged.cell then staged.cell=owner:getCell() end
        end
        if k==K.InventoryContainer then staged.worldItemId=b:getInt() end
    elseif k~=K.Undefined then
        staged.x,staged.y,staged.z=b:getInt(),b:getInt(),b:getByte()
        if k==K.Floor then
            local count=b:getByte()
            assert(count>=0 and count*8<=b:remaining(),'invalid floor square count')
            if count>0 then
                staged.floorXY={}
                for i=1,count*2 do staged.floorXY[i]=b:getInt() end
            end
        else
            for _,key in ipairs(fields[k]) do
                if key=='worldItemId' then staged[key]=b:getInt() else staged[key]=b:getShort() end
            end
        end
    end
    if k~=K.Undefined then staged:findObject() end
    input:position(b:position())
    self:copy(staged)
end
function ID:equals(other)
    if self==other then return true end
    if not owned[other] or self.containerType~=other.containerType or self.worldItemId~=other.worldItemId then return false end
    if self.containerType==K.InventoryContainer or self.containerType==K.PlayerInventory then
        return self.player:getId()==other.player:getId()
    end
    if self.x~=other.x or self.y~=other.y or self.z~=other.z or self.index~=other.index
        or self.containerIndex~=other.containerIndex or self.vid~=other.vid then return false end
    if self.floorXY==other.floorXY then return true end
    if not self.floorXY or not other.floorXY or #self.floorXY~=#other.floorXY then return false end
    for i,v in ipairs(self.floorXY) do if v~=other.floorXY[i] then return false end end
    return true
end
local function hash(h,v) return (31*h+v+2147483648)%4294967296-2147483648 end
function ID:hashCode()
    local coords=0
    if self.floorXY then
        coords=1
        for _,v in ipairs(self.floorXY) do coords=hash(coords,v) end
    end
    local k=self.containerType
    local value=hash(1,k.hashCode and k:hashCode() or k:ordinal())
    for _,v in ipairs({self.x,self.y,self.z,coords,self.index,self.containerIndex,self.vid,self.worldItemId}) do
        value=hash(value,v)
    end
    return value
end
function ID:toString() return self.containerType:name()..tostring(self:hashCode()) end
ContainerID=ID
-- Spawn images are emitted into private connection queues. Keep the
-- serialized ID separate from the fresh negative handles on the other side.
local requests,additions={},{}
local mail=setmetatable({},{__mode='k'})
local recent=setmetatable({},{__mode='k'})
local pending=setmetatable({},{__mode='k'})
local decoded=setmetatable({},{__mode='k'})
local function deliver(cell,actor,x,y,kind,image,excluded,target,attributes,allInCell)
    local sent={}
    api.eachInventoryConnection(cell,function(view,localPlayer,index)
        if view==excluded or target and target~=view or sent[view] or (actor and actor~=localPlayer)
            or (not actor and not target and not (allInCell and (kind=='SyncRadioData'
                or kind=='ReplaceInventoryItemInContainer' or kind=='SyncItemDelete'))
                and not view:isRelevantTo(x,y)) then return end
        local box=mail[view] or {bytes=0}
        if #box>=128 or box.bytes+image:remaining()>2097152 then return end
        mail[view],sent[view]=box,true
        box[#box+1]={kind,image:asReadOnlyBuffer(),localPlayer,index,attributes}
        box.bytes=box.bytes+image:remaining()
    end)
    return next(sent)~=nil
end
api.deliverPreviewFrame=deliver
api.installMapDelivery(GameServer)
function GameServer.takeInventoryPacket(connection)
    local box=mail[connection]
    while box and #box>0 do
        local event=table.remove(box,1)
        box.bytes=box.bytes-event[2]:remaining()
        if connection:isReady() and connection:getPlayerAt(event[4])==event[3] then return event[1],event[2],event[5] end
    end
end
local function bindLocation(ref,inv)
    assert(api.isScratchContainer(inv),'detached container required')
    ref:set(inv)
    local check=ID.new(ref.cell)
    check:copy(ref)
    check:findObject()
    assert(check:getContainer()==inv,'ambiguous container reference')
    return ref
end
function additions.new(cell)
    return setmetatable({containerId=ID.new(cell),items=ArrayList.new()},{__index=additions,__metatable=false})
end
function additions:setData(inv,values)
    local ref=bindLocation(ID.new(self.containerId.cell),inv)
    local list=ArrayList.new()
    if api.editablePreview(values) then list:add(values) else list:addAll(values) end
    assert(list:size()<=4096,'too many inventory additions')
    local used={}
    for i=0,list:size()-1 do
        local item=list:get(i)
        assert(api.editablePreview(item) and item:getContainer()==inv and inv:getItemWithID(item:getID())==item
            and not used[item],'item no longer held by this container')
        used[item]=true
    end
    self.containerId,self.items,decoded[self]=ref,list,nil
end
function additions:getX() return self.containerId.x end
function additions:getY() return self.containerId.y end
function additions:write(out)
    local b=api.itemBuffer()
    self.containerId:write(b)
    CompressIdenticalItems.save(b,self.items,nil)
    out:put(b:flip())
end
function additions:parse(input,connection)
    local b,ref=api.bufferCursor(input),ID.new(self.containerId.cell)
    ref:parse(b,connection,true)
    local list=ArrayList.new()
    local all=CompressIdenticalItems.load(b,251,list,nil)
    assert(list:size()==all:size() and list:size()<=4096,'unknown or excessive item additions')
    input:position(b:position())
    self.containerId,self.items=ref,list
    decoded[self]={ref,list}
end
function additions:processClient(connection)
    local guard=decoded[self]
    if not guard or guard[1]~=self.containerId or guard[2]~=self.items then return false end
    local ref=self.containerId
    local previous=ref:getContainer()
    ref:findObject()
    local inv=ref:getContainer()
    if not inv then return false end
    if inv:getType()=='floor' and not inv:getItems():isEmpty() then inv=inner(inv:getItems():get(0)) or inv end
    if not api.isScratchContainer(inv) or previous~=inv then return false end
    local commit=api.stageContainerAppend(inv,self.items)
    decoded[self]=nil
    local added=commit()
    local owner=inv:getParent()
    for _,v in ipairs(added) do
        if owner and owner.wearItem and instanceof(owner,'IsoMannequin') then owner:wearItem(v,nil) end
        for i=0,3 do
            local actor=IsoPlayer.getPlayer(i)
            if api.isPreviewPlayer(actor) and actor:getCell()==ref.cell then
                ActionManager.getInstance():replaceObjectInQueuedActions(actor,nil,v)
            end
        end
    end
    local part=ref:getPart()
    if part then part:setContainerContentAmount(inv:getCapacityWeight()) end
    return true
end
local function publish(inv,values)
    local packet=additions.new()
    packet:setData(inv,values)
    local b=api.itemBuffer()
    packet:write(b)
    b:flip()
    local ref=packet.containerId
    local actor=ref.player:getPlayer()
    deliver(ref.cell,actor,ref.x,ref.y,'AddInventoryItemToContainer',b)
    return b:asReadOnlyBuffer(),ref
end
function GameServer.sendAddItemToContainer(inv,item)
    local ok,b,ref=api.protectedCall(publish,inv,item)
    if ok then return b,ref end
end
GameServer.sendAddItemsToContainer=GameServer.sendAddItemToContainer
function sendAddItemToContainer(inv,v) if isServer() then return GameServer.sendAddItemToContainer(inv,v) end end
function sendAddItemsToContainer(inv,list) if isServer() then return GameServer.sendAddItemsToContainer(inv,list) end end
local items=api.itemMethods
local function sendSpawn(item)
    local inv,obj=item:getContainer(),item:getWorldItem()
    if inv and not obj then
        local b,ref=sendAddItemToContainer(inv,item)
        if b then return {'AddInventoryItemToContainer',b,inv,ref} end
    elseif obj and not inv and obj:getItem()==item then
        local sq=obj:getSquare()
        if not api.scratchSquare(sq) or not sq:getWorldObjects():contains(obj) then return end
        local b=api.itemBuffer()
        obj:writeToRemoteBuffer(ByteBufferWriter.new(b))
        b:flip()
        deliver(sq:getCell(),nil,sq:getX(),sq:getY(),'AddItemToMap',b)
        return {'AddItemToMap',b:asReadOnlyBuffer(),obj,sq}
    end
end
function items:SynchSpawn()
    recent[self]=nil
    if not api.editablePreview(self) or not isServer() then return end
    local ok,frame=api.protectedCall(sendSpawn,self)
    if ok and frame then recent[self]=frame end
end
function items:getLastSpawnPacket()
    local row=recent[self]
    if not row or not api.editablePreview(self) then return end
    if row[1]=='AddItemToMap' then
        if self:getWorldItem()~=row[3] or row[3]:getSquare()~=row[4] or not api.scratchSquare(row[4]) then return end
    else
        if self:getContainer()~=row[3] then return end
        row[4]:findObject()
        if row[4]:getContainer()~=row[3] then return end
    end
    return row[1],row[2]:asReadOnlyBuffer()
end
function requests.new(cell)
    return setmetatable({player=ConnectionPlayer.new(),containerId=ID.new(cell)},{__index=requests,__metatable=false})
end
function requests:setData(inv,actor)
    local ref=bindLocation(ID.new(self.containerId.cell),inv)
    local player=ConnectionPlayer.new()
    actor=actor or IsoPlayer.getInstance()
    assert(api.isPreviewPlayer(actor) and actor:getCell()==ref.cell,'invalid inventory requester')
    player:set(actor)
    -- A request enters the server in the local slot namespace.
    local index=actor:getIndex()
    assert(index>=0 and index<4,'invalid player slot')
    player:setId(index)
    self.player,self.containerId=player,ref
end
function requests:write(out)
    local b=api.entityBuffer(1032)
    self.player:write(b)
    self.containerId:write(b)
    out:put(b:flip())
end
function requests:parse(input,connection)
    local b,player=api.bufferCursor(input),ConnectionPlayer.new()
    player:parse(b,connection)
    local actor=player:getPlayer()
    local cell=actor and actor:getCell()
    assert(api.scratchCell(cell) and (not self.containerId.cell or self.containerId.cell==cell),'wrong requester cell')
    local ref=ID.new(cell)
    ref:parse(b,connection)
    input:position(b:position())
    self.player,self.containerId=player,ref
end
function requests:processServer(kind,connection)
    local ref,actor=self.containerId,self.player:getPlayer()
    if not api.isPreviewPlayer(actor) or not api.soundConnectionIndex(connection) or not connection:isReady()
        or actor:getCell()~=ref.cell or connection:getPlayerAt(actor:getIndex())~=actor then return end
    local inv=ref:getContainer()
    ref:findObject()
    if not inv or ref:getContainer()~=inv or not api.isScratchContainer(inv) or inv:isExplored() then return end
    local parent=inv:getParent()
    local sq=parent and parent.getSquare and parent:getSquare()
    if not api.scratchSquare(sq) or sq:getCell()~=ref.cell or inv:getSourceGrid()~=sq
        or ref.player:getPlayer() and ref.player:getPlayer()~=actor or not connection:isRelevantTo(sq:getX(),sq:getY()) then return end
    inv:setExplored(true)
    ItemPickerJava.fillContainer(inv,actor)
    return GameServer.sendAddItemsToContainer(inv,api.containerMembers(inv))
end
local containers=api.containerMethods
function containers:requestServerItemsForContainer(actor)
    pending[self]=nil
    local parent=self:getParent()
    if not api.isScratchContainer(self) or not parent or not parent.getSquare or not api.scratchSquare(parent:getSquare()) then return end
    local p=requests.new()
    if not api.protectedCall(p.setData,p,self,actor) then return end
    local b=api.entityBuffer(1032)
    p:write(b)
    b:flip()
    pending[self]={p,b:asReadOnlyBuffer()}
    return b:asReadOnlyBuffer()
end
function containers:dispatchItemsRequest(view)
    local row=pending[self]
    pending[self]=nil
    if not row or not api.soundConnectionIndex(view) or view:getPlayerAt(row[1].player:getId())~=row[1].player:getPlayer() then return end
    local p=requests.new(row[1].containerId.cell)
    p:parse(row[2],view)
    if p.containerId:getContainer()==self then return p:processServer('RequestItemsForContainer',view) end
end
RequestItemsForContainerPacket,AddInventoryItemToContainerPacket=requests,additions
-- Bit order, getter and setter triples are derived from the paired
-- ItemStatsPacket.setData, write and applyItemStats methods.
local foodFields={
    {1,'Flag',{'isFrozen','isFrozen','setFrozen'}},
    {2,'Flag',{'isTainted','isTainted','setTainted'}},
    {4,'Flag',{'isCooked','isCooked','setCooked'}},
    {8,'Flag',{'isBurnt','isBurnt','setBurnt'}},
    {16,'Float',{'cookingTime','getCookingTime','setCookingTime'}},
    {32,'Float',{'minutesToCook','getMinutesToCook','setMinutesToCook'}},
    {64,'Float',{'minutesToBurn','getMinutesToBurn','setMinutesToBurn'}},
    {128,'Float',{'hungChange','getHungChange','setHungChange'}},
    {256,'Float',{'calories','getCalories','setCalories'},{'proteins','getProteins','setProteins'},{'lipids','getLipids','setLipids'},{'carbohydrates','getCarbohydrates','setCarbohydrates'}},
    {512,'Float',{'thirstChange','getThirstChange','setThirstChange'}},
    {1024,'Int',{'fluReduction','getFluReduction','setFluReduction'}},
    {2048,'Float',{'painReduction','getPainReduction','setPainReduction'}},
    {4096,'Float',{'endChange','getEndChange','setEndChange'}},
    {8192,'Int',{'foodSicknessChange','getFoodSicknessChange','setFoodSicknessChange'}},
    {16384,'Float',{'stressChange','getStressChange','setStressChange'}},
    {32768,'Float',{'fatigueChange','getFatigueChange','setFatigueChange'}},
    {65536,'Float',{'unhappyChange','getUnhappyChange','setUnhappyChange'}},
    {131072,'Float',{'boredomChange','getBoredomChange','setBoredomChange'}},
    {262144,'Byte',{'poisonPower','getPoisonPower','setPoisonPower'}},
    {524288,'Byte',{'poisonDetectionLevel','getPoisonDetectionLevel','setPoisonDetectionLevel'}},
    {1048576,'Flag',{'isAlcoholic','isAlcoholic','setAlcoholic'}},
    {2097152,'Float',{'baseHunger','getBaseHunger','setBaseHunger'}},
    {4194304,'List',{'extraItems'}},
    {8388608,'List',{'spices'}},
    {33554432,'Flag',{'isFertilized','isFertilized','setFertilized'}},
    {16777216,'Flag',{'isCustomName','isCustomName','setCustomName'}},
}
local stats={}
local statsMT={__index=stats,__metatable=false}
local function finite(v)
    assert(type(v)=='number' and math.abs(v)<math.huge,'invalid item value')
    return v
end
local function flag(input)
    local n=input:getByte()
    assert(n==0 or n==1,'invalid item flag')
    return n~=0
end
local function copyStrings(list)
    local result=ArrayList.new()
    if list then result:addAll(list) end
    assert(result:size()<=127,'excessive item ingredients')
    return result
end
local function defaults(cell)
    local p={containerId=ID.new(cell),isFood=false,isFluidContainer=false,isWet=false,
        extraItems=ArrayList.new(),spices=ArrayList.new(),fertilizedTime=0,wetCooldown=0}
    for _,row in ipairs(foodFields) do
        for j=3,#row do
            local key=row[j][1]
            if row[2]=='Flag' then p[key]=false
            elseif row[2]~='List' then p[key]=key=='poisonDetectionLevel' and -1 or 0 end
        end
    end
    return p
end
function stats.new(cell) return setmetatable(defaults(cell),statsMT) end
local function commitStats(self,p)
    for key in pairs(self) do self[key]=nil end
    for key,value in pairs(p) do self[key]=value end
end
function stats:setData(inv,v)
    assert(api.editablePreview(v),'detached stats item required')
    local p=defaults(self.containerId.cell)
    local sq=dropSquare(v)
    if inv:getType()=='floor' and sq then
        assert(not v:getContainer() and sq:getWorldObjects():contains(v:getWorldItem()),'stale floor item')
        p.containerId:setFloor(inv,sq)
    else
        bindLocation(p.containerId,inv)
        assert(bySavedId(inv,api.savedPreviewId(v),false)==v,'invalid stats member')
    end
    p.id,p.condition,p.uses=api.savedPreviewId(v),v:getCondition(),v:getCurrentUses()
    p.usedDelta=v:IsDrainable() and v:getCurrentUsesFloat() or 0
    local vessel=v:getFluidContainer()
    if vessel then
        api.checkFluidFrame(vessel)
        p.isFluidContainer=true
        p.fluidContainer=FluidContainer.CreateContainer()
        p.fluidContainer:setCapacity(vessel:getCapacity())
        p.fluidContainer:copyFluidsFrom(vessel)
    end
    p.heat=v:getItemHeat()
    if v:IsFood() then
        p.isFood,p.heat=true,v:getHeat()
        for _,row in ipairs(foodFields) do
            if row[2]~='List' then
                for j=3,#row do
                    local column=row[j]
                    p[column[1]]=v[column[2]](v)
                end
            end
        end
        p.extraItems,p.spices=copyStrings(v:getExtraItems()),copyStrings(v:getSpices())
        p.actualWeight,p.name,p.fertilizedTime=v:getActualWeightUnmodded(),v:getDisplayName(),v:getFertilizedTime()
    end
    p.isWet=v:isWet()
    if p.isWet then p.wetCooldown=v:getWetCooldown() end
    commitStats(self,p)
end
local function nonempty(p,row)
    local key=row[3][1]
    if row[2]=='Flag' then return p[key] end
    if row[2]=='List' then return not p[key]:isEmpty() end
    if key=='poisonPower' then return true end
    if key=='poisonDetectionLevel' then return p[key]~=-1 end
    for i=3,#row do if p[row[i][1]]~=0 then return true end end
    return false
end
function stats:write(out)
    local b=api.itemBuffer()
    self.containerId:write(b)
    b:putInt(self.id) b:putInt(self.condition) b:putInt(self.uses)
    b:putFloat(finite(self.usedDelta))
    b:putBoolean(self.isFluidContainer)
    if self.isFluidContainer then self.fluidContainer:save(b) end
    b:putFloat(finite(self.heat))
    b:putBoolean(self.isFood)
    if self.isFood then
        local start,mask=b:position(),0
        b:putInt(0)
        for _,row in ipairs(foodFields) do
            if nonempty(self,row) then
                mask=mask+row[1]
                local kind,key=row[2],row[3][1]
                if kind=='List' then
                    local list=self[key]
                    assert(list:size()<=127,'excessive item ingredients')
                    b:putByte(list:size())
                    for i=0,list:size()-1 do b:putUTF(list:get(i)) end
                elseif kind~='Flag' then
                    for i=3,#row do b['put'..kind](b,finite(self[row[i][1]])) end
                elseif key=='isFertilized' then b:putInt(self.fertilizedTime) end
            end
        end
        b:putUTF(self.name)
        b:putFloat(finite(self.actualWeight))
        local finish=b:position()
        b:position(start) b:putInt(mask) b:position(finish)
    end
    b:putBoolean(self.isWet)
    if self.isWet then b:putFloat(finite(self.wetCooldown)) end
    out:put(b:flip())
end
function stats:parse(input,connection,asClient)
    local b,p=api.bufferCursor(input),defaults(self.containerId.cell)
    p.containerId:parse(b,connection,asClient)
    p.id,p.condition,p.uses=b:getInt(),b:getInt(),b:getInt()
    p.usedDelta=finite(b:getFloat())
    p.isFluidContainer=flag(b)
    if p.isFluidContainer then
        p.fluidContainer=FluidContainer.CreateContainer()
        p.fluidContainer:load(b,251)
        api.checkFluidFrame(p.fluidContainer)
    end
    p.heat,p.isFood=finite(b:getFloat()),flag(b)
    if p.isFood then
        local mask=b:getInt()
        assert(mask>0 and mask<67108864,'invalid item food mask')
        for _,row in ipairs(foodFields) do
            if math.floor(mask/row[1])%2==1 then
                local kind,key=row[2],row[3][1]
                if kind=='Flag' then
                    p[key]=true
                    if key=='isFertilized' then p.fertilizedTime=b:getInt() end
                elseif kind=='List' then
                    local count=b:getByte()
                    assert(count>=0 and count*2<=b:remaining(),'invalid item ingredient count')
                    for i=1,count do p[key]:add(b:getUTF()) end
                else
                    for i=3,#row do p[row[i][1]]=finite(b['get'..kind](b)) end
                end
            end
        end
        p.name,p.actualWeight=b:getUTF(),finite(b:getFloat())
        assert(p.actualWeight>=0,'invalid food weight')
    end
    p.isWet=flag(b)
    if p.isWet then p.wetCooldown=finite(b:getFloat()) end
    input:position(b:position())
    commitStats(self,p)
end
local function lookup(ref,id,client)
    local original=ref:getContainer()
    ref:findObject()
    local inv=ref:getContainer()
    if not inv then return end
    if ref:getContainerType()==K.Floor then
        local it=inv:getItems():iterator()
        local found
        while it:hasNext() do
            local v=it:next()
            if api.savedPreviewId(v)==id then
                if found then return end
                found=v
            end
        end
        if found and dropSquare(found) then return found end
        return
    end
    if inv~=original then return end
    local v=bySavedId(inv,id,false)
    local actor=inv:getParent()
    if not v and client and api.isPreviewPlayer(actor) then
        for _,hand in ipairs({'getPrimaryHandItem','getSecondaryHandItem'}) do
            local held=actor[hand](actor)
            if held and api.editablePreview(held) and api.savedPreviewId(held)==id
                and not held:getWorldItem() and (not held:getContainer() or held:getContainer()==inv) then return held end
        end
    end
    return v
end
function stats:applyItemStats(v)
    if not api.editablePreview(v) or api.savedPreviewId(v)~=self.id or api.inResource(v)
        or (v:IsFood()==true)~=self.isFood or self.condition<0 or self.condition>v:getConditionMax()
        or lookup(self.containerId,self.id,true)~=v then return false end
    if v:IsDrainable() and (self.usedDelta<0 or self.usedDelta>1) then return false end
    local vessel=v:getFluidContainer()
    if self.isFluidContainer then
        if not vessel or not api.writableFluid(vessel) or self.fluidContainer==vessel then return false end
        api.checkFluidFrame(self.fluidContainer)
    end
    local extras,spices
    if self.isFood then
        extras,spices=copyStrings(self.extraItems),copyStrings(self.spices)
        if type(self.name)~='string' or #self.name>32767 or self.actualWeight<0 then return false end
        for _,row in ipairs(foodFields) do
            if row[2]~='List' then
                for j=3,#row do
                    local col=row[j]
                    if not v[col[3]] then return false end
                    if row[2]=='Flag' then assert(type(self[col[1]])=='boolean','invalid food state')
                    else finite(self[col[1]]) end
                end
            end
        end
    end
    v:setCondition(self.condition)
    if v:IsDrainable() then v:setCurrentUses(math.floor(v:getMaxUses()*self.usedDelta)) end
    if self.isFluidContainer then
        vessel:setCapacity(self.fluidContainer:getCapacity())
        vessel:copyFluidsFrom(self.fluidContainer)
    end
    v:setItemHeat(self.heat)
    if self.isFood then
        v:setHeat(self.heat)
        for _,row in ipairs(foodFields) do
            if row[2]~='List' then
                for j=3,#row do
                    local column=row[j]
                    v[column[3]](v,self[column[1]])
                end
            end
        end
        v:setName(self.name)
        v.extraItems=extras
        v:setSpices(spices)
        v:setFertilizedTime(self.fertilizedTime)
        v:setActualWeight(self.actualWeight)
    end
    v:setWet(self.isWet)
    if self.isWet then v:setWetCooldown(self.wetCooldown) end
    return true
end
function stats:processClient(connection)
    local v=lookup(self.containerId,self.id,true)
    return v~=nil and self:applyItemStats(v)
end
function stats:processServer(kind,view)
    local ref=self.containerId
    local actor=ref.player:getPlayer()
    if not api.isPreviewPlayer(actor) or not api.soundConnectionIndex(view) or not view:isReady()
        or view:getPlayerAt(actor:getIndex())~=actor or actor:getCell()~=ref.cell then return false end
    local v=lookup(ref,self.id,false)
    if not v or v:getOutermostContainer()~=actor:getInventory() then return false end
    local image=api.itemBuffer()
    self:write(image)
    if not self:applyItemStats(v) then return false end
    deliver(ref.cell,nil,actor:getX(),actor:getY(),'ItemStats',image:flip(),view)
    return true
end
local floorContainer=ItemContainer.new('floor',nil,nil)
local function publishStats(item)
    local inv=item:getContainer()
    if not inv then
        local sq=dropSquare(item)
        if not sq then return end
        floorContainer:setSourceGrid(sq)
        inv=floorContainer
    end
    local frame=stats.new()
    frame:setData(inv,item)
    local b=api.itemBuffer()
    frame:write(b)
    b:flip()
    local ref=frame.containerId
    deliver(ref.cell,ref.player:getPlayer(),ref.x,ref.y,'ItemStats',b)
    return b:asReadOnlyBuffer()
end
function GameServer.sendItemStats(item)
    if not isServer() or not api.editablePreview(item) then return end
    local ok,image=api.protectedCall(publishStats,item)
    if ok then return image end
end
ItemStatsPacket=stats
local function readPlayer(b,view,asClient)
    local field=ConnectionPlayer.new()
    if not asClient then field:parse(b,view) return field end
    local id=b:getShort()
    field:setId(id)
    if id>=0 and api.soundConnectionIndex(view) then
        for i=0,3 do
            local actor=view:getPlayerAt(i)
            if api.isPreviewPlayer(actor) and actor:getOnlineID()==id then field:setPlayer(actor) break end
        end
    end
    return field
end
local function sender(actor,view)
    if not api.isPreviewPlayer(actor) or not api.soundConnectionIndex(view) or not view:isReady() then return false end
    local index=actor:getIndex()
    return index>=0 and index<4 and view:getPlayerAt(index)==actor
end
-- The meal message carries a nutrition snapshot and the sized food as
-- it was before eating. Delivery invokes the on-eat callback once. The
-- inventory transaction owns consumption and any replacement item.
do
    local packet,rows={},setmetatable({},{__mode='k'})
    local mt={__index=packet,__metatable=false}
    local function percentage(value)
        return type(value)=='number' and value>=0 and value<100
    end
    local function resolve(field,food)
        local actor=field:getPlayer()
        if not api.isPreviewPlayer(actor) or not field:isConsistent() or field:getId()~=actor:getOnlineID()
            or not food or not api.editablePreview(food) or not food:IsFood() then return end
        local inv=actor:getInventory()
        local held=bySavedId(inv,api.savedPreviewId(food),false)
        if not held or not api.ownedPreviewFood(actor,held) or held:getFullType()~=food:getFullType()
            or held:getCurrentUses()~=food:getCurrentUses() or held:getOnEat()~=food:getOnEat() then return end
        return held
    end
    function packet.new()
        local self=setmetatable({},mt)
        rows[self]={player=ConnectionPlayer.new()}
        return self
    end
    function packet:set(actor,food,value)
        assert(api.isPreviewPlayer(actor) and api.ownedPreviewFood(actor,food)
            and type(value)=='number' and math.abs(value)<=3.4028234663852886e38,'invalid meal assignment')
        local field=ConnectionPlayer.new()
        field:set(actor)
        rows[self]={player=field,food=food,held=food,value=value}
    end
    function packet:setData(...)
        if select('#',...)~=3 then return false end
        self:set(...)
        return true
    end
    function packet:write(output)
        local row=assert(rows[self],'unknown meal message')
        local actor=row.player:getPlayer()
        assert(row.held and resolve(row.player,row.food)==row.held,'stale meal source')
        local b=api.itemBuffer()
        row.player:write(b)
        b:putFloat(row.value)
        local nutrition=row.nutrition or api.previewPlayerNutrition(actor)
        nutrition:save(b)
        row.food:saveWithSize(b,false)
        local dst=output.bb or output
        dst:put(b:flip())
    end
    function packet:parse(input,view,asClient)
        local src=input.bb or input
        local b=api.bufferCursor(src)
        local field=readPlayer(b,view,asClient)
        local value=b:getFloat()
        local nutrition=Nutrition.new()
        nutrition:load(b)
        local food=InventoryItem.loadItem(b,251,true)
        local held=resolve(field,food)
        src:position(b:position())
        rows[self]={player=field,value=value,nutrition=nutrition,food=food,held=held,
            origin=view,asClient=asClient==true}
    end
    function packet:isConsistent(view)
        local row=rows[self]
        if not row or row.used or not row.held or not percentage(row.value) then return false end
        local actor=row.player:getPlayer()
        if row.origin and view and row.origin~=view then return false end
        return (not view or row.asClient or sender(actor,view)) and resolve(row.player,row.food)==row.held
    end
    local function dispatch(self,view)
        if not self:isConsistent(view) then return false end
        local row=rows[self]
        local actor=row.player:getPlayer()
        local target=api.previewPlayerNutrition(actor)
        if not target then return false end
        row.used=true
        if row.nutrition then
            local snapshot=api.entityBuffer(20)
            row.nutrition:save(snapshot)
            target:load(snapshot:flip())
        end
        return actor:EatOnClient(row.held,row.value)
    end
    function packet:processClient(view) return dispatch(self,view) end
    function packet:processServer(kind,view)
        local row=rows[self]
        if not row or row.asClient or not sender(row.player:getPlayer(),view) then return false end
        return dispatch(self,view)
    end
    EatFoodPacket=packet
end
-- Keep the radio route in the detached connection domain. A source
-- connection can update only slot zero of its own current session.
do
    local routes=setmetatable({},{__mode='k'})
    function api.previewRadioRoute(view)
        local r=routes[view]
        if r and api.privateRoleConnection(view) and view:getPlayerAt(0)==r.actor
            and r.actor:getOnlineID()==r.id and view:getConnectedGUID()==r.guid then
            return r.all,r.count,r.channels:asReadOnlyBuffer()
        end
    end
    function GameServer.receiveSyncRadioData(input,view,packetType)
        if not api.privateRoleConnection(view) then return false end
        local actor=view:getPlayerAt(0)
        if not sender(actor,view) or actor:getIndex()~=0 or not api.scratchCell(actor:getCell()) then return false end
        local id=actor:getOnlineID()
        local src=input.bb or input
        local b=api.bufferCursor(src)
        if id<0 or id>32767 or b:remaining()<5 then return false end
        local all,count=b:get(),b:getInt()
        if (all~=0 and all~=1) or count<0 or count>32767 or 4*count>b:remaining() then return false end
        local image=api.entityBuffer(7+4*count)
        image:putShort(id) image:put(all) image:putInt(count)
        for i=1,count do image:putInt(b:getInt()) end
        image:flip()
        local channels=image:asReadOnlyBuffer()
        channels:position(7)
        src:position(b:position())
        routes[view]={actor=actor,id=id,guid=view:getConnectedGUID(),all=all==1,count=count,channels=channels}
        deliver(actor:getCell(),nil,nil,nil,'SyncRadioData',image,view,nil,nil,true)
        return true
    end
end

local function queuePacket(packet,name,ref)
    local image=api.itemBuffer()
    packet:write(image)
    image:flip()
    local recipient=ref.player:getPlayer()
    return function()
        local inv=ref:getContainer()
        ref:findObject()
        if inv and ref:getContainer()==inv then
            deliver(ref.cell,recipient,ref.x,ref.y,name,image)
            return image:asReadOnlyBuffer()
        end
    end
end
local function address(ref)
    local original=ref:getContainer()
    ref:findObject()
    if original and api.isScratchContainer(original) and ref:getContainer()==original then return original end
end
local function refreshPart(ref,inv)
    local part=ref:getPart()
    if part then part:setContainerContentAmount(inv:getCapacityWeight()) end
end
local function writeIds(b,ids)
    assert(ids:size()<=4096,'too many inventory changes')
    b:putShort(ids:size())
    for i=0,ids:size()-1 do b:putInt(ids:get(i)) end
end
local function readIds(b)
    local n,ids=b:getShort(),ArrayList.new()
    assert(n>=0 and n<=4096 and n*4<=b:remaining(),'invalid inventory changes')
    for i=1,n do ids:add(b:getInt()) end
    return ids
end
local function canRemove(v)
    return api.editablePreview(v) and not api.inResource(v) and not v:getWorldItem()
        and not (api.nestEgg and api.nestEgg(v)) and (not v:IsInventoryContainer() or v:isEmpty())
end
local contested={}
function contested.new() return setmetatable({ids=ArrayList.new()},{__index=contested,__metatable=false}) end
function contested:setData(ids) self.ids:clear() self.ids:addAll(ids) end
function contested:write(out)
    local b=api.entityBuffer(16386)
    writeIds(b,self.ids)
    out:put(b:flip())
end
function contested:parse(input,view)
    local b=api.bufferCursor(input)
    local ids=readIds(b)
    input:position(b:position())
    self.ids=ids
end
function contested:processClient(view)
    for j=0,self.ids:size()-1 do
        for i=0,3 do
            local actor=IsoPlayer.getPlayer(i)
            if sender(actor,view) and not actor:isDead() then
                local inv=actor:getInventory()
                local item=bySavedId(inv,self.ids:get(j),true)
                if item and canRemove(item) then inv:removeItemWithIDRecurse(item:getID()) end
            end
        end
    end
end
local removed,deleted=ArrayList.new(),ArrayList.new()
local removal={}
local function makeRemoval(cell,kind)
    return setmetatable({containerId=ID.new(cell),ids=ArrayList.new()},{__index=kind,__metatable=false})
end
local deletion=setmetatable({},{__index=removal,__metatable=false})
function removal.new(cell) return makeRemoval(cell,removal) end
function deletion.new(cell) return makeRemoval(cell,deletion) end
function removal:getAlreadyRemoved() return removed end
function deletion:getAlreadyRemoved() return deleted end
function removal:isInventory()
    local k=self.containerId.containerType
    return k==K.PlayerInventory or k==K.InventoryContainer
end
function removal:getPlayer() return self.containerId.player:getPlayer() end
function removal:getX() return self.containerId.x end
function removal:getY() return self.containerId.y end
function removal:setData(inv,values)
    local ref=bindLocation(ID.new(self.containerId.cell),inv)
    local ids=ArrayList.new()
    local function add(v)
        assert(api.editablePreview(v) and v:getContainer()==inv and inv:getItems():contains(v),'stale item removal')
        ids:add(api.savedPreviewId(v))
    end
    if api.editablePreview(values) then add(values)
    else for i=0,values:size()-1 do add(values:get(i)) end end
    self.containerId,self.ids=ref,ids
end
function removal:write(out)
    local b=api.entityBuffer(17416)
    self.containerId:write(b)
    writeIds(b,self.ids)
    out:put(b:flip())
end
function removal:parse(input,view,asClient)
    local b,ref=api.bufferCursor(input),ID.new(self.containerId.cell)
    ref:parse(b,view,asClient)
    local ids=readIds(b)
    input:position(b:position())
    self.containerId,self.ids=ref,ids
end
local function removeMembers(packet,inv,missing)
    local changes,seen={},{}
    for i=0,packet.ids:size()-1 do
        local id=packet.ids:get(i)
        local v=bySavedId(inv,id,false)
        if not v or seen[id] then
            if missing then missing:add(id) end
        elseif not canRemove(v) then return false
        else changes[#changes+1]=v seen[id]=true end
    end
    for _,v in ipairs(changes) do inv:removeItemWithID(v:getID()) end
    if not packet.ids:isEmpty() then inv:setExplored(true) end
    return true
end
function removal:processClient(view)
    local inv=address(self.containerId)
    if not inv or not removeMembers(self,inv) then return false end
    refreshPart(self.containerId,inv)
    return true
end
function removal:processServer(kind,view)
    local ref=self.containerId
    local role=api.soundConnectionIndex(view) and view:isReady() and view:getRole()
    local capability=api.enumClass('zombie.characters.Capability')
    if not role or not role:hasCapability(capability.EditItem) or not role:hasCapability(capability.AddItem) then return false end
    local actor=self:getPlayer()
    if not actor then
        for i=0,3 do
            local v=view:getPlayerAt(i)
            if sender(v,view) and v:getCell()==ref.cell then actor=v break end
        end
    end
    if not sender(actor,view) or actor:getCell()~=ref.cell or not self:isInventory() and not view:isRelevantTo(ref.x,ref.y) then
        return false
    end
    local inv=address(ref)
    if not inv then return false end
    local image=api.entityBuffer(17416)
    self:write(image)
    local missing=self:getAlreadyRemoved()
    missing:clear()
    if not removeMembers(self,inv,missing) then missing:clear() return false end
    inv:setExplored(true)
    inv:setHasBeenLooted(true)
    deliver(ref.cell,nil,ref.x,ref.y,'RemoveInventoryItemFromContainer',image:flip(),view)
    if not missing:isEmpty() then
        local reply=contested.new()
        reply:setData(missing)
        missing:clear()
        local out=api.entityBuffer(16386)
        reply:write(out)
        deliver(ref.cell,actor,0,0,'RemoveContestedItemsFromInventory',out:flip(),nil,view)
    end
    return true
end
local member={}
function member.new() return setmetatable({id=-1},{__index=member,__metatable=false}) end
function member:setID(id) self.id=(id+32768)%65536-32768 end
function member:getID() return self.id end
function member:set(v)
    assert(not v or api.editablePreview(v),'detached player item required')
    self:setID(v and v:getRegistry_id() or -1)
    self.item=v
end
function member:getItem() return self.item end
function member:isConsistent(view) return self.id~=-1 and self.item~=nil end
function member:write(out)
    local b=api.itemBuffer()
    b:putBoolean(self.item~=nil)
    if self.item then self.item:save(b,false) end
    out:put(b:flip())
end
function member:parse(input,view)
    local b=api.bufferCursor(input)
    local item=flag(b) and api.readInventoryMembers(b,1):get(0) or nil
    self:set(item)
    input:position(b:position())
end
local replace={}
function replace.new(cell)
    return setmetatable({containerId=ID.new(cell),oldItemId=0,item=member.new()},{__index=replace,__metatable=false})
end
function replace:getX() return self.containerId.x end
function replace:getY() return self.containerId.y end
function replace:setData(inv,old,new)
    local ref=bindLocation(ID.new(self.containerId.cell),inv)
    assert(api.editablePreview(old) and old:getContainer()==inv and inv:getItems():contains(old),'stale old item')
    assert(api.editablePreview(new) and new~=old and (not new:getContainer() or new:getContainer()==inv)
        and not new:getWorldItem(),'replacement item unavailable')
    self.item:set(new)
    self.oldItemId,self.containerId=api.savedPreviewId(old),ref
    decoded[self]=nil
end
function replace:write(out)
    local b=api.itemBuffer()
    self.containerId:write(b)
    b:putInt(self.oldItemId)
    self.item:write(b)
    out:put(b:flip())
end
function replace:parse(input,view)
    local b,ref,value=api.bufferCursor(input),ID.new(self.containerId.cell),member.new()
    ref:parse(b,view,true)
    local id=b:getInt()
    value:parse(b,view)
    assert(value:isConsistent(view),'missing replacement item')
    input:position(b:position())
    self.containerId,self.oldItemId,self.item=ref,id,value
    decoded[self]={ref,id,value:getItem()}
end
function replace:processClient(view)
    local guard=decoded[self]
    local ref,new=self.containerId,self.item:getItem()
    if not guard or guard[1]~=ref or guard[2]~=self.oldItemId or guard[3]~=new then return false end
    local inv=address(ref)
    local old=inv and bySavedId(inv,self.oldItemId,false)
    if not old or not canRemove(old) then return false end
    local list=ArrayList.new()
    list:add(new)
    local commit=api.stageContainerAppend(inv,list,old)
    decoded[self]=nil
    commit()
    refreshPart(ref,inv)
    for i=0,3 do
        local player=IsoPlayer.getPlayer(i)
        if api.isPreviewPlayer(player) and player:getCell()==ref.cell then
            ActionManager.getInstance():replaceObjectInQueuedActions(player,old,new)
        end
    end
    return true
end
-- The three inventory-management requests only resolve players belonging
-- to the same private simulation as the connected inspector. All affected
-- owners, saved ids and reply images are resolved before removal begins.
do
    local capability=api.enumClass('zombie.characters.Capability')
    local function author(view,add)
        if not isServer() or not api.privateRoleConnection(view) then return end
        local user=api.inspectionPlayer(view)
        local role=view:getRole()
        if user and role and role:hasCapability(capability.EditItem)
            and (not add or role:hasCapability(capability.AddItem)) then return user end
    end
    local function find(cell,id)
        if id<0 then return end
        local match,duplicate
        api.eachPreviewPlayer(cell,function(actor)
            if actor:getOnlineID()==id then
                duplicate=duplicate or match~=nil
                match=actor
            end
        end)
        if not duplicate and match and not match:isDead() and api.canReplaceAppearance(match) then return match end
    end
    local function packetImage(p)
        local b=api.itemBuffer()
        p:write(b)
        return b:flip()
    end
    local function announcement(owner,inv,old,new,erase)
        local cell=owner:getCell()
        local p,name
        if new then p,name=replace.new(cell),'ReplaceInventoryItemInContainer'
        elseif erase then p,name=deletion.new(cell),'SyncItemDelete'
        else p,name=removal.new(cell),'RemoveInventoryItemFromContainer' end
        p:setData(inv,old,new)
        local image=packetImage(p)
        return function()
            if erase or new then deliver(cell,nil,nil,nil,name,image,nil,nil,nil,true)
            else deliver(cell,owner,0,0,name,image) end
        end
    end
    local function destination(actor,v)
        local inv=actor:getInventory()
        if not inv:hasRoomFor(actor,v) or inv:getItems():size()>=4096 then return end
        local p=additions.new(actor:getCell())
        bindLocation(p.containerId,inv)
        p.items:add(v)
        local image=packetImage(p)
        return function() deliver(actor:getCell(),actor,0,0,'AddInventoryItemToContainer',image) end
    end
    local function available(owner,inv,v)
        if not v or not canRemove(v) or v.usingPlayer or v.animal or not api.mayResetPreview(v)
            or v:getContainer()~=inv or v:getOutermostContainer()~=owner:getInventory()
            or not inv:isRemoveItemAllowed(v) or not api.supportedItemFields(v)
            or v.OnBeforeRemoveFromContainer and v.OnBeforeRemoveFromContainer~=api.previewFoodMove then return false end
        return bySavedId(owner:getInventory(),api.savedPreviewId(v),true)==v
    end
    local function removeItem(b,view,user)
        local id,target=b:getInt(),b:getShort()
        if b:remaining()~=0 then return end
        local actor=find(user:getCell(),target)
        if not actor then return end
        local inv=actor:getInventory()
        local v=bySavedId(inv,id,false)
        if not available(actor,inv,v) then return end
        local notify=announcement(actor,inv,v)
        local remove=api.stageInspectorMove(actor,inv,v)
        if not remove then return end
        return function()
            if not remove() then return false end
            notify()
            return true
        end
    end
    local function updateItem(b,view,user)
        local actor=find(user:getCell(),b:getShort())
        if not actor then return end
        local v=InventoryItem.loadItem(b,251,true)
        if b:remaining()~=0 or not v or not api.supportedItemFields(v) or not canRemove(v)
            or v.animal or v:getContainer() then return end
        local old=bySavedId(actor:getInventory(),api.savedPreviewId(v),true)
        local inv=old and old:getContainer()
        if not old or old:getFullType()~=v:getFullType() or not available(actor,inv,old)
            or not inv:isItemAllowed(v) then return end
        local delta=v:getUnequippedWeight()-old:getUnequippedWeight()
        if not (delta<=0 or inv:hasRoomFor(actor,delta)) then return end
        local notify=announcement(actor,inv,old,v)
        local list=ArrayList.new()
        list:add(v)
        local commit=api.stageContainerAppend(inv,list,old)
        return function()
            commit()
            notify()
            ActionManager.getInstance():replaceObjectInQueuedActions(actor,old,v)
            return true
        end
    end
    local function requestItem(b,view,user)
        local name,id
        if flag(b) then name=b:getUTF() else id=b:getInt() end
        local caller,target=b:getShort(),b:getShort()
        if b:remaining()~=0 or caller==target then return end
        local receiver=find(user:getCell(),caller)
        local actor=find(user:getCell(),target)
        if not receiver or not actor or not sender(receiver,view) then return end
        local root,into=actor:getInventory(),receiver:getInventory()
        local old,v
        if name then
            if #name>128 or not name:match('^Base%.[%w_]+$') then return end
            local members=api.containerMembers(root)
            for i=0,members:size()-1 do
                local item=members:get(i)
                if item:getFullType()==name then old=item break end
            end
            if not available(actor,root,old) then return end
            v=InventoryItemFactory.CreateItem(name)
            if not v or not api.supportedItemFields(v) or v:getFullType()~=name or not canRemove(v)
                or not api.mayResetPreview(v) or v:getContainer() then return end
        else
            old=bySavedId(root,id,true)
            v=old
        end
        local inv=old and old:getContainer()
        if not available(actor,inv,old) then return end
        local receive=destination(receiver,v)
        if not receive then return end
        local notify=announcement(actor,inv,old,nil,name~=nil)
        local move=api.stageInspectorMove(actor,inv,old,receiver,into,v)
        if not move then return end
        return function()
            if not move() then return false end
            receive()
            notify()
            return true
        end
    end
    local function receiver(prepare,add)
        return function(input,view,packetType)
            local actor=author(view,add)
            if not actor then return false end
            local src=input.bb or input
            local b=api.bufferCursor(src)
            local ok,commit=api.protectedCall(prepare,b,view,actor)
            if not ok or not commit or author(view,add)~=actor or not commit() then return false end
            src:position(b:position())
            return true
        end
    end
    GameServer.receiveInvMngRemoveItem=receiver(removeItem,false)
    GameServer.receiveInvMngUpdateItem=receiver(updateItem,false)
    GameServer.receiveInvMngReqItem=receiver(requestItem,true)
end
local function prepareChange(inv,old,new)
    local packet,name
    if new then packet,name=replace.new(),'ReplaceInventoryItemInContainer'
    else packet,name=removal.new(),'RemoveInventoryItemFromContainer' end
    packet:setData(inv,old,new)
    return queuePacket(packet,name,packet.containerId)
end
function api.prepareInventoryChange(inv,old,new)
    if not isServer() or not api.isScratchContainer(inv) then return end
    local ok,publish=api.protectedCall(prepareChange,inv,old,new)
    if ok then return publish end
end
function GameServer.sendReplaceItemInContainer(inv,old,new)
    local finish=api.prepareInventoryChange(inv,old,new)
    if finish then return finish() end
end
function GameServer.sendRemoveItemFromContainer(inv,values)
    local finish=api.prepareInventoryChange(inv,values)
    if finish then return finish() end
end
GameServer.sendRemoveItemsFromContainer=GameServer.sendRemoveItemFromContainer
sendRemoveItemFromContainer=GameServer.sendRemoveItemFromContainer
sendRemoveItemsFromContainer=GameServer.sendRemoveItemsFromContainer
sendReplaceItemInContainer=GameServer.sendReplaceItemInContainer
RemoveInventoryItemFromContainerPacket,SyncItemDeletePacket=removal,deletion
ReplaceInventoryItemInContainerPacket,RemoveContestedItemsFromInventoryPacket=replace,contested
PlayerItem=member
local inventoryGrant={}
function inventoryGrant.new()
    return setmetatable({player=ConnectionPlayer.new(),items=ArrayList.new()},{__index=inventoryGrant,__metatable=false})
end
function inventoryGrant:set(actor,list)
    assert(api.isPreviewPlayer(actor) and list:size()<=4096,'invalid player addition')
    local values=ArrayList.new()
    values:addAll(list)
    self.player:set(actor)
    self.items=values
    decoded[self]=nil
end
inventoryGrant.setData=inventoryGrant.set
function inventoryGrant:write(out)
    local b=api.itemBuffer()
    self.player:write(b)
    b:putShort(self.items:size())
    for i=0,self.items:size()-1 do self.items:get(i):save(b,true) end
    out:put(b:flip())
end
function inventoryGrant:parse(input,view)
    local b=api.bufferCursor(input)
    local player=readPlayer(b,view,true)
    local list=api.readInventoryMembers(b,b:getShort())
    input:position(b:position())
    self.player,self.items=player,list
    decoded[self]={player:getPlayer(),list}
end
function inventoryGrant:processClient(view)
    local actor,guard=self.player:getPlayer(),decoded[self]
    if not guard or guard[1]~=actor or guard[2]~=self.items or not sender(actor,view) then return false end
    local inv=actor:getInventory()
    local explored=inv:isExplored()
    local commit=api.stageContainerAppend(inv,self.items)
    decoded[self]=nil
    local additions=commit()
    inv:setExplored(explored)
    for _,v in ipairs(additions) do ActionManager.getInstance():replaceObjectInQueuedActions(actor,nil,v) end
    return true
end
AddItemInInventoryPacket=inventoryGrant
local modData={}
function modData.new(cell)
    return setmetatable({containerId=ID.new(cell)},{__index=modData,__metatable=false})
end
function modData:setData(v)
    assert(api.editablePreview(v),'expected private inventory item')
    local inv=v:getContainer()
    self.containerId=bindLocation(ID.new(self.containerId.cell),inv)
    self.itemId=api.savedPreviewId(v)
    self.table=v:getModData()
end
function modData:write(out)
    local b=api.itemBuffer()
    self.containerId:write(b)
    b:putInt(self.itemId)
    api.saveModFields(b,self.table)
    out:put(b:flip())
end
function modData:parse(input,view)
    local b,ref=api.bufferCursor(input),ID.new(self.containerId.cell)
    ref:parse(b,view,true)
    local id=b:getInt()
    local item=lookup(ref,id,false)
    local fields=api.loadModFields(b)
    if item and api.editablePreview(item) and not api.inResource(item) then
        local target=item:getModData()
        for k in pairs(target) do target[k]=nil end
        for k,v in pairs(fields) do target[k]=v end
        fields=target
    end
    input:position(b:position())
    self.containerId,self.itemId,self.table=ref,id,fields
end
function syncItemModData(actor,v)
    if not isServer() or not api.isPreviewPlayer(actor) or not api.editablePreview(v) then return end
    local p=modData.new(actor:getCell())
    if not api.protectedCall(p.setData,p,v) then return end
    local image=api.itemBuffer()
    if not api.protectedCall(p.write,p,image) then return end
    image:flip()
    deliver(actor:getCell(),nil,math.modf(actor:getX()),math.modf(actor:getY()),'SyncItemModData',image)
    return image:asReadOnlyBuffer()
end
SyncItemModDataPacket=modData
do
-- Request images carry a connection slot and an existing root item ID.
-- Replies carry the entire item. Never import a client-specified item or
-- grant a slot to another player, including another split-screen player.
local class={}
local packetMT={__index=class,__metatable=false}
local packets=setmetatable({},{__mode='k'})
local function player(row)
    local actor=row.actor
    if not api.isPreviewPlayer(actor) or actor:getCell()~=row.cell or not api.scratchCell(row.cell)
        or row.object.objectType~=2 or row.object.objectId~=actor:getOnlineID()
        or Player.isInvalidOnlineId(row.object.objectId) then return end
    local match
    api.eachPreviewPlayer(row.cell,function(p)
        if p:getOnlineID()==row.object.objectId then
            if match~=nil then match=false else match=p end
        end
    end)
    if match~=actor then return end
    local group=actor:getAttachedLocationGroup()
    if group and group:getLocation(row.location) then return actor end
end
local function validate(row,view)
    local actor=player(row)
    if not actor or (row.view and row.view~=view) then return false end
    if view and not row.reply then
        if not sender(actor,view) then return false end
        local role=view:getRole()
        if not role or not role:hasCapability(api.enumClass('zombie.characters.Capability').LoginOnServer) then return false end
    end
    local ref=row.ref
    if ref.containerType==K.Undefined then return row.id==-1 and not row.item end
    if ref.containerType~=K.PlayerInventory or ref.player:getPlayer()~=actor then return false end
    local inv=actor:getInventory()
    if not api.isScratchContainer(inv) or inv:getParent()~=actor or address(ref)~=inv then return false end
    local v=row.item
    return api.editablePreview(v) and v:getContainer()==inv and bySavedId(inv,row.id,false)==v
        and not api.inResource(v) and not v:getWorldItem()
end
function class.new(cell)
    assert(not cell or api.scratchCell(cell),'private attachment cell required')
    local obj=setmetatable({},packetMT)
    packets[obj]={cell=cell}
    return obj
end
function class:setData(actor,location,v)
    local cell=packets[self].cell or actor:getCell()
    assert(api.isPreviewPlayer(actor) and api.scratchCell(cell),'private player required')
    local row={cell=cell,actor=actor,location=location,object=MovingObject.new(cell),ref=ID.new(cell),id=-1}
    row.object:set(actor)
    if v then
        assert(api.editablePreview(v) and v:getContainer()==actor:getInventory(),'private carried item required')
        row.ref:set(v:getContainer(),actor)
        row.id,row.item=api.savedPreviewId(v),v
    end
    assert(validate(row),'invalid attachment')
    packets[self]=row
end
local function encode(row,request)
    local b=api.itemBuffer()
    row.object:write(b)
    b:putUTF(row.location)
    if request then
        local ref=ID.new(row.cell)
        ref:copy(row.ref)
        if ref.containerType==K.PlayerInventory then ref.player:setId(row.actor:getIndex()) end
        ref:write(b)
        b:putInt(row.id)
    else
        b:putBoolean(row.item~=nil)
        if row.item then row.item:saveWithSize(b,false) end
    end
    return b:flip()
end
function class:write(out,request)
    local row=packets[self]
    assert(validate(row,row.view),'stale attachment')
    local b=out.bb or out
    b:put(encode(row,request==true))
end
function class:parse(input,view,asClient)
    local cell=packets[self].cell
    packets[self]={cell=cell}
    assert(api.soundConnectionIndex(view) and view:isReady(),'private connection required')
    if not cell then
        for i=0,3 do
            local actor=view:getPlayerAt(i)
            if api.isPreviewPlayer(actor) then cell=actor:getCell() break end
        end
    end
    assert(api.scratchCell(cell),'private player cell required')
    local src=input.bb or input
    local b=api.bufferCursor(src)
    local row={cell=cell,view=view,reply=asClient==true,object=MovingObject.new(cell),ref=ID.new(cell),id=-1}
    row.object:parse(b)
    row.location=b:getUTF()
    assert(row.object.objectType==2,'player attachment required')
    api.eachPreviewPlayer(cell,function(p)
        if p:getOnlineID()==row.object.objectId then
            assert(not row.actor,'ambiguous attachment player')
            row.actor=p
        end
    end)
    local actor=assert(player(row),'unknown attachment location or player')
    local inv=actor:getInventory()
    if row.reply then
        local flag=b:get()
        assert(flag==0 or flag==1,'invalid attachment presence flag')
        if flag==1 then
            local copy=assert(InventoryItem.loadItem(b,251),'unsupported attachment image')
            row.id=api.savedPreviewId(copy)
            row.item=bySavedId(inv,row.id,false)
            assert(row.item and row.item:getRegistry_id()==copy:getRegistry_id(),'attachment item mismatch')
            row.ref:set(inv,actor)
        end
    else
        assert(sender(actor,view),'unknown attachment sender')
        row.ref:parse(b,view)
        row.id=b:getInt()
        if row.ref.containerType==K.PlayerInventory then row.item=bySavedId(inv,row.id,false) end
    end
    assert(validate(row,view),'invalid attachment owner or item')
    src:position(b:position())
    packets[self]=row
end
function class:isConsistent(view)
    return validate(packets[self],view)
end
local function commit(row)
    row.used=true
    row.actor:setAttachedItem(row.location,row.item)
    return row.actor:getAttachedItem(row.location)==row.item
end
function class:processServer(kind,view)
    local row=packets[self]
    if row.used or row.reply or not view or row.view~=view or not validate(row,view) then return false end
    local image=encode(row,false)
    if not validate(row,view) or not commit(row) then return false end
    local sent={[view]=true}
    api.eachInventoryConnection(row.cell,function(target)
        if not sent[target] then
            sent[target]=true
            deliver(row.cell,nil,0,0,'GameCharacterAttachedItem',image,view,target)
        end
    end)
    return true
end
function class:processClient(view)
    local row=packets[self]
    if row.used or not row.reply or row.view~=view or not validate(row,view) then return false end
    if row.actor:isLocalPlayer() then row.used=true return true end
    return commit(row)
end
GameCharacterAttachedItemPacket=class
end
do
-- A custom label belongs to the container's parent. Only reciprocal,
-- cell-local references are allowed to carry a complete ModData image.
local labels={}
local labelMT={__index=labels,__metatable=false}
local function parent(inv)
    if not api.isScratchContainer(inv) or inv:getContainingItem() then return end
    local owner=inv:getParent()
    local sq=inv:getSourceGrid()
    if not owner or not api.scratchSquare(sq) then return end
    if api.fluidObjectSet[owner] then
        if not sq:getObjects():contains(owner) or not owner.getContainerIndex then return end
        local n=owner:getContainerIndex(inv)
        if n<0 or owner:getContainerByIndex(n)~=inv then return end
    elseif api.soundPreviewVehicle(owner,sq:getCell()) then
        local part=inv:getVehiclePart()
        if not part or part:getOwner()~=owner or part:getItemContainer()~=inv then return end
    elseif api.isPreviewBody(owner) or api.isPreviewAnimalBody(owner) then
        if not sq:getStaticMovingObjects():contains(owner) or owner:getContainer()~=inv then return end
    else return end
    if owner:getSquare()==sq and owner.getModData then return owner,sq end
end
function api.containerParentData(inv)
    local owner=parent(inv)
    if owner then return owner:getModData() end
end
local function resolve(ref)
    if not owned[ref] or not api.scratchCell(ref.cell) then return end
    local k=ref:getContainerType()
    if k~=K.ObjectContainer and k~=K.DeadBody and k~=K.Vehicle then return end
    local inv,obj=ref:getContainer(),ref:getObject()
    local owner,sq=parent(inv)
    if not owner or owner~=obj or sq:getCell()~=ref.cell then return end
    local check=ID.new(ref.cell)
    check:set(inv)
    if not check:equals(ref) then return end
    check:findObject()
    if check:getContainer()==inv and check:getObject()==owner then return owner,inv end
end
local function source(view,cell)
    if not api.soundConnectionIndex(view) or not view:isReady() then return end
    local role=view:getRole()
    if not role or not role:hasCapability(api.enumClass('zombie.characters.Capability').LoginOnServer) then return end
    local actor
    for i=0,3 do
        local candidate=view:getPlayerAt(i)
        if sender(candidate,view) and api.scratchCell(candidate:getCell())
            and (not cell or candidate:getCell()==cell) then
            if actor and actor:getCell()~=candidate:getCell() then return end
            actor=actor or candidate
        end
    end
    return actor
end
local function encode(ref,fields)
    local b=api.itemBuffer()
    ref:write(b)
    api.saveModFields(b,fields)
    return b:flip()
end
function labels.new(cell)
    return setmetatable({containerId=ID.new(cell)},labelMT)
end
function labels:set(inv)
    decoded[self]=nil
    assert(parent(inv),'missing private container owner')
    local ref=bindLocation(ID.new(self.containerId.cell),inv)
    ref:findObject()
    local owner=assert(resolve(ref),'ambiguous private container owner')
    self.containerId,self.table=ref,owner:getModData()
end
labels.setData=labels.set
function labels:isConsistent(view)
    local owner=resolve(self.containerId)
    return owner~=nil and owner:getModData()==self.table
end
function labels:write(out)
    assert(self:isConsistent(),'stale container metadata')
    local image=encode(self.containerId,self.table)
    local dest=out.bb or out
    dest:put(image)
end
function labels:parse(input,view)
    decoded[self]=nil
    local actor=assert(source(view,self.containerId.cell),'unowned metadata sender')
    local src=input.bb or input
    local b=api.bufferCursor(src)
    local ref=ID.new(actor:getCell())
    ref:parse(b,view)
    local owner,inv=resolve(ref)
    if not owner or not view:isRelevantTo(ref.x,ref.y) then return false end
    local fields=api.loadModFields(b)
    assert(b:remaining()==0,'trailing container metadata')
    local key=inv:getType()..'_customContainerName'
    assert(fields[key]==nil or type(fields[key])=='string','invalid container label')
    local target=owner:getModData()
    -- The label is the only container-owned field on a vehicle or corpse.
    -- Keep the surrounding entity state under its own codec.
    if ref.containerType~=K.ObjectContainer then
        local label=fields[key]
        fields={}
        for k,v in next,target do fields[k]=v end
        fields[key]=label
    end
    local image=encode(ref,fields)
    if resolve(ref)~=owner or owner:getModData()~=target or not sender(actor,view) then return false end
    for k in next,target do rawset(target,k,nil) end
    for k,v in next,fields do rawset(target,k,v) end
    src:position(b:position())
    self.containerId,self.table=ref,target
    decoded[self]={actor=actor,view=view,owner=owner,inv=inv,ref=ref,image=image}
    return true
end
local function publish(self,view,relay)
    local row=decoded[self]
    decoded[self]=nil
    local ref=self.containerId
    if not row or row.view~=view or row.ref~=ref or source(view,ref.cell)~=row.actor
        or not view:isRelevantTo(ref.x,ref.y) then return false end
    local owner,inv=resolve(ref)
    if owner~=row.owner or inv~=row.inv or owner:getModData()~=self.table then return false end
    local image=encode(ref,self.table)
    local a,offset,n=api.bufferRegion(image)
    local b,start,size=api.bufferRegion(row.image)
    if n~=size then return false end
    for i=1,n do if a[offset+i]~=b[start+i] then return false end end
    if relay then deliver(ref.cell,nil,ref.x,ref.y,'ReceiveContainerModData',image,view)
    else api.fire('OnContainerUpdate') end
    return true
end
function labels:processServer(kind,view) return publish(self,view,true) end
function labels:processClient(view) return publish(self,view,false) end
function api.renameContainer(inv,key,text)
    local owner,sq=parent(inv)
    if not owner then return false end
    local packet=labels.new(sq:getCell())
    packet:set(inv)
    local fields={}
    for k,v in next,packet.table do fields[k]=v end
    fields[key]=text
    local ref=packet.containerId
    local image=encode(ref,fields)
    assert(packet:isConsistent(),'stale custom-name owner')
    rawset(packet.table,key,text)
    if isServer() then deliver(ref.cell,nil,ref.x,ref.y,'ReceiveContainerModData',image) end
    return true
end
ReceiveContainerModDataPacket=labels
end
local activation={}
function activation.new()
    return setmetatable({player=ConnectionPlayer.new(),itemId=-1,activated=false,uses=0},{__index=activation,__metatable=false})
end
function activation:setData(actor,v)
    assert(api.isPreviewPlayer(actor) and api.editablePreview(v),'expected detached activation')
    self.player:set(actor)
    self.itemId,self.activated,self.uses=api.savedPreviewId(v),v:isActivated()==true,v:getCurrentUses()
end
function activation:write(out)
    local b=api.entityBuffer(11)
    self.player:write(b)
    b:putInt(self.itemId) b:putBoolean(self.activated) b:putInt(self.uses)
    out:put(b:flip())
end
function activation:parse(input,view,asClient)
    local b=api.bufferCursor(input)
    local player=readPlayer(b,view,asClient)
    local id,on,uses=b:getInt(),flag(b),b:getInt()
    input:position(b:position())
    self.player,self.itemId,self.activated,self.uses=player,id,on,uses
end
function activation:isRelevant(view)
    local actor=self.player:getPlayer()
    local sq=actor and actor:getSquare()
    return sq~=nil and view:isRelevantTo(sq:getX(),sq:getY())
end
local function eachEquipped(actor,visit)
    local first,second=actor:getPrimaryHandItem(),actor:getSecondaryHandItem()
    if first and visit(first) then return first end
    if second and visit(second) then return second end
    local slots=actor:getAttachedItems()
    for i=0,slots:size()-1 do
        local item=slots:getItemByIndex(i)
        if item and visit(item) then return item end
    end
end
function activation:getItem()
    local actor=self.player:getPlayer()
    if not api.isPreviewPlayer(actor) then return end
    if not isServer() and not actor:isLocalPlayer() then
        return eachEquipped(actor,function(v) return api.editablePreview(v) and api.savedPreviewId(v)==self.itemId end)
    end
    return bySavedId(actor:getInventory(),self.itemId,true)
end
function activation:isConsistent(view)
    if not self.player:isConsistent(view) then return false end
    local v=self:getItem()
    return v~=nil and v:canBeActivated()==true and not api.inResource(v) and self.uses>=0 and self.uses<=v:getMaxUses()
end
function activation:processServer(kind,view)
    local actor=self.player:getPlayer()
    if not sender(actor,view) or not self:isRelevant(view) or not self:isConsistent(view) then return false end
    local v=bySavedId(actor:getInventory(),self.itemId,false)
    if not v then return false end
    local image=api.entityBuffer(11)
    self:write(image)
    v:setActivated(self.activated)
    v:setCurrentUses(self.uses)
    deliver(actor:getCell(),nil,actor:getX(),actor:getY(),'SyncItemActivated',image:flip())
    return true
end
function activation:processClient(view)
    if not self:isConsistent(view) then return false end
    local v=self:getItem()
    if v:isActivated()~=self.activated then
        v:setActivated(self.activated)
        v:playActivateDeactivateSound()
    end
    v:setCurrentUses(self.uses)
    return true
end
local function sendActivation(actor,v,target)
    if not api.isPreviewPlayer(actor) or not api.editablePreview(v) then return end
    local packet=activation.new()
    packet:setData(actor,v)
    local image=api.entityBuffer(11)
    packet:write(image)
    image:flip()
    deliver(actor:getCell(),not target and actor or nil,actor:getX(),actor:getY(),'SyncItemActivated',image,nil,target)
    return image:asReadOnlyBuffer()
end
function syncItemActivated(actor,v)
    if isServer() then return sendActivation(actor,v) end
end
function GameServer.syncActivatedItem(actor,v,target)
    if target and v and v:isActivated() then return sendActivation(actor,v,target) end
end
function GameServer.syncActivatedItems(actor,target)
    if api.isPreviewPlayer(actor) then
        eachEquipped(actor,function(v) GameServer.syncActivatedItem(actor,v,target) end)
    end
end
SyncItemActivatedPacket=activation
do
local sync={}
local partBits={'BasicPatch','DenimPatch','LeatherPatch','Hole','Dirt','Blood'}
local function garment(v) return v.family=='clothing' or v.family=='alarmclockclothing' end
local function newFields(cell)
    return {player=ConnectionPlayer.new(),containerId=ID.new(cell),wetness=0,dirtyness=0,bloodLevel=0,
        isCustomColor=false,color=Color.new(1,1,1,1),hungChange=0,actualWeight=0,alreadyReadPages=0,patches={}}
end
function sync.new(cell) return setmetatable(newFields(cell),{__index=sync,__metatable=false}) end
local relative=setmetatable({},{__mode='k'})
local function relativeLocation(v)
    if not api.supportedItemFields(v) or api.inResource(v) then return end
    local outer=v:getOutermostContainer()
    if not api.isScratchContainer(outer) then return end
    local source=outer:getSourceGrid() or outer:getParent()
    if not source then return end
    local sq=api.scratchSquare(source) and source or source.getSquare and source:getSquare()
    if not api.scratchSquare(sq) then return end
    return sq:getCell(),math.modf(source:getX()),(math.modf(source:getY()))
end
function sync:setData(actor,v)
    relative[self]=nil
    local cell
    if actor==nil then cell=assert(relativeLocation(v),'missing item location')
    else
        assert(api.isPreviewPlayer(actor) and api.supportedItemFields(v) and not api.inResource(v)
            and v:getOutermostContainer()==actor:getInventory(),'expected owned detached item')
        cell=actor:getCell()
    end
    local p=newFields(cell)
    p.player:set(actor)
    bindLocation(p.containerId,v:getContainer())
    assert(bySavedId(v:getContainer(),api.savedPreviewId(v),false)==v,'ambiguous fields item')
    p.itemId,p.condition,p.uses=api.savedPreviewId(v),v:getCondition(),v:getCurrentUses()
    p.haveBeenRepaired,p.weight=v:getHaveBeenRepaired() or 1,v:getWeight()
    p.isFavorite,p.isCustomName,p.customName=v:isFavorite(),v:isCustomName(),v:getName()
    p.attachedSlot,p.attachedSlotType,p.attachedToModel=v:getAttachedSlot(),v:getAttachedSlotType(),v:getAttachedToModel()
    if garment(v) then
        p.wetness,p.dirtyness,p.bloodLevel=v:getWetness(),v:getDirtiness(),v:getBloodLevel()
        p.isCustomColor,p.color=v:isCustomColor(),v:getColor()
        p.itemVisual=v:getVisual()
        if v:getPatchesNumber()>0 then
            for i=0,BloodBodyPartType.MAX:index()-1 do
                local patch=v:getPatchType(BloodBodyPartType.FromIndex(i))
                if patch then p.patches[#p.patches+1]={partIndex=i,patch=patch} end
            end
        end
    end
    if v.food then p.hungChange,p.actualWeight=v:getHungChange(),v:getActualWeightUnmodded() end
    if v.book then p.alreadyReadPages,p.customPages=v:getAlreadyReadPages(),v:getCustomPages() end
    if v.family=='map' then p.mapItem=v end
    p.fluidContainer=v:getFluidContainer()
    p.hasFluidContainer=p.fluidContainer~=nil
    if v:hasModData() then p.moddata=v:getModData() end
    commitStats(self,p)
end
function sync:writeItemVisual(b)
    local visual=self.itemVisual
    b:putBoolean(visual~=nil)
    if not visual then return end
    for i=0,BloodBodyPartType.MAX:index()-1 do
        local part,flags=BloodBodyPartType.FromIndex(i),0
        for k,key in ipairs(partBits) do
            if visual['get'..key](visual,part)~=0 then flags=flags+2^(k-1) end
        end
        b:putByte(flags)
        if flags%32>=16 then b:putFloat(visual:getDirt(part)) end
        if flags>=32 then b:putFloat(visual:getBlood(part)) end
    end
end
function sync:readItemVisual(b)
    self.itemVisual=nil
    if not flag(b) then return end
    local visual=ItemVisual.new()
    for i=0,BloodBodyPartType.MAX:index()-1 do
        local part,flags=BloodBodyPartType.FromIndex(i),b:getByte()
        assert(flags>=0 and flags<=63,'invalid visual flags')
        for k,key in ipairs(partBits) do
            if math.floor(flags/2^(k-1))%2==1 then
                local set=visual['set'..key]
                if k<=4 then set(visual,part)
                else
                    local val=finite(b:getFloat())
                    assert(val>=0 and val<=1,'invalid visual intensity')
                    set(visual,part,val)
                end
            end
        end
    end
    self.itemVisual=visual
end
function sync:writePatches(b)
    assert(#self.patches<=BloodBodyPartType.MAX:index(),'too many patches')
    b:putByte(#self.patches)
    for _,entry in ipairs(self.patches) do
        local patch=entry.patch
        b:putByte(entry.partIndex) b:putByte(patch.tailorLvl)
        b:putByte(patch.fabricType) b:putBoolean(patch.hasHole)
    end
end
function sync:readPatches(b)
    local n,seen,rows=b:getByte(),{},{}
    assert(n>=0 and n<=BloodBodyPartType.MAX:index(),'invalid patch count')
    for i=1,n do
        local index,level,kind,hole=b:getByte(),b:getByte(),b:getByte(),flag(b)
        assert(index>=0 and index<BloodBodyPartType.MAX:index() and not seen[index]
            and level>=0 and level<=10,'invalid patch')
        rows[i]={partIndex=index,patch=ClothingPatch.new(level,kind,hole)}
        seen[index]=true
    end
    self.patches=rows
end
function sync:write(out)
    local b=api.itemBuffer()
    self.player:write(b)
    self.containerId:write(b)
    b:putInt(self.itemId) b:putInt(self.condition)
    b:putInt(0) b:putInt(-1) b:putInt(self.uses) b:putInt(0)
    b:putInt(self.haveBeenRepaired) b:putBoolean(false)
    b:putFloat(self.wetness) b:putFloat(self.dirtyness) b:putFloat(self.bloodLevel)
    b:putBoolean(self.isCustomColor) b:putInt(Color.colorToABGR(self.color))
    b:putFloat(self.hungChange) b:putFloat(self.actualWeight) b:putFloat(self.weight)
    b:putInt(self.alreadyReadPages)
    b:putBoolean(self.isCustomName)
    if self.isCustomName then b:putUTF(self.customName) end
    local n=self.customPages and self.customPages:size() or 0
    assert(n<=127,'too many custom pages')
    b:putByte(n)
    if n>0 then
        local it=self.customPages:values():iterator()
        while it:hasNext() do b:putUTF(it:next()) end
    end
    b:putInt(self.attachedSlot)
    b:putUTF(self.attachedSlotType or '') b:putUTF(self.attachedToModel or '')
    b:putBoolean(self.hasFluidContainer)
    if self.hasFluidContainer then
        api.checkFluidFrame(self.fluidContainer)
        self.fluidContainer:save(b)
    end
    b:putBoolean(self.moddata~=nil)
    if self.moddata then api.saveModFields(b,self.moddata) end
    b:putBoolean(self.isFavorite)
    self:writeItemVisual(b)
    self:writePatches(b)
    b:putBoolean(self.mapItem~=nil)
    if self.mapItem then api.writeMapItem(self.mapItem,b) end
    out:put(b:flip())
end
function sync:parse(input,view,asClient)
    local b,p=api.bufferCursor(input),newFields(self.containerId.cell)
    p.player=readPlayer(b,view,asClient)
    p.containerId:parse(b,view,asClient)
    p.itemId,p.condition=b:getInt(),b:getInt()
    assert(b:getInt()==0 and b:getInt()==-1,'unsupported extended condition')
    p.uses=b:getInt()
    assert(b:getInt()==0,'unsupported item extension')
    p.haveBeenRepaired=b:getInt()
    assert(not flag(b),'unsupported water state')
    p.wetness,p.dirtyness,p.bloodLevel=finite(b:getFloat()),finite(b:getFloat()),finite(b:getFloat())
    p.isCustomColor=flag(b)
    Color.abgrToColor(b:getInt(),p.color)
    p.hungChange,p.actualWeight,p.weight=finite(b:getFloat()),finite(b:getFloat()),finite(b:getFloat())
    p.alreadyReadPages=b:getInt()
    p.isCustomName=flag(b)
    if p.isCustomName then p.customName=b:getUTF() end
    local n=b:getByte()
    assert(n>=0 and b:remaining()>=2*n,'invalid page count')
    if n>0 then
        p.customPages=HashMap.new()
        for i=1,n do p.customPages:put(i,b:getUTF()) end
    end
    p.attachedSlot,p.attachedSlotType,p.attachedToModel=b:getInt(),b:getUTF(),b:getUTF()
    p.hasFluidContainer=flag(b)
    if p.hasFluidContainer then
        p.fluidContainer=FluidContainer.CreateContainer()
        p.fluidContainer:load(b,251)
        api.checkFluidFrame(p.fluidContainer)
    end
    if flag(b) then p.moddata=api.loadModFields(b) end
    p.isFavorite=flag(b)
    sync.readItemVisual(p,b)
    sync.readPatches(p,b)
    if flag(b) then
        p.applyMap=api.readMapItem(b)
        p.mapItem={entries=WorldMapSymbols.new()}
        p.applyMap(p.mapItem)
    end
    input:position(b:position())
    commitStats(self,p)
    relative[self]=asClient and p.player:getId()==-1 and api.privateRoleConnection(view) and view or nil
end
local function held(self)
    local v=lookup(self.containerId,self.itemId,false)
    if v and api.supportedItemFields(v) and not api.inResource(v) then return v end
end
function sync:isConsistent(view) return held(self)~=nil end
function sync:processModData()
    if not self.moddata then return end
    local v=held(self)
    if not v then return end
    local t=v:getModData()
    if t==self.moddata then return end
    for k in pairs(t) do t[k]=nil end
    for k,value in pairs(self.moddata) do t[k]=value end
end
function sync:processClothing(v)
    if not garment(v) or v~=held(self) then return end
    v:removeAllPatches()
    for _,row in ipairs(self.patches) do
        local patch=row.patch
        v:addPatchForSync(row.partIndex,patch.tailorLvl,patch.fabricType,patch.hasHole)
    end
    local visual=v:getVisual()
    if visual and self.itemVisual then
        visual:copyBlood(self.itemVisual)
        visual:copyDirt(self.itemVisual)
        visual:copyHoles(self.itemVisual)
        visual:copyPatches(self.itemVisual)
    end
end
function sync:setAlreadyReadPagesForCharacter(book)
    local owner=self.containerId:getContainer():getParent()
    if owner and owner.setAlreadyReadPages and api.isPreviewPlayer(owner) then
        owner:setAlreadyReadPages(book:getFullType(),self.alreadyReadPages)
    end
end
local function apply(self,view,server)
    local actor=self.player:getPlayer()
    local v=held(self)
    if not v then return false end
    if not server and not actor then
        if not view or relative[self]~=view or not api.privateRoleConnection(view)
            or self.player:getId()~=-1 or relativeLocation(v)~=self.containerId.cell then return false end
    elseif not api.isPreviewPlayer(actor) or server and not sender(actor,view)
        or v:getOutermostContainer()~=actor:getInventory() then return false end
    if self.condition<0 or self.condition>v:getConditionMax() or self.haveBeenRepaired<0
        or self.uses<0 or self.uses>v:getMaxUses() or self.actualWeight<0 or self.weight<0
        or self.alreadyReadPages<0 or self.customPages and not v.book
        or (not garment(v) and (self.itemVisual or #self.patches>0))
        or self.mapItem and (not v.entries or not self.applyMap or #v.entries+#self.mapItem.entries>8192)
        then return false end
    if self.hasFluidContainer then
        local vessel=v:getFluidContainer()
        if not vessel or not api.writableFluid(vessel) or self.fluidContainer==vessel then return false end
        api.checkFluidFrame(self.fluidContainer)
        local image=api.itemBuffer()
        self.fluidContainer:save(image)
        vessel:load(image:flip(),251)
    end
    if self.mapItem then
        local symbols=v:getSymbols()
        symbols:clearUserAnnotations()
        self.applyMap(v)
        symbols:invalidateLayout()
        self.applyMap=nil
    end
    v:setCondition(self.condition)
    v:setHaveBeenRepaired(self.haveBeenRepaired)
    v:setCustomName(self.isCustomName)
    v:setFavorite(self.isFavorite)
    if self.isCustomName then v:setName(self.customName) end
    if not server then
        v:setCurrentUses(self.uses)
        v:setWeight(self.weight)
        if garment(v) then
            v:setWetness(self.wetness)
            v:setDirtiness(self.dirtyness)
            v:setBloodLevel(self.bloodLevel)
            if self.isCustomColor then
                v:setColorRed(self.color.r)
                v:setColorGreen(self.color.g)
                v:setColorBlue(self.color.b)
                v:setColor(self.color)
                v:setCustomColor(true)
            end
        end
        if v.food then v:setHungChange(self.hungChange) v:setActualWeight(self.actualWeight) end
    end
    if v.book then
        v:setAlreadyReadPages(self.alreadyReadPages)
        v:setCustomPages(self.customPages)
        self:setAlreadyReadPagesForCharacter(v)
    end
    v:setAttachedSlot(self.attachedSlot)
    v:setAttachedSlotType(self.attachedSlotType)
    v:setAttachedToModel(self.attachedToModel)
    if not server then self:processModData() end
    self:processClothing(v)
    if server then
        local role=view:getRole()
        if garment(v) and v:getCondition()==v:getConditionMax() and role
            and role:hasCapability(api.enumClass('zombie.characters.Capability').EditItem) then v:fullyRestore() end
        self:processModData()
        local inv=self.containerId:getContainer()
        local sq=not inv:getParent() and inv:getSourceGrid()
        if sq and api.scratchSquare(sq) then
            local image=api.itemBuffer()
            self:write(image)
            deliver(actor:getCell(),nil,sq:getX(),sq:getY(),'SyncItemFields',image:flip(),view)
        end
    else
        if actor and actor.resetModelNextFrame then actor:resetModelNextFrame() end
        if v:IsInventoryContainer() then api.fire('OnContainerUpdate') end
    end
    return true
end
function sync:processServer(kind,view) return apply(self,view,true) end
function sync:processClient(view) return apply(self,view,false) end
function syncItemFields(actor,v)
    if not isServer() or not api.isPreviewPlayer(actor) then return end
    local packet=sync.new(actor:getCell())
    if not api.protectedCall(packet.setData,packet,actor,v) then return end
    local image=api.itemBuffer()
    if not api.protectedCall(packet.write,packet,image) then return end
    image:flip()
    deliver(actor:getCell(),actor,actor:getX(),actor:getY(),'SyncItemFields',image)
    return image:asReadOnlyBuffer()
end
api.syncPreviewFields=syncItemFields
function GameServer.sendSyncItemFields(v)
    if not isServer() or not v then return end
    local cell,x,y=relativeLocation(v)
    if not cell then return end
    local packet=sync.new(cell)
    if not api.protectedCall(packet.setData,packet,nil,v) then return end
    local image=api.itemBuffer()
    if not api.protectedCall(packet.write,packet,image) then return end
    image:flip()
    deliver(cell,nil,x,y,'SyncItemFields',image)
    return image:asReadOnlyBuffer()
end
SyncItemFieldsPacket=sync
end
"#;
const INSPECTION:&str=r#"
-- Only connected private inspectors can read actors in their own scratch
-- cell. The host player database and live roster do not participate.
local api=...
local packets=setmetatable({},{__mode='k'})
local class={}
local mt={__index=class,__metatable=false}
local function inspector(view)
    if not api.soundConnectionIndex(view) or not view:isReady() then return end
    local role=view:getRole()
    if not role or not role:hasCapability(api.enumClass('zombie.characters.Capability').InspectPlayerInventory) then return end
    local first
    for i=0,3 do
        local actor=view:getPlayerAt(i)
        if api.isPreviewPlayer(actor) and actor:getIndex()==i and api.scratchCell(actor:getCell()) then
if first and first:getCell()~=actor:getCell() then return end
first=first or actor
        end
    end
    return first
end
api.inspectionPlayer=inspector
local function find(row)
    local chosen,offline,duplicate
    api.eachPreviewPlayer(row.cell,function(actor)
        if not api.isPreviewPlayer(actor) or actor:getCell()~=row.cell then return end
        local id=actor:getOnlineID()
        if row.id>=0 and id==row.id then
if chosen then duplicate=true end
chosen=actor
        elseif id==-1 and actor:getUsername()==row.username then
if offline then duplicate=true end
offline=actor
        end
    end)
    local actor=chosen or offline
    if not duplicate and actor and actor:getUsername()==row.username then return actor end
end
local function request(id,username)
    assert(type(id)=='number' and id%1==0 and id>=-1 and id<=32767 and type(username)=='string'
        and #username>0 and #username<=256 and not username:find('%c'),'invalid inventory request')
    return {id=id,username=username}
end
function class.new()
    local p=setmetatable({},mt)
    packets[p]={}
    return p
end
function class:setData(id,name)
    if type(id)=='table' then id,name=id[1],id[2] end
    packets[self]=request(id,name)
end
local function read(b,view)
    local actor=assert(inspector(view),'inventory inspection unavailable')
    local row=request(b:getShort(),b:getUTF())
    row.view,row.actor,row.cell=view,actor,actor:getCell()
    return row
end
local function write(row,b)
    b:putShort(row.id)
    b:putUTF(row.username)
end
function class:parse(input,view)
    packets[self]={}
    local src=input.bb or input
    local b=api.bufferCursor(src)
    local row=read(b,view)
    assert(b:remaining()==0,'trailing inventory request')
    row.target=find(row)
    src:position(b:position())
    packets[self]=row
end
function class:write(out)
    local b=api.entityBuffer(260)
    write(assert(packets[self]),b)
    local dest=out.bb or out
    dest:put(b:flip())
end
local function tree(inv,state,depth)
    assert(depth<=32 and not state.seen[inv],'invalid inspection tree')
    state.seen[inv]=true
    local members=api.containerMembers(inv)
    state.size=state.size+members:size()
    assert(state.size<=4096,'inventory too large to inspect')
    local result={inv=inv,children={},members=members}
    for i=0,members:size()-1 do
        local v=members:get(i)
        assert(v:getContainer()==inv and not api.inResource(v),'invalid inspection owner')
        if v:IsInventoryContainer() then result.children[v]=tree(api.bagPocket(v),state,depth+1) end
    end
    return result
end
local function group(node)
    local old={}
    for i=0,node.members:size()-1 do
        local v=node.members:get(i)
        old[v]=v:getCount()
    end
    local grouped=node.inv:getItems4Admin()
    local entries=grouped:values():iterator()
    local rows={}
    while entries:hasNext() do
        local v=entries:next()
        rows[#rows+1]={value=v,count=v:getCount()}
    end
    -- A report must not turn aggregate display counts into stack counts.
    for v,n in pairs(old) do v:setCount(n) end
    return rows
end
local function sendInventoryPutItems(b,actor,node,rows,parent)
    local count=#rows
    for _,row in ipairs(rows) do
        local v=row.value
        assert(v:getContainer()==node.inv and api.editablePreview(v),'stale inventory report')
        local id=v:getID()
        b:putUTF(v:getModule())
        b:putUTF(v:getType())
        b:putLong(id)
        b:putLong(parent)
        b:putBoolean(actor:isEquipped(v)==true)
        local drain=v:IsDrainable()
        b:putFloat(drain and v:getCurrentUsesFloat() or v:getCondition())
        b:putInt(row.count)
        b:putUTF(drain and getText('IGUI_ItemCat_Drainable') or v:getCategory())
        b:putUTF(node.inv:getType())
        b:putBoolean(v:getWorker()=='inInv')
        local child=node.children[v]
        if child and not child.members:isEmpty() then
local nested=group(child)
-- The paired writer adds each immediate child group only.
count=count+#nested
sendInventoryPutItems(b,actor,child,nested,id)
        end
    end
    return count
end
local function sendInventory(b,actor)
    local root=actor:getInventory()
    assert(api.isScratchContainer(root) and root:getParent()==actor,'invalid private inventory root')
    local node=tree(root,{seen={},size=0},0)
    local at=b:position()
    b:putInt(0)
    b:putFloat(root:getCapacityWeight())
    b:putFloat(actor:getMaxWeight())
    local size=sendInventoryPutItems(b,actor,node,group(node),-1)
    b:putInt(at,size)
end
function class:processServer(kind,view)
    local row=packets[self]
    if not row or not view or row.view~=view or row.sent or not row.target
        or inspector(view)~=row.actor or row.actor:getCell()~=row.cell or find(row)~=row.target then return false end
    row.sent=true
    local image=api.itemBuffer()
    write(row,image)
    sendInventory(image,row.target)
    if inspector(view)~=row.actor or row.actor:getCell()~=row.cell or find(row)~=row.target then return false end
    api.deliverPreviewFrame(row.cell,row.actor,0,0,'PlayerInventory',image:flip(),nil,view)
    return true
end
local function readFlag(b)
    local n=b:get()
    assert(n==0 or n==1,'invalid inspection flag')
    return n==1
end
local function receiveSendInventory(b)
    local n=b:getInt()
    local report={capacityWeight=b:getFloat(),maxWeight=b:getFloat()}
    assert(n>=0 and n<=4096 and n*34<=b:remaining(),'invalid inspection size')
    for i=1,n do
        local entry={fullType=b:getUTF()..'.'..b:getUTF()}
        entry.itemId,entry.parrentId=b:getLong(),b:getLong()
        entry.hasParrent=entry.parrentId~=-1 and entry.parrentId~='-1'
        entry.isEquip=readFlag(b)
        entry.var=math.floor(b:getFloat()*100+0.5)/100
        entry.count=tostring(b:getInt())
        entry.cat,entry.container=b:getUTF(),b:getUTF()
        entry.inInv=readFlag(b)
        -- The two named weight entries are included in KahluaTable.size().
        report[i+2]=entry
    end
    return report
end
function class:parseClient(input,view)
    packets[self]={}
    local src=input.bb or input
    local b=api.bufferCursor(src)
    local row=read(b,view)
    local report=receiveSendInventory(b)
    src:position(b:position())
    row.sent=true
    packets[self]=row
    api.fire('MngInvReceiveItems',report)
end
PlayerInventoryPacket=class
function sendRequestInventory(id,username)
    local p,b=class.new(),api.entityBuffer(260)
    p:setData(id,username)
    p:write(b)
    return b:flip():asReadOnlyBuffer()
end
"#;
