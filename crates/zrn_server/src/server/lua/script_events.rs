use super::{ChunkMode,Lua,Table};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>(api.clone())
}

// Keep callback arrays stable. Native subscription checks hold references
// to several of them, including OnFillContainer and the XP notifications.
const METHODS:&str=r#"
local api=...
local handlers,fire,register=api.events,api.fire,api.registerEvent
local order,seen={},{}
local identities=setmetatable({},{__mode='k'})
local queue,pool={},{}
local running=false
local function record(name)
    assert(type(name)=='string' and #name>0 and #name<=256,'invalid event name')
    if not handlers[name] or not Events[name] then Events[name]=register(name) end
    local evt=Events[name]
    if not seen[evt] then
        evt.index,evt.name=#order,name
        order[#order+1]=evt
        seen[evt],identities[evt]=name,name
    end
    return evt
end
local function registerEvents(platform,environment)
    local target=Events
    if environment and environment~=_G then
        target={}
        environment.Events=target
    end
    for name in api.eventNames:gmatch('%S+') do target[name]=record(name) end
    for name in pairs(handlers) do if Events[name] then target[name]=record(name) end end
end
registerEvents(nil,_G)
local function recycle(row)
    for i=1,row.count do row[i]=nil end
    row.name,row.count,row.event=nil,nil,nil
    if #pool<64 then pool[#pool+1]=row end
end
local function clearQueued()
    for i=#queue,1,-1 do
        if queue[i] then recycle(queue[i]) end
        queue[i]=nil
    end
end
local function runPending()
    local cursor=1
    while cursor<=#queue do
        local row=queue[cursor]
        queue[cursor]=false
        if row and seen[row.event]==row.name then fire(row.name,unpack(row,1,row.count)) end
        if row then recycle(row) end
        cursor=cursor+1
    end
end
local function drain()
    if running or #queue==0 then return end
    running=true
    local ok,reason=api.protectedCall(runPending)
    clearQueued()
    running=false
    if not ok then error(reason) end
end
local function enqueue(event,...)
    if type(event)=='string' then event=record(event) end
    local name=assert(seen[event],'unknown queued event')
    if #handlers[name]==0 then return end
    local count=select('#',...)
    assert(count<=8 and #queue<4096,'event queue capacity exceeded')
    local row=table.remove(pool) or {}
    row.count,row.name,row.event=count,name,event
    for i=1,count do row[i]=select(i,...) end
    queue[#queue+1]=row
end
local manager={AddEvent=record,triggerEvent=fire,triggerEventUnique=fire,
    triggerEventGarbage=fire,QueueEvent=enqueue,RunQueuedEvents=drain,register=registerEvents}
LuaEventManager=manager
function manager.ResetCallbacks()
    for _,list in pairs(handlers) do for i=#list,1,-1 do list[i]=nil end end
end
function manager.Reset()
    assert(not running,'event registry is dispatching')
    manager.ResetCallbacks()
    clearQueued()
    for name in pairs(handlers) do Events[name]=nil end
    order,seen={},{}
end
function manager.getEvents(list,map)
    list:clear() map:clear()
    for name in pairs(handlers) do if Events[name] then record(name) end end
    for _,event in ipairs(order) do
        list:add(event)
        map:put(seen[event],event)
    end
end
function manager.setEvents(list,map)
    assert(not running and list:size()==map:size(),'inconsistent event snapshot')
    local restored,names,reverse={},{},{}
    for i=0,list:size()-1 do
        local event=list:get(i)
        local name=identities[event]
        assert(name and not names[name] and map:get(name)==event,'unrecognized event')
        restored[i+1],names[name],reverse[event]=event,event,name
    end
    for name,list in pairs(handlers) do
        if names[name]~=Events[name] then
            for i=#list,1,-1 do list[i]=nil end
        end
        Events[name]=names[name]
    end
    order,seen=restored,reverse
end
function api.callbackTarget(prototype)
    local prior=prototype
    if type(prototype)=='table' then
        -- Restrict callback replacement to this input's preloaded sources.
        if prototype.filename~='server.lua' and prototype.filename~='@server.lua'
            and not (api.operatorSource and api.operatorSource(prototype.filename)) then return end
        if type(prototype.name)~='string' then return end
        prior=api.scriptFunction(prototype.name)
    end
    if type(prior)=='function' then return prior end
end
function manager.reroute(prototype,replacement)
    assert(type(replacement)=='function','invalid event replacement')
    local prior=api.callbackTarget(prototype)
    if not prior then return end
    for name,list in pairs(handlers) do
        if Events[name] then
            for i,fn in ipairs(list) do if fn==prior then list[i]=replacement end end
        end
    end
end
api.queuedEvents=queue
api.tickCallbacks=handlers.OnTick
api.pausedCallbacks=handlers.OnTickEvenPaused
function api.dispatchTicks(first,count,paused)
    drain()
    if paused then fire('OnTickEvenPaused',first) end
    for i=0,count-1 do
        fire('OnTickEvenPaused',first+i)
        fire('OnTick',first+i)
    end
end
"#;
