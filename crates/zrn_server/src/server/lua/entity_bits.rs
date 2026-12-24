//! Sparse entity masks with 64-bit word capacity. Keep sparse keys inside
//! the bounded VM, including for scripts that set a high isolated bit.
use super::{ChunkMode, Lua, Table};

fn hash_bits(_: &Lua, (entries, length): (Table, u32)) -> mlua::Result<i32> {
    use std::collections::BTreeMap;
    let mut words = BTreeMap::<u32,u64>::new();
    for pair in entries.pairs::<u32,bool>() {
        let (index, set) = pair?;
        if set {
            *words.entry(index / 64).or_default() |= 1u64 << (index % 64);
        }
    }
    // Empty words advance the hash just as a zero value would, without
    // allocating or traversing the gap between distant bits.
    let mut next = 0;
    let mut hash = 0i32;
    for (index, word) in words {
        let folded = (word ^ (word >> 32)) as i32;
        hash = hash.wrapping_mul(127i32.wrapping_pow(index + 1 - next)).wrapping_add(folded);
        next = index + 1;
    }
    Ok(hash.wrapping_mul(127i32.wrapping_pow((length / 64 + 1).saturating_sub(next))))
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.load(MASKS).set_mode(ChunkMode::Text).call::<()>(lua.create_function(hash_bits)?)?;
    lua.load(COMPONENT_TYPES).set_mode(ChunkMode::Text).exec()
}

const MASKS: &str = r#"
local hash=...
local methods={}
local sets=setmetatable({},{__mode='k'})
local mt={__index=methods,__metatable=false}
local function index(i)
    assert(type(i)=='number' and i%1==0 and i>=0 and i<=2147483647,'invalid bit index')
    return i
end
local function capacity(i) return (math.floor(index(i)/64)+1)*64 end
BitSet={}
function BitSet.new(n)
    local set=setmetatable({},mt)
    local s={bits={},cap=64}
    sets[set]=s
    if sets[n] then
        s.cap=sets[n].cap
        for k in pairs(sets[n].bits) do s.bits[k]=true end
    elseif n~=nil then s.cap=capacity(n) end
    return set
end
function methods:get(i) return sets[self].bits[index(i)]==true end
function methods:getAndSet(i)
    local s=sets[self]
    s.cap=math.max(s.cap,capacity(i))
    local old=s.bits[i]
    s.bits[i]=true
    return old==true
end
function methods:getAndClear(i)
    local bits=sets[self].bits
    local old=bits[index(i)]
    bits[i]=nil
    return old==true
end
function methods:set(i) self:getAndSet(i) end
function methods:clear(i)
    if i==nil then sets[self].bits={} else self:getAndClear(i) end
end
function methods:flip(i) if self:getAndSet(i) then self:clear(i) end end
function methods:numBits() return sets[self].cap end
function methods:length()
    local high=-1
    for i in pairs(sets[self].bits) do if i>high then high=i end end
    return high+1
end
function methods:isEmpty() return next(sets[self].bits)==nil end
function methods:notEmpty() return not self:isEmpty() end
function methods:nextSetBit(start)
    index(start)
    local best=-1
    for i in pairs(sets[self].bits) do
        if i>=start and (best<0 or i<best) then best=i end
    end
    return best
end
function methods:nextClearBit(start)
    local s=sets[self]
    local i=math.min(index(start),s.cap)
    while s.bits[i] do i=i+1 end
    return i
end
methods['and']=function(self,other)
    local a,b=sets[self].bits,sets[other].bits
    for i in pairs(a) do if not b[i] then a[i]=nil end end
end
function methods:andNot(other)
    local bits=sets[self].bits
    for i in pairs(sets[other].bits) do bits[i]=nil end
end
local function combine(self,other,toggle)
    local a,b=sets[self],sets[other]
    if a.cap<b.cap then a.cap=b.cap+64 end
    for i in pairs(b.bits) do
        if toggle and a.bits[i] then a.bits[i]=nil else a.bits[i]=true end
    end
end
methods['or']=function(self,other) combine(self,other,false) end
function methods:xor(other) combine(self,other,true) end
function methods:intersects(other)
    local a=sets[self].bits
    for i in pairs(sets[other].bits) do if a[i] then return true end end
    return false
end
function methods:containsAll(other)
    local a=sets[self].bits
    for i in pairs(sets[other].bits) do if not a[i] then return false end end
    return true
end
function methods:equals(other)
    return sets[other]~=nil and self:containsAll(other) and other:containsAll(self)
end
function methods:hashCode() return hash(sets[self].bits,self:length()) end
"#;

const COMPONENT_TYPES: &str = r#"
local entities,ids=GameEntityType,{}
local function entity(token,id,bit)
    function token:getId() return id end
    token.getByteId=token.getId
    function token:getBits() return bit end
    ids[id]=token
end
entity(entities.IsoObject,1,1)
entity(entities.InventoryItem,2,2)
entity(entities.VehiclePart,3,4)
entity(entities.IsoMovingObject,4,8)
entity(entities.Template,5,16)
entity(entities.MetaEntity,5,32)
function entities.FromID(id) return ids[id] end

local c=ComponentType or {}
ComponentType=c
local byId,byName,order,all={}, {}, {},ArrayList.new()
local function define(name,id,ordinal,flags,world)
    local token=c[name] or {}
    function token:GetID() return id end
    function token:name() return name end
    function token:ordinal() return ordinal end
    token.toString=token.name
    function token:isAddToEngine() return flags%2==1 end
    function token:isRunInMeta() return math.floor(flags/2)%2==1 end
    function token:isRenderLast() return math.floor(flags/4)%2==1 end
    function token:isValidGameEntityType(t)
        if world then return t==entities.IsoObject or t==entities.MetaEntity end
        for _,e in ipairs(entities.values()) do if e==t then return true end end
        return false
    end
    setmetatable(token,{__tostring=token.toString,__metatable=false})
    c[name],byName[name],byId[id],order[#order+1]=token,token,token,token
    if id~=0 then all:add(token) end
end
define('Attributes',1,0,0)
define('FluidContainer',2,1,2,true)
define('SpriteConfig',3,2,0,true)
define('Lua',6,3,0)
define('Parts',7,4,0)
define('Signals',8,5,0)
define('Script',9,6,0)
define('UiConfig',11,7,0)
define('CraftLogic',12,8,3,true)
define('FurnaceLogic',13,9,3,true)
define('MashingLogic',15,11,3,true)
define('DryingLogic',16,12,3,true)
define('MetaTag',17,13,0,true)
define('Resources',18,14,3,true)
define('CraftBench',19,15,0)
define('CraftRecipe',20,16,0)
define('Durability',21,17,0)
define('DryingCraftLogic',22,18,3,true)
define('ContextMenuConfig',23,19,0)
define('SpriteOverlayConfig',24,20,0,true)
define('CraftBenchSounds',25,21,0)
define('WallCoveringConfig',26,22,0)
define('Undefined',0,23,0)
c.MAX_ID_INDEX=27
function c.GetList() return all end
function c.valueOf(name) local t=byName[name]; assert(t,'unknown component type'); return t end
function c.values()
    local items={}
    for i,t in ipairs(order) do items[i]=t end
    return items
end
function c.FromId(id) return byId[id] or c.Undefined end
function c.getBitsFor(...)
    local set=BitSet.new()
    for i=1,select('#',...) do set:set((select(i,...)):GetID()) end
    return set
end
"#;
