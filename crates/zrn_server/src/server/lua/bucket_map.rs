use super::{Lua,ChunkMode};
pub(super) fn install(lua:&Lua)->mlua::Result<()> {
    let hash=lua.create_function(|_,s:String|Ok(super::item_key_hash(&s)))?;
    lua.load(MAP).set_mode(ChunkMode::Text).call::<()>(hash)
}
// The core utility map is distinct from the Java collections facade.
// Its iterator exposes the occupied pair after advance(), with deleted
// slots retained up to the high-water mark in each bucket.
const MAP:&str=r#"
local stringHash=...
local class,map,bucket,iterator={},{},{},{}
CoreHashMap=class
local identity=setmetatable({},{__mode='k'})
local nextId=0
local function hash(k)
    assert(k~=nil,'null map key')
    local t=type(k)
    if t=='string' then return stringHash(k) end
    if t=='boolean' then return k and 1231 or 1237 end
    if t=='number' and k%1==0 then return k end
    if t=='table' and k.hashCode then
        local code=k:hashCode()
        assert(type(code)=='number' and code%1==0,'invalid hash code')
        return code
    end
    if not identity[k] then
        nextId=nextId+1
        identity[k]=nextId
    end
    return identity[k]
end
local same=Predicates.objectsEqual
local bm={__index=bucket,__metatable=false}
local im={__index=iterator,__metatable=false}
local mm={__index=map,__metatable=false}
local function newBucket()
    return setmetatable({keys={},values={},limit=0,count=0,last=0},bm)
end
function bucket:grow() self.limit=math.max(2,self.limit*2) end
function bucket:size() return self.last end
function bucket:clear()
    for i=1,self.last do self.keys[i],self.values[i]=nil,nil end
    self.count,self.last=0,0
end
function bucket:put(key,value)
    if self.count==self.limit then self:grow() end
    for i=1,self.limit do
        if self.keys[i]==nil then
            self.keys[i],self.values[i]=key,value
            self.count=self.count+1
            if self.last<i then self.last=i end
            return
        end
    end
    error('bucket is full')
end
function bucket:remove(key)
    for i=1,self.last do
        if self.keys[i]~=nil and same(self.keys[i],key) then
            local old=self.values[i]
            self.keys[i],self.values[i]=nil,nil
            self.count=self.count-1
            return old
        end
    end
end
function class.new()
    return setmetatable({capacity=2,elements=0,buckets={}},mm)
end
function map:clear()
    for _,b in pairs(self.buckets) do b:clear() end
    self.elements=0
end
function map:size() return self.elements end
function map:isEmpty() return self.elements==0 end
function map:get(key)
    local b=self.buckets[math.abs(hash(key))%self.capacity]
    if b then
        for i=1,b.last do
            if b.keys[i]~=nil and same(b.keys[i],key) then return b.values[i] end
        end
    end
end
function map:remove(key)
    local b=self.buckets[math.abs(hash(key))%self.capacity]
    if not b then return end
    local old=b:remove(key)
    if old~=nil then self.elements=self.elements-1 end
    return old
end
function map:grow()
    local before,n=self.buckets,self.capacity
    self.capacity,self.elements,self.buckets=n*2,0,{}
    for i=0,n-1 do
        local b=before[i]
        if b then
            for j=1,b.last do
                if b.keys[j]~=nil then self:put(b.keys[j],b.values[j]) end
            end
        end
    end
end
function map:put(key,value)
    if self.elements+1>=self.capacity then self:grow() end
    local old=self:remove(key)
    local i=math.abs(hash(key))%self.capacity
    local b=self.buckets[i]
    if not b then b=newBucket() self.buckets[i]=b end
    b:put(key,value)
    self.elements=self.elements+1
    return old
end
function iterator:reset()
    self.bucket,self.slot,self.seen=0,0,0
    self.key,self.value=nil,nil
    return self
end
function iterator:hasNext() return self.seen<self.map.elements end
function iterator:advance()
    while self.bucket<self.map.capacity do
        local b=self.map.buckets[self.bucket]
        if b then
            while self.slot<b.last do
                self.slot=self.slot+1
                local key=b.keys[self.slot]
                if key~=nil then
                    self.key,self.value=key,b.values[self.slot]
                    self.seen=self.seen+1
                    return true
                end
            end
        end
        self.bucket,self.slot=self.bucket+1,0
    end
    return false
end
function iterator:getKey() return self.key end
function iterator:getValue() return self.value end
function map:iterator() return setmetatable({map=self},im):reset() end
local function render(value)
    if value==nil then return 'null' end
    if type(value)=='table' and value.toString then return value:toString() end
    return tostring(value)
end
function map:toString()
    local it,parts=self:iterator(),{}
    while it:advance() do parts[#parts+1]=render(it:getKey())..'='..render(it:getValue()) end
    return 'HashMap['..table.concat(parts,', ')..']'
end
mm.__tostring=map.toString
"#;
