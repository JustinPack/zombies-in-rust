//! Reverse recipe lookups use the bound catalog. Changing an item's script
//! view cannot change the admitted ingredient set or a saved recipe receipt.
use super::{ChunkMode, Function, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table, lookup: Function) -> mlua::Result<()> {
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>((api.clone(), lookup))
}

const METHODS: &str = r#"
local api,lookup=...
local scripts,items=api.scriptMethods,api.itemMethods
local manager=getScriptManager()
local list=ArrayList.new
local function craft(key)
    if manager.getCraftRecipe then return manager:getCraftRecipe(key) end
end
local function trim(s) return s:match('^%s*(.-)%s*$') end
local function add(dest,recipe)
    if not recipe then return end
    if type(recipe)=='string' then recipe=craft(recipe) or recipe end
    if type(recipe)~='string' then
        if not recipe:canBeResearched() then return end
        recipe=recipe:getName()
    end
    if recipe~='' and not dest:contains(recipe) then dest:add(recipe) end
end
local function state(s)
    if s.recipeState then return s.recipeState end
    local uses,build,product=lookup(s:getFullName() or '')
    local v={recipes=list(),uses=list(),build=build,product=product,forage=false}
    s.recipeState=v
    for _,name in ipairs(uses or {}) do v.uses:add(name) end
    local fields=s[16] and s[16].recipeFields
    local function replace(key,value)
        if not key or not value then return end
        key,value=trim(key),trim(value)
        if key=='' or value=='' then return end
        if not v.replacements then v.replacements=HashMap.new() end
        v.replacements:put(key,manager:resolveItemType(s:getModule(),value))
    end
    for i=1,fields and #fields or 0,2 do
        local kind,text=fields[i],fields[i+1]
        if kind==1 then
            v.onUse=text
            replace(text:match('^([^-]+)%-([^-]+)'))
        elseif kind==2 then
            v.replaceTypes=text
            for entry in text:gmatch('[^;]+') do replace(entry:match('^%s*(%S+)%s+(%S+)%s*$')) end
        elseif kind==3 then
            for entry in text:gmatch('[^;]+') do add(v.recipes,trim(entry)) end
        end
    end
    return v
end
local function inherit(s,key)
    local v=state(s)
    local checked=key..'Checked'
    if v[checked] then return v[key] end
    v[checked]=true
    local function extra(name)
        local other=name and manager:getItem(name)
        if not other or other==s then return end
        local src=state(other)
        if key=='recipes' then s:addResearchableRecipes(src.recipes)
        elseif src[key] then v[key]=true end
    end
    if key=='recipes' or not v[key] then
        local extras=s:getClothingItemExtra()
        if extras then for i=0,extras:size()-1 do extra(extras:get(i)) end end
        extra(s:getItemAfterCleaning())
    end
    return v[key]
end
function scripts:getReplaceTypes() return state(self).replaceTypes end
function scripts:getReplaceTypesMap() return state(self).replacements end
function scripts:getReplaceType(key)
    local map=self:getReplaceTypesMap()
    if map then return map:get(key) end
end
function scripts:hasReplaceType(key) return self:getReplaceType(key)~=nil end
for _,name in ipairs({'getReplaceTypes','getReplaceTypesMap','getReplaceType','hasReplaceType',
                      'hasResearchableRecipes','isFavouriteRecipeInput'}) do
    items[name]=function(self,...)
        local script=self:getScriptItem()
        if script then return scripts[name](script,...) end
        if name=='hasReplaceType' or name=='isFavouriteRecipeInput' or name=='hasResearchableRecipes' then return false end
    end
end
function items:getReplaceOnUseOn()
    if self.changedReplacement then return self.replacement end
    local s=self:getScriptItem()
    if s then return state(s).onUse end
end
function items:setReplaceOnUseOn(v) self.changedReplacement,self.replacement=true,v end
function items:getReplaceOnUseOnString()
    local value=self:getReplaceOnUseOn()
    if not value then return nil end
    local key,ty=value:match('^([^-]+)%-([^-]+)')
    if not key or not trim(key):find('WaterSource',1,true) then return value end
    if ty:find('.',1,true) then return ty end
    return self:getModule()..'.'..ty
end
function scripts:getResearchableRecipes(player,blacklist)
    local source=inherit(self,'recipes')
    if not player or source:isEmpty() then return source end
    local found=list()
    for i=0,source:size()-1 do
        local name=source:get(i)
        local recipe=craft(name)
        if recipe and recipe:canResearch(player,blacklist~=false) then found:add(name) end
    end
    return found
end
function scripts:hasResearchableRecipes() return not state(self).recipes:isEmpty() end
function scripts:researchRecipes(player)
    if not player or not player.learnRecipe then return end
    local available=self:getResearchableRecipes(player,true)
    for i=0,available:size()-1 do player:learnRecipe(available:get(i)) end
end
function items:researchRecipes(player)
    local def=self:getScriptItem()
    if def then def:researchRecipes(player) end
end
function scripts:addResearchableRecipe(value) add(state(self).recipes,value) end
function scripts:addResearchableRecipes(source)
    if source then for i=0,source:size()-1 do self:addResearchableRecipe(source:get(i)) end end
end
function items:getResearchableRecipes(player)
    local s=self:getScriptItem()
    if s then return s:getResearchableRecipes(player,true) end
end
function scripts:isCraftRecipeProduct() return inherit(self,'product') end
function scripts:setIsCraftRecipeProduct(value) state(self).product=value~=false end
function scripts:canBeForaged() return inherit(self,'forage') end
function scripts:setCanBeForaged(value) state(self).forage=value==true end
function scripts:getForageFocusCategories()
    local v=state(self)
    if not v.focus then v.focus=HashSet.new() end
    return v.focus
end
function scripts:clearForageFocusCategories() self:getForageFocusCategories():clear() end
function scripts:addForageFocusCategory(category) self:getForageFocusCategories():add(category) end
local function visible(recipe,player,name)
    if not recipe then return false end
    local option=getSandboxOptions():getOptionByName('SeeNotLearntRecipe')
    return not recipe:needToBeLearn() or (option and option:getValue()) or player:isRecipeActuallyKnown(name)
end
-- Rebuilding one detached recipe must not clear the installed uses
-- or the contributions from other recipes sharing an item.
local contributions=setmetatable({},{__mode='k'})
function api.forgetRecipeUses(recipe)
    local old=contributions[recipe]
    if not old then return end
    for script,row in pairs(old) do
        local v=state(script)
        local entry=v.sources[row]
        if entry then
            if entry.members[recipe] then v.buildCount=v.buildCount-1 end
            entry.members[recipe]=nil
            if next(entry.members)==nil then
                if not entry.catalogued then v.uses:remove(row) end
                v.sources[row]=nil
            end
            v.build=v.nativeBuild or v.buildCount>0
        end
    end
    contributions[recipe]=nil
end
function api.recordRecipeUse(recipe,script)
    local name=recipe:getName()
    if not name then return end
    local sources=contributions[recipe]
    if not sources then sources={} contributions[recipe]=sources end
    if sources[script] then return end
    local v=state(script)
    if not v.sources then v.sources,v.nativeBuild,v.buildCount={},v.build,0 end
    local entry=v.sources[name]
    if not entry then
        entry={members={},catalogued=v.uses:contains(name)}
        v.sources[name]=entry
        if not entry.catalogued then v.uses:add(name) end
    end
    local build=recipe:isBuildableRecipe()
    entry.members[recipe],sources[script]=build,name
    if build then v.buildCount=v.buildCount+1 v.build=true end
end
function scripts:getUsedInRecipes(player,dest)
    local uses=state(self).uses
    if dest then dest:clear() end
    if not player then return uses end
    dest=dest or list()
    for i=0,uses:size()-1 do
        local name=uses:get(i)
        if visible(craft(name),player,name) then dest:add(name) end
    end
    return dest
end
function scripts:isUsedInRecipes(player) return not self:getUsedInRecipes(player):isEmpty() end
function scripts:isUsedInBuildRecipes(player)
    local v=state(self)
    if not v.build or not player then return v.build end
    for i=0,v.uses:size()-1 do
        local name=v.uses:get(i)
        if visible(manager:getBuildableRecipe(name),player,name) then return true end
    end
    return false
end
function scripts:getUsedInFavouriteRecipes(player)
    local all,found=self:getUsedInRecipes(player),list()
    for i=0,all:size()-1 do
        local key=all:get(i)
        if player:isFavouriteRecipe(key) then found:add(key) end
    end
    return found
end
function scripts:isFavouriteRecipeInput(player) return not self:getUsedInFavouriteRecipes(player):isEmpty() end
BaseCraftingLogic=BaseCraftingLogic or {}
local favourites={}
function BaseCraftingLogic.getFavouriteModDataString(value)
    if value==nil then return end
    local name=type(value)=='string' and value or value:getName()
    if not name then return end
    local key=favourites[name]
    if not key then key='recipeFavourite:'..name favourites[name]=key end
    return key
end
IsoPlayer=IsoPlayer or {}
function IsoPlayer.getUnwantedModDataString(key) if key then return 'itemUnwanted:'..key end end
function scripts:isUnwanted(player) return player:isUnwanted(self:getScriptObjectFullType()) end
function scripts:setUnwanted(player,value) player:setUnwanted(self:getScriptObjectFullType(),value~=false) end
function scripts:setWanted(player) self:setUnwanted(player,false) end
local function key(self)
    local record=self.getMediaData and self:getMediaData()
    if record then return record:getId() end
    local m=self:getModData()
    if m then
        for _,k in ipairs({'literatureTitle','printMedia','collectibleKey'}) do
            if m[k]~=nil then return tostring(m[k]) end
        end
    end
    local s=self:getScriptItem()
    if s then return s:getScriptObjectFullType() end
end
function items:isUnwanted(player) return player:isUnwanted(key(self)) end
function items:setUnwanted(player,value) player:setUnwanted(key(self),value==true) end
function items.getNoRecipesModDataString() return 'itemNoRecipes' end
function items:isNoRecipes(player)
    local m=self:getModData()
    return player~=nil and player.getFullName~=nil and m~=nil and m.itemNoRecipes~=nil
        and m.itemNoRecipes==player:getFullName()
end
function items:setNoRecipes(player,value)
    local m=self:getModData()
    if m and (not value or player and player.getFullName) then
        m.itemNoRecipes=value and player:getFullName() or false
        self:syncItemFields()
    end
end
"#;
