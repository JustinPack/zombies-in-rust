//! Network tables use different tags from timed-action fields. Typed
//! values resolve inside the private VM. Client ingress stays primitive.
use super::{ChunkMode,Lua,Table};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let plain=lua.create_function(|_,value:Table|Ok(value.metatable().is_none()))?;
    lua.load(NETWORK_TABLE).set_mode(ChunkMode::Text).call::<()>((api,plain))
}

const NETWORK_TABLE:&str=r#"
local api,plain=...
local network={}
TableNetworkUtils=network
local function scalar(value)
    local kind=type(value)
    if kind=='string' then return 0 end
    if kind=='number' then return 1 end
end
local directions
local function valueType(value)
    if type(value)=='boolean' then return 3 end
    if type(value)~='table' then return scalar(value) end
    if api.knownItemViews[value] then return 4 end
    if not directions then
        directions={}
        for _,dir in ipairs(IsoDirections.values()) do directions[dir]=true end
    end
    if directions[value] then return 5 end
    if api.isPreviewBody(value) or api.isPreviewAnimalBody(value) then return 6 end
    if plain(value) then return 2 end
end
function network.canSave(key,value)
    return scalar(key)~=nil and valueType(value)~=nil
end
local function checked(value)
    if type(value)=='string' then assert(#value<=8192,'oversized network string') end
    if type(value)=='number' then
        assert(value==value and math.abs(value)<math.huge,'non-finite network number')
    end
    return value
end
local function selectFields(data,keys,fn)
    assert(plain(data),'expected network table')
    for key,value in pairs(data) do
        if (not keys or keys[key]) and network.canSave(key,value) then
            fn(key,value)
        end
    end
end
-- Host frames use the same field selection and retain their own strict
-- primitive encoder. No caller can supply an arbitrary byte image.
function api.selectNetworkFields(data,keys)
    local result={}
    selectFields(data,keys,function(k,v) result[k]=v end)
    return result
end
local function budget() return {left=4096,active={}} end
local function consume(state,n,depth)
    assert(depth<=16 and n>=0 and n<=state.left,'network table limits exceeded')
    state.left=state.left-n
end
local write
local function emit(out,tag,value,state,depth)
    out:putByte(tag)
    if tag==0 then out:putUTF(checked(value))
    elseif tag==1 then out:putDouble(checked(value))
    elseif tag==2 then write(out,value,nil,state,depth+1)
    elseif tag==3 then out:putBoolean(value)
    elseif tag==4 then value:saveWithSize(out,false)
    elseif tag==5 then out:putEnum(value)
    elseif tag==6 then
        local id=value:getObjectID()
        assert(id and id:getType()==ObjectIDType.DeadBody,'unbound body')
        id:save(out)
    else error('unsupported network field') end
end
write=function(b,values,keys,state,depth)
    consume(state,0,depth)
    assert(not state.active[values],'cyclic network table')
    state.active[values]=true
    local start,count=b:position(),0
    b:putInt(0)
    selectFields(values,keys,function(k,v)
        consume(state,1,depth)
        emit(b,scalar(k),k,state,depth)
        emit(b,valueType(v),v,state,depth)
        count=count+1
    end)
    local last=b:position()
    b:position(start)
    b:putInt(count)
    b:position(last)
    state.active[values]=nil
end
local function save(values,output,keys)
    local b=output.bb or output
    local staged=api.entityBuffer(math.min(b:remaining(),60000))
    write(staged,values,keys,budget(),0)
    b:put(staged:flip())
end
function network.save(values,output) save(values,output,nil) end
function network.saveSome(values,output,selection)
    local keys={}
    local it=selection:iterator()
    while it:hasNext() do keys[it:next()]=true end
    save(values,output,keys)
end
local read
local function take(b,tag,state,depth)
    if tag==0 then return checked(b:getUTF()) end
    if tag==1 then return checked(b:getDouble()) end
    if tag==2 then return read(b,state,depth+1) end
    if tag==3 then return b:getBoolean() end
    if tag==4 then return InventoryItem.loadItem(b,251) end
    if tag==5 then return b:getEnum(IsoDirections) end
    if tag==6 then
        local id=ObjectIDManager.createObjectID(ObjectIDType.DeadBody)
        id:parse(b,nil)
        assert(id:getType()==ObjectIDType.DeadBody,'invalid body reference')
        return id:getObject()
    end
    error('invalid network field')
end
read=function(b,state,depth)
    local result,count={},b:getInt()
    consume(state,count,depth)
    for i=1,count do
        local tag=b:getByte()
        assert(tag==0 or tag==1,'invalid network key')
        local key=take(b,tag,state,depth)
        result[key]=take(b,b:getByte(),state,depth)
    end
    return result
end
function network.load(dst,source)
    local single=type(source)=='number'
    local input=single and dst or source
    local b=api.bufferCursor(input)
    b:limit(math.min(b:limit(),b:position()+60000))
    local value
    if single then value=take(b,source,budget(),0)
    else
        assert(plain(dst),'expected plain destination')
        value=read(b,budget(),0)
        for key in pairs(dst) do rawset(dst,key,nil) end
        for key,v in pairs(value) do rawset(dst,key,v) end
    end
    local original=input.bb or input
    original:position(b:position())
    if single then return value end
end
api.writeNetworkTable=network.save
"#;
