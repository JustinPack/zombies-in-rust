//! Repair rules and material use in private preview inventories.
use super::{Lua, Table, ChunkMode};

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let float = lua.create_function(|_, value: f32| Ok(value))?;
    lua.load(CONDITIONS).set_mode(ChunkMode::Text).call::<()>((api, float))
}

const CONDITIONS: &str = r#"
local api,float=...
local manager,kind=getScriptManager(),ScriptType.Fixing
local function trim(s) return (s:match('^%s*(.-)%s*$')) end
local function integral(s)
    assert(s and s:match('^[+-]?%d+$'),'invalid quantity')
    local n=tonumber(s)
    assert(n>=-2147483648 and n<=2147483647,'quantity out of range')
    return n
end
local function pair(s)
    local name,count=s:match('^([^=]+)=([^=]+)$')
    if name then return trim(name),integral(trim(count)) end
    assert(not s:find('=',1,true),'invalid material')
    return trim(s),1
end
local skill,material,definition={},{},{}
local skillMeta,materialMeta,defMeta={__index=skill},{__index=material},{__index=definition}
FixerSkill,Fixer,Fixing={},{},{}
function FixerSkill.new(name,rank)
    return setmetatable({name=name,rank=rank},skillMeta)
end
function skill:getSkillName() return self.name end
function skill:getSkillLevel() return self.rank end
function Fixer.new(name,skills,count)
    return setmetatable({name=name,skills=skills,count=count},materialMeta)
end
function material:getFixerName() return self.name end
function material:getFixerSkills() return self.skills end
function material:getNumberOfUse() return self.count end
function Fixing.new()
    return api.baseScriptObject(kind,setmetatable({choices=ArrayList.new(),modifier=1},defMeta))
end
function definition:getName() return self.name end
function definition:setName(name) self.name=name end
function definition:getRequiredItem() return self.targets end
function definition:addRequiredItem(name)
    self.targets=self.targets or ArrayList.new()
    self.targets:add(name)
end
function definition:getFixers() return self.choices end
function definition:getGlobalItem() return self.extra end
function definition:setGlobalItem(value) self.extra=value end
function definition:getConditionModifier() return self.modifier end
function definition:setConditionModifier(value) self.modifier=float(value) end
local function parseMaterial(text)
    local item,skills=text:match('^([^;]*);(.*)$')
    local name,count=pair(item or text)
    local required
    if skills then
        required=ArrayList.new()
        for term in skills:gmatch('[^;]+') do
            assert(term:find('=',1,true),'missing skill level')
            local key,level=pair(term)
            required:add(FixerSkill.new(key,level))
        end
    end
    return Fixer.new(name,required,count)
end
local function loadFields(script,entries)
    for entry in entries:gmatch('[^,]+') do
        local k,v=entry:match('^([^=]+)=(.*)$')
        if k then
            k,v=trim(k),trim(v)
            if k=='Require' then
                for name in v:gmatch('[^;]+') do script:addRequiredItem(trim(name)) end
            elseif k=='Fixer' then script.choices:add(parseMaterial(v))
            elseif k=='GlobalItem' then script:setGlobalItem(parseMaterial(v))
            elseif k=='ConditionModifier' then script:setConditionModifier(assert(tonumber(v))) end
        end
    end
end
function definition:Load(name,text)
    self:setName(api.prepareDefinition(self,name))
    loadFields(self,assert(text:match('{([^{}]*)}'),'missing fixing body'))
    api.registerScript(self)
end
api.registerScriptType(kind,Fixing.new)
function manager:getFixing(name) return api.findScript(kind,name) end
function manager:getAllFixing(result)
    result=result or ArrayList.new()
    result:addAll(api.listScripts(kind))
    return result
end
function definition:usedInFixer(item,actor)
    for i=0,self.choices:size()-1 do
        local row=self.choices:get(i)
        local name,needed=row:getFixerName(),row:getNumberOfUse()
        if name==item:getFullType() then
            if item:IsDrainable() then
                if item:getCurrentUsesFloat()>=1 or item:getCurrentUses()>=needed then return row end
            elseif actor:getInventory():getCountTypeRecurse(name)>=needed then return row end
        end
    end
end
-- Use a fresh accumulator for each request. The secondary requirement
-- appends to the same list but begins its own uses tally.
local function collect(actor,material,exclude,output)
    if not material then return nil,0 end
    local name,limit=material:getFixerName(),material:getNumberOfUse()
    local total=0
    local matches=actor:getInventory():getAllRecurse(function(item)
        if total>=limit or item==exclude or item:getFullType()~=name then return false end
        local amount=item:IsDrainable() and item:getCurrentUses() or 1
        if amount<=0 then return false end
        total=total+amount
        return true
    end)
    output:addAll(matches)
    if total>=limit then return output,total end
    return nil,total
end
function definition:getRequiredFixerItems(actor,material,broken,items)
    return (collect(actor,material,broken,items))
end
function definition:haveThisFixer(actor,material,broken)
    local selected=collect(actor,material,broken,ArrayList.new())
    if selected then return selected:get(0) end
end
function definition:haveGlobalItem(actor) return self:haveThisFixer(actor,self.extra,nil) end
function definition:countUses(actor,material,broken)
    local _,uses=collect(actor,material,broken,ArrayList.new())
    return uses
end
function definition:getRequiredItems(actor,material,broken)
    local selected=collect(actor,material,broken,ArrayList.new())
    if selected and self.extra then selected=collect(actor,self.extra,broken,selected) end
    return selected
end
FixingManager={}
function FixingManager.getFixes(item)
    local all,result=api.listScripts(kind),ArrayList.new()
    for i=0,all:size()-1 do
        local rule=all:get(i)
        local targets=rule:getRequiredItem()
        if targets and targets:contains(item:getFullType()) then result:add(rule) end
    end
    return result
end
local function contributions(actor,material,condition)
    local skills=material:getFixerSkills()
    local total=0
    if skills then
        for i=0,skills:size()-1 do
            local requirement=skills:get(i)
            local level=actor:getPerkLevel(Perks.FromString(requirement:getSkillName()))
            local gap=level-requirement:getSkillLevel()
            if condition then total=total+(gap>0 and math.min(gap*5,25) or gap*15)
            else total=total-gap*(gap<0 and 30 or 5) end
        end
    end
    return total
end
local function percent(n) return math.min(100,math.max(0,n)) end
function FixingManager.getChanceOfFail(item,actor,rule,material)
    return percent(3+contributions(actor,material,false)+(item:getHaveBeenRepaired()+1)*2)
end
function FixingManager.getCondRepaired(item,actor,rule,material)
    local index=rule:getFixers():indexOf(material)
    local base=index==0 and 50 or index==1 and 20 or 10
    local result=base*(1/(item:getHaveBeenRepaired()+1))+contributions(actor,material,true)
    return percent(result*rule:getConditionModifier())
end
-- VM repairs spend only ordinary items from the actor's private root.
-- Neither inventory snapshots nor preview IDs can publish a field change.
local function stock(v)
    if not api.editablePreview(v) or v:getWorldItem() or api.inResource(v) then return false end
    local script=v:getScriptItem()
    return script and not script:isItemType(ItemType.WEAPON)
        and not script:isItemType(ItemType.WEAPON_PART)
end
local function holding(actor,target)
    if not api.isPreviewActor(actor) or not stock(target) then return end
    local inv=actor:getInventory()
    if not api.isScratchContainer(inv) or inv:getParent()~=actor then return end
    if target:getContainer() and target:getOutermostContainer()~=inv then return end
    return inv
end
local function addXp(actor,choice)
    local skills=choice:getFixerSkills()
    if not skills then return end
    for i=0,skills:size()-1 do
        local perk=Perks.FromString(skills:get(i):getSkillName())
        api.previewAwardXP(actor,perk,ZombRand(3,6),false)
    end
end
function FixingManager.useFixer(actor,choice,target)
    local inv=holding(actor,target)
    if not inv then return end
    local name,remaining=choice:getFixerName(),choice:getNumberOfUse()
    local i=0
    while remaining>0 and i<inv:getItems():size() do
        local item=inv:getItems():get(i)
        if item~=target and item:getFullType()==name and stock(item)
            and item:getContainer()==inv and inv:getItemById(item:getID())==item then
            if item:IsDrainable() then
                if item:getType()=='DuctTape' or item:getType()=='Scotchtape' then
                    actor:getEmitter():playSound('FixWithTape')
                end
                for _=1,math.min(item:getCurrentUses(),remaining) do
                    item:UseAndSync()
                    remaining=remaining-1
                    if item:getContainer()~=inv then break end
                end
            else
                inv:Remove(item)
                remaining=remaining-1
            end
        end
        -- Depletion can replace a material and shift its successor into i.
        if i<inv:getItems():size() and inv:getItems():get(i)==item then i=i+1 end
    end
end
function FixingManager.fixItem(target,actor,rule,choice)
    local inv=holding(actor,target)
    if not inv or not rule or not choice then return nil end
    if ZombRand(100)>=FixingManager.getChanceOfFail(target,actor,rule,choice) then
        addXp(actor,choice)
        if holding(actor,target)~=inv then return nil end
        local pct=FixingManager.getCondRepaired(target,actor,rule,choice)
        local missing=target:getConditionMax()-target:getCondition()
        local gain=math.max(1,math.floor(missing*(pct/100)+0.5))
        target:setConditionNoSound(target:getCondition()+gain)
        target:setHaveBeenRepaired(target:getHaveBeenRepaired()+1)
    elseif target:getCondition()>0 then
        target:setCondition(target:getCondition()-1)
        actor:getEmitter():playSound('FixingItemFailed')
    end
    FixingManager.useFixer(actor,choice,target)
    if rule:getGlobalItem() then FixingManager.useFixer(actor,rule:getGlobalItem(),target) end
    return target
end
"#;
