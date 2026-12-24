//! Read-only rank queries and the per-VM research setting. These queries
//! never award a recipe or change authoritative XP.
pub(super) const RANKS: &str = r#"
local r,list,skillNames=...
local function best(entries,player)
    local key,rank=nil,-1
    for _,entry in ipairs(entries) do
        local level=player and player:getPerkLevel(entry[1]) or entry[2]
        if level>rank then key,rank=entry[1],level end
    end
    return key,math.max(0,rank)
end
function r:getRequiredSkills() return skillNames(self.required) or list({}) end
function r:getHighestRelevantSkill(player)
    local key=best(self.required,player)
    return key
end
function r:getHighestRelevantSkillFromXpAward(player)
    local key=best(self.xp,player)
    return key
end
function r:getHighestPerkRequirement()
    local key=best(self.required)
    return key
end
function r:getHighestRelevantSkillLevel(player,auto)
    local _,required=best(self.required,player)
    local _,award=best(self.xp,player)
    local rank=math.max(required,award)
    if auto~=false then
        local _,any=best(self.any,player)
        local _,all=best(self.all,player)
        rank=math.max(rank,any,all)
    end
    return rank
end
function r:getHighestSkillRequirement(auto)
    local _,required=best(self.required)
    -- The stock requirement query guards both lists with AutoLearnAny.
    if not auto or #self.any==0 then return required end
    local _,any=best(self.any)
    local _,all=best(self.all)
    return math.max(required,any,all)
end
local function has(entries,key)
    for _,entry in ipairs(entries) do if entry[1]==key then return true end end
    return false
end
function r:involvesSkill(key,auto)
    if has(self.required,key) or has(self.xp,key) then return true end
    if auto and #self.any>0 then return has(self.any,key) or has(self.all,key) end
    return false
end
function r:isSmithing() return self:involvesSkill('Blacksmith') or self.category=='Blacksmithing' end
function r:hasTag(key)
    if type(key)=='table' then key=tostring(key) end
    for _,tag in ipairs(self.tags) do if tag==key then return true end end
    return false
end
function r:isCanBeDoneFromFloor() return self:hasTag('CanBeDoneFromFloor') end
function r:canBeDoneInDark() return self:hasTag('CanBeDoneInDark') end
function r:isInHandCraftCraft() return self:hasTag('InHandCraft') end
function r:cannotBeResearched() return self:hasTag('CannotBeResearched') end
function r:normalizeSkillLevel(n) return math.max(0,math.min(10,n)) end
function r:setResearchSkillLevel(n)
    assert(type(n)=='number' and n%1==0)
    self.research=self:normalizeSkillLevel(n)
end
function r:getResearchSkillLevel(player)
    if self.research==-1 then
        local level=self:getHighestSkillRequirement()
        if level==0 then level=self:getHighestSkillRequirement(true) end
        if level>0 then self:setResearchSkillLevel(math.max(1,math.floor(level*2/3+0.5))) end
    end
    self.research=self:normalizeSkillLevel(self.research)
    local bonus=player and player:isInventive() and 2 or 0
    return self:normalizeSkillLevel(self.research-bonus)
end
function r:canAlwaysBeResearched()
    return self.learn and not self:cannotBeResearched()
        and (self:hasTag('CanAlwaysBeResearched') or self:getResearchSkillLevel()==0)
end
function r:canBeResearched()
    return self.learn and not self:cannotBeResearched()
end
function r:isResearchAll() return self.researchAll~=nil and #self.researchAll>0 end
function r:canResearch(player,blacklistKnown)
    if not player or blacklistKnown~=false and player:isRecipeActuallyKnown(self)
        or not self:canBeResearched() then return false end
    if self:canAlwaysBeResearched() then return true end
    local minimum=self:getResearchSkillLevel(player)
    if minimum<1 then return true end
    if self:isResearchAll() then
        for _,key in ipairs(self.researchAll) do
            if player:getPerkLevel(key)<minimum then return false end
        end
        return true
    end
    for _,key in ipairs(self.researchAny or {}) do
        if player:getPerkLevel(key)>=minimum then return true end
    end
    local _,level=best(self.required,player)
    if level>=minimum then return true end
    if self.researchAny or #self.required>0 then return false end
    local _,any=best(self.any,player)
    -- The final All branch indexes Any entries in the paired source.
    -- None qualified above. Do not grant a fallback for an absent index.
    return any>=minimum
end
"#;
