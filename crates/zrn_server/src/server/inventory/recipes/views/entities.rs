//! Entity components have distinct owners and a separate enumeration
//! from standalone recipes. Provide stable identities within the VM.
pub(super) const ENTITIES: &str = r#"
local manager,list,recipes,short,api=...
local token={}
ComponentType=ComponentType or {}
ComponentType.CraftRecipe=token
local all,byName={},{}
local entity,component={},{}
local emt,cmt={__metatable=false,__index=entity},{__metatable=false,__index=component}
function component:getCraftRecipe() return self.recipe end
function component:getParent() return self.owner end
function component:getName() return self.owner:getName() end
api.recipeComponentMetadata(component)
function entity:getName() return self.name end
function entity:getScriptObjectName() return self.name end
function entity:getModule() return manager:getModule('Base') end
function entity:getModuleName() return self:getModule():getName() end
function entity:getFullName() return self:getModuleName()..'.'..self.name end
entity.getScriptObjectFullType=entity.getFullName
function entity:hasComponents() return #self.parts>0 end
function entity:getComponentScripts() return list(self.parts) end
function entity:getComponentScriptFor(key)
    for _,part in ipairs(self.parts) do if part.kind==key then return part end end
end
function entity:containsComponent(key) return self:getComponentScriptFor(key)~=nil end
for _,recipe in ipairs(recipes) do
    if recipe.component then
        local part=setmetatable({kind=token,type=token,recipe=recipe},cmt)
        local owner=setmetatable({name=recipe:getName(),parts={part}},emt)
        part.owner=owner
        byName[owner.name]=owner
        all[#all+1]=owner
    end
end
function manager:getAllGameEntities() return list(all) end
function manager:getGameEntityScript(name) return byName[short(name)] end
local function lookup(owner)
    local part=owner and owner:getComponentScriptFor(token)
    if part then return part:getCraftRecipe() end
end
function manager:getBuildableRecipe(name)
    local recipe=lookup(byName[name])
    if recipe and recipe:isBuildableRecipe() then return recipe end
end
return lookup
"#;
