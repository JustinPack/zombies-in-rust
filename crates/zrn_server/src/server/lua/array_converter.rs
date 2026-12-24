use super::{Lua,Table,ChunkMode};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(ARRAYS).set_mode(ChunkMode::Text).call::<()>(api.clone())
}
const ARRAYS:&str=r#"
local api=...
local array=api.typedArrays
local converter,outgoing,incoming={},{},{}
KahluaArrayConverter=converter
local function object(methods,values)
    return setmetatable(values,{__index=methods,__metatable=false})
end
function converter.new(platform,manager)
    return object(converter,{platform=platform,manager=manager})
end
function outgoing:getJavaType() return 'Object' end
function outgoing:fromJavaToLua(value)
    if not array.isArray(value) then return nil end
    local result=self.platform:newTable()
    for i=0,array.getLength(value)-1 do
        local entry=array.get(value,i)
        rawset(result,i+1,self.manager:fromJavaToLua(entry))
    end
    return result
end
function incoming:getJavaType() return 'Object' end
function incoming:getLuaType() return 'KahluaTable' end
local function fits(element,v)
    if v==nil or element=='Object' or element=='java.lang.Object' then return true end
    if type(element)=='table' then
        if element.isInstance then return element:isInstance(v) end
        local class=type(v)=='table' and v.getClass and v:getClass()
        if element.isAssignableFrom and class then return element:isAssignableFrom(class) end
        return element==class
    end
    if type(element)~='string' then return false end
    local name=element:gsub('^java%.lang%.','')
    if name=='String' then return type(v)=='string' end
    if name=='Boolean' then return type(v)=='boolean' end
    if name=='Number' or name=='Double' then return type(v)=='number' end
    if name=='KahluaTable' then return type(v)=='table' and not v.getClass end
    local class=type(v)=='table' and v.getClass and v:getClass()
    return class and class.getName and class.getName()==element or false
end
function incoming:fromLuaToJava(value,target)
    if type(value)~='table' or type(target)~='table' or not target.isArray or not target:isArray() then return nil end
    local component=target:getComponentType()
    local len=#value
    for i=1,len do
        if not fits(component,rawget(value,i)) then return nil end
    end
    local result=array.newInstance(component,len)
    for i=1,len do array.set(result,i-1,rawget(value,i)) end
    return result
end
function converter:install()
    local forward=object(outgoing,{manager=self.manager,platform=self.platform})
    local reverse=object(incoming,{})
    self.manager:addJavaConverter(forward)
    self.manager:addLuaConverter(reverse)
end
local manager={}
function manager:addJavaConverter(c) self.forward=c end
function manager:addLuaConverter(c) self.reverse=c end
local active=setmetatable({},{__mode='k'})
function manager:fromJavaToLua(v)
    if not array.isArray(v) then return v end
    assert(not active[v],'circular array conversion')
    active[v]=true
    local ok,converted=api.protectedCall(outgoing.fromJavaToLua,self.forward,v)
    active[v]=nil
    if not ok then error(converted,0) end
    return converted
end
converter.new({newTable=function() return {} end},manager):install()
function api.scriptArrayArgs(...)
    local n=select('#',...)
    local args
    for i=1,n do
        local v=select(i,...)
        if array.isArray(v) then
            args=args or {...}
            args[i]=manager:fromJavaToLua(v)
        end
    end
    if args then return unpack(args,1,n) end
    return ...
end
function api.asTypedArray(data,component)
    local target={}
    function target:isArray() return true end
    function target:getComponentType() return component end
    return manager.reverse:fromLuaToJava(data,target)
end
"#;
