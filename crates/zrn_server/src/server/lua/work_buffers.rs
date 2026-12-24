use super::{Lua,ChunkMode,Table};
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(COLLECTIONS).set_mode(ChunkMode::Text)
        .call::<()>((api,lua.create_function(|_,value:f32|Ok(value))?))
}
const COLLECTIONS:&str=r#"
local api,float=...
local function size(n,limit)
    assert(type(n)=='number' and n>=0 and n<=limit and n%1==0,'invalid collection size')
    return n
end
local function value(proto,init)
    return setmetatable(init,{__index=proto,__metatable=false})
end
local buffer={}
ByteBufferOutputStream={}
function ByteBufferOutputStream.new(out,auto)
    assert(not out:isReadOnly(),'read-only stream target')
    return value(buffer,{wrapped=out,grow=auto==true})
end
function buffer:getWrappedBuffer() return self.wrapped end
function buffer:toByteBuffer() return api.bufferCursor(self.wrapped):flip() end
function buffer:clear() self.wrapped:clear() end
function buffer:flip() self.wrapped:flip() end
local function growTo(s,n)
    local old=s.wrapped
    local capacity=size(math.max(n,old:capacity()*2),8388608)
    local new=api.entityBuffer(capacity)
    new:put(old:flip())
    s.wrapped=new
end
function buffer:write(bytes,offset,n)
    local single=type(bytes)=='number'
    if single then n=1
    else
        offset=size(offset or 0,#bytes)
        n=size(n or #bytes,#bytes-offset)
    end
    if n>self.wrapped:remaining() then
        assert(self.grow,'stream capacity exceeded')
        growTo(self,self.wrapped:position()+n)
    end
    if single then self.wrapped:put((bytes+128)%256-128)
    else self.wrapped:put(bytes,offset,n) end
end
local queue={}
CappedConcurrentQueue={}
function CappedConcurrentQueue.new(max)
    return value(queue,{limit=math.modf(max),start=1,last=0,items={}})
end
function queue:isEmpty() return self.start>self.last end
function queue:size() return self.last-self.start+1 end
function queue:clear() self.items,self.start,self.last={},1,0 end
function queue:add(entry)
    if self:size()>=self.limit then return false end
    assert(entry~=nil,'nil queue entry')
    self.last=self.last+1
    self.items[self.last]=entry
    return true
end
function queue:poll()
    if self:isEmpty() then return end
    local v=self.items[self.start]
    self.items[self.start]=nil
    self.start=self.start+1
    if self:isEmpty() then self:clear() end
    return v
end
function queue:contains(item)
    for k=self.start,self.last do if self.items[k]==item then return true end end
    return false
end
local references=setmetatable({},{__mode='k'})
local counted={}
ReferencedObject={}
function ReferencedObject.new()
    local obj=value(counted,{})
    references[obj]=0
    return obj
end
function counted:getReferenceCount() return references[self] end
function counted:retain() references[self]=references[self]+1 end
function counted:release() references[self]=references[self]-1 end
local sharedPool,poolId={},0
ReferencedObjectPool={}
function ReferencedObjectPool.new(factory,name,capacity)
    local pool=value(sharedPool,{allocator=factory,
        released=CappedConcurrentQueue.new(PZOptional.ifPresent(capacity,1024))})
    poolId=poolId+1
    Counter.new(PoolStatistic.getInstance(),name..'-ref-'..poolId,0,
        function() return pool:size() end,'Objects in the pool','number')
    return pool
end
function sharedPool:size() return self.released:size() end
function sharedPool:create()
    local obj
    if type(self.allocator)=='function' then obj=self.allocator()
    else obj=self.allocator:get() end
    obj:retain()
    return obj
end
function sharedPool:alloc()
    local obj=self.released:poll()
    if not obj or obj:getReferenceCount()~=0 then return self:create() end
    obj:retain()
    return obj
end
function sharedPool:release(obj)
    if obj:getReferenceCount()==1 then
        obj:release()
        self.released:add(obj)
    elseif Core.debug then DebugLog.log('Object still referenced by another owner') end
end
function queue:remove(item)
    for k=self.start,self.last do
        if self.items[k]==item then
            for i=k+1,self.last do self.items[i-1]=self.items[i] end
            self.items[self.last],self.last=nil,self.last-1
            return true
        end
    end
    return false
end
function queue:copyTo(dest) for i=self.start,self.last do dest:add(self.items[i]) end end
local function trimToMaxSize(q)
    while not q:isEmpty() and q:size()>q.limit do q:poll() end
end
function queue:setMaxSize(n) self.limit=math.modf(n) trimToMaxSize(self) end
local flags={}
ExpandableBooleanList={}
function ExpandableBooleanList.new(n)
    return value(flags,{bits=size(n,8388608),words={}})
end
function flags:getWidth() return math.ceil(self.bits/32) end
function flags:clone()
    local copy=ExpandableBooleanList.new(self.bits)
    for i,v in pairs(self.words) do copy.words[i]=v end
    return copy
end
function flags:clear() self.words={} end
function flags:fill()
    for i=0,self:getWidth()-1 do self.words[i]=4294967295 end
end
function flags:getValue(i)
    if i<0 or i>=self.bits then return false end
    return math.floor((self.words[math.floor(i/32)] or 0)/2^(i%32))%2~=0
end
function flags:setValue(i,v)
    if i<0 then return end
    if i>=self.bits then self.bits=size(math.max(i+1,2*self.bits),8388608) end
    local k=math.floor(i/32)
    if (v==true)~=self:getValue(i) then
        self.words[k]=(self.words[k] or 0)+(v and 1 or -1)*2^(i%32)
    end
end
local function pooled(proto,data)
    for k,v in pairs(proto) do data[k]=v end
    return PooledObject.new(data)
end
local array={}
PooledArrayObject={}
function PooledArrayObject.new() return pooled(array,{length_=0}) end
function array:array() return self.values end
function array:length() return self.length_ end
function array:isEmpty() return self.length_==0 end
function array:get(index) return self.values[size(index,self.length_-1)+1] end
function array:set(index,v)
    index=size(index,self.length_-1)
    if self.float then v=float(v) end
    self.values[index+1]=v
end
function array:initCapacity(n,allocator)
    n=size(n,1048576)
    if self.values and self.length_==n then return end
    local a
    if self.float then
        a={}
        for i=1,n do a[i]=0 end
    elseif type(allocator)=='function' then a=allocator(n)
    else a=allocator:apply(n) end
    assert(type(a)=='table','missing array')
    self.values,self.length_=a,n
end
local floats,integers,scopes,entries
PooledFloatArrayObject={}
function PooledFloatArrayObject.alloc(n)
    local a=floats:alloc()
    a:initCapacity(n)
    return a
end
function PooledFloatArrayObject.toArray(source)
    if not source then return end
    local a=PooledFloatArrayObject.alloc(source:length())
    for i=0,source:length()-1 do a:set(i,source:get(i)) end
    return a
end
local map={}
IntMap={}
function IntMap.alloc() return integers:alloc() end
function map:onReleased()
    self.used=0
    for i=1,#self.keys do self.keys[i],self.values[i]=0,nil end
end
function map:isEmpty() return self.used==0 end
-- count() exposes the reusable backing capacity in this collection.
function map:count() return #self.keys end
function map:keyAt(i) return self.keys[size(i,#self.keys-1)+1] end
function map:elementAt(i) return self.values[size(i,#self.keys-1)+1] end
local function indexOf(m,key)
    for i=1,m.used do if m.keys[i]==key then return i end end
end
function map:get(key)
    local i=indexOf(self,key)
    if i then return self.values[i] end
end
function map:set(key,element)
    local i=indexOf(self,key)
    if i then
        local old=self.values[i]
        if type(old)=='table' and old.release and old.isFree then Pool.tryRelease(old) end
    else
        i=self.used+1
        self.used,self.keys[i]=i,key
    end
    self.values[i]=element
    return element
end
local scope,entry={},{}
AutoCloseablePool={}
function AutoCloseablePool.alloc() return scopes:alloc() end
function scope:alloc(make,release)
    assert(not self:isFree(),'released allocation scope')
    local item
    if type(make)=='function' then item=make() else item=make:get() end
    local row=entries:alloc()
    row.item,row.callback=item,release
    self.entries[#self.entries+1]=row
    return item
end
function entry:onReleased()
    local v,cb=self.item,self.callback
    self.item,self.callback=nil,nil
    if type(cb)=='function' then cb(v) else cb:accept(v) end
end
function scope:releaseAll()
    local old=self.entries
    self.entries={}
    for _,e in ipairs(old) do e:release() end
end
scope.onReleased=scope.releaseAll
function scope:close() self:release() end
local vectors={}
local function takeVector() return table.remove(vectors) or Vector2.new() end
local function giveVector(v) if #vectors<256 then vectors[#vectors+1]=v end end
function scope:allocVector2() return self:alloc(takeVector,giveVector) end
floats=Pool.new(function() return pooled(array,{float=true,values={},length_=0}) end)
integers=Pool.new(function() return pooled(map,{used=0,keys={},values={}}) end)
scopes=Pool.new(function() return pooled(scope,{entries={}}) end)
entries=Pool.new(function() return pooled(entry,{}) end)
"#;
