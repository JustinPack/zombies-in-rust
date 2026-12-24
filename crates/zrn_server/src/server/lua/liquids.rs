//! Local values for the script VM. Fluid changes here never commit item bytes.
//! A native item snapshot currently admits at most one fluid, so require an
//! identical primary type for refills until the blend definitions are bound.
use super::{ChunkMode, Lua, Table};

pub(super) fn install_enum(
    lua: &Lua, name: &str, entries: Table, methods: Table,
) -> mlua::Result<()> {
    lua.load(ENUMS).set_mode(ChunkMode::Text).call::<()>((name, entries, methods))
}

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let float = lua.create_function(|_, n: f64| {
        let value = n as f32;
        if !value.is_finite() {
            return Err(mlua::Error::runtime("invalid fluid quantity"));
        }
        Ok(value)
    })?;
    let sanitize = lua.create_function(|_, name: String| {
        use crate::server::strings;
        Ok(if strings::contains_whitespace(&name) { strings::remove_whitespace(&name) } else { name })
    })?;
    let decimal = lua.create_function(|_, (amount, digits): (f32, u8)| {
        if !amount.is_finite() || digits > 2 {
            return Err(mlua::Error::runtime("invalid fluid display quantity"));
        }
        let mut text = format!("{amount:.prec$}", prec = digits as usize);
        if digits > 0 {
            text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
        }
        Ok(text)
    })?;
    let spread = lua.create_function(|_, name: String| {
        let hash = super::item_key_hash(&name) as u32;
        Ok(hash ^ (hash >> 16))
    })?;
    let before = lua.create_function(|_, (a,b): (String,String)| {
        Ok(a.encode_utf16().cmp(b.encode_utf16()).is_lt())
    })?;
    for chunk in [UNITS, TYPES, PROPERTIES, SAMPLES, FILTERS, CONTAINERS] {
        lua.load(chunk).set_mode(ChunkMode::Text)
            .call::<()>((api.clone(), float.clone(), sanitize.clone(), decimal.clone(),
                spread.clone(), before.clone()))?;
    }
    Ok(())
}

const ENUMS: &str = r#"
local name,enum,methods=...
local function translate(key) return getText and getText(key) or key end
local byId,byName,ids,all={}, {}, {}, ArrayList.new()
local codes={1,2,3,4,5,6,7,8,9,10,11,12,14,15,16,17,18,19,20,21,22,23,24,
             64,65,66,70,71,72,73,74,127,-1}
local energyCodes={-1,1,2,3,4,126,127}
for i,v in ipairs(enum.values()) do
    local id=i
    if name=='FluidType' then id=codes[i]
    elseif name=='EnergyType' then id=energyCodes[i]
    elseif name=='PoisonEffect' then id=v==enum.Deadly and 100 or i-1 end
    byId[id],ids[v],byName[v:name():lower()]=v,id,v
    all:add(v)
end
if name=='PoisonEffect' then
    function methods:getLevel() return ids[self] end
    function methods:getPlayerEffect() return 7*ids[self] end
    function enum.FromLevel(n) return byId[n] or enum.None end
else
    function methods:getId() return ids[self] end
    function enum.FromId(id) return byId[id] end
end
if name=='FluidCategory' then
    function enum.getList() return all end
    function methods:getName() return translate('IGUI_FluidCategory_'..self:name()) end
else
    function methods:toStringLower() return self:name():lower() end
    function enum.FromNameLower(s) return byName[s:lower()] end
    function enum.containsNameLowercase(s) return enum.FromNameLower(s)~=nil end
end
if name=='FluidType' then
    function enum.getAllFluidName()
        local sorted,result={},ArrayList.new()
        for key in pairs(byName) do sorted[#sorted+1]=key end
        table.sort(sorted)
        for _,key in ipairs(sorted) do result:add(key) end
        return result
    end
    function methods:getDisplayName() return translate('Fluid_Name_'..self:name()) end
end
"#;

const UNITS: &str = r#"
local api,float,sanitize,decimal=...
local u={}
FluidUtil=u
local function quantity(key,suffix,v)
    local n=float(v)
    u[key]=n
    u['get'..suffix]=function() return n end
end
quantity('UNIT_L','UnitLiter',1)
quantity('UNIT_dL','UnitDeciLiter',0.1)
quantity('UNIT_cL','UnitCentiLiter',0.01)
quantity('UNIT_mL','UnitMilliLiter',0.001)
quantity('UNIT_dmL','UnitDeciMilliLiter',0.0001)
quantity('UNIT_cmL','UnitCentiMilliLiter',0.00001)
quantity('UNIT_uL','UnitMicroLiter',0.000001)
quantity('MIN_UNIT','MinUnit',0.0001)
quantity('MIN_CONTAINER_CAPACITY','MinContainerCapacity',0.05)
quantity('TRANSFER_ACTION_TIME_PER_LITER','TransferActionTimePerLiter',40)
quantity('MIN_TRANSFER_ACTION_TIME','MinTransferActionTime',20)
local function rounded(v)
    return math.max(-2147483648,math.min(2147483647,math.floor(float(v)+0.5)))
end
function u.roundTransfer(amount) return float(rounded(float(amount)*100)/100) end
local function unit(ml)
    local key=ml and 'IGUI_Milliliter' or 'IGUI_Liter'
    return getText and getText(key) or key
end
local function precision(x)
    if x>=1000 then return 0 elseif x>=10 then return 1 elseif x>=1 then return 2 end
end
local function show(x,digits)
    if digits then return decimal(x,digits) end
    return tostring(rounded(float(x)*1000))
end
function u.getAmountLiter1000(x) return show(x,0)..unit(false) end
function u.getAmountLiter10(x) return show(x,1)..unit(false) end
function u.getAmountLiter(x) return show(x,2)..unit(false) end
function u.getAmountMilli(x) return show(x,nil)..unit(true) end
function u.getAmountFormatted(x)
    local digits=precision(float(x))
    return show(x,digits)..unit(not digits)
end
function u.getFractionFormatted(a,b)
    local digits=precision(math.max(float(a),float(b)))
    return show(a,digits)..' / '..show(b,digits)..unit(not digits)
end
"#;

const TYPES: &str = r#"
local api,float=...
local token,instances=api.fluidTypeMethods,{}
-- Recycle only detached state. A retained fluid instance or color
-- must never become a handle to another sample after release.
local state={}
local mt={__metatable=false}
function mt.__index(self,key)
    if instances[key] then return instances[key] end
    local row=rawget(self,state)
    if row then return row[key] end
end
function mt.__newindex(self,key,value)
    local row=assert(rawget(self,state),'released fluid instance')
    row[key]=value
end
local byType,byName,all={},{},ArrayList.new()
local cache,native={},{}
local function addFluid(kind)
    assert(not byType[kind],'duplicate fluid type')
    local name=kind:name()
    local value=Fluid[name] or api.fluidToken(name)
    byType[kind],byName[name]=value,value
    all:add(value)
end
for _,kind in ipairs(FluidType.values()) do
    if Fluid[kind:name()] then addFluid(kind) end
end
-- Modded fluid names share the same discriminator but not their identity.
function api.registerNamedFluids(names,fromItems)
    for _,name in ipairs(names) do
        if fromItems then native[name]=true end
        if not byName[name] and name~='' then
            local value=cache[name] or api.fluidToken(name)
            value.kind=FluidType.Modded
            byName[name]=value
            all:add(value)
        end
    end
end
function api.beginFluidReload(reset)
    cache=reset and {} or byName
    byName={}
    if reset then return end
    all:clear()
    for _,kind in ipairs(FluidType.values()) do
        local v=byType[kind]
        if v then byName[kind:name()]=v all:add(v) end
    end
    local names={}
    for name in pairs(native) do names[#names+1]=name end
    table.sort(names)
    api.registerNamedFluids(names)
end
function api.endFluidReload() cache={} end
function Fluid.Get(key) return byType[key] or byName[key] end
function Fluid.getAllFluids() return all end
function token:getFluidType() return self.kind or FluidType[self.name] end
token.toString=token.getFluidTypeString
local beverageColors={Cola='Cola',ColaDiet='Cola',GingerAle='Ginger',SodaBlueberry='DeepSkyBlue',
    SodaBubblegum='LightPink',SodaPop='Orange',SodaLime='PaleGreen',SodaGrape='Purple',
    SodaPineapple='Yellow',SodaStrewberry='LightCoral'}
function token:getColor()
    if not self.color then
        local key=beverageColors[self.name]
        local color=key and Colors.GetColorByName(key)
        self.color=color and Color.new(color) or Color.new(1,1,1)
    end
    return self.color
end
local pool={}
local streams={}
FluidInstance=streams
function instances:reset()
    self.parent,self.fluid,self.amount,self.percentage=nil,nil,0,0
    self.color:set(1,1,1)
end
function streams.Alloc(f)
    local data=table.remove(pool) or {}
    data.amount,data.percentage,data.color=0,0,Color.new(1,1,1)
    local self=setmetatable({[state]=data},mt)
    if f then self.fluid=f self.color:set(f:getColor()) end
    return self
end
function streams.Release(self)
    local data=rawget(self,state)
    if not data or self.parent then return end
    rawset(self,state,nil)
    for k in pairs(data) do data[k]=nil end
    if #pool<512 then pool[#pool+1]=data end
end
function token:getInstance() return streams.Alloc(self) end
function instances:setParent(v) self.parent=v end
function instances:getTranslatedName() return self.fluid:getTranslatedName() end
-- Instances use a packed identity/color byte. Fluid.saveFluid uses
-- separate presence and identity bytes and is a different record.
function streams.save(value,out)
    local f,amount=value:getFluid(),float(value:getAmount())
    assert(f and Fluid.Get(f:getFluidTypeString())==f and amount>=0,'invalid fluid instance')
    local kind=f:getFluidType()
    local named=kind==FluidType.Modded
    local color=value:getColor()
    local tint=not color:equals(f:getColor())
    out:put((named and 2 or 1)+(tint and 4 or 0))
    if named then GameWindow.WriteString(out,f:getFluidTypeString()) else out:put(kind:getId()) end
    if tint then color:saveCompactNoAlpha(out) end
    out:putFloat(amount)
end
function streams.load(input,version)
    local bits=input:get()
    assert(bits==1 or bits==2 or bits==5 or bits==6,'invalid fluid instance header')
    local f
    if bits%4==1 then f=Fluid.Get(FluidType.FromId(input:get()))
    else f=Fluid.Get(GameWindow.ReadString(input)) end
    assert(f and (f:getFluidType()==FluidType.Modded)==(bits%4==2),'unavailable fluid')
    local value=streams.Alloc(f)
    if bits>=4 then value.color:loadCompactNoAlpha(input) end
    value.amount=float(input:getFloat())
    assert(value.amount>=0,'invalid fluid amount')
    return value
end
function instances:copy()
    local other=self.fluid:getInstance()
    other.amount,other.percentage=self.amount,self.percentage
    other.color:set(self.color)
    return other
end
function instances:getColor() return self.color end
function instances:setColor(r,g,b)
    self.color:set(r,g,b)
    if self.parent and api.isFluidPreview(self.parent) and self.parent:contains(self.fluid) then
        self.parent:invalidateColor()
    end
end
function instances:mixColor(color,added)
    added=float(added)
    if self.amount==0 then self:setColor(color)
    elseif added~=0 then
        local t=float(added/float(added+self.amount))
        ColorMixer.LerpLCH(self.color,color,t,self.color)
    end
end
function instances:getFluid() return self.fluid end
function instances:getAmount() return self.amount end
function instances:setAmount(amount) self.amount=float(amount) end
function instances:getPercentage() return self.percentage end
function instances:setPercentage(value) self.percentage=float(value) end
"#;

const PROPERTIES: &str = r#"
local api,float=...
local fields={'FatigueChange','HungerChange','StressChange','ThirstChange','UnhappyChange',
              'Alcohol','Poison','Calories','Carbohydrates','Lipids','Proteins',
              'FluReduction','PainReduction','EnduranceChange','FoodSicknessChange'}
local values=setmetatable({},{__mode='k'})
local read,write,consume={},{},{}
-- The sealed base owns only effect and nutrition fields. Keep this
-- reset private so a caller cannot clear another vessel's sealed view.
local function clearProperties(self)
    local data=assert(values[self],'released fluid properties')
    for key in pairs(data) do data[key]=nil end
    return data
end
local function view(methods,reuse)
    local mt={__index=methods,__metatable=false}
    return function(buffer)
        local obj=setmetatable({},mt)
        values[obj]=reuse and buffer or {}
        return obj
    end
end
local function assign(self,i,value)
    if i==#fields then
        assert(value>=-2147483648 and value<=2147483647 and value%1==0,'invalid sickness change')
        values[self][i]=value
    else
        values[self][i]=float(value)
    end
end
for i,key in ipairs(fields) do
    local function getter(self) return values[self][i] or 0 end
    read['get'..key],write['get'..key],consume['get'..key]=getter,getter,getter
    if key~='Poison' then write['set'..key]=function(self,v) assign(self,i,v) end end
end
function read:hasProperties()
    for _,n in pairs(values[self]) do if n~=0 then return true end end
    return false
end
write.hasProperties,consume.hasProperties=read.hasProperties,read.hasProperties
local sealed=view(read)
SealedFluidProperties={new=sealed}
FluidProperties={new=view(write)}
function api.addFluidProperties(result,source,scale)
    if not source then return end
    local props=values[source]
    local target=values[result]
    -- The scaled path excludes the final, integer sickness field.
    for i=1,#fields-1 do
        assign(result,i,float((target[i] or 0)+float((props[i] or 0)*scale)))
    end
end
function write:getSealedFluidProperties()
    local copy=sealed()
    for k,v in pairs(values[self]) do values[copy][k]=v end
    return copy
end
local function setter(start,count)
    return function(self,...)
        for i=1,count do assign(self,start+i-1,select(i,...)) end
    end
end
write.setEffects=setter(1,7)
write.setNutrients=setter(8,4)
write.setReductions=setter(12,4)
local newConsume=view(consume,true)
local pool={}
FluidConsume={}
function consume:clear()
    clearProperties(self)
    self.amount,self.effect=0,PoisonEffect.None
end
function FluidConsume.Release(self)
    if not values[self] then return end
    self:clear()
    if #pool<512 then pool[#pool+1]=values[self] end
    values[self]=nil
end
consume.release=FluidConsume.Release
function FluidConsume.Alloc()
    local c=newConsume(table.remove(pool))
    c:clear()
    return c
end
function consume:getAmount() return self.amount end
function consume:getPoisonEffect() return self.effect end
function consume:setAmount(value) self.amount=float(value) end
function consume:setPoisonEffect(effect)
    if effect:getLevel()>self.effect:getLevel() then self.effect=effect end
end
function FluidConsume.combine(a,b)
    local result=FluidConsume.Alloc()
    result:setAmount(a:getAmount()+b:getAmount())
    result:setPoisonEffect(a:getPoisonEffect())
    result:setPoisonEffect(b:getPoisonEffect())
    return result
end
function consume:combineWith(b)
    local c=FluidConsume.combine(self,b)
    self:setAmount(c.amount)
    self:setPoisonEffect(c.effect)
    c:release()
    return self
end
-- Serialization order differs from the setter argument order.
local order={1,2,3,4,5,8,9,10,11,6,12,13,14,15,7}
function read:save(out)
    local h=BitHeader.allocWrite(BitHeader.HeaderSize.Integer,out)
    local fields=assert(values[self])
    for i,key in ipairs(order) do
        local n=fields[key] or 0
        if n>0 or key==15 and n~=0 then
            h:addFlags(2^(i-1))
            if key==15 then out:putInt(n) else out:putFloat(n) end
        end
    end
    h:write()
    h:release()
end
function read:load(input,version)
    local b=api.bufferCursor(input)
    local mask=b:getInt(b:position())
    assert(mask>=0 and mask<32768,'invalid property flags')
    local h=BitHeader.allocRead(BitHeader.HeaderSize.Integer,b)
    local updated={}
    for i,key in ipairs(order) do
        if h:hasFlags(2^(i-1)) then
            updated[key]=key==15 and b:getInt() or float(b:getFloat())
        end
    end
    h:release()
    local data=clearProperties(self)
    for key,value in pairs(updated) do data[key]=value end
    input:position(b:position())
end
write.save,write.load=read.save,read.load
consume.save,consume.load=read.save,read.load
function FluidConsume.Save(entry,out)
    out:putFloat(entry:getAmount())
    out:putInt(entry:getPoisonEffect():getLevel())
    entry:save(out)
end
function FluidConsume.Load(target,input,version)
    if version==nil then target,input,version=FluidConsume.Alloc(),target,input end
    local b=api.bufferCursor(input)
    local amount,level=float(b:getFloat()),b:getInt()
    local effect=PoisonEffect.FromLevel(level)
    assert(amount>=0 and effect:getLevel()==level,'invalid fluid consumption')
    target:load(b,version)
    target.amount,target.effect=amount,effect
    input:position(b:position())
    return target
end
"#;

const SAMPLES: &str = r#"
local api,float=...
local sample={}
local mt={__index=sample,__metatable=false}
FluidSample={}
local free={}
local buffers=setmetatable({},{__mode='k'})
local function parts(self)
    return assert(buffers[self],'released fluid sample')
end
function sample:clear()
    local entries=parts(self)
    for i=#entries,1,-1 do
        FluidInstance.Release(entries[i])
        entries[i]=nil
    end
    self.amount,self.sealed=0,false
end
function FluidSample.Release(self)
    if not buffers[self] then return end
    self:clear()
    if #free<512 then free[#free+1]=buffers[self] end
    buffers[self]=nil
end
sample.release=FluidSample.Release
function FluidSample.Alloc()
    local value=setmetatable({amount=0,sealed=false},mt)
    buffers[value]=table.remove(free) or {}
    return value
end
local function append(s,part)
    if s.sealed then return end
    parts(s)[#parts(s)+1]=part:copy()
    s.amount=float(s.amount+part.amount)
end
local function seal(s)
    s.sealed=true
    return s
end
function sample:copy()
    local result=FluidSample.Alloc()
    for _,part in ipairs(parts(self)) do append(result,part) end
    result.amount=self.amount
    return seal(result)
end
function sample:size() return #parts(self) end
function sample:isEmpty() return self:size()==0 or self.amount<=0 end
function sample:isPureFluid() return self:size()==1 end
function sample:getAmount() return self.amount end
function sample:getColor()
    local r,g,b=0,0,0
    for _,part in ipairs(parts(self)) do
        local color,fraction=part.color,part.percentage
        r=float(r+float(color.r*fraction))
        g=float(g+float(color.g*fraction))
        b=float(b+float(color.b*fraction))
    end
    return Color.new(r,g,b)
end
function sample:getFluidInstance(which)
    if type(which)=='number' then return parts(self)[which+1] end
    for _,part in ipairs(parts(self)) do if part.fluid==which then return part end end
end
function sample:getFluid(index)
    local p=self:getFluidInstance(index)
    return p and p.fluid
end
function sample:getPercentage(index)
    local p=self:getFluidInstance(index)
    return p and p.percentage or 0
end
function sample:getPrimaryFluid()
    if self:isEmpty() then return nil end
    local best=parts(self)[1]
    for _,p in ipairs(parts(self)) do if p.amount>best.amount then best=p end end
    return best.fluid
end
function sample:scaleToAmount(amount)
    amount=float(amount)
    for _,p in ipairs(parts(self)) do p:setAmount(amount*p.percentage) end
    self.amount=amount
end
function FluidSample.combine(a,b)
    local result=FluidSample.Alloc()
    for _,p in ipairs(parts(a)) do append(result,p) end
    for _,p in ipairs(parts(b)) do
        local match=result:getFluidInstance(p.fluid)
        if match then
            match:setAmount(match.amount+p.amount)
            result.amount=float(result.amount+p.amount)
        else append(result,p) end
    end
    -- Combining keeps each entry's stored fraction until it is replaced.
    return seal(result)
end
function sample:combineWith(b)
    local result=FluidSample.combine(self,b)
    self:clear()
    buffers[self],buffers[result]=buffers[result],buffers[self]
    self.amount=result.amount
    result:release()
    return seal(self)
end
function api.fluidMethods:createFluidSample(dest,amount)
    if type(dest)~='table' then amount,dest=dest,FluidSample.Alloc() else dest:clear() end
    for _,p in ipairs(api.fluidPortions(self)) do append(dest,p) end
    if amount and amount~=self.amount then dest:scaleToAmount(amount) end
    return seal(dest)
end
function FluidSample.Save(sample,out)
    out:put(sample.sealed and 1 or 0)
    out:putFloat(sample.amount)
    out:putInt(#parts(sample))
    for _,part in ipairs(parts(sample)) do FluidInstance.save(part,out) end
end
function FluidSample.Load(target,input,version)
    if version==nil then target,input,version=FluidSample.Alloc(),target,input end
    local b=api.bufferCursor(input)
    local flag,reported,n=b:get(),float(b:getFloat()),b:getInt()
    assert((flag==0 or flag==1) and reported>=0 and n>=0 and n*6<=b:remaining(),'invalid fluid sample')
    local parts,total={},0
    for i=1,n do
        local part=FluidInstance.load(b,version)
        parts[i],total=part,float(total+part:getAmount())
    end
    for _,part in ipairs(parts) do part:setPercentage(total>0 and part:getAmount()/total or 0) end
    target:clear()
    for i,entry in ipairs(parts) do buffers[target][i]=entry end
    target.sealed,target.amount=flag==1,total
    input:position(b:position())
    return target
end
"#;

const FILTERS: &str = r#"
local _,_,_,_,spread,before=...
local filter={}
local mt={__index=filter,__metatable=false}
FluidFilter={FilterType=FilterType}
local categories,types={},{}
for _,category in ipairs(FluidCategory.values()) do categories[category]=true end
for _,kind in ipairs(FluidType.values()) do types[kind]=true end
-- Stock name sets retain HashMap capacity across removals and clear.
-- Keep insertion sequence to break bucket ties when writing the stream.
local order=setmetatable({},{__mode='k'})
local function newNames(prior)
    local names={}
    order[names]={capacity=prior and order[prior].capacity or 16,count=0,serial=0,keys={}}
    return names
end
local function changeName(names,text,add)
    if names[text]==add then return end
    local state=assert(order[names],'unknown fluid name set')
    if add then
        local hash=spread(text)
        if state.capacity<64 then
            local chain=0
            for _,v in pairs(state.keys) do
                if v.hash%state.capacity==hash%state.capacity then chain=chain+1 end
            end
            if chain>=8 then state.capacity=state.capacity*2 end
        end
        state.serial=state.serial+1
        state.count=state.count+1
        state.keys[text]={hash=hash,index=state.serial}
        if state.count*4>state.capacity*3 then state.capacity=state.capacity*2 end
    else
        state.keys[text]=nil
        state.count=state.count-1
    end
    names[text]=add
end
local function nameOrder(names)
    local state=assert(order[names],'unknown fluid name set')
    local keys,capacity=state.keys,state.capacity
    local rows={}
    for name in pairs(names) do
        assert(keys[name],'unregistered fluid filter name')
        rows[#rows+1]=name
    end
    table.sort(rows,function(a,b)
        local x,y=keys[a],keys[b]
        local i,j=x.hash%capacity,y.hash%capacity
        if i==j then return x.index<y.index end
        return i<j
    end)
    return rows
end
function FluidFilter.new()
    return setmetatable({mode=FilterType.Whitelist,sealed=false,
                         categories={},types={},names=newNames()},mt)
end
function filter:seal() self.sealed=true end
function filter:isSealed() return self.sealed end
function filter:getFilterType() return self.mode end
function filter:setFilterType(mode)
    if not self.sealed and (mode==FilterType.Whitelist or mode==FilterType.Blacklist) then
        self.mode=mode
    end
    return self
end
function filter:copy()
    local clone=FluidFilter.new()
    clone.mode=self.mode
    for k in pairs(self.categories) do clone.categories[k]=true end
    for k in pairs(self.types) do clone.types[k]=true end
    for _,k in ipairs(nameOrder(self.names)) do changeName(clone.names,k,true) end
    return clone
end
local function key(v)
    if type(v)=='string' or types[v] or categories[v] then return v end
    if v then
        local kind=v:getFluidType()
        if kind==FluidType.Modded then return v:getFluidTypeString() end
        return kind
    end
end
function filter:contains(v)
    local k=key(v)
    return self.types[k]==true or self.names[k]==true or self.categories[k]==true
end
local function change(self,v,add)
    if self.sealed then return self end
    local k=key(v)
    if categories[k] then self.categories[k]=add
    elseif types[k] and k~=FluidType.Modded then
        if not add or not self.types[k] then
            self.types[k]=add
            changeName(self.names,k:name(),add)
        end
    elseif type(k)=='string' and (not add or Fluid.Get(k)) then changeName(self.names,k,add) end
    return self
end
function filter:add(v) return change(self,v,true) end
function filter:remove(v) return change(self,v,nil) end
function filter:allows(v)
    local f=Fluid.Get(v) or (type(v)=='table' and v.getFluidType and v)
    if not f then return false end
    local match=(not next(self.types) and not next(self.names)) or self:contains(f)
    if match and next(self.categories) then
        -- Categories require an authenticated definition. A missing category
        -- list cannot be used to permit a transfer through either filter.
        if not f.getScript or not f:getScript() then return false end
        match=false
        for k in pairs(self.categories) do if f:isCategory(k) then match=true break end end
    end
    if self.mode==FilterType.Whitelist then return match end
    return not match
end
function filter:setFilterScript(name)
    if name==nil then self.script=nil
    elseif not self.script or self.script:getScriptObjectFullType():lower()~=name:lower() then
        self.script=getScriptManager():getFluidFilter(name)
    end
end
local function sequence(set,kind)
    if not kind then return nameOrder(set) end
    local result={}
        for _,entry in ipairs(kind.values()) do if set[entry] then result[#result+1]=entry end end
    return result
end
local function translate(key,arg)
    if getText then
        if arg then return getText(key,arg) end
        return getText(key)
    end
    return arg or key
end
local function display(self,tooltip)
    local names,seen={},{}
    local function include(name)
        if name and not seen[name] then names[#names+1],seen[name]=name,true end
    end
    for _,k in ipairs(sequence(self.types,FluidType)) do include(k:getDisplayName()) end
    for _,name in ipairs(sequence(self.names)) do
        local token=Fluid.Get(name)
        if token then include(token:getDisplayName()) end
    end
    local categoriesOnly=#names==0
    if categoriesOnly then
        for _,k in ipairs(sequence(self.categories,FluidCategory)) do include(k:name()) end
    end
    if #names==0 then return translate('Fluid_Name_Any') end
    if tooltip then return table.concat(names,'\n') end
    table.sort(names,before)
    if categoriesOnly then return translate(#names==1 and 'Fluid_Any' or 'Fluid_Any_Others',names[1]) end
    if #names==1 then return names[1] end
    return translate('Fluid_And_Others',names[1])
end
function filter:getFilterDisplayName()
    if self.displayName==nil then self.displayName=display(self,false) end
    return self.displayName
end
function filter:getFilterTooltipText()
    if self.tooltipText==nil then self.tooltipText=display(self,true) end
    return self.tooltipText
end
function filter:toString()
    local prefix='FluidFilter'
    if not next(self.categories) and not next(self.types) and not next(self.names) then
        return prefix..'{EMPTY_FILTER}'
    end
    local function labels(entries)
        for i,v in ipairs(entries) do entries[i]=v:name() end
        return '['..table.concat(entries,', ')..']'
    end
    return prefix..'{<cats='..labels(sequence(self.categories,FluidCategory))..'><fluids='..
        labels(sequence(self.types,FluidType))..'><strings='..#sequence(self.names)..'>}'
end
mt.__tostring=filter.toString
function filter:save(out)
    local kinds=sequence(self.types,FluidType)
    local names=sequence(self.names)
    local classes=sequence(self.categories,FluidCategory)
    assert(#kinds<128 and #names<128 and #classes<128,'fluid filter exceeds signed byte count')
    out:put(self.mode==FilterType.Whitelist and 1 or 0)
    out:put(#kinds)
    for _,kind in ipairs(kinds) do out:put(kind:getId()) end
    out:put(#names)
    for _,name in ipairs(names) do GameWindow.WriteString(out,name) end
    out:put(#classes)
    for _,category in ipairs(classes) do out:put(category:getId()) end
end
function filter:load(input,version)
    assert(not self.sealed,'sealed fluid filter')
    local mode=input:get()~=0 and FilterType.Whitelist or FilterType.Blacklist
    local function count()
        local n=input:get()
        assert(n>=0,'invalid fluid filter length')
        return n
    end
    local function enums(kind)
        local set={}
        for i=1,count() do
            local entry=kind.FromId(input:get())
            if entry then set[entry]=true end
        end
        return set
    end
    local kinds,names=enums(FluidType),newNames(self.names)
    for i=1,count() do
        local name=GameWindow.ReadString(input)
        if Fluid.Get(name) then changeName(names,name,true) end
    end
    local classes=enums(FluidCategory)
    self.mode,self.types,self.names,self.categories=mode,kinds,names,classes
end
"#;

const CONTAINERS: &str = r#"
local api,float,sanitize=...
local c,create=api.fluidMethods,api.fluidSnapshot
local minimum,minCapacity=FluidUtil.MIN_UNIT,FluidUtil.MIN_CONTAINER_CAPACITY
local function reset(self)
    for _,p in ipairs(self.portions or {}) do p:setParent(nil) FluidInstance.Release(p) end
    self.portions=nil
    self.type,self.amount=nil,0
    self.customColor,self.color=nil,nil
    self.name,self.capacity,self.rain='FluidContainer',1,0
    self.opened,self.locked=true,false
    self.whitelist,self.blacklist=nil,nil
    self.rate,self.sound,self.clean,self.hidden=1,nil,false,false
    self.temperature=22
end
local fc={}
FluidContainer=fc
local allocated=setmetatable({},{__mode='k'})
api.isFluidPreview=function(component) return allocated[component]==true end
function api.registerPreviewFluid(owner)
    local part=owner:getFluidContainer()
    if part and part.entity==owner and api.editablePreview(owner) then allocated[part]=true end
end
function fc.CreateContainer()
    local self=create({})
    reset(self)
    allocated[self]=true
    return self
end
function fc.DisposeContainer(self)
    if allocated[self] and not self.entity then
        reset(self)
        allocated[self]=nil
        if api.retireComponent then api.retireComponent(self) end
    end
end
-- Imported item projections retain the compact primary type and amount
-- until a caller needs individual portions. A VM copy owns its own colors.
local function releasePart(p)
    p:setParent(nil)
    FluidInstance.Release(p)
end
local function clearParts(self)
    if self.portions then
        for _,p in ipairs(self.portions) do releasePart(p) end
    end
    self.portions,self.type,self.amount,self.customColor,self.color=nil,nil,0,nil,nil
end
local function portions(self)
    if self.portions then return self.portions end
    local rows={}
    local primary=self:getPrimaryFluid()
    if primary then
        local p=primary:getInstance()
        local rgb=self.customColor
        if self.color then p:setColor(self.color)
        elseif rgb then p:setColor(float(rgb[1]/255),float(rgb[2]/255),float(rgb[3]/255)) end
        p.amount,p.percentage=self.amount,1
        p:setParent(self)
        rows[1]=p
    end
    self.portions=rows
    return rows
end
api.fluidPortions=portions
local function indexOf(self,f)
    for _,p in ipairs(portions(self)) do if p.fluid==f then return p end end
end
local function recalculateCaches(self,force,removeInvalid)
    if not force and self.color then return end
    local rows,total=portions(self),0
    for i=#rows,1,-1 do
        local p=rows[i]
        if removeInvalid and math.abs(p.amount)<minimum then
            table.remove(rows,i)
            releasePart(p)
        else total=float(total+p.amount) end
    end
    local primary
    local r,g,b=0,0,0
    for _,p in ipairs(rows) do
        if not primary or p.amount>primary.amount then primary=p end
        p.percentage=total>0 and float(p.amount/total) or 0
        r=float(r+float(p.color.r*p.percentage))
        g=float(g+float(p.color.g*p.percentage))
        b=float(b+float(p.color.b*p.percentage))
    end
    self.type=primary and primary.fluid.name or nil
    self.amount=self.capacity-total<0.001 and self.capacity or total
    self.color=total>0 and Color.new(r,g,b) or Color.new(1,1,1)
    self.customColor=nil
    if force and allocated[self] then
        local owner=self.entity
        if owner and owner.getContainer and owner.isInPlayerInventory and owner:isInPlayerInventory() then
            local container=owner:getContainer()
            if container and container.setDrawDirty then container:setDrawDirty(true) end
            if container and container.setDirty then container:setDirty(true) end
        end
        if owner and owner.onFluidContainerUpdate then owner:onFluidContainerUpdate() end
    end
end
function c:invalidateColor() self.color=nil end
function c:Empty()
    clearParts(self)
    recalculateCaches(self,true)
end
function c:getColor()
    recalculateCaches(self)
    return self.color
end
function c:getPrimaryFluidAmount() return self:getSpecificFluidAmount(self:getPrimaryFluid()) end
function c:getSpecificFluidAmount(f)
    local p=indexOf(self,f)
    return p and p.amount or 0
end
function c:getRatioForFluid(f)
    local p=indexOf(self,f)
    return p and p.percentage or 0
end
function c:contains(f) return indexOf(self,f)~=nil end
function c:isPureFluid(f) return f~=nil and #portions(self)==1 and self:isPrimaryFluid(f) end
function c:isMixture() return #portions(self)>1 end
function c:setInputLocked(v) self.locked=v end
function c:setCanPlayerEmpty(v) self.opened=v end
function c:unseal()
    self:setCanPlayerEmpty(true)
    -- Refresh a detached copy without a network publication.
    local snapshot=self:copy()
    self:copyFluidsFrom(snapshot)
    fc.DisposeContainer(snapshot)
end
function c:unsealIfNotFull()
    if self:getFreeCapacity()>0 then self:unseal() end
end
function c:setRainCatcher(v) self.rain=float(v) end
function c:setContainerName(v) self.name=sanitize(v) end
function c:getCustomDrinkSound() return self.sound end
function c:setNonSavedFieldsFromItemScript(item)
    assert(allocated[self],'detached fluid container required')
    local script=item and item:getScriptItem()
    local fields=script and script[16]
    if fields and fields.fluidCleanWater~=nil then
        self.sound,self.clean=fields.fluidDrinkSound,fields.fluidCleanWater
    end
end
function c:getTransferRate() return self.rate or 1 end
function c:isHiddenAmount() return self.hidden==true end
function c:isFilledWithCleanWater() return self.clean==true end
function c:isPerceivedFluidToPlayer() return not self:isEmpty() end
function c:isQualifiesForMetaStorage() return self.rain>0 end
function c:isTainted() return self:contains(Fluid.TaintedWater) end
function c:setWhitelist(filter) self.whitelist=filter end
function c:getWhitelist() return self.whitelist end
function c:getBlacklist() return self.blacklist end
function c:setCapacity(n)
    local old=self.capacity
    self.capacity=math.max(minCapacity,float(n))
    if self.amount>self.capacity then
        for _,p in ipairs(portions(self)) do p.amount=float(self.capacity*float(p.amount/old)) end
    end
    recalculateCaches(self,true,true)
end
function c:adjustAmount(n)
    if self:isEmpty() then return end
    local target=math.max(0,math.min(self.capacity,float(n)))
    local scale=float(target/self.amount)
    for _,p in ipairs(portions(self)) do p.amount=float(p.amount*scale) end
    recalculateCaches(self,true,true)
end
function c:adjustSpecificFluidAmount(f,n)
    local part=indexOf(self,f)
    if not part then return end
    part.amount=math.max(0,math.min(float(self.capacity-self.amount+part.amount),float(n)))
    recalculateCaches(self,true,true)
end
local function allowed(self,f)
    return (not self.whitelist or self.whitelist:allows(f)) and (not self.blacklist or self.blacklist:allows(f))
end
function c:canAddFluid(f)
    if not f or Fluid.Get(f.name)~=f or self.locked or not self.opened then return false end
    local list=portions(self)
    if #list>=8 and not self:contains(f) then return false end
    for _,p in ipairs(list) do
        if not p.fluid:canBlendWith(f) or not f:canBlendWith(p.fluid) then return false end
    end
    return allowed(self,f)
end
local function merge(self,f,n,color)
    local p=indexOf(self,f)
    if not p then
        p=f:getInstance()
        p:setColor(color or f:getColor())
        p:setParent(self)
        local rows=portions(self)
        rows[#rows+1]=p
    elseif color and (f:isCategory(FluidCategory.Colors) or f==Fluid.HairDye or f==Fluid.Dye)
    and not p.color:equals(color) then p:mixColor(color,n) end
    p.amount=float(p.amount+n)
end
local function add(self,value,n,incoming)
    local f=Fluid.Get(value) or (type(value)=='table' and value or nil)
    n=float(n)
    if n<=0 or self:isFull() or not self:canAddFluid(f) then return end
    local added=math.min(n,float(self.capacity-self.amount))
    merge(self,f,added,incoming or f:getColor())
    recalculateCaches(self,true)
end
function c:addFluid(value,n) add(self,value,n) end
-- Script objects are independent of the native draw and its sealed
-- projection. Only private components consume these mutable definitions.
local function installFluidScript(make)
    local kind,methods,entry=ComponentType.FluidContainer,{},{}
    local mt={__index=entry,__metatable=false}
    local function amount(v)
        local n=assert(tonumber(v),'invalid fluid number')
        assert(n==n and math.abs(n)<=3.40282346e38,'non-finite fluid number')
        return float(n)
    end
    function entry:getFluidType() return self.kind end
    function entry:getFluid()
        if not self.fluid then self.fluid=Fluid.Get(self.kind) end
        return self.fluid
    end
    function entry:getPercentage() return self.share end
    function entry:setPercentage(v) self.share=amount(v) end
    function entry:getCustomColor() return self.tint end
    function methods:getOrCreateFluidScript(name)
        return setmetatable({kind=name,share=1},mt)
    end
    local function append(self,row)
        if not row then return end
        self.fluids=self.fluids or ArrayList.new()
        self.fluids:add(row)
    end
    local function values(block,fn)
        for i=0,block.values:size()-1 do
            local v=block.values:get(i)
            fn(v:getKey():match('^%s*(.-)%s*$'):lower(),v:getValue():match('^%s*(.-)%s*$'))
        end
    end
    function methods:readFluid(v)
        local parts={}
        for p in (v..':'):gmatch('([^:]*):') do parts[#parts+1]=p end
        local row=self:getOrCreateFluidScript(parts[1])
        if parts[2] then row:setPercentage(parts[2]) end
        if #parts==5 then row.tint=Color.new(amount(parts[3]),amount(parts[4]),amount(parts[5])) end
        return row
    end
    function methods:readFluidAsBlock(block)
        local fields={}
        values(block,function(k,v) fields[k]=v end)
        if not fields.type then return end
        local row=self:getOrCreateFluidScript(fields.type)
        if fields.percentage then row:setPercentage(fields.percentage) end
        if fields.r or fields.g or fields.b then
            row.tint=Color.new(amount(fields.r or 1),amount(fields.g or 1),amount(fields.b or 1))
        end
        return row
    end
    function methods:loadBlockFluids(block,replace)
        if replace and self.fluids then self.fluids:clear() end
        values(block,function(k,v) if k=='fluid' then append(self,self:readFluid(v)) end end)
        for i=0,block.children:size()-1 do
            local child=block.children:get(i)
            if child.type:lower()=='fluid' then append(self,self:readFluidAsBlock(child)) end
        end
    end
    local scalars={capacity='capacity',rainfactor='rain',transferrate='rate'}
    local flags={pickrandomfluid='random',inputlocked='locked',opened='opened',hiddenamount='hidden',
                 fillswithcleanwater='clean'}
    function methods:PreReload()
        self.whitelist,self.blacklist,self.fluids=nil,nil,nil
        self.label,self.capacity='FluidContainer',1
        self.lo,self.hi,self.fixed,self.random=0,1,false,false
        self.locked,self.opened,self.hidden=false,true,false
        self.rain,self.clean,self.sound,self.rate=0,false,'DrinkingFromGeneric',1
    end
    function methods:load(block)
        local replace=block.id and block.id:lower()=='override'
        values(block,function(k,v)
            if scalars[k] then self[scalars[k]]=amount(v)
            elseif flags[k] then self[flags[k]]=v:lower()=='true'
            elseif k=='containername' then self.label=sanitize(v)
            elseif k=='customdrinksound' then self.sound=v
            elseif k=='initialpercent' then self.lo,self.hi,self.fixed=amount(v),amount(v),true
            elseif k=='initialpercentmin' then self.lo,self.fixed=amount(v),true
            elseif k=='initialpercentmax' then self.hi,self.fixed=amount(v),true end
        end)
        for i=0,block.children:size()-1 do
            local child=block.children:get(i)
            local k=child.type:lower()
            if k=='fluids' then self:loadBlockFluids(child,replace)
            elseif k=='whitelist' or k=='blacklist' then
                local f=not replace and self[k] or FluidFilterScript.GetAnonymous(k=='whitelist')
                f:LoadAnonymousFromBlock(child)
                self[k]=f
            end
        end
    end
    function methods:copyFrom(other)
        if self==other then return end
        self:PreReload()
        for _,k in ipairs({'label','capacity','lo','hi','fixed','random','locked','opened',
                           'hidden','rain','clean','sound','rate'}) do self[k]=other[k] end
        for _,key in ipairs({'whitelist','blacklist'}) do
            if other[key] then self[key]=other[key]:copy() end
        end
        if not other.fluids then return end
        self.fluids=ArrayList.new()
        for i=0,other.fluids:size()-1 do
            local from=other.fluids:get(i)
            local row=self:getOrCreateFluidScript(from:getFluidType())
            row:setPercentage(from:getPercentage())
            local color=from:getCustomColor()
            if color then row.tint=Color.new(color.r,color.g,color.b) end
            append(self,row)
        end
    end
    function methods:OnScriptsLoaded()
        self.capacity=math.max(minCapacity,self.capacity)
        self.lo,self.hi=math.min(self.lo,self.hi),math.max(self.lo,self.hi)
        self.lo,self.hi=math.max(0,math.min(1,self.lo)),math.max(0,math.min(1,self.hi))
        local rows=self.fluids
        if rows and not self.random then
            local total=0
            for i=rows:size()-1,0,-1 do total=float(total+rows:get(i):getPercentage()) end
            if total~=0 then
                for i=rows:size()-1,0,-1 do
                    local p=rows:get(i)
                    p:setPercentage(p:getPercentage()/total)
                end
            end
        end
        if self.whitelist then self.whitelist:createFilter():seal() end
        if self.blacklist then self.blacklist:createFilter():seal() end
    end
    function methods:getWhitelistCopy()
        if self.whitelist then return self.whitelist:getFilter():copy() end
    end
    function methods:getBlacklistCopy()
        if self.blacklist then return self.blacklist:getFilter():copy() end
    end
    function methods:getInitialAmount()
        if not self.fixed then return self.capacity end
        local lo,hi=float(self.lo*self.capacity),float(self.hi*self.capacity)
        if lo==hi then return lo end
        return ZombRandFloat(lo,hi)
    end
    local function accessor(k) return function(self) return self[k] end end
    for key,k in pairs({getContainerName='label',getCustomDrinkSound='sound',getCapacity='capacity',
            getInitialFluids='fluids',isInitialFluidsIsRandom='random',getInputLocked='locked',
            getCanEmpty='opened',isHiddenAmount='hidden',getRainCatcher='rain',
            isFilledWithCleanWater='clean',getTransferRate='rate'}) do methods[key]=accessor(k) end
    local function new()
        local s=make(kind,methods)
        s:PreReload()
        return s
    end
    kind.CreateComponentScript=new
    FluidContainerScript={new=new}
    function kind:CreateComponent() return fc.CreateContainer() end
    function kind:CreateComponentFromScript(script)
        if not script or script.type~=kind then return nil end
        local part=self:CreateComponent()
        part:readFromScript(script)
        return part
    end
    function api.fluidTemplate(def,fields)
        local v=fields.fluidScript
        local s=new()
        s:setParent(def)
        s.label,s.capacity,s.locked,s.opened=v.name,v.capacity,v.locked,v.opened
        s.sound,s.clean=fields.fluidDrinkSound,fields.fluidCleanWater
        s.hidden,s.rain,s.rate,s.random=v.hidden,v.rain,v.rate,v.random
        if v.lo then s.lo,s.hi,s.fixed=v.lo/v.capacity,v.hi/v.capacity,true end
        for _,choice in ipairs(v.choices) do
            local row=s:getOrCreateFluidScript(choice.kind)
            local rgb=choice.rgb
            if rgb then row.tint=Color.new(float(rgb[1]/255),float(rgb[2]/255),float(rgb[3]/255)) end
            append(s,row)
        end
        return s
    end
end
installFluidScript(api.makeComponentScript)
function c:readFromScript(script)
    assert(allocated[self] and not self.entity,'unowned fluid container required')
    self.whitelist,self.blacklist=script:getWhitelistCopy(),script:getBlacklistCopy()
    self.name,self.sound=script:getContainerName(),script:getCustomDrinkSound()
    self.rain,self.clean=script:getRainCatcher(),script:isFilledWithCleanWater()
    self.rate=script:getTransferRate()
    self.locked,self.opened=false,true
    self:setCapacity(script:getCapacity())
    local rows=script:getInitialFluids()
    if rows and not rows:isEmpty() and script:getInitialAmount()>0 then
        local n=script:getInitialAmount()
        local function fill(row)
            local f=row:getFluid()
            if f then add(self,f,float(n*row:getPercentage()),row:getCustomColor()) end
        end
        if rows:size()==1 then fill(rows:get(0))
        elseif script:isInitialFluidsIsRandom() then fill(rows:get(ZombRand(rows:size())))
        else for i=0,rows:size()-1 do fill(rows:get(i)) end end
    end
    self.locked,self.opened,self.hidden=script:getInputLocked(),script:getCanEmpty(),script:isHiddenAmount()
end
function c:removeFluid(n,want,result)
    if type(n)=='boolean' then want,n=n,self.amount end
    if result then result:clear() elseif want then result=FluidConsume.Alloc() end
    local amount=math.max(0,math.min(self.amount,float(n or self.amount)))
    if amount>0 then
        if result then result:setAmount(amount) end
        local rows=portions(self)
        for i=#rows,1,-1 do
            local p=rows[i]
            local removed=float(amount*p.percentage)
            if result then
                local effect=p.fluid:getPoisonInfo()
                if effect then result:setPoisonEffect(effect:getPoisonEffect(removed,p.percentage)) end
                api.addFluidProperties(result,p.fluid:getProperties(),removed)
            end
            p.amount=math.max(0,float(p.amount-removed))
        end
        recalculateCaches(self,true,true)
    end
    return result
end
function c:copyFluidsFrom(other)
    if other==self then return end
    clearParts(self)
    for _,part in ipairs(portions(other)) do add(self,part.fluid,part.amount,part.color) end
    recalculateCaches(self,true)
end
function c:copy()
    local result=fc.CreateContainer()
    result.name,result.capacity=self.name,self.capacity
    result:copyFluidsFrom(self)
    if self.whitelist then result.whitelist=self.whitelist:copy() end
    if self.blacklist then result.blacklist=self.blacklist:copy() end
    return result
end
function fc.CanTransfer(from,to)
    if not from or not to or from==to or from:isEmpty() or to:isFull() or to:isInputLocked() then return false end
    local owner=to.entity
    local container=owner and owner.getContainer and owner:getContainer()
    local parent=container and container.getParent and container:getParent()
    if parent and parent.hasFullInventory and parent:hasFullInventory() then return false end
    local total=#portions(to)
    for _,p in ipairs(portions(from)) do
        if not to:canAddFluid(p.fluid) then return false end
        if not to:contains(p.fluid) then total=total+1 end
    end
    return total<=8
end
function fc.GetTransferReason(from,to,testFirst)
    local why='Mixing_Locked'
    if testFirst and fc.CanTransfer(from,to) then why='Allowed'
    elseif not from then why='Source_Null'
    elseif not to then why='Target_Null'
    elseif from==to then why='Equal'
    elseif from:isEmpty() then why='Source_Empty'
    elseif to:isFull() then why='Target_Full'
    elseif to:isInputLocked() then why='Target_Locked'
    else
        for _,p in ipairs(portions(from)) do
            if not allowed(to,p.fluid) then why='Target_Filter' break end
        end
    end
    return Translator.getFluidText('Fluid_Reason_'..why)
end
function fc.Transfer(from,to,amount,keep)
    if not fc.CanTransfer(from,to) then return end
    local n=math.min(float(amount or from.amount),from.amount,float(to.capacity-to.amount))
    if n<=0 then return end
    local rows=portions(from)
    for i=#rows,1,-1 do
        local p=rows[i]
        local volume=float(n*p.percentage)
        if volume>0 then merge(to,p.fluid,volume,p.color) end
        if not keep then p.amount=math.max(0,float(p.amount-volume)) end
    end
    if not keep then recalculateCaches(from,true,true) end
    recalculateCaches(to,true)
end
function c:transferFrom(other,amount) fc.Transfer(other,self,amount) end
function c:transferTo(other,amount) fc.Transfer(self,other,amount) end
local function has(bits,flag) return bits%(flag*2)>=flag end
function api.checkFluidFrame(self)
    local capacity,amount,rain=float(self.capacity),float(self.amount),float(self.rain or 0)
    assert(capacity>=minCapacity and amount>=0 and amount<=capacity,'invalid container amount')
    assert(type(self.name)=='string' and #self.name<=32767,'invalid fluid container name')
    if amount>0 then assert(self:getPrimaryFluid(),'unavailable primary fluid') end
    local rows,seen,total=portions(self),{},0
    assert(#rows<=8,'too many fluid types')
    for _,p in ipairs(rows) do
        assert(p.parent==self and not seen[p.fluid] and p.amount>0 and p.amount<math.huge
            and Fluid.Get(p.fluid.name)==p.fluid,'invalid fluid portion')
        total=float(total+p.amount)
        seen[p.fluid]=true
    end
    assert(math.abs(total-amount)<=0.001,'invalid fluid total')
    return capacity,amount,rain
end
function c:save(out)
    local capacity,amount,rain=api.checkFluidFrame(self)
    local rows=portions(self)
    local flags=(capacity~=1 and 1 or 0)+(amount>0 and (#rows==1 and 6 or 2) or 0)
        +(self.whitelist and 8 or 0)+(self.blacklist and 16 or 0)
        +(self.locked and 32 or 0)+(self.opened and 64 or 0)
        +(self.name~='FluidContainer' and 128 or 0)+(self.hidden and 256 or 0)+(rain>0 and 512 or 0)
    api.writeShortFlags(out,flags)
    if capacity~=1 then out:putFloat(capacity) end
    if amount>0 then
        if #rows>1 then out:put(#rows) end
        for _,p in ipairs(rows) do FluidInstance.save(p,out) end
    end
    if self.whitelist then self.whitelist:save(out) end
    if self.blacklist then self.blacklist:save(out) end
    if has(flags,128) then GameWindow.WriteString(out,self.name) end
    if rain>0 then out:putFloat(rain) end
end
function api.loadFluidPayload(self,source,version,finish)
    assert(allocated[self],'fluid load needs a detached container')
    local input=api.bufferCursor(source)
    local flags=api.readShortFlags(input)
    assert(flags>=0 and flags<1024 and (not has(flags,4) or has(flags,2)),'invalid fluid header')
    local capacity=has(flags,1) and float(input:getFloat()) or 1
    assert(capacity>=minCapacity,'invalid fluid capacity')
    local rows,amount,seen={},0,{}
    if has(flags,2) then
        local n=has(flags,4) and 1 or input:get()
        assert(n>=1 and n<=8,'invalid fluid count')
        for i=1,n do
            local value=FluidInstance.load(input,version)
            assert(not seen[value.fluid] and value.amount>0,'invalid fluid portion')
            amount=float(amount+value.amount)
            assert(amount<=capacity+0.001,'fluid outside container capacity')
            seen[value.fluid],rows[i]=true,value
        end
    end
    local function loadFilter(flag)
        if has(flags,flag) then
            local f=FluidFilter.new()
            f:load(input,version)
            return f
        end
    end
    local white,black=loadFilter(8),loadFilter(16)
    local label=has(flags,128) and GameWindow.ReadString(input) or 'FluidContainer'
    local rain=has(flags,512) and float(input:getFloat()) or 0
    assert(rain>=0,'invalid rain catcher')
    if finish then finish(input) end
    clearParts(self)
    self.capacity,self.portions=capacity,rows
    for _,p in ipairs(rows) do p:setParent(self) end
    self.whitelist,self.blacklist=white,black
    self.name,self.rain=label,rain
    self.locked,self.opened,self.hidden=has(flags,32),has(flags,64),has(flags,256)
    recalculateCaches(self,true)
    source:position(input:position())
end
function c:load(source,version) api.loadFluidPayload(self,source,version) end
c.saveSyncData=c.save
function c:loadSyncData(input) self:load(input,251) end
"#;
