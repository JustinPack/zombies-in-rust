//! VM-local recipe methods. Keep the executable chunk in one native
//! declaration so changes to the method bodies invalidate their reviews.
pub(super) const METHODS: &str = r#"
-- A VM-local catalogue. A Lua edit never serves as a production craft plan.
local recipes,crafts,sourceRow,resultRow,bindLines,bindRanks,bindEntities,api=...
local manager=getScriptManager()
local wrap,asList=PZUnmodifiableList.wrap,PZArrayUtil.asList
local function list(t)
    return wrap(asList(t))
end
local function methods()
    local m={__metatable=false}
    m.__index=m
    return m
end
local old,source,result,skill,award,current=methods(),methods(),methods(),methods(),methods(),methods()
-- Mutable Java lists belong only to script-created recipes. The enrolled
-- catalogue keeps its read-only wrappers, and neither path authorizes a craft.
local writable=setmetatable({},{__mode='k'})
local function draft(t,kind) writable[t]=kind return t end
local function lines(owner,key,kind,limit)
    local values=owner[key]
    if not writable[owner] then return list(values) end
    local field='_'..key..'View'
    if owner[field] then return owner[field] end
    local view=asList(values)
    local function check(value)
        if kind=='item' then
            assert(type(value)=='string' and #value<=256,'invalid recipe item')
        else
            assert(writable[value]==kind,'invalid recipe entry')
        end
    end
    local function changed() owner.needed=nil end
    local function index(i,extra)
        assert(type(i)=='number' and i%1==0 and i>=0 and i<#values+extra,'invalid recipe index')
        return i+1
    end
    function view:set(i,v)
        local j=index(i,0)
        check(v)
        local old=values[j]
        values[j]=v
        changed()
        return old
    end
    function view:add(...)
        local i,v=...
        if select('#',...)==1 then v=i i=#values end
        assert(#values<limit,'recipe list limit')
        check(v)
        table.insert(values,index(i,1),v)
        changed()
        return true
    end
    function view:addAll(...)
        local i,entries=...
        if select('#',...)==1 then entries=i i=#values end
        local n=entries:size()
        local start=index(i,1)
        assert(n%1==0 and n>=0 and #values+n<=limit,'recipe list limit')
        local next={}
        for j=1,n do next[j]=entries:get(j-1) check(next[j]) end
        for j=1,n do table.insert(values,start+j-1,next[j]) end
        changed()
        return n>0
    end
    function view:remove(i)
        local byIndex=type(i)=='number'
        if not byIndex then
            i=self:indexOf(i)
            if i<0 then return false end
        end
        local taken=table.remove(values,index(i,0))
        changed()
        if byIndex then return taken end
        return true
    end
    function view:clear()
        for i=#values,1,-1 do values[i]=nil end
        changed()
    end
    function view:iterator()
        local n,pos,ready=#values,0,false
        local it={}
        function it:hasNext() return pos<n end
        function it:next()
            assert(n==#values and pos<n,'invalid recipe iteration')
            pos,ready=pos+1,true
            return values[pos]
        end
        function it:remove()
            assert(n==#values and ready,'invalid recipe removal')
            view:remove(pos-1)
            n,pos,ready=n-1,pos-1,false
        end
        return it
    end
    owner[field]=view
    return view
end
function api.newLegacySource()
    return draft(setmetatable({keep=false,destroy=false,count=1,uses=0,items={},original={}},source),'source')
end
function api.newLegacyResult()
    return draft(setmetatable({count=1,drain=0},result),'result')
end
function api.newLegacySkill(perk,level)
    local token=PerkFactory.getPerk(perk)
    assert(token and level%1==0 and level>=0 and level<=10,'invalid recipe skill')
    return setmetatable({token,level},skill)
end
function source:getItems() return lines(self,'items','item',256) end
function source:getOriginalItems() return lines(self,'original','item',256) end
function source:getOnlyItem()
    assert(#self.items==1,'expected one recipe alternative')
    return self.items[1]
end
function source:isKeep() return self.keep end
function source:isDestroy() return self.destroy end
function source:getCount() return self.count end
function source:getUse() return self.uses end
function source:setKeep(v) assert(type(v)=='boolean') self.keep=v end
function source:setDestroy(v) assert(type(v)=='boolean') self.destroy=v end
function source:setCount(v)
    assert(v>0 and v<=65535)
    self.count=v
    if self.owner then self.owner.needed=nil end
end
function source:setUse(v) assert(v>=0 and v<=65535) self.uses=v end
function result:getModule() return self.module end
function result:getType() return self.name end
function result:getCount() return self.count end
function result:getDrainableCount() return self.drain end
function result:getFullType() return (self.module or 'null')..'.'..(self.name or 'null') end
function result:setModule(v) assert(v==nil or type(v)=='string') self.module=v end
function result:setType(v) assert(type(v)=='string') self.name=v end
function result:setCount(v) assert(v>0 and v<=65535 and v%1==0) self.count=v end
function result:setDrainableCount(v) assert(v>=0 and v<=65535 and v%1==0) self.drain=v end
function old:getSource() return lines(self,'sources','source',64) end
function old:findSource(name)
    for _,s in ipairs(self.sources) do
        for _,n in ipairs(s.items) do if n==name then return s end end
    end
end
function old:getNumberOfNeededItem()
    if self.needed then return self.needed end
    local n=0
    for _,s in ipairs(self.sources) do
        if #s.items>0 then n=math.floor(n+s.count) end
    end
    return n
end
function old:isRequiresWorkstation() return false end
function old:getHeat() return 0 end
function old:getStationMultiplier() return 0.25 end
function old:getName() return self.display end
function old:setOriginalname(name)
    assert(type(name)=='string' and #name>0 and #name<=123)
    self.name=name
end
function old:getOriginalname() return self.name end
function api.newLegacyView()
    return draft(setmetatable({name='recipe',display='recipe',time=0,sources={},results={},required={},
        allowDestroyedItem=false,allowFrozenItem=false,allowRottenItem=false,allowOnlyOne=false,
        inSameInventory=false,removeResultItem=false,stopOnWalk=true,stopOnRun=true,hidden=false},old),'recipe')
end
function old:Load(name,body)
    local n=api.prepareDefinition(self,name)
    local block=type(body)=='string' and api.scriptParser.parse(body,self:getScriptObjectFullType()).children:get(0) or body
    self.name,self.display=n,getRecipeName and getRecipeName(n) or n
    self.recipeFileText=body
    self:LoadCommonBlock(block)
    for i=0,block.values:size()-1 do
        local text=block.values:get(i).string:match('^%s*(.-)%s*$')
        if text~='' and not text:find(':',1,true) then self:DoSource(text) end
    end
    api.registerScript(self)
end
function old:getFullType()
    local module=self.getModule and self:getModule()
    return (module and module:getName() or 'Base')..'.'..self.name
end
function old:DoSource(spec)
    if spec=='' then return end
    assert(#self.sources<64)
    local s=setmetatable(sourceRow(spec),source)
    if writable[self] then draft(s,'source') end
    s.owner=self
    self.needed=nil
    self.sources[#self.sources+1]=s
end
function old:DoResult(spec)
    assert(#self.results<64)
    local row=setmetatable(resultRow(spec),result)
    if writable[self] then draft(row,'result') end
    self.results[#self.results+1]=row
end
function old:getResult() return self.results[1] end
function old:getResults() return lines(self,'results','result',64) end
function old:getNearItem() return self.near end
function old:setNearItem(v) assert(v==nil or type(v)=='string') self.near=v end
function skill:getPerk() return self[1] end
function skill:getLevel() return self[2] end
function award:getPerk() return self[1] end
function award:getAmount() return self[2] end
function old:addRequiredSkill(perk,level)
    assert(#self.required<64)
    self.required[#self.required+1]=api.newLegacySkill(perk,level)
    self.skills=true
end
function old:clearRequiredSkills() self.required={} end
function old:getRequiredSkills()
    if not self.skills then return nil end
    local t=ArrayList.new()
    for _,s in ipairs(self.required) do
        local perk=PerkFactory.getPerk(s[1])
        t:add((perk and perk:getName() or tostring(s[1]))..' '..s[2])
    end
    return t
end
function old:getRequiredSkillCount() return #self.required end
function old:getRequiredSkill(i) return self.required[i+1] end
local movable=methods()
setmetatable(movable,{__index=old,__metatable=false})
MovableRecipe={}
function MovableRecipe.new()
    return draft(setmetatable({name='recipe',display='Disassemble Movable',worldSprite='',xpPerk=Perks.MAX,
        time=0,valid=false,sources={},results={},required={},animNode='Disassemble',
        removeResultItem=true,allowDestroyedItem=false},movable),'recipe')
end
function movable:setResult(full,count)
    local module,name=full:match('^([^.]+)%.([^.]+)')
    self.results[1]=draft(setmetatable({module=module,name=name,count=count,drain=0},result),'result')
end
local function appendSource(recipe,names,keep)
    assert(#recipe.sources<64 and #names<=256,'too many movable sources')
    local s=setmetatable({owner=recipe,items=names,original={},count=1,uses=0,keep=keep,destroy=false},source)
    draft(s,'source')
    recipe.sources[#recipe.sources+1]=s
    recipe.needed=nil
    return s
end
function movable:setSource(name) appendSource(self,{name},false) end
function movable:setTool(names,primary)
    local choices={}
    if names:find('/',1,true) then
        names=names:gsub('keep ','',1):match('^%s*(.-)%s*$'):gsub('/+$','')
        if names~='' then for name in (names..'/'):gmatch('(.-)/') do choices[#choices+1]=name end end
    else choices[1]=names end
    self[primary and 'primaryTools' or 'secondaryTools']=appendSource(self,choices,true)
end
function movable:getPrimaryTools() return self.primaryTools end
function movable:getSecondaryTools() return self.secondaryTools end
function movable:setRequiredSkill(perk,level)
    assert(#self.required<64 and perk and level%1==0)
    self.required[#self.required+1]=setmetatable({perk,level},skill)
    self.skills=true
end
function movable:setXpPerk(perk) self.xpPerk=perk end
function movable:getXpPerk() return self.xpPerk end
function movable:hasXpPerk() return self.xpPerk~=Perks.MAX end
function movable:setTime(value) self.time=value end
function movable:setName(name) self.display=name end
function movable:getWorldSprite() return self.worldSprite end
function movable:setWorldSprite(name) self.worldSprite=name end
function movable:isValid() return self.valid end
function movable:setValid(value) self.valid=value==true end
function current:getScriptObjectFullType() return self.name end
function current:getName() return string.sub(self.name,6) end
function current:getModID() return 'pz-vanilla' end
function current:getModName() return 'Project Zomboid' end
function current:getTranslationName()
    if self.overridden then return self.translation end
    return self:getName()
end
function current:overrideTranslationName(value)
    self.overridden,self.translation=true,value
end
function current:getOverlayMapper()
    if not self.overlayMapper then self.overlayMapper=OverlayMapper.new() end
    return self.overlayMapper
end
function current:getTagBits()
    if not self.tagBits then
        CraftRecipeManager.getAllRecipeTags()
        if not self.tagBits then self.tagBits=BitSet.new() end
    end
    return self.tagBits
end
function current:getMetaRecipe() return self.meta end
function current:checkMetaRecipe(actor,checkedRecipe)
    local parent=self:getMetaRecipe()
    if parent and not actor:isRecipeActuallyKnown(self) and actor:isRecipeActuallyKnown(parent) then
        actor:learnRecipe(self:getName(),false)
    end
end
function manager:checkMetaRecipes(actor)
    local all=self:getAllCraftRecipes()
    for i=0,all:size()-1 do
        local row=all:get(i)
        if row:getMetaRecipe()~=nil and not actor:isRecipeActuallyKnown(row) then
            row:checkMetaRecipe(actor)
        end
    end
end
function current:isVanilla() return self:getModID()=='pz-vanilla' end
function current:getExistsAsVanilla() return self.existsAsVanilla==true or self:isVanilla() end
function current:getModTags()
    if not self.modTags then
        self.modTags=ArrayList.new()
        for _,tag in ipairs(self.tags) do self.modTags:add(tag) end
    end
    return self.modTags
end
function current:setTags()
    if self.modTags then
        self.tags={}
        for i=0,self.modTags:size()-1 do self.tags[i+1]=self.modTags:get(i) end
        self.tagBits=nil
    end
end
function current:clearRequiredSkills() self.required={} end
function current:addRequiredSkill(perk,level)
    self.required[#self.required+1]=setmetatable({perk,level},skill)
end
function current:hasLuaCall(key) return self:getLuaCallString(key)~=nil end
function current:getLuaCallString(key)
    if self.luaCalls and self.luaCalls[key] then return self.luaCalls[key] end
    if self.tableAction and CraftRecipe and key==CraftRecipe.LuaCall.OnCreate then return self.tableAction end
end
local testCode,testCallback
function api.clearRecipePredicate()
    testCode,testCallback=nil,nil
end
function current:OnTestItem(item,actor)
    if not item then return false end
    local key=CraftRecipe and CraftRecipe.LuaCall.OnTest
    local code=key and self:getLuaCallString(key)
    if not code then return true end
    -- Only dispatch names in the VM's recipe predicate table.
    if testCode~=code or not testCallback then
        local name=code:match('^RecipeCodeOnTest%.([%a_][%w_]*)$')
        local fn=name and RecipeCodeOnTest and RecipeCodeOnTest[name]
        testCode,testCallback=code,type(fn)=='function' and fn or nil
    end
    if testCallback then return testCallback(item,actor)==true end
    return false
end
function current:getOnAddToMenu() return self.onAddToMenu end
-- Resolve registered scripts first. Exact stock actions from the bound
-- recipe set provide the fallback when the script module omits them.
function api.linkBoundActions()
    for _,row in ipairs(crafts) do
        if row.boundAction then
            local name=row.boundAction
            local action=manager:getTimedActionScript(name)
            if not action then
                action=TimedActionScript.new()
                action:Load(name,row.boundActionBody)
            end
            row.timedActionName,row.timedAction=name,action
            row.boundAction,row.boundActionBody=nil,nil
        end
    end
end
function current:getTimedActionScript() return self.timedAction end
function api.newRecipeView() return setmetatable({},current) end
function api.newRequiredSkill(perk,level) return setmetatable({perk,level},skill) end
function api.newCraftAward(perk,amount) return setmetatable({perk,amount},award) end
function current:getIconName() return self.icon end
function current:getRecipeGroup() return CraftRecipeGroup.fromString(self.recipeGroup) end
local function firstIcon(lines,field)
    for i=0,lines:size()-1 do
        local line=lines:get(i)
        if line:getResourceType()==ResourceType.Item then
            local items=line[field](line)
            local item=items and items:size()>0 and items:get(0)
            local icon=item and item:getNormalTexture()
            if icon then return icon end
        end
    end
end
function current:getIconTexture()
    if self.iconResolved then return self.iconTexture end
    self.iconTexture=(self.icon and api.knownScriptTexture and api.knownScriptTexture(self.icon))
        or firstIcon(self:getOutputs(),'getPossibleResultItems')
        or firstIcon(self:getInputs(),'getPossibleInputItems')
    self.iconResolved=true
    return self.iconTexture
end
function current:overrideIconTexture(value)
    self.iconTexture,self.iconResolved=value,true
end
function current:getAnimation() return self.animation end
function current:setAnimation(value) self.animation=value end
function current:isAnySurfaceCraft() return self:hasTag('AnySurfaceCraft') end
function current:isAutoRotate() return self:hasTag('AutoRotate') end
function current:requiresSpecificWorkstation()
    return #self.tags>0 and not self:isInHandCraftCraft() and not self:isAnySurfaceCraft()
        and not self:isBuildableRecipe() and not self:hasTag('Outdoors')
end
function current:getFavouriteModDataString(recipe)
    return BaseCraftingLogic.getFavouriteModDataString(recipe)
end
function current:isFavourite(character)
    local data=character and character.getModData and character:getModData()
    return data~=nil and data[self:getFavouriteModDataString(self)]==true
end
function current:hasPlayerLearned(character)
    return character~=nil and (not self.learn or character:isRecipeKnown(self))
end
function current:couldBenefitFromRecipeAtHand(character)
    if not self.learn or not character or not character:isRecipeActuallyKnown(self)
        or #self.required==0 then return false end
    for _,s in ipairs(self.required) do
        if s[2]-character:getPerkLevel(s[1])>1 then return false end
    end
    return true
end
function current:canBenefitFromRecipeAtHand(character)
    return character~=nil and (not character.tooDarkToRead or not character:tooDarkToRead())
        and self:couldBenefitFromRecipeAtHand(character)
end
function current:hasRecipeAtHand(chr,containers)
    if chr and chr.getContainers and chr.getPlayer then chr,containers=chr:getPlayer(),chr:getContainers() end
    if not chr or not chr.getInventory then return false end
    local inventory,meta=chr:getInventory(),self:getMetaRecipe()
    if meta and inventory:hasRecipe(meta,chr,true) then return true end
    if not containers then return inventory:hasRecipe(self:getName(),chr,true) end
    for i=0,containers:size()-1 do
        local inv=containers:get(i)
        if inv:hasRecipe(self:getName(),chr,false) or meta and inv:hasRecipe(meta,chr,false) then return true end
    end
    return false
end
function current:validateBenefitFromRecipeAtHand(chr,containers)
    if chr and chr.getContainers and chr.getPlayer then chr,containers=chr:getPlayer(),chr:getContainers() end
    return self:canBenefitFromRecipeAtHand(chr) and self:hasRecipeAtHand(chr,containers)
end
function current:getTime(p)
    if not p then return self.time end
    local gap=self:getHighestRelevantSkillLevel(p)-self:getHighestSkillRequirement()
    return self.time-math.max(0,gap)*math.floor(self.time/20)
end
function current:getCategory() return self.category end
function current:getTooltip() return self.tooltip end
function current:isCanWalk() return self.walk end
function current:isAllowBatchCraft() return self.batch end
function current:needToBeLearn() return self.learn end
function current:isShapeless() return api.catalogSlots.isShapeless() end
function current:isConsumeOnFinish() return api.catalogSlots.isConsumeOnFinish() end
function current:isRequiresPlayer() return api.catalogSlots.isRequiresPlayer() end
function current:getToolBoth() return api.catalogSlots.getToolBoth() end
function current:getTags() return list(self.tags) end
function current:getInputCount() return self.inputs end
function current:getAutoLearnAnySkillCount() return #self.any end
function current:getAutoLearnAllSkillCount() return #self.all end
function current:getAutoLearnAnySkill(index) return self.any[index+1] end
function current:getAutoLearnAllSkill(index) return self.all[index+1] end
local function skillNames(required)
    if #required==0 then return nil end
    local names={}
    for i,s in ipairs(required) do names[i]=s[1]..' '..s[2] end
    return list(names)
end
function current:getAutoLearnAnySkills() return skillNames(self.any) end
function current:getAutoLearnAllSkills() return skillNames(self.all) end
function current:getOutputCount() return self.outputs end
function current:getXPAwardCount() return #self.xp end
function current:getXPAward(i) return self.xp[i+1] end
-- Only detached actors may receive a preview award. Retain the bound perks
-- separately from the script-editable display rows.
local catalog,awarding={},setmetatable({},{__mode='k'})
function api.craftPreviewAwards(recipe,player,checkOnly)
    local definition=catalog[recipe]
    if not definition or definition.name~=recipe:getName() or not api.isPreviewActor(player) or awarding[player] then return false end
    for _,award in ipairs(definition.awards) do
        if not api.previewAwardXP or not api.previewAwardXP(player,award[1],award[2],true) then return false end
    end
    if not checkOnly then
        awarding[player]=true
        for _,award in ipairs(definition.awards) do
            assert(api.previewAwardXP(player,award[1],award[2],false),'invalid preview skill')
        end
        awarding[player]=nil
    end
    return true
end
function current:addXP(player,show) api.craftPreviewAwards(self,player,false) end
current.getRequiredSkill=old.getRequiredSkill
current.getRequiredSkillCount=old.getRequiredSkillCount
bindRanks(current,list,skillNames)
function current:characterHasRequiredSkills(p)
    if not p then return false end
    for _,s in ipairs(self.required) do if p:getPerkLevel(s[1])<s[2] then return false end end
    return true
end
local legacy,modern,standalone={},{},{}
for _,r in ipairs(recipes) do
    r.required,r.results,r.display={},{},r.name
    for _,s in ipairs(r.sources) do s.owner=r setmetatable(s,source) end
    legacy[r.name]=setmetatable(r,old)
end
for _,r in ipairs(crafts) do
    for _,s in ipairs(r.required) do setmetatable(s,skill) end
    for _,s in ipairs(r.any) do setmetatable(s,skill) end
    for _,s in ipairs(r.all) do setmetatable(s,skill) end
    for _,s in ipairs(r.xp) do setmetatable(s,award) end
    setmetatable(r,current)
    local profile={name=r:getName(),awards={}}
    for i,s in ipairs(r.xp) do profile.awards[i]={s:getPerk(),s:getAmount()} end
    catalog[r]=profile
    if not r.component then
        modern[r.name]=r
        standalone[#standalone+1]=r
    end
end
bindLines(current,list,crafts,api)
local function short(name)
    if type(name)=='string' then return string.gsub(name,'^Base%.','') end
end
function manager:getRecipe(name) return legacy[short(name)] end
function manager:getAllRecipes() return list(recipes) end
function current:isBuildableRecipe() return self:hasTag('EntityRecipe') end
local componentRecipe=bindEntities(manager,list,crafts,short,api)
function manager:getCraftRecipe(name)
    local n=short(name)
    if n then return modern['Base.'..n] or componentRecipe(self:getGameEntityScript(name)) end
end
function manager:getAllCraftRecipes() return list(standalone) end
"#;
