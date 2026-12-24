//! Bind only the ordered stock character stats. All values are snapshots
//! of the authoritative admission, independent of the Lua table lifetime.
mod effects;
mod identity;
mod metabolics;
mod moodles;
mod progress;
mod recovery;
mod records;
mod resource;
mod weight;
use super::*;

const METHODS: &str = r#"
local playerById, withdrawal, coldSettings, drain, float, decimal, classifyWeight, corpseRate, seated, fedTime, spoiledRisk, dietStep, shouldReanimate = ...
local fire,clock=triggerEvent,getGameTime()
local check,kind,lower,upper=assert,type,math.min,math.max
local current,pending,overflow={},{},false
local staged={crafts={},training={},lines={},paper={}}
local sessions=setmetatable({},{__mode='k'})
local detached=setmetatable({},{__mode='k'})
-- Merge the private bridge queue before each character edit. Preserve the
-- command bound across all flushes and reject stale views after each publish.
local function push(row)
    overflow=overflow or #pending>=32
    check(not overflow,'too many outgoing commands')
    pending[#pending+1]=row
end
local function collect()
    local before=drain()
    for i=1,#before do push(before[i]) end
end
local function excludeBook()
    collect()
    local row=pending[#pending]
    check(row and row.skill)
    row.excludeBook=true
end
local function stageRecords(view,field,snapshot)
    local id=check(current[view],'stale character view')
    local records=staged[field]
    if records[id] then
        check(records[id]==snapshot,'stale player records')
        return
    end
    collect()
    push({recipient=id,[field]=snapshot})
    records[id]=snapshot
end
local function finish()
    collect()
    check(not overflow,'too many outgoing commands')
    local result=pending
    for i=1,#result do
        local row=result[i]
        if row.crafts then row.crafts=row.crafts() end
        if row.training then row.training=row.training() end
    if row.lines then row.lines=row.lines() end
    if row.paper then row.paper=row.paper() end
    end
    pending,current,staged={},{},{crafts={},training={},lines={},paper={}}
    return result
end
local function write(view,field,position,value)
    local id=check(current[view],'stale character view')
    collect()
    push({recipient=id,[field]=position-1,value=value})
end
local floor=math.floor
local function study(id,books)
    local p=playerById(id)
    local xp,session=p:getXp(),p:getNutrition()
    local read,prior={},p.getAlreadyReadPages
    function p:getAlreadyReadPages(name)
        return read[name] or prior(self,name)
    end
    function p:setAlreadyReadPages(name,pages)
        if pages%1~=0 or pages<0 or pages==self:getAlreadyReadPages(name) then return end
        for i=1,#books do
local b=books[i]
if b[2]==name and pages<=b[6] then
    write(session,'bookmark',1,{b[1],name,pages})
    read[name]=pages
    return
end
        end
    end
    function xp:addXpMultiplier(skill,amount,low,high)
        local key=PerkFactory.getPerk(skill)
        if not key then return end
        local name=key:getId()
        local value=float(amount)
        if value<=self:getMultiplier(key) then return end
        for i=1,#books do
local b=books[i]
if b[3]==name and b[4]==low and b[5]==high then
    local pages=read[b[2]] or b[6]
    local max=float(float(b[8]*floor(pages*10/b[7]))/10)
    if value<=max then
        write(session,'study',1,{b[1],name,value,low,high})
        local boosts=self:getMultiplierMap()
        if not boosts.values[name] then boosts.count=boosts.count+1 end
        boosts.values[name]={multiplier=value,minLevel=low,maxLevel=high}
        return
    end
end
        end
    end
end
local index, names, tokens = {}, {}, {}
local attributes = {}
local attributeMT={__index=attributes,__metatable=false,
    __tostring=function(key) return attributes.toString(key) end}
local function define(symbol,id,lo,hi,initial)
    local key = setmetatable({},attributeMT)
    tokens[#tokens+1] = key
    index[key] = {#tokens,id,lo,hi,initial}
    names[id] = key
    if symbol then CharacterStat[symbol] = key end
    return key
end
CharacterStat = {}
local zeroOne = function(symbol,id) define(symbol,id,0,1,0) end
local percent = function(symbol,id) define(symbol,id,0,100,0) end
zeroOne('ANGER','Anger')
percent('BOREDOM','Boredom')
percent('DISCOMFORT','Discomfort')
define('ENDURANCE','Endurance',0,1,1)
zeroOne('FATIGUE','Fatigue')
define('FITNESS','Fitness',-1,1,0)
percent('FOOD_SICKNESS','FoodSickness')
zeroOne('HUNGER','Hunger')
zeroOne('IDLENESS','Idleness')
percent('INTOXICATION','Intoxication')
define('MORALE','Morale',0,1,1)
define('NICOTINE_WITHDRAWAL','NicotineWithdrawal',0,withdrawal,0)
percent('PAIN','Pain')
percent('PANIC','Panic')
percent('POISON','Poison')
define('SANITY','Sanity',0,1,1)
zeroOne('SICKNESS','Sickness')
zeroOne('STRESS','Stress')
define('TEMPERATURE','Temperature',20,40,37)
zeroOne('THIRST','Thirst')
percent('UNHAPPINESS','Unhappiness')
percent('WETNESS','Wetness')
percent('ZOMBIE_FEVER','ZombieFever')
percent('ZOMBIE_INFECTION','ZombieInfection')
local ordered=#tokens
CharacterStat.ORDERED_STATS={}
for i=1,ordered do CharacterStat.ORDERED_STATS[i]=tokens[i] end
function CharacterStat.register(id,lo,hi,initial)
    check(kind(id)=='string')
    if names[id] then return names[id] end
    return define(nil,id,float(lo),float(hi),float(initial))
end
function CharacterStat.getById(id) return names[id] end
CharacterStat.REGISTRY={
    get=function(_,id) return names[id] end,
    containsKey=function(_,id) return names[id]~=nil end,
    size=function() return #tokens end,
    values=function()
        local list={}
        for i=1,#tokens do list[i]=tokens[i] end
        function list:get(i) return self[i+1] end
        function list:size() return #self end
        return list
    end
}
function attributes:getId() return index[self][2] end
function attributes:getMinimumValue() return index[self][3] end
function attributes:getMaximumValue() return index[self][4] end
function attributes:getDefaultValue() return index[self][5] end
function attributes:clamp(n)
    local bounds = index[self]
    if n < bounds[3] then return bounds[3] end
    if n > bounds[4] then return bounds[4] end
    return n
end
function attributes:isAtMinimum(n) return n <= index[self][3] end
function attributes:isAtMaximum(n) return n >= index[self][4] end
function attributes:toString()
    local d=index[self]
    return "CharacterStat{id='"..d[2].."', min="..decimal(d[3])..
        ", max="..decimal(d[4])..", default="..decimal(d[5]).."}"
end

local stats, food, damage = {}, {}, {}
local function runtime(view)
    if detached[view] then return detached[view] end
    local p=playerById(check(current[view],'stale character view'))
    return sessions[p]
end
function stats:get(key)
    local d=index[key]
    local value=self.values[d[1]]
    return value or d[5]
end
function stats:set(key,value)
    local d=index[key]
    local nextValue=attributes.clamp(key,float(value))
    local changed=nextValue~=stats.get(self,key)
    local i=d[1]
    if i<=ordered and not detached[self] then
        if changed then write(self,'stat',i,nextValue) end
    elseif i>ordered then
        -- Custom stats are runtime-only, outside the fixed profile and packet order.
        runtime(self).extra[i]=nextValue
    end
    self.values[i]=nextValue
    if i==12 or i==18 then self.stress=stats.getNicotineStress(self) end
    return changed
end
function stats:add(key,amount) return stats.set(self,key,stats.get(self,key)+float(amount)) end
function stats:remove(key,amount) return stats.add(self,key,-amount) end
function stats:reset(key) return stats.set(self,key,index[key][5]) end
function stats:resetStats()
    for i=1,#tokens do stats.reset(self,tokens[i]) end
end
-- Both stream variants use ordered big-endian floats. The caller owns the
-- stream and position. Unrecognized single-field updates consume no bytes.
function stats:load(input,worldVersion)
    local read=worldVersion~=nil and input.getFloat or input.readFloat or input.getFloat
    local incoming={}
    for i=1,ordered do incoming[i]=float(read(input)) end
    for i=1,ordered do stats.set(self,tokens[i],incoming[i]) end
end
function stats:save(output)
    local put=output.putFloat or output.writeFloat
    for i=1,ordered do put(output,stats.get(self,tokens[i])) end
end
function stats:parse(buffer,field)
    if field>=0 and field<ordered and field%1==0 then
        stats.set(self,tokens[field+1],buffer:getFloat())
    end
end
function stats:write(buffer,field)
    if field>=0 and field<ordered and field%1==0 then
        buffer:putFloat(stats.get(self,tokens[field+1]))
    end
end
function stats:toString()
    local lines={'Stats{\n'}
    for i,key in ipairs(tokens) do
        if self.values[i] then
lines[#lines+1]='  '..index[key][2]..' = '..decimal(self.values[i])..'\n'
        end
    end
    lines[#lines+1]='}'
    return table.concat(lines)
end
function stats:getEnduranceWarning() return 0.5 end
function stats:getEnduranceDangerWarning() return 0.25 end
function stats:isEnduranceRecharging() return false end
function stats:getLastEndurance() return self.recent[3] end
function stats:getNumVisibleZombies() return self.recent[1] end
stats.getVisibleZombies = stats.getNumVisibleZombies
function stats:getNumVeryCloseZombies() return self.recent[2] end
function stats:getNumChasingZombies() return self.recent[6] end
-- The host takes the next sight sample from the admitted generation. An
-- addon may change the local counters without creating new encounters.
function stats:setNumVisibleZombies(count) self.recent[1]=count end
function stats:setLastNumberChasingZombies(count) self.recent[6]=count end
function stats:setLastEndurance(value) self.recent[3]=float(value) end
function stats:isTripping() return self.tripping end
function stats:setTripping(active)
    check(kind(active)=='boolean')
    runtime(self).tripping=active
    self.tripping=active
end
function stats:getTrippingRotAngle() return self.angle end
function stats:setTrippingRotAngle(angle)
    local n=float(angle)
    runtime(self).angle=n
    self.angle=n
end
function stats:addTrippingRotAngle(delta) stats.setTrippingRotAngle(self,self.angle+float(delta)) end
function stats:getNicotineStress()
    return attributes.clamp(names.Stress,float(stats.get(self,names.Stress)+stats.get(self,names.NicotineWithdrawal)))
end
function stats:isAtMinimum(key) return key:isAtMinimum(self:get(key)) end
function stats:isAtMaximum(key) return key:isAtMaximum(self:get(key)) end
function stats:isAboveMinimum(key) return not self:isAtMinimum(key) end
local independentFood=setmetatable({},{__mode='k'})
function food:getCalories() return self[1] end
function food:getProteins() return self[2] end
function food:getLipids() return self[3] end
function food:getCarbohydrates() return self[4] end
function food:getWeight() return self.weight end
function food:setWeight(kg)
    check(kind(kg)=='number' and kg<=1000 and kg>-math.huge,'invalid weight')
    if independentFood[self] then self.weight=upper(35,kg) return end
    write(self,'weight',1,kg)
    if kg<35 then
        self.weight=35
        local p=playerById(current[self])
        local damage=p:getBodyDamage():getHealthReductionFromSevereBadMoodles()
        fire('OnPlayerGetDamage',p,'LOWWEIGHT',float(damage*clock:getMultiplier()))
    else
        self.weight=kg
    end
end
function food:applyTraitFromWeight()
    local record=independentFood[self]
    if record then
        record.category=classifyWeight(self.weight) or false
        return
    end
    write(self,'weightTraits',1,true)
    self:refreshWeightTraits(classifyWeight(self.weight))
end
local function setTrend(i)
    return function(self,value)
        check(kind(value)=='boolean')
        if self.weightFlags[i]~=value then
if not independentFood[self] then write(self,'trend',i,value) end
self.weightFlags[i]=value
        end
    end
end
food.setIncWeight=setTrend(1)
food.setIncWeightLot=setTrend(2)
food.setDecWeight=setTrend(3)
function food:save(output)
    for i=1,4 do output:putFloat(self[i]) end
    output:putFloat(float(self.weight))
end
function food:load(input)
    local cal,protein,lipids,carbs,kg=input:getFloat(),input:getFloat(),input:getFloat(),input:getFloat(),input:getFloat()
    self:setCalories(cal)
    self:setProteins(protein)
    self:setLipids(lipids)
    self:setCarbohydrates(carbs)
    self:setWeight(float(kg))
end
local function nutrient(i,lo,hi)
    return function(self,amount)
        local value=lower(hi,upper(lo,float(amount)))
        if not independentFood[self] and self[i]~=value then write(self,'nutrient',i,value) end
        self[i]=value
    end
end
food.setCalories=nutrient(1,-2200,3700)
food.setProteins=nutrient(2,-500,1000)
food.setLipids=nutrient(3,-500,1000)
food.setCarbohydrates=nutrient(4,-500,1000)
do
    local record=setmetatable({},{__index=food})
    local mt={__index=record,__metatable=false}
    local weights={
        {'emaciated','EMACIATED',50},{'very underweight','VERY_UNDERWEIGHT',60},
        {'underweight','UNDERWEIGHT',70},{'overweight','OVERWEIGHT',95},{'obese','OBESE',105}
    }
    local function has(self,i)
        local state=independentFood[self]
        if state.category~=nil then return state.category==weights[i][1] end
        return state.parent~=nil and state.parent:hasTrait(CharacterTrait[weights[i][2]])
    end
    function record:applyWeightFromTraits()
        for i=1,#weights do if has(self,i) then self:setWeight(weights[i][3]) end end
    end
    function record:characterHaveWeightTrouble() return has(self,1) or has(self,5) or has(self,2) or has(self,4) end
    function record:canAddFitnessXp()
        local p=independentFood[self].parent
        local level=p and p:getPerkLevel('Fitness') or 0
        if level>=9 and self:characterHaveWeightTrouble() then return false end
        return level<6 or not (has(self,1) or has(self,5) or has(self,2))
    end
    function record:isIncWeight() return self.weightFlags[1] end
    function record:isIncWeightLot() return self.weightFlags[2] end
    function record:isDecWeight() return self.weightFlags[3] end
    function record:update()
        local state=independentFood[self]
        local p=state.parent
        local option=getSandboxOptions():getOptionByName('Nutrition')
        if not p or not option or not option:getValue() or (p.isDead and p:isDead()) then return end
        local damage=p:getBodyDamage()
        local reg=damage and damage:getThermoregulator()
        local energy=reg and reg:getEnergyMultiplier() or 1
    local motion=p.isPlayerMoving and p:isPlayerMoving() and (p:IsRunning() and 2 or p:isSprinting() and 3 or 1) or 0
        local actions=p.getCharacterActions and p:getCharacterActions()
        local action=actions and not actions:isEmpty() and actions:get(0).caloriesModifier or 1
        local kg,up,fast,down=dietStep(self,clock:getGameWorldSecondsSinceLastUpdate(),motion,
p:isAsleep(),action,energy,p:hasTrait(CharacterTrait.WEIGHT_GAIN),p:hasTrait(CharacterTrait.WEIGHT_LOSS))
        self:setWeight(kg)
        self.weightFlags[1],self.weightFlags[2],self.weightFlags[3]=up,fast,down
        state.updates=state.updates+1
        if state.updates>=2000 then self:applyTraitFromWeight() state.updates=0 end
    end
    Nutrition={new=function(parent)
        local n=setmetatable({800,0,0,0,weight=80,weightFlags={false,false,false}},mt)
        independentFood[n]={parent=parent,updates=0}
        return n
    end}
end
function damage:getOverallBodyHealth() return self.health end
damage.getHealth = damage.getOverallBodyHealth
function damage:getHealthFromFood() return self.fedHealing end
function damage:getHealthFromFoodTimer() return self.fed end
BodyDamage={}
function BodyDamage.getSicknessFromCorpsesRate(count)
    local impact=getSandboxOptions():getOptionByName('DecayingCorpseHealthImpact')
    return corpseRate(count,impact:getValue())
end
damage.getSicknessFromCorpsesRate=function(_,count) return BodyDamage.getSicknessFromCorpsesRate(count) end
function damage:GetBaseCorpseSickness() return self.baseExposure end
function damage:getStandardHealthFromFoodTime() return self.fedPeriod end
function damage:isHasACold() return self.cold end
function damage:getColdStrength() return self.cold and self.strength or 0 end
function damage:getTimeToSneezeOrCough() return self.sneeze end
function damage:getOldNumZombiesVisible() return self.oldVisible end
function damage:setOldNumZombiesVisible(n)
    check(n%1==0 and n>=-2147483648 and n<=2147483647,'invalid old sight count')
    self.oldVisible=n
end
function damage:getSneezeCoughActive() return self.recent[4] end
damage.IsSneezingCoughing = damage.getSneezeCoughActive
function damage:getSneezeCoughTime() return self.recent[5] end
function damage:getColdProgressionRate() return self.coldProgress end
function damage:getParentChar() return self.parent end
function damage:changePart(part,tag,n)
    local slot=part.position
    check(self:getBodyParts()[slot]==part and (tag==0 or tag==41),'stale body part')
    local value=math.min(100,math.max(0,float(n)))
    if value~=(part[tag] or 0) then
        write(self,tag==0 and 'partWater' or 'partStrain',slot,value)
        part[tag]=value
    end
end
local function wetBody(self,delta)
    local amount=float(delta)
    local s=self.parent:getStats()
    check(current[s] and current[s]==current[self],'stale body damage')
    local rows=self:getBodyParts()
    write(self,'bodyWater',1,amount)
    for i=1,#rows do
        rows[i][0]=float(math.min(100,math.max(0,rows[i]:getWetness()+amount)))
    end
    local key=CharacterStat.WETNESS
    s.values[index[key][1]]=float(math.min(100,math.max(0,s:get(key)+amount)))
end
function damage:increaseBodyWetness(n) wetBody(self,n) end
function damage:decreaseBodyWetness(n) wetBody(self,-float(n)) end
function damage:addStiffness(target,n)
    if kind(target)=='table' and target.getType then
        check(self:getBodyPart(target:getType())==target,'body part belongs to another character')
    else
        target=self:getBodyPart(target)
    end
    target:addStiffness(n)
end
function damage:resetThermal()
    if self.regulator then write(self,'effect',20,0) end
end
function damage:raiseHeatTarget(target)
    if target==nil or not self.regulator then return end
    local n=float(kind(target)=='table' and target:getMet() or target)
    if n<0 or n<self.regulator[4] then return end
    n=lower(n,Metabolics.MAX:getMet())
    write(self,'effect',17,n)
    self.regulator[4]=n
end
function damage:getSmokerSneezeTimerMin() return coldSettings[2] end
function damage:getSmokerSneezeTimerMax() return coldSettings[3] end
local function coldTimer(slot)
    return function(d) return d.symptomTimers[slot] end,function(d,value)
        check(value%1==0 and value>=0 and value<=2147483647,'invalid symptom timer')
        write(d,'recovery',23+slot,value)
        d.symptomTimers[slot]=value
    end
end
damage.getMildColdSneezeTimerMin,damage.setMildColdSneezeTimerMin=coldTimer(1)
damage.getMildColdSneezeTimerMax,damage.setMildColdSneezeTimerMax=coldTimer(2)
damage.getColdSneezeTimerMin,damage.setColdSneezeTimerMin=coldTimer(3)
damage.getColdSneezeTimerMax,damage.setColdSneezeTimerMax=coldTimer(4)
damage.getNastyColdSneezeTimerMin,damage.setNastyColdSneezeTimerMin=coldTimer(5)
damage.getNastyColdSneezeTimerMax,damage.setNastyColdSneezeTimerMax=coldTimer(6)
damage.getSneezeCoughDelay,damage.setSneezeCoughDelay=coldTimer(7)
function damage:TriggerSneezeCough()
    if self:getSneezeCoughActive()<=0 then write(self,'effect',21,1) end
end
local function setCondition(slot,key)
    return function(d,n)
        local value=float(n)
        write(d,'effect',slot,value)
        d[key]=value
    end
end
damage.setPainReduction=setCondition(10,'painReduction')
damage.setColdReduction=setCondition(11,'coldReduction')
damage.setCatchACold=setCondition(12,'risk')
damage.setColdStrength=setCondition(13,'strength')
function damage:setHasACold(value)
    check(kind(value)=='boolean','invalid cold state')
    write(self,'effect',14,value and 1 or 0)
    self.cold=value
end
damage.setTimeToSneezeOrCough=setCondition(15,'sneeze')
damage.setHealthFromFoodTimer=setCondition(16,'fed')
local function tune(slot,key)
    return function(d,value)
        if slot==22 then
check(value%1==0 and value<=2147483647,'invalid food period')
        else
value=float(value)
        end
        check(value>=0,'invalid recovery rate')
        if slot==7 and d.parent:hasTrait(CharacterTrait.DESENSITIZED) then value=0 end
        write(d,'recovery',slot,value)
        if key then d[key]=value else d.recovery[slot]=value end
    end
end
damage.setStandardHealthAddition=tune(1)
damage.setReducedHealthAddition=tune(2)
damage.setSeverlyReducedHealthAddition=tune(3)
damage.setSleepingHealthAddition=tune(4)
damage.setHealthReductionFromSevereBadMoodles=tune(5)
damage.setInfectionGrowthRate=tune(6)
damage.setPanicIncreaseValue=tune(7)
damage.setPanicReductionValue=tune(8)
damage.setBoredomDecreaseFromReading=tune(10)
damage.setInitialThumpPain=tune(12)
damage.setInitialScratchPain=tune(13)
damage.setInitialBitePain=tune(14)
damage.setInitialWoundPain=tune(15)
damage.setContinualPainIncrease=tune(16)
damage.setPainReductionFromMeds=tune(17)
damage.setStandardPainReductionWhenWell=tune(18)
damage.setDrunkIncreaseValue=tune(19)
damage.setDrunkReductionValue=tune(20)
damage.setHealthFromFood=tune(21,'fedHealing')
damage.setStandardHealthFromFoodTime=tune(22,'fedPeriod')
damage.setColdProgressionRate=tune(23,'coldProgress')
function damage:JustTookPainMeds()
    self.parent:getStats():remove(CharacterStat.PAIN,self:getPainReductionFromMeds())
end
function damage:JustReadSomething(book)
    local s=self.parent:getStats()
    s:add(CharacterStat.BOREDOM,book:getBoredomChange())
    s:add(CharacterStat.UNHAPPINESS,book:getUnhappyChange())
end
local function drink(self,alcohol,delta)
    local player=self.parent
    player:getStats():add(CharacterStat.INTOXICATION,self:getDrunkIncreaseValue()*delta)
    player:SleepingTablet(float(.02)*alcohol)
    player:BetaAntiDepress(float(.4)*alcohol)
    player:BetaBlockers(float(.2)*alcohol)
    player:PainMeds(float(.2)*alcohol)
end
local find,lowercase=string.find,string.lower
function damage:JustDrankBooze(item,share)
    local alcohol=float(share)
    local base=item:getBaseHunger()
    if base~=0 then alcohol=float(float(item:getHungChange()*alcohol)/base)*2 end
    local delta=alcohol
    if find(lowercase(item:getName()),'beer',1,true) or item:hasTag(ItemTag.LOW_ALCOHOL) then
        delta=float(delta*.25)
    end
    local hunger=self.parent:getStats():get(CharacterStat.HUNGER)
    if hunger>float(.8) then delta=float(delta*1.25)
    elseif hunger>float(.6) then delta=float(delta*float(1.1)) end
    drink(self,alcohol,delta)
end
function damage:JustDrankBoozeFluid(amount)
    local alcohol=float(amount)
    local hunger=self.parent:getStats():get(CharacterStat.HUNGER)
    local delta=hunger>float(.8) and float(alcohol*float(1.1))
        or hunger>float(.6) and float(alcohol*1.25) or alcohol
    drink(self,alcohol,delta)
end
-- This is the post-meal body response. Inventory removal, hunger and
-- nutrition belong to the host's separate serving transaction.
function damage:JustAteFood(food,share,utensil)
    local p=self.parent
    local s=p:getStats()
    share=float(share==nil and 100 or share)
    check(share>=0,'invalid food share')
    local iron=p:hasTrait(CharacterTrait.IRON_GUT)
    local weak=p:hasTrait(CharacterTrait.WEAK_STOMACH)
    local power=food:getPoisonPower() or 0
    if power>0 then
        local raw=float(power*share)
        local dose=iron and food:getType()~='Bleach' and float(raw/2) or raw
        s:add(CharacterStat.POISON,weak and float(dose*2) or dose)
        s:add(CharacterStat.PAIN,float(raw/6))
    end
    if food.isTainted and food:isTainted() then
        s:add(CharacterStat.POISON,float(20*share))
        s:add(CharacterStat.PAIN,float(float(10*share)/6))
    end
    local treatment=food.getReduceInfectionPower and food:getReduceInfectionPower() or 0
    if treatment>0 then p:setReduceInfectionPower(treatment) end
    local function mood(key,value)
        local n=float(value*share)
        if utensil then n=float(n*(n<0 and 1.25 or 0.75)) end
        s:add(key,n)
    end
    mood(CharacterStat.BOREDOM,food:getBoredomChange())
    mood(CharacterStat.UNHAPPINESS,food:getUnhappyChange())
    if food.isAlcoholic and food:isAlcoholic() then self:JustDrankBooze(food,share) end
    local cooked=food:isCooked()
    if s:isAtMinimum(CharacterStat.HUNGER) then
        self:setHealthFromFoodTimer(fedTime(self.fed,float(food:getHungerChange()*share),cooked))
    end
    local exposed=not self:IsInfected()
    if not cooked and food:isbDangerousUncooked() then
        self:setHealthFromFoodTimer(0)
        if exposed and not food:isBurnt() and not (iron and food:hasTag(ItemTag.EGG)) then
s:add(CharacterStat.POISON,float(15*share))
        end
    end
    local age,rotten=food:getAge(),food:getOffAgeMax()
    if exposed and age>=rotten then
        local chance=spoiledRisk(age,food:getOffAge(),rotten,iron,weak)
        local scale=ZombRand(100)<chance and 5 or 2
        s:add(CharacterStat.POISON,float(float(scale*math.abs(float(food:getHungChange()*10)))*share))
    end
end
local effectSetters={}
local function walkSpeed(player,base)
    local injury=1
    local damage=player:getBodyDamage()
    for i=BodyPartType.ToIndex(BodyPartType.UpperLeg_L),BodyPartType.ToIndex(BodyPartType.Foot_R) do
        local part=damage:getBodyPart(BodyPartType.FromIndex(i))
        local fracture,splint=part:getFractureTime(),part:getSplintFactor()
        local factor=1
        if fracture>20 then
factor=fracture>50 and float(.3) or float(.4)
if splint>0 then factor=float(factor+float(splint/10)) end
        elseif fracture<20 and splint>0 then
factor=float(.8)
        end
        if factor>float(.7) and part:getDeepWoundTime()>0 then
factor=float(.7)
if part:bandaged() then factor=float(factor+float(.2)) end
        end
        injury=lower(injury,factor)
    end
    if injury~=1 then return float(base*injury) end
    local panic=player:getMoodles():getMoodleLevel(MoodleType.PANIC)
    if panic>=4 and player:hasTrait(CharacterTrait.ADRENALINE_JUNKIE) then
        return float(base*float(1+float((panic+1)/50)))
    end
    return base
end
local speedFactor={float(.95),float(.9),float(.8),float(.6)}
local function pathSpeed(p)
    local levels=p:getMoodles()
    local speed=float(p:getMoveSpeed()*float(.9))
    local coefficient=speedFactor[levels:getMoodleLevel(MoodleType.ENDURANCE)]
    if coefficient then speed=float(speed*coefficient) end
    if p:getStats():isEnduranceRecharging() then speed=float(speed*float(.85)) end
    if levels:getMoodleLevel(MoodleType.HEAVY_LOAD)>0 then
        local weight,max=p:getInventory():getCapacityWeight(),p:getMaxWeight()
        local ratio=max>0 and float(lower(2,float(weight/max))-1) or 1
        speed=float(speed*float(float(.65)+float(float(.35)*float(1-ratio))))
    end
    return speed
end
for slot,key in ipairs({'DepressEffect','DepressDelta','BetaEffect','BetaDelta',
           'PainEffect','PainDelta','SleepingTabletEffect','SleepingTabletDelta'}) do
    effectSetters['set'..key]=function(p,n)
        local value=float(n)
        write(p:getNutrition(),'effect',slot,value)
        p.effectValues[slot]=value
    end
end
for index,key in ipairs({'BetaAntiDepress','BetaBlockers','PainMeds','SleepingTablet'}) do
    effectSetters[key]=function(p,n)
        local value=float(n)
        local slot=index*2
        local nextDelta=float(p.effectValues[slot]+value)
        write(p:getNutrition(),'dose',index,value)
        p.effectValues[slot-1]=index==3 and 5400 or 6600
        p.effectValues[slot]=nextDelta
    end
end
local statMT = {__index=stats,__metatable=false,__tostring=stats.toString}
local nutritionMT = {__index=food,__metatable=false}
local damageMT = {__index=damage,__metatable=false}
local function statView(values,recent,session,music)
    for i,value in pairs(session.extra) do values[i]=value end
    music=music or {0,0,0,0,0}
    return setmetatable({values=values,recent=recent,tripping=session.tripping or false,
        musicZombiesVisible=music[1],
        musicZombiesTargetingNearbyNotMoving=music[2],musicZombiesTargetingDistantNotMoving=music[3],
        musicZombiesTargetingNearbyMoving=music[4],musicZombiesTargetingDistantMoving=music[5],
        angle=session.angle or 0},statMT)
end
Stats={}
function Stats.new()
    local session={extra={}}
    local s=statView({},{0,0,1,0,0,0},session)
    detached[s]=session
    return s
end
return function(id, values, nutrition, health, state)
    local p = playerById(id)
    local session=sessions[p] or {extra={}}
    sessions[p]=session
    local s=statView(values,{unpack(state.recent)},session,state.music)
    s.stress=state.stress
    local n = setmetatable(nutrition,nutritionMT)
    current[s],current[n]=id,id
    health.recent = state.recent
    health.oldVisible=state.recent[1]
    local d = setmetatable(health,damageMT)
    current[d]=id
    for method,set in pairs(effectSetters) do p[method]=set end
    p.getStats=function() return s end
    p.getNutrition=function() return n end
    p.getBodyDamage=function() return d end
    p.addStiffness=function(_,part,n) d:addStiffness(part,n) end
    p.setMetabolicTarget=function(_,target) d:raiseHeatTarget(target) end
    p.getBeenSprintingFor=function() return state.sprint end
    p.getBeenMovingFor=function() return state.movingFor end
    -- Script speed modifiers never authorize input. The distance comes
    -- from the last accepted on-foot tile transition.
    if session.motionFrame~=state.frame then
        session.motionFrame,session.moveSpeed=state.frame,float(.06)
    end
    p.getMovementSpeed=function() return state.distance end
    p.isbSeenThisFrame=function() return state.seen end
    p.isbCouldBeSeenThisFrame=function() return state.couldBeSeen end
    p.getLastSeenZomboidTime=function() return state.lastSeen end
    p.getTicksSinceSeenZombie=function() return state.lastSeenTicks end
    p.getMoveSpeed=function() return walkSpeed(p,session.moveSpeed) end
    p.setMoveSpeed=function(_,n) session.moveSpeed=float(n) end
    p.getPathSpeed=pathSpeed
    p.getSpeedMod=function() return session.speedMod or 1 end
    p.setSpeedMod=function(_,n) session.speedMod=float(n) end
    p.getStaggerTimeMod=function() return session.staggerMod or 1 end
    p.setStaggerTimeMod=function(_,n) session.staggerMod=float(n) end
    p.setBeenSprintingFor=function(_,value)
        local duration=upper(0,lower(100,float(value)))
        write(n,'effect',18,duration)
        state.sprint=duration
    end
    p.moodleCantSprint=state.blocked
    p.setMoodleCantSprint=function(_,value)
        check(kind(value)=='boolean','invalid sprint flag')
        write(n,'effect',19,value and 1 or 0)
        p.moodleCantSprint=value
    end
    p.isEnduranceSufficientForAction=function()
        return not p:getMoodles():isMaxMoodleLevel(MoodleType.ENDURANCE)
    end
    local function recover()
        local change=seated(s:get(CharacterStat.FATIGUE),state.regen,p:getRecoveryMod(),clock:getMultiplier())
        s:add(CharacterStat.ENDURANCE,change)
    end
    p.updateEnduranceWhileSitting=recover
    p.updateEnduranceWhileInVehicle=function() if not p:isAsleep() then recover() end end
    p.getMaxWeight=function() return state.maximum end
    p.getCorpseSicknessRate=function() return state.exposure end
    p.getReduceInfectionPower=function() return state.treatment end
    p.setReduceInfectionPower=function(_,value)
        value=float(value)
        check(value>=0,'invalid treatment level')
        write(n,'effect',22,value)
        state.treatment=value
    end
    p.getTimeSinceLastSmoke=function() return state.smoke end
    p.setTimeSinceLastSmoke=function(_,value)
        value=upper(0,lower(10,float(value)))
        write(n,'effect',9,value)
        state.smoke=value
    end
    p.isAsleep=function() return state.asleep end
    p.getAsleepTime=function() return state.asleepTime end
    p.getForceWakeUpTime=function() return state.wakeTime end
    p.setForceWakeUpTime=function(_,hour)
        if not state.asleep then return end
        hour=float(hour)
        check(hour==-1 or (hour>=0 and hour<=24),'invalid wake hour')
        if hour==0 then hour=9 end
        if state.wakeTime~=hour then
write(n,'wakeTime',1,hour)
state.wakeTime=hour
        end
    end
    p.forceAwake=function()
        if state.asleep and not state.wakePending then
write(n,'forceWake',1,true)
state.wakePending=true
        end
    end
    p.isOnlyPlayerAsleep=function() return state.onlyAsleep end
    p.shouldBecomeZombieAfterDeath=function()
        return shouldReanimate(state.transmission,d:IsFakeInfected(),s:get(CharacterStat.ZOMBIE_INFECTION))
    end
    p.isSitting=function() return state.sitting end
    p.isSitOnGround=p.isSitting
    p.isReading=function() return state.reading end
    p.isCurrentlyIdle=function() return state.idle end
    p.isCurrentlyBusy=function() return state.busy end
    p.getAutoDrink=function() return state.automatic end
    p.setAutoDrink=function(_,value)
        check(kind(value)=='boolean','invalid auto-drink setting')
        write(n,'automatic',1,value)
        state.automatic=value
    end
end, damage, finish, excludeBook, stageRecords, study
"#;

const READING: &str = r#"
local api=...
local attach,stage=api.readHistory,api.stageRecords
local check,kind,match=assert,type,string.match
function api.readHistory(p,stamps,media,magazines,day,cooldown)
    attach(p,stamps,media,magazines,day,cooldown)
    local current=p:getNutrition()
    local books=p:getReadLiterature()
    local count=books:size()
    local changes={titles={},media={}}
    local function snapshot() return changes end
    books.size=function() return count end
    books.isEmpty=function() return count==0 end
    function p:addReadLiterature(name,stamp)
        if self:isLiteratureRead(name) then return end
        if stamp==nil then stamp=day end
        check(cooldown and kind(name)=='string' and #name>0 and #name<=128
and stamp%1==0 and stamp>=-2147483648 and stamp<=2147483647
and #changes.titles<4096,'invalid literature entry')
        stage(current,'paper',snapshot)
        if stamps[name]==nil then count=count+1 end
        stamps[name]=stamp
        changes.titles[#changes.titles+1]={name,stamp}
    end
    function p:addReadPrintMedia(name)
        if not name or not match(name,'%S') or self:isPrintMediaRead(name) then return end
        check(kind(name)=='string' and #name<=128 and #changes.media<4096,'invalid print media')
        stage(current,'paper',snapshot)
        media[#media+1]=name
        changes.media[#changes.media+1]=name
    end
    function p:addReadMap(item)
        if kind(item)=='table' and item.IsMap and item:IsMap() and item.getMediaId then
self:addReadPrintMedia(item:getMediaId())
        end
    end
end
"#;

pub(super) fn install_reading(lua: &Lua, api: &Table) -> mlua::Result<()> {
    lua.load(READING).set_mode(ChunkMode::Text).call::<()>(api.clone())
}

fn decimal(_: &Lua, n: f32) -> mlua::Result<String> {
    if !n.is_finite() {
        return Err(bad());
    }
    if n == 0. || (0.001..10_000_000.).contains(&n.abs()) {
        return Ok(format!("{n:?}"));
    }
    let value = format!("{n:e}");
    let (number, exponent) = value.split_once('e').ok_or_else(bad)?;
    let fraction = if number.contains('.') { "" } else { ".0" };
    Ok(format!("{number}{fraction}E{exponent}"))
}

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let player = lua.globals().raw_get::<Function>("getPlayerByOnlineID")?;
    let should_reanimate = lua.create_function(|_, (mode, fake, level): (u8, bool, f32)| {
        Ok(survival::Simulation::should_reanimate(mode, fake, level))
    })?;
    api.raw_set("shouldReanimate", should_reanimate.clone())?;
    let (attach, damage, finish, exclude_book, stage_records, study) = lua
        .load(METHODS)
        .set_mode(ChunkMode::Text)
        .call::<(Function, Table, Function, Function, Function, Function)>((
            player,
            0.51f32,
            lua.create_sequence_from(survival::Simulation::cold_settings())?,
            api.raw_get::<Function>("drain")?,
            lua.create_function(|_, n: f32| n.is_finite().then_some(n).ok_or_else(bad))?,
            lua.create_function(decimal)?,
            lua.create_function(|_, kg: f64| Ok(survival::weight::category(kg)))?,
            lua.create_function(|_, (count, decay): (i32, u8)| {
                Ok(survival::Simulation::base_sickness(count, decay))
            })?,
            lua.create_function(|_, (fatigue, regen, recovery, multiplier): (f32, f32, f32, f32)| {
                Ok(survival::Simulation::seated_endurance(fatigue, regen, recovery, multiplier))
            })?,
            lua.create_function(|_, (timer, hunger, cooked): (f32, f32, bool)| {
                Ok(survival::Simulation::food_healing_time(timer, hunger, cooked))
            })?,
            lua.create_function(|_, (age, fresh, rotten, iron, weak): (f32, f32, f32, bool, bool)| {
                Ok(survival::Simulation::spoiled_risk(age, fresh, rotten, iron, weak))
            })?,
            lua.create_function(|_, (row, seconds, motion, asleep, action, energy, gain, loss):
                (Table, f32, u8, bool, f32, f32, bool, bool)| {
                let mut values = [0f32; 4];
                for (i, value) in values.iter_mut().enumerate() {
                    *value = row.raw_get(i + 1)?;
                }
                let (kg, [up, rapid, down]) = survival::Simulation::preview_diet(
                    &mut values, row.raw_get("weight")?, seconds, motion, asleep,
                    action, energy, (gain, loss),
                ).ok_or_else(bad)?;
                for (i, value) in values.into_iter().enumerate() {
                    row.raw_set(i + 1, value)?;
                }
                Ok((kg, up, rapid, down))
            })?,
            should_reanimate,
        ))?;
    api.raw_set("drain", finish)?;
    api.raw_set("excludeBook", exclude_book)?;
    api.raw_set("stageRecords", stage_records)?;
    api.raw_set("study", study)?;
    api.raw_set("damageMethods", damage)?;
    api.raw_set("character", attach)?;
    let resolve = resource::install(lua)?;
    effects::install(lua, api)?;
    progress::install(lua, api)?;
    recovery::install(lua, api)?;
    weight::install(lua, api)?;
    metabolics::install(lua)?;
    records::install(lua, api)?;
    identity::install(lua, api, resolve.clone())?;
    moodles::install(lua, api, resolve)
}

pub(super) fn views(
    engine: &Engine,
    id: Identity,
    peer: &Peer,
    survival: &survival::Simulation,
    body: &[u8],
    load: f32,
    location: (bool, bool, survival::WornEffects),
) -> mlua::Result<()> {
    expose(engine, id, peer, survival)?;
    body_parts::expose(engine, id, survival, body)?;
    effects::expose(engine, id, survival)?;
    progress::expose(engine, id, survival, body)?;
    recovery::expose(engine, id, survival, body)?;
    records::expose(engine, id, survival, body, location, peer.workout.current_exercise())?;
    weight::expose(engine, id, survival)?;
    let selected = survival.admitted_profile_flags(id.owner, peer.link).ok_or_else(bad)?;
    identity::expose(engine, id, survival, body, selected)?;
    moodles::expose(engine, id, survival, body, load)
}

pub(super) fn expose(
    engine: &Engine,
    id: Identity,
    peer: &Peer,
    survival: &survival::Simulation,
) -> mlua::Result<()> {
    let v = survival.observation(id.owner).ok_or_else(bad)?;
    let [reading, idle, busy] = survival.current_activity(id.owner, peer).ok_or_else(bad)?;
    let lua = &engine.lua;
    let stats = lua.create_sequence_from(v.stats)?;
    let nutrition = lua.create_sequence_from(v.nutrition)?;
    nutrition.raw_set("weight", v.weight)?;
    let health = lua.create_table()?;
    health.raw_set("health", v.health)?;
    health.raw_set("fed", v.fed)?;
    health.raw_set("baseExposure", v.base_exposure)?;
    health.raw_set("fedHealing", v.fed_healing)?;
    health.raw_set("fedPeriod", v.fed_period)?;
    health.raw_set("coldProgress", v.cold_progress)?;
    health.raw_set("symptomTimers", lua.create_sequence_from(v.symptom_timers)?)?;
    health.raw_set("cold", v.cold)?;
    health.raw_set("strength", v.strength)?;
    health.raw_set("sneeze", v.sneeze)?;
    let recent = survival.recent_conditions(id.owner).ok_or_else(bad)?;
    let state = lua.create_table()?;
    state.raw_set("recent", lua.create_sequence_from(recent)?)?;
    state.raw_set("maximum", v.maximum)?;
    state.raw_set("stress", v.nicotine_stress)?;
    state.raw_set("exposure", v.exposure)?;
    state.raw_set("smoke", v.smoke)?;
    state.raw_set("treatment", v.reduce_infection)?;
    state.raw_set("sprint", v.sprint)?;
    state.raw_set("movingFor", v.moving_for)?;
    state.raw_set("frame", v.frame)?;
    state.raw_set("distance", v.distance)?;
    state.raw_set("seen", v.seen)?;
    state.raw_set("couldBeSeen", v.could_be_seen)?;
    state.raw_set("music", lua.create_sequence_from(v.music)?)?;
    state.raw_set("lastSeen", v.last_seen_hours)?;
    state.raw_set("lastSeenTicks", v.last_seen_ticks)?;
    state.raw_set("blocked", v.blocked)?;
    state.raw_set("regen", v.regen)?;
    state.raw_set("asleep", v.asleep)?;
    state.raw_set("asleepTime", v.asleep_hours)?;
    state.raw_set("wakeTime", v.wake_time)?;
    state.raw_set("onlyAsleep", v.only_asleep)?;
    state.raw_set("transmission", v.transmission)?;
    state.raw_set("sitting", v.sitting)?;
    state.raw_set("reading", reading)?;
    state.raw_set("idle", idle)?;
    state.raw_set("busy", busy)?;
    state.raw_set("automatic", v.auto_drink)?;
    engine.api.raw_get::<Function>("character")?.call::<()>((
        id.online(),
        stats,
        nutrition,
        health,
        state,
    ))?;
    engine.api.raw_get::<Function>("observeMotion")?.call::<()>((
        id.online(), v.forward[0], v.forward[1], v.momentum,
    ))
}
