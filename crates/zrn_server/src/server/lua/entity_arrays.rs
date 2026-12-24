use super::{Lua,Table,ChunkMode};

pub(super) fn long_value(lua: &Lua, n: i64) -> mlua::Result<mlua::Value> {
    // Match the ByteBuffer representation across the Lua 5.1 precision boundary.
    const SAFE: i64 = (1 << 53) - 1;
    if (-SAFE..=SAFE).contains(&n) {
        Ok(mlua::Value::Number(n as f64))
    } else {
        Ok(mlua::Value::String(lua.create_string(n.to_string())?))
    }
}

pub(super) fn long(v: mlua::Value) -> mlua::Result<i64> {
    match v {
        mlua::Value::Integer(n) => Ok(n as i64),
        mlua::Value::Number(n) if n.fract()==0. && n.abs()<9_007_199_254_740_992. => Ok(n as i64),
        mlua::Value::String(s) => s.to_str()?.parse().map_err(|_| super::bad()),
        _ => Err(super::bad()),
    }
}

fn calculate(lua:&Lua, (op,a,b):(u8,mlua::Value,mlua::Value))->mlua::Result<mlua::Value> {
    let n=long(a)?;
    let hash=(n as u64)^((n as u64)>>32);
    let value=match op {
        0=>n,
        1=>n.wrapping_add(long(b)?),
        2=>n.wrapping_mul(long(b)?),
        3=>return Ok(mlua::Value::Boolean(n<long(b)?)),
        4=>i64::from(hash as i32),
        5|6=>{
            let width=u32::try_from(long(b)?).map_err(|_| super::bad())?;
            if !(1..=30).contains(&width) { return Err(super::bad()); }
            let input=if op==5 {hash} else {n as i32 as i64 as u64};
            (input.wrapping_mul(0x9e3779b97f4a7c15)>>(64-width)) as i64
        }
        7=>i64::from(n as i32),
        8=>return Ok(mlua::Value::String(lua.create_string(n.to_string())?)),
        _=>return Err(super::bad()),
    };
    long_value(lua,value)
}

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let text_hash=lua.create_function(|_,s:String| Ok(s.encode_utf16()
        .fold(0i32,|h,c| h.wrapping_mul(31).wrapping_add(i32::from(c)))))?;
    let long=lua.create_function(calculate)?;
    lua.load(ARRAYS).set_mode(ChunkMode::Text).call::<()>((api.clone(),text_hash,long))?;
    let single=lua.create_function(|_,x:f32|Ok(x))?;
    lua.load(INDEXES).set_mode(ChunkMode::Text).call::<()>((api.clone(),single))?;
    lua.load(ASSOCIATIONS).set_mode(ChunkMode::Text).call::<()>(api.clone())
}

const ARRAYS:&str=r#"
local api,hash,long=...
local array,view={},{}
local aMT={__index=array,__metatable=false}
local vMT={__index=view,__metatable=false}
local storage,hidden,iterators={},setmetatable({},{__mode='k'}),{}
local function nonnegative(n)
    assert(type(n)=='number' and n>=0 and n<=2147483647 and n%1==0,'invalid array length')
    return n
end
local function checked(n,limit)
    assert(nonnegative(n)<limit,'array index outside bounds')
    return n+1
end
-- Java array operations use zero-based indexes and capacity, including
-- null entries beyond the logical size of an Array or SnapshotArray.
local reflection={}
local reflected=setmetatable({},{__mode='k'})
api.typedArrays=reflection
function reflection.isArray(value) return type(value)=='table' and reflected[value]==true end
function reflection.newInstance(class,n)
    local data={n=nonnegative(n),componentType=class}
    reflected[data]=true
    return data
end
function reflection.getLength(a)
    return a.n or #a
end
function reflection.get(a,i)
    return a[checked(i,reflection.getLength(a))]
end
local function assignable(a,v)
    local class=a.componentType
    if v==nil or type(class)~='table' then return end
    if class.isInstance then
        assert(class:isInstance(v),'incompatible array element')
    elseif class.values and class.valueOf then
        assert(type(v)=='table' and v.getClass and v:getClass()==class,'incompatible enum element')
    end
end
function reflection.set(a,i,v)
    local at=checked(i,reflection.getLength(a))
    assignable(a,v)
    a[at]=v
end
local function bound(v)
    if type(v)~='table' then return nil end
    return hidden[v] or (v[storage] and v)
end
local function count(v)
    local owner=bound(v)
    if owner then return owner.live and #owner.items or owner.size end
    if type(v.size)=='function' then return v:size() end
    return v.n or #v
end
local function get(v,i)
    local owner=bound(v)
    if owner then checked(i,count(owner)) return reflection.get(owner.items,i) end
    if v.get then return v:get(i) end
    return v[i+1]
end
local function same(a,b,identity)
    if rawequal(a,b) then return true end
    return not identity and type(a)=='table' and a.equals and a:equals(b) or false
end
local function construct(ordered,n,componentType)
    return setmetatable({ordered=ordered,size=0,items=reflection.newInstance(componentType,n),
        componentType=componentType,[storage]=true},aMT)
end
Array={}
function Array.new(a,b,c,d)
    if type(a)=='boolean' then
        if type(b)=='number' then return construct(a,b,c) end
        local out=construct(a,d)
        out:addAll(b,c,d)
        return out
    end
    if a==nil or type(a)=='number' then return construct(true,a or 16) end
    if type(a)=='table' and a.getSimpleName then return construct(true,16,a) end
    local owner=bound(a)
    local out=construct(not owner or owner.ordered,count(a),a.componentType)
    out:addAll(a)
    return out
end
function Array.of(a,b,c)
    if type(a)=='boolean' then return construct(a,b,c) end
    return construct(true,16,a)
end
function Array.with(...)
    if select('#',...)==1 and type((...))=='table' then return Array.new((...)) end
    local out=construct(true,select('#',...))
    out:add(...)
    return out
end
ImmutableArray={}
function ImmutableArray.new(a)
    local result=setmetatable({},vMT)
    hidden[result]=assert(bound(a),'array required')
    return result
end
function api.immutableEntities(entries)
    local a=construct(false,0)
    a.live,a.items=true,entries
    return ImmutableArray.new(a)
end
function view:size() return count(self) end
function array:get(i) return get(self,i) end
function array:set(i,v) checked(i,self.size) reflection.set(self.items,i,v) end
function array:resize(n)
    local new=reflection.newInstance(self.componentType,n)
    for i=1,math.min(n,self.size) do new[i]=self.items[i] end
    self.items=new
    return new
end
function array:ensureCapacity(extra)
    local needed=self.size+nonnegative(extra)
    if needed>self.items.n then self:resize(math.max(8,needed,math.floor(self.size*1.75))) end
    return self.items
end
function array:shrink()
    if self.items.n~=self.size then self:resize(self.size) end
    return self.items
end
function array:truncate(n)
    if nonnegative(n)>=self.size then return end
    for i=n+1,self.size do self.items[i]=nil end
    self.size=n
end
function array:setSize(n)
    self:truncate(n)
    if n>self.items.n then self:resize(math.max(8,n)) end
    self.size=n
    return self.items
end
function array:add(...)
    local n=select('#',...)
    self:ensureCapacity(n)
    for i=1,n do reflection.set(self.items,self.size+i-1,select(i,...)) end
    self.size=self.size+n
end
function array:addAll(src,start,n)
    start=nonnegative(start or 0)
    n=nonnegative(n or (count(src)-start))
    assert(start+n<=count(src),'invalid source range')
    self:ensureCapacity(n)
    for i=1,n do reflection.set(self.items,self.size+i-1,get(src,start+i-1)) end
    self.size=self.size+n
end
function array:insertRange(i,n)
    checked(i,self.size+1)
    self:ensureCapacity(n)
    for j=self.size,i+1,-1 do self.items[j+n]=self.items[j] end
    self.size=self.size+n
end
function array:insert(i,value)
    checked(i,self.size+1)
    assignable(self.items,value)
    if self.ordered then self:insertRange(i,1)
    else
        self:ensureCapacity(1)
        self.size=self.size+1
        self.items[self.size]=self.items[i+1]
    end
    self.items[i+1]=value
end
function array:swap(a,b)
    local i,j=checked(a,self.size),checked(b,self.size)
    local data=self.items
    data[i],data[j]=data[j],data[i]
end
function array:indexOf(value,identity)
    for i=0,count(self)-1 do if same(value,get(self,i),identity) then return i end end
    return -1
end
function array:lastIndexOf(value,identity)
    for i=count(self)-1,0,-1 do if same(value,get(self,i),identity) then return i end end
    return -1
end
function array:contains(value,identity) return self:indexOf(value,identity)~=-1 end
function array:containsAll(other,identity)
    for i=0,count(other)-1 do if not self:contains(get(other,i),identity) then return false end end
    return true
end
function array:containsAny(other,identity)
    for i=0,count(other)-1 do if self:contains(get(other,i),identity) then return true end end
    return false
end
function array:removeRange(first,last)
    checked(first,self.size)
    checked(last,self.size)
    assert(first<=last,'invalid removal range')
    local final=self.size-(last-first+1)
    local src=self.ordered and last+1 or math.max(final,last+1)
    for i=src+1,self.size do self.items[first+i-src]=self.items[i] end
    self:truncate(final)
end
function array:removeIndex(i)
    local old=self:get(i)
    self:removeRange(i,i)
    return old
end
function array:removeValue(v,identity)
    local i=self:indexOf(v,identity)
    if i<0 then return false end
    self:removeIndex(i)
    return true
end
function array:removeAll(other,identity)
    local size=self.size
    if bound(other)==self then self:clear()
    else for i=0,count(other)-1 do self:removeValue(get(other,i),identity) end end
    return self.size~=size
end
function array:pop() return self:removeIndex(self.size-1) end
function array:peek() return get(self,count(self)-1) end
function array:first() return get(self,0) end
function array:notEmpty() return count(self)>0 end
function array:isEmpty() return count(self)==0 end
function array:clear() self:truncate(0) end
function array:random()
    local n=count(self)
    if n==0 then return nil end
    return get(self,n==1 and 0 or ZombRand(0,n-1))
end
function array:reverse()
    for i=0,math.floor(self.size/2)-1 do self:swap(i,self.size-1-i) end
end
function array:shuffle()
    for i=self.size-1,1,-1 do self:swap(i,ZombRand(i)) end
end
function array:toArray(class)
    local data=reflection.newInstance(class or bound(self).componentType,count(self))
    for i=0,data.n-1 do reflection.set(data,i,get(self,i)) end
    return data
end
function array:toString(sep)
    local text={}
    for i=0,count(self)-1 do
        local v=get(self,i)
        text[i+1]=v==nil and 'null' or (v==self and '(this Array)' or tostring(v))
    end
    if sep~=nil then return table.concat(text,sep) end
    return '['..table.concat(text,', ')..']'
end
aMT.__tostring,vMT.__tostring=array.toString,array.toString
local identities=setmetatable({},{__mode='k'})
local lastId=0
local function code(v)
    if v==nil then return 0 end
    if type(v)=='number' then return math.modf(v) end
    if type(v)=='boolean' then return v and 1231 or 1237 end
    if type(v)=='string' then return hash(v) end
    if type(v)=='table' and v.hashCode then return v:hashCode() end
    if not identities[v] then lastId=lastId+1; identities[v]=lastId end
    return identities[v]
end
local function int(n) return (n+2147483648)%4294967296-2147483648 end
function array:hashCode()
    if not bound(self).ordered then
        local owner=bound(self)
        if not identities[owner] then lastId=lastId+1; identities[owner]=lastId end
        return identities[owner]
    end
    local h=1
    for i=0,count(self)-1 do h=int(31*h+code(get(self,i))) end
    return h
end
local function equal(a,b,identity)
    if rawequal(a,b) then return true end
    if not a.ordered or not bound(b) or not b.ordered or count(a)~=count(b) then return false end
    for i=0,count(a)-1 do if not same(get(a,i),get(b,i),identity) then return false end end
    return true
end
function array:equals(other) return equal(self,other,false) end
function array:equalsIdentity(other) return equal(self,other,true) end
function view:equals(other) return bound(self):equals(other) end
local function compare(c,a,b)
    if type(c)=='function' then return c(a,b) end
    if c then return c:compare(a,b) end
    if type(a)=='table' then return a:compareTo(b) end
    return a==b and 0 or (a<b and -1 or 1)
end
function array:sort(c)
    local entries={}
    for i=1,self.size do entries[i]={index=i,value=self.items[i]} end
    table.sort(entries,function(x,y)
        local order=compare(c,x.value,y.value)
        if order==0 then return x.index<y.index end
        return order<0
    end)
    for i,v in ipairs(entries) do self.items[i]=v.value end
end
local function median(c,items,l,r)
    local m=math.floor((l+r)/2)
    local x,y,z=items[l],items[m],items[r]
    if compare(c,x,y)>0 then
        if compare(c,y,z)>0 then return m end
        return compare(c,x,z)>0 and r or l
    end
    if compare(c,x,z)>0 then return l end
    return compare(c,y,z)>0 and r or m
end
local function swap(a,i,j) a[i],a[j]=a[j],a[i] end
local function partition(c,a,l,r)
    local pivot=median(c,a,l,r)
    local value=a[pivot]
    swap(a,pivot,r)
    local at=l
    for i=l,r-1 do
        if compare(c,a[i],value)<0 then swap(a,at,i); at=at+1 end
    end
    swap(a,r,at)
    return at
end
function array:selectRankedIndex(c,k)
    assert(nonnegative(k)>0 and k<=self.size,'rank outside array')
    local l,r,a=1,self.size,self.items
    if k==1 or k==r then
        local at=1
        for i=2,r do
            local order=compare(c,a[i],a[at])
            if (k==1 and order<0) or (k==r and order>0) then at=i end
        end
        return at-1
    end
    while l<r do
        local at=partition(c,a,l,r)
        if at==k then return at-1 end
        if k<at then r=at-1 else l=at+1 end
    end
    return l-1
end
function array:selectRanked(c,k) return self:get(self:selectRankedIndex(c,k)) end
local it={}
local iMT={__index=it,__metatable=false}
function it:reset() self.index=0 end
function it:hasNext()
    assert(self.valid,'nested array iterator')
    return self.index<count(self.source)
end
function it:next()
    assert(self:hasNext(),'end of array')
    local index=self.index
    self.index=index+1
    return get(self.source,index)
end
function it:remove()
    assert(self.valid and self.mutable and self.index>0,'iterator removal not allowed')
    self.index=self.index-1
    self.source:removeIndex(self.index)
end
function it:iterator() return self end
local function reader(self)
    local pair=self[iterators]
    if not pair then
        local function cursor()
            return setmetatable({source=self,index=0,valid=false,mutable=self[storage]==true},iMT)
        end
        pair={cursor(),cursor()}
        self[iterators]=pair
    end
    local index=pair[1].valid and 2 or 1
    pair[3-index].valid=false
    local active=pair[index]
    active.valid=true
    active:reset()
    return active
end
array.iterator=reader
local predicate,filtered={},{}
local fMT={__index=filtered,__metatable=false}
local pMT={__index=predicate,__metatable=false}
function predicate:set(source,fn)
    self.source,self.fn=source,fn
end
function predicate:iterator()
    if not self.active then self.active=setmetatable({},fMT) end
    self.active:set(self.source:iterator(),self.fn)
    return self.active
end
function filtered:set(source,fn)
    self.cursor,self.fn=source,fn
    self.finished,self.peeked,self.ready,self.value=false,false,false,nil
end
function filtered:hasNext()
    if self.finished then return false end
    if self.ready then return true end
    self.peeked=true
    while self.cursor:hasNext() do
        local value=self.cursor:next()
        local matched
        if type(self.fn)=='function' then matched=self.fn(value) else matched=self.fn:evaluate(value) end
        if matched then self.ready,self.value=true,value; return true end
    end
    self.finished=true
    return false
end
function filtered:next()
    if not self:hasNext() then return nil end
    local v=self.value
    self.peeked,self.ready,self.value=false,false,nil
    return v
end
function filtered:remove()
    assert(not self.peeked,'cannot remove after lookahead')
    self.cursor:remove()
end
function array:select(fn)
    local result=setmetatable({},pMT)
    result:set(self,fn)
    return result
end
for _,name in ipairs({'get','contains','indexOf','lastIndexOf','peek','first','random','toArray',
    'hashCode','toString','iterator','notEmpty','isEmpty'}) do view[name]=array[name] end
api.entityCode=code
api.entityEqual=same
local numbers={}
local numeric={__index=function(_,key) return numbers[key] or array[key] end,
    __metatable=false,__tostring=function(a) return a:toString() end}
local function canon(n) return long(0,n,nil) end
local function fresh(ordered,capacity)
    return setmetatable({items={n=nonnegative(capacity)},size=0,ordered=ordered,[storage]=true,longs=true},numeric)
end
LongArray={}
function LongArray.new(a,b,start,n)
    if type(a)=='boolean' and type(b)=='number' then return fresh(a,b) end
    if a==nil or type(a)=='number' then return fresh(true,a or 16) end
    if type(a)=='table' then b,a=a,a.ordered~=false end
    local result=fresh(a,n or count(b))
    result:addAll(b,start,n)
    return result
end
function LongArray.with(...)
    if select('#',...)==1 and type((...))=='table' then return LongArray.new((...)) end
    local a=fresh(true,select('#',...))
    a:add(...)
    return a
end
function numbers:get(i) return self.items[checked(i,self.size)] or 0 end
function numbers:set(i,v) self.items[checked(i,self.size)]=canon(v) end
function numbers:setSize(n)
    if nonnegative(n)>self.items.n then self:resize(math.max(8,n)) end
    for i=self.size+1,n do if self.items[i]==nil then self.items[i]=0 end end
    self.size=n
    return self.items
end
function numbers:truncate(n) self.size=math.min(self.size,nonnegative(n)) end
function numbers:add(...)
    local n=select('#',...)
    self:ensureCapacity(n)
    for i=1,n do self.items[self.size+i]=canon(select(i,...)) end
    self.size=self.size+n
end
function numbers:addAll(src,start,n)
    start=nonnegative(start or 0)
    n=nonnegative(n or count(src)-start)
    assert(start+n<=count(src),'invalid long array range')
    self:ensureCapacity(n)
    for i=1,n do self.items[self.size+i]=canon(get(src,start+i-1)) end
    self.size=self.size+n
end
local function adjust(self,op,index,value)
    if value~=nil then self:set(index,long(op,self:get(index),value)); return end
    local operand=canon(index)
    for i=1,self.size do self.items[i]=long(op,self.items[i],operand) end
end
function numbers:incr(i,v) adjust(self,1,i,v) end
function numbers:mul(i,v) adjust(self,2,i,v) end
function numbers:insert(i,v) return array.insert(self,i,canon(v)) end
function numbers:insertRange(index,n)
    array.insertRange(self,index,n)
    for i=index+1,index+n do self.items[i]=self.items[i] or 0 end
end
function numbers:indexOf(v) return array.indexOf(self,canon(v),true) end
function numbers:lastIndexOf(v) return array.lastIndexOf(self,canon(v),true) end
function numbers:sort()
    local data={}
    for i=1,self.size do data[i]=self.items[i] end
    table.sort(data,function(x,y) return long(3,x,y) end)
    for i=1,self.size do self.items[i]=data[i] end
end
function numbers:random()
    if self.size==0 then return 0 end
    return array.random(self)
end
function numbers:hashCode()
    if not self.ordered then return array.hashCode(self) end
    local h=1
    for i=1,self.size do h=int(h*31+long(4,self.items[i],nil)) end
    return h
end
function numbers:equals(other)
    return type(other)=='table' and other.longs==true and equal(self,other,true)
end
function numbers:toString(separator)
    local values={}
    for i=1,self.size do values[i]=long(8,self.items[i],nil) end
    if separator~=nil then return table.concat(values,separator) end
    return '['..table.concat(values,', ')..']'
end
api.longOperation=long
-- Backing arrays are pinned only between begin/end. Appending does not
-- change the caller's original prefix. Reordering or removing does.
local snapshot={}
local smt={__index=function(_,name) return snapshot[name] or array[name] end,
    __metatable=false,__tostring=array.toString}
local function snapshotOf(a)
    return setmetatable({ordered=a.ordered,size=a.size,items=a.items,[storage]=true,
        componentType=a.componentType,snapshots=0},smt)
end
SnapshotArray={}
function SnapshotArray.new(...) return snapshotOf(Array.new(...)) end
function SnapshotArray.with(...) return snapshotOf(Array.with(...)) end
function snapshot:modified()
    if self.snapshot~=self.items then return end
    local recycled=self.recycled
    if recycled and recycled.n>=self.size then
        for i=1,self.size do recycled[i]=self.items[i] end
        self.items,self.recycled=recycled,nil
    else self:resize(self.items.n) end
end
function snapshot:begin()
    self:modified()
    self.snapshot=self.items
    self.snapshots=self.snapshots+1
    return self.items
end
snapshot['end']=function(self)
    self.snapshots=math.max(0,self.snapshots-1)
    if self.snapshot and self.snapshot~=self.items and self.snapshots==0 then
        self.recycled=self.snapshot
        for i in pairs(self.recycled) do
            if type(i)=='number' then self.recycled[i]=nil end
        end
    end
    self.snapshot=nil
end
for _,name in ipairs({'set','insert','insertRange','swap','removeValue','removeIndex',
    'removeRange','removeAll','pop','clear','sort','reverse','shuffle','truncate','setSize'}) do
    local change=array[name]
    snapshot[name]=function(self,...)
        self:modified()
        return change(self,...)
    end
end
"#;
const INDEXES:&str=r#"
-- Separate chaining is unnecessary for the entity indexes. Zero is the
-- extra slot of a long-keyed map. All other slots use linear probing.
local api,float=...
local code,same,long=api.entityCode,api.entityEqual,api.longOperation
local common,map,set,iter={},{},{},{}
local mapMT={__index=function(_,k) return map[k] or common[k] end,__metatable=false}
local setMT={__index=function(_,k) return set[k] or common[k] end,__metatable=false}
local iterMT={__index=iter,__metatable=false}
local function shape(n,load)
    assert(n%1==0 and n>=0 and n<=1073741824 and load>0 and load<1,'invalid index capacity')
    local need=math.ceil(float(float(n)/load))
    local width,bits=2,1
    while width<need do width,bits=width*2,bits+1 end
    assert(bits<=30,'oversized entity index')
    return width,bits
end
local function initialize(t,n,bits)
    t.capacity,t.bits,t.mask=n,bits,n-1
    t.threshold=math.floor(float(n*t.loadFactor))
    t.slots,t.data={},{}
end
local function create(kind,n,load)
    local copy
    if type(n)=='table' then
        copy=n
        assert(n.kind==kind,'incompatible index')
        load=n.loadFactor
        n=n.size
    end
    load=float(load or 0.8)
    local t=setmetatable({kind=kind,longs=kind=='long',loadFactor=load,size=0,cursors={}},
        kind=='set' and setMT or mapMT)
    initialize(t,shape(n or 51,load))
    if copy then
        if kind=='set' then t:addAll(copy) else t:putAll(copy) end
    end
    return t
end
ObjectMap={new=function(n,f) return create('object',n,f) end}
ObjectSet={new=function(n,f) return create('set',n,f) end}
LongMap={new=function(n,f) return create('long',n,f) end}
function ObjectSet.tableSize(n,f) return (shape(n,float(f))) end
local function canonical(t,k)
    if t.longs then return long(0,k,nil) end
    assert(k~=nil,'null map key')
    return k
end
function common:place(k)
    if self.longs then return long(5,k,self.bits) end
    return long(6,code(k),self.bits)
end
local function locate(t,k)
    if t.longs and k==0 then return 0,t.slots[0]~=nil end
    local i=t:place(k)+1
    while t.slots[i]~=nil do
        if same(k,t.slots[i],false) then return i,true end
        i=i%t.capacity+1
    end
    return i,false
end
function common:locateKey(key)
    local i,found=locate(self,canonical(self,key))
    if found then return i-1 end
    return -i
end
local function putResize(t,k,v)
    local i=locate(t,k)
    t.slots[i],t.data[i]=k,v
end
local function resize(t,n,bits)
    local slots,data,old=t.slots,t.data,t.capacity
    initialize(t,n,bits)
    t.slots[0],t.data[0]=slots[0],data[0]
    for i=1,old do
        if slots[i]~=nil then putResize(t,slots[i],data[i]) end
    end
end
function common:ensureCapacity(n)
    assert(n>=0)
    local cap,bits=shape(self.size+n,self.loadFactor)
    if cap>self.capacity then resize(self,cap,bits) end
end
function common:shrink(n)
    assert(n>=0)
    local cap,bits=shape(math.max(n,self.size),self.loadFactor)
    if cap<self.capacity then resize(self,cap,bits) end
end
function common:clear(n)
    if n~=nil then
        local cap,bits=shape(n,self.loadFactor)
        if cap<self.capacity then initialize(self,cap,bits) end
    end
    self.slots,self.data,self.size={},{},0
end
function common:notEmpty() return self.size~=0 end
function common:isEmpty() return self.size==0 end
local function write(t,key,value)
    local k=canonical(t,key)
    local i,found=locate(t,k)
    local old=t.data[i]
    if found then t.data[i]=value; return old,false end
    if i~=0 and t.size+1>=t.threshold then assert(t.bits<30,'index capacity exceeded') end
    t.slots[i],t.data[i],t.size=k,value,t.size+1
    if i~=0 and t.size>=t.threshold then resize(t,t.capacity*2,t.bits+1) end
    return nil,true
end
function map:put(k,v) return (write(self,k,v)) end
function map:putAll(other)
    if self==other then return end
    self:ensureCapacity(other.size)
    for i=0,other.capacity do
        if other.slots[i]~=nil then self:put(other.slots[i],other.data[i]) end
    end
end
function common:get(key,fallback)
    local i,found=locate(self,canonical(self,key))
    if not found then return fallback end
    if self.kind=='set' then return self.slots[i] end
    return self.data[i]
end
function common:containsKey(key)
    local _,found=locate(self,canonical(self,key))
    return found
end
set.contains=common.containsKey
function map:findKey(value,identity,fallback)
    if self.slots[0]~=nil and same(value,self.data[0],identity) then return 0 end
    for i=self.capacity,1,-1 do
        if self.slots[i]~=nil and same(value,self.data[i],identity) then return self.slots[i] end
    end
    return fallback
end
function map:containsValue(value,identity) return self:findKey(value,identity)~=nil end
local function erase(t,index)
    local hole=index
    if index~=0 then
        local scan=index%t.capacity+1
        while t.slots[scan]~=nil do
            local ideal=t:place(t.slots[scan])+1
            if (scan-ideal)%t.capacity>(hole-ideal)%t.capacity then
                t.slots[hole],t.data[hole]=t.slots[scan],t.data[scan]
                hole=scan
            end
            scan=scan%t.capacity+1
        end
    end
    t.slots[hole],t.data[hole]=nil,nil
    t.size=t.size-1
    return hole~=index
end
function common:remove(key)
    local i,found=locate(self,canonical(self,key))
    if self.kind=='set' then
        if found then erase(self,i) end
        return found
    end
    if not found then return nil end
    local v=self.data[i]
    erase(self,i)
    return v
end
function set:add(key)
    local _,added=write(self,key,true)
    return added
end
function set:addAll(src,start,n)
    if self==src then return false end
    local old=self.size
    if src.kind=='set' then
        self:ensureCapacity(src.size)
        for i=1,src.capacity do if src.slots[i]~=nil then self:add(src.slots[i]) end end
    else
        local length=type(src.size)=='function' and src:size() or src.size or src.n or #src
        start=start or 0
        n=n or length-start
        assert(start>=0 and n>=0 and start+n<=length)
        self:ensureCapacity(n)
        for i=start,start+n-1 do
            if src.get then self:add(src:get(i)) else self:add(src[i+1]) end
        end
    end
    return self.size~=old
end
function ObjectSet.with(...)
    local t=ObjectSet.new(select('#',...))
    if select('#',...)==1 and type((...))=='table' then t:addAll((...))
    else for i=1,select('#',...) do t:add(select(i,...)) end end
    return t
end
function set:first()
    for i=1,self.capacity do if self.slots[i]~=nil then return self.slots[i] end end
    error('empty object set')
end
local function signed(n) return (n+2147483648)%4294967296-2147483648 end
function common:hashCode()
    local h=self.size
    for i=0,self.capacity do
        local k=self.slots[i]
        if k~=nil then
            h=signed(h+(self.longs and long(7,k,nil)*31 or code(k)))
            if self.kind~='set' then h=signed(h+code(self.data[i])) end
        end
    end
    return h
end
local function equal(t,other,identity)
    if t==other then return true end
    if type(other)~='table' or t.kind~=other.kind or t.size~=other.size then return false end
    for i=0,t.capacity do
        local k=t.slots[i]
        if k~=nil then
            if not other:containsKey(k) then return false end
            if t.kind~='set' and not same(t.data[i],other:get(k),identity) then return false end
        end
    end
    return true
end
function common:equals(other) return equal(self,other,false) end
function map:equalsIdentity(other) return equal(self,other,true) end
local function label(t,v)
    if rawequal(v,t) then return '(this)' end
    if v==nil then return 'null' end
    return tostring(v)
end
function common:toString(separator,braces)
    local out={}
    local function emit(i)
        local k=self.slots[i]
        if k==nil then return end
        local s=self.longs and long(8,k,nil) or label(self,k)
        if self.kind~='set' then s=s..'='..label(self,self.data[i]) end
        out[#out+1]=s
    end
    if self.longs then emit(0) end
    for i=self.capacity,1,-1 do emit(i) end
    local s=table.concat(out,separator or ', ')
    if self.longs then return '['..s..']' end
    if braces or separator==nil then return '{'..s..'}' end
    return s
end
mapMT.__tostring,setMT.__tostring=common.toString,common.toString
local entryMT={__metatable=false,__tostring=function(v)
    return label(v,v.key)..'='..label(v,v.value)
end}
entryMT.__index={toString=entryMT.__tostring}
function iter:findNextIndex()
    local t=self.owner
    local i=self.nextIndex+1
    while i<=t.capacity and t.slots[i]==nil do i=i+1 end
    self.nextIndex=i
end
function iter:reset()
    self.current=nil
    self.nextIndex=self.owner.longs and -1 or 0
    self:findNextIndex()
end
function iter:iterator() return self end
function iter:hasNext()
    assert(self.valid,'nested entity iterator')
    return self.nextIndex<=self.owner.capacity
end
function iter:next()
    assert(self:hasNext(),'end of entity iterator')
    local i=self.nextIndex
    self.current=i
    self:findNextIndex()
    local k,v=self.owner.slots[i],self.owner.data[i]
    if self.mode=='keys' then return k end
    if self.mode=='values' then return v end
    local e=self.entry
    e.key,e.value=k,v
    return e
end
function iter:remove()
    assert(self.valid and self.current~=nil,'next must be called before remove')
    if erase(self.owner,self.current) then self.nextIndex=self.nextIndex-1 end
    self.current=nil
end
function iter:toArray(result)
    assert(self.mode~='entries')
    result=result or (self.mode=='keys' and self.owner.longs and LongArray.new(self.owner.size)
        or Array.new(self.owner.size))
    while self:hasNext() do result:add(self:next()) end
    return result
end
local function cursor(t,mode)
    local pair=t.cursors[mode]
    if not pair then
        local function new()
            return setmetatable({owner=t,mode=mode,entry=setmetatable({},entryMT)},iterMT)
        end
        pair={new(),new()}
        t.cursors[mode]=pair
    end
    local i=pair[1].valid and 2 or 1
    pair[3-i].valid=false
    local active=pair[i]
    active.valid=true
    active:reset()
    return active
end
function map:keys() return cursor(self,'keys') end
function map:values() return cursor(self,'values') end
function map:entries() return cursor(self,'entries') end
map.iterator=map.entries
function set:iterator() return cursor(self,'keys') end
"#;
const ASSOCIATIONS:&str=r#"
local api=...
local code,equal=api.entityCode,api.entityEqual
local defaultCapacity=10
local m,e={},{}
local base={__index=m,__metatable=false}
local typed={__index=function(_,k) return e[k] or m[k] end,__metatable=false}
local function cap(n)
    assert(type(n)=='number' and n>=0 and n<=1073741823 and n%1==0,'invalid association capacity')
    return n*2
end
AssocArray={}
function AssocArray.new(initial)
    return setmetatable({data={},length=0,changes=0,capacity=cap(initial or 0),fresh=initial==nil},base)
end
AssocEnumArray={}
function AssocEnumArray.new(kind,initial)
    local entries=kind.values()
    local ranks={}
    for i,token in ipairs(entries) do ranks[token]=i end
    return setmetatable({data={},length=0,changes=0,capacity=cap(initial or 0),fresh=initial==nil,
        ranks=ranks,present={},enum=entries},typed)
end
function m:trimToSize()
    self.changes=self.changes+1
    if self:realSize()<self.capacity then self.fresh=false; self.capacity=self:realSize() end
end
local function grow(self,n)
    local min=cap(n or self.length+1)
    if self.fresh then self.capacity=math.max(defaultCapacity,min)
    else self.capacity=math.max(min,self.capacity+math.floor(self.capacity/2)) end
    self.fresh=false
    return self.data
end
function m:ensureCapacity(n)
    if cap(n)>self.capacity and (not self.fresh or n>defaultCapacity) then self.changes=self.changes+1; grow(self,n) end
end
function m:getBackingSize() return self.capacity end
function m:size() return self.length end
function m:realSize() return 2*self.length end
function m:realKeyIndex(i) return 2*i end
function m:realValueIndex(i) return 2*i+1 end
function m:isEmpty() return self.length==0 end
function m:indexOfRange(v,start,stop,offset)
    if v~=nil then
        for i=start+offset,stop-1,2 do
            if equal(v,self.data[i+1],false) then return (i-offset)/2 end
        end
    end
    return -1
end
function m:lastIndexOfRange(v,start,stop,offset)
    if v~=nil then
        for i=stop-offset-1,start,-2 do
            if equal(v,self.data[i+1],false) then return (i-1+offset)/2 end
        end
    end
    return -1
end
function m:indexOfKey(v) return self:indexOfRange(v,0,self:realSize(),0) end
function m:indexOfValue(v) return self:indexOfRange(v,0,self:realSize(),1) end
function m:lastIndexOfKey(v) return self:lastIndexOfRange(v,0,self:realSize(),1) end
function m:lastIndexOfValue(v) return self:lastIndexOfRange(v,0,self:realSize(),0) end
function m:containsKey(key) return self:indexOfKey(key)>=0 end
function m:containsValue(val) return self:indexOfValue(val)>=0 end
local function enumKey(self,key)
    if key~=nil and not self.ranks[key] then
        assert(type(key)=='table' and type(key.ordinal)=='function','expected enum key')
    end
    return key
end
function e:containsKey(key) return self.present[enumKey(self,key)]==true end
function e:put(key,value) return m.put(self,enumKey(self,key),value) end
function e:add(...)
    if select('#',...)==3 then
        local i,key,value=...
        return m.add(self,i,enumKey(self,key),value)
    end
    local key,value=...
    return m.add(self,enumKey(self,key),value)
end
function e:remove(key) return m.remove(self,enumKey(self,key)) end
function e:equalsKeys(other)
    if self==other then return true end
    if not other or not other.present or other.length~=self.length then return false end
    for k in pairs(self.present) do if not other.present[k] then return false end end
    return true
end
function e:keys()
    local entries=ArrayList.new()
    for _,key in ipairs(self.enum) do if self.present[key] then entries:add(key) end end
    return entries:iterator()
end
function m:outOfBoundsMsg(i)
    return 'Index: '..tostring(i)..', Size: '..self.length
end
local function index(self,i,adding)
    if type(i)~='number' or i%1~=0 or i<0 or i>=self.length+(adding and 1 or 0) then
        error(self:outOfBoundsMsg(i))
    end
    return i*2+1
end
local function keyAt(es,i) return es[i*2+1] end
local function valueAt(es,i) return es[i*2+2] end
function m:keyData(i) return self.data[self:realKeyIndex(i)+1] end
function m:valueData(i) return self.data[self:realValueIndex(i)+1] end
function m:getKey(i) index(self,i); return self:keyData(i) end
function m:getValue(i) index(self,i); return self:valueData(i) end
function m:get(k)
    local i=self:indexOfKey(k)
    if i>=0 then return self:getValue(i) end
end
local function requirePair(self,k,v)
    assert(k~=nil and v~=nil,'association requires key and value')
    if self.ranks then assert(self.ranks[k],'incompatible enum key') end
end
local function replace(self,i,v)
    local at=index(self,i)+1
    local old=self.data[at]
    self.data[at]=v
    return old
end
function m:set(k,v)
    requirePair(self,k,v)
    return replace(self,self:indexOfKey(k),v)
end
function m:add(...)
    local indexed=select('#',...)==3
    local pos,k,v
    if indexed then pos,k,v=... else pos=self.length; k,v=... end
    requirePair(self,k,v)
    assert(not self:containsKey(k),'duplicate association key')
    local i=index(self,pos,true)
    local endAt=self:realSize()
    if endAt+2>self.capacity then grow(self) end
    local data=self.data
    for j=endAt,i,-1 do data[j+2]=data[j] end
    data[i],data[i+1]=k,v
    if self.present then self.present[k]=true end
    self.changes,self.length=self.changes+1,self.length+1
    if not indexed then return true end
end
function m:put(k,v)
    requirePair(self,k,v)
    local i=self:indexOfKey(k)
    if i>=0 then return replace(self,i,v) end
    self:add(k,v)
end
function m:removeIndex(i)
    local at=index(self,i)
    local data,last=self.data,self:realSize()
    local old=data[at+1]
    if self.present then self.present[data[at]]=nil end
    for j=at,last-2 do data[j]=data[j+2] end
    data[last-1],data[last]=nil,nil
    self.length,self.changes=self.length-1,self.changes+1
    return old
end
function m:remove(k)
    local i=self:indexOfKey(k)
    if i>=0 then return self:removeIndex(i) end
end
function m:clear()
    self.length,self.changes,self.data=0,self.changes+1,{}
    if self.present then self.present={} end
end
function m:equals(other) return rawequal(self,other) end
local function guard(self,expected)
    assert(self.changes==expected,'association modified during traversal')
end
function m:hashCodeRange(first,stop)
    assert(stop<=self.capacity,'association modified during hash')
    local h=1
    for i=first+1,stop do h=(h*31+code(self.data[i])+2147483648)%4294967296-2147483648 end
    return h
end
function m:hashCode()
    local before=self.changes
    local h=self:hashCodeRange(0,self:realSize())
    guard(self,before)
    return h
end
function m:forEach(action)
    local before,data=self.changes,self.data
    for i=0,self.length-1 do
        if type(action)=='function' then action(keyAt(data,i),valueAt(data,i))
        else action:accept(keyAt(data,i),valueAt(data,i)) end
        guard(self,before)
    end
end
local function merge(self,other,insert,update)
    for i=0,other:size()-1 do
        local k,v=other:getKey(i),other:getValue(i)
        if self:containsKey(k) then
            if update then self:set(k,v) end
        elseif insert then self:add(k,v) end
    end
end
function m:addAll(src) merge(self,src,true,false) end
function m:putAll(src) merge(self,src,true,true) end
function m:setAll(src) merge(self,src,false,true) end
"#;
