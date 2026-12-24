//! Collection adapters shared by the restricted VM. Arrays carry their
//! logical length separately so an empty slot does not end iteration.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let arrays = lua.load(SEQUENCES).set_mode(ChunkMode::Text).call::<Table>(())?;
    lua.load(CONVERSIONS).set_mode(ChunkMode::Text).call::<()>(arrays.clone())?;
    let float = lua.create_function(|_, value: f32| Ok(value))?;
    lua.load(VIEWS).set_mode(ChunkMode::Text).call::<()>((arrays.clone(), float))?;
    api.raw_set("sequences", arrays.raw_get::<Table>("impl")?)
}

const SEQUENCES: &str = r#"
local util={}
local function length(a)
    if not a then return 0 end
    if type(a.size)=='function' then return a:size() end
    if type(a.size)=='number' then return a.size end
    if a.iterator then
        local it,n=a:iterator(),0
        while it:hasNext() do it:next(); n=n+1 end
        return n
    end
    return a.n or #a
end
local function walk(a)
    local i=-1
    if a and a.iterator and not a.get then
        local it=a:iterator()
        return function()
            if it:hasNext() then i=i+1; return i,it:next() end
        end
    end
    local n=length(a)
    return function()
        i=i+1
        if i<n then
            if a.get then return i,a:get(i) end
            return i,a[i+1]
        end
    end
end
local function element(a,i)
    assert(i%1==0 and i>=0 and i<length(a),'invalid collection index')
    if a.get then return a:get(i) end
    return a[i+1]
end
local function put(a,i,v)
    if a.set then a:set(i,v); return end
    local n=length(a)
    assert(i%1==0 and i>=0 and i<n,'invalid array index')
    if v==nil and not a.n then a.n=n end
    a[i+1]=v
end
local function invoke(fn,method,...)
    if type(fn)=='function' then return fn(...) end
    return fn[method](fn,...)
end
local function isPredicate(v)
    return type(v)=='function' or type(v)=='table' and type(v.test)=='function'
end
local function matches(value,arg,pred)
    if pred~=nil then return invoke(pred,'test',value,arg) end
    if isPredicate(arg) then return invoke(arg,'test',value) end
    return rawequal(value,arg)
end
local function array(n)
    assert(type(n)=='number' and n>=0 and n%1==0 and n<=2147483647,'invalid array length')
    return {n=n}
end
util.lengthOf=length
util.getSize=length
function util.isNullOrEmpty(a)
    if a and a.iterator and not a.get then return not a:iterator():hasNext() end
    return length(a)==0
end
function util.getOrDefault(a,i,otherwise)
    if i>=0 and i<length(a) then return element(a,i) end
    return otherwise
end
function util.getElementAt(a,i)
    if i<0 then return nil end
    -- This build calls next only at the selected iteration, including
    -- for its non-indexed random selection path.
    local nextEntry=walk(a)
    local index,value=nextEntry()
    assert(index~=nil,'empty iterable')
    return value
end
function util.pickRandom(a,rnd)
    local n=length(a)
    if n==0 then return nil end
    local i
    if rnd then i=invoke(rnd,'Next',n) else i=ZombRand(n) end
    if a.iterator and not a.get then return util.getElementAt(a,i) end
    return element(a,i)
end
function util.getClosest(origin,list,distance)
    local closest,best
    for _,v in walk(list) do
        local d=invoke(distance,'apply',origin,v)
        if closest==nil or d<best then closest,best=v,d end
    end
    return closest
end
function util.indexOf(a,...)
    local arg,pred=...
    local bounded=select('#',...)==2 and type(arg)=='number' and not isPredicate(pred)
    if bounded then
        for i=0,arg-1 do if rawequal(element(a,i),pred) then return i end end
    else
        for i,v in walk(a) do if matches(v,arg,pred) then return i end end
    end
    return -1
end
function util.contains(a,...) return util.indexOf(a,...)~=-1 end
util.any=util.contains
local function find(a,arg,pred,otherwise)
    for _,v in walk(a) do
        if matches(v,arg,pred) then
            if v==nil and a.iterator and not a.get then return otherwise end
            return v
        end
    end
    return otherwise
end
function util.find(a,arg,pred) return find(a,arg,pred,nil) end
function util.findOrDefault(a,...)
    if select('#',...)==2 then
        local pred,fallback=...
        return find(a,pred,nil,fallback)
    end
    return find(a,...)
end
local function selectCount(a,limit,arg,pred)
    local n=0
    for _,v in walk(a) do
        if n==limit then break end
        if matches(v,arg,pred) then n=n+1 end
    end
    return n
end
function util.count(a,...)
    local x,y,z=...
    if select('#',...)==3 then return selectCount(a,x,y,z) end
    if type(x)=='number' and isPredicate(y) then return selectCount(a,x,y) end
    return selectCount(a,nil,x,y)
end
function util.countMatching(a,arg,pred) return selectCount(a,nil,arg,pred) end
function util.arrayCopyFiltered(to,from,arg,pred)
    local n,max=0,length(to)
    for _,v in walk(from) do
        if n==max then break end
        if matches(v,arg,pred) then put(to,n,v); n=n+1 end
    end
    return to
end
function util.filtered(a,x,y)
    local n=util.count(a,x,y)
    if n==length(a) then return a end
    local result=array(n)
    if type(x)=='number' and isPredicate(y) then return util.arrayCopyFiltered(result,a,y) end
    return util.arrayCopyFiltered(result,a,x,y)
end
function util.arrayPopulate(a,fn,first,last)
    if length(a)>0 then
        for i=first or 0,(last or length(a))-1 do put(a,i,invoke(fn,'get')) end
    end
    return a
end
function util.arraySet(a,v)
    for i=0,length(a)-1 do put(a,i,v) end
    return a
end
function util.copy(to,from,clone)
    if rawequal(to,from) then return end
    to:clear()
    for _,v in walk(from) do
        if clone then v=invoke(clone,'clone',v) end
        to:add(v)
    end
end
function util.move(to,from,clone)
    if rawequal(to,from) then return end
    util.copy(to,from,clone)
    from:clear()
end
function util.addAll(to,from)
    for _,v in walk(from) do to:add(v) end
end
function util.addUniqueReference(to,v)
    for _,old in walk(to) do if rawequal(v,old) then return end end
    to:add(v)
end
function util.arrayCopy(to,from,first,last,allocator,copier)
    if to.clear and to.add and first==nil then
        to:clear()
        util.addAll(to,from)
    else
        for i=first or 0,(last or length(from))-1 do
            local v=element(from,i)
            if copier then
                local target=element(to,i)
                if target==nil and allocator then target=invoke(allocator,'get'); put(to,i,target) end
                invoke(copier,'accept',target,v)
            else put(to,i,v) end
        end
    end
    return to
end
function util.newInstance(kind,previous,n,growOnly,allocator)
    if type(previous)=='number' then
        allocator,n,previous=n,previous,nil
    elseif type(growOnly)~='boolean' then allocator,growOnly=growOnly,false end
    local old=length(previous)
    if previous and (old==n or growOnly and old>n) then return previous end
    local result=array(n)
    if previous then util.arrayCopy(result,previous,0,math.min(n,old)) end
    if allocator then util.arrayPopulate(result,allocator,old,n) end
    if n<old then
        for i=n,old-1 do
            local v=element(previous,i)
            if type(v)=='table' and v.isFree and v.release and not v:isFree() then
                v:release()
            end
            put(previous,i,nil)
        end
    end
    return result
end
function util.clone(a,allocator,copier)
    local n=length(a)
    if n==0 then return a end
    return util.arrayCopy(array(n),a,0,n,allocator,copier)
end
util.shallowClone=util.clone
function util.add(a,v)
    local n=length(a)
    local out=util.arrayCopy(array(n+1),a,0,n)
    out[n+1]=v
    return out
end
function util.concat(a,b)
    local n,m=length(a),length(b)
    if n==0 and m==0 then return nil end
    if n==0 then return util.shallowClone(b) end
    if m==0 then return a end
    local out=util.arrayCopy(array(n+m),a)
    for i,v in walk(b) do out[n+i+1]=v end
    return out
end
function util.sub(a,first,last)
    local out=array(math.max(0,last-first))
    for i=first,last-1 do out[i-first+1]=element(a,i) end
    return out
end
function util.trimLeft(a,n) if a then return util.sub(a,n,length(a)) end end
function util.trimRight(a,n) if a then return util.sub(a,0,length(a)-n) end end
function util.insertAt(a,i,v)
    assert(i>=0 and i<length(a),'invalid insertion point')
    for k=length(a)-1,i+1,-1 do put(a,k,element(a,k-1)) end
    put(a,i,v)
    return a
end
function util.arrayAdd(a,b)
    for i,v in walk(a) do put(a,i,(v+element(b,i)+2147483648)%4294967296-2147483648) end
    return a
end
function util.toArray(list)
    if length(list)>0 then return util.arrayCopy(array(length(list)),list) end
end
function util.forEach(a,...)
    local arg,fn=...
    if select('#',...)==1 then
        for _,v in walk(a) do invoke(arg,'accept',v) end
    else
        for _,v in walk(a) do invoke(fn,'accept',v,arg) end
    end
end
function util.forEachReplace(a,fn)
    for i,v in walk(a) do put(a,i,invoke(fn,'apply',v)) end
end
function util.getOrCreate(map,key,supplier)
    local current=map:get(key)
    if current==nil then current=invoke(supplier,'get'); map:put(key,current) end
    return current
end
function util.generateNameToEnumLookUpTable(kind,name)
    local result=ObjectMap.new()
    for _,v in walk(kind.values()) do result:put(invoke(name,'apply',v),v) end
    return result
end
local cmp={}
util.Comparators=cmp
function cmp.referencesEqual(a,b) return rawequal(a,b) and 0 or 1 end
function cmp.objectsEqual(a,b)
    if a~=nil and (rawequal(a,b) or type(a)=='table' and a.equals and a:equals(b)) then return 0 end
    return 1
end
function cmp.equalsIgnoreCase(a,b) return a==b and 0 or 1 end
function util.sequenceEqual(a,b,compare)
    if length(a)~=length(b) then return false end
    for i,v in walk(a) do
        if invoke(compare or cmp.objectsEqual,'compare',v,element(b,i))~=0 then return false end
    end
    return true
end
function util.sort(list,compare)
    if list.isReadonly and list.convertST then return list:sort(compare) end
    local indexed={}
    for i,v in walk(list) do indexed[i+1]={index=i,value=v} end
    table.sort(indexed,function(a,b)
        local order=invoke(compare,'compare',a.value,b.value)
        return order<0 or order==0 and a.index<b.index
    end)
    for i,row in ipairs(indexed) do put(list,i-1,row.value) end
end
function util.arrayToString(a,...)
    local fn,start,finish,delimiter=...
    if select('#',...)==3 then fn,start,finish,delimiter=nil,fn,start,finish end
    local text={}
    for i,v in walk(a) do
        if fn then v=invoke(fn,'apply',v) end
        text[i+1]=v==nil and 'null' or tostring(v)
    end
    return (start or '{')..table.concat(text,delimiter or '\r\n')..(finish or '}')
end
return {impl=util,walk=walk,invoke=invoke,array=array,put=put}
"#;

const CONVERSIONS: &str = r#"
local shared=...
local util,walk,invoke,array,put=shared.impl,shared.walk,shared.invoke,shared.array,shared.put
local converted,iterable={},{}
local listMT={__index=converted,__metatable=false}
local itMT={__index=iterable,__metatable=false}
local records=setmetatable({},{__mode='k'})
PZConvertList,PZConvertIterable={},{}
function PZConvertList.new(source,forward,reverse)
    local out=setmetatable({},listMT)
    records[out]={source=assert(source),forward=forward,reverse=reverse}
    return out
end
function converted:isReadonly() return not records[self].reverse end
function converted:size() return records[self].source:size() end
function converted:isEmpty() return self:size()==0 end
function converted:convertST(v) return invoke(records[self].forward,'apply',v) end
function converted:convertTS(v)
    local fn=assert(records[self].reverse,'read-only converted list')
    return invoke(fn,'apply',v)
end
function converted:get(i) return self:convertST(records[self].source:get(i)) end
function converted:setS(i,value)
    local source=records[self].source
    local old=source:get(i)
    source:set(i,value)
    return old
end
function converted:set(i,v)
    local old=self:get(i)
    self:setS(i,self:convertTS(v))
    return old
end
function converted:toArray(dest)
    local n=self:size()
    if not dest then return util.arrayCopy(array(n),records[self].source) end
    local len=util.lengthOf(dest)
    for i=0,math.min(n,len)-1 do put(dest,i,self:get(i)) end
    if len>n then put(dest,n,nil) end
    return dest
end
function converted:indexOf(v)
    for i,value in walk(self) do
        if rawequal(v,value) or util.Comparators.objectsEqual(v,value)==0 then return i end
    end
    return -1
end
function converted:contains(v) return self:indexOf(v)~=-1 end
function converted:forEach(action) util.forEach(self,action) end
function converted:replaceAll(operator) util.forEachReplace(self,operator) end
function converted:sort(comparator)
    util.sort(records[self].source,function(a,b)
        return invoke(comparator,'compare',self:convertST(a),self:convertST(b))
    end)
end
function PZConvertIterable.new(source,converter)
    local out=setmetatable({},itMT)
    records[out]={source=assert(source),forward=converter}
    return out
end
local function iterator(source,fn)
    local nextEntry=walk(source)
    local ready,at,value=false
    local it={}
    function it:hasNext()
        if not ready then at,value=nextEntry(); ready=true end
        return at~=nil
    end
    function it:next()
        assert(self:hasNext(),'end of converted sequence')
        ready=false
        return invoke(fn,'apply',value)
    end
    return it
end
function converted:iterator()
    local r=records[self]
    return iterator(r.source,r.forward)
end
iterable.iterator=converted.iterator
util.itConvert=PZConvertIterable.new
function util.arrayConvert(to,from,fn)
    local append=to.clear and to.add
    if append then to:clear() end
    for i,v in walk(from) do
        local value=invoke(fn,'apply',v)
        if append then to:add(value) else put(to,i,value) end
    end
    return to
end
function util.listConvert(source,...)
    local dest,arg,fn=...
    local arity=select('#',...)
    if arity==1 then
        if source:isEmpty() then source=ArrayList.new() end
        return PZConvertList.new(source,dest)
    end
    if arity==2 then return util.arrayConvert(dest,source,arg) end
    dest:clear()
    for _,v in walk(source) do dest:add(invoke(fn,'convert',v,arg)) end
    return dest
end
PZArrayUtil=util
"#;

const VIEWS: &str = r#"
local shared,float=...
local util,walk,invoke,array,put=shared.impl,shared.walk,shared.invoke,shared.array,shared.put
local indexes=setmetatable({},{__mode='k'})
local base={}
local mt={__index=base,__metatable=false}
local function bind(source,primitive)
    local list=setmetatable({},mt)
    indexes[list]={source=assert(source),primitive=primitive}
    return list
end
function base:size() return util.lengthOf(indexes[self].source) end
function base:isEmpty() return self:size()==0 end
function base:get(i)
    assert(i>=0 and i<self:size() and i%1==0,'array index out of range')
    local record=indexes[self]
    local v=record.source[i+1]
    if record.primitive then return float(v) end
    return v
end
function base:set(i,v)
    local previous=self:get(i)
    local record=indexes[self]
    if record.primitive then v=float(v) end
    put(record.source,i,v)
    return previous
end
function base:toArray(dest)
    if not dest and indexes[self].primitive then return {indexes[self].source,n=1} end
    local n=self:size()
    local out=dest or array(n)
    local limit=util.lengthOf(out)
    util.arrayCopy(out,self,0,math.min(n,limit))
    if n<limit then put(out,n,nil) end
    return out
end
function base:indexOf(value)
    if indexes[self].primitive then
        if type(value)~='number' then return -1 end
        value=float(value)
    end
    return util.indexOf(self,self:size(),value)
end
function base:contains(v) return self:indexOf(v)>=0 end
function base:forEach(action) util.forEach(self,action) end
function base:replaceAll(fn) util.forEachReplace(self,fn) end
local function ordering(a,b)
    if a~=a then return b~=b and 0 or 1 end
    if b~=b then return -1 end
    if a==0 and b==0 then a,b=1/a,1/b end
    return a<b and -1 or a==b and 0 or 1
end
function base:sort(compare)
    if indexes[self].primitive then compare=ordering end
    util.sort(self,compare)
end
PrimitiveFloatList={new=function(source) return bind(source,true) end}
PZConvertArray={new=function(source,forward,reverse)
    return PZConvertList.new(bind(source,false),forward,reverse)
end}
local exhausted={}
function exhausted:hasNext() return false end
function exhausted:next() error('empty iterator') end
local empty={iterator=function() return exhausted end}
PZEmptyIterable={getInstance=function() return empty end}
function util.asList(values,primitive) return bind(values,primitive==true) end
function util.asSafeIterable(values,primitive)
    if values==nil then return empty end
    return util.asList(values,primitive)
end

local readonly,views={},setmetatable({},{__mode='k'})
local function immutable() error('unmodifiable collection') end
for _,k in ipairs({'add','set','remove','addAll','removeAll','removeIf','retainAll','clear','replaceAll','sort'}) do
    readonly[k]=immutable
end
local frozen={__index=readonly,__metatable=false,__tostring=function(v) return v:toString() end}
local function wrap(source,offset,n)
    assert(source and source.size,'missing list')
    if offset==nil and views[source] then return source end
    local list=setmetatable({},frozen)
    views[list]={source=source,offset=offset or 0,n=n,original=source:size()}
    return list
end
PZUnmodifiableList={wrap=wrap}
function readonly:size()
    local r=views[self]
    if r.n then assert(r.source:size()==r.original,'sublist invalidated'); return r.n end
    return r.source:size()
end
function readonly:isEmpty() return self:size()==0 end
function readonly:get(i)
    assert(i%1==0 and i>=0 and i<self:size(),'invalid list index')
    local r=views[self]
    return r.source:get(i+r.offset)
end
local function same(a,b)
    return rawequal(a,b) or util.Comparators.objectsEqual(a,b)==0
end
function readonly:equals(other)
    if self==other then return true end
    if type(other)~='table' or type(other.size)~='function' or not other.get or self:size()~=other:size() then return false end
    for i,v in walk(self) do if not same(v,other:get(i)) then return false end end
    return true
end
function readonly:indexOf(v)
    for i,value in walk(self) do if same(v,value) then return i end end
    return -1
end
function readonly:lastIndexOf(v)
    for i=self:size()-1,0,-1 do if same(v,self:get(i)) then return i end end
    return -1
end
function readonly:contains(v) return self:indexOf(v)~=-1 end
function readonly:containsAll(source)
    for _,v in walk(source) do if not self:contains(v) then return false end end
    return true
end
function readonly:subList(first,last)
    assert(first%1==0 and last%1==0 and first>=0 and last>=first and last<=self:size(),'invalid sublist range')
    return wrap(self,first,last-first)
end
function readonly:toArray(result)
    if type(result)=='function' or type(result)=='table' and result.apply then result=invoke(result,'apply',0) end
    local length,n=util.lengthOf(result),self:size()
    if not result or length<n then result=array(n) end
    util.arrayCopy(result,self)
    if length>n then put(result,n,nil) end
    return result
end
function readonly:toString()
    return util.arrayToString(self,function(v)
        if v==self then return '(this Collection)' end
        return v
    end,'[',']',', ')
end
function readonly:forEach(action) util.forEach(self,action) end
function readonly:listIterator(start)
    local list,cursor,expected=self,start or 0,self:size()
    assert(cursor%1==0 and cursor>=0 and cursor<=expected,'invalid iterator start')
    local it={remove=immutable,add=immutable,set=immutable}
    function it:nextIndex() return cursor end
    function it:previousIndex() return cursor-1 end
    function it:hasNext() return cursor<list:size() end
    function it:hasPrevious() return cursor>0 end
    function it:next()
        assert(list:size()==expected,'list changed during iteration')
        local value=list:get(cursor)
        cursor=cursor+1
        return value
    end
    function it:previous()
        assert(list:size()==expected,'list changed during iteration')
        local value=list:get(cursor-1)
        cursor=cursor-1
        return value
    end
    function it:forEachRemaining(action)
        while self:hasNext() do invoke(action,'accept',self:next()) end
    end
    return it
end
readonly.iterator=readonly.listIterator
shared.wrap=wrap
"#;
