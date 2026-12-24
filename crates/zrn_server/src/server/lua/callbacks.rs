//! Captured callbacks and recycling are confined to one VM. The scoped
//! call rethrows errors after cleanup, including instruction-limit errors.
use super::{ChunkMode,Lua,Table};
use mlua::{Function,MultiValue};

fn scoped(_: &Lua,(run,cleanup):(Function,Function))->mlua::Result<MultiValue> {
    let result=run.call::<MultiValue>(());
    let done=cleanup.call::<()>(());
    let values=result?;
    done?;
    Ok(values)
}

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(POOL).set_mode(ChunkMode::Text).call::<()>(api.clone())?;
    lua.load(CAPTURES).set_mode(ChunkMode::Text)
        .call::<()>((api.clone(),lua.create_function(scoped)?))
}

const POOL: &str = r#"
local api=...
local nextId=1
PoolIDGenerator={}
function PoolIDGenerator.getNewID()
    local id=nextId
    nextId=id+1
    return id
end
local function class()
    local t={}
    local mt={__index=t,__metatable=false}
    return t,function(v) return setmetatable(v or {},mt) end
end
local pool,newPool=class()
local reference,newRef=class()
local stacks,newStack=class()
local object,newObject=class()
local states=setmetatable({},{__mode='k'})
local ownership=setmetatable({},{__mode='k'})
local info=setmetatable({},{__mode='k'})
Pool=pool
Pool.PoolStacks,Pool.PoolReference=stacks,reference
Pool.DEFAULT_MAX_FREE=16384
PooledObject=object
function object.new(value)
    local v=newObject(value)
    states[v]={free=true}
    return v
end
function object:getPoolReference() return states[self].ref end
function object:setPool(ref)
    local s=assert(states[self])
    assert(not s.ref or s.ref==ref,'pool reassignment')
    assert(ownership[ref],'invalid pool')
    s.ref=ref
end
function object:isFree() return states[self].free end
function object:setFree(free) states[self].free=free==true end
function object:release()
    local ref=self:getPoolReference()
    if ref then ref:release(self) elseif self.onReleased then self:onReleased() end
end
function reference:getPool() return ownership[self].pool end
function reference:getPoolStacks() return ownership[self].stacks end
function reference:release(v) self:getPool():release(v) end
function stacks:getInUse() return self.used end
function stacks:getReleased() return self.free end
function stacks:getTotalObjectsCount() return self.used:size()+self.free:size() end
function stacks:getUsedCount() return self.used:size() end
function stacks:getReleasedCount() return self.free:size() end
function stacks:isBeingMonitoredBy(counter) return self.counter==counter end
function stacks:getPoolMonitoringCounter() return self.counter end
function stacks:setPoolMonitoringCounter(c) self.counter=c end
function pool.new(allocator)
    local p=newPool()
    local stack=newStack({free=ArrayList.new(),used=HashSet.new()})
    info[p]={allocator=allocator,id=PoolIDGenerator.getNewID(),stacks=stack,
        thread={get=function() return stack end}}
    return p
end
function pool:getID() return info[self].id end
pool.hashCode=pool.getID
function pool:getMonitoringPoolCounter() return info[self].counter end
function pool:setMonitoringPoolCounter(counter) info[self].counter=counter end
function pool:getPoolStacks() return info[self].thread end
function pool:alloc()
    local d=assert(info[self])
    local st=d.stacks
    local v
    local reused=not st.free:isEmpty()
    if reused then
        local last=st.free:size()-1
        v=st.free:get(last)
        st.free:remove(last)
        local ref=assert(v:getPoolReference())
        assert(v:isFree() and ref:getPool()==self and ref:getPoolStacks()==st,'invalid recycled object')
    else
        if type(d.allocator)=='function' then v=d.allocator() else v=d.allocator:get() end
        assert(type(v)=='table' and v.getPoolReference and not v:getPoolReference(),'invalid allocated object')
        local ref=newRef()
        ownership[ref]={pool=self,stacks=st}
        v:setPool(ref)
    end
    assert(not st.used:contains(v),'duplicate pool object')
    v:setFree(false)
    st.used:add(v)
    api.performance:onPooledObjectAlloc(self,v,reused,st)
    return v
end
function pool:release(v)
    local st=assert(info[self]).stacks
    local ref=assert(v:getPoolReference(),'unpooled object')
    assert(ref:getPool()==self and ref:getPoolStacks()==st,'wrong pool')
    assert(not v:isFree() and st.used:contains(v),'object already released')
    st.used:remove(v)
    v:setFree(true)
    if v.onReleased then v:onReleased() end
    if st.free:size()<16384 then st.free:add(v) end
    api.performance:onPooledObjectReleased(self,v,st)
end
local function releaseAll(v,seen)
    if type(v)~='table' or seen[v] then return end
    seen[v]=true
    if v.isFree and v.release then
        if not v:isFree() then v:release() end
    elseif v.iterator then
        local i=v:iterator()
        while i:hasNext() do releaseAll(i:next(),seen) end
        if v.clear then v:clear() end
        return v
    else
        for i=1,v.n or #v do releaseAll(v[i],seen) end
    end
end
function pool.tryRelease(v) return releaseAll(v,{}) end
IPooledObject={release=pool.tryRelease,releaseAndBlank=pool.tryRelease,tryReleaseAndBlank=pool.tryRelease}
"#;

const CAPTURES: &str = r#"
local api,scoped=...
local lambda,classes={},{}
Lambda=lambda
local owned=setmetatable({},{__mode='k'})
local function args(...) return {n=select('#',...),...} end
local function call(fn,name,...)
    if type(fn)=='function' then return fn(...) end
    return fn[name](fn,...)
end
local function state(v)
    return assert(owned[v],'inactive captured callback')
end
local function clear(self)
    local entry=owned[self]
    if not entry then return end
    owned[self]=nil
    if entry.children then
        for _,child in ipairs(entry.children) do
            if owned[child[1]]==child[2] then child[1]:release() end
        end
    end
end
local function dispatch(self,...)
    local s=state(self)
    local route=s.route
    local a=args(...)
    assert(a.n==route.inputs,'callback argument mismatch')
    if route.name=='capture' then a.n,a[1]=1,self end
    for i=1,route.count do a.n=a.n+1 a[a.n]=s[i] end
    local result=call(s.fn,route.callback,unpack(a,1,a.n))
    if route.name=='invokerBoolean' then s.result=result==true
    elseif route.name=='comparator' or route.name=='predicate' then return result end
end
local function getResult(self) return state(self).result==true end
local function scopedCall(wrapper,run)
    local entry=state(wrapper)
    return scoped(run,function()
        if owned[wrapper]==entry then wrapper:release() end
    end)
end
local function invokeAndRelease(self)
    return scopedCall(self,function() self:invoke() end)
end
local function push(self,v)
    local s=state(self)
    s.children=s.children or {}
    s.children[#s.children+1]={v,state(v)}
    return v
end
local controllers={}
for _,key in ipairs({'predicate','consumer','invoker','comparator'}) do
    controllers[key]=function(self,...)
        state(self)
        return push(self,lambda[key](...))
    end
end
local function register(group,name,count,method,callback,inputs)
    local route={name=name,count=count,method=method,callback=callback,inputs=inputs}
    local types=classes[group] or {}
    classes[group]=types
    _G[group]=types
    local function construct()
        local v=PooledObject.new({[method]=dispatch,onReleased=clear})
        if name=='capture' then
            v.invokeAndRelease,v.push=invokeAndRelease,push
            for k,fn in pairs(controllers) do v[k]=fn end
        elseif name=='invokerBoolean' then v.getAsBoolean=getResult end
        return v
    end
    local pool=Pool.new(construct)
    local function alloc(...)
        local captures=args(...)
        assert(captures.n==count+1 and captures[captures.n]~=nil,'invalid captured arguments')
        captures.fn,captures.route=captures[captures.n],route
        captures[captures.n]=nil
        local obj=pool:alloc()
        owned[obj]=captures
        return obj
    end
    local row={CallbackStackItem={alloc=alloc,new=construct}}
    if count==0 then row={Boolean=row} end
    types['Params'..count]=row
    local choices=classes[name] or {}
    classes[name]=choices
    choices[count]=alloc
    lambda[name]=function(...)
        local make=assert(choices[select('#',...)-1],'unsupported capture count')
        local obj=make(...)
        if name=='capture' then obj:invokeAndRelease() else return obj end
    end
end
-- Emitted by tools/callbacks.py from the JVM overloads.
register('Predicates','predicate',1,'test','test',1)
register('Predicates','predicate',2,'test','test',1)
register('Predicates','predicate',3,'test','test',1)
register('Consumers','consumer',1,'accept','accept',1)
register('Consumers','consumer',2,'accept','accept',1)
register('Consumers','consumer',3,'accept','accept',1)
register('Consumers','consumer',4,'accept','accept',1)
register('Consumers','consumer',5,'accept','accept',1)
register('Comparators','comparator',1,'compare','compare',2)
register('Comparators','comparator',2,'compare','compare',2)
register('Invokers','invokerBoolean',0,'run','accept',0)
register('Invokers','invoker',1,'run','accept',0)
register('Invokers','invoker',2,'run','accept',0)
register('Invokers','invoker',3,'run','accept',0)
register('Invokers','invoker',4,'run','accept',0)
register('Invokers','invoker',5,'run','accept',0)
register('Stacks','capture',1,'invoke','accept',0)
register('Stacks','capture',2,'invoke','accept',0)
register('Stacks','capture',3,'invoke','accept',0)
register('Stacks','capture',4,'invoke','accept',0)
register('Stacks','capture',5,'invoke','accept',0)
register('Stacks','capture',6,'invoke','accept',0)
register('Stacks','capture',7,'invoke','accept',0)
local function returning(initial)
    local function clear(v) v.returnVal=initial end
    local function construct() return PooledObject.new({returnVal=initial,onReleased=clear}) end
    local pool=Pool.new(construct)
    return {new=construct,alloc=function() return pool:alloc() end}
end
ReturnValueContainer=returning(nil)
ReturnValueContainerPrimitives={RVInt=returning(0),RVFloat=returning(0),RVBoolean=returning(false)}
function Predicates.referencesEqual(a,b) return rawequal(a,b) end
function Predicates.objectsEqual(a,b)
    if rawequal(a,b) then return true end
    return type(a)=='table' and type(a.equals)=='function' and a:equals(b)==true
end
-- Adapt table callbacks and ordinary functions without changing the
-- number of arguments when an argument happens to be nil.
local function wrapper(class,fn)
    assert(type(fn)=='function' or type(fn)=='table','expected callback')
    return setmetatable({fn=fn},{__index=class,__metatable=false})
end
local tri,quad={},{ }
TriConsumer,QuadConsumer=tri,quad
function tri.new(fn) return wrapper(tri,fn) end
function quad.new(fn) return wrapper(quad,fn) end
function tri:accept(a,b,c) call(self.fn,'accept',a,b,c) end
function quad:accept(a,b,c,d) call(self.fn,'accept',a,b,c,d) end
local function chain3(before,after,a,b,c)
    before:accept(a,b,c)
    call(after,'accept',a,b,c)
end
local function chain4(before,after,a,b,c,d)
    before:accept(a,b,c,d)
    call(after,'accept',a,b,c,d)
end
function tri:andThen(after)
    assert(after,'missing continuation')
    return tri.new(function(a,b,c) chain3(self,after,a,b,c) end)
end
function quad:andThen(after)
    assert(after,'missing continuation')
    return quad.new(function(a,b,c,d) chain4(self,after,a,b,c,d) end)
end
local one,two={},{}
Invokers.Params2.Boolean={IParam1=one,IParam2=two}
function one.new(fn) return wrapper(one,fn) end
function two.new(fn) return wrapper(two,fn) end
function one:accept(a,b) return call(self.fn,'accept',a)==true end
function two:accept(...)
    if select('#',...)==1 then return call(self.fn,'accept',...)==true end
    local a,b=...
    return call(self.fn,'accept',b)==true
end
local intSupplier,triple,triFilter={},{},{}
IntSupplierFunction,TriFunction,TriPredicate=intSupplier,triple,triFilter
function intSupplier.new(fn) return wrapper(intSupplier,fn) end
function intSupplier:getInt(v)
    local n=call(self.fn,'getInt',v)
    assert(type(n)=='number' and n%1==0 and n>=-2147483648 and n<=2147483647,'invalid integer callback result')
    return n
end
function triple.new(fn) return wrapper(triple,fn) end
function triple:apply(a,b,c) return (call(self.fn,'apply',a,b,c)) end
function triFilter.new(fn) return wrapper(triFilter,fn) end
function triFilter:test(a,b,c) return call(self.fn,'test',a,b,c)==true end
-- Generated by tools/callbacks.py from paired capture expressions.
local captured={}
function captured.forEach(stack,fn,...)
    call(fn,'accept',stack:consumer(...))
end
function lambda.forEach(fn,...)
    local v=args(...)
    assert(v.n==2 or v.n==3,'invalid forEach capture count')
    v[v.n+1]=captured.forEach
    lambda.capture(fn,unpack(v,1,v.n+1))
end
function captured.forEachFrom(stack,fn,source,...)
    call(fn,'accept',source,stack:consumer(...))
end
function lambda.forEachFrom(fn,source,...)
    local v=args(...)
    assert(v.n==2 or v.n==3 or v.n==4 or v.n==5,'invalid forEachFrom capture count')
    v[v.n+1]=captured.forEachFrom
    lambda.capture(fn,source,unpack(v,1,v.n+1))
end
function captured.invoke(stack,fn,...)
    call(fn,'accept',stack:invoker(...))
end
function lambda.invoke(fn,...)
    local v=args(...)
    assert(v.n==2 or v.n==3,'invalid invoke capture count')
    v[v.n+1]=captured.invoke
    lambda.capture(fn,unpack(v,1,v.n+1))
end
function captured.find(stack,fn,value,callback,result)
    result.returnVal=call(fn,'apply',stack:predicate(value,callback))
end
function lambda.find(fn,value,callback)
    local result=ReturnValueContainer.alloc()
    return scoped(function()
        lambda.capture(fn,value,callback,result,captured.find)
        return result.returnVal
    end,function() result:release() end)
end
function captured.indexOf(stack,fn,value,callback,result)
    result.returnVal=call(fn,'getInt',stack:predicate(value,callback))
end
function lambda.indexOf(fn,value,callback)
    local result=ReturnValueContainerPrimitives.RVInt.alloc()
    return scoped(function()
        lambda.capture(fn,value,callback,result,captured.indexOf)
        return result.returnVal
    end,function() result:release() end)
end
function captured.contains(stack,fn,value,callback,result)
    result.returnVal=call(fn,'test',stack:predicate(value,callback))
end
function lambda.contains(fn,value,callback)
    local result=ReturnValueContainerPrimitives.RVBoolean.alloc()
    return scoped(function()
        lambda.capture(fn,value,callback,result,captured.contains)
        return result.returnVal
    end,function() result:release() end)
end
function captured.containsFrom(stack,fn,source,value,callback,result)
    result.returnVal=call(fn,'test',source,stack:predicate(value,callback))
end
function lambda.containsFrom(fn,source,value,callback)
    local result=ReturnValueContainerPrimitives.RVBoolean.alloc()
    return scoped(function()
        lambda.capture(fn,source,value,callback,result,captured.containsFrom)
        return result.returnVal
    end,function() result:release() end)
end
"#;
