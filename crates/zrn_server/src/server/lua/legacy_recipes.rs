//! Legacy recipe lookups read only the supplied inventory views. A recipe
//! record may match a single source, with stable ties in container order.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let float=lua.create_function(|_,v:f32| Ok(v))?;
    for chunk in [MONITOR, RECORDS, PLAN, MANAGER, PERFORM] {
        lua.load(chunk).set_mode(ChunkMode::Text).call::<()>((api.clone(),float.clone()))?;
    }
    Ok(())
}

const MONITOR: &str = r#"
local m={}
RecipeMonitor=m
local enabled,suspended,id,tabs,prefix=false,false,-1,0,''
local lines,colors,recipeLines=ArrayList.new(),ArrayList.new(),ArrayList.new()
local name,recipe='none',nil
local black,gray=Color.black,Color.new(0.5,0.5,0.5)
local maroon,heading=Color.new(128/255,0,0),Color.new(139/255,69/255,19/255)
m.colNeg,m.colPos,m.colHeader=maroon,Color.new(0,100/255,0),heading
function m.Enable(value) enabled=value==true end
function m.IsEnabled() return enabled end
function m.getMonitorID() return id end
function m.getColGray() return gray end
function m.getColBlack() return black end
function m.setRecipe(value) recipe,name=value,value:getOriginalname() end
function m.getRecipeName() return name end
function m.getRecipe() return recipe end
function m.getRecipeLines() return recipeLines end
function m.canLog() return Core.debug==true and enabled and not suspended end
function m.suspend() suspended=true end
function m.resume() suspended=false end
local function setTabStr() prefix=string.rep('  ',math.max(tabs,0)) end
function m.ResetTabs() tabs=0; setTabStr() end
function m.SetTab(n)
    if m.canLog() then
        assert(n>=-1024 and n<=1024 and n%1==0)
        tabs=n
        setTabStr()
    end
end
function m.IncTab() m.SetTab(tabs+1) end
function m.DecTab() m.SetTab(math.max(0,tabs-1)) end
function m.Log(text,color)
    if not m.canLog() then return end
    lines:add(prefix..tostring(text))
    colors:add(color or black)
end
function m.LogBlanc() m.Log('') end
function m.StartMonitor()
    if not enabled then return end
    id,suspended,recipe,name=id+1,false,nil,'none'
    lines:clear()
    colors:clear()
    recipeLines:clear()
    m.ResetTabs()
    m.Log('MonitorID = '..id)
end
function m.GetLines() return lines end
function m.GetColors() return colors end
function m.GetColorForLine(i)
    if i>=0 and i<colors:size() then return colors:get(i) end
    return black
end
function m.LogList(tag,values)
    if not m.canLog() then return end
    m.Log(tag..' {')
    m.IncTab()
    if values then
        for i=0,values:size()-1 do m.Log(tostring(values:get(i))) end
    end
    m.DecTab()
    m.Log('}')
end
function m.getContainerString(c)
    if not c then return 'ItemContainer:[null]' end
    local parent=c:getParent()
    if parent then
        local str='ItemContainer:[type:'..c:getType()..', parent:PlayerInventory'
        if parent.getInventory then return str..']' end
        local sprite=parent.getSprite and parent:getSprite()
        if sprite then return str..', sprite:'..tostring(sprite:getName())..']' end
    end
    return c:toString()
end
local function logContainers(tag,values,full)
    if not m.canLog() then return end
    m.Log(tag..' {')
    m.IncTab()
    if values then
        for i=0,values:size()-1 do
            local c=values:get(i)
            m.Log(m.getContainerString(c))
            if full then
                m.IncTab()
                local list=c:getItems()
                for j=0,list:size()-1 do m.Log('item > '..tostring(list:get(j))) end
                m.DecTab()
            end
        end
    else m.Log('null') end
    m.DecTab()
    m.Log('}')
end
function m.LogInit(r,actor,containers,selected,ignore,all)
    if not m.canLog() then return end
    m.Log('[Recipe]',heading)
    m.Log('Starting recipe: '..r:getOriginalname())
    m.Log('All items = '..tostring(all))
    m.Log('character = '..(actor.getFullName and actor:getFullName() or actor:getDisplayName()))
    m.Log('selected item = '..tostring(selected or 'null'))
    logContainers('containers',containers)
    m.LogBlanc()
end
local function joined(values)
    local names={}
    for i=0,values:size()-1 do names[i+1]=tostring(values:get(i)) end
    return '['..table.concat(names,', ')..']'
end
local function logSource(tag,source)
    m.Log(tag..' {')
    m.IncTab()
    if source then
        m.Log((source:isKeep() and '(keep)' or '')..(source:isDestroy() and '(destroy)' or '')
            ..'(count='..source:getCount()..')(use='..source:getUse()..'):')
        m.IncTab()
        m.Log('items='..joined(source:getItems()))
        m.Log('orig='..joined(source:getOriginalItems()))
        m.DecTab()
    end
    m.DecTab()
    m.Log('}')
end
function m.LogSources(sources)
    if not m.canLog() then return end
    m.Log('[Sources]',heading)
    if not sources then m.Log('Sources null.',maroon); return end
    for i=0,sources:size()-1 do logSource('['..i..'] Source: ',sources:get(i)) end
end
function m.LogItem(tag,item) if m.canLog() then m.Log(tag..' = '..tostring(item or 'null')) end end
function m.getResultString(result)
    return 'result = ['..result:getFullType()..', count='..result:getCount()..', drain='..result:getDrainableCount()..']'
end
"#;

const RECORDS: &str = r#"
local api,float=...
local function pooled()
    local class,pool={__metatable=false},{}
    class.__index=class
    function class.alloc(...)
        local obj=table.remove(pool) or setmetatable({},class)
        return obj:init(...)
    end
    function class:release()
        self:reset()
        if #pool<128 then pool[#pool+1]=self end
    end
    return class
end
api.recipePool=pooled
local kind,record,source=pooled(),pooled(),pooled()
function kind:init(name)
    self.name=name
    self.fluid=api.textStarts(name,'Fluid.')
    if self.fluid then self.value=Fluid.Get(name:sub(7)) end
    return self
end
function kind:reset() self.name,self.fluid,self.value=nil,false,nil end
function kind:getItemType() return self.name end
function kind:isUsesFluid() return self.fluid end
function kind:getSourceFluid() return self.value end
function kind:toString()
    return 'SourceType [itemType='..self.name..', sourceFluid='..tostring(self.value or 'null')
        ..', usesFluid='..tostring(self.fluid)..']'
end
kind.__tostring=kind.toString
function record:init(plan,item)
    self.plan,self.item,self.container=plan,item,item:getContainer()
    return self
end
function record:reset()
    self.container=nil
    self.plan,self.item,self.source,self.kind,self.order=nil,nil,nil,nil,nil
end
function record:getItem() return self.item end
function record:getSourceType() return self.kind end
function record:setSource(source,kind)
    self.source,self.kind,self.order=source,kind,#source.candidates+1
end
function record:toString()
    return 'item:'..tostring(self.item)..', sourceType='..tostring(self.kind or 'null')
end
record.__tostring=record.toString
function record:getPriority()
    if self.plan:getSelectedItem()==self.item then return 0 end
    if self.item:isEquipped() then return 1 end
    if self.item:isInPlayerInventory() then return 2 end
    return 3
end
function record:getUses()
    local item=self.item
    if self.source:isKeep() then return 100000000 end
    if self.kind:isUsesFluid() then
        local vessel=item:getFluidContainer()
        return vessel and vessel:getAmount() or 0
    end
    if self.source:isUseIsItemCount() then return 1 end
    if item:IsDrainable() then return item:getCurrentUses() end
    if item.food then return (math.modf(float(-item:getHungerChange()*100))) end
    return 1
end
function source:init(plan,index,line)
    self.plan,self.index,self.line=plan,index,line
    self.kinds,self.candidates,self.chosen={},{},{}
    self.items=ArrayList.new()
    local allowed=line:getItems()
    for i=0,allowed:size()-1 do self.kinds[i+1]=kind.alloc(allowed:get(i)) end
    return self
end
function source:reset()
    for _,r in ipairs(self.candidates) do r:release() end
    for _,k in ipairs(self.kinds) do k:release() end
    self.kinds,self.candidates,self.chosen,self.items=nil,nil,nil,nil
    self.plan,self.index,self.line=nil,-1,nil
end
function source:isKeep() return self.line:isKeep() end
function source:isDestroy() return self.line:isDestroy() end
function source:isUseIsItemCount() return self.line:getUse()<=0 end
function source:getUsesRequired()
    if self:isUseIsItemCount() then return self.line:getCount() end
    return self.line:getUse()
end
function source:getUsesTotalSourceItems()
    local sum=0
    for _,r in ipairs(self.candidates) do sum=float(sum+r:getUses()) end
    return sum
end
function source:getNumberOfTimesSourceCanBeDone()
    local cost=self:getUsesRequired()
    if cost<=0 then return 0 end
    return math.min(2147483647,math.floor(float(self:getUsesTotalSourceItems()/cost)))
end
function source:isValid() return self:getUsesTotalSourceItems()>=self:getUsesRequired() end
function source:isValidSourceItem(k,r)
    local item=r:getItem()
    if k:isUsesFluid() then
        local vessel,fluid=item:getFluidContainer(),k:getSourceFluid()
        return vessel~=nil and fluid~=nil and not vessel:isEmpty()
            and vessel:isPerceivedFluidToPlayer(fluid,self.plan:getCharacter())
    end
    local drain=item:IsDrainable()
    if k:getItemType()=='Water' and drain and item:isWaterSource() then return true end
    if k:getItemType()~=item:getFullType() then return false end
    local heat=self.plan:getRecipe():getHeat()
    if heat~=0 and drain and item:isCookable() then
        if heat>0 and float(item:getInvHeat()+1)<heat or heat<0 and item:getInvHeat()>heat then return false end
    end
    if item:getCategory()=='Clothing' and item:isFavorite() then return false end
    return self:isDestroy() or drain or self:isUseIsItemCount() or item.food~=nil
end
function source:assignItemRecord(r)
    for _,k in ipairs(self.kinds) do
        if self:isValidSourceItem(k,r) then
            r:setSource(self,k)
            self.candidates[#self.candidates+1]=r
            return true
        end
    end
    return false
end
function source:getCollectedItems() return self.items end
function source:clearCollectedItems()
    self.items:clear()
    self.chosen={}
end
function source:collectItems()
    table.sort(self.candidates,function(a,b)
        local x,y=a:getPriority(),b:getPriority()
        if x==y then return a.order<b.order end
        return x<y
    end)
    local required=self:getUsesRequired()
    for _,r in ipairs(self.candidates) do
        self.chosen[#self.chosen+1]=r
        self.items:add(r:getItem())
        required=float(required-r:getUses())
        if required<=0 then return end
    end
    self:clearCollectedItems()
end
api.recipeSource,api.recipeRecord=source,record
"#;

const PLAN: &str = r#"
local api=...
local plan=api.recipePool()
local function ensureResultsPerType(self,amount)
    if self.resultsPerType and #self.resultsPerType>=amount then return end
    local rows={}
    for i=1,amount do rows[i]=ArrayList.new() end
    self.resultsPerType=rows
end
local manager={}
RecipeManager=manager
function manager.validateRecipeContainsSourceItem(recipe,item)
    local lines=recipe:getSource()
    for i=0,lines:size()-1 do
        local names=lines:get(i):getItems()
        for j=0,names:size()-1 do
            local n=names:get(j)
            if n==item:getFullType() or n:sub(1,6)=='Fluid.' and item:getFluidContainer() then return true end
        end
    end
    return false
end
local function stillPresent(item)
    local container=item:getContainer()
    return container~=nil and container:contains(item)
end
local function inventory(chr,containers)
    if containers then return containers end
    local result=ArrayList.new()
    result:add(chr:getInventory())
    return result
end
function plan:init(recipe,chr,containers,selected,ignore,all)
    ensureResultsPerType(self,20)
    if selected and not stillPresent(selected) then selected=nil end
    if selected then
        assert(manager.validateRecipeContainsSourceItem(recipe,selected),
            'selected item not used by '..recipe:getOriginalname())
    end
    self.recipe,self.actor,self.selected,self.all=recipe,chr,selected,all
    self.lines,self.collected,self.valid={},false,true
    local sources=recipe:getSource()
    for i=0,sources:size()-1 do
        self.lines[i+1]=api.recipeSource.alloc(self,i,sources:get(i))
    end
    local available=inventory(chr,containers)
    for i=0,available:size()-1 do
        local items=available:get(i):getItems()
        for j=0,items:size()-1 do
            local item=items:get(j)
            if (not selected or stillPresent(selected)) and not (ignore and ignore:contains(item))
                and (selected==item or not chr:isEquippedClothing(item)) then
                local r=api.recipeRecord.alloc(self,item)
                for _,line in ipairs(self.lines) do
                    if line:assignItemRecord(r) then break end
                end
                if not r:getSourceType() then r:release() end
            end
        end
    end
    for _,line in ipairs(self.lines) do
        if not line:isValid() then self.valid=false; break end
    end
    return self
end
function plan:reset()
    for _,line in ipairs(self.lines) do line:release() end
    for _,results in ipairs(self.resultsPerType) do results:clear() end
    if self.usedItemProperties then self.usedItemProperties:reset() end
    self.lines,self.recipe,self.actor,self.selected=nil,nil,nil,nil
    self.all,self.collected,self.valid=false,false,false
end
function plan:getRecipe() return self.recipe end
function plan:getRecipeName() return self.recipe and self.recipe:getName() or 'Recipe.Null' end
function plan:getCharacter() return self.actor end
function plan:getSelectedItem() return self.selected end
function plan:isValid() return self.valid end
function plan:collectSourceItems()
    if self.collected then return end
    self.collected=true
    if not self.all and not self:isValid() then return end
    local missing=false
    for _,line in ipairs(self.lines) do
        line:collectItems()
        if line:getCollectedItems():isEmpty() then missing=true end
    end
    if missing and not self.all then
        for _,line in ipairs(self.lines) do line:clearCollectedItems() end
    end
end
function plan:getSourceItems(index)
    self:collectSourceItems()
    local out=ArrayList.new()
    if index~=nil then
        local line=self.lines[index+1]
        if not line then return nil end
        out:addAll(line:getCollectedItems())
    else
        for _,line in ipairs(self.lines) do out:addAll(line:getCollectedItems()) end
    end
    return out
end
function plan:getNumberOfTimesRecipeCanBeDone()
    if not self:isValid() then return 0 end
    local count=2147483647
    for _,line in ipairs(self.lines) do
        count=math.min(count,line:getNumberOfTimesSourceCanBeDone())
        if count<=0 then return 0 end
    end
    if count==2147483647 then return 0 end
    return count
end
function manager.getNumberOfTimesRecipeCanBeDone(recipe,chr,containers,selected)
    RecipeMonitor.suspend()
    local p=plan.alloc(recipe,chr,containers,selected,nil,true)
    local count=p:getNumberOfTimesRecipeCanBeDone()
    p:release()
    RecipeMonitor.resume()
    return count
end
local function collect(recipe,chr,containers,selected,ignore,all,index)
    RecipeMonitor.suspend()
    local p=plan.alloc(recipe,chr,containers,selected,ignore,all)
    local items=p:getSourceItems(index)
    p:release()
    RecipeMonitor.resume()
    return items
end
function manager.getSourceItemsAll(recipe,index,chr,containers,selected,ignore)
    return collect(recipe,chr,containers,selected,ignore,true,index)
end
function manager.getSourceItemsNeeded(recipe,index,chr,containers,selected,ignore)
    return collect(recipe,chr,containers,selected,ignore,false,index)
end
function manager.getAvailableItemsAll(recipe,chr,containers,selected,ignore)
    return collect(recipe,chr,containers,selected,ignore,true)
end
function manager.getAvailableItemsNeeded(recipe,chr,containers,selected,ignore)
    return collect(recipe,chr,containers,selected,ignore,false)
end
api.legacyPlan,api.recipeInventories=plan,inventory
"#;

const MANAGER: &str = r#"
local api,float=...
local manager=RecipeManager
local kind=ScriptType.Recipe
Recipe={}
Recipe.Source={new=function() return api.newLegacySource() end}
Recipe.Result={new=function() return api.newLegacyResult() end}
Recipe.RequiredSkill={new=function(perk,level) return api.newLegacySkill(perk,level) end}
function Recipe.new()
    return api.baseScriptObject(kind,api.newLegacyView())
end
api.registerScriptType(kind,Recipe.new)
local function resolve(recipe,name)
    local catalog=getScriptManager()
    local owner=recipe.getModule and recipe:getModule() or catalog:getModule('Base')
    local item=owner and owner:getItem(name)
    if item and not item:getObsolete() then return item end
    local modules=catalog.moduleList
    for i=0,modules:size()-1 do
        local module=modules:get(i)
        item=module:getItem(name)
        if item and not item:getObsolete() then return item end
    end
end
local function qualify(recipe)
    for _,line in ipairs(recipe.sources) do
        for i,name in ipairs(line.items) do
            if name~='Water' and name:sub(1,1)~='[' and not name:find('.',1,true) then
                local item=resolve(recipe,name)
                line.items[i]=item and item:getFullName() or '???.'..name
            end
        end
    end
    for _,result in ipairs(recipe.results) do
        if not result:getModule() then
            local item=resolve(recipe,result:getType())
            result:setModule(item and item:getModule():getName() or '???')
        end
    end
end
function manager.ScriptsLoaded()
    local recipes=getScriptManager():getAllRecipes()
    for i=0,recipes:size()-1 do qualify(recipes:get(i)) end
end
function manager.LoadedAfterLua()
    local recipes=getScriptManager():getAllRecipes()
    local types=ArrayList.new()
    for i=0,recipes:size()-1 do
        local r=recipes:get(i)
        for _,line in ipairs(r.sources) do
            local late=false
            for _,name in ipairs(line.items) do
                if name:sub(1,1)=='[' then late=true break end
            end
            if late then
                local names=ArrayList.new()
                for _,name in ipairs(line.items) do names:add(name) end
                ScriptManager.resolveGetItemTypes(names,types)
                for k=#line.items,1,-1 do line.items[k]=nil end
                for k=0,names:size()-1 do line.items[k+1]=names:get(k) end
                r.needed=nil
            end
        end
    end
end
api.afterRecipeScripts=manager.LoadedAfterLua
function manager.getKnownRecipesNumber(chr)
    local recipes=getScriptManager():getAllRecipes()
    local n=0
    for i=0,recipes:size()-1 do if chr:isRecipeKnown(recipes:get(i)) then n=n+1 end end
    return n
end
function manager.getDismantleRecipeFor(name)
    local recipes=getScriptManager():getAllRecipes()
    for i=0,recipes:size()-1 do
        local recipe=recipes:get(i)
        if api.textStarts(recipe:getName(),'dismantle ') then
            local sources=recipe:getSource()
            for j=0,sources:size()-1 do
                local names=sources:get(j):getItems()
                for k=0,names:size()-1 do
                    if api.textEqual(names:get(k),name) then return recipe end
                end
            end
        end
    end
end
function manager.GetMovableRecipeTool(primary,recipe,selected,chr,containers)
    if not recipe.getPrimaryTools then return end
    local source
    if primary then source=recipe:getPrimaryTools() else source=recipe:getSecondaryTools() end
    if not source or source:getItems():isEmpty() then return end
    local names=source:getItems()
    local items=manager.getAvailableItemsNeeded(recipe,chr,containers,selected)
    for i=0,items:size()-1 do
        local item=items:get(i)
        for j=0,names:size()-1 do
            if api.textEqual(item:getFullType(),names:get(j)) then return item end
        end
    end
end
local function validateHasRequiredSkill(recipe,chr)
    for i=0,recipe:getRequiredSkillCount()-1 do
        local skill=recipe:getRequiredSkill(i)
        if chr:getPerkLevel(skill:getPerk())<skill:getLevel() then return false end
    end
    return true
end
local function validateHasAllRequiredItems(recipe,chr,selected,containers)
    return not manager.getAvailableItemsNeeded(recipe,chr,containers,selected):isEmpty()
end
manager.HasAllRequiredItems=validateHasAllRequiredItems
function manager.isAllItemsUsableRotten(recipe,chr,selected,containers)
    if chr:getPerkLevel(Perks.Cooking)>=7 then return true end
    local items=manager.getAvailableItemsNeeded(recipe,chr,containers,selected)
    for i=0,items:size()-1 do
        local item=items:get(i)
        if item.food and item:isRotten() then return false end
    end
    return true
end
function manager.validateHasHeat(recipe,selected,containers,chr)
    local heat=recipe:getHeat()
    if heat==0 then return true end
    local items=manager.getAvailableItemsNeeded(recipe,chr,containers,selected)
    local name
    for i=0,items:size()-1 do
        local item=items:get(i)
        if item:IsDrainable() then name=item:getName(); break end
    end
    if not name then return false end
    local inventories=api.recipeInventories(chr,containers)
    for i=0,inventories:size()-1 do
        local contents=inventories:get(i):getItems()
        for j=0,contents:size()-1 do
            local item=contents:get(j)
            if item:getName()==name then
                local temperature=item:getInvHeat()
                if temperature and (heat<0 and temperature<=heat or heat>0 and float(temperature+1)>=heat) then return true end
            end
        end
    end
    return false
end
manager.hasHeat=manager.validateHasHeat
-- Both legacy object-proximity and perform checks are hard-disabled
-- in this revision. They also appear as separate diagnostic failures.
-- Keep the ordinary early exits, since searching ingredients may invoke Lua.
local objectAllowed,performAllowed=false,false
function manager.IsRecipeValid(recipe,chr,selected,containers)
    if not recipe:getResult() or not chr:isRecipeKnown(recipe) then return false end
    if selected and not manager.validateRecipeContainsSourceItem(recipe,selected) then return false end
    if not validateHasAllRequiredItems(recipe,chr,selected,containers)
        or not validateHasRequiredSkill(recipe,chr) then return false end
    return objectAllowed
end
function manager.printDebugRecipeValid(recipe,chr,selected,containers)
    local monitor,log=RecipeMonitor,DebugType.Recipe
    if monitor.canLog() then
        monitor.LogBlanc()
        monitor.Log('[DebugTestRecipeValid]',monitor.colHeader)
        monitor.IncTab()
    end
    local valid=true
    local function requireValue(ok,msg)
        if ok then return end
        valid=false
        log:warn(msg)
        if monitor.canLog() then monitor.Log(msg,monitor.colNeg) end
    end
    requireValue(recipe:getResult(),'invalid: recipe result is null.')
    requireValue(chr:isRecipeKnown(recipe),'invalid: recipe not known.')
    if selected then
        requireValue(manager.validateRecipeContainsSourceItem(recipe,selected),'invalid: recipe does not contain source item.')
    end
    requireValue(validateHasAllRequiredItems(recipe,chr,selected,containers),'invalid: recipe does not have all required items.')
    requireValue(validateHasRequiredSkill(recipe,chr),'invalid: character does not have required skill.')
    requireValue(objectAllowed,'invalid: recipe is not near required IsoObject.')
    requireValue(manager.validateHasHeat(recipe,selected,containers,chr),'invalid: recipe heat validation failed.')
    requireValue(performAllowed,'invalid: recipe can perform failed.')
    local summary='recipe overall valid: '..tostring(valid)
    log:println(summary)
    if monitor.canLog() then
        monitor.DecTab()
        monitor.Log(summary,valid and monitor.colPos or monitor.colNeg)
    end
end
local function deprecated(value)
    return function()
        DebugType.Recipe:error('Method is deprecated.')
        return value
    end
end
manager.IsItemDestroyed=deprecated(false)
manager.UseAmount=deprecated(0)
manager.DoesWipeUseDelta=deprecated(true)
manager.DoesUseItemUp=deprecated(false)
function manager.getUniqueRecipeItems(item,chr,containers)
    local recipes=getScriptManager():getAllRecipes()
    local result=ArrayList.new()
    for i=0,recipes:size()-1 do
        local recipe=recipes:get(i)
        if manager.IsRecipeValid(recipe,chr,item,containers) then result:add(recipe) end
    end
    if item and item.getWorldSprite and result:isEmpty() then
        local sprite=item:getWorldSprite()
        if sprite and api.textEqual(item:getType(),sprite) then
            local recipe=MovableRecipe.new()
            triggerEvent('OnDynamicMovableRecipe',sprite,recipe,item,chr)
            if recipe:isValid() and manager.IsRecipeValid(recipe,chr,item,containers) then result:add(recipe) end
        end
    end
    return result
end
"#;
const PERFORM: &str = r#"
local api,float=...
local plan,record,source=api.legacyPlan,api.recipeRecord,api.recipeSource
local m=RecipeMonitor
local used={}
used.__index=used
function used:reset()
    self.tainted,self.cooked,self.burnt,self.rotten,self.stale=false,false,false,false,false
    self.poisonLevel,self.poisonPower=-1,0
    self.condition,self.rottenness,self.itemUsed,self.foodUsed=0,0,0,0
end
function used:addInventoryItem(item)
    if item.food then
        self.tainted=self.tainted or item:isTainted()
        self.cooked=self.cooked or item:isCooked()
        self.burnt=self.burnt or item:isBurnt()
        local level=item:getPoisonDetectionLevel()
        if level>=0 and (self.poisonLevel<0 or self.poisonLevel>level) then self.poisonLevel=level end
        self.poisonPower=math.max(self.poisonPower,item:getPoisonPower())
        self.foodUsed=self.foodUsed+1
        local age,fresh,limit=item:getAge(),item:getOffAge(),item:getOffAgeMax()
        if age>limit then self.rotten=true
        elseif not self.rotten and limit<1000000000 then
            if age<fresh then
                self.rottenness=float(self.rottenness+float(0.5*age/fresh))
            else
                self.stale=true
                if limit>fresh then self.rottenness=float(self.rottenness+float(0.5+float(0.5*(age-fresh)/(limit-fresh)))) end
            end
        end
    end
    local limit=item:getConditionMax()
    if limit and limit>0 then self.condition=float(self.condition+float(item:getCondition()/limit)) end
    self.itemUsed=self.itemUsed+1
end
function record:applyUsesToItem(amount)
    local food=self:getItem()
    if food:IsDrainable() then
        food:setCurrentUses(food:getCurrentUses()-math.floor(amount))
        if self:getUses()<1 then api.usePreviewItem(food,false,false,1,false,false) end
        return
    end
    if not food.food or food:getHungerChange()>=0 then return end
    local available=float(-food:getHungerChange()*100)
    local share=math.max(0,math.min(1,float(math.min(available,amount)/available)))
    local function reduce(n) return float(n-float(n*share)) end
    local function reduceInteger(n) return n-math.modf(float(n*share)) end
    food:setHungChange(reduce(food:getHungChange()))
    food:setCalories(reduce(food:getCalories()))
    food:setCarbohydrates(reduce(food:getCarbohydrates()))
    food:setLipids(reduce(food:getLipids()))
    food:setProteins(reduce(food:getProteins()))
    food:setThirstChange(reduce(food:getThirstChangeUnmodified()))
    food:setFluReduction(reduceInteger(food:getFluReduction()))
    food:setPainReduction(reduce(food:getPainReduction()))
    food:setEndChange(reduce(food:getEnduranceChangeUnmodified()))
    food:setFoodSicknessChange(reduceInteger(food:getFoodSicknessChange()))
    food:setStressChange(reduce(food:getStressChangeUnmodified()))
    food:setFatigueChange(reduce(food:getFatigueChange()))
    if food:getHungerChange()>-0.01 then api.usePreviewItem(food,false,false,1,false,false) end
end
function record:applyUses(remaining,props)
    if remaining<=0 then return 0 end
    local item=self:getItem()
    if self.source:isKeep() then
        props:addInventoryItem(item)
        return float(remaining-1)
    end
    if self.kind:isUsesFluid() then
        local amount=math.min(self:getUses(),remaining)
        local consumed=item:getFluidContainer():removeFluid(amount,true)
        consumed:release()
        return float(remaining-amount)
    end
    props:addInventoryItem(item)
    if self.source:isDestroy() then
        assert(api.removePreviewItem(item),'cannot remove recipe item')
        return float(remaining-1)
    end
    if not item:IsDrainable() and not item.food then
        return float(remaining-api.usePreviewItem(item,true,false,math.floor(remaining),false,false))
    end
    local amount=math.min(self:getUses(),remaining)
    self:applyUsesToItem(amount)
    return float(remaining-amount)
end
function source:applyUses(props)
    local remaining=self:getUsesRequired()
    m.IncTab()
    for _,r in ipairs(self.chosen) do
        remaining=r:applyUses(remaining,props)
        if m.canLog() then m.Log('remaining uses = '..remaining) end
    end
    m.DecTab()
end
local function writable(p)
    local seen={}
    for _,line in ipairs(p.lines) do
        for _,r in ipairs(line.chosen) do
            local item=r:getItem()
            if seen[item] or r.container~=item:getContainer() or not api.editablePreview(item) or not api.isScratchContainer(item:getContainer())
                or api.inResource(item) or item:getWorldItem() then return false end
            seen[item]=true
            if not line:isKeep() then
                if item:getInventory() and not item:getInventory():isEmpty() then return false end
                if r.kind:isUsesFluid() and not api.writableFluid(item:getFluidContainer()) then return false end
            end
        end
    end
    return true
end
function plan:perform()
    self:collectSourceItems()
    if self.all or not self.valid or self:getSourceItems():isEmpty() or not writable(self) then return end
    local selected=self:getSelectedItem()
    if selected then
        self:getCharacter():removeFromHands(selected)
        -- Hand events can consume or move an ingredient before use.
        if not writable(self) then return end
    end
    local props=self.usedItemProperties or setmetatable({},used)
    self.usedItemProperties=props
    props:reset()
    for _,line in ipairs(self.lines) do line:applyUses(props) end
    if m.canLog() then m.Log('used items = '..props.itemUsed..', foods = '..props.foodUsed) end
    -- The legacy ItemRecipe.perform in this build produces no result list.
    -- Native CraftRecipe creation and receipts are handled separately.
    return nil
end
function RecipeManager.PerformMakeItem(recipe,selected,actor,containers)
    if not actor or not actor.removeFromHands or not api.isScratchContainer(actor:getInventory()) then return end
    if selected and not api.editablePreview(selected) then return end
    m.StartMonitor()
    m.setRecipe(recipe)
    m.LogInit(recipe,actor,containers,selected,nil,false)
    m.LogSources(recipe:getSource())
    local p=plan.alloc(recipe,actor,containers,selected,nil,false)
    local result=p:perform()
    p:release()
    return result
end
"#;
