//! The module index and the manager collections have different declaration
//! orders. Routes are keyed by ScriptType, never by a shared class number.
use super::{Lua, Table, ChunkMode};

pub(super) fn install(lua: &Lua, api: &Table, scripts:&[u8]) -> mlua::Result<()> {
    let scope=api.clone();
    let with_file=lua.create_function(move |_,(manager,path,origin,parse):
        (Table,String,String,mlua::Function)| {
        let previous=manager.raw_get::<mlua::Value>("currentFileName")?;
        let old_mod=scope.raw_get::<mlua::Value>("currentLoadMod")?;
        manager.raw_set("currentFileName",path)?;
        scope.raw_set("currentLoadMod",origin)?;
        let outcome=parse.call::<()>(());
        scope.raw_set("currentLoadMod",old_mod)?;
        manager.raw_set("currentFileName",previous)?;
        outcome
    })?;
    let insensitive=lua.create_function(super::media::media_sort_key)?;
    let path_key=lua.create_function(|lua,s:String| {
        let key:Vec<u8>=s.encode_utf16().flat_map(u16::to_be_bytes).collect();
        lua.create_string(key)
    })?;
    lua.load(MODULES).set_mode(ChunkMode::Text)
        .call::<()>((api,ROUTES,lua.create_string(scripts)?,with_file,insensitive,path_key))
}

const MODULES: &str = r#"
local api,fields,checksum,withFile,insensitive,pathKey=...
local manager=getScriptManager()
local base=manager:getModule('Base',false)
local routes,ordered,owners,lookups={},{},setmetatable({},{__mode='k'}),{}
local function trim(s) return (s:match('^%s*(.-)%s*$')) end
for name,member,query,method,rank in fields:gmatch('(%w+)|(%w+)|(%w+)|(%w+)|(%d+)') do
    local kind=assert(ScriptType[name],'unknown script category '..name)
    local row={kind=kind,field=member,query=query,method=method,set=api.scriptBucketCollection(kind)}
    routes[#routes+1]=row
    ordered[tonumber(rank)]=row
    lookups[kind]=query
end
api.moduleManagerMethod=lookups
function manager:getPhysicsHitReactionScript(name)
    return api.findScript(ScriptType.PhysicsHitReaction,name)
end
-- An equal folded name retains its original bucket order.
local mannequinSet=api.scriptBucketCollection(ScriptType.Mannequin)
function mannequinSet:onSortAllScripts(list)
    local keys={}
    for i=0,list:size()-1 do
        local obj=list:get(i)
        keys[#keys+1]={obj=obj,key=insensitive(obj:getName()),order=i}
    end
    table.sort(keys,function(a,b)
        if a.key==b.key then return a.order<b.order end
        return a.key<b.key
    end)
    list:clear()
    for _,entry in ipairs(keys) do list:add(entry.obj) end
end
local function bucketOf(module,kind)
    local st=owners[module]
    return st and st.byKind[kind]
end
api.moduleBucket=bucketOf
local function soundLoaded(_,mode,value)
    if mode==ScriptLoadMode.Reload then GameSounds.OnReloadSound(value) end
end
local function vehicleLoaded(_,mode,value)
    value:Loaded()
end
local function attach(module,row)
    local st=owners[module]
    local kind=row.kind
    assert(st.byKind[kind]==nil,'duplicate script bucket')
    local group=row.set.map[module]
    if not group then
        group=(kind:isTemplate() and ScriptBucket.Template or ScriptBucket).new(module,kind)
    end
    if kind==ScriptType.XuiLayout then group:setVerbose(false) end
    if kind==ScriptType.Sound then group.onScriptLoad=soundLoaded end
    if kind==ScriptType.Vehicle then group.onScriptLoad=vehicleLoaded end
    st.byKind[kind]=group
    st.ordered[#st.ordered+1]=group
    module[row.field]=group
    -- Imports into the signed base namespace must still find items and
    -- recipes resident in the immutable indexes installed before this VM.
    local previous=module==base and module[row.method]
    local indexed=module==base and (kind==ScriptType.Entity or kind==ScriptType.CraftRecipe)
        and manager[row.query]
    local function find(self,name,seen)
        if indexed then
            local item=indexed(manager,name)
            if item then return item end
        elseif self.module==base and previous and (kind==ScriptType.Item or kind==ScriptType.Recipe) then
            local item=previous(base,name)
            if item then return item end
        end
        return self:get(name,seen)
    end
    group.importLookup=find
    if module~=base or not previous then
        module[row.method]=function(self,name) return find(group,name) end
    end
end
local function reset(module)
    module.imports:clear()
    for _,group in ipairs(owners[module].ordered) do
        local set=group.collection
        if set then
            local index=set:getFullTypeToScriptMap()
            for i=0,group.list:size()-1 do
                local obj=group.list:get(i)
                local key=obj:getScriptObjectFullType()
                if index:get(key)==obj then index:remove(key) end
            end
            set.all:clear()
        end
        group:reset()
    end
end
local function createToken(module,mode,token)
    local head=token:match('^%s*([^{}]-)%s*{')
    local tag=head and head:match('^([^ \t]+)')
    if not tag then return end
    if tag=='imports' then
        for name in (token:match('{([^{}]*)}') or ''):gmatch('[^,]+') do
            local key=trim(name)
            if key~='' and key~=module:getName() then module.imports:add(key) end
        end
        return
    end
    for _,group in ipairs(owners[module].ordered) do
        if group:CreateFromTokenPP(mode,tag,trim(token)) then return end
    end
end
local function parse(self,mode,body)
    local tokens=api.scriptParser.parseTokens(body)
    for i=0,tokens:size()-1 do createToken(self,mode,tokens:get(i)) end
end
local function load(self,mode,name,text)
    self.name,self.value=name,trim(text)
    manager.currentLoadingModule=self
    parse(self,mode,self.value)
    self.value=''
end
local function init(module,name)
    owners[module]={byKind={},ordered={}}
    module.name,module.imports,module.disabled=name,ArrayList.new(),false
    module.Reset,module.ParseScriptPP,module.Load=reset,parse,load
    module.CheckExitPoints=function() return false end
    module.getName=module.getName or function(self) return self.name end
    for _,row in ipairs(routes) do attach(module,row) end
    return module
end
ScriptModule={}
function ScriptModule.new() return init({},nil) end
manager.moduleMap,manager.moduleList=HashMap.new(),ArrayList.new()
local function register(module,name)
    module.name=name
    manager.moduleMap:put(name,module)
    manager.moduleList:add(module)
    for _,row in ipairs(ordered) do row.set:registerModule(module) end
end
register(init(base,'Base'),'Base')
local function moduleByName(self,name,fallback,all)
    if not name then return end
    if trim(name)=='Base' or name:sub(1,5)=='Base.' then return base end
    local found=self.moduleMap:get(name)
    if found and (all or not found.disabled) then return found end
    local prefix=name:match('^([^.]+)%.')
    if prefix then return moduleByName(self,prefix,true,false) end
    if fallback then return base end
end
function manager:getModule(name,fallback) return moduleByName(self,name,fallback~=false,false) end
function manager:getModuleNoDisableCheck(name) return moduleByName(self,name,false,true) end
local function loadToken(self,mode,text)
    local name,content=text:match('^%s*module%s+([^{}]-)%s*{(.*)}%s*$')
    if not name then return end
    name=trim(name)
    assert(name~='','missing script module')
    local module=self.moduleMap:get(name)
    if not module then
        module=name=='Base' and base or ScriptModule.new()
        register(module,name)
    end
    module:Load(mode,name,content)
end
-- Logical source names and text come from the VM. No script operation
-- opens an operator path. Reload visits the same names in discovery order.
local loadNames,files,spelling=ArrayList.new(),{},{}
local function relativePath(path)
    assert(type(path)=='string' and not path:find('%z'),'invalid script name')
    local steps={}
    for piece in path:gmatch('[^/\\]+') do
        if piece=='..' then
            assert(#steps>0,'script name outside logical root')
            steps[#steps]=nil
        elseif piece~='.' then steps[#steps+1]=piece end
    end
    return table.concat(steps,'/')
end
function manager:searchFolders(root,folder,out)
    local prefix,dir=relativePath(root),relativePath(folder)
    if prefix~='' then prefix=prefix..'/' end
    for index=0,loadNames:size()-1 do
        local path=loadNames:get(index)
        local file=files[path]
        if file and (dir=='' or path==dir or path:sub(1,#dir+1)==dir..'/')
            and path:sub(1,#prefix)==prefix and not file.ignored then
            out:add(path:sub(#prefix+1):lower())
        end
    end
end
function manager:Reset()
    -- Reuse the Base façade retained by catalog and recipe views.
    for i=0,self.moduleList:size()-1 do self.moduleList:get(i):Reset() end
    for _,row in ipairs(ordered) do row.set:reset() end
    api.invalidateItemTags()
    self.moduleMap:clear()
    self.moduleList:clear()
    self.currentLoadingModule=nil
    base.disabled=false
    CharacterProfessionDefinition.reset()
    CharacterTraitDefinition.reset()
end
function manager:getChecksum() return checksum end
function ScriptManager.getCurrentLoadFileAbsPath() return manager.currentFileName end
function ScriptManager.getCurrentLoadFileName()
    return FileName.getName(manager.currentFileName)
end
function manager:registerLoadFileName(path)
    if not loadNames:contains(path) then loadNames:add(path) end
end
function manager:stageScriptFile(path,body,mod)
    assert(type(path)=='string' and path~='' and not path:find('%z'),'invalid script name')
    assert(type(body)=='string' and (not mod or type(mod)=='string'),'invalid script source')
    path=relativePath(path)
    if not path:lower():match('%.txt$') then return false end
    path=spelling[path:lower()] or path
    api.stageResource(path,body,mod)
    spelling[path:lower()]=path
    self:registerLoadFileName(path)
    local parent=path:match('^(.*)/') or ''
    files[path]={text=body,origin=mod or '',ignored=parent:find('tempNotWorking',1,true)~=nil}
    return true
end
function manager:LoadFile(mode,path,inJar)
    path=ZomboidFileSystem.instance:resolveFileOrGUID(path)
    path=relativePath(path)
    path=spelling[path:lower()] or path
    if path:find('.tmx',1,true) then
        local world=getWorld()
        world.mapPath=path:match('^(.*)/') or ''
        world.mapUseJar=inJar==true
        return
    end
    if not path:lower():match('%.txt$') then return end
    local file=assert(files[path],'script source not staged in this VM')
    local normalized=file.text:gsub('^\239\187\191',''):gsub('\r\n','\n'):gsub('\r','\n')
    if normalized~='' and normalized:sub(-1)~='\n' then normalized=normalized..'\n' end
    local script=api.scriptParser.stripComments(normalized)
    withFile(self,path,file.origin,function()
        self:registerLoadFileName(path)
        self:ParseScript(mode,script)
    end)
end
function manager:Load()
    self:loadScripts(ScriptLoadMode.Init,nil)
end
function manager:CheckExitPoints()
    for i=0,self.moduleList:size()-1 do
        local module=self.moduleList:get(i)
        if not module.disabled and module:CheckExitPoints() then return end
    end
end
function manager:ParseScript(mode,text)
    local tokens=api.scriptParser.parseTokens(text)
    for i=0,tokens:size()-1 do loadToken(self,mode,tokens:get(i)) end
end
function manager:ReloadScripts(types)
    local selected=types
    if not types.contains then
        selected={contains=function(_,key) return key==types end}
    end
    self:loadScripts(ScriptLoadMode.Reload,selected)
end
function manager:hasLoadErrors(critical)
    for _,row in ipairs(ordered) do if row.set:hasLoadErrors(critical) then return true end end
    return false
end
local function dispatch(method,selected,arg)
    for _,row in ipairs(ordered) do
        if selected==nil or selected:contains(row.kind) then row.set[method](row.set,arg) end
    end
end
function manager:LoadedAfterLua()
    dispatch('OnLoadedAfterLua')
    RecipeManager.LoadedAfterLua()
end
function manager:PostTileDefinitions() dispatch('OnPostTileDefinitions') end
function manager:PostWorldDictionaryInit() dispatch('OnPostWorldDictionaryInit') end
-- Reload only caller-supplied text. Script lookup never opens a file or
-- hands a script an operator path or unrestricted directory listing.
local function before(a,b)
    if a.mod~=b.mod then return not a.mod end
    if a.template~=b.template then return a.template end
    return a.key<b.key
end
local function stagedOrder()
    local entries,seen={},{}
    for i=0,loadNames:size()-1 do
        local path=loadNames:get(i)
        local file=files[path]
        if file and not file.ignored and not seen[path] then
            seen[path]=true
            local name=path:match('[^/]+$')
            entries[#entries+1]={path=path,mod=file.origin~='',
                template=name:sub(1,9)=='template_',key=pathKey(path)}
        end
    end
    table.sort(entries,before)
    return entries
end
function manager:debugItems()
    local all=self:getAllItems()
    for i=0,all:size()-1 do
        local item=all:get(i)
        if item:isItemType(ItemType.DRAINABLE) and item:getReplaceOnUse()~=nil then
            DebugLog.Script:warn(item:getFullName()..' ReplaceOnUse instead of ReplaceOnDeplete')
        end
    end
end
local function knownElsewhere(fn,name)
    if type(fn)~='function' then return false end
    local ok,value=api.protectedCall(fn,name)
    return ok and value==true
end
function manager:VerifyAllCraftRecipesAreLearnable()
    if not Core.debug then return end
    local items,recipes=self:getAllItems(),self:getAllCraftRecipes()
    local taught,order,known,clean={},{},{},true
    DebugLog.log('Checking how crafting recipes are learned')
    for i=0,items:size()-1 do
        local item=items:get(i)
        local list=item.getLearnedRecipes and item:getLearnedRecipes()
        for j=0,(list and list:size() or 0)-1 do
            local name=list:get(j)
            if not taught[name] then taught[name]=true order[#order+1]=name end
        end
    end
    local jobs=CharacterProfessionDefinition.getProfessions()
    for i=0,recipes:size()-1 do
        local recipe=recipes:get(i)
        local name=recipe:getName()
        known[insensitive(name)]=true
        local meta=recipe:getMetaRecipe()
        if meta then known[insensitive(meta)]=true end
        if recipe:needToBeLearn() and recipe:getAutoLearnAllSkillCount()<=0
            and recipe:getAutoLearnAnySkillCount()<=0 and not taught[name] then
            clean=false
            local sources={}
            if recipe:canBeResearched() then sources[1]='research' end
            for j=0,jobs:size()-1 do
                local job=jobs:get(j)
                if job:isGrantedRecipe(name) then sources[#sources+1]=tostring(job:getType()) end
            end
            DebugLog.log('CraftRecipe '..name..(#sources==0 and ' cannot be learned'
                or ' available only through '..table.concat(sources,', ')))
        end
    end
    for _,name in ipairs({'Basic Mechanics','Intermediate Mechanics','Advanced Mechanics','Herbalist','Generator'}) do
        known[insensitive(name)]=true
    end
    local infos=SpriteConfigManager.GetObjectInfoList()
    for i=0,infos:size()-1 do
        local script=infos:get(i):getScript()
        local entity=script and script:getParent()
        if entity then known[insensitive(entity:getName())]=true end
    end
    for _,name in ipairs(order) do
        local seasonal=knownElsewhere(doesSeasonRecipeExist,name)
        local other=knownElsewhere(doesMiscRecipeExist,name)
        if not (seasonal or other or known[insensitive(name)]) then
            DebugLog.log('Unknown recipe in learning material '..name)
            clean=false
        end
    end
    DebugLog.log(clean and 'All learning sources accounted for' or 'Some recipes have unusual learning requirements')
end
function manager:loadScripts(mode,selected,text)
    local reload=mode==ScriptLoadMode.Reload
    local session=WorldDictionary.StartScriptLoading and not WorldDictionary.isAllowScriptItemLoading()
    if session then WorldDictionary.StartScriptLoading() end
    if reload then
        dispatch('setReloadBuckets',selected,true)
        dispatch('PreReloadScripts',selected)
    end
    if text then self:ParseScript(mode,text)
    else
        for _,entry in ipairs(stagedOrder()) do self:LoadFile(mode,entry.path,false) end
    end
    if reload then dispatch('setReloadBuckets',selected,false) end
    dispatch('LoadScripts',selected,mode)
    dispatch('PostLoadScripts',selected,mode)
    dispatch('OnScriptsLoaded',selected,mode)
    api.loadLayoutDefinitions(selected)
    if mode==ScriptLoadMode.Init and (selected==nil or selected:contains(ScriptType.Item)) then
        self:debugItems()
    end
    api.resolveItemScripts(selected)
    if session then
        WorldDictionary.ScriptsLoaded()
        WorldDictionary.init(selected)
        WorldDictionaryLogger.saveLog('WorldDictionaryLog.lua')
        WorldDictionaryLogger.reset()
    end
    if selected==nil or selected:contains(ScriptType.Recipe) then RecipeManager.ScriptsLoaded() end
    if selected==nil or selected:contains(ScriptType.Sound) then GameSounds.ScriptsLoaded() end
    if reload then
        dispatch('OnLoadedAfterLua',selected)
        if selected==nil or selected:contains(ScriptType.Recipe) then RecipeManager.LoadedAfterLua() end
        dispatch('OnPostTileDefinitions',selected)
        dispatch('OnPostWorldDictionaryInit',selected)
    end
end
-- The immutable recipe indexes and entity definitions remain first in
-- lookup order. Include additional module definitions as independent rows.
local function extend(kind,one,all)
    local get,list=manager[one],manager[all]
    local set=api.scriptBucketCollection(kind)
    manager[one]=function(self,name)
        local signed=get(self,name)
        if signed then return signed end
        return set:getScript(name)
    end
    manager[all]=function(self)
        local result=ArrayList.new()
        result:addAll(list(self))
        local more=set:getAllScripts()
        for i=0,more:size()-1 do
            local row=more:get(i)
            if not result:contains(row) then result:add(row) end
        end
        return result
    end
end
extend(ScriptType.Entity,'getGameEntityScript','getAllGameEntities')
extend(ScriptType.Recipe,'getRecipe','getAllRecipes')
extend(ScriptType.CraftRecipe,'getCraftRecipe','getAllCraftRecipes')
"#;

const ROUTES: &str = r#"
VehicleTemplate|vehicleTemplates|getVehicleTemplate|getVehicleTemplate|1
EntityTemplate|entityTemplates|getGameEntityTemplate|getGameEntityTemplate|2
Item|items|getItem|getItem|3
Recipe|recipes|getRecipe|getRecipe|4
UniqueRecipe|uniqueRecipes|getUniqueRecipe|getUniqueRecipe|5
EvolvedRecipe|evolvedRecipes|getEvolvedRecipe|getEvolvedRecipe|6
Fixing|fixings|getFixing|getFixing|7
AnimationMesh|animationMeshes|getAnimationsMesh|getAnimationsMesh|8
Clock|clocks|getClockScript|getClockScript|9
Mannequin|mannequins|getMannequinScript|getMannequinScript|10
Model|models|getModelScript|getModelScript|11
PhysicsShape|physicsShapes|getPhysicsShape|getPhysicsShape|12
SpriteModel|spriteModels|getSpriteModel|getSpriteModel|15
Sound|gameSounds|getGameSound|getGameSound|13
SoundTimeline|soundTimelines|getSoundTimeline|getSoundTimeline|14
Vehicle|vehicles|getVehicle|getVehicle|16
RuntimeAnimation|animations|getRuntimeAnimationScript|getAnimation|17
VehicleEngineRPM|vehicleEngineRpms|getVehicleEngineRPM|getVehicleEngineRPM|18
ItemConfig|itemConfigs|getItemConfig|getItemConfig|19
Entity|entities|getGameEntityScript|getGameEntityScript|20
XuiConfig|xuiConfigScripts|getXuiConfigScript|getXuiConfigScript|21
XuiLayout|xuiLayouts|getXuiLayout|getXuiLayout|22
XuiStyle|xuiStyles|getXuiStyle|getXuiStyle|23
XuiDefaultStyle|xuiDefaultStyles|getXuiDefaultStyle|getXuiDefaultStyle|24
XuiColor|xuiGlobalColors|getXuiColor|getXuiGlobalColors|25
XuiSkin|xuiSkinScripts|getXuiSkinScript|getXuiSkinScript|26
ItemFilter|itemFilters|getItemFilter|getItemFilter|27
FluidFilter|fluidFilters|getFluidFilter|getFluidFilter|28
CraftRecipe|craftRecipes|getCraftRecipe|getCraftRecipe|29
StringList|stringLists|getStringList|getStringList|30
EnergyDefinition|energyDefinitionScripts|getEnergyDefinitionScript|getEnergyDefinitionScript|31
FluidDefinition|fluidDefinitionScripts|getFluidDefinitionScript|getFluidDefinitionScript|32
TimedAction|timedActionScripts|getTimedActionScript|getTimedActionScript|33
Ragdoll|ragdollScripts|getRagdollScript|getRagdollScript|34
CharacterTraitDefinition|characterTraitScripts|getCharacterTraitScript|getCharacterTraitScript|36
CharacterProfessionDefinition|characterProfessionScripts|getCharacterProfessionScript|getCharacterProfessionScript|37
PhysicsHitReaction|physicsHitReactionScripts|getPhysicsHitReactionScript|getPhysicsHitReactionScript|35
"#;
