//! Trait and profession script bodies refer to the same registry tokens
//! used by the character, XP and recipe APIs. They never enroll a player.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let parse = lua.create_function(|_, value: String| {
        Ok(crate::server::strings::integer(crate::server::strings::trimmed(&value)))
    })?;
    lua.load(DEFINITIONS).set_mode(ChunkMode::Text).call::<()>((api, parse))
}

const DEFINITIONS: &str = r#"
local api,number=...
local manager=getScriptManager()
local function trim(s) return (s:match('^%s*(.-)%s*$')) end
local function token(kind,s)
    local key=kind.get(ResourceLocation.of(trim(s)))
    return (assert(key,'unregistered character definition'))
end
local function parse(block,job)
    local state={cost=0,boosts={},excludes={},traits={},recipes={}}
    for i=0,block.values:size()-1 do
        local name,v=block.values:get(i).string:match('^%s*([^=]-)%s*=%s*(.-)%s*$')
        if name and name~='' and v~='' then
            local k=name:lower()
            if k=='characterprofession' and job then state.key=token(CharacterProfession,v)
            elseif k=='charactertrait' and not job then state.key=token(CharacterTrait,v)
            elseif k=='cost' then state.cost=assert(number(v),'invalid character cost')
            elseif k=='uiname' then state.label=v
            elseif k=='uidescription' then state.description=v
            elseif k=='isprofessiontrait' then state.free=v:lower()=='true'
            elseif k=='disabledinmultiplayer' then state.disabled=v:lower()=='true'
            elseif k=='texture' then state.texture=v
            elseif k=='iconpathname' then state.icon=v
            elseif k=='grantedrecipes' then
                for item in v:gmatch('[^;]+') do state.recipes[#state.recipes+1]=item end
            elseif k=='grantedtraits' or k=='mutuallyexclusivetraits' and not job then
                local out=k=='grantedtraits' and state.traits or state.excludes
                for trait in v:gmatch('[^;]+') do out[#out+1]=token(CharacterTrait,trait) end
            elseif k=='xpboosts' then
                for term in v:gmatch('[^;]+') do
                    local key,n=term:match('^([^=]+)=(.*)$')
                    if key then
                        local perk=Perks.FromString(trim(key))
                        if perk and perk~=Perks.MAX then
                            if not job then n=n:match('^[^=]*') end
                            state.boosts[#state.boosts+1]={perk,number(n) or 1}
                        end
                    end
                end
            end
        end
    end
    assert(state.key and state.label,'incomplete character definition')
    return state
end
local function bind(kind,method,job)
    api.registerScriptType(kind,function()
        local script=api.baseScriptObject(kind)
        function script:Load(name,text)
            if not self:getScriptObjectName() then api.prepareDefinition(self,name) end
            local root=api.scriptParser.parse(text,self:getScriptObjectFullType()).children:get(0)
            self:LoadCommonBlock(root)
            local s=parse(root,job)
            local def
            if job then
                def=CharacterProfessionDefinition.addCharacterProfessionDefinition(
                    s.key,s.label,s.cost,s.description,s.icon)
            else
                def=CharacterTraitDefinition.addCharacterTraitDefinition(
                    s.key,s.label,s.cost,s.description,s.free==true,s.disabled==true)
            end
            for _,boost in ipairs(s.boosts) do def:addXPBoost(boost[1],boost[2]) end
            for _,key in ipairs(s.excludes) do def:addMutuallyExclusive(key) end
            for _,recipe in ipairs(s.recipes) do def:addGrantedRecipe(recipe) end
            for _,key in ipairs(s.traits) do def:addGrantedTrait(key) end
            if not job and s.texture and getTexture then def:setTexture(getTexture(s.texture)) end
            api.registerScript(self)
        end
        return script
    end)
    manager[method]=function(self,name) return api.findScript(kind,name) end
end
bind(ScriptType.CharacterTraitDefinition,'getCharacterTraitScript',false)
bind(ScriptType.CharacterProfessionDefinition,'getCharacterProfessionScript',true)
"#;
