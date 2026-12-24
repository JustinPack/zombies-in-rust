//! Snapshots of the typed player tail, refreshed together with XP and
//! stats. No live record, timestamp or mutable Rust reference escapes.
use super::*;

const LOCATIONS: &str = r#"
local attach,kind,check,floor,selectCount=setmetatable,type,assert,math.floor,select
local coordinates=attach({},{__mode='k'})
local annotations=attach({},{__mode='k'})
local function integer(n)
    check(kind(n)=='number' and n>=-2147483648 and n<=2147483647 and n==floor(n),'invalid location coordinate')
    return n
end
local methods={}
function methods:set(x,y,z)
    local values=coordinates[self]
    values.x,values.y,values.z=integer(x),integer(y),integer(z)
    return self
end
function methods:getX() return coordinates[self].x end
function methods:getY() return coordinates[self].y end
function methods:getZ() return coordinates[self].z end
function methods:equals(...)
    local x,y,z=...
    if selectCount('#',...)==1 then
        local other=coordinates[x]
        if not other then return false end
        x,y,z=other.x,other.y,other.z
    end
    local point=coordinates[self]
    return point.x==x and point.y==y and point.z==z
end
local mt={__metatable=false}
function mt:__index(key) return methods[key] or coordinates[self][key] end
function mt:__newindex(key,n)
    check(key=='x' or key=='y' or key=='z','unknown location field')
    coordinates[self][key]=integer(n)
end
local function new(...)
    local point=attach({},mt)
    coordinates[point]={x=0,y=0,z=0}
    if selectCount('#',...)~=0 then point:set(...) end
    return point
end
Location={new=new}
IsoGameCharacter=IsoGameCharacter or {}
IsoGameCharacter.Location=Location
local function create()
    local entries,count,map={},0,{}
    function map:get(key) return entries[key] end
    function map:containsKey(key) return entries[key]~=nil end
    function map:put(key,value)
        check(kind(key)=='string' and coordinates[value],'invalid character location')
        local prior=entries[key]
        if not prior then count=count+1 end
        entries[key]=value
        return prior
    end
    function map:remove(key)
        local prior=entries[key]
        if prior then entries[key],count=nil,count-1 end
        return prior
    end
    function map:clear() entries,count={},0 end
    function map:size() return count end
    function map:isEmpty() return count==0 end
    return {known=map,sound=new(-1,-1,-1)}
end
return function(p)
    -- These are remembered coordinates, independent from the authoritative
    -- position used for movement, vision, interactions and sound propagation.
    local values=annotations[p] or create()
    annotations[p]=values
    function p:getLastKnownLocation() return values.known end
    function p:getLastKnownLocationOf(name) return values.known:get(name) end
    function p:getLastHeardSound() return values.sound end
    function p:setLastHeardSound(x,y,z) values.sound:set(x,y,z) end
end
"#;

const EQUIPMENT: &str = r#"
local float,api=...
local gear={}
local previews,belongs
local function senses(actor,refresh)
    local state=previews and previews[actor]
    if not state then return actor.senses end
    if refresh and state.senses.dirty then actor:onWornItemsChanged() end
    return state.senses
end
local function visible(actor,item)
    return not (previews and previews[actor]) or belongs(actor,item)
end
local same,iterate,match=rawequal,pairs,string.match
local function slot(location)
    return function(player) return player:getWornItem(location) end
end
gear.getClothingItem_Head=slot('base:hat')
gear.getClothingItem_Torso=slot('base:tshirt')
gear.getClothingItem_Back=slot('base:back')
gear.getClothingItem_Hands=slot('base:hands')
gear.getClothingItem_Legs=slot('base:pants')
gear.getClothingItem_Feet=slot('base:shoes')
local thermalSlots={gear.getClothingItem_Feet,gear.getClothingItem_Hands,gear.getClothingItem_Head,
    gear.getClothingItem_Legs,gear.getClothingItem_Torso}
local contribution={float(.1),0,0,float(.3),float(.6)}
function gear:getPlayerClothingTemperature()
    local n=0
    for i=1,#thermalSlots do
        local item=thermalSlots[i](self)
        if item then
            local definition=item:getScriptItem()
            local value=item.getTemperature and item:getTemperature()
or definition and definition.getTemperature and definition:getTemperature()
            n=float(n+(value or 0))
        end
    end
    return n
end
function gear:getPlayerClothingInsulation()
    local n=0
    for i=1,#thermalSlots do
        local item=thermalSlots[i](self)
        if item and item.getInsulation then
            n=float(n+float(item:getInsulation()*contribution[i]))
        end
    end
    return n
end
local function active(item)
    if item and item.isEmittingLight and item:isEmittingLight() then return item end
end
function gear:getActiveLightItem()
    local held=active(self:getSecondaryHandItem()) or active(self:getPrimaryHandItem())
    if held then return held end
    local slots=self:getAttachedItems()
    for i=0,slots:size()-1 do
        local item=active(slots:getItemByIndex(i))
        if item then return item end
    end
end
local function addLight(items,item)
    if active(item) and not items:contains(item) then items:add(item) end
end
function gear:getActiveLightItems(items)
    addLight(items,self:getSecondaryHandItem())
    addLight(items,self:getPrimaryHandItem())
    local slots=self:getAttachedItems()
    for i=0,(slots and slots:size() or 0)-1 do
        local item=slots:getItemByIndex(i)
        if visible(self,item) then addLight(items,item) end
    end
    return items
end
function gear:getTorchStrength()
    local item=self:getActiveLightItem()
    return item and item:getLightStrength() or 0
end
function gear:isTorchCone()
    local item=self:getActiveLightItem()
    return item and item:isTorchCone() or false
end
function gear:getTorchDot()
    local item=self:getActiveLightItem()
    return item and item:getTorchDot() or 0
end
function gear:getLightDistance()
    local item=self:getActiveLightItem()
    return item and item:getLightDistance() or 0
end
function gear:isPrimaryHandItem(item)
    return item~=nil and same(item,self:getPrimaryHandItem())
end
function gear:isSecondaryHandItem(item)
    return item~=nil and same(item,self:getSecondaryHandItem())
end
function gear:isItemInBothHands(item)
    return self:isPrimaryHandItem(item) and self:isSecondaryHandItem(item)
end
function gear:getPrimaryHandType()
    local item=self:getPrimaryHandItem()
    if item then return item:getType() end
end
function gear:getSecondaryHandType()
    local item=self:getSecondaryHandItem()
    if item then return item:getType() end
end
function gear:isPrimaryEquipped(name)
    local item=self:getPrimaryHandItem()
    return name~=nil and item~=nil and (item:getFullType()==name or item:getType()==name)
end
function gear:hasEquipped(name)
    local key=match(name,'^[^.]*%.([^.]*)') or name
    return self:getPrimaryHandType()==key or self:getSecondaryHandType()==key
end
function gear:HasItem(name)
    return name==nil or name==self:getSecondaryHandType() or name==self:getPrimaryHandType()
        or self:getInventory():contains(name)
end
function gear:hasItems(name,count)
    return count<=self:getInventory():getItemCount(name)
end
function gear:hasEquippedTag(tag)
    local right,left=self:getPrimaryHandItem(),self:getSecondaryHandItem()
    return (right~=nil and right:hasTag(tag)) or (left~=nil and left:hasTag(tag))
end
function gear:hasWornTag(tag)
    local worn=self:getWornItems()
    for i=0,worn:size()-1 do
        if worn:getItemByIndex(i):hasTag(tag) then return true end
    end
    return false
end
gear.isWearingTag=gear.hasWornTag
function gear:isWearingGloves() return self:getClothingItem_Hands()~=nil end
function gear:isWearingAwkwardGloves()
    local item=self:getClothingItem_Hands()
    return item~=nil and item:hasTag(ItemTag.AWKWARD_GLOVES)
end
function gear:hasAwkwardHands()
    return self:isWearingAwkwardGloves() or self:hasTrait(CharacterTrait.ALL_THUMBS)
end
local function aid(item) return item~=nil and item.isVisualAid~=nil and item:isVisualAid()==true end
function gear:isWearingVisualAid()
    local worn=self:getWornItems()
    for i=0,(worn and worn:size() or 0)-1 do
        local item=worn:getItemByIndex(i)
        if visible(self,item) and aid(item) then return true end
    end
    return aid(self:getWornItem(ItemBodyLocation.EYES))
end
function gear:isWearingGlasses()
    return self:isWearingVisualAid() or aid(self:getWornItem(ItemBodyLocation.EYES))
end
function gear:updateVisionEffects()
    local short=self:hasTrait(CharacterTrait.SHORT_SIGHTED)
    senses(self).blurTarget=short~=self:isWearingGlasses() and 1 or 0
end
function gear:updateVisionEffectTargets()
    local s=senses(self)
    local current,target=s.blur or 0,s.blurTarget or 0
    local rate=current<target and float(0.1) or float(0.01)
    s.blur=float(current+float(float(target-current)*rate))
end
function gear:getBlurFactor() return senses(self).blur or 0 end
function gear:getChopTreeSpeed()
    return self:hasTrait(CharacterTrait.AXEMAN) and 1 or float(0.8)
end
function gear:isInventive() return self:hasTrait(CharacterTrait.INVENTIVE,CharacterTrait.INVENTIVE_PROF) end
function gear:getThirstMultiplier()
    local body=self:getBodyDamage()
    local regulator=body and body:getThermoregulator()
    return regulator and regulator:getFluidsMultiplier() or 1
end
function gear:getFatiqueMultiplier()
    local body=self:getBodyDamage()
    local regulator=body and body:getThermoregulator()
    return regulator and regulator:getFatigueMultiplier() or 1
end
function gear:updateDiscomfortModifiers()
    local s=self.senses
    s.discomfort=self:hasTrait(CharacterTrait.DESENSITIZED) and 0 or math.max(0,float(s.clothing+s.bags))
end
function gear:getClothingDiscomfortModifier()
    self:updateDiscomfortModifiers()
    return self.senses.discomfort
end
function gear:getVehicleDiscomfortModifier()
    if not self.senses.vehicle then return 0 end
    return float(0.25*self:getMoodles():getMoodleLevel(MoodleType.HEAVY_LOAD))
end
-- Only passive protection exists on the issued clothing and wearable
-- eyewear. This projection has no filter or air supply to consume.
function gear:getCorpseSicknessDefense(rate,drain) return self.senses.defense end
function gear:hasFullInventory() return self:getInventory():isFull(self) end
function gear:getFreeInventoryCapacity() return self:getInventory():getFreeCapacity(self) end
function gear:isOverEncumbered()
    return self:getInventory():getCapacityWeight()>self:getMaxWeight()
end
local function wornModifier(self,method)
    local worn,modifier=self:getWornItems(),1
    for i=0,(worn and worn:size() or 0)-1 do
        local item=worn:getItemByIndex(i)
        local value=visible(self,item) and item[method] and item[method](item)
        if value and value>0 and value~=1 then modifier=float(modifier/value) end
    end
    return modifier
end
function gear:updateWornItemsVisionModifier()
    senses(self).vision=wornModifier(self,'getVisionModifier')
end
function gear:updateWornItemsHearingModifier()
    senses(self).hearing=wornModifier(self,'getHearingModifier')
end
function gear:getWornItemsVisionModifier() return senses(self,true).vision end
function gear:getWornItemsHearingModifier() return senses(self,true).hearing end
function gear:getWornItemsVisionMultiplier() return float(1/self:getWornItemsVisionModifier()) end
function gear:getWornItemsHearingMultiplier() return float(1/self:getWornItemsHearingModifier()) end
function gear:getHearDistanceModifier()
    local scale=self:hasTrait(CharacterTrait.HARD_OF_HEARING) and 4.5 or 1
    return float(scale*self:getWornItemsHearingModifier())
end
function gear:getDetectionRange()
    local distance=self:hasTrait(CharacterTrait.DEAF) and 2 or 3.5
    if self:hasTrait(CharacterTrait.KEEN_HEARING) then distance=distance+3 end
    if self:hasTrait(CharacterTrait.HARD_OF_HEARING) then distance=distance-1 end
    local extra=math.max(2,distance)-2
    local range=float(2+float(extra*self:getWornItemsHearingMultiplier()))
    local stats=self:getStats()
    return float(float(range-stats:get(CharacterStat.FATIGUE))-float(stats:get(CharacterStat.INTOXICATION)*float(0.01)))
end
function gear:isInTrees2(ignoreBush)
    if api.isPreviewPlayer and api.isPreviewPlayer(self)
        and (self.isGhostMode and self:isGhostMode() or self.isNoClip and self:isNoClip()) then return false end
    local state=self.getCurrentState and self:getCurrentState()
    if state and state.getName and state:getName()=='BumpedState' then return false end
    local square=self:getCurrentSquare()
    if not square then return false end
    if square:has(IsoObjectType.tree) then
        local tree=square:getTree()
        if not tree or not ignoreBush or tree:getSize()>2 then return true end
    end
    local movement=string.lower(square:getProperties():get('Movement') or '')
    return movement=='hedgelow' or movement=='hedgehigh' or not ignoreBush and square:hasBush()
end
function gear:isInTrees() return self:isInTrees2(false) end
function gear:isInTreesNoBush() return self:isInTrees2(true) end
local function heavyFoot(part)
    return part:haveBullet() or part:getBurnTime()>5 or part:bitten() or part:deepWounded()
        or part:isSplint() or part:getFractureTime()>0 or part:haveGlass()
end
local function lightFoot(part)
    return part:getScratchTime()>5 or part:getCutTime()>7 or part:getBurnTime()>0
end
function gear:getFootInjuryType()
    if api.isPreviewActor(self) then return '' end
    local damage=self:getBodyDamage()
    local left,right=damage:getBodyPart(BodyPartType.Foot_L),damage:getBodyPart(BodyPartType.Foot_R)
    if not self:isRunning() then
        if heavyFoot(left) then return 'leftheavy' end
        if heavyFoot(right) then return 'rightheavy' end
    end
    if lightFoot(left) then return 'leftlight' end
    return lightFoot(right) and 'rightlight' or ''
end
function gear:hasFootInjury() return self:getFootInjuryType()~='' end
function gear:tooDarkToRead()
    if not self.isLocalPlayer or not self:isLocalPlayer() then return false end
    local square=self:getSquare()
    if not square then return false end
    local function emitting(item) return item and item:isEmittingLight() end
    if emitting(self:getPrimaryHandItem()) or emitting(self:getSecondaryHandItem()) then return false end
    local attached=self:getAttachedItems()
    for i=0,attached:size()-1 do if emitting(attached:getItemByIndex(i)) then return false end end
    local light=square:getLightLevel(self:getIndex())
    if float(float(float(light/self:getWornItemsVisionModifier())+light)/2)>=float(0.43) then return false end
    local vehicle=self.getVehicle and self:getVehicle()
    return not vehicle or vehicle:getBatteryCharge()==0
end
function gear:getMoodleLevel(kind) return self:getMoodles():getMoodleLevel(kind) end
local function paceBody(actor)
    return actor:getBodyDamage() or actor:getBodyDamageRemote()
end
local function paceLevel(actor,kind)
    local moods=actor:getMoodles()
    if moods then return moods:getMoodleLevel(kind) end
    return api.previewMoodleLevel(actor,actor:getBodyDamageRemote(),kind)
end
local function bagPace(actor,bag)
    if not bag or not visible(actor,bag) or not bag.IsInventoryContainer or not bag:IsInventoryContainer() then return 0 end
    if previews[actor] then return actor:calcRunSpeedModByBag(bag) end
    local script=bag:getScriptItem()
    if not script or not script.initialRunSpeedModifier then return 0 end
    local capacity=bag.getEffectiveCapacity and bag:getEffectiveCapacity(actor)
        or bag:getInventory():getEffectiveCapacity(actor)
    if not capacity or capacity<=0 then return 0 end
    local load=float(bag:getContentsWeight()/capacity)
    return float(float(script:initialRunSpeedModifier()-1)*float(1+float(load/2)))
end
function gear:calculateBaseSpeed()
    local speed=float(0.8)
    speed=float(speed-float(paceLevel(self,MoodleType.ENDURANCE)*float(0.15)))
    speed=float(speed-float(paceLevel(self,MoodleType.HEAVY_LOAD)*float(0.15)))
    local panic=paceLevel(self,MoodleType.PANIC)
    if panic>=3 and self:hasTrait(CharacterTrait.ADRENALINE_JUNKIE) then speed=float(speed+float((panic+1)/20)) end
    local damage=paceBody(self)
    for i=BodyPartType.ToIndex(BodyPartType.Torso_Upper),BodyPartType.ToIndex(BodyPartType.Neck) do
        local part=damage:getBodyPart(BodyPartType.FromIndex(i))
        if part:HasInjury() then speed=float(speed-float(0.1)) end
        if part:bandaged() then speed=float(speed+float(0.05)) end
    end
    local pain=damage:getBodyPart(BodyPartType.UpperLeg_L):getAdditionalPain(true)
    if pain>20 then speed=float(speed-float(float(pain-20)/100)) end
    local worn,bags=self:getWornItems(),1
    for i=0,(worn and worn:size() or 0)-1 do bags=float(bags+bagPace(self,worn:getItemByIndex(i))) end
    bags=float(bags+bagPace(self,self:getPrimaryHandItem()))
    bags=float(bags+bagPace(self,self:getSecondaryHandItem()))
    local square=self:getCurrentSquare()
    if square and square:isOutside() then
        if square:hasNaturalFloor() then
            speed=float(speed-float(IsoPuddles.getInstance():getWetGroundFinalValue()*float(0.25)))
        end
        if square:hasSand() then speed=float(speed-float(0.05)) end
    end
    local full=float(self:getRunSpeedModifier()+float(bags-1))
    senses(self).fullSpeed=full
    return float(speed*float(1-float(math.abs(float(1-full))/2)))
end
local function fracture(part)
    local days=part:getFractureTime()
    local penalty=days>20 and 1 or days>10 and float(0.7) or float(0.4)
    local splint=part:getSplintFactor()
    if splint>0 then penalty=float(float(penalty-float(0.2))-math.min(float(splint/10),float(0.8))) end
    return math.max(0,penalty)
end
local function injury(part,pain)
    if part:haveBullet() then return 1 end
    local extra=pain and part:getPain()>20 and float(part:getPain()/10) or 0
    if part:getFractureTime()>0 then return float(fracture(part)+extra) end
    local penalty=0
    local scratch,cut,burn,deep,bite=part:getScratchTime(),part:getCutTime(),part:getBurnTime(),
        part:getDeepWoundTime(),part:getBiteTime()
    local stitched=part:getStitchTime()>0
    if (part:getType()==BodyPartType.Foot_L or part:getType()==BodyPartType.Foot_R)
        and (burn>5 or stitched or bite>0 or part:deepWounded() or part:isSplint() or part:haveGlass()) then
        penalty=stitched and float(0.7) or 1
        if part:bandaged() then penalty=float(penalty*float(0.7)) end
    end
    if scratch>2 or cut>5 or burn>0 or deep>0 or part:isSplint() or bite>0 then
        local wounds=float(float(scratch/part:getScratchSpeedModifier())+float(cut/part:getCutSpeedModifier()))
        wounds=float(wounds+float(burn/part:getBurnSpeedModifier()))
        wounds=float(wounds+float(deep/part:getDeepWoundSpeedModifier()))
        penalty=float(float(penalty+wounds)+float(bite/20))
        if part:bandaged() then penalty=float(penalty/2) end
    end
    return float(penalty+extra)
end
local function previewArmSpeed(actor)
    local body,speed=paceBody(actor),1
    for _,part in ipairs({BodyPartType.Hand_R,BodyPartType.ForeArm_R,BodyPartType.UpperArm_R}) do
        local amount=injury(body:getBodyPart(part),true)
        if amount>0 then speed=float(speed-amount) end
    end
    return speed
end
local function previewFootSpeed(actor)
    local body,left,right=paceBody(actor),0,0
    for i=BodyPartType.ToIndex(BodyPartType.Groin),BodyPartType.ToIndex(BodyPartType.MAX)-1 do
        local penalty=injury(body:getBodyPart(BodyPartType.FromIndex(i)))
        if i%2==0 then left=float(left+penalty) else right=float(right+penalty) end
    end
    return left>right and -float(left+right) or float(left+right)
end
local function previewSneakSpeed(actor)
    if not actor:isSneaking() then return 1 end
    return actor:isNearWallCrouching() and float(0.45) or float(0.6)
end
local function previewWalk(actor)
    local injury=actor:getFootInjurySpeedModifier()
    local ai=api.isPreviewPlayer(actor) and actor:getNetworkCharacterAI()
    if ai and actor.hasAttachedAnimals and actor:hasAttachedAnimals() then
        actor:setVariable('WalkInjury',injury)
        actor:setVariable('WalkSpeed',0)
        ai.walkSpeed,ai.runSpeed=0,0
        return
    end
    local fast=actor:isRunning() or actor:isSprinting()
    local walk=actor:calculateBaseSpeed()
    local mods=senses(actor,true)
    local run=float(float(walk-float(0.15))*mods.fullSpeed)
    run=float(float(run+float(actor:getPerkLevel(Perks.Sprinting)/20))-math.abs(float(injury/float(1.5))))
    local limp=1
    if math.abs(injury)>float(0.1) then
        if not fast then limp=actor:calculateSneakLimpSpeedScale() end
    else walk=float(walk*mods.walk) end
    actor:setSneakLimpSpeedScale(limp)
    if actor:getSlowFactor()>0 then walk,run=float(walk*float(0.05)),float(run*float(0.05)) end
    walk,run=math.min(1,walk),math.min(1,run)
    local regulator=paceBody(actor):getThermoregulator()
    if regulator then
        local mod=regulator:getMovementModifier()
        walk,run=float(walk*mod),float(run*mod)
    end
    if actor:isAiming() then
        local strafe=math.min(float(float(0.9)+float(actor:getPerkLevel(Perks.Nimble)/10)),float(1.5))
        strafe=float(strafe*math.min(float((fast and run or walk)*float(2.5)),1))
        actor:setVariable('StrafeSpeed',float(math.max(strafe,float(0.48))*float(0.8)))
    end
    if actor:isInTreesNoBush() then
        local tile=actor:getCurrentSquare()
        local tree=tile and tile:getTree()
        if tree then
            local factor=tree:getSlowFactor(actor)
            walk,run=float(walk*factor),float(run*factor)
        end
    end
    actor:setVariable('WalkInjury',injury)
    actor:setVariable('WalkSpeed',fast and run or walk)
    actor:setVariable('RunSpeed',run)
    if ai then ai.walkSpeed,ai.runSpeed=walk,run end
end
function gear:getWeatherHearingMultiplier()
    local climate=getClimateManager()
    local base=float(1-float(climate:getRainIntensity()*float(0.33)))
    return float(base-float(climate:getFogIntensity()*float(0.1)))
end
function gear:getEffectiveFatigue()
    local fatigue=self:getStats():get(CharacterStat.FATIGUE)
    return float(math.max(0,float(fatigue-float(0.6)))*2.5)
end
function gear:isInARoom() return self.senses.room end
local visibility={}
local dataMT={__index=visibility,__metatable=false}
local function visibilityData(fatigue,distance,cone,ambient)
    return setmetatable({float(fatigue),float(distance),float(cone),float(ambient)},dataMT)
end
VisibilityData={new=visibilityData}
function visibility:getFatigue() return self[1] end
function visibility:getNoiseDistance() return self[2] end
function visibility:getCone() return self[3] end
function visibility:getBaseAmbient() return self[4] end
function gear:calculateVisibilityData()
    local fatigue=self:getEffectiveFatigue()
    local cone=float(-float(0.2)-fatigue)
    if fatigue>=1 then cone=float(cone-float(0.2)) end
    local function severity(key)
        local moodles=self:getMoodles()
        if moodles then return moodles:getMoodleLevel(key) end
        return api.previewMoodleLevel(self,self:getBodyDamageRemote(),key)
    end
    if severity(MoodleType.DRUNK)>=2 then
        cone=float(cone-float(self:getStats():get(CharacterStat.INTOXICATION)*float(0.002)))
    end
    if severity(MoodleType.PANIC)==4 then cone=float(cone-float(0.2)) end
    if self:hasTrait(CharacterTrait.EAGLE_EYED) then cone=float(cone+float(0.2)) end
    if senses(self,false).vehicle then cone=1 end
    local distance=2
    if self:hasTrait(CharacterTrait.HARD_OF_HEARING) then distance=distance-1 end
    if self:hasTrait(CharacterTrait.KEEN_HEARING) then distance=distance+3 end
    -- RenderSettings.update skips dedicated servers. The initialized per-player
    -- render ambient remains zero, independent of the outdoor climate sample.
    return visibilityData(fatigue,distance*self:getWornItemsHearingMultiplier(),cone,0)
end
function api.bindPreviewGear(methods,records,owned)
    previews,belongs=records,owned
    methods.getFootInjurySpeedModifier=previewFootSpeed
    methods.getArmsInjurySpeedModifier=previewArmSpeed
    methods.calculateInjurySpeed=function(_,part,pain) return injury(part,pain) end
    methods.calcFractureInjurySpeed=function(_,part) return fracture(part) end
    methods.getPlayerClothingTemperature=gear.getPlayerClothingTemperature
    methods.getPlayerClothingInsulation=gear.getPlayerClothingInsulation
    methods.calculateSneakLimpSpeedScale=previewSneakSpeed
    methods.calculateWalkSpeed=previewWalk
    for _,name in ipairs({'getActiveLightItems','getPrimaryHandType','getSecondaryHandType',
        'isPrimaryEquipped','HasItem','hasFullInventory','getFreeInventoryCapacity','isOverEncumbered',
        'isWearingGloves','isWearingAwkwardGloves','hasAwkwardHands','isWearingVisualAid','isWearingGlasses',
        'updateWornItemsVisionModifier','updateWornItemsHearingModifier','getWornItemsVisionModifier',
        'getWornItemsHearingModifier','getWornItemsVisionMultiplier','getWornItemsHearingMultiplier',
        'getHearDistanceModifier','getWeatherHearingMultiplier','getEffectiveFatigue',
        'getDetectionRange','calculateVisibilityData','isInTrees','isInTreesNoBush','isInTrees2',
        'hasFootInjury','getFootInjuryType','calculateBaseSpeed',
        'updateVisionEffects','updateVisionEffectTargets','getBlurFactor','getChopTreeSpeed',
        'isInventive','getThirstMultiplier','getFatiqueMultiplier'}) do
        methods[name]=gear[name]
    end
end
return function(player,state)
    for name,method in iterate(gear) do player[name]=method end
    api.climbQueries(player)
    player.getWaterSource,player.getAppetiteMultiplier=api.characterWaterSource,api.characterAppetite
    local blur=player.senses and player.senses.blur
    player.senses={room=state.room,vehicle=state.vehicle,clothing=state.clothing,
        bags=state.bags,defense=state.defense,blur=blur}
    player:updateWornItemsHearingModifier()
    player:updateWornItemsVisionModifier()
end
"#;

const METHODS: &str = r#"
local playerById,mechanicKey,equipment,stage,toUnits,decodeUnits,defaults,gain,float,locations=...
local attach,match=setmetatable,string.match
local independentBodies=attach({},{__mode='k'})
local check,kind,floor,sort,huge=assert,type,math.floor,table.sort,math.huge
local entryMethods={}
local data=attach({},{__mode='k'})
function entryMethods:getCraftCount() return data[self][1] end
function entryMethods:getLastCraftTime() return data[self][2] end
local entryMT={__index=entryMethods,__metatable=false}
local function entry(row)
    local token=attach({},entryMT)
    data[token]=row
    return token
end
local fallback=entry({0,0})
local function integer(n,limit)
    check(kind(n)=='number' and n>=0 and n<=limit and n==floor(n),'invalid history integer')
    return n
end
local function sample(count,last)
    integer(count,2147483647)
    check(kind(last)=='number' and last>=0 and last<huge,'invalid craft time')
    return {count,last}
end
local function historyFor(p,names,rows,view)
    local history,types,records={},{},{}
    local hours=p.getHoursSurvived
    for i=1,#names do records[names[i]]=entry(rows[i]) end
    local function snapshot()
        local items={}
        for i=1,#names do
            local name=names[i]
            local row=data[records[name]]
            items[i]={name,row[1],row[2]}
        end
        return items
    end
    local function changed()
        if view then stage(view,'crafts',snapshot) end
    end
    function history:getCraftHistoryFor(name) return records[name] or fallback end
    function history:getCraftTypes() return types end
    function types:size() return #names end
    function types:isEmpty() return #names==0 end
    function types:contains(name) return records[name]~=nil end
    function types:iterator()
        local at=0
        return {
            hasNext=function() return at<#names end,
            next=function() at=at+1 return names[at] end
        }
    end
    local function set(name,count,last)
        check(kind(name)=='string','invalid history key')
        toUnits(name)
        local row=sample(count,last)
        local old=records[name]
        check(old or #names<4096,'too many history entries')
        changed()
        if old then
            data[old]=row
        else
            names[#names+1]=name
            records[name]=entry(row)
        end
    end
    local function cleanup()
        if #names<=10 then return end
        changed()
        local order={}
        for i=1,#names do order[names[i]]=i end
        local function byTime(a,b)
            local x,y=data[records[a]][2],data[records[b]][2]
            if x==y then return order[a]<order[b] end
            return x<y
        end
        sort(names,byTime)
        local newest=names[#names]
        sort(names,function(a,b)
            local x,y=data[records[a]][1],data[records[b]][1]
            if x==y then return byTime(a,b) end
            return x<y
        end)
        local kept={}
        for i=1,#names do
            local name=names[i]
            if name==newest or i>#names-10 then
kept[#kept+1]=name
            else
records[name]=nil
            end
        end
        names=kept
    end
    function history:setCraftHistoryFor(name,count,last) set(name,count,last) end
    function history:addCraftHistoryCraftedEvent(name)
        set(name,data[records[name] or fallback][1]+1,hours(p))
        if #names>20 then cleanup() end
    end
    function history:cleanupHistory() cleanup() end
    function history:save(output)
        local items=snapshot()
        output:putInt(#items)
        for i=1,#items do
            local item=items[i]
            local units=toUnits(item[1])
            output:putInt(#units)
            for j=1,#units do output:putChar(units[j]) end
            output:putInt(item[2])
            output:putDouble(item[3])
        end
    end
    function history:load(input)
        local keys,entries={},{}
        local bytes=4
        for i=1,integer(input:getInt(),4096) do
            local n=integer(input:getInt(),256)
            bytes=bytes+n*2+16
            check(n>0 and bytes<=65536,'invalid craft history')
            local units={}
            for j=1,n do units[j]=integer(input:getChar(),65535) end
            local name=decodeUnits(units)
            check(not entries[name],'duplicate history key')
            local count=input:getInt()
            entries[name]=entry(sample(count,input:getDouble()))
            keys[i]=name
        end
        changed()
        names,records=keys,entries
    end
    return history
end
PlayerCraftHistory={new=function(p)
    check(p~=nil,'missing history player')
    return historyFor(p,{},{})
end}
local function first(name)
    return match(name,'^[^,]*')
end
local iterate,split,random=pairs,string.gmatch,math.random
local function exercise(values)
    check(kind(values)=='table' and kind(values.type)=='string' and kind(values.stiffness)=='string')
    local parts={}
    for part in split(values.stiffness..',','(.-),') do parts[#parts+1]=part end
    while #parts>0 and parts[#parts]=='' do parts[#parts]=nil end
    function parts:get(i) return self[i+1] end
    function parts:size() return #self end
    function parts:isEmpty() return #self==0 end
    local xp=float(values.xpMod or 0)
    return {type=values.type,metabolics=values.metabolics,stiffnessInc=parts,xpModifier=xp>0 and xp or 1}
end
local maps=attach({},{__mode='k'})
local function exerciseKey(key)
    check(kind(key)=='string' and #key>0 and #key<=128 and not match(key,'[%z\1-\31\127]'),'invalid exercise key')
    return key
end
local function rate(value)
    check(kind(value)=='number' and value<=100,'invalid exercise regularity')
    return float(value)
end
local function writeExercise(output,key)
    check(#key<=128,'invalid exercise key length')
    output:putShort(#key)
    for i=1,#key do
        local b=string.byte(key,i)
        output:put(b<128 and b or b-256)
    end
end
local function readExercise(input)
    local name={}
    for i=1,integer(input:getShort(),128) do
        name[i]=string.char(input:get()%256)
    end
    return exerciseKey(table.concat(name))
end
local function saveTraining(state,out)
    local function write(map,put)
        local names={}
        for key in iterate(map) do names[#names+1]=key end
        sort(names)
        out:putInt(#names)
        for i=1,#names do
            writeExercise(out,names[i])
            put(map[names[i]])
        end
    end
    write(state.strain,function(n) out:putFloat(n) end)
    write(state.timers,function(n) out:putInt(n) end)
    write(state.practice,function(n) out:putFloat(n) end)
    out:putInt(#state.active)
    for i=1,#state.active do writeExercise(out,state.active[i]) end
    -- Keep each long as two big-endian signed words. A Lua 5.1 number
    -- cannot represent the entire Java timestamp domain.
    write(state.last,function(pair) out:putInt(pair[1]) out:putInt(pair[2]) end)
end
local function loadTraining(state,input)
    local function read(source,get)
        local result,n={},0
        for key,value in iterate(source) do result[key],n=value,n+1 end
        for i=1,integer(input:getInt(),4096) do
            local key=readExercise(input)
            if result[key]==nil then n=n+1 end
            check(n<=4096,'too many exercise entries')
            result[key]=get()
        end
        return result,n
    end
    local function word()
        local n=input:getInt()
        check(n%1==0 and n>=-2147483648 and n<=2147483647,'invalid exercise timer')
        return n
    end
    local strain=read(state.strain,function() return float(input:getFloat()) end)
    local timers=read(state.timers,word)
    local practice,size=read(state.practice,function() return float(input:getFloat()) end)
    local active={}
    for i=1,#state.active do active[i]=state.active[i] end
    for i=1,integer(input:getInt(),4096-#active) do active[#active+1]=readExercise(input) end
    local last=read(state.last,function() return {word(),word()} end)
    state.strain,state.timers,state.practice,state.size=strain,timers,practice,size
    state.active,state.last,state.ongoing=active,last,#active>0
end
local function fitnessFor(p,state,view)
    local training,regularity,catalog={},{},{}
    local parent,current=p,nil
    local removed,reset,practice={},false,false
    local function snapshot()
        local edit={removed={},reset=reset}
        for key in iterate(removed) do edit.removed[#edit.removed+1]=key end
        if practice then
            local keys={}
            for key in iterate(state.practice) do keys[#keys+1]=key end
            sort(keys)
            edit.practice={}
            for i=1,#keys do edit.practice[i]={keys[i],state.practice[keys[i]]} end
        end
        return edit
    end
    local function changed()
        if view then stage(view,'training',snapshot) end
    end
    function training:getParent() return parent end
    function training:save(output) saveTraining(state,output) end
    if not view then
        function training:load(input,version) loadTraining(state,input) end
    end
    function training:setParent(player)
        check(not view or player==p,'cannot transfer admitted exercise records')
        parent=player
    end
    function training:onGoingStiffness() return state.ongoing end
    if not view then
        local ranges={arms={2,5},legs={11,14},chest={6,6},abs={7,7}}
        local bucket
        local function increasePain(key)
            local range=ranges[key]
            local d=range and parent and parent.getBodyDamage and parent:getBodyDamage()
            if not d or not independentBodies[d] then return end
            for i=range[1],range[2] do d:getBodyPart(i):addStiffness(2.5) end
        end
        function training:update()
            local clock=getGameTime()
            local currentBucket=floor(clock:getMinutes()/10)
            if bucket==nil then bucket=currentBucket end
            if bucket==currentBucket then return end
            bucket=currentBucket
            local now=clock:getCalender():getTimeInMillis()
            for key,value in iterate(state.practice) do
local stamp=state.last[key]
if stamp and now-(stamp[1]*4294967296+stamp[2]%4294967296)>86400000 then
    state.practice[key]=float(value-float(0.002))
end
            end
            local expired={}
            for key,value in iterate(state.timers) do
if value<=1 then expired[#expired+1]=key else state.timers[key]=value-1 end
            end
            check(#state.active+#expired<=4096,'too many active exercise groups')
            for i=1,#expired do
local key=expired[i]
state.timers[key]=nil
state.active[#state.active+1]=key
            end
            local i=1
            while i<=#state.active do
local key=state.active[i]
local remaining=state.strain[key]
if remaining==nil then break end
increasePain(key)
remaining=float(remaining-1)
if remaining<=0 then
    state.strain[key]=nil
    table.remove(state.active,i)
else
    state.strain[key]=remaining
    i=i+1
end
            end
            state.ongoing=#state.active>0
        end
        function training:incFutureStiffness()
            local exercise=check(current,'missing exercise')
            local regular=state.practice[exercise.type] or 0
            local delta=float(0.5*float(float(120-regular)/170))
            if exercise.metabolics==Metabolics.FitnessHeavy then delta=float(delta*float(1.3)) end
            local levels=parent and parent.getMoodles and parent:getMoodles()
            if levels then delta=float(delta*(1+floor(levels:getMoodleLevel(MoodleType.TIRED)/3))) end
            local active={}
            for i=1,#state.active do active[state.active[i]]=true end
            for i=1,#exercise.stiffnessInc do
local key=exerciseKey(exercise.stiffnessInc[i])
if not active[key] and state.timers[key]==nil then state.timers[key]=72 end
state.strain[key]=math.min(150,float((state.strain[key] or 0)+delta))
            end
        end
    end
    function training:getCurrentExeStiffnessTimer(key) return state.timers[first(key)] or 0 end
    function training:getCurrentExeStiffnessInc(key) return state.strain[first(key)] or 0 end
    function training:getRegularity(key) return state.practice[key] or 0 end
    function training:getRegularityMap() return regularity end
    function regularity:get(key) return state.practice[key] end
    function regularity:size() return state.size end
    function regularity:isEmpty() return state.size==0 end
    function regularity:containsKey(key) return state.practice[key]~=nil end
    maps[regularity]=function() return state.practice end
    local function put(key,value)
        key,value=exerciseKey(key),rate(value)
        local prior=state.practice[key]
        check(prior or state.size<4096,'too many exercises')
        changed()
        if prior==nil then state.size=state.size+1 end
        state.practice[key],practice=value,true
        return prior
    end
    function regularity:put(key,value) return put(key,value) end
    function regularity:remove(key)
        local prior=state.practice[key]
        if prior~=nil then
            changed()
            state.size,state.practice[key],practice=state.size-1,nil,true
        end
        return prior
    end
    function regularity:clear()
        changed()
        state.practice,state.size,practice={},0,true
    end
    function training:setRegularityMap(map)
        local source=maps[map] and maps[map]() or map
        local nextMap,count={},0
        for key,value in iterate(source) do
            count=count+1
            check(count<=4096,'too many exercises')
            nextMap[exerciseKey(key)]=rate(value)
        end
        changed()
        state.practice,state.size,practice=nextMap,count,true
    end
    function training:resetValues()
        changed()
        state.timers,state.strain,state.practice,state.size={},{},{},0
        removed,reset,practice={},true,false
    end
    function training:removeStiffnessValue(key)
        key=exerciseKey(key)
        if state.timers[key]~=nil or state.strain[key]~=nil then
            changed()
            removed[key],state.timers[key],state.strain[key]=true,nil,nil
        end
    end
    function training:getCurrentExe() return current end
    function training:setCurrentExercise(key) current=catalog[key] end
    function training:incRegularity()
        local key=check(current,'missing exercise').type
        local level=parent and parent.getPerkLevel and parent:getPerkLevel('Fitness') or 0
        local n=float((state.practice[key] or 0)+gain(level))
        put(key,n<0 and 0 or n>100 and 100 or n)
    end
    function training:initRegularityMapProfession()
        if state.size~=0 or not parent or not parent.getDescriptor then return end
        local desc=parent:getDescriptor()
        if not desc or not desc.isCharacterProfession then return end
        local jobs=CharacterProfession
        local instructor=desc:isCharacterProfession(jobs.FITNESS_INSTRUCTOR)
        local fire=desc:isCharacterProfession(jobs.FIRE_OFFICER)
        local guard=desc:isCharacterProfession(jobs.SECURITY_GUARD)
        if not (fire or instructor or guard) then return end
        local function draw(low,high)
            if ZombRand then return ZombRand(low,high) end
            return random(low,high-1)
        end
        for key in iterate(catalog) do
            local n=draw(7,12)
            if fire then n=draw(10,20) elseif instructor then n=draw(40,60) end
            put(key,n)
        end
    end
    function training:init()
        if next(catalog) then return end
        local source=FitnessExercises and FitnessExercises.exercisesType or defaults
        local exercises={}
        for key,values in iterate(source) do
            exercises[exerciseKey(key)]=exercise(values)
        end
        catalog=exercises
        self:initRegularityMapProfession()
    end
    if view then
        -- Show only the native action's accepted type. A Lua selection cannot
        -- start the repetition clock or submit a completed workout.
        for key,values in iterate(defaults) do catalog[key]=exercise(values) end
        current=catalog[state.exercise]
    end
    return training
end
Fitness={new=function(p)
    return fitnessFor(p,{practice={},size=0,timers={},strain={},active={},last={},ongoing=false})
end,FitnessExercise={new=exercise}}
return function(id,state)
    local p=playerById(id)
    equipment(p,state)
    locations(p)
    local training=fitnessFor(p,state,p:getNutrition())
    function p:getFitness() return training end
    function p:getMechanicsItem(id) return state.mechanics[mechanicKey(id)] end
    local current=p:getNutrition()
    local edits={clear=false,changes={}}
    local function snapshot() return edits end
    local function trim(guid)
        return guid and match(guid,'^[%z\1-\32]*(.-)[%z\1-\32]*$') or ''
    end
    function p:isKnownMediaLine(guid)
        local key=trim(guid)
        return key~='' and state.lines[key]==true
    end
    local function change(guid,known)
        local key=trim(guid)
        if key=='' or (state.lines[key]==true)==known then return end
        assert(#key<=128 and #edits.changes<4096,'invalid media history')
        stage(current,'lines',snapshot)
        state.lines[key]=known or nil
        edits.changes[#edits.changes+1]={key,known}
    end
    function p:addKnownMediaLine(guid) change(guid,true) end
    function p:removeKnownMediaLine(guid) change(guid,false) end
    function p:clearKnownMediaLines()
        stage(current,'lines',snapshot)
        state.lines={}
        edits.clear,edits.changes=true,{}
    end
    local history=historyFor(p,state.craftNames,state.crafts,p:getNutrition())
    function p:getPlayerCraftHistory() return history end
end,independentBodies
"#;

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let player = lua.globals().raw_get::<Function>("getPlayerByOnlineID")?;
    let key = lua.create_function(|_, name: String| {
        let value = name.parse::<i64>().map_err(|_| bad())?;
        Ok(value.to_string())
    })?;
    let float = lua.create_function(|_, n: f32| n.is_finite().then_some(n).ok_or_else(bad))?;
    let equipment = lua.load(EQUIPMENT).set_mode(ChunkMode::Text).call::<Function>((float.clone(),api.clone()))?;
    let locations = lua.load(LOCATIONS).set_mode(ChunkMode::Text).call::<Function>(())?;
    api.raw_set("previewLocations", locations.clone())?;
    let metabolic = lua.globals().raw_get::<Table>("Metabolics")?;
    let defaults = lua.create_table()?;
    use survival::Exercise;
    for value in [Exercise::Squats, Exercise::Pushups, Exercise::Situp, Exercise::Burpees] {
        let exercise = lua.create_table()?;
        let heat = if value == Exercise::Burpees { "FitnessHeavy" } else { "Fitness" };
        exercise.raw_set("type", value.key())?;
        exercise.raw_set("metabolics", metabolic.raw_get::<Table>(heat)?)?;
        exercise.raw_set("stiffness", value.parts())?;
        exercise.raw_set("xpMod", value.scale())?;
        defaults.raw_set(value.key(), exercise)?;
    }
    let gain = lua.create_function(|_, level: u8| Ok(survival::regularity_gain(level)))?;
    let to_units = lua.create_function(|lua, name: String| {
        if name.is_empty() || name.chars().any(char::is_control)
            || name.encode_utf16().count() > 256
        {
            return Err(bad());
        }
        lua.create_sequence_from(name.encode_utf16())
    })?;
    let from_units = lua.create_function(|_, units: Vec<u16>| {
        let text = String::from_utf16(&units).map_err(|_| bad())?;
        if text.is_empty() || text.chars().any(char::is_control) {
            return Err(bad());
        }
        Ok(text)
    })?;
    let (attach, independent) = lua
        .load(METHODS)
        .set_mode(ChunkMode::Text)
        .call::<(Function, Table)>((
            player, key, equipment, api.raw_get::<Function>("stageRecords")?,
            to_units, from_units, defaults, gain, float, locations,
        ))?;
    api.raw_set("independentBodies", independent)?;
    api.raw_set("playerRecords", attach)
}

pub(super) fn expose(
    engine: &Engine,
    id: Identity,
    survival: &survival::Simulation,
    body: &[u8],
    location: (bool, bool, survival::WornEffects),
    exercise: Option<survival::Exercise>,
) -> mlua::Result<()> {
    let lua = &engine.lua;
    let fitness = survival.fitness_view(id.owner).ok_or_else(bad)?;
    let records = survival.record_view(id.owner).ok_or_else(bad)?;
    let history = survival.craft_view(id.owner, body).ok_or_else(bad)?;
    let state = lua.create_table()?;
    state.raw_set("vehicle", location.0)?;
    state.raw_set("room", location.1)?;
    state.raw_set("clothing", location.2.clothing)?;
    state.raw_set("bags", location.2.bags)?;
    state.raw_set("defense", location.2.defense)?;
    state.raw_set("ongoing", fitness.ongoing)?;
    state.raw_set("active", lua.create_sequence_from(fitness.active)?)?;
    let times = lua.create_table()?;
    for (name, stamp) in fitness.last {
        times.raw_set(name, lua.create_sequence_from([(stamp >> 32) as i32, stamp as i32])?)?;
    }
    state.raw_set("last", times)?;
    state.raw_set("exercise", exercise.map(survival::Exercise::key))?;
    state.raw_set("timers", lua.create_table_from(fitness.timers)?)?;
    state.raw_set("strain", lua.create_table_from(fitness.strain)?)?;
    state.raw_set("size", fitness.regularity.len())?;
    state.raw_set("practice", lua.create_table_from(fitness.regularity)?)?;
    let lines = records.known.iter().map(|name| (name.as_str(), true));
    state.raw_set("lines", lua.create_table_from(lines)?)?;
    let mechanics = records
        .mechanics
        .iter()
        .map(|(key, value)| (key.to_string(), *value));
    state.raw_set("mechanics", lua.create_table_from(mechanics)?)?;
    let names = lua.create_table_with_capacity(history.len(), 0)?;
    let entries = lua.create_table_with_capacity(history.len(), 0)?;
    for (name, count, last) in history {
        names.raw_push(name)?;
        let entry = lua.create_table_with_capacity(2, 0)?;
        entry.raw_push(count)?;
        entry.raw_push(last)?;
        entries.raw_push(entry)?;
    }
    state.raw_set("craftNames", names)?;
    state.raw_set("crafts", entries)?;
    engine
        .api
        .raw_get::<Function>("playerRecords")?
        .call::<()>((id.online(), state))
}
