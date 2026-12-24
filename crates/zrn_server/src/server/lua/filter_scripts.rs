use super::{ChunkMode,Lua,Table};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(FILTER_SCRIPTS).set_mode(ChunkMode::Text).call::<()>(api.clone())?;
    let float=lua.create_function(|_, n:f32| {
        n.is_finite().then_some(n).ok_or_else(|| mlua::Error::runtime("invalid script property"))
    })?;
    lua.load(DEFINITIONS).set_mode(ChunkMode::Text).call::<()>((api.clone(),float))
}

const FILTER_SCRIPTS:&str=r#"
local api=...
local manager=getScriptManager()
local function trim(value) return value and value:match('^%s*(.-)%s*$') or '' end
local function add(list,value)
    if not list:contains(value) then list:add(value) end
end
local function inputs(list,text)
    -- Java String.split discards trailing empty fields, retaining interior ones.
    text=text:gsub('/+$','')
    if text~='' then for word in (text..'/'):gmatch('(.-)/') do add(list,trim(word)) end end
end
local function read(info,block,fluid,deny)
    for i=0,block.values:size()-1 do
        local v=block.values:get(i)
        local key,text=trim(v:getKey()):lower(),trim(v:getValue())
        if text~='' then
            if fluid then
                if key=='fluid' then inputs(info.fluids,text)
                elseif key=='category' then inputs(info.categories,text)
                elseif key=='filtertype' then info.allow=text:lower()=='whitelist'
                elseif key=='whitelist' then info.allow=text:lower()=='true'
                elseif key=='blacklist' then info.allow=text:lower()~='true' end
            elseif key=='items' or key=='types' or key=='tags' then inputs(info[key],text) end
        end
    end
    for i=0,block.children:size()-1 do
        local child=block.children:get(i)
        local key=trim(child.type):lower()
        if not fluid and key=='blacklist' then read(deny,child,false,deny)
        elseif (fluid and (key=='fluids' or key=='categories'))
            or (not fluid and (key=='tags' or key=='items' or key=='types')) then
            for j=0,child.values:size()-1 do
                local value=trim(child.values:get(j).string)
                if value~='' and not value:find('=',1,true) then inputs(info[key],value) end
            end
        end
    end
end
local function begin(self,name,text)
    local block=assert(api.scriptParser.parse(text).children:get(0),'missing filter definition')
    if not self:getModule() then self:setModule(manager:getModule('Base')) end
    self:InitLoadPP(name)
    self:LoadCommonBlock(block)
    return block
end
local function selector()
    return {items=ArrayList.new(),types=ArrayList.new(),tags=ArrayList.new(),
            names=ArrayList.new(),kinds=ArrayList.new()}
end
local function resolve(info,temp)
    for i=0,info.types:size()-1 do
        local kind=ItemType.get(ResourceLocation.of(info.types:get(i)))
        add(info.kinds,kind)
    end
    info.names:clear()
    info.names:addAll(info.items)
    if not info.names:isEmpty() then ScriptManager.resolveGetItemTypes(info.names,temp) end
end
local function populated(info)
    return not info.names:isEmpty() or not info.kinds:isEmpty() or not info.tags:isEmpty()
end
local function includes(info,value)
    if not value or not populated(info) then return false end
    local full,kind
    if value.getScriptItem then
        local def=value:getScriptItem()
        full,kind=value:getFullType(),def and def:getItemType() or ItemType.NORMAL
    else
        full,kind=value:getFullName(),value:getItemType()
    end
    if not full then return false end
    if info.names:contains(full) or info.kinds:contains(kind) then return true end
    if not info.tags:isEmpty() then
        local tags=value:getTags()
        if tags then
            for i=0,tags:size()-1 do
                local path=ResourceLocation.of(tostring(tags:get(i))):getPath()
                if info.tags:contains(path) then return true end
            end
        end
    end
    return false
end
local items={}
local itemMT={__index=items,__metatable=false}
ItemFilterScript={}
function ItemFilterScript.new()
    local self=api.baseScriptObject(ScriptType.ItemFilter,setmetatable({},itemMT))
    self:PreReload()
    return self
end
function items:getName() return self:getScriptObjectName() end
function items:PreReload()
    self.positive,self.negative,self.parsed=selector(),selector(),false
end
function items:Load(name,text)
    read(self.positive,begin(self,name,text),false,self.negative)
    api.registerScript(self)
end
function items:parseFilter()
    if self.parsed then return end
    local temp=ArrayList.new()
    resolve(self.positive,temp)
    resolve(self.negative,temp)
    self.parsed=true
end
items.OnLoadedAfterLua=items.parseFilter
function items:allowsItem(item)
    return not includes(self.negative,item) and (not populated(self.positive) or includes(self.positive,item))
end
local liquids={}
local liquidMT={__index=liquids,__metatable=false}
FluidFilterScript={}
local function create(isAnonymous,allow)
    local self=api.baseScriptObject(ScriptType.FluidFilter,setmetatable({anonymous=isAnonymous},liquidMT))
    self:PreReload()
    self.allow=allow~=false
    return self
end
function FluidFilterScript.new() return create(false) end
function FluidFilterScript.GetAnonymous(allow) return create(true,allow) end
function liquids:PreReload()
    self.fluids,self.categories,self.filter,self.allow=ArrayList.new(),ArrayList.new(),nil,true
end
function liquids:copy()
    local clone=create(self.anonymous,self.allow)
    clone.fluids:addAll(self.fluids)
    clone.categories:addAll(self.categories)
    clone:InitLoadPP(self:getScriptObjectName())
    clone:setModule(self:getModule())
    return clone
end
function liquids:isSingleFluid() return self.fluids:size()==1 and self.categories:isEmpty() end
function liquids:addFluid(name) add(self.fluids,name) end
function liquids:addCategory(name) add(self.categories,name) end
function liquids:getFilter() return self.filter end
function liquids:createFilter()
    local f=FluidFilter.new()
    f:setFilterType(self.allow and FilterType.Whitelist or FilterType.Blacklist)
    for i=0,self.categories:size()-1 do
        f:add(assert(FluidCategory[self.categories:get(i)],'unknown fluid category'))
    end
    for i=0,self.fluids:size()-1 do
        f:add(assert(Fluid.Get(self.fluids:get(i)),'unknown fluid'))
    end
    self.filter=f
    return f
end
function liquids:getVersion(hash)
    local name=self:getScriptObjectName()
    if name then hash:add(name) end
end
function liquids:OnPostWorldDictionaryInit() self:createFilter() end
function liquids:Load(name,text)
    assert(not self.anonymous,'anonymous filter')
    read(self,begin(self,name,text),true)
    api.registerScript(self)
end
function liquids:LoadAnonymousFromBlock(block)
    assert(self.anonymous,'named filter')
    self:InitLoadPP('anonymous')
    read(self,block,true)
end
function liquids:LoadAnonymousSingleFluid(name)
    assert(self.anonymous,'named filter')
    self:InitLoadPP('anonymous')
    self.fluids:add(name)
end
api.registerScriptType(ScriptType.ItemFilter,ItemFilterScript.new)
api.registerScriptType(ScriptType.FluidFilter,FluidFilterScript.new)
function manager:getItemFilter(name) return api.findScript(ScriptType.ItemFilter,name) end
function manager:getAllItemFilters() return api.listScripts(ScriptType.ItemFilter) end
function manager:getFluidFilter(name) return api.findScript(ScriptType.FluidFilter,name) end
function manager:getAllFluidFilters() return api.listScripts(ScriptType.FluidFilter) end
function manager:getAllItemsWithTag(tag)
    return self:getItemsTag(tag)
end
function manager:getSpecificEntity(name)
    local module,short=name:match('^([^.]+)%.(.+)$')
    if module and self:getModule(module,false) then return self:getGameEntityScript(short) end
end
function manager:getAllBuildableRecipes()
    local entities=self:getAllGameEntities()
    local result=ArrayList.new()
    for i=0,entities:size()-1 do
        local part=entities:get(i):getComponentScriptFor(ComponentType.CraftRecipe)
        local recipe=part and part:getCraftRecipe()
        if recipe and recipe:isBuildableRecipe() then result:add(recipe) end
    end
    return result
end
"#;
const DEFINITIONS:&str=r#"
local api,float=...
local manager=getScriptManager()
local property,def={},{}
local props={'FatigueChange','HungerChange','StressChange','ThirstChange','UnhappyChange',
    'Calories','Carbohydrates','Lipids','Proteins','Alcohol','FluReduction','PainReduction',
    'EnduranceChange','FoodSicknessChange'}
local propertyMT={__index=property,__metatable=false}
function property:matchesKey(s) return s~=nil and self.name:lower()==s:lower() end
function property:set(value) self.value=float(value) end
function property:get() return self.value end
function property:isSet() return self.value~=self.default end
function property:reset() self.value=self.default end
function property:toString()
    return self.default==0 and '0.0' or tostring(self.default)
end
propertyMT.__tostring=property.toString
function def:addProperty(name,initial)
    local key=name:lower()
    assert(not self.props[key],'duplicate fluid property')
    local p=setmetatable({name=name,default=initial,value=initial},propertyMT)
    self.props[key]=p
    return p
end
for i,name in ipairs(props) do
    local key,percent,integer=name:lower(),i<=4,name=='FoodSicknessChange'
    def['get'..name]=function(self)
        local v=self.props[key]:get()
        if percent then return float(v/100) end
        if integer then return math.max(-2147483648,math.min(2147483647,(math.modf(v)))) end
        return v
    end
end
function def:hasPropertiesSet()
    for _,p in pairs(self.props) do if p:isSet() then return true end end
    return false
end
function def:PreReload()
    self.vanilla,self.mod=false,nil
    self.kind,self.custom=FluidType.None,nil
    self.colorName=nil
    self.color:set(0,0,1,1)
    self.categories:clear()
    self.label='Fluid'
    self.white,self.black=nil,nil
    self.poison,self.effect,self.minimum,self.ratio=false,PoisonEffect.None,1,0
    for _,p in pairs(self.props) do p:reset() end
end
local mt={__index=def,__metatable=false}
FluidDefinitionScript={}
function FluidDefinitionScript.new()
    local self=api.baseScriptObject(ScriptType.FluidDefinition,setmetatable({
        props={},color=Color.new(0,0,1,1),categories=HashSet.new()},mt))
    for _,name in ipairs(props) do self:addProperty(name:sub(1,1):lower()..name:sub(2),0) end
    self:PreReload()
    local init=self.InitLoadPP
    function self:InitLoadPP(name)
        init(self,name)
        local bodies=self:getLoadedScriptBodies()
        if bodies:size()>=2 then self.mod=bodies:get(bodies:size()-2) end
        if self.mod=='pz-vanilla' then self.vanilla=true end
    end
    return self
end
function def:getExistsAsVanilla() return self.vanilla end
function def:isVanilla() return self.mod=='pz-vanilla' end
function def:getModID() return self.mod end
function def:getFluidType() return self.kind end
function def:getFluidTypeString() return self.custom end
function def:getDisplayName() return self.label end
function def:getColor()
    if self.colorName then
        local c=assert(Colors.GetColorByName(self.colorName),'unknown fluid color')
        self.color:set(c)
    end
    return self.color
end
function def:getCategories() return self.categories end
function def:getBlendWhitelist() return self.white end
function def:getBlendBlackList() return self.black end
function def:getPoisonMaxEffect() return self.effect end
function def:getPoisonMinAmount() return self.minimum end
function def:getPoisonDiluteRatio() return self.ratio end
local function trim(s) return s and s:match('^%s*(.-)%s*$') or '' end
local function fields(block,fn)
    for i=0,block.values:size()-1 do
        local value=block.values:get(i)
        local k,v=trim(value:getKey()):lower(),trim(value:getValue())
        if k~='' and v~='' then fn(k,v) end
    end
end
local function number(x) return float((assert(tonumber(x),'invalid fluid property'))) end
function def:LoadCategories(block)
    for i=0,block.values:size()-1 do
        local name=trim(block.values:get(i).string)
        if name~='' then self.categories:add((assert(FluidCategory[name],'unknown fluid category'))) end
    end
end
function def:LoadProperties(block)
    fields(block,function(key,value)
        local prop=self.props[key]
        if prop and prop:matchesKey(key) then prop:set(number(value)) end
    end)
end
function def:LoadPoison(block)
    fields(block,function(key,value)
        self.poison=true
        if key=='maxeffect' then self.effect=assert(PoisonEffect[value],'unknown effect')
        elseif key=='minamount' then self.minimum=number(value)
        elseif key=='diluteratio' then self.ratio=number(value) end
    end)
end
function def:Load(name,text)
    local block=assert(api.scriptParser.parse(text).children:get(0),'missing fluid definition')
    if not self:getModule() then self:setModule(manager:getModule('Base')) end
    self:InitLoadPP(name)
    self:LoadCommonBlock(block)
    self.kind=FluidType.FromNameLower(name) or FluidType.Modded
    self.custom=self.kind==FluidType.Modded and name or nil
    fields(block,function(k,v)
        if k=='displayname' then self.label=v
        elseif k=='colorreference' then self.colorName=v
        elseif k=='r' or k=='g' or k=='b' then self.color[k]=number(v)
        elseif k=='color' then
            local r,g,b=v:match('^([^:]+):([^:]+):([^:]+)$')
            if r then self.color.r,self.color.g,self.color.b=number(r),number(g),number(b) end
        end
    end)
    for i=0,block.children:size()-1 do
        local child=block.children:get(i)
        local k=trim(child.type):lower()
        if k=='blendwhitelist' or k=='blendblacklist' then
            local filter=FluidFilterScript.GetAnonymous(k=='blendwhitelist')
            filter:LoadAnonymousFromBlock(child)
            self[k=='blendwhitelist' and 'white' or 'black']=filter
        elseif k=='categories' then self:LoadCategories(child)
        elseif k=='properties' then self:LoadProperties(child)
        elseif k=='poison' then self:LoadPoison(child) end
    end
    api.registerScript(self)
end
-- Register only after the script's post-load checks. These definitions
-- affect Lua views and never expand the host's accepted fluid dictionary.
local token,vessel=api.fluidTypeMethods,api.fluidMethods
local records={}
local priorName=token.getDisplayName
local poison={}
local poisonMT={__index=poison,__metatable=false}
function poison:getFluid() return self.fluid end
function poison:getPoisonEffect(volume,ratio) return self.maximum end
local function snapshot(filter) return filter and filter:createFilter():copy() end
local function bind(def)
    local kind=def:getFluidType()
    local key=kind==FluidType.Modded and def:getFluidTypeString() or kind
    local c=Color.new(def:getColor())
    local record={script=def,categories=HashSet.new(def:getCategories())}
    local maximum=def:getPoisonMaxEffect()
    if def:hasPropertiesSet() then
        local p=FluidProperties.new()
        p:setEffects(def:getFatigueChange(),def:getHungerChange(),def:getStressChange(),
            def:getThirstChange(),def:getUnhappyChange(),def:getAlcohol(),maximum:getPlayerEffect())
        p:setNutrients(def:getCalories(),def:getCarbohydrates(),def:getLipids(),def:getProteins())
        p:setReductions(def:getFluReduction(),def:getPainReduction(),def:getEnduranceChange(),def:getFoodSicknessChange())
        record.properties=p:getSealedFluidProperties()
    end
    if not Fluid.Get(key) and kind==FluidType.Modded then api.registerNamedFluids({key}) end
    local fluid=assert(Fluid.Get(key),'unavailable fluid type')
    if maximum~=PoisonEffect.None then
        record.effect=setmetatable({fluid=fluid,maximum=maximum,minimum=def:getPoisonMinAmount(),
            ratio=math.min(1,math.max(0,def:getPoisonDiluteRatio()))},poisonMT)
    end
    fluid:getColor():set(c)
    records[fluid]=record
end
function def:OnPostWorldDictionaryInit()
    local fluid=Fluid.Get(self.custom or self.kind)
    local record=fluid and records[fluid]
    if record and record.script==self then
        local white,black=snapshot(self.white),snapshot(self.black)
        record.white,record.black=white,black
    end
end
function token:getScript() local r=records[self]; return r and r.script end
function token:getDisplayName()
    local d=self:getScript()
    if d then return d:getDisplayName() end
    return priorName(self)
end
function token:isVanilla() local d=self:getScript(); return d~=nil and d:isVanilla() end
function token:getCategories()
    local r=records[self]
    if r then return HashSet.new(r.categories) end
end
function token:isCategory(category)
    local r=records[self]
    if r then return r.categories:contains(category) end
    return false
end
function token:getProperties() local r=records[self]; return r and r.properties end
function token:getPoisonInfo() local r=records[self]; return r and r.effect end
function token:isPoisonous() return self:getPoisonInfo()~=nil end
function token:canBlendWith(other)
    local r=records[self]
    return self==other or not r or (not r.white or r.white:allows(other)) and (not r.black or r.black:allows(other))
end
function Fluid.saveFluid(fluid,out)
    out:put(fluid and 1 or 0)
    if not fluid then return end
    local kind=fluid:getFluidType()
    if kind==FluidType.Modded then
        out:put(1)
        GameWindow.WriteString(out,fluid:getFluidTypeString())
    else
        out:put(0)
        out:put(kind:getId())
    end
end
function Fluid.loadFluid(input,version)
    if input:get()==0 then return nil end
    if input:get()~=0 then return Fluid.Get(GameWindow.ReadString(input)) end
    return Fluid.Get(FluidType.FromId(input:get()))
end
function vessel:getFluidInstance(fluid)
    for _,p in ipairs(api.fluidPortions(self)) do if p.fluid==fluid then return p end end
end
local function belongs(fluid,category)
    if not records[fluid] and category==FluidCategory.Water then
        return fluid==Fluid.Water or fluid==Fluid.TaintedWater or fluid==Fluid.CarbonatedWater
    end
    return fluid:isCategory(category)
end
function vessel:isCategory(category)
    for _,p in ipairs(api.fluidPortions(self)) do if belongs(p.fluid,category) then return true end end
    return false
end
function vessel:isAllCategory(category)
    for _,p in ipairs(api.fluidPortions(self)) do if not belongs(p.fluid,category) then return false end end
    return true
end
function vessel:isWaterOnlySource()
    return not self:isEmpty() and self:isAllCategory(FluidCategory.Water)
end
function vessel:isPoisonous()
    for _,p in ipairs(api.fluidPortions(self)) do if p.fluid:isPoisonous() then return true end end
    return false
end
function vessel:getPoisonAmount()
    local total=0
    for _,p in ipairs(api.fluidPortions(self)) do
        if p.fluid:isPoisonous() then total=float(total+p.amount) end
    end
    return total
end
function vessel:getPoisonRatio()
    local n=self:getPoisonAmount()
    if n<=0 then return 0 end
    if self:getAmount()<n then return 1 end
    return float(n/self:getAmount())
end
function vessel:getPoisonEffect()
    local effect=PoisonEffect.None
    for _,p in ipairs(api.fluidPortions(self)) do
        local info=p.fluid:getPoisonInfo()
        if info then
            local result=info:getPoisonEffect(float(self:getAmount()*p.percentage),p.percentage)
            if result:getLevel()>effect:getLevel() then effect=result end
        end
    end
    return effect
end
function vessel:isTaintedStatusKnown()
    if self:getPrimaryFluid()==Fluid.Bleach then return true end
    local option=getSandboxOptions():getOptionByName('EnableTaintedWaterText')
    return (not option or option:getValue()) and (self:contains(Fluid.TaintedWater) or self:contains(Fluid.Bleach))
        and self:getPoisonEffect()~=PoisonEffect.None
end
function vessel:getProperties()
    local result=SealedFluidProperties.new()
    for _,p in ipairs(api.fluidPortions(self)) do
        api.addFluidProperties(result,p.fluid:getProperties(),float(self:getAmount()*p.percentage))
    end
    return result
end
function def:OnScriptsLoaded(mode)
    assert(self.kind~=FluidType.None or self.custom,'missing fluid type')
    assert(not self.poison or self.effect~=PoisonEffect.None,'missing poison effect')
    bind(self)
end
api.registerScriptType(ScriptType.FluidDefinition,FluidDefinitionScript.new)
function manager:getFluidDefinitionScript(name) return api.findScript(ScriptType.FluidDefinition,name) end
function manager:getAllFluidDefinitionScripts() return api.listScripts(ScriptType.FluidDefinition) end
local initialized=false
function Fluid.FluidsInitialized() return initialized end
function Fluid.PreReloadScripts() initialized=false end
function Fluid.Reset()
    initialized=false
    records={}
    api.beginFluidReload(true)
end
function Fluid.Init(mode)
    initialized=false
    local scripts=manager:getAllFluidDefinitionScripts()
    api.beginFluidReload(false)
    records={}
    -- Resolve every named token before constructing cross-fluid filters.
    for i=0,scripts:size()-1 do scripts:get(i):OnScriptsLoaded(mode) end
    for i=0,scripts:size()-1 do scripts:get(i):OnPostWorldDictionaryInit() end
    api.endFluidReload()
    initialized=true
end
function api.installStockBeverages(rows)
    local base=manager:getModule('Base')
    for _,row in ipairs(rows) do
        if not manager:getFluidDefinitionScript(row.name) then
            local d=FluidDefinitionScript.new()
            d:setModule(base)
            d:InitLoadPP(row.name)
            d.kind=FluidType.FromNameLower(row.name) or FluidType.Modded
            d.custom=d.kind==FluidType.Modded and row.name or nil
            d.vanilla,d.mod=true,'pz-vanilla'
            d.label,d.colorName='Fluid_Name_'..row.name,row.color
            d.categories:add(FluidCategory.Beverage)
            if row.name=='Water' or row.name=='CarbonatedWater' then
                d.categories:add(FluidCategory.Water)
            else
                d.white=FluidFilterScript.GetAnonymous(true)
                d.white:addCategory('Beverage')
            end
            for i,n in ipairs(row.effects) do d.props[props[i]:lower()]:set(n) end
            for i,k in ipairs({'calories','proteins','lipids','carbohydrates'}) do
                d.props[k]:set(row.nutrients[i])
            end
            api.registerScript(d)
        end
    end
    Fluid.Init(ScriptLoadMode.Init)
end
"#;
