//! Sparse scalar snapshots. The zero-based list facade is allocated on
//! first use, and part objects have stable identity within one event.
mod temperature;
use super::*;

const METHODS: &str = r#"
local playerById, factors, damage = ...
local kindOf = type
local types, pos, byName, names, symbols = {}, {}, {}, {}, {}
local enum = {}
BodyPartType = enum
local lower, attach = string.lower, setmetatable
local tokenMethods = {}
function tokenMethods:index() return pos[self]-1 end
tokenMethods.ordinal=tokenMethods.index
function tokenMethods:name() return symbols[self] end
function tokenMethods:getClass() return enum end
tokenMethods.toString=tokenMethods.name
local tokenMT = {__index=tokenMethods,__tostring=tokenMethods.name,__metatable=false}
local exact,check={},assert
local function define(symbol, name)
    local token = attach({},tokenMT)
    local i = #types + 1
    types[i],pos[token],names[token] = token,i,name
    symbols[token],exact[symbol]=symbol,token
    byName[lower(name)],enum[symbol] = token,token
end
for _,s in ipairs({'Hand_L','Hand_R','ForeArm_L','ForeArm_R','UpperArm_L','UpperArm_R',
       'Torso_Upper','Torso_Lower','Head','Neck','Groin',
       'UpperLeg_L','UpperLeg_R','LowerLeg_L','LowerLeg_R','Foot_L','Foot_R'}) do
    define(s,s)
end
define('MAX','Unknown Body Part')
local unknown = enum.MAX
function enum.FromIndex(i) return types[i+1] or unknown end
function enum.FromString(s) return (s and byName[lower(s)]) or unknown end
function enum.ToIndex(t) return (pos[t] or 1)-1 end
function enum.ToString(t) return names[t] or names[unknown] end
function enum.getPainModifyer(i) return factors[1][i+1] or 1 end
function enum.getDamageModifyer(i) return factors[2][i+1] or 1 end
function enum.getBleedingTimeModifyer(i) return factors[3][i+1] or 1 end
function enum.GetSkinSurface(t) return factors[4][pos[t]] or 0.001 end
function enum.GetDistToCore(t) return factors[5][pos[t]] or 0 end
function enum.GetUmbrellaMod(t) return factors[6][pos[t]] or 1 end
function enum.GetMaxActionPenalty(t) return factors[7][pos[t]] or 0 end
function enum.GetMaxMovementPenalty(t) return factors[8][pos[t]] or 0 end

local function flag(tag)
    return function(part) return part[tag] == 1 end
end
local function value(tag)
    return function(part) return part[tag] or 0 end
end
local methods = {
    getWetness=value(0),getHealth=value(1),bandaged=flag(2),bitten=flag(3),bleeding=flag(4),
    IsBleedingStemmed=flag(5),IsCauterized=flag(6),
    scratched=flag(7),stitched=flag(8),deepWounded=flag(9),isDeepWounded=flag(9),
    IsInfected=flag(10),IsFakeInfected=flag(11),getBandageLife=value(12),
    getScratchTime=value(13),getBiteTime=value(14),getWoundInfectionLevel=value(16),
    isInfectedWound=flag(17),getBleedingTime=value(18),getDeepWoundTime=value(19),
    haveGlass=flag(20),getStitchTime=value(21),getAlcoholLevel=value(22),
    haveBullet=flag(31),getScratchSpeedModifier=value(42),getCutSpeedModifier=value(43),
    getBurnSpeedModifier=value(44),getDeepWoundSpeedModifier=value(45),
    isGetBandageXp=flag(25),isGetStitchXp=flag(26),
    isGetSplintXp=flag(27),getFractureTime=value(28),isSplint=flag(29),
    getSplintFactor=value(30),getBurnTime=value(32),isNeedBurnWash=flag(33),
    getLastTimeBurnWash=value(34),getPlantainFactor=value(36),getComfreyFactor=value(37),
    getGarlicFactor=value(38),isCut=flag(39),getCutTime=value(40),getStiffness=value(41)
}
function methods:getBandageType() return self.dressing end
function methods:getAdditionalPain(stiff)
    return (self[23] or 0) + (stiff and (self[41] or 0)/3.5 or 0)
end
function methods:getSplintItem() return self.splint end
function methods:isBurnt() return self:getBurnTime()>0 end
function methods:isBandageDirty() return self:getBandageLife()<=0 end
function methods:getType() return types[self.position] end
function methods:getIndex() return self.position-1 end
function methods:getDistToCore() return factors[5][self.position] end
function methods:getSkinSurface() return factors[4][self.position] end
function methods:getDamageScaler() return self.scale end
function methods:getBandageNeededDamageLevel() return self.need end
function methods:getParentChar() return self.parent end
function methods:hasDirtyClothing()
    local owner=self:getParentChar()
    return owner and owner.hasDirtyClothing and owner:hasDirtyClothing(self:getIndex()) or false
end
function methods:hasBloodyClothing()
    local owner=self:getParentChar()
    return owner and owner.hasBloodyClothing and owner:hasBloodyClothing(self:getIndex()) or false
end
function methods:HasInjury() return self.injured end
function methods:getPain() return self.pain end
local partMT = {__index=methods,__metatable=false}
local list = {}
function list:size() return #self end
function list:get(index) return self[index+1] end
function list:isEmpty() return #self==0 end
local listMT = {__index=list,__metatable=false}
local function copyArray(values)
    if not values then return nil end
    local out=attach({},listMT)
    for i=1,#values do out[i]=values[i] end
    return out
end
function enum.values() return copyArray(types) end
function enum.valueOf(s)
    check(exact[s],'unknown body part')
    return exact[s]
end

-- Contact order is parent first, followed by children in anatomical order.
-- Private topology keeps caller changes to returned arrays isolated.
local parents,children,depths,neighbors={},{},{},{}
local function connect(root,...)
    local nextParts={...}
    children[root]=nextParts
    for i=1,#nextParts do parents[nextParts[i]]=root end
end
connect(enum.Torso_Upper,enum.Neck,enum.Torso_Lower,enum.UpperArm_L,enum.UpperArm_R)
connect(enum.Neck,enum.Head)
connect(enum.UpperArm_L,enum.ForeArm_L)
connect(enum.ForeArm_L,enum.Hand_L)
connect(enum.UpperArm_R,enum.ForeArm_R)
connect(enum.ForeArm_R,enum.Hand_R)
connect(enum.Torso_Lower,enum.Groin)
connect(enum.Groin,enum.UpperLeg_L,enum.UpperLeg_R)
connect(enum.UpperLeg_L,enum.LowerLeg_L)
connect(enum.LowerLeg_L,enum.Foot_L)
connect(enum.UpperLeg_R,enum.LowerLeg_R)
connect(enum.LowerLeg_R,enum.Foot_R)
for i=1,#types-1 do
    local t=types[i]
    local depth,ancestor=0,parents[t]
    while ancestor do
        depth=depth+1
        ancestor=parents[ancestor]
    end
    depths[t]=depth
    children[t]=children[t] or {}
    local all={parents[t]}
    for j=1,#children[t] do all[#all+1]=children[t][j] end
    neighbors[t]=all
end
BodyPartContacts={}
function BodyPartContacts.getParent(t) return parents[t] end
function BodyPartContacts.getChildren(t) return copyArray(children[t]) end
function BodyPartContacts.getAllContacts(t) return copyArray(neighbors[t]) end
function BodyPartContacts.getNodeDepth(t) return depths[t] or -1 end

local blood=BloodBodyPartType
local members,ordinals,spelling=blood.values(),{},{}
local noRegion=blood.MAX
for i=1,#members do
    local t=members[i]
    t.index=t.ordinal
    ordinals[t],spelling[t:name()]=i-1,t
end
function blood.FromIndex(i) return members[i+1] or noRegion end
function blood.ToIndex(t) return ordinals[t] or 0 end
function blood.FromString(s) return spelling[s] or noRegion end
do
-- Mask regions differ from damage locations in both directions. In particular
-- the neck uses Head for visibility, but Head lists only the head as a region.
local models={
    Hand_L={'IGUI_health_Left_Hand','Base.Bandage_LeftHand','LHand'},
    Hand_R={'IGUI_health_Right_Hand','Base.Bandage_RightHand','RHand'},
    ForeArm_L={'IGUI_health_Left_Forearm','Base.Bandage_LeftLowerArm','LForearm'},
    ForeArm_R={'IGUI_health_Right_Forearm','Base.Bandage_RightLowerArm','RForearm'},
    UpperArm_L={'IGUI_health_Left_Upper_Arm','Base.Bandage_LeftUpperArm','LUArm'},
    UpperArm_R={'IGUI_health_Right_Upper_Arm','Base.Bandage_RightUpperArm','RUArm'},
    Torso_Upper={'IGUI_health_Upper_Torso','Base.Bandage_Chest','Chest'},
    Torso_Lower={'IGUI_health_Lower_Torso','Base.Bandage_Abdomen','Abdomen'},
    Head={'IGUI_health_Head','Base.Bandage_Head','Neck'},
    Neck={'IGUI_health_Neck','Base.Bandage_Neck','Neck'},
    Groin={'IGUI_health_Groin','Base.Bandage_Groin','Groin'},
    UpperLeg_L={'IGUI_health_Left_Thigh','Base.Bandage_LeftUpperLeg'},
    UpperLeg_R={'IGUI_health_Right_Thigh','Base.Bandage_RightUpperLeg'},
    LowerLeg_L={'IGUI_health_Left_Shin','Base.Bandage_LeftLowerLeg'},
    LowerLeg_R={'IGUI_health_Right_Shin','Base.Bandage_RightLowerLeg'},
    Foot_L={'IGUI_health_Left_Foot','Base.Bandage_LeftFoot'},
    Foot_R={'IGUI_health_Right_Foot','Base.Bandage_RightFoot'},
    MAX={'IGUI_health_Unknown_Body_Part'},
    Back={'IGUI_health_Back'},
}
local function display(symbol)
    local key=models[symbol or 'MAX'][1]
    return getText and getText(key) or key
end
function enum.getDisplayName(t) return display(symbols[t]) end
local draw=ZombRand
function enum.getRandom() return types[draw(0,#types-1)+1] end
function tokenMethods:getBandageModel() return models[symbols[self]][2] end
local function wound(suffix)
    return function(t,gender)
        local part=models[symbols[t]][3]
        if part then return 'Base.Wound_'..part..suffix..(gender and tostring(gender) or 'null') end
    end
end
tokenMethods.getBiteWoundModel=wound('_Bite_')
tokenMethods.getScratchWoundModel=wound('_Scratch_')
tokenMethods.getCutWoundModel=wound('_Laceration_')

local parts,all,leaves,detail,part={},{},{},{},{}
local regionMT={__index=part,__metatable=false,__tostring=function(t) return detail[t].name end}
local function segment(name,value,parent,regions)
    local t=attach({},regionMT)
    parts[name],all[value+1]=t,t
    detail[t]={name=name,value=value,parent=parent,regions=regions,children={}}
    if parent then
        local kids=detail[parent].children
        kids[#kids+1]=t
    end
end
segment('Head',0,nil,{blood.Head})
segment('Torso',1,nil,{blood.Torso_Upper,blood.Torso_Lower})
segment('Pelvis',2,nil,{blood.UpperLeg_L,blood.UpperLeg_R,blood.Groin})
segment('LeftArm',3,nil,{blood.UpperArm_L,blood.ForeArm_L})
segment('LeftHand',4,nil,{blood.Hand_L})
segment('RightArm',5,nil,{blood.UpperArm_R,blood.ForeArm_R})
segment('RightHand',6,nil,{blood.Hand_R})
segment('LeftLeg',7,nil,{blood.UpperLeg_L,blood.LowerLeg_L})
segment('LeftFoot',8,nil,{blood.Foot_L})
segment('RightLeg',9,nil,{blood.UpperLeg_R,blood.LowerLeg_R})
segment('RightFoot',10,nil,{blood.Foot_R})
segment('Dress',11,nil,{})
segment('Chest',12,parts.Torso,{blood.Torso_Upper})
segment('Waist',13,parts.Torso,{blood.Torso_Lower})
segment('Belt',14,parts.Pelvis,{blood.UpperLeg_L,blood.UpperLeg_R})
segment('Crotch',15,parts.Pelvis,{blood.Groin})
for _,t in ipairs(all) do
    if #detail[t].children==0 then leaves[#leaves+1]=t end
end
function parts.values() return copyArray(all) end
function parts.valueOf(name)
    check(detail[parts[name]],'unknown mask part')
    return parts[name]
end
function parts.count() return #all end
function parts.leaves() return copyArray(leaves) end
function parts.fromInt(i) return all[i+1] end
function part:name() return detail[self].name end
part.toString=part.name
function part:getValue() return detail[self].value end
part.ordinal=part.getValue
function part:getParent() return detail[self].parent end
function part:isSubdivision() return detail[self].parent~=nil end
function part:hasSubdivisions() return #detail[self].children>0 end
function part:subDivisions() return copyArray(detail[self].children) end
function part:getBloodBodyPartTypes() return copyArray(detail[self].regions) end
local surfaces={
    [blood.Hand_L]={parts.LeftHand},
    [blood.Hand_R]={parts.RightHand},
    [blood.ForeArm_L]={parts.LeftArm},
    [blood.ForeArm_R]={parts.RightArm},
    [blood.UpperArm_L]={parts.LeftArm},
    [blood.UpperArm_R]={parts.RightArm},
    [blood.Torso_Upper]={parts.Chest},
    [blood.Torso_Lower]={parts.Waist},
    [blood.Head]={parts.Head},
    [blood.Neck]={parts.Head},
    [blood.Groin]={parts.Crotch},
    [blood.UpperLeg_L]={parts.LeftLeg,parts.Pelvis},
    [blood.UpperLeg_R]={parts.RightLeg,parts.Pelvis},
    [blood.LowerLeg_L]={parts.LeftLeg},
    [blood.LowerLeg_R]={parts.RightLeg},
    [blood.Foot_L]={parts.LeftFoot},
    [blood.Foot_R]={parts.RightFoot},
    [blood.Back]={parts.Torso},
    [blood.MAX]={},
}
local function maskParts(region) return copyArray(surfaces[region]) end
local function regionLabel(region) return display(region:name()) end
for _,region in ipairs(members) do
    region.getCharacterMaskParts=maskParts
    region.getDisplayName=regionLabel
end
local mask={}
local maskMT={__index=mask,__metatable=false}
CharacterMask={Part=parts}
function CharacterMask.new()
    local m=attach({flags={}},maskMT)
    m:setAllVisible(true)
    return m
end
function mask:setAllVisible(visible)
    for i=1,#all do self.flags[i]=visible end
end
function mask:copyFrom(other)
    for i=1,#all do self.flags[i]=other.flags[i] end
end
function mask:setPartVisible(t,visible)
    local info=detail[t]
    if #info.children==0 then self.flags[info.value+1]=visible end
    for _,child in ipairs(info.children) do self:setPartVisible(child,visible) end
end
function mask:setPartsVisible(indices,visible)
    if indices.size and indices.get then
        for i=0,indices:size()-1 do
local t=parts.fromInt(indices:get(i))
if t then self:setPartVisible(t,visible) end
        end
    else
        for _,value in ipairs(indices) do
local t=parts.fromInt(value)
if t then self:setPartVisible(t,visible) end
        end
    end
end
function mask:isPartVisible(t)
    local info=detail[t]
    if not info then return false end
    if #info.children==0 then return self.flags[info.value+1] end
    for _,child in ipairs(info.children) do
        if not self:isPartVisible(child) then return false end
    end
    return true
end
function mask:isTorsoVisible() return self:isPartVisible(parts.Torso) end
function mask:isBloodBodyPartVisible(region)
    for _,t in ipairs(surfaces[region]) do
        if self:isPartVisible(t) then return true end
    end
    return false
end
local function isAll(m,value)
    for _,t in ipairs(leaves) do
        if m:isPartVisible(t)~=value then return false end
    end
    return true
end
function mask:isNothingVisible() return isAll(self,false) end
function mask:isAllVisible() return isAll(self,true) end
function mask:forEachVisible(action)
    for _,t in ipairs(leaves) do
        if self:isPartVisible(t) then
if type(action)=='function' then action(t) else action:accept(t) end
        end
    end
end
function mask:contentsToString()
    if self:isAllVisible() then return 'All Visible' end
    if self:isNothingVisible() then return 'Nothing Visible' end
    local visible={}
    self:forEachVisible(function(t) visible[#visible+1]=detail[t].name end)
    return table.concat(visible,',')
end
function mask:toString() return 'CharacterMask{VisibleFlags:('..self:contentsToString()..')}' end
maskMT.__tostring=mask.toString
end
local function count(parts,tag)
    local n = 0
    for i=1,#parts do if parts[i][tag]==1 then n=n+1 end end
    return n
end
function damage:getBodyParts()
    local rows = self.rows
    if not self.parts then
        for i=1,#rows do
rows[i].position=i
rows[i].parent=self.parent
attach(rows[i],partMT)
        end
        self.parts=attach(rows,listMT)
    end
    return self.parts
end
local function position(t)
    if kindOf(t)=='number' then return t+1 end
    return pos[t] or 1
end
function damage:getBodyPart(t) return self:getBodyParts()[position(t)] end
function damage:doesBodyPartHaveInjury(t) return self:getBodyPart(t):HasInjury() end
function damage:doBodyPartsHaveInjuries(a,b)
    return self:doesBodyPartHaveInjury(a) or self:doesBodyPartHaveInjury(b)
end
local previous={}
local previousMT={__index=previous,__metatable=false}
local function priorState(bits)
    return attach({
        dressed=bits%2>=1,bittenFlag=bits%4>=2,scratch=bits%8>=4,
        cut=bits%16>=8,dirty=bits>=16,
    },previousMT)
end
BodyPartLast={new=function() return priorState(0) end}
function previous:bandaged() return self.dressed end
function previous:bitten() return self.bittenFlag end
function previous:scratched() return self.scratch end
function previous:isCut() return self.cut end
function previous:isBandageDirty() return self.dirty end
function previous:copy(part)
    self.dressed,self.bittenFlag=part:bandaged(),part:bitten()
    self.scratch,self.cut=part:scratched(),part:isCut()
    self.dirty=self.dressed and part:isBandageDirty()
end
function damage:getBodyPartsLastState(t)
    local i=position(t)
    local value=self.prior[i]
    if kindOf(value)=='number' then
        value=priorState(value)
        self.prior[i]=value
    end
    return value
end
function damage:setBodyPartsLastState()
    local parts=self:getBodyParts()
    for i=1,#parts do self:getBodyPartsLastState(i-1):copy(parts[i]) end
end
function damage:getBodyPartHealth(t) return self:getBodyPart(t):getHealth() end
function damage:getBodyPartName(t)
    if kindOf(t)=='number' then t=types[t+1] end
    return names[t] or names[unknown]
end
function damage:getNumPartsBitten() return count(self.rows,3) end
function damage:getNumPartsBleeding() return count(self.rows,4) end
function damage:getNumPartsScratched() return count(self.rows,7) end
function damage:HasInjury()
    for i=1,#self.rows do if self.rows[i].injured then return true end end
    return false
end
local function at(tag)
    return function(d,t) return d.rows[position(t)][tag] == 1 end
end
damage.IsBandaged=at(2)
damage.IsBitten=at(3)
damage.IsBleeding=at(4)
damage.IsBleedingStemmed=at(5)
damage.IsCauterized=at(6)
damage.IsScratched=at(7)
damage.IsStitched=at(8)
damage.IsWounded=at(9)
damage.IsDeepWounded=damage.IsWounded
function damage:isNeckBleeding() return self.rows[10][4]==1 end
function damage:IsCut(t) return (self.rows[position(t)][40] or 0)>0 end
function damage:isBodyPartBleeding(t) return (self.rows[position(t)][18] or 0)>0 end
function damage:areBodyPartsBleeding(a,b)
    return self:isBodyPartBleeding(a) or self:isBodyPartBleeding(b)
end
function damage:IsInfected(t)
    if t==nil then return count(self.rows,10)>0 end
    return self.rows[position(t)][10]==1
end
function damage:IsFakeInfected(t)
    if t==nil then return count(self.rows,11)>0 end
    return self.rows[position(t)][11]==1
end
damage.isInfected=damage.IsInfected
damage.isInf=damage.IsInfected
damage.isIsFakeInfected=damage.IsFakeInfected
function damage:getApparentInfectionLevel() return self.apparent end
function damage:getInfectionTime() return self.started end
function damage:getInfectionMortalityDuration() return self.duration end
function damage:isReduceFakeInfection() return self.recovering end
function damage:getCatchACold() return self.risk end
function damage:getColdReduction() return self.coldReduction end
function damage:getPainReduction() return self.painReduction end
function damage:getColdDamageStage() return self.coldDamage end
return function(id,rows,prior)
    local p=playerById(id)
    local d=p:getBodyDamage()
    d.rows,d.parent,d.prior=rows,p,prior
    return d
end, methods
"#;

// A script can use a new body part as an independent model. It has
// no route to a saved profile, treatment receipt or inventory.
const DETACHED: &str = r#"
local read,make,metrics,float,api=...
local check,attach,kind,lo,hi=assert,setmetatable,type,math.min,math.max
local bodyType=BodyPartType
local rule=getSandboxOptions():getOptionByName('InjurySeverity')
local function flag(value)
    check(kind(value)=='boolean','expected body part flag')
    return value and 1 or 0
end
local function label(value)
    check(value==nil or kind(value)=='string','expected dressing label')
    return value
end
local function bounded(value) return hi(0,lo(100,float(value))) end
local function time(value) return lo(100,float(value)) end
local mutable=attach({},{__index=read})
local detachedMT={__index=mutable,__metatable=false}
local records=attach({},{__mode='k'})
local function setter(method,key,convert)
    mutable[method]=function(part,value) part[key]=convert(value) end
end
setter('SetHealth',1,float)
setter('SetInfected',10,flag)
setter('SetFakeInfected',11,flag)
setter('setBleeding',4,flag)
setter('setBiteTime',14,float)
setter('setDeepWoundTime',19,float)
setter('setHaveGlass',20,flag)
setter('setStitchTime',21,float)
setter('setAlcoholLevel',22,float)
setter('setAdditionalPain',23,float)
setter('setBandageType','dressing',label)
setter('setManipulatingUsername','manipulator',label)
function mutable:manipulatingUsername() return self.manipulator end
setter('setGetBandageXp',25,flag)
setter('setGetStitchXp',26,flag)
setter('setSplintFactor',30,float)
setter('setFractureTime',28,float)
setter('setGetSplintXp',27,flag)
setter('setBurnTime',32,float)
setter('setLastTimeBurnWash',34,float)
setter('setInfectedWound',17,flag)
setter('setSplintItem','splint',label)
setter('setScratchSpeedModifier',42,float)
setter('setCutSpeedModifier',43,float)
setter('setBurnSpeedModifier',44,float)
setter('setDeepWoundSpeedModifier',45,float)
setter('setWetness',0,bounded)
setter('setPlantainFactor',36,bounded)
setter('setComfreyFactor',37,bounded)
setter('setGarlicFactor',38,bounded)
setter('setStiffness',41,bounded)
setter('setScratchTime',13,time)
setter('setCutTime',40,time)
function mutable:addStiffness(n) self[41]=bounded(self[41]+float(n)) end
function mutable:AddHealth(n) self[1]=bounded(self[1]+float(n)) end
function mutable:ReduceHealth(n) self[1]=bounded(self[1]-float(n)) end
mutable.AddDamage=mutable.ReduceHealth
function mutable:DisableFakeInfection() self[11]=0 end
function mutable:SetBleedingStemmed(value)
    if self[4]==1 then self[4],self[5]=0,1 end
end
function mutable:SetCauterized(value)
    self[6]=flag(value)
    if value then self[4],self[5],self[9],self[2]=0,0,0,0 end
end
function mutable:setNeedBurnWash(value)
    if self[33]==1 and not value then self[34]=self[32] end
    self[33]=flag(value)
end
function mutable:setSplint(value,factor)
    self[29],self[30]=flag(value),float(factor)
    if value then self[27]=0 end
end
function mutable:setWoundInfectionLevel(level)
    self[16]=hi(-2,float(level))
    self[17]=self[16]>0 and 1 or 0
end
function mutable:setBleedingTime(t)
    self[18]=float(t)
    if self[2]~=1 then self[4]=self[18]>0 and 1 or 0 end
end
function mutable:setDeepWounded(value)
    self[9]=flag(value)
    if value then self[4],self[5],self[6],self[2],self[8]=1,0,0,0,0 end
end
function mutable:setBandageLife(value)
    self[12]=float(value)
    if self[12]<=0 then self[15]=0 end
end
local function resetPoultice(part) part[36],part[37],part[38]=0,0,0 end
function mutable:setBandaged(value,life,alcoholic,name)
    local dressed=flag(value)
    if value then
        self[15],self.dressing=flag(alcoholic or false),label(name)
        self[4],self[3],self[7],self[39],self[8],self[9],self[25]=0,0,0,0,0,0,0
    else
        if self[13]>0 then self[7]=1 end
        if self[40]>0 then self[39]=1 end
        if self[18]>0 then self[4]=1 end
        if self[14]>0 then self[3]=1 end
        if self[21]>0 then self[8]=1 end
        if self[19]>0 then self[9]=1 end
        self.dressing=nil
        resetPoultice(self)
    end
    self:setBandageLife(life)
    self[2]=dressed
end
-- Injury creation is confined to independent parts. Existing player damage
-- rows have a separate metatable and never enter these random transitions.
local roll,sample=ZombRand,ZombRandFloat
local options=getSandboxOptions()
local transmission=options:getOptionByName('ZombieLore.Transmission')
local mortality=options:getOptionByName('ZombieLore.Mortality')
local bone=options:getOptionByName('BoneFracture')
local function severity(n)
    local level=rule and rule:getValue() or 2
    return float(n*(level==1 and 0.5 or level==3 and 1.5 or 1))
end
local function healing(part)
    local owner=part.parent
    if owner and owner.hasTrait then
        if owner:hasTrait(CharacterTrait.FAST_HEALER) then return 1 end
        if owner:hasTrait(CharacterTrait.SLOW_HEALER) then return -1 end
    end
    return 0
end
local function duration(part,a,b,c,d,e,f)
    local n=sample(a,b)
    local rate=healing(part)
    if rate>0 then return sample(c,d) end
    if rate<0 then return sample(e,f) end
    return n
end
local function infectionMode(part)
    if part[10]==1 and mortality and mortality:getValue()==7 then
        part[10],part[11]=0,1
    end
end
function mutable:generateZombieInfection(chance)
    if roll(100)<chance then self[10]=1 end
    local mode=transmission and transmission:getValue() or 1
    if mode==2 or mode==4 then self[10],self[11]=0,0 end
    infectionMode(self)
end
function mutable:generateBleeding()
    local n=0
    local function add(a,b) n=float(n+sample(a,b)) end
    local function scaled(tag,a,b)
        add(float(self[tag]*float(a)),float(self[tag]*float(b)))
    end
    if self:scratched() then scaled(13,0.3,0.6) end
    if self:isCut() then scaled(40,0.7,1) end
    if self:isBurnt() then scaled(32,0.3,0.6) end
    if self:isDeepWounded() then scaled(19,0.7,1) end
    if self:haveGlass() then add(5,10) end
    if self[31]==1 then add(5,10) end
    if self:bitten() then add(7.5,15) end
    self:setBleedingTime(severity(n)*bodyType.getBleedingTimeModifyer(self:getIndex()))
end
function mutable:SetBitten(value,infected)
    self[3]=flag(value)
    local disabled=transmission and transmission:getValue()==4
    if value then self[4],self[5],self[6],self[2]=1,0,0,0 end
    if infected==nil then
        if value then
self:setInfectedWound(true)
self:setBiteTime(duration(self,50,80,30,50,80,150))
        end
        if not disabled then self[10],self[11]=1,0 end
        infectionMode(self)
        self:generateBleeding()
    else
        if disabled then self[10],self[11],infected=0,0,false end
        if value then
if infected then self[10]=1 end
self[11]=0
infectionMode(self)
        end
    end
end
function mutable:setStitched(value)
    local stitched=flag(value)
    if value then
        self:setBleedingTime(0)
        self:setBleeding(false)
        self:setDeepWoundTime(0)
        self:setDeepWounded(false)
        self:setGetStitchXp(false)
    elseif self:stitched() then
        local elapsed=self:getStitchTime()
        self[8]=0
        if elapsed<40 then
self:setDeepWoundTime(sample(10,elapsed))
self:setBleedingTime(sample(10,elapsed))
self:setDeepWounded(true)
        else
self:setScratchTime(sample(2,elapsed-40))
self[7]=1
        end
        self:setStitchTime(0)
    end
    self[8]=stitched
end
function mutable:setCut(value,safe)
    self[39]=flag(value)
    if not value then return self:setBleeding(false) end
    self:setStitched(false)
    self:setBandaged(false,0)
    self:setCutTime(severity(duration(self,10,20,5,10,20,30)))
    self:generateBleeding()
    if safe==false then self:generateZombieInfection(25) end
end
function mutable:setScratched(value,safe)
    self[7]=flag(value)
    if not value then return self:setBleeding(false) end
    self:setStitched(false)
    self:setBandaged(false,0)
    self:setScratchTime(severity(duration(self,7,15,4,10,15,25)))
    if not safe then self:generateZombieInfection(7) end
end
local function deep(part,shard)
    part:setDeepWoundTime(severity(duration(part,15,20,11,15,20,32)))
    if shard then part:setHaveGlass(true) end
    part:setDeepWounded(true)
    part:generateBleeding()
end
function mutable:generateDeepWound() deep(self,false) end
function mutable:generateDeepShardWound() deep(self,true) end
function mutable:generateFracture(n)
    if not bone or bone:getValue() then self:setFractureTime(n) end
end
function mutable:generateFractureNew(n)
    n=float(n)
    local rate=healing(self)
    if rate>0 then n=float(n*float(0.6)) elseif rate<0 then n=float(n*float(1.8)) end
    self:generateFracture(severity(n))
end
function mutable:SetScratchedWindow(value)
    if not value then return end
    self:setBandaged(false,0)
    self:setStitched(false)
    if roll(7)==0 then self:generateDeepShardWound()
    else
        self[7]=1
        self:setScratchTime(severity(duration(self,12,20,5,10,20,30)))
    end
    self:generateBleeding()
end
function mutable:setBurned()
    self:setBurnTime(severity(sample(50,100)))
    self:setNeedBurnWash(true)
    self:setLastTimeBurnWash(0)
end
function mutable:RestoreToFullHealth()
    self[1]=100
    for i=2,23 do self[i]=0 end
    for i=28,41 do self[i]=0 end
    self.splint=nil
end
do
    local function roll(chance)
        return ZombRand(math.floor(float(chance*float(0.33333334))))==0
    end
    local function openWound(p)
        return p[19]>0 or p[13]>0 or p[40]>0 or p[21]>0
    end
    local function progressInfection(p,actor,ticks)
        local function change(rate)
p:setWoundInfectionLevel(float(p[16]+float(float(rate)*ticks)))
        end
        local dose=float(float(0.0002)*ticks)
        if not p:isInfectedWound() and not p:IsInfected() and (p[15]~=1 or p[12]<=0) and openWound(p) then
local chance=40000
if not p:bandaged() then chance=chance-10000 elseif p[12]==0 then chance=chance-35000 end
if p[13]>0 then chance=chance-20000 end
if p[40]>0 then chance=chance-25000 end
if p[19]>0 then chance=chance-30000 end
if p:haveGlass() then chance=chance-24000 end
if p[32]>0 then chance=chance-23000 end
if p:isNeedBurnWash() then chance=chance-7000 end
if actor and p:hasDirtyClothing() then chance=chance-20000 end
if actor and p:hasBloodyClothing() then chance=chance-24000 end
if roll(hi(5000,chance)) then p:setInfectedWound(true) end
        elseif p:isInfectedWound() then
local reduced=false
if p[22]>0 then
    p:setAlcoholLevel(hi(0,float(p[22]-dose)))
    change(-0.0002)
    reduced=true
end
if actor and actor:getReduceInfectionPower()>0 then
    change(-0.0002)
    actor:setReduceInfectionPower(hi(0,float(actor:getReduceInfectionPower()-dose)))
    reduced=true
end
if p[38]>0 then
    change(-0.0002)
    p:setGarlicFactor(p[38]-float(float(0.0008)*ticks))
    reduced=true
end
if not reduced then
    change(p:IsInfected() and 0.0002 or p:haveGlass() and 0.0001 or 0.00001)
end
if p[16]>10 then p:setWoundInfectionLevel(10) end
        end
        if not p:isInfectedWound() and p[22]>0 then p:setAlcoholLevel(hi(0,float(p[22]-dose))) end
        if p:isInfectedWound() and p[12]>0 then
if p[15]==1 then change(-0.0006) end
p:setBandageLife(p[12]-float(0.0002*ticks))
        end
    end
    local function advance(p)
        local body,actor=api.partOwner(p)
        local ticks=float(getGameTime():getMultiplier())
        local dressed=p:bandaged()
        local function loss(n) return float(float(float(n)*p.scale)*ticks) end
        local function wear(n) p:setBandageLife(p[12]-float(n*ticks)) end
        local function decay(tag,n) p[tag]=float(p[tag]-float(n*ticks)) end
        if p[19]>0 and not p:stitched() then p:ReduceHealth(loss(dressed and 1.5625 or 3.125)) end
        if not dressed then
if p[13]>0 then p:ReduceHealth(loss(0.9375)) end
if p[40]>0 then p:ReduceHealth(loss(1.875)) end
if p[14]>0 then p:ReduceHealth(loss(2.1875)) end
if p[18]>0 and body then
    local bleed=float(loss(0.2857143)*float(p[18]/10))
    body:ReduceGeneralHealth(bleed)
    if actor then
        api.fire('OnPlayerGetDamage',actor,'BLEEDING',bleed)
        if roll(1000) then api.previewBleed(actor,p:getIndex()) end
    end
end
        end
        if p[31]==1 then p:ReduceHealth(loss(dressed and 1.5625 or 3.125)) end
        if p[32]>0 and not dressed then p:ReduceHealth(loss(3.75)) end
        if p[28]>0 and not p:isSplint() then p:ReduceHealth(loss(3.125)) end
        for _,key in ipairs({14,32}) do
if p[key]>0 then
    decay(key,dressed and 0.0001 or 0.000005)
    if dressed then wear(0.0001) end
    if key==32 and float(p[34]-p[32])>=20 then
        p:setLastTimeBurnWash(0)
        p:setNeedBurnWash(true)
    end
end
        end
        if p[18]>0 then
p:setBleedingTime(p[18]-float((dressed and 0.0002 or 0.00002)*ticks))
if dressed then wear(p[19]>0 and 0.005 or 0.0003) end
if p[18]<3 and p:haveGlass() then p:setBleedingTime(3) end
if p[18]<0 then p:setBleedingTime(0) p:setBleeding(false) end
        end
        progressInfection(p,actor,ticks)
        local function heal(key,covered,bare,cost,bonus)
if p[key]<=0 then return end
decay(key,dressed and covered or bare)
if dressed then
    wear(cost)
    if p[36]>0 then
        decay(key,bonus)
        p:setPlantainFactor(p[36]-float(0.0008*ticks))
    end
end
if key==19 and (p:haveGlass() or not dressed) and p[key]<3 then p[key]=3 end
if p[key]>=0 then return end
p[key]=0
p:setGetBandageXp(true)
p:setGetStitchXp(true)
if key==19 then p:setDeepWounded(false) return end
if key==13 then p:setScratched(false,false) end
p:setBleeding(false)
p:setBleedingTime(0)
resetPoultice(p)
        end
        heal(13,0.00015,0.00001,0.00008,0.0001)
        heal(40,0.00005,0.000001,0.00001,0.00005)
        heal(19,0.00002,0.000002,0.0001,0.000007)
        if p[21]>0 and p[21]<50 then
if dressed then
    decay(21,-0.0004)
    wear(0.0001)
    if p[15]~=1 and roll(80000) then p:setInfectedWound(true) end
    decay(21,-0.0001)
else
    decay(21,-0.0002)
    if roll(20000) then p:setInfectedWound(true) end
end
if p[21]>30 then p:setGetStitchXp(true) end
if p[21]>50 then p:setStitchTime(50) end
        end
        if p[28]>0 then
decay(28,p[30]>0 and 0.00005*p[30] or 0.000005)
if p[37]>0 then
    decay(28,0.000005)
    p:setComfreyFactor(p[37]-float(0.0005*ticks))
end
if p[28]<0 then
    p:setFractureTime(0)
    p:setGetSplintXp(true)
    resetPoultice(p)
end
        end
        if p[23]>0 then p:setAdditionalPain(hi(0,float(p[23]-float(0.005*ticks)))) end
        if p[12]<0 then p:setBandageLife(0) p:setGetBandageXp(true) end
        if (p[16]>0 or p:isInfectedWound()) and p[32]<=0 and p[28]<=0 and p[14]<=0 and not openWound(p) then
p:setWoundInfectionLevel(0)
        end
        if p[1]<0 then p:SetHealth(0) end
    end
    local advancing=attach({},{__mode='k'})
    function mutable:DamageUpdate()
        if not records[self] or advancing[self] then return end
        advancing[self]=true
        advance(self)
        advancing[self]=nil
    end
end
local function evaluate(part)
    return metrics(part,part.scale,rule and rule:getValue() or 2)
end
function read:setWetness(n) self.parent:getBodyDamage():changePart(self,0,n) end
function read:setStiffness(n)
    self.parent:getBodyDamage():changePart(self,41,n)
    local _,pain=evaluate(self)
    self.pain=pain
end
function read:addStiffness(n) self:setStiffness(self:getStiffness()+float(n)) end
function mutable:HasInjury() local result=evaluate(self) return result end
function mutable:getPain() local _,pain=evaluate(self) return pain end
function mutable:getBandageNeededDamageLevel() local _,_,amount=evaluate(self) return amount end
-- BodyDamageSync uses tagged fields, independent of the save order.
-- Only an independent part can be a decoder or comparison destination.
local flags={}
for _,tag in ipairs({2,3,4,5,6,7,8,9,10,11,15,17,20,25,26,27,29,31,33,39}) do flags[tag]=true end
local strings={[24]='dressing',[35]='splint'}
local order={1,2,3,4,5,7,39,8,9,10,11,12,13,14,15,16,41,17,18,19,40,20,
    21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38}
function read:syncWrite(out,id)
    if strings[id] then out:putUTF(self[strings[id]])
    elseif flags[id] then out:putBoolean(self[id]==1)
    elseif id>=1 and id<=41 then out:putFloat(self[id] or 0) end
end
function read:sync(other,change)
    if kind(change)=='number' then
        check(records[self],'cannot decode into a live body part')
        local key=strings[change]
        if key then self[key]=label(other:getUTF())
        elseif flags[change] then self[change]=flag(other:getBoolean())
        elseif change>=1 and change<=41 then self[change]=float(other:getFloat()) end
        return
    end
    check(records[other],'expected independent comparison part')
    for _,tag in ipairs(order) do
        local key=strings[tag]
        if key then
if self[key]~=other[key] then
    change:updateField(tag,self[key])
    other[key]=self[key]
end
        elseif flags[tag] then
local current=self[tag]==1
if current~=(other[tag]==1) then
    change:updateField(tag,current)
    other[tag]=current and 1 or 0
end
        else
local current=self[tag] or 0
if change:updateField(tag,current,other[tag] or 0) then other[tag]=current end
        end
    end
end
BodyPart={new=function(t,parent)
    local index=bodyType.ToIndex(t)
    check(bodyType.FromIndex(index)==t and t~=bodyType.MAX,'invalid body part type')
    local scale,a,b,c,d=make(index)
    local part=attach({type=t,parent=parent,position=index+1,scale=scale,
        [0]=0,[25]=1,[26]=1,[27]=1,[42]=a,[43]=b,[44]=c,[45]=d},detachedMT)
    records[part]=true
    part:RestoreToFullHealth()
    return part
end}
"#;

const DAMAGE_RECORD: &str = r#"
local damage,float,defaults,healing,period,progression,independentBodies,newWetness,previewPill,
api,levelOf,strengthLoss=...
local isActor,ownedFood=api.isPreviewActor,api.ownedPreviewFood
local check,attach,kind=assert,setmetatable,type
local bodyType,newPart,newThermal=BodyPartType,BodyPart.new,Thermoregulator.new
local woundRule=getSandboxOptions():getOptionByName('WoundInfectionFactor')
local function byte(value) return value and 1 or 0 end
local function integer(n)
    check(kind(n)=='number' and n%1==0 and n>=-2147483648 and n<=2147483647,'invalid body counter')
    return n
end
local function boolean(value)
    check(kind(value)=='boolean','invalid body flag')
    return value
end
local function writeLabel(out,label)
    label=label or ''
    check(#label<=32767,'body label too long')
    out:putShort(#label)
    for i=1,#label do
        local value=string.byte(label,i)
        out:put(value<128 and value or value-256)
    end
end
local function readLabel(input)
    local length=input:getShort()
    check(length>=0 and length<=32767 and length%1==0,'invalid body label length')
    local value={}
    for i=1,length do value[i]=string.char(input:get()%256) end
    return table.concat(value)
end
-- The save stream repeats cut time after the two labels. The three conditional
-- floats are absent when their respective dressing, wound or splint flag is off.
local flags={39,3,7,2,4,9,11,10}
local times={40,14,13,18,22,23,19}
local tail={40,0,41,37,38,36}
local fields={'fed','painReduction','coldReduction','started','duration','coldDamage'}
local function writePart(out,part)
    local function flag(tag) out:put(byte(part[tag]==1)) end
    local function real(tag) out:putFloat(part[tag] or 0) end
    for i=1,#flags do flag(flags[i]) end
    real(1)
    if part[2]==1 then real(12) end
    flag(17)
    if part[17]==1 then real(16) end
    for i=1,#times do real(times[i]) end
    flag(20) flag(25) flag(8) real(21) flag(26) flag(27) real(28) flag(29)
    if part[29]==1 then real(30) end
    flag(31) real(32) flag(33) real(34)
    writeLabel(out,part.splint)
    writeLabel(out,part.dressing)
    for i=1,#tail do real(tail[i]) end
end
local function readPart(input,version,part)
    local function flag(tag) part[tag]=byte(input:get()~=0) end
    local function real(tag) part[tag]=float(input:getFloat()) end
    for i=1,#flags do flag(flags[i]) end
    real(1)
    if part[2]==1 then real(12) end
    flag(17)
    if part[17]==1 then real(16) end
    for i=1,#times do real(times[i]) end
    flag(20) flag(25) flag(8) real(21) flag(26) flag(27) real(28) flag(29)
    if part[29]==1 then real(30) end
    flag(31) real(32) flag(33) real(34)
    part.splint=readLabel(input)
    part.dressing=readLabel(input)
    for i=1,version>=227 and #tail or 3 do real(tail[i]) end
end
function damage:saveMainFields(out)
    out:putFloat(self.risk)
    out:put(byte(self.cold))
    out:putFloat(self:getColdStrength())
    local n=self.sneeze
    out:putInt(integer(n>=0 and math.floor(n) or math.ceil(n)))
    out:put(byte(self.recovering))
    for i=1,#fields do out:putFloat(self[fields[i]]) end
end
function damage:save(out)
    local rows=self:getBodyParts()
    for i=1,#rows do writePart(out,rows[i]) end
    self:saveMainFields(out)
    out:put(byte(self.regulator))
    if self.regulator then self.regulator:save(out) end
end
local function readMain(input,version)
    local values={}
    values.risk=float(input:getFloat())
    values.cold=input:get()~=0
    values.strength=float(input:getFloat())
    if version>=222 then values.sneeze=float(input:getInt()) end
    values.recovering=input:get()~=0
    for i=1,#fields do values[fields[i]]=float(input:getFloat()) end
    return values
end
-- Detached previews share queries with player snapshots, never their command
-- queue or parent mutation methods. Loading a record grants no live identity.
function damage:getCurrentTimeForInfection()
    local parent=self.parent
    if parent and parent.getHoursSurvived then return float(parent:getHoursSurvived()) end
    return float(getGameTime():getWorldAgeHours())
end
function damage:getDamageFromPills()
    local p=self.parent
    local n=p and p.getSleepingPillsTaken and p:getSleepingPillsTaken() or 0
    return n>=12 and 100 or n==11 and 80 or n==10 and 40 or 0
end
local mortality=getSandboxOptions():getOptionByName('ZombieLore.Mortality')
function damage:pickMortalityDuration()
    local p=self.parent
    local scale=1
    if p and p.hasTrait then
        if p:hasTrait(CharacterTrait.RESILIENT) then scale=1.25 end
        if p:hasTrait(CharacterTrait.PRONE_TO_ILLNESS) then scale=0.75 end
    end
    local mode=mortality and mortality:getValue()
    local n
    if mode==1 then return 0
    elseif mode==2 then n=float(ZombRandFloat(0,30)/3600)
    elseif mode==3 then n=float(ZombRandFloat(0.5,1)/60)
    elseif mode==4 then n=ZombRandFloat(3,12)
    elseif mode==5 then n=float(ZombRandFloat(2,3)*24)
    elseif mode==6 then n=float(float(ZombRandFloat(1,2)*7)*24)
    else return -1 end
    return float(n*scale)
end
local preview={save=damage.save,saveMainFields=damage.saveMainFields,pickMortalityDuration=damage.pickMortalityDuration,
    setBodyPartsLastState=damage.setBodyPartsLastState,doesBodyPartHaveInjury=damage.doesBodyPartHaveInjury,
    doBodyPartsHaveInjuries=damage.doBodyPartsHaveInjuries,areBodyPartsBleeding=damage.areBodyPartsBleeding}
for name,method in pairs(damage) do
    local prefix=string.lower(string.sub(name,1,3))
    if prefix=='get' or string.sub(prefix,1,2)=='is' then preview[name]=method end
end
local previewMT={__index=preview,__metatable=false}
local actors=attach({},{__mode='k'})
local partBodies=attach({},{__mode='k'})
function api.partOwner(part)
    local body=partBodies[part]
    if not body or not independentBodies[body] or body.rows[part.position]~=part then return end
    local actor=actors[body]
    if actor and body.parent==actor and part.parent==actor then return body,actor end
    return body
end
function preview:JustTookPill(item)
    local actor=actors[self]
    if actor and self.parent==actor then previewPill(actor,item) end
end
function preview:JustTookPainMeds()
    local actor=actors[self]
    if actor and self.parent==actor then damage.JustTookPainMeds(self) end
end
function preview:JustReadSomething(item)
    local actor=actors[self]
    if actor and self.parent==actor and api.ownedPreviewBook(actor,item) then damage.JustReadSomething(self,item) end
end
function preview:JustDrankBoozeFluid(amount)
    local actor=actors[self]
    if actor and self.parent==actor then damage.JustDrankBoozeFluid(self,float(amount)) end
end
function preview:JustDrankBooze(item,share)
    local actor=actors[self]
    if actor and self.parent==actor and ownedFood(actor,item) then
        damage.JustDrankBooze(self,item,share)
    end
end
function preview:JustAteFood(item,share,utensil)
    local actor=actors[self]
    if actor and self.parent==actor and ownedFood(actor,item) then
        damage.JustAteFood(self,item,share,utensil)
    end
end
function preview:UpdateStrength()
    local actor=actors[self]
    if not actor or self.parent~=actor then return end
    local function level(kind) return levelOf(actor,self,kind) end
    local loss=strengthLoss(level(MoodleType.HUNGRY),level(MoodleType.THIRST),level(MoodleType.SICK),
        level(MoodleType.INJURED),level(MoodleType.BLEEDING))
    local base=float(actor:getMaxWeightBase()*actor:getWeightMod())
    actor:setMaxWeight(math.max(0,math.floor(base)-loss))
end
function preview:UpdateBoredom()
    local actor=actors[self]
    if not actor or self.parent~=actor then return end
    local square=actor:getCurrentSquare()
    if not square then return end
    local stats,stat=actor:getStats(),CharacterStat
    local ticks=getGameTime():getMultiplier()
    local function relieve(rate) stats:remove(stat.BOREDOM,float(0.0385*rate*ticks)) end
    if square:isInARoom() or actor:getIdleSquareTime()>=1800 then
        local idleness=stats:get(stat.IDLENESS)
        stats:add(stat.BOREDOM,float((actor:isCurrentlyIdle() and 0.001 or 0.0001)*idleness*ticks))
        if actor.IsSpeaking and actor:IsSpeaking() and not actor.callOut then relieve(1) end
        if actor:getNumSurvivorsInVicinity()>0 then relieve(float(0.1)) end
        if actor:isCurrentlyBusy() and idleness<float(0.1) then relieve(0.5) end
    else
        local vehicle=actor.getVehicle and actor:getVehicle()
        if not vehicle then relieve(float(0.1))
        elseif math.abs(vehicle:getCurrentSpeedKmHour())<=float(0.1) then
stats:add(stat.BOREDOM,float((actor:isReading() and 0.0002 or 0.001)*ticks))
        else relieve(0.5) end
    end
    if stats:get(stat.INTOXICATION)>20 then relieve(2) end
    if stats:get(stat.PANIC)>5 then stats:reset(stat.BOREDOM) end
    if not actor:isReading() then
        local bored=levelOf(actor,self,MoodleType.BORED)
        local stress=levelOf(actor,self,MoodleType.STRESS)
        if bored>1 then stats:add(stat.UNHAPPINESS,float(0.0005*bored*ticks)) end
        if stress>1 then stats:add(stat.UNHAPPINESS,float(0.00025*stress*ticks)) end
    end
    if actor:hasTrait(CharacterTrait.SMOKER) then
        actor:setTimeSinceLastSmoke(float(actor:getTimeSinceLastSmoke()+float(float(0.0001)*ticks)))
        local elapsed=actor:getTimeSinceLastSmoke()
        if elapsed>1 then
local rate=math.min(10,math.floor(float(elapsed/10))+1)
stats:add(stat.NICOTINE_WITHDRAWAL,float(0.00005/8*rate*ticks))
        end
    end
end
local listMT={__index={get=function(t,i) return t[i+1] end,size=function(t) return #t end,
    isEmpty=function(t) return #t==0 end},__metatable=false}
local function emptyParts(parent)
    local rows=attach({},listMT)
    for i=1,bodyType.MAX:index() do rows[i]=newPart(bodyType.FromIndex(i-1),parent) end
    return rows
end
local function linkParts(self,rows)
    self.rows,self.parts=rows,rows
    self.moisture,self.wetness=nil,nil
    for i=1,#rows do
        rows[i].regulator=self.regulator
        partBodies[rows[i]]=self
    end
    self:setBodyPartsLastState()
end
local function assign(self,values)
    for name,value in pairs(values) do self[name]=value end
end
function preview:loadMainFields(input,version)
    assign(self,readMain(input,version))
    self:calculateOverallHealth()
end
function preview:load(input,version)
    local rows=emptyParts(self.parent)
    for i=1,#rows do readPart(input,version,rows[i]) end
    local values=readMain(input,version)
    if input:get()~=0 then
        local thermal=newThermal(self)
        thermal:load(input,version)
        if self.regulator then self.regulator=thermal end
    end
    linkParts(self,rows)
    assign(self,values)
    self:calculateOverallHealth()
end
function preview:getApparentInfectionLevel()
    local stats=self.parent and self.parent.getStats and self.parent:getStats()
    if not stats then return 0 end
    return math.max(stats:get(CharacterStat.FOOD_SICKNESS),stats:get(CharacterStat.ZOMBIE_FEVER),
        stats:get(CharacterStat.ZOMBIE_INFECTION))
end
function preview:getGeneralWoundInfectionLevel()
    local factor=woundRule and float(woundRule:getValue()) or 1
    if factor<=0 then return 0 end
    local sum=0
    for i=1,#self.rows do
        local part=self.rows[i]
        if part:isInfectedWound() then sum=float(sum+part:getWoundInfectionLevel()) end
    end
    return math.min(100,float(float(sum*10)*factor))
end
function preview:HasInjury()
    for i=1,#self.rows do if self.rows[i]:HasInjury() then return true end end
    return false
end
function preview:calculateOverallHealth()
    local amount=0
    for i=1,#self.rows do
        local loss=float(100-self.rows[i]:getHealth())
        amount=float(amount+float(loss*bodyType.getDamageModifyer(i-1)))
    end
    self.health=float(100-math.min(100,float(amount+self:getDamageFromPills())))
end
function preview:AddGeneralHealth(n)
    local injured=0
    for i=1,#self.rows do if self.rows[i]:getHealth()<100 then injured=injured+1 end end
    if injured==0 then return end
    local share=float(float(n)/injured)
    for i=1,#self.rows do
        local part=self.rows[i]
        if part:getHealth()<100 then part:AddHealth(share) end
    end
end
function preview:ReduceGeneralHealth(n)
    if float(n)<=0 then return end
    local share=float(n/#self.rows)
    for i=1,#self.rows do self.rows[i]:ReduceHealth(float(share/bodyType.getDamageModifyer(i-1))) end
end
function preview:RestoreToFullHealth()
    self.moisture,self.wetness=nil,nil
    for i=1,#self.rows do self.rows[i]:RestoreToFullHealth() end
    self.infected,self.fake,self.health=false,false,100
    self.risk,self.cold,self.strength,self.started,self.duration=0,false,0,-1,-1
    self.recent[4],self.recent[5]=0,0
    if self.regulator then self.regulator:reset() end
end
function preview:AddDamage(t,n) self:getBodyPart(t):AddDamage(n) end
preview.addStiffness=damage.addStiffness
function preview:increaseBodyWetness(n)
    local delta=float(n)
    for i=1,#self.rows do
        local part=self.rows[i]
        part:setWetness(part:getWetness()+delta)
    end
end
function preview:decreaseBodyWetness(n) self:increaseBodyWetness(-float(n)) end
local function rainExposure(actor)
    local sq=actor:getCurrentSquare()
    local outside=not sq or not sq:isInARoom() and sq.haveRoof~=true
    local car=actor.getVehicle and actor:getVehicle()
    if car and car.hasRoof and car:hasRoof(car:getSeat(actor)) then outside=false end
    local climate=getClimateManager()
    local raining=climate:isRaining()
    local amount,modifier=0,0
    if car and raining and car.getPartById then
        local front=car:getPartById('Windshield')
        local window=front and front:getWindow()
        if window and window:isDestroyed() then
local value=climate:getRainIntensity()^2*car:getCurrentSpeedKmHour()/50
amount=value<0.1 and 0 or math.min(1,value)
modifier=3*amount
        end
    end
    if outside and actor.getBed and (actor:isAsleep() or actor:isSitOnGround()
        or actor.isSittingOnFurniture and actor:isSittingOnFurniture() or actor.isResting and actor:isResting()) then
        local bed=actor:getBed()
        if bed and bed:getSprite() and bed:isTent() then outside=false end
    end
    if outside and raining then
        local rain=climate:getRainIntensity()
        return rain<0.1 and 0 or rain,0
    end
    local temperature=climate:getAirTemperatureForCharacter(actor)
    return amount,math.max(0,0.1+math.max(0,temperature-5)/10-modifier)
end
function preview:UpdateWetness()
    check(independentBodies[self] and self.parent,'expected a character preview')
    local p=self.parent
    if p.getItemVisuals then
        if not self.moisture then self.moisture=newWetness(p,self) end
        self.moisture:updateWetness(rainExposure(p))
        if isServer() and api.isPreviewPlayer(p) and p:getBodyDamage()==self then
local sync=p:getClothingWetnessSync()
if sync then sync:update() end
        end
    end
    -- The detached profile may borrow the parent's initial reading once.
    -- Wetness is merged back into preview parts only.
    local previous=self.wetness or p:getStats():get(CharacterStat.WETNESS)
    local mean=0
    for _,part in ipairs(self.rows) do mean=float(mean+part:getWetness()) end
    mean=float(mean/#self.rows)
    self.wetness=float(mean+float((previous-mean)*0.1))
    for _,part in ipairs(self.rows) do part:setWetness(self.wetness) end
    local risk=self.regulator and self.regulator:getCatchAColdDelta() or 0
    if risk>0.1 and not self.cold then
        if p:hasTrait(CharacterTrait.PRONE_TO_ILLNESS) then risk=float(risk*1.7) end
        if p:hasTrait(CharacterTrait.RESILIENT) then risk=float(risk*0.45) end
        if p:hasTrait(CharacterTrait.OUTDOORSMAN) then risk=float(risk*0.25) end
        self:setCatchACold(self.risk+float(float(0.003*risk)*getGameTime():getMultiplier()))
        if self.risk>=100 then
self:setCatchACold(0)
self:setHasACold(true)
self:setColdStrength(20)
self:setTimeToSneezeOrCough(0)
        end
    end
    if risk<=0.1 then self:setCatchACold(math.max(0,self.risk-float(0.175))) end
end
function preview:SetBitten(t,v,infection) self:getBodyPart(t):SetBitten(v,infection) end
function preview:SetScratched(t,v) self:getBodyPart(t):setScratched(v,false) end
function preview:SetCut(t,v) self:getBodyPart(t):setCut(v,false) end
function preview:SetWounded(t,v) self:getBodyPart(t):setDeepWounded(v) end
local roll=ZombRand
function preview:setScratchedWindow()
    local index=roll(bodyType.ToIndex(bodyType.Hand_L),bodyType.ToIndex(bodyType.ForeArm_R)+1)
    local row=self:getBodyPart(index)
    row:AddDamage(10)
    row:SetScratchedWindow(true)
    return row
end
function preview:AddRandomDamage()
    local part=self.rows[roll(#self.rows)+1]
    local category=roll(4)
    if category<2 then
        if category==0 then part:generateDeepWound() else part:generateDeepShardWound() end
        if roll(4)==0 then part:setInfectedWound(true) end
    elseif category==2 then part:setFractureTime(roll(30,50))
    else part:setBurnTime(roll(30,50)) end
end
function preview:SetBleeding(t,v) self:getBodyPart(t):setBleeding(v) end
function preview:SetBleedingStemmed(t,v) self:getBodyPart(t):SetBleedingStemmed(v) end
function preview:SetCauterized(t,v) self:getBodyPart(t):SetCauterized(v) end
function preview:SetBandaged(t,v,n,clean,name) self:getBodyPart(t):setBandaged(v,n,clean,name) end
function preview:DisableFakeInfection(t) self:getBodyPart(t):DisableFakeInfection() end
function preview:UseBandageOnMostNeededPart()
    local best,priority=nil,0
    for i=1,#self.rows do
        local p=self.rows[i]
        if not p:bandaged() then
local score=100*p[4]+50*p[7]+50*p[3]
if score>priority then best,priority=p,score end
        end
    end
    if not best then return false end
    best:setBandaged(true,10)
    return true
end
local function setter(field,convert)
    return function(self,value) self[field]=convert(value) end
end
local function property(name,field,convert)
    preview[name]=function(self) return self[field] end
    preview['set'..string.sub(name,string.sub(name,1,2)=='is' and 3 or 4)]=setter(field,convert)
end
property('getDamageModCount','cooldown',integer)
preview.setInfected=setter('infected',boolean)
preview.setInfectionTime=setter('started',float)
preview.setInfectionMortalityDuration=setter('duration',float)
preview.setOverallBodyHealth=setter('health',float)
preview.setHealthFromFood=setter('fedHealing',float)
preview.setStandardHealthFromFoodTime=setter('fedPeriod',integer)
preview.setHealthFromFoodTimer=setter('fed',float)
property('isIsOnFire','burning',boolean)
property('isBurntToDeath','burnt',boolean)
preview.setCatchACold=setter('risk',float)
preview.setHasACold=setter('cold',boolean)
preview.setColdStrength=setter('strength',float)
preview.setColdProgressionRate=setter('coldProgress',float)
preview.setTimeToSneezeOrCough=setter('sneeze',float)
preview.setOldNumZombiesVisible=setter('oldVisible',integer)
property('getCurrentNumZombiesVisible','currentVisible',integer)
property('getRemotePainLevel','remotePain',integer)
property('getWasDraggingCorpse','dragging',boolean)
function preview:UpdateDraggingCorpse()
    local dragging=self.parent.isDraggingCorpse and self.parent:isDraggingCorpse() or false
    self.startedDraggingCorpse=dragging~=self:getWasDraggingCorpse() and dragging
    self:setWasDraggingCorpse(dragging)
end
local function owner(body)
    local actor=actors[body]
    if actor and actor==body.parent then return actor end
end
for _,key in ipairs({'IncreasePanic','IncreasePanicFloat','ReducePanic','UpdatePanicState'}) do
    local run=damage[key]
    preview[key]=function(self,...)
        if owner(self) then run(self,...) end
    end
end
local sleepDiscomfort={badBed=0.3,badBedPillow=0.2,floor=0.5,floorPillow=0.4}
function preview:UpdateDiscomfort()
    local actor=owner(self)
    if not actor then return end
    local stats,stat=actor:getStats(),CharacterStat
    local ticks=getGameTime():getMultiplier()
    local mod=actor:isAsleep() and sleepDiscomfort[actor:getBedType()] or 0
    mod=float(mod+actor:getClothingDiscomfortModifier())
    if self:getWasDraggingCorpse() then mod=float(mod+float(0.3)) end
    for _,key in ipairs({MoodleType.HYPOTHERMIA,MoodleType.HYPERTHERMIA,MoodleType.WET}) do
        mod=float(mod+float(float(0.1)*levelOf(actor,self,key)))
    end
    if actor.getVehicleDiscomfortModifier then mod=float(mod+actor:getVehicleDiscomfortModifier()) end
    mod=float(mod*float(1-float(0.5*float(stats:get(stat.INTOXICATION)/100))))
    local target=float(math.min(1,math.max(0,mod))*100)
    local current=stats:get(stat.DISCOMFORT)
    local step=float(float(0.005)*ticks)
    if target>current then step=float(step*float(0.025)) end
    if actor:isAsleep() or math.abs(float(current-target))<step then stats:set(stat.DISCOMFORT,target)
    else stats:set(stat.DISCOMFORT,float(current+float(float(target-current)*step))) end
    if levelOf(actor,self,MoodleType.UNCOMFORTABLE)>=1 and not stats:isAtMaximum(stat.STRESS) then
        local malus=mod>1 and float(3+float(float(mod-1)*9)) or 3
        stats:add(stat.STRESS,float(0.00000013*float(stats:get(stat.DISCOMFORT)*malus)*ticks))
    end
end
local decayOption=getSandboxOptions():getOptionByName('DecayingCorpseHealthImpact')
function preview:UpdateIllness()
    local actor=owner(self)
    if not actor then return end
    local stats,stat=actor:getStats(),CharacterStat
    local ticks=getGameTime():getMultiplier()
    local rate=decayOption and decayOption:getValue()==1 and 0 or self:GetBaseCorpseSickness()
    if rate>0 then
        local defense=actor.getCorpseSicknessDefense and actor:getCorpseSicknessDefense(rate,true) or 0
        if defense>0 then rate=float(rate*math.max(0,float(1-float(defense/100)))) end
        if actor:hasTrait(CharacterTrait.RESILIENT) then rate=float(rate*0.75)
        elseif actor:hasTrait(CharacterTrait.PRONE_TO_ILLNESS) then rate=float(rate*1.25) end
        if rate>0 then
stats:add(stat.FOOD_SICKNESS,float(rate*ticks))
actor:setCorpseSicknessRate(rate)
return
        end
    end
    actor:setCorpseSicknessRate(0)
    if stats:isAtMinimum(stat.POISON) and stats:isAboveMinimum(stat.FOOD_SICKNESS) then
        stats:remove(stat.FOOD_SICKNESS,float(0.0015*ticks))
    end
end
preview.setColdDamageStage=setter('coldDamage',float)
preview.setReduceFakeInfection=setter('recovering',boolean)
preview.setPainReduction=setter('painReduction',float)
preview.setColdReduction=setter('coldReduction',float)
property('getMildColdSneezeTimerMin','timer0',integer)
property('getMildColdSneezeTimerMax','timer1',integer)
property('getColdSneezeTimerMin','timer2',integer)
property('getColdSneezeTimerMax','timer3',integer)
property('getNastyColdSneezeTimerMin','timer4',integer)
property('getNastyColdSneezeTimerMax','timer5',integer)
property('getSneezeCoughDelay','timer6',integer)
local function rate(index)
    return function(self,value) self.recovery[index]=float(value) end
end
preview.setStandardHealthAddition=rate(1)
preview.setReducedHealthAddition=rate(2)
preview.setSeverlyReducedHealthAddition=rate(3)
preview.setSleepingHealthAddition=rate(4)
preview.setHealthReductionFromSevereBadMoodles=rate(5)
preview.setInfectionGrowthRate=rate(6)
preview.setPanicIncreaseValue=rate(7)
preview.setPanicReductionValue=rate(8)
preview.setBoredomDecreaseFromReading=rate(10)
preview.setInitialThumpPain=rate(12)
preview.setInitialScratchPain=rate(13)
preview.setInitialBitePain=rate(14)
preview.setInitialWoundPain=rate(15)
preview.setContinualPainIncrease=rate(16)
preview.setPainReductionFromMeds=rate(17)
preview.setStandardPainReductionWhenWell=rate(18)
preview.setDrunkIncreaseValue=rate(19)
preview.setDrunkReductionValue=rate(20)
function preview:setSneezeCoughActive(n) self.recent[4]=integer(n) end
function preview:setSneezeCoughTime(n) self.recent[5]=integer(n) end
function preview:getColdStrength() return self.cold and self.strength or 0 end
local function coldLevel(self)
    local m=MoodleStat.HAS_A_COLD
    local value=self:getColdStrength()
    if value>m:getMaximumThreshold() then return 4 end
    if value>m:getHighestThreshold() then return 3 end
    if value>m:getModerateThreshold() then return 2 end
    if value>m:getLowestThreshold() then return 1 end
    return 0
end
local function interval(low,high) return low+(high>low and ZombRand(high-low) or 0) end
local function tissue(item)
    if not item then return false end
    local name=item:getType()
    return name=='Tissue' or name=='ToiletPaper' or item:hasTag(ItemTag.MUFFLE_SNEEZE)
end
function preview:TriggerSneezeCough()
    if self:getSneezeCoughActive()>0 then return end
    local p=self.parent
    local level=coldLevel(self)
    local smoker=level==0 and p:hasTrait(CharacterTrait.SMOKER)
    local sneeze=ZombRand(100)>50 and not smoker or level==2
    self:setSneezeCoughActive(sneeze and 1 or 2)
    self:setSneezeCoughTime(self:getSneezeCoughDelay())
    if level==4 then self:setTimeToSneezeOrCough(interval(self.timer4,self.timer5))
    elseif level==3 then self:setTimeToSneezeOrCough(interval(self.timer2,self.timer3))
    elseif level==2 then self:setTimeToSneezeOrCough(interval(self.timer0,self.timer1))
    elseif smoker then self:setTimeToSneezeOrCough(interval(self:getSmokerSneezeTimerMin(),self:getSmokerSneezeTimerMax())) end
    -- Keep the hypothetical consumption local to this body. The native
    -- symptom transaction is the only owner of real uses and sound events.
    local item=p.getPrimaryHandItem and p:getPrimaryHandItem()
    if not tissue(item) then item=p.getSecondaryHandItem and p:getSecondaryHandItem() end
    if tissue(item) then
        self.remaining=self.remaining or attach({},{__mode='k'})
        local uses=self.remaining[item] or item:getCurrentUses()
        if uses and uses>0 then
self.remaining[item]=uses-1
self:setSneezeCoughActive(self:getSneezeCoughActive()+2)
        end
    end
end
function preview:UpdateCold()
    local p=self.parent
    local illness=self.cold
    if illness then
        local square=p:getCurrentSquare()
        local stats=p:getStats()
        local wet=self.wetness or stats:get(CharacterStat.WETNESS)
        local recovering=square and square:isInARoom() and wet<=MoodleStat.WET:getLowestThreshold()
and levelOf(p,self,MoodleType.HYPOTHERMIA)<1 and stats:get(CharacterStat.FATIGUE)<=0.5
and stats:get(CharacterStat.HUNGER)<=0.25 and stats:get(CharacterStat.THIRST)<=0.25
        local ticks=getGameTime():getMultiplier()
        if self.coldReduction>0 then
recovering=true
self:setColdReduction(math.max(0,self.coldReduction-float(0.005*ticks)))
        end
        local rate=1
        if p:hasTrait(CharacterTrait.PRONE_TO_ILLNESS) then rate=recovering and 0.5 or 1.2 end
        if p:hasTrait(CharacterTrait.RESILIENT) then rate=recovering and 1.5 or 0.8 end
        local change=float(float(self:getColdProgressionRate()*float(rate))*ticks)
        if recovering then
self:setColdStrength(self.strength-change)
if self.coldReduction>0 then self:setColdStrength(self.strength-change) end
if self.strength<0 then
    self:setColdStrength(0)
    self:setHasACold(false)
    self:setCatchACold(0)
end
        else self:setColdStrength(math.min(100,self.strength+change)) end
    elseif not p:hasTrait(CharacterTrait.SMOKER) then return end
    if self:getSneezeCoughTime()>0 then
        self:setSneezeCoughTime(self:getSneezeCoughTime()-1)
        if self:getSneezeCoughTime()==0 then self:setSneezeCoughActive(0) end
    end
    if not illness and self.sneeze<0 then
        self:setTimeToSneezeOrCough(interval(self:getSmokerSneezeTimerMin(),self:getSmokerSneezeTimerMax()))
    elseif (not illness or coldLevel(self)>1) and self.sneeze>=0 and not (p.IsSpeaking and p:IsSpeaking()) then
        self:setTimeToSneezeOrCough(self.sneeze-(illness and 1 or getGameTime():getGameWorldSecondsSinceLastUpdate()))
        if self.sneeze<=0 then self:TriggerSneezeCough() end
    end
end
function preview:IsInfected(part)
    if part==nil then return self.infected end
    return self:getBodyPart(part):IsInfected()
end
function preview:IsFakeInfected(part)
    if part==nil then return self.fake end
    return self:getBodyPart(part):IsFakeInfected()
end
function preview:setIsFakeInfected(v)
    self.fake=boolean(v)
    self.rows[1]:SetFakeInfected(v)
end
preview.isInfected=preview.IsInfected
preview.isInf=preview.IsInfected
preview.setInf=preview.setInfected
preview.isIsFakeInfected=preview.IsFakeInfected
preview.IsOnFire=preview.isIsOnFire
preview.OnFire=preview.setIsOnFire
preview.WasBurntToDeath=preview.isBurntToDeath
do
    local updating=attach({},{__mode='k'})
    local function initialInfection(body,actor,stats,ticks,mode)
        local stat=CharacterStat
        if not body.infected then
for _,part in ipairs(body.rows) do
    if part:IsInfected() then
        body:setInfected(true)
        if part:IsFakeInfected() then
            part:DisableFakeInfection()
            stats:set(stat.ZOMBIE_INFECTION,stats:get(stat.ZOMBIE_FEVER))
            stats:reset(stat.ZOMBIE_FEVER)
            body:setIsFakeInfected(false)
            body:setReduceFakeInfection(false)
        end
    end
end
        end
        if body.infected and body.started<0 and mode~=7 then
body:setInfectionTime(body:getCurrentTimeForInfection())
body:setInfectionMortalityDuration(body:pickMortalityDuration())
        end
        if not body.infected and not body.fake then
for _,part in ipairs(body.rows) do
    if part:IsFakeInfected() then body:setIsFakeInfected(true) break end
end
        end
        if body.fake and not body.recovering and actor:getReduceInfectionPower()==0 then
stats:add(stat.ZOMBIE_FEVER,float(body:getInfectionGrowthRate()*ticks))
if stats:isAtMaximum(stat.ZOMBIE_FEVER) then body:setReduceFakeInfection(true) end
        end
    end
    local function progressInfection(body,actor,stats,mode)
        if not body.infected or mode==7 then return end
        local fraction=1
        if mode~=1 then
local now=body:getCurrentTimeForInfection()
if body.duration<0 then body:setInfectionMortalityDuration(body:pickMortalityDuration()) end
body:setInfectionTime(body.started<0 and now or math.min(now,body.started))
if body.duration>0 then fraction=math.min(1,float(float(now-body.started)/body.duration)) end
        end
        stats:set(CharacterStat.ZOMBIE_INFECTION,float(fraction*100))
        local loss=110
        if fraction<1 then
local squared=float(fraction*fraction)
local cap=float(float(1-float(squared*squared))*100)
loss=float(body.health-cap)
if loss<=0 or cap>99 then return end
        end
        body:ReduceGeneralHealth(loss)
        api.fire('OnPlayerGetDamage',actor,'INFECTION',loss)
    end
    local function fever(body,actor,stats,ticks)
        local key=CharacterStat.ZOMBIE_FEVER
        if body.health>0 then
local rate=float(body:getInfectionGrowthRate()*ticks)
if body.recovering then stats:remove(key,float(rate*2)) end
local power=actor:getReduceInfectionPower()
if power>0 then
    stats:remove(key,rate)
    actor:setReduceInfectionPower(math.max(0,float(power-rate)))
end
        end
        if stats:isAtMinimum(key) then
for _,part in ipairs(body.rows) do part:SetFakeInfected(false) end
body:setIsFakeInfected(false)
body:setReduceFakeInfection(false)
stats:reset(key)
        end
    end
    local function restore(body,actor,ticks,hungry,thirst,sick)
        local amount=0
        if body.fed>0 then
amount=float(body:getHealthFromFood()*ticks)
body:setHealthFromFoodTimer(float(body.fed-ticks))
        end
        if hungry==4 or thirst==4 then return end
        local rate
        if actor:isAsleep() then rate=body:getSleepingHealthAddition()
        elseif hungry==3 or thirst==3 or sick==3 then rate=body:getSeverlyReducedHealthAddition()
        elseif hungry==2 or thirst==2 or sick==2 then rate=body:getReducedHealthAddition()
        else rate=body:getStandardHealthAddition() end
        body:AddGeneralHealth(float(amount+float(rate*ticks)))
    end
    local function vitals(body,actor,stats,ticks)
        local stat=CharacterStat
        local function level(k) return levelOf(actor,body,k) end
        local hungry,thirst,sick=level(MoodleType.HUNGRY),level(MoodleType.THIRST),level(MoodleType.SICK)
        local fed,bleeding,load=level(MoodleType.FOOD_EATEN),level(MoodleType.BLEEDING),level(MoodleType.HEAVY_LOAD)
        restore(body,actor,ticks,hungry,thirst,sick)
        local losses,total={},0
        local function lose(key,amount)
amount=float(amount)
if amount>0 then
    total=float(total+amount)
    losses[#losses+1]={key,amount}
end
        end
        local poison=stats:get(stat.POISON)
        if poison>0 then
if poison>10 and sick>=1 then
    lose('POISON',float(float(0.0035)*math.min(float(poison/10),3))*ticks)
end
stats:remove(stat.POISON,float(0.00015*fed+0.001*ticks))
local step=2+math.floor(float(stats:get(stat.POISON)/10)+0.5)
stats:add(stat.FOOD_SICKNESS,float(float(body:getInfectionGrowthRate()*step)*ticks))
        end
        local severe=body:getHealthReductionFromSevereBadMoodles()
        if hungry==4 then lose('HUNGRY',float(severe/50)*ticks) end
        if sick==4 then
local infection=stats:get(stat.ZOMBIE_INFECTION)
if stats:get(stat.FOOD_SICKNESS)>infection or body:getGeneralWoundInfectionLevel()>infection then
    lose('SICK',severe*ticks)
end
        end
        if bleeding==4 then lose('BLEEDING',severe*ticks) end
        if thirst==4 then lose('THIRST',float(severe/10)*ticks) end
        local regulator=body:getThermoregulator()
        if load>2 and not actor:isSeatedInVehicle() and not actor:isAsleep() and not actor:isSitting()
and (not regulator or regulator:getMetabolicTarget()~=Metabolics.SeatedResting:getMet())
and body.health>75 and ZombRand(10)==0 then
local cost=float(float(severe/float((5-load)/10))*ticks)
lose('HEAVYLOAD',cost)
actor:addBackMuscleStrain(float(cost/2))
        end
        body:ReduceGeneralHealth(total)
        for _,loss in ipairs(losses) do api.fire('OnPlayerGetDamage',actor,loss[1],loss[2]) end
    end
    local function pain(body,actor,stats,ticks,frame)
        local stat=CharacterStat.PAIN
        if actor:getPainEffect()>0 then
stats:remove(stat,float(float(0.023333333)*frame))
actor:setPainEffect(float(actor:getPainEffect()-frame))
        else
actor:setPainDelta(0)
local target=0
for i,part in ipairs(body.rows) do
    target=float(target+float(part:getPain()*bodyType.getPainModifyer(i-1)))
end
target=float(target-body:getPainReduction())
local current=stats:get(stat)
if target>current then stats:add(stat,float(float(target-current)/500))
else stats:set(stat,target) end
        end
        body:setPainReduction(math.max(0,float(body:getPainReduction()-float(float(0.005)*ticks))))
    end
    function preview:Update()
        local actor=owner(self)
        if not actor or updating[self] or #self.rows~=bodyType.MAX:index() then return end
        for i,part in ipairs(self.rows) do
local body,parent=api.partOwner(part)
if body~=self or parent~=actor or part.position~=i then return end
        end
        updating[self]=true
        local stats,clock=actor:getStats(),getGameTime()
        local ticks,frame=clock:getMultiplier(),clock:getThirtyFPSMultiplier()
        local previous=stats:get(CharacterStat.PAIN)
        self:UpdateDraggingCorpse()
        self:UpdateWetness()
        self:UpdateCold()
        self:UpdateBoredom()
        self:UpdateStrength()
        self:UpdatePanicState()
        self:UpdateDiscomfort()
        self:UpdateIllness()
        if self.health>0 then
local mode=mortality and mortality:getValue() or 7
initialInfection(self,actor,stats,ticks,mode)
stats:remove(CharacterStat.INTOXICATION,float(self:getDrunkReductionValue()*ticks))
vitals(self,actor,stats,ticks)
pain(self,actor,stats,ticks,frame)
progressInfection(self,actor,stats,mode)
for _,part in ipairs(self.rows) do
    if api.partOwner(part)==self then part:DamageUpdate() end
end
self:calculateOverallHealth()
if self.health<=0 then
    self:setBurntToDeath(self.burning)
    if self.burning then for _,part in ipairs(self.rows) do part:SetHealth(ZombRand(90)) end end
end
fever(self,actor,stats,ticks)
        end
        if previous==stats:get(CharacterStat.PAIN) then stats:remove(CharacterStat.PAIN,float(0.25*frame)) end
        updating[self]=nil
    end
end
BodyDamage.InfectionLevelToZombify=float(0.001)
function BodyDamage.new(parent)
    local self=attach({
        parent=parent,recovery={},prior={},recent={0,0,0,0,0},oldVisible=0,
        fed=0,baseExposure=0,fedHealing=healing,fedPeriod=period,coldProgress=progression,
        sneeze=-1,recovering=false,painReduction=0,coldReduction=0,coldDamage=0,
        cooldown=60,burning=false,burnt=false,currentVisible=0,remotePain=0,dragging=false,
        timer0=600,timer1=800,timer2=300,timer3=600,timer4=200,timer5=300,timer6=25
    },previewMT)
    for i=1,#defaults do self.recovery[i]=defaults[i] end
    for i=1,bodyType.MAX:index() do self.prior[i]=0 end
    local source=parent and parent.getBodyDamage and parent:getBodyDamage()
    if api.isPreviewPlayer(parent) or source and source:getThermoregulator() then self.regulator=newThermal(self) end
    linkParts(self,emptyParts(parent))
    self:RestoreToFullHealth()
    self:setBodyPartsLastState()
    independentBodies[self]=true
    if isActor(parent) then actors[self]=parent end
    return self
end
"#;

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let player = lua.globals().raw_get::<Function>("getPlayerByOnlineID")?;
    let damage = api.raw_get::<Table>("damageMethods")?;
    let factors = lua.create_table()?;
    for row in survival::Simulation::part_modifiers() {
        factors.raw_push(lua.create_sequence_from(row)?)?;
    }
    let (attach, methods) = lua
        .load(METHODS)
        .set_mode(ChunkMode::Text)
        .call::<(Function, Table)>((player, factors, damage.clone()))?;
    api.raw_set("parts", attach)?;
    let make = lua.create_function(|_, index: usize| {
        let (scale, [a, b, c, d]) = survival::Simulation::detached_part(index).ok_or_else(bad)?;
        Ok((scale, a, b, c, d))
    })?;
    let metrics = lua.create_function(|_, (row, scale, severity): (Table, f32, i32)| {
        let mut fields = [0.; 42];
        for tag in [2usize, 3, 4, 7, 8, 9, 13, 14, 16, 18, 19, 20, 21, 23, 28, 30, 31, 32, 39, 40, 41] {
            let n = row.raw_get::<Option<f32>>(tag)?.unwrap_or_default();
            if !n.is_finite() {
                return Err(bad());
            }
            fields[tag] = n;
        }
        Ok(survival::Simulation::injury_metrics(&fields, scale, severity))
    })?;
    let float = lua.create_function(|_, n: f32| n.is_finite().then_some(n).ok_or_else(bad))?;
    lua.load(DETACHED).set_mode(ChunkMode::Text)
        .call::<()>((methods.clone(), make, metrics, float.clone(), api.clone()))?;
    temperature::install(lua, api, damage.clone(), methods)?;
    let (rates, healing, period, progression) = survival::Simulation::detached_recovery();
    lua.load(DAMAGE_RECORD).set_mode(ChunkMode::Text).call::<()>((
        damage, float, lua.create_sequence_from(rates)?, healing, period, progression,
        api.raw_get::<Table>("independentBodies")?,
        api.raw_get::<Function>("newPreviewWetness")?,
        api.raw_get::<Function>("previewPill")?,
        api.clone(),
        api.raw_get::<Function>("previewMoodleLevel")?,
        lua.create_function(|_, (h, t, s, i, b): (u8, u8, u8, u8, u8)| {
            Ok(survival::Simulation::strength_loss(h, t, s, i, b))
        })?,
    ))
}

pub(super) fn expose(
    engine: &Engine,
    id: Identity,
    survival: &survival::Simulation,
    body: &[u8],
) -> mlua::Result<()> {
    let rows = engine.lua.create_table()?;
    for part in survival.part_views(id.owner, body).ok_or_else(bad)? {
        let row = engine.lua.create_table()?;
        for (tag, value) in part.fields {
            row.raw_set(tag, value)?;
        }
        row.raw_set("dressing", part.dressing)?;
        row.raw_set("splint", part.splint)?;
        row.raw_set("injured", part.injured)?;
        row.raw_set("pain", part.pain)?;
        row.raw_set("scale", part.scale)?;
        row.raw_set("need", part.dressing_need)?;
        rows.raw_push(row)?;
    }
    let previous = survival.part_history(id.owner).ok_or_else(bad)?;
    let d = engine
        .api
        .raw_get::<Function>("parts")?
        .call::<Table>((id.online(), rows, engine.lua.create_sequence_from(previous)?))?;
    let v = survival.symptoms(id.owner, body).ok_or_else(bad)?;
    d.raw_set("started", v.infection_start)?;
    d.raw_set("duration", v.duration)?;
    d.raw_set("recovering", v.recovering)?;
    d.raw_set("apparent", v.apparent)?;
    d.raw_set("risk", v.risk)?;
    d.raw_set("coldReduction", v.cold_reduction)?;
    d.raw_set("painReduction", v.pain_reduction)?;
    d.raw_set("coldDamage", v.cold_damage)?;
    temperature::expose(engine, id, survival, d)
}
