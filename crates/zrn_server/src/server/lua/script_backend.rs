use super::{ChunkMode,Lua,Table};

// BoxedStaticValues' four caches contain signed integers and half-integers.
// Lua stores scalar doubles, not Java object identity, so reconstruct the
// selected cache entry without allocating boxed objects. In particular,
// -0.0 selects doubles[0] and becomes +0.0; uncached values pass through.
fn boxed_double(d:f64)->f64 {
    if d > -10000.0 && d < 10000.0 {
        let abs=d.abs();
        if f64::from(abs as i32)==abs {
            if d < 0.0 {
                return -f64::from((-d) as i32);
            }
            return f64::from(d as i32);
        }
        if f64::from(abs as i32)==abs-0.5 {
            if d < 0.0 {
                return -(f64::from((-d) as i32)+0.5);
            }
            return f64::from(d as i32)+0.5;
        }
    }
    d
}

// Java's double->small integer conversion saturates to int before narrowing.
// Represent char by one unsigned UTF-16 code unit, including lone surrogates.
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let conversions=lua.create_table()?;
    conversions.raw_set("Long",lua.create_function(|_,x:f64|Ok(x as i64))?)?;
    conversions.raw_set("Integer",lua.create_function(|_,x:f64|Ok(x as i32))?)?;
    conversions.raw_set("Float",lua.create_function(|_,x:f64|Ok(x as f32))?)?;
    conversions.raw_set("Byte",lua.create_function(|_,x:f64|Ok(x as i32 as i8))?)?;
    conversions.raw_set("Character",lua.create_function(|_,x:f64|Ok(x as i32 as u16))?)?;
    conversions.raw_set("Short",lua.create_function(|_,x:f64|Ok(x as i32 as i16))?)?;
    conversions.raw_set("Double",lua.create_function(|_,x:f64|Ok(x))?)?;
    conversions.raw_set("BoxedDouble",lua.create_function(|_,x:f64|Ok(boxed_double(x)))?)?;
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>((api.clone(),conversions))
}

const METHODS:&str=r#"
local api,convert=...
local env,read,write,step=_G,rawget,rawset,next
local setmeta,getmeta=setmetatable,getmetatable
local function typed(value,kind)
    assert(type(value)==kind,'expected '..kind)
    return value
end
local function converter(name,fn)
    local object={}
    function object:getJavaType() return name end
    if fn then
        function object:getLuaType() return 'Double' end
        function object:fromLuaToJava(value,target) return fn(typed(value,'number')) end
    else
        function object:clazz() return name end
        function object:fromJavaToLua(value)
            if name=='Boolean' then return typed(value,'boolean') end
            local number=typed(value,'number')
            -- NumberToLuaConverter passes an existing Double through unchanged.
            if name=='Double' or name=='double' then return convert.Double(number) end
            return convert.BoxedDouble(number)
        end
    end
    return object
end
local numbers={}
function numbers.install(manager)
    for _,name in ipairs({'Long','Integer','Float','Byte','Character','Short'}) do
        manager:addLuaConverter(converter(name,convert[name]))
    end
    for _,name in ipairs({'Double','Float','Integer','Long','Short','Byte','Character',
                          'double','float','int','long','short','byte','char','Boolean'}) do
        manager:addJavaConverter(converter(name))
    end
end
KahluaNumberConverter=numbers
local inbound,outbound={},{}
numbers.install({
    addLuaConverter=function(_,v) inbound[v:getJavaType()]=v end,
    addJavaConverter=function(_,v) outbound[v:getJavaType()]=v end,
})
local methods={}
local class={__index=methods}
local function create(name,t)
    local prototype=read(env,typed(name,'string'))
    return setmeta({table=typed(t or {},'table'),typeTable=prototype},class)
end
LuaBackendClass={new=create}
function methods:getString(key)
    local value=read(self.table,key)
    if value~=nil then return typed(value,'string') end
end
local function invoke(self,name,...)
    assert(select('#',...)<=5,'too many method arguments')
    local fn=read(self.typeTable,name)
    -- Return only the first result. Errors propagate to the host's script boundary.
    local result=fn(self.table,api.scriptArrayArgs(...))
    return result
end
methods.call=invoke
function methods:callVoid(...) invoke(self,...) end
function methods:callBool(...) return outbound.Boolean:fromJavaToLua(invoke(self,...)) end
function methods:callInt(...) return inbound.Integer:fromLuaToJava(invoke(self,...)) end
function methods:callFloat(...) return inbound.Float:fromLuaToJava(invoke(self,...)) end
function methods:callArray(component,name,...)
    return api.asTypedArray(invoke(self,name,...),component)
end
function methods:setMetatable(meta) setmeta(self.table,meta) end
function methods:getMetatable() return getmeta(self.table) end
function methods:rawget(key) return read(self.table,key) end
function methods:rawset(key,value) write(self.table,key,value) end
function methods:len() return #self.table end
methods.size=methods.len
function methods:isEmpty() return step(self.table)==nil end
local function clear(t)
    for k in step,t do write(t,k,nil) end
end
function methods:wipe() clear(self.table) end
function methods:iterator()
    local data,key,value,done=self.table
    local iter={}
    function iter:advance()
        if done then return false end
        key,value=step(data,key)
        done=key==nil
        return not done
    end
    function iter:getKey() return key end
    function iter:getValue() return value end
    return iter
end
function methods:save(out)
    local plain={}
    for k,v in step,self.table do plain[k]=v end
    api.saveModFields(out,plain)
end
function methods:load(input,worldVersion)
    local cursor=api.bufferCursor(input)
    local data=api.loadModFields(cursor)
    input:position(cursor:position())
    clear(self.table)
    for k,v in step,data do write(self.table,k,v) end
end
"#;
