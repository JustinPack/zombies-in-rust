use super::{ChunkMode,Lua,Table};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(QUERIES).set_mode(ChunkMode::Text).call::<()>(api.clone())
}

const QUERIES:&str=r#"
local api=...
local state=assert(api.enumClass('zombie.core.Transaction$TransactionState'))
local itemType=WorldDictionary.getItemTypeFromID
local manager={}
TransactionManager=manager
local list={}
local light=setmetatable({},{__mode='k'})
function manager.getLightweightData(player)
    if not light[player] then
        light[player]={lastItemFullType='',itemsCount=0,itemsLastTransactionTime=0}
    end
    return light[player]
end
function api.receiveItemList(sender,ids,session,custom)
    local inv=sender:getInventory()
    local items=ArrayList.new()
    for _,id in ipairs(ids) do
        local obj=inv:getItemById(id)
        if not obj or obj:getContainer()~=inv then return end
        items:add(obj)
    end
    api.fire('OnReceiveItemListNet',sender,items,nil,session,custom)
end
function api.refreshTransfers(rows)
    local nextList={}
    for _,player in pairs(api.onlineRoster) do
        local v=light[player]
        if v then v.lastItemFullType,v.itemsCount,v.itemsLastTransactionTime='',0,0 end
    end
    for _,row in ipairs(rows) do
        local player=api.onlineRoster[row.actor]
        if player then
            local v=manager.getLightweightData(player)
            v.lastItemFullType=row.last and itemType(row.last) or ''
            v.itemsCount,v.itemsLastTransactionTime=row.count,row.when
            for _,entry in ipairs(row) do
                nextList[#nextList+1]={id=entry[1],duration=entry[2],state=state.Accept}
            end
        end
    end
    list=nextList
end
local function byte(id) return (math.modf(id)+128)%256-128 end
-- A transaction id is a signed byte and may be reused by another peer.
-- Global status predicates quantify over every match, including an empty set.
local function all(id,wanted)
    local key=byte(id)
    for _,t in ipairs(list) do
        if t.id==key and t.state~=wanted then return false end
    end
    return true
end
function manager.isDone(id) return all(id,state.Done) end
function manager.isRejected(id) return all(id,state.Reject) end
function manager.getDuration(id)
    local key=byte(id)
    for _,t in ipairs(list) do if t.id==key then return t.duration end end
    return -1
end
function manager.getItemId(item,source)
    if item==nil or (source:getType()=='floor' and item:getWorldItem()~=nil) then return -1 end
    return item:getID()
end
-- The wire envelope is local to this VM. Decoding or changing one never
-- creates, finishes or cancels an action in the authoritative scheduler.
local action={}
local mt={__index=action,__metatable=false}
local nextID=0
GeneralAction={}
function GeneralAction.new()
    return setmetatable({player=ConnectionPlayer.new(),id=0,duration=0,startTime=0,endTime=0},mt)
end
function action:setTimeData()
    self.startTime=GameTime.getServerTimeMills()
    local duration=self.getDuration and self:getDuration() or 0
    self.duration=math.modf(duration)
    self.endTime=self.startTime+(self.duration<0 and 1800000 or self.duration)
end
function action:set(player)
    if nextID==0 then nextID=1 end
    self.player:set(player)
    self.state,self.id=state.Request,nextID
    nextID=byte(nextID+1)
    self:setTimeData()
end
function action:copyFrom(other)
    self.player:set(other.player:getPlayer())
    self.id,self.state=other.id,other.state
    if other.state==state.Accept then self.duration=other.duration end
end
function action:parse(reader,connection)
    local input=reader.bb or reader
    local cursor=api.bufferCursor(input)
    local id,stage=cursor:getByte(),cursor:getEnum(state)
    local actor=ConnectionPlayer.new()
    actor:parse(cursor,connection)
    local elapsed=self.duration
    if stage==state.Accept then elapsed=cursor:getLong() end
    input:position(cursor:position())
    self.id,self.state,self.player,self.duration=id,stage,actor,elapsed
end
function action:write(writer)
    local out=writer.bb or writer
    assert(self.state and out:remaining()>=(self.state==state.Accept and 12 or 4),'invalid timed action')
    out:putByte(self.id)
    out:putEnum(self.state)
    self.player:write(out)
    if self.state==state.Accept then out:putLong(self.duration) end
end
function action:setState(stage) self.state=stage end
function action:setDuration(ms) self.endTime=self.startTime+ms end
function action:isConsistent(connection) return self.player:isConsistent(connection) end
function action:getProgress()
    if self.endTime==self.startTime then return 1 end
    return (GameTime.getServerTimeMills()-self.startTime)/(self.endTime-self.startTime)
end

local actions,active={},{}
ActionManager=actions
function actions.getInstance() return actions end
function api.refreshActions(rows)
    local updated={}
    for _,row in ipairs(rows) do
        local actor=api.onlineRoster[row[1]]
        if actor then
            updated[#updated+1]={actor=actor,id=byte(row[2]),state=state.Accept,duration=row[3]}
        end
    end
    active=updated
end
local function belongs(row,player)
    return player~=nil and rawequal(row.actor,player) and rawequal(api.onlineRoster[player:getOnlineID()],player)
end
local function matches(row,player,key) return row.id==key and belongs(row,player) end
local function first(player,id)
    local key=byte(id)
    for _,row in ipairs(active) do if matches(row,player,key) then return row end end
end
function actions.getDuration(player,id)
    local row=first(player,id)
    return row and row.duration or -1
end
function actions.isLooped(player,id)
    local row=first(player,id)
    return row~=nil and row.duration==-1
end
local function allForPlayer(player,id,stage,empty)
    local key,result=byte(id),empty
    for _,row in ipairs(active) do
        if matches(row,player,key) then
            if row.state~=stage then return false end
            result=true
        end
    end
    return result
end
function actions.isRejected(player,id) return allForPlayer(player,id,state.Reject,true) end
function actions.isDone(player,id) return allForPlayer(player,id,state.Done,false) end
local function sameItem(a,b)
    return a~=nil and b~=nil and instanceof(a,'InventoryItem') and instanceof(b,'InventoryItem')
        and a:getID()==b:getID()
end
local function replace(queue,old,new)
    local pending,seen={queue},{}
    while #pending~=0 do
        local t=table.remove(pending)
        if not seen[t] then
            seen[t]=true
            for k,v in next,t do
                if old~=nil and rawequal(v,old) or old==nil and type(v)=='table' and sameItem(v,new) then
                    rawset(t,k,new)
                elseif type(v)=='table' and getmetatable(v)~=false and not seen[v] then
                    pending[#pending+1]=v
                end
            end
        end
    end
end
function actions:replaceObjectInQueuedActions(player,old,new)
    local queues=ISTimedActionQueue and rawget(ISTimedActionQueue,'queues')
    local current=queues and rawget(queues,player)
    local queue=current and rawget(current,'queue')
    if queue then replace(queue,old,new) end
end
-- Client-facing wait helpers do not poll a remote acknowledgement on a
-- dedicated server. The manager methods above expose the actual host view.
function isActionDone(player,id) return not isClient() or id==0 or actions.isDone(player,id) end
function isActionRejected(player,id) return not isClient() or id==0 or actions.isRejected(player,id) end
-- The dedicated side never starts a client transaction. Requests
-- are admitted by the authenticated packet 120 handler.
function createItemTransaction(player,items,src,dst)
    assert(not isClient(),'client transaction requested on dedicated server')
    return 0
end
function isItemTransactionDone(id) return not isClient() or id==0 or manager.isDone(id) end
function isItemTransactionRejected(id) return not isClient() or id==0 or manager.isRejected(id) end
function getActionDuration(player,id)
    if isClient() and id~=0 then return (math.modf(actions.getDuration(player,id)/20)) end
    return -1
end
function getItemTransactionDuration(id)
    if isClient() and id~=0 then return (math.modf(manager.getDuration(id)/20)) end
    return -1
end
"#;
