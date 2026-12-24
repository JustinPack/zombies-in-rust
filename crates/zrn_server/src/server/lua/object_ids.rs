use super::{Lua,Table,ChunkMode};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>(api.clone())
}

// These indexes belong to one script VM. They never allocate physical item
// numbers, connection slots, or identities in the persistent world.
const METHODS:&str=r#"
local api=...
local types=api.enumClass('zombie.network.id.ObjectIDType')
local byIndex,states,objects={},{},setmetatable({},{__mode='k'})
local function state(t) return assert(states[t],'unknown object class') end
local function short(value) return (value+32768)%65536-32768 end
local function integer(value) return (value+2147483648)%4294967296-2147483648 end
local function allocate(self)
    local entry=state(self)
    entry.last=entry.last+1
    entry.count=entry.count+1
    return entry.last
end
local function describe(self)
    local entry=state(self)
    return 'ObjectID type='..self:name()..' last='..entry.last..' new='..entry.count
end
local function list(self)
    local bag=ArrayList.new()
    for _,v in pairs(state(self).entries) do bag:add(v) end
    return bag
end
for i,t in ipairs(types.values()) do
    local index=i-2
    byIndex[index]=t
    states[t]={index=index,wide=index==2 or index==3,permanent=index>=2,last=0,count=0,entries={}}
    t.allocateID,t.getObjects,t.toString=allocate,list,describe
end
local fromName=types.valueOf
function types.valueOf(index)
    if type(index)=='number' then return byIndex[index] or types.Unknown end
    return fromName(index)
end
ObjectIDType=types
local id={}
local function info(value) return assert(objects[value],'invalid object identifier') end
function id:equals(other)
    local a,b=info(self),objects[other]
    return b~=nil and a.wide==b.wide and a.value==b.value and a.kind==b.kind
end
function id:getObjectID() return info(self).value end
function id:getType() return info(self).kind end
function id:getObject()
    local spec=info(self)
    return state(spec.kind).entries[spec.value]
end
function id:hashCode()
    local spec=info(self)
    return integer(spec.value*10+state(spec.kind).index)
end
function id:toString()
    local spec=info(self)
    return spec.kind:name()..'-'..spec.value
end
local mt={__index=id,__tostring=id.toString,__eq=id.equals,__metatable=false}
local function create(kind)
    local v=setmetatable({},mt)
    objects[v]={kind=kind,value=-1,wide=state(kind).wide}
    return v
end
function id:set(value,kind)
    if kind==nil then
        local source=info(value)
        value,kind=source.value,source.kind
    end
    state(kind)
    assert(type(value)=='number' and value%1==0,'invalid object number')
    local spec=info(self)
    spec.value,spec.kind=value,kind
end
function id:reset() info(self).value=-1 end
function id:clone()
    local result=create(self:getType())
    result:set(self)
    return result
end
function id:getPacketSizeBytes() return info(self).wide and 5 or 3 end
function id:load(input)
    local b,spec=api.bufferCursor(input),info(self)
    local n=spec.wide and b:getInt() or b:getShort()
    local kind=types.valueOf(b:get())
    input:position(b:position())
    spec.kind,spec.value=kind,n
end
function id:save(out)
    local spec=info(self)
    assert(out:remaining()>=self:getPacketSizeBytes(),'object id overflow')
    if spec.wide then out:putInt(integer(spec.value)) else out:putShort(short(spec.value)) end
    out:put(state(spec.kind).index)
end
function id:parse(reader,connection) self:load(reader.bb) end
function id:write(writer) self:save(writer.bb) end
local manager={}
function manager:clear()
    for _,v in pairs(states) do v.last,v.count=0,0 end
end
function manager:isNeedToSave()
    for _,v in pairs(states) do if v.count>=100 then return true end end
    return false
end
function manager:load(input,worldVersion)
    local b=api.bufferCursor(input)
    local loaded={}
    for i=1,b:get() do
        local entry=state(types.valueOf(b:get()))
        loaded[entry]=b:getLong()+100
    end
    input:position(b:position())
    for v,n in pairs(loaded) do v.last,v.count=n,0 end
end
function manager:save(out)
    assert(out:remaining()>=37,'identifier table overflow')
    out:put(4)
    for index=2,5 do
        local v=state(byIndex[index])
        out:put(index)
        out:putLong(v.last)
    end
    for _,v in pairs(states) do v.count=0 end
end
function manager:remove(key)
    local spec=info(key)
    state(spec.kind).entries[spec.value]=nil
end
function manager:addObject(value)
    if value==nil then return end
    local key=value:getObjectID()
    local spec=info(key)
    local v=state(spec.kind)
    local n=spec.value
    if n==-1 then
        local first=short(v.last+1)
        repeat
            n=short(allocate(spec.kind))
            if v.entries[n]==nil then break end
            assert(short(n+1)~=first,'object identifiers exhausted')
        until false
    end
    assert(v.entries[n]==nil or rawequal(v.entries[n],value),'duplicate object identifier')
    v.entries[n]=value
    key:set(n,spec.kind)
end
ObjectIDManager={getInstance=function() return manager end,createObjectID=create,get=id.getObject}
for n,player in pairs(api.onlineRoster) do
    state(types.Player).entries[n]=player
end
"#;
