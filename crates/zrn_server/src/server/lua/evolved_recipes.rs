//! Evolved recipe discovery uses the VM's script buckets and the signed
//! item ingredient index. No query creates, consumes or grants inventory.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table, index: mlua::Function) -> mlua::Result<()> {
    let float = lua.create_function(|_, value: f32| Ok(value))?;
    lua.load(EVOLVED).set_mode(ChunkMode::Text).call::<()>((api, index, float))
}

const EVOLVED: &str = r#"
local api,index,float=...
local scripts,kind=getScriptManager(),ScriptType.EvolvedRecipe
local row,recipe={},{}
local rowMT={__index=row,__metatable=false}
local recipeMT={__index=recipe,__metatable=false}
ItemRecipe,EvolvedRecipe={},{}
function ItemRecipe.new(name,module,amount)
    return setmetatable({name=name,module=module,use=amount,cooked=false},rowMT)
end
function row:getUse() return self.use end
function row:getName() return self.name end
function row:getModule() return self.module end
function row:setModule(name) self.module=name end
function row:getFullType() return self.module..'.'..self.name end
function EvolvedRecipe.new(name)
    return api.baseScriptObject(kind,setmetatable({
        name=name,maxItems=0,minimumWater=0,itemsList=HashMap.new(),
        cookable=false,addIngredientIfCooked=false,canAddSpicesEmpty=false,
        hidden=false,allowFrozenItem=false
    },recipeMT))
end
local function trim(v) return (v:gsub('^%s+',''):gsub('%s+$','')) end
local function translate(self,name)
    self.originalname=name
    self.displayName=getRecipeName and getRecipeName(name) or name
end
local function field(self,key,value)
    if key=='Name' then translate(self,value)
    elseif key=='BaseItem' then self.baseItem=value
    elseif key=='ResultItem' then self.resultItem=value
    elseif key=='Cookable' then self.cookable=true
    elseif key=='MaxItems' then
        local n=value:match('^[+-]?%d+$') and tonumber(value)
        assert(n and n>=-2147483648 and n<=2147483647,'invalid ingredient limit')
        self.maxItems=n
    elseif key=='MinimumWater' then self.minimumWater=float(assert(tonumber(value),'invalid water fraction'))
    elseif key=='Template' then self.template=value
    elseif key=='AddIngredientSound' then self.addIngredientSound=value~='' and value or nil
    elseif key=='AddIngredientIfCooked' then self.addIngredientIfCooked=value:lower()=='true'
    elseif key=='CanAddSpicesEmpty' then self.canAddSpicesEmpty=value:lower()=='true'
    elseif key=='IsHidden' then self.hidden=value:lower()=='true'
    elseif key=='AllowFrozenItem' then self.allowFrozenItem=value:lower()=='true' end
end
function recipe:Load(name,body)
    name=api.prepareDefinition(self,name)
    self.name=name
    translate(self,name)
    if type(body)=='string' then
        body=api.scriptParser.parse(body,self:getScriptObjectFullType()).children:get(0)
    end
    if body.values then
        self:LoadCommonBlock(body)
        for i=0,body.values:size()-1 do
            local v=body.values:get(i)
            if v:getKey() and v:getValue() then field(self,trim(v:getKey()),trim(v:getValue())) end
        end
    else
        for _,line in ipairs(body) do
            local key,value=line:match('^([^=]+)=(.*)$')
            if key then field(self,trim(key),trim(value)) end
        end
    end
    self.template=self.template or name
    local parts=index(self:getModule():getName(),name,self.template)
    for i=1,#parts,3 do
        local entry=ItemRecipe.new(parts[i],'Base',parts[i+1])
        entry.cooked=parts[i+2]
        self.itemsList:put(entry.name,entry)
    end
    api.registerScript(self)
end
function recipe:getName() return self.displayName end
function recipe:getOriginalname() return self.originalname end
function recipe:getUntranslatedName() return self.name end
function recipe:getBaseItem() return self.baseItem end
function recipe:getMinimumWater() return self.minimumWater end
function recipe:getItemsList() return self.itemsList end
function recipe:getMaxItems() return self.maxItems end
function recipe:getItemRecipe(v) return self.itemsList:get(v:getType()) end
function recipe:getPossibleItems()
    local out=ArrayList.new()
    local it=self.itemsList:values():iterator()
    while it:hasNext() do out:add(it:next()) end
    return out
end
function recipe:getResultItem()
    return self.resultItem:match('^[^.]*%.([^.]+)') or self.resultItem
end
function recipe:getFullResultItem() return self.resultItem end
function recipe:isResultItem(v) return v~=nil and self:getResultItem()==v:getType() end
function recipe:isCookable() return self.cookable end
function recipe:isAllowFrozenItem() return self.allowFrozenItem end
function recipe:setAllowFrozenItem(value) self.allowFrozenItem=value==true end
function recipe:isHidden() return self.hidden end
function recipe:setIsHidden(value) self.hidden=value==true end
function recipe:getAddIngredientSound() return self.addIngredientSound end
function recipe:hasMinimumWater(v)
    local vessel=v:getFluidContainer()
    return vessel~=nil and vessel:isAllCategory(FluidCategory.Water) and vessel:getFilledRatio()>=self.minimumWater
end
function recipe:needToBeCooked(v)
    local entry=self:getItemRecipe(v)
    return not entry or not entry.cooked or v:isCooked()==true or v:isBurnt()==true
end
function recipe:isSpiceAdded(base,v)
    if not self:isResultItem(base) or not base:IsFood() or not v:isSpice() then return false end
    local spices=base:getSpices()
    return spices~=nil and spices:contains(v:getFullType())
end
local function eligible(self,base,entry,v,cooking,player)
    if v:isNoRecipes(player) then return false end
    local seasoned=v:isSpice()
    if v:IsFood() and entry.use~=-1 then
        if v:isBurnt() or v:isRotten() and cooking<7 then return false end
        if v:isFrozen() and not self.allowFrozenItem then return false end
        if not seasoned then
            return not base:haveExtraItems() or base:getExtraItems():size()<self.maxItems
        end
    end
    if not seasoned then return true end
    if self:isResultItem(base) then return not self:isSpiceAdded(base,v) end
    return self.canAddSpicesEmpty
end
function recipe:getItemsCanBeUse(player,base,containers)
    local result=ArrayList.new()
    if not base:haveExtraItems() then
        if self.minimumWater>0 and not self:hasMinimumWater(base) then return result end
        local vessel=base:getFluidContainer()
        if self.minimumWater==0 and vessel and not vessel:isEmpty() then return result end
    end
    containers=containers or ArrayList.new()
    api.sequences.addUniqueReference(containers,player:getInventory())
    local level=player:getPerkLevel(Perks.Cooking)
    local keys=self.itemsList:keySet():iterator()
    while keys:hasNext() do
        local key=keys:next()
        local entry=self.itemsList:get(key)
        for i=0,containers:size()-1 do
            local items=containers:get(i):getItemsFromType(key)
            for j=0,items:size()-1 do
                local v=items:get(j)
                if eligible(self,base,entry,v,level,player) then result:add(v) end
            end
        end
    end
    return result
end
function recipe:isItemUsableInRecipe(player,base,id)
    return api.sequences.any(self:getItemsCanBeUse(player,base,nil),function(v) return v:getID()==id end)
end
api.registerScriptType(kind,EvolvedRecipe.new)
local unique,uniqueType={},ScriptType.UniqueRecipe
local uniqueMT={__index=unique,__metatable=false}
UniqueRecipe={}
function UniqueRecipe.new(name)
    return api.baseScriptObject(uniqueType,setmetatable({
        name=name,items=ArrayList.new(),hunger=0,hapiness=0,boredom=0
    },uniqueMT))
end
function unique:getItems() return self.items end
function unique:getName() return self.name end
function unique:setName(name) self.name=name end
function unique:getBaseRecipe() return self.base end
function unique:setBaseRecipe(name) self.base=name end
local function bonus(label)
    local key=label:lower()
    unique['get'..label..'Bonus']=function(self) return self[key] end
    unique['set'..label..'Bonus']=function(self,n)
        assert(type(n)=='number' and n%1==0 and n>=-2147483648 and n<=2147483647,'invalid recipe bonus')
        self[key]=n
    end
end
bonus('Hunger')
bonus('Hapiness')
bonus('Boredom')
function unique:Load(name,body)
    name=api.prepareDefinition(self,name)
    if not self.name then self.name=name end
    if type(body)=='string' then body=api.scriptParser.parse(body,self:getScriptObjectFullType()).children:get(0) end
    local function load(text)
        local key,value=text:match('^%s*([^:]-)%s*:%s*([^:]+)')
        if key then
            value=trim(value)
            if key=='Item' then self.items:add(value)
            elseif key=='BaseRecipeItem' then self:setBaseRecipe(value)
            elseif key=='Hunger' or key=='Hapiness' or key=='Boredom' then
                self['set'..key..'Bonus'](self,value:match('^[+-]?%d+$') and tonumber(value))
            end
        end
    end
    if body.values then
        self:LoadCommonBlock(body)
        for i=0,body.values:size()-1 do load(body.values:get(i).string) end
    else for _,line in ipairs(body) do load(line) end end
    api.registerScript(self)
end
api.registerScriptType(uniqueType,UniqueRecipe.new)
local combinations=ArrayList.new()
function scripts:getUniqueRecipe(name) return api.findScript(uniqueType,name) end
function scripts:getAllUniqueRecipes()
    api.sequences.copy(combinations,api.listScripts(uniqueType))
    return combinations
end
local function ingredientsMatch(have,need)
    if have:size()~=need:size() then return false end
    local counts={}
    for i=0,have:size()-1 do
        local key=have:get(i)
        counts[key]=(counts[key] or 0)+1
    end
    for i=0,need:size()-1 do
        local key=need:get(i)
        if not counts[key] or counts[key]==0 then return false end
        counts[key]=counts[key]-1
    end
    return true
end
local function checkUnique(food)
    if not food:IsFood() or not food:haveExtraItems() then return end
    local options=scripts:getAllUniqueRecipes()
    for i=0,options:size()-1 do
        local v=options:get(i)
        if v:getBaseRecipe()==food:getType() and ingredientsMatch(food:getExtraItems(),v:getItems()) then
            food:setName(v:getName())
            food:setBaseHunger(food:getBaseHunger()-float(v:getHungerBonus()/100))
            food:setHungChange(food:getBaseHunger())
            food:setBoredomChange(food:getBoredomChangeUnmodified()-v:getBoredomBonus())
            food:setUnhappyChange(food:getUnhappyChangeUnmodified()-v:getHapinessBonus())
            food:setCustomName(true)
        end
    end
end
-- Only a detached actor's own ingredients participate in this preview.
-- A server inventory change requires a separate durable craft transaction.
local nutrients={'Calories','Proteins','Carbohydrates','Lipids'}
local function owns(actor,inv,item)
    return api.editablePreview(item) and item:getContainer()==inv and inv:getParent()==actor
        and inv:getItemWithID(item:getID())==item and not api.inResource(item)
        and not item:getWorldItem() and not item:IsInventoryContainer()
end
local function transform(self,old)
    local food=InventoryItemFactory.CreateItem(self.resultItem)
    if not food or not api.editablePreview(food) or not food:IsFood() or food:getContainer()
        or food:getWorldItem() or api.inResource(food) then return nil end
    for _,channel in ipairs({'Red','Green','Blue'}) do
        local get,set='getColor'..channel,'setColor'..channel
        if old[get] and food[set] then food[set](food,old[get](old)) end
    end
    if old:getModelIndex()~=-1 then food:setModelIndex(old:getModelIndex()) end
    local previous=old:IsFood()
    food.food.cookable=self.cookable
    food:setHungChange(previous and old:getHungChange() or 0)
    food:setBaseHunger(previous and old:getBaseHunger() or 0)
    for _,name in ipairs(nutrients) do
        food['set'..name](food,previous and old['get'..name](old) or 0)
    end
    if previous then
        if old:getOffAgeMax()~=1000000000 and food:getOffAgeMax()~=1000000000 and old:getOffAgeMax()>0 then
            food:setAge(float(food:getOffAgeMax()*float(old:getAge()/old:getOffAgeMax())))
        end
        food:setTainted(old:isTainted())
        food:setThirstChange(old:getThirstChange())
    end
    food:setUnhappyChange(0)
    food:setBoredomChange(0)
    if old:getCondition() then food:setCondition(old:getCondition(),false) end
    food:setFavorite(old:isFavorite())
    return food
end
local function partition(base,item,level,credit,spent)
    local boost=float(1+float(level/15))
    for _,name in ipairs(nutrients) do
        local get,set='get'..name,'set'..name
        local amount=item[get](item)
        base[set](base,base[get](base)+float(float(amount*boost)*credit))
        item[set](item,amount-float(amount*spent))
    end
    return boost
end
local function rounding(amount)
    local whole=math.floor(amount*100)
    local rest=amount*100-whole
    if rest>0.5 or rest==0.5 and whole%2==1 then whole=whole+1 end
    return float(whole/100)
end
local function portion(item,level,amount)
    if item:isRotten() and level>=7 and level<=10 then
        local h=item:getBaseHunger()
        local kept=float(float(level<=8 and 0.05 or 0.1)*h)
        return rounding(math.abs(float(h-float(h-kept))))
    end
    return amount
end
local function fraction(used,hunger)
    if hunger==0 then return used==0 and 0 or 1 end
    return math.min(1,math.abs(float(used/hunger)))
end
local function addSpice(base,item,level,amount)
    local spices=base:getSpices()
    if spices then spices:add(item:getFullType())
    else
        spices=ArrayList.new()
        spices:add(item:getFullType())
        base:setSpices(spices)
    end
    if not item:IsFood() then item:UseAndSync(); return end
    local used=portion(item,level,amount)
    local hunger=item:getHungChange()
    base:setUnhappyChange(base:getUnhappyChangeUnmodified()-float(used*200))
    base:setBoredomChange(base:getBoredomChangeUnmodified()-float(used*200))
    partition(base,item,level,fraction(used,hunger),fraction(amount,hunger))
    item:setHungChange(hunger+amount)
    if item:getHungerChange()>-0.01 then item:UseAndSync() end
end
local function addFood(base,item,level,amount)
    local used=portion(item,level,amount)
    local consume=item:isRotten()
    local available=math.abs(item:getHungerChange())
    if available<used then
        used=float(math.floor(available*100)/100)
        consume=true
    end
    base:setHungChange(base:getHungChange()-used)
    base:setBaseHunger(base:getBaseHunger()-used)
    if item:isbDangerousUncooked() and not item:isCooked() and not item:isBurnt() then
        base:setbDangerousUncooked(true)
    end
    local extras=base:getExtraItems()
    local repeatCount=0
    if extras then
        repeatCount=api.sequences.count(extras,item:getFullType())
        if extras:size()-2>level then repeatCount=repeatCount+extras:size()-2-level*3 end
    end
    base:setUnhappyChange(base:getUnhappyChangeUnmodified()-5+repeatCount*5)
    if base:getUnhappyChange()>25 then base:setUnhappyChange(25) end
    local spent=float(used-float(float(3*level/100)*used))
    local share=fraction(spent,item:getHungChange())
    local boost=partition(base,item,level,share,share)
    local thirst=float(float(item:getThirstChangeUnmodified()*boost)*share)
    if not item:hasTag(ItemTag.DRIED_FOOD) then base:setThirstChange(base:getThirstChangeUnmodified()+thirst) end
    if item:isCooked() then spent=float(spent/1.3) end
    item:setHungChange(item:getHungChange()+spent)
    item:setBaseHunger(item:getBaseHunger()+spent)
    item:setThirstChange(item:getThirstChange()-thirst)
    local unhappy=item:getUnhappyChange()
    item:setUnhappyChange(unhappy-float(unhappy*share))
    if base:hasTag(ItemTag.ALCOHOLIC_BEVERAGE) and item.isAlcoholic and item:isAlcoholic() and base.setAlcoholic then base:setAlcoholic(true) end
    if item:getFatigueChange()<0 then
        local delta=float(item:getFatigueChange()*share)
        base:setFatigueChange(delta)
        item:setFatigueChange(item:getFatigueChange()-delta)
    end
    if consume or item:getHungerChange()>=-0.02 then item:UseAndSync() end
end
function recipe:addItem(base,item,actor)
    if not api.isPreviewActor(actor) or base==item or not self.resultItem then return nil end
    local inv=actor:getInventory()
    if not api.isScratchContainer(inv) or not owns(actor,inv,base) or not owns(actor,inv,item) then return nil end
    if base:getFullType()~=self.baseItem and base:getFullType()~=self.resultItem then return nil end
    local entry=self:getItemRecipe(item)
    if not entry or not entry.use or entry.use<0 or not self:isItemUsableInRecipe(actor,base,item:getID()) then return nil end
    if item:IsFood() and ((item:getPoisonPower() or 0)>0 or item:hasTag(ItemTag.HERBAL_TEA) and base:hasTag(ItemTag.HERBAL_TEA)) then return nil end
    local level=actor:getPerkLevel(Perks.Cooking)
    if base:isCooked() and not self.addIngredientIfCooked or base:IsFood() and
        (base:isFrozen() and not self.allowFrozenItem or base:isRotten() and level<7) then return nil end
    if not self:isResultItem(base) then
        local food=transform(self,base)
        -- Factory callbacks may have moved either ingredient.
        if not food or food:hasTag(ItemTag.HERBAL_TEA) and item:hasTag(ItemTag.HERBAL_TEA)
            or not owns(actor,inv,base) or not owns(actor,inv,item) or inv:getItemWithID(food:getID()) then return nil end
        if inv:AddItem(food)~=food then return nil end
        if not owns(actor,inv,item) or not owns(actor,inv,base) or not owns(actor,inv,food)
            or not api.removePreviewItem(base,food) then
            if owns(actor,inv,food) then api.removePreviewItem(food,nil,true) end
            return nil
        end
        base=food
    end
    if not base:IsFood() or not owns(actor,inv,item) or not owns(actor,inv,base) then return nil end
    local amount=float(entry.use/100)
    if item:isSpice() then
        if not self:isSpiceAdded(base,item) then addSpice(base,item,level,amount) end
        return base
    end
    if item:IsFood() then addFood(base,item,level,amount) else item:UseAndSync() end
    base:addExtraItem(item:getFullType())
    checkUnique(base)
    local xp=api.previewActorXP(actor)
    if xp then xp:AddXP(Perks.Cooking,3) end
    return base
end
local all=ArrayList.new()
function scripts:getEvolvedRecipe(name) return api.findScript(kind,name) end
function scripts:getAllEvolvedRecipesList() return api.listScripts(kind) end
function scripts:getAllEvolvedRecipes()
    api.sequences.copy(all,self:getAllEvolvedRecipesList())
    return all
end
function RecipeManager.getAllEvolvedRecipes()
    return ArrayList.new(scripts:getAllEvolvedRecipes())
end
function RecipeManager.getEvolvedRecipe(base,player,containers,requireIngredient)
    local result=ArrayList.new()
    if base:IsFood() and base:isRotten() and player:getPerkLevel(Perks.Cooking)<7 then return result end
    if base:getType()=='WaterPot' and base:getCurrentUsesFloat()<0.75 then return result end
    local full=base:getFullType()
    local recipes=scripts:getAllEvolvedRecipes()
    for i=0,recipes:size()-1 do
        local candidate=recipes:get(i)
        if (not base:isCooked() or candidate.addIngredientIfCooked) and
            (full==candidate.baseItem or full==candidate.resultItem) then
            if not requireIngredient or not candidate:getItemsCanBeUse(player,base,containers):isEmpty()
                and (not base:IsFood() or not base:isFrozen() or candidate.allowFrozenItem) then
                result:add(candidate)
            end
        end
    end
    return result
end
"#;
