//! Index only recipes from the enrolled item source. Keep mutable result
//! buffers separate from the ordered, read-only catalog and cached groups.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    for text in [TAG_INDEX, QUERIES] {
        lua.load(text).set_mode(ChunkMode::Text).call::<()>(api)?;
    }
    Ok(())
}

const TAG_INDEX: &str = r#"
local api=...
local view=api.readOnlyList
local source=getScriptManager()
local defaultTag='untagged'
local provider={}
function provider:getTaggedObjectList()
    return source.getAllCraftRecipes and source:getAllCraftRecipes() or view({})
end
CraftRecipeManager.CraftRecipeListProvider={new=function()
    return setmetatable({},{__index=provider,__metatable=false})
end}
TaggedObjectManager={}
local function newIndex(backingList,owner)
local manager=owner or {}
local options={verbose=false,warn=true}
function manager:setVerbose(v) options.verbose=v==true end
function manager:isVerbose() return options.verbose end
function manager:setWarnNonPreprocessedNewTag(v) options.warn=v==true end
function manager:isWarnNonPreprocessedNewTag() return options.warn end
local function log(text,lines)
    if lines then lines:add(text) elseif DebugLog then DebugLog.log(text) end
end
local names,byName,entries,groups,keys,aliases={},{},{},{},{},{}
local tagView,empty=view(names),view({})
local all
local function tag(s) return s:match('^%s*(.-)%s*$'):lower() end
local function blank(s) return not s or s:match('^%s*$')~=nil end
local function register(name)
    if byName[name] then return byName[name] end
    if options.verbose then log('register new tag: '..name) end
    local n=#names+1
    names[n],byName[name],entries[n]=name,n,{}
    return n
end
local function registerObject(r)
    if owner and not r.tagBits then r.tagBits=BitSet.new() end
    local bits=r:getTagBits()
    bits:clear()
    local tags=r:getTags()
    local function add(k)
        local index=register(k)
        bits:set(index)
        local rows=entries[index]
        rows[#rows+1]=r
    end
    if tags:isEmpty() then add(defaultTag) end
    for i=0,tags:size()-1 do add(tag(tags:get(i))) end
end
local function getTaggedObjectList()
    return backingList:getTaggedObjectList()
end
function manager:setDirty()
    for _,g in pairs(groups) do g.dirty=true end
end
function manager.Reset()
    if all and owner then
        for i=0,all:size()-1 do all:get(i).tagBits=nil end
    end
    for _,g in pairs(groups) do
        for i=#g.rows,1,-1 do g.rows[i]=nil end
    end
    for i=#names,1,-1 do names[i]=nil end
    byName,entries,groups,keys,aliases={},{},{},{},{}
    all=nil
end
function manager.Init()
    manager:registerObjectsFromBackingList(true)
end
local function backing()
    if not all then manager.Init() end
    return all
end
function manager.getAllRecipeTags() backing(); return tagView end
function manager.getTagGroups()
    backing()
    local list=ArrayList.new()
    for _,k in ipairs(keys) do list:add(k) end
    return list
end
function manager.getRecipesForTag(k)
    backing()
    local i=type(k)=='number' and k or k and byName[tag(tostring(k))]
    return entries[i] and view(entries[i]) or empty
end
local function terms(s)
    local result={}
    if s then
        for part in (s..';'):gmatch('([^;]*);') do result[#result+1]=part end
        if s~='' then while result[#result]=='' do result[#result]=nil end end
        for i,v in ipairs(result) do result[i]=tag(v) end
        table.sort(result)
    end
    return result
end
local function split(s)
    local p=s:find('-',1,true)
    if not p then return terms(s),{},false end
    if p==1 then return {},terms(s:sub(2)),true end
    return terms(s:sub(1,p-1)),terms(s:sub(p+1):match('^[^-]*')),true
end
function manager.sanitizeTagQuery(s)
    if blank(s) then return s end
    local yes,no,minus=split(s)
    return table.concat(yes,';')..(minus and '-'..table.concat(no,';') or '')
end
local function mask(tokens,includeUnknown)
    local bits=BitSet.new()
    for _,name in ipairs(tokens) do
        local i=byName[name]
        if not i and includeUnknown then
            if options.warn then log('new query tag: '..name) end
            i=register(name)
            manager:setDirty()
        end
        if i then bits:set(i) end
    end
    return bits
end
local function masks(query,learn)
    backing()
    local yes,no=split(query)
    return mask(yes,learn),mask(no,learn)
end
local function populate(sourceList,include,exclude,emit)
    local positive,negative=include:notEmpty(),exclude:notEmpty()
    if not positive and not negative then return end
    local list=sourceList or backing()
    for i=0,list:size()-1 do
        local recipe=list:get(i)
        local bits=recipe:getTagBits()
        if (not positive or include:intersects(bits)) and (not negative or not exclude:intersects(bits)) then
            emit(recipe)
        end
    end
end
local function newGroup(yes,no)
    local rows={}
    local group={yes=yes,no=no,rows=rows,dirty=true,client=view(rows)}
    function group:getUpdatedClientView()
        if self.dirty then
            for i=#rows,1,-1 do rows[i]=nil end
            populate(nil,self.yes,self.no,function(v) rows[#rows+1]=v end)
            self.dirty=false
        end
        return self.client
    end
    return group
end
function manager.queryRecipes(s,...)
    if type(s)=='table' or select('#',...)>0 then
        local combined={}
        local tags=type(s)=='table' and not s.ordinal and select('#',...)==0 and s or {s,...}
        if tags.get and tags.size then
            for i=0,tags:size()-1 do combined[i+1]=tostring(tags:get(i)) end
        else
            for i,v in ipairs(tags) do combined[i]=tostring(v) end
        end
        s=table.concat(combined,';')
    end
    if s=='*' then return backing() end
    if blank(s) then return empty end
    local key=aliases[s] or manager.sanitizeTagQuery(s)
    if not groups[key] then
        local yes,no=masks(key,true)
        if yes:isEmpty() and no:isEmpty() then return empty end
        groups[key]=newGroup(yes,no)
        keys[#keys+1]=key
    end
    aliases[s]=key
    return groups[key]:getUpdatedClientView()
end
function manager.FormatAndRegisterRecipeTagsQuery(s)
    assert(not blank(s),'empty tag query')
    local key=manager.sanitizeTagQuery(s)
    manager.queryRecipes(key)
    return key
end
local function fill(query,dest,sourceList,clear,learn)
    if clear then dest:clear() end
    if blank(query) then return dest end
    local yes,no=masks(manager.sanitizeTagQuery(query),learn)
    populate(sourceList,yes,no,function(v) dest:add(v) end)
    return dest
end
function manager.populateRecipeList(query,dest,sourceList,clear)
    if type(sourceList)=='boolean' then clear,sourceList=sourceList,nil end
    return fill(query,dest,sourceList,clear,true)
end
function manager.filterRecipeList(s,dest,...)
    if not dest then return nil end
    dest:clear()
    local rows=...
    if select('#',...)==0 then rows=backing() end
    if not rows then return dest end
    if blank(s) then dest:addAll(rows); return dest end
    local prefix=s:sub(1,1)
    s=s:lower()
    if prefix=='$' then
        backing()
        local found={}
        for _,k in ipairs(names) do
            if api.textContains(k,s:sub(2)) then found[#found+1]=k end
        end
        return fill(table.concat(found,';'),dest,rows,false,false)
    end
    if prefix=='@' then s=s:sub(2) end
    for i=0,rows:size()-1 do
        local recipe=rows:get(i)
        local name
        if prefix=='@' then name=recipe:getModName() else name=recipe:getTranslationName() end
        if name and api.textContains(name,s) then dest:add(recipe) end
    end
    return dest
end
function manager:clear() manager.Reset() end
function manager:getRegisteredTags() return tagView end
function manager:getRegisteredTagGroups(out)
    for _,name in ipairs(keys) do out:add(name) end
end
function manager:registerObject(value,dirty)
    registerObject(value)
    if dirty then self:setDirty() end
end
function manager:registerObjectsFromBackingList(clear)
    if clear then manager.Reset() end
    register(defaultTag)
    all=getTaggedObjectList()
    for i=0,all:size()-1 do registerObject(all:get(i)) end
end
function manager:getListForTag(key) return manager.getRecipesForTag(key) end
function manager:queryTaggedObjects(query) return manager.queryRecipes(query) end
function manager:formatQueryString(s) return manager.sanitizeTagQuery(s) end
function manager:formatAndRegisterQueryString(s) return manager.FormatAndRegisterRecipeTagsQuery(s) end
function manager:populateList(s,dest,list,clear) return fill(s,dest,list,clear,true) end
function manager:filterList(s,dest,list,clear) return fill(s,dest,list,clear,false) end
local function bitsText(bits)
    local items={}
    for i,name in ipairs(names) do
        if bits:get(i) then items[#items+1]=name..'('..i..')' end
    end
    return '{ '..table.concat(items,', ')..' }'
end
function manager:debugPrint(lines)
    backing()
    local function emit(s) log(s,lines) end
    local function section(name,fn)
        emit('['..name..']')
        emit('{')
        fn()
        emit('}')
    end
    local function objects(rows)
        emit('  {')
        for _,r in ipairs(rows) do
            emit('    '..tostring(r.getScriptObjectFullType and r:getScriptObjectFullType() or r))
        end
        emit('  }')
    end
    section('TaggedObjectManager',function()
        section('registeredTags',function()
            for i,k in ipairs(names) do emit('  '..(i-1)..' = '..k) end
        end)
        section('tagStringToIndexMap',function()
            for i,k in ipairs(names) do emit('  '..k..' = '..i) end
        end)
        section('tagIndexToStringMap',function()
            for i,k in ipairs(names) do emit('  '..i..' = '..k) end
        end)
        section('tagToObjectListMap',function()
            for i,k in ipairs(names) do emit('  '..k) objects(entries[i]) end
        end)
        section('tagStringAliasMap',function()
            for raw,key in pairs(aliases) do emit('  '..raw..' = '..key) end
        end)
        section('tagGroupMap',function()
            for _,key in ipairs(keys) do
                local g=groups[key]
                section(key,function()
                    emit('  whitelist = '..bitsText(g.yes))
                    emit('  blacklist = '..bitsText(g.no))
                    emit('  [objects]')
                    objects(g.rows)
                end)
            end
        end)
    end)
end
function manager.debugPrintTagManager() manager:debugPrint() end
function manager.debugPrintTagManagerLines()
    local lines=ArrayList.new()
    manager:debugPrint(lines)
    return lines
end
register(defaultTag)
return manager
end
function TaggedObjectManager.new(provider)
    assert(provider and provider.getTaggedObjectList,'missing tag provider')
    return newIndex(provider)
end
newIndex(CraftRecipeManager.CraftRecipeListProvider.new(),CraftRecipeManager)
api.invalidateCraftTags=CraftRecipeManager.Reset
"#;

const QUERIES: &str = r#"
local m=CraftRecipeManager
function m.hasPlayerLearnedRecipe(recipe,character)
    return recipe:hasPlayerLearned(character)
end
function m.hasPlayerRequiredSkill(skill,character)
    return skill~=nil and character~=nil and character:getPerkLevel(skill:getPerk())>=skill:getLevel()
end
function m.getAllItemsFromContainers(containers,result)
    result:clear()
    for i=0,containers:size()-1 do result:addAll(containers:get(i):getItems()) end
    return result
end
local function matching(recipe,v,chr,all)
    local rows=recipe:getInputs()
    for i=0,rows:size()-1 do
        local line=rows:get(i)
        if m.isItemValidForInputScript(line,v,chr) then
            if not all then return line end
            all:add(line)
        end
    end
    return all
end
function m.getValidInputScriptForItem(recipe,v,chr) return matching(recipe,v,chr) end
function m.getAllValidInputScriptsForItem(recipe,v,chr) return matching(recipe,v,chr,ArrayList.new()) end
function m.isItemValidForRecipe(recipe,v,chr) return matching(recipe,v,chr)~=nil end
function m.isItemToolForRecipe(recipe,v,chr)
    local line=matching(recipe,v,chr)
    return line~=nil and line:isTool()
end
function m.getAllValidItemsForRecipe(recipe,items,result,chr)
    for i=0,items:size()-1 do
        local v=items:get(i)
        if m.isItemValidForRecipe(recipe,v,chr) then result:add(v) end
    end
    return result
end
local recipeList=ArrayList.new()
function m.getUniqueRecipeItems(item,chr,containers)
    recipeList:clear()
    if not item or not chr then return recipeList end
    local recipes=m.queryRecipes(CraftRecipeTag.IN_HAND_CRAFT,CraftRecipeTag.ANY_SURFACE_CRAFT)
    local logic=HandcraftLogic.new(chr,nil,nil)
    logic:setIsoObject(logic:findCraftSurface(chr,2))
    logic:setContainers(containers)
    for i=0,recipes:size()-1 do
        local recipe=recipes:get(i)
        if m.isValidRecipeForCharacter(recipe,chr,nil,containers)
            and m.getValidInputScriptForItem(recipe,item,chr) and recipe:OnTestItem(item,chr) then
            logic:setRecipeFromContextClick(recipe,item)
            if logic:canPerformCurrentRecipe() then recipeList:add(recipe) end
        end
    end
    return recipeList
end
function m.consumesEntireItem(input,v)
    return input:isDestroy() or input:hasFlag(InputFlag.DontReplace)
        and (v:getReplaceOnUse()~=nil or v:getScriptItem():getReplaceOnDeplete()~=nil) or input:isItemCount()
end
"#;
