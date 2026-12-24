//! Attach ordered perk and descriptor views after constructing the active
//! player's existing XP callbacks. Awards still enter the script checkpoint.
use super::*;

// Keep the bridge's accepted grant keys private. Factory objects and the
// previous string keys both resolve through the same XP callbacks.
const PERKS: &str = r#"
local ids,active,passive,cost,parsePerks=...
local data,byId,byIndex,byName,ordered={},{},{},{},{}
local check,kind,attach,pick=assert,type,setmetatable,select
local nextId=#ids
local methods={}
function methods:getId() return data[self].id end
methods.toString=methods.getId
function methods:index() return data[self].ordinal end
function methods:isCustom() return data[self].custom end
function methods:setCustom()
    local detail=check(data[self],'unknown perk')
    check(detail.dynamic,'cannot reclassify a native perk')
    detail.custom=true
end
function methods:isPassiv() return data[self].passiv end
function methods:getParent() return data[self].parent end
function methods:getName() return data[self].name end
function methods:getType() return self end
function methods:getXpForLevel(level)
    if level<1 or level>10 or level%1~=0 then return -1 end
    return data[self].costs[level] or 0
end
function methods:getTotalXpForLevel(level)
    local total,costs=0,data[self].costs
    for n=1,math.min(10,level) do total=total+(costs[n] or 0) end
    return total
end
for n=1,10 do
    local key='xp'..n
    methods['getXp'..n]=function(self) return data[self][key] end
end
local mt={__metatable=false,__tostring=methods.getId,
    __newindex=function() error('read-only perk') end,
    __index=function(self,key)
        if key~='costs' then return methods[key] or data[self][key] end
    end}
for i,id in ipairs(ids) do
    local p=setmetatable({},mt)
    byId[id],byIndex[i-1]=p,p
    local detail={id=id,ordinal=i-1,translation=id,name=id,parent=byId.None,
        passiv=false,custom=false,costs={}}
    for n=1,10 do detail['xp'..n]=0 end
    data[p]=detail
end
data[byId.None].parent=byId.None
local function register(id,translation,parent,isPassive)
    local p=byId[id]
    local detail=data[p]
    detail.parent,detail.translation=byId[parent],translation
    detail.passiv=isPassive or false
    detail.costs=isPassive and passive or active
    for n=1,10 do detail['xp'..n]=detail.costs[n] end
    ordered[#ordered+1]=p
end
register('Combat','CombatMelee','None')
register('Axe','Axe','Combat')
register('Blunt','Blunt','Combat')
register('SmallBlunt','SmallBlunt','Combat')
register('LongBlade','LongBlade','Combat')
register('SmallBlade','SmallBlade','Combat')
register('Spear','Spear','Combat')
register('Maintenance','Maintenance','Combat')
register('Firearm','CombatFirearms','None')
register('Aiming','Aiming','Firearm')
register('Reloading','Reloading','Firearm')
register('Crafting','Crafting','None')
register('Woodwork','Carpentry','Crafting')
register('Carving','Carving','Crafting')
register('Cooking','Cooking','Crafting')
register('Electricity','Electricity','Crafting')
register('Doctor','Doctor','Survivalist')
register('Glassmaking','Glassmaking','Crafting')
register('FlintKnapping','FlintKnapping','Crafting')
register('Masonry','Masonry','Crafting')
register('Blacksmith','Blacksmith','Crafting')
register('Mechanics','Mechanics','Crafting')
register('Pottery','Pottery','Crafting')
register('Tailoring','Tailoring','Crafting')
register('MetalWelding','MetalWelding','Crafting')
register('Survivalist','Survivalist','None')
register('Fishing','Fishing','Survivalist')
register('PlantScavenging','Foraging','Survivalist')
register('Tracking','Tracking','Survivalist')
register('Trapping','Trapping','Survivalist')
register('PhysicalCategory','PhysicalCategory','None')
register('Fitness','Fitness','PhysicalCategory',true)
register('Strength','Strength','PhysicalCategory',true)
register('Agility','Agility','None')
register('Lightfoot','Lightfooted','PhysicalCategory')
register('Nimble','Nimble','PhysicalCategory')
register('Sprinting','Sprinting','PhysicalCategory')
register('Sneak','Sneaking','PhysicalCategory')
register('FarmingCategory','FarmingCategory','None')
register('Farming','Farming','FarmingCategory')
register('Husbandry','Husbandry','FarmingCategory')
register('Butchering','Butchering','FarmingCategory')
local public={}
for id,name in pairs(Perks) do public[id]=name end
function public.getMaxIndex() return data[byId.MAX].ordinal end
function public.fromIndex(i) return byIndex[i] end
function public.FromString(id) return byId[id] or byId.MAX end
Perks=public
local factory={PerkList={
    get=function(_,i) return ordered[i+1] end,
    size=function() return #ordered end,
    isEmpty=function() return #ordered==0 end
}}
function factory.getPerk(key) return data[key] and key or byId[key] end
function factory.getPerkFromName(name) return byName[name] end
function factory.getPerkName(key)
    local p=factory.getPerk(key)
    return p and data[p].name
end
function factory.initTranslations()
    local names={}
    for _,p in ipairs(ordered) do
        local detail=data[p]
        local key='IGUI_perks_'..detail.translation
        detail.name=getText and getText(key) or key
        names[detail.name]=p
    end
    byName=names
end
local function newPerk(id,parent)
    check(kind(id)=='string' and #id>0 and #id<=128 and not byId[id],'duplicate or invalid perk')
    check(nextId<256 and (parent==nil or data[parent]),'invalid parent or full perk catalog')
    local p=attach({},mt)
    local detail={id=id,ordinal=nextId,translation=id,name=id,parent=parent or byId.None,
        passiv=false,custom=false,dynamic=true,costs={}}
    for i=1,10 do detail['xp'..i]=0 end
    byId[id],byIndex[nextId],data[p]=p,p,detail
    nextId=nextId+1
    data[byId.MAX].ordinal=nextId
    return p
end
factory.Perk={new=newPerk}
factory.Perks=public
Perk=factory.Perk
function factory.AddPerk(p,translation,...)
    p=factory.getPerk(p)
    local detail=check(data[p],'unknown perk')
    check(detail.dynamic and byId[detail.id]==p and kind(translation)=='string','invalid custom perk')
    local count,first=pick('#',...),pick(1,...)
    local offset,parent=0,byId.None
    if kind(first)~='number' then
        offset,parent=1,check(factory.getPerk(first),'unknown perk parent')
    end
    local n=count-offset
    check(n==10 or n==11 and kind(pick(count,...))=='boolean','invalid perk costs')
    local amounts={}
    for i=1,10 do
        local points=pick(offset+i,...)
        amounts[i]=cost(points)
    end
    local key='IGUI_perks_'..translation
    detail.translation,detail.name,detail.parent=translation,getText and getText(key) or key,parent
    detail.passiv,detail.costs=n==11 and pick(count,...) or false,amounts
    for i=1,10 do detail['xp'..i]=amounts[i] end
    byName[detail.name],ordered[#ordered+1]=p,p
    return p
end
function factory.Reset()
    nextId=0
    for i=255,0,-1 do
        local p=byIndex[i]
        if p and data[p].custom then
            local detail=data[p]
            byId[detail.id],byIndex[i]=nil,nil
            if public[detail.id]==p then public[detail.id]=nil end
        elseif p and p~=byId.MAX and nextId==0 then
            nextId=i+1
        end
    end
    local retained={}
    for i=1,#ordered do
        if not data[ordered[i]].custom then retained[#retained+1]=ordered[i] end
    end
    ordered=retained
    data[byId.MAX].ordinal=nextId
    factory.initTranslations()
end
local declarations={}
local function custom(id)
    local points={length=10}
    for i=0,9 do points[i]=0 end
    return {id=id,parent='None',passive=false,xp=points}
end
CustomPerk={new=custom}
local loader={}
function loader:parse(contents)
    local parsed=parsePerks(contents)
    check(#parsed+#declarations<=256,'too many custom perks')
    for i=1,#parsed do
        local spec=parsed[i]
        local item=custom(spec.id)
        item.parent,item.translation,item.passive=spec.parent,spec.translation,spec.passive
        for n=1,10 do item.xp[n-1]=spec.xp[n] end
        declarations[#declarations+1]=item
    end
end
function loader:init()
    -- Resolve forward parent references before assigning the curves. No
    -- file is opened from Lua and no custom ID enters the server XP whitelist.
    local needed,unique=0,{}
    for i=1,#declarations do
        local id=declarations[i].id
        local p=byId[id]
        check((not p and not public[id]) or p and data[p].dynamic,'reserved perk id')
        if not p and not unique[id] then unique[id],needed=true,needed+1 end
    end
    check(nextId+needed<=256,'too many custom perks')
    for i=1,#declarations do
        local id=declarations[i].id
        if not byId[id] then newPerk(id):setCustom() end
    end
    for i=1,#declarations do
        local spec=declarations[i]
        local parent=byId[spec.parent]
        if not parent or parent==byId.MAX then parent=byId.None end
        local xp=spec.xp
        factory.AddPerk(byId[spec.id],spec.translation,parent,
            xp[0],xp[1],xp[2],xp[3],xp[4],xp[5],xp[6],xp[7],xp[8],xp[9],spec.passive)
    end
end
function loader:initLua()
    for i=1,#declarations do
        local id=declarations[i].id
        public[id]=byId[id]
    end
end
CustomPerks={instance=loader,Reset=function() declarations={} end}
factory.initTranslations()
PerkFactory=factory
local function skillId(key) return data[key] and data[key].id or key end
local grant=addXp
function addXp(p,key,amount,raw) return grant(p,skillId(key),amount,raw) end
local multiplierGrant=addXpMultiplier
function addXpMultiplier(p,key,value,low,high)
    return multiplierGrant(p,skillId(key),value,low,high)
end
return skillId
"#;

const METHODS: &str = r#"
local playerById,skillId,excludeBook,unit,float,api,learningRate=...
local attach,iterate=setmetatable,pairs
local check,floor,kind=assert,math.floor,type
local lookup=PerkFactory.getPerk
local function integer(n)
    check(kind(n)=='number' and n>=-2147483648 and n<=2147483647 and n==floor(n),'invalid XP integer')
    return n
end
local mapMethods={}
function mapMethods:get(key) return self.values[skillId(key)] end
function mapMethods:containsKey(key) return self.values[skillId(key)]~=nil end
function mapMethods:size() return self.count end
function mapMethods:isEmpty() return self.count==0 end
local mapMT={__index=mapMethods,__metatable=false}
local function map(values)
    local n=0
    for _ in iterate(values) do n=n+1 end
    return attach({values=values,count=n},mapMT)
end
local list={}
function list:get(i) return self[i+1] end
function list:size() return #self end
function list:isEmpty() return #self==0 end
local listMT={__index=list,__metatable=false}
local function level(item) return item.level end
local infoMT={__index={getLevel=level},__metatable=false}
local xpMethods={getLevel=level}
function xpMethods:getTotalXp() return self.totalXp end
function xpMethods:getMultiplierMap() return self.xpMapMultiplier end
function xpMethods:getMultiplier(skill)
    local boost=self.xpMapMultiplier:get(skill)
    return boost and boost.multiplier or 0
end
function xpMethods:getPerkBoost(skill) return self.training:get(skill) or 0 end
local xpMT={__index=xpMethods,__metatable=false}

-- Constructing an XP object creates private perk and multiplier maps. It
-- never attaches a new progression record to an admitted character.
local detached=attach({},{__index=xpMethods})
local detachedMT={__index=detached,__metatable=false}
local function assign(target,skill,value)
    local key=skillId(skill)
    local old=target.values[key]
    if old==nil and value~=nil then target.count=target.count+1 end
    if old~=nil and value==nil then target.count=target.count-1 end
    target.values[key]=value
end
local function multiplier()
    return {multiplier=0,minLevel=0,maxLevel=0}
end
function detached:addXpMultiplier(key,value,lo,hi)
    local skill=check(lookup(key),'unregistered perk')
    local boost=self.xpMapMultiplier:get(skill) or multiplier()
    boost.multiplier,boost.minLevel,boost.maxLevel=float(value),integer(lo),integer(hi)
    assign(self.xpMapMultiplier,skill,boost)
end
function detached:getPerkBoost(key)
    local boosts=api.previewActorBoosts(self.chr) or self.training
    return boosts:get(key) or 0
end
function detached:setPerkBoost(key,value)
    local skill=lookup(key)
    if not skill or skill:getId()=='None' or skill:getId()=='MAX' then return end
    local n=integer(value)
    local bonus=n>0 and math.min(10,n) or nil
    local boosts=api.previewActorBoosts(self.chr)
    if boosts then boosts:put(skill,bonus) else assign(self.training,skill,bonus) end
end
function detached:setLevel(value) self.level=integer(value) end
function detached:setTotalXP(value) self.totalXp=float(value) end
function detached:getXP(key) return self.xpMap:get(key) or 0 end
function detached:setXPToLevel(key,n)
    local skill=lookup(key)
    if skill and skill:getXpForLevel(1)>0 then
        assign(self.xpMap,skill,float(skill:getTotalXpForLevel(integer(n))))
    end
end
local previewOwners=attach({},{__mode='kv'})
function api.ownsPreviewXP(actor,xp) return previewOwners[xp]==actor end
local function newXP(owner,character)
    local training={}
    local desc=owner and owner.getDescriptor and owner:getDescriptor()
    if desc and desc.getXPBoostMap then
        local source=desc:getXPBoostMap()
        for key,value in iterate(source.values) do training[key]=value end
    end
    local chr=character or owner
    local traits=chr and chr.getCharacterTraits and chr:getCharacterTraits() or CharacterTraits.new()
    local order=owner and owner.getPerkList and owner:getPerkList() or attach({},listMT)
    local xp=attach({chr=chr,traits=traits,perkList=order,level=0,lastlevel=0,totalXp=0,
        training=map(training),xpMap=map({}),xpMapMultiplier=map({})},detachedMT)
    if owner==chr then previewOwners[xp]=owner end
    return xp
end
local awarding=attach({},{__mode='k'})
local function sandboxRate(id)
    local settings=getSandboxOptions()
    local toggle=settings:getOptionByName('MultiplierConfig.GlobalToggle')
    local field=toggle and not toggle:getValue() and id or 'Global'
    local entry=settings:getOptionByName('MultiplierConfig.'..field)
    return entry and float(entry:getValue()) or 1
end
local function applyPreviewAward(actor,xp,skill,amount,boosted,checkOnly)
    if actor:isAsleep() or skill:getXpForLevel(1)<=0 then return false end
    local old=xp:getXP(skill)
    local cap=skill:getTotalXpForLevel(10)
    if cap<=0 or old<0 or old>cap then return false end
    if amount>=0 and old==cap then return true end
    local boost=xp.xpMapMultiplier:get(skill)
    if boosted then
        local id=skill:getId()
        local traits=CharacterTrait
        local rate=learningRate(id,math.min(3,math.max(0,xp:getPerkBoost(skill))),
            actor:hasTrait(traits.FAST_LEARNER),actor:hasTrait(traits.SLOW_LEARNER),
            actor:hasTrait(traits.PACIFIST),actor:hasTrait(traits.CRAFTY))
        amount=float(amount*rate)
        if boost and boost.multiplier>1 then amount=float(amount*boost.multiplier) end
        amount=float(amount*sandboxRate(id))
    end
    local nextXP=float(old+amount)
    if nextXP<0 then nextXP,amount=0,-old
    elseif nextXP>cap then nextXP,amount=cap,float(cap-old) end
    local expires=false
    if boost then
        local low=skill:getTotalXpForLevel(boost.minLevel-1)
        local high=skill:getTotalXpForLevel(boost.maxLevel)
        expires=old>=low and nextXP<low or old<high and nextXP>=high
    end
    local level=actor:getPerkLevel(skill)
    local target=level
    while target<10 do
        local threshold=skill:getTotalXpForLevel(target+1)
        if old>=threshold or nextXP<threshold then break end
        target=target+1
    end
    while target>0 do
        local threshold=skill:getTotalXpForLevel(target)
        if old<threshold or nextXP>=threshold then break end
        target=target-1
    end
    if checkOnly then return true end
    if not api.previewActorXP(actor) then actor:setXp(xp) end
    if api.previewActorXP(actor)~=xp then return false end
    assign(xp.xpMap,skill,nextXP)
    if expires then assign(xp.xpMapMultiplier,skill,nil) end
    -- Commit the points before callbacks. Bound the number of notifications
    -- even if a listener edits the independent character's level.
    for i=level+1,target do actor:LevelPerk(skill) end
    for i=level-1,target,-1 do actor:LoseLevel(skill) end
    api.fire('AddXP',actor,skill,amount)
    return true
end
local function previewAward(actor,key,value,checkOnly,boosted,expected)
    if not api.isPreviewActor(actor) or awarding[actor] then return false end
    local skill=lookup(key)
    if not skill or kind(value)~='number' or value~=value or math.abs(value)>3.4028234663852886e38 then
        return false
    end
    local xp=api.previewActorXP(actor)
    if expected and xp~=expected or xp and previewOwners[xp]~=actor then return false end
    awarding[actor]=true
    -- The enclosing host call owns the error boundary and instruction budget.
    local result=applyPreviewAward(actor,xp or newXP(actor),skill,float(value),boosted,checkOnly)
    awarding[actor]=nil
    return result
end
function api.previewAwardXP(actor,key,value,checkOnly)
    return previewAward(actor,key,value,checkOnly,true)
end
function detached:AddXP(key,amount,callLua,doBoost,remote,haloText)
    -- Only the extended overloads run for a non-player character.
    if remote~=nil then previewAward(previewOwners[self],key,amount,false,doBoost,self) end
end
local char,byte,join,sort=string.char,string.byte,table.concat,table.sort
local function signed(n)
    local b=integer(n)%256
    return b>=128 and b-256 or b
end
local function bytes(output,text)
    for i=1,#text do output:put(signed(byte(text,i))) end
end
local function savePerk(output,skill)
    local text=skill and skillId(skill) or ''
    check(kind(text)=='string' and #text<=32767,'invalid perk name')
    output:putShort(#text)
    bytes(output,text)
end
local function loadPerk(input)
    local length=integer(input:getShort())
    check(length>=0 and length<=32767,'invalid perk name')
    local text={}
    for i=1,length do text[i]=char(integer(input:get())%256) end
    local skill=lookup(join(text))
    if skill and skill:getId()~='MAX' then return skill end
end
local function count(input)
    local n=integer(input:getInt())
    check(n>=0 and n<=4096,'invalid perk count')
    return n
end
local function sortedMap(output,values,emit)
    local keys={}
    for key in iterate(values) do keys[#keys+1]=key end
    sort(keys)
    output:putInt(#keys)
    for i=1,#keys do
        savePerk(output,keys[i])
        emit(values[keys[i]])
    end
end
function detached:save(output)
    self.traits:save(output)
    output:putFloat(self.totalXp)
    output:putInt(self.level)
    output:putInt(self.lastlevel)
    sortedMap(output,self.xpMap.values,function(n) output:putFloat(n) end)
    local order=self.perkList
    output:putInt(order:size())
    for i=0,order:size()-1 do
        local info=order:get(i)
        savePerk(output,info.perk)
        output:putInt(info.level)
    end
    sortedMap(output,self.xpMapMultiplier.values,function(boost)
        output:putFloat(boost.multiplier)
        output:put(signed(boost.minLevel))
        output:put(signed(boost.maxLevel))
    end)
end
function detached:load(input,version)
    local traits=CharacterTraits.new()
    traits:load(input)
    local total,level,previous=float(input:getFloat()),integer(input:getInt()),integer(input:getInt())
    local points,order,boosts=map({}),ArrayList.new(),map({})
    for i=1,count(input) do
        local key,value=loadPerk(input),float(input:getFloat())
        if key then assign(points,key,value) end
    end
    for i=1,count(input) do
        local key,value=loadPerk(input),integer(input:getInt())
        if key then order:add(attach({perk=key,level=value},infoMT)) end
    end
    for i=1,count(input) do
        local key,value=loadPerk(input),float(input:getFloat())
        local lo,hi=signed(input:get()),signed(input:get())
        if key then assign(boosts,key,{multiplier=value,minLevel=lo,maxLevel=hi}) end
    end
    local chr=self.chr
    if chr and chr.getXpForLevel and total>chr:getXpForLevel(level+1) then
        total=float(chr:getXpForLevel(level))
    end
    -- Never route an imported stream into live progression or grant callbacks.
    self.traits,self.totalXp,self.level,self.lastlevel=traits,total,level,previous
    self.xpMap,self.perkList,self.xpMapMultiplier=points,order,boosts
    api.loadPreviewXP(chr,self)
end
IsoGameCharacter=IsoGameCharacter or {}
IsoGameCharacter.XP={new=newXP}
IsoGameCharacter.PerkInfo={new=function() return attach({level=0},infoMT) end}
IsoGameCharacter.XPMultiplier={new=multiplier}

local descriptor={}
function descriptor:getForename() return self.first end
function descriptor:getSurname() return self.last end
function descriptor:getFullname() return self.first..' '..self.last end
function descriptor:getTorso() return self.torso end
function descriptor:getVoicePrefix() return self.voice end
function descriptor:getVoicePitch() return self.pitch end
function descriptor:getVoiceType() return self.voiceType end
function descriptor:getID() return self.id end
function descriptor:isFemale() return self.female end
function descriptor:getInstance() return self.player end
function descriptor:getXPBoostMap() return self.training end
local descriptorMT={__index=descriptor,__metatable=false}
return function(id,state,order,d)
    local p=playerById(id)
    local xp=attach(p:getXp(),xpMT)
    local levelOf,points,grant=p.getPerkLevel,xp.getXP,xp.AddXP
    p.getPerkLevel=function(self,key) return levelOf(self,skillId(key)) end
    xp.getXP=function(self,key) return points(self,skillId(key)) end
    p.getPerkToUnit=function(self,key)
        local skill=check(lookup(key),'unregistered perk')
        local id=skillId(skill)
        return unit(id,levelOf(self,id),points(xp,id))
    end
    xp.AddXP=function(self,key,amount,raw,doBoost,remote,halo)
        -- Three/four-argument forms carry noMultiplier. In the extended
        -- signatures the fourth argument instead enables the boost.
        if remote~=nil then raw=not doBoost end
        return grant(self,skillId(key),amount,raw)
    end
    -- Copy the exact committed image. It includes opaque trait keys and
    -- unexposed perks which must survive an active snapshot save.
    xp.save=function(_,output) bytes(output,state.image) end
    xp.AddXPNoMultiplier=function(self,key,amount)
        grant(self,skillId(key),amount,false)
        excludeBook()
    end
    xp.totalXp,xp.level,xp.lastlevel=state.total,state.level,state.previous
    xp.xpMap=map(state.points)
    xp.xpMapMultiplier=map(state.multipliers)
    xp.training=map(state.training)
    local bySkill={}
    for i=1,#order do
        local info=attach(order[i],infoMT)
        bySkill[info.perk]=info
    end
    attach(order,listMT)
    p.getPerkInfo=function(_,key) return bySkill[skillId(key)] end
    p.getPerkList=function() return order end
    p.getXp=function() return xp end
    p.getDescriptor=function() return d end
    p.isKnownPoison=api.knownFood
    if d then
        attach(d,descriptorMT)
        d.training,d.player=xp.training,p
        p.getFullName=function() return d:getFullname() end
        p.getVoiceType=function() return d.voiceType end
        p.getVoicePitch=function() return d.pitch end
        p.isFemale=function() return d.female end
    else
        p.getFullName,p.getVoiceType,p.getVoicePitch,p.isFemale=nil,nil,nil,nil
    end
end
"#;

const LEVELS: &str = r#"
local attach,playerById,base,threshold,last,multiplier,float,api=...
local scales=setmetatable({},{__mode='k'})
local function count() return last end
local function factor(player) return scales[player] or multiplier end
local function scale(player,value) scales[player]=float(value) end
local function required(player,n) return threshold(n,factor(player)) end
local function levels(player,n)
    if n~=nil then return base(n) end
    local result={length=last}
    for i=0,last-1 do result[i]=base(i) end
    return result
end
IsoGameCharacter.getLevelUpLevels=levels
local function initialize(p)
    p.getLevelUpLevels=levels
    p.getXpForLevel=required
    p.getLevelMaxForXp=count
    p.getLevelUpMultiplier=factor
    p.setLevelUpMultiplier=scale
end
api.previewLevels=initialize
return function(id,...)
    attach(id,...)
    initialize(playerById(id))
end
"#;

fn parse_perk(
    lua: &Lua,
    id: &str,
    fields: &std::collections::HashMap<&str, &str>,
) -> mlua::Result<Table> {
    if id.len() > 128 || id.chars().any(char::is_control) {
        return Err(bad());
    }
    let value = |key: &str| fields.get(key).copied().filter(|s| !s.is_empty());
    let passive = value("passive").is_some_and(|s| {
        s.eq_ignore_ascii_case("true") || matches!(s, "1" | "1.0")
    });
    let spec = lua.create_table()?;
    spec.raw_set("id", id)?;
    spec.raw_set("parent", value("parent").unwrap_or("None"))?;
    spec.raw_set("translation", value("translation").unwrap_or(id))?;
    spec.raw_set("passive", passive)?;
    let costs = (1..=10).map(|i| {
        value(&format!("xp{i}")).and_then(|s| s.parse::<i32>().ok())
            .unwrap_or_default().max(0)
    });
    spec.raw_set("xp", lua.create_sequence_from(costs)?)?;
    Ok(spec)
}

// Parse the comma-terminated version-one perk format from a supplied
// definition string. Filesystem paths are never accepted by this API.
fn parse_perks(lua: &Lua, text: String) -> mlua::Result<Table> {
    if text.len() > 262_144 {
        return Err(bad());
    }
    let mut clean = String::with_capacity(text.len());
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    let mut depth = 0usize;
    while let Some(ch) = chars.next() {
        if ch == '/' && chars.peek() == Some(&'*') {
            chars.next();
            depth += 1;
        } else if ch == '*' && chars.peek() == Some(&'/') {
            chars.next();
            depth = depth.checked_sub(1).ok_or_else(bad)?;
        } else if depth == 0 {
            clean.push(ch);
        }
    }
    if depth != 0 {
        return Err(bad());
    }
    let rows = lua.create_table()?;
    let mut fields = std::collections::HashMap::new();
    let mut version = None;
    let mut current = None;
    let mut remaining = clean.as_str();
    while let Some(end) = remaining.find([',', '{', '}']) {
        let token = remaining[..end].trim();
        let delimiter = remaining.as_bytes()[end];
        remaining = &remaining[end+1..];
        match delimiter {
            b'{' if current.is_none() => {
                let mut header = token.split_ascii_whitespace();
                if !header.next().is_some_and(|s| s.eq_ignore_ascii_case("perk")) {
                    return Err(bad());
                }
                current = Some(header.next().unwrap_or_default());
            }
            b'}' => {
                let id = current.take().ok_or_else(bad)?;
                if !id.is_empty() {
                    if rows.raw_len() >= 256 {
                        return Err(bad());
                    }
                    rows.raw_push(parse_perk(lua, id, &fields)?)?;
                }
                fields.clear();
            }
            b',' => {
                if let Some((key, value)) = token.split_once('=') {
                    if current.is_some() {
                        fields.entry(key.trim()).or_insert(value.trim());
                    } else if key.trim() == "VERSION" && version.is_none() {
                        version = Some(value.trim().parse::<i32>().map_err(|_| bad())?);
                    }
                }
            }
            _ => return Err(bad()),
        }
    }
    if current.is_some() || version != Some(1) || !remaining.trim().is_empty() {
        return Err(bad());
    }
    Ok(rows)
}

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    use survival::progression::{global, perk_costs, PERK_IDS};
    let player = lua.globals().raw_get::<Function>("getPlayerByOnlineID")?;
    let skill_id = lua
        .load(PERKS)
        .set_mode(ChunkMode::Text)
        .call::<Function>((
            lua.create_sequence_from(PERK_IDS.iter().copied())?,
            lua.create_sequence_from(perk_costs("Cooking"))?,
            lua.create_sequence_from(perk_costs("Fitness"))?,
            lua.create_function(|_, value: i32| Ok((value as f32 * 1.5) as i32))?,
            lua.create_function(parse_perks)?,
        ))?;
    api.raw_set("xpPerk", lua.globals().raw_get::<Table>("PerkFactory")?
        .raw_get::<Function>("getPerk")?)?;
    let unit = lua.create_function(|_, (skill, level, points): (String, u8, f32)| {
        survival::progression::perk_unit(&skill, level, points).ok_or_else(bad)
    })?;
    let learning_rate = lua.create_function(
        |_, (skill, training, fast, slow, pacifist, crafty): (String, u8, bool, bool, bool, bool)| {
            Ok(survival::progression::experience_scale(
                &skill, training, fast, slow, pacifist, crafty,
            ))
        },
    )?;
    let float = lua.create_function(|_, value: f32| value.is_finite().then_some(value).ok_or_else(bad))?;
    let attach = lua
        .load(METHODS)
        .set_mode(ChunkMode::Text)
        .call::<Function>((player.clone(), skill_id, api.raw_get::<Function>("excludeBook")?,
            unit, float.clone(), api.clone(), learning_rate))?;
    let base = lua.create_function(|_, n: i32| global::base_points(n).ok_or_else(bad))?;
    let threshold = lua.create_function(|_, (n, scale): (i32, f32)| {
        global::scaled_requirement(n, scale).ok_or_else(bad)
    })?;
    let attach = lua
        .load(LEVELS)
        .set_mode(ChunkMode::Text)
        .call::<Function>((
            attach,
            player,
            base,
            threshold,
            global::LEVEL_COUNT,
            global::MULTIPLIER,
            float,
            api.clone(),
        ))?;
    api.raw_set("progressView", attach)
}

pub(super) fn expose(
    engine: &Engine,
    id: Identity,
    survival: &survival::Simulation,
    body: &[u8],
) -> mlua::Result<()> {
    let lua = &engine.lua;
    let view = survival.skill_view(id.owner, body).ok_or_else(bad)?;
    let state = lua.create_table()?;
    state.raw_set("image", lua.create_string(view.image)?)?;
    state.raw_set("total", view.total)?;
    state.raw_set("level", view.level)?;
    state.raw_set("previous", view.previous)?;
    state.raw_set("points", lua.create_table_from(view.points)?)?;
    state.raw_set("training", lua.create_table_from(view.boosts)?)?;
    let multipliers = lua.create_table()?;
    for (key, multiplier, lo, hi) in view.multipliers {
        let boost = lua.create_table()?;
        boost.raw_set("multiplier", multiplier)?;
        boost.raw_set("minLevel", lo)?;
        boost.raw_set("maxLevel", hi)?;
        multipliers.raw_set(key, boost)?;
    }
    state.raw_set("multipliers", multipliers)?;
    let order = lua.create_table_with_capacity(view.levels.len(), 0)?;
    for (key, level) in view.levels {
        let info = lua.create_table()?;
        info.raw_set("perk", key)?;
        info.raw_set("level", level)?;
        order.raw_push(info)?;
    }
    let descriptor = if let Some(d) = view.descriptor {
        let item = lua.create_table()?;
        item.raw_set("id", d.id)?;
        item.raw_set("first", d.first)?;
        item.raw_set("last", d.last)?;
        item.raw_set("torso", d.torso)?;
        item.raw_set("profession", d.profession)?;
        item.raw_set("female", d.female)?;
        item.raw_set("voice", d.voice)?;
        item.raw_set("pitch", d.pitch)?;
        item.raw_set("voiceType", d.voice_type)?;
        Some(item)
    } else {
        None
    };
    engine.api.raw_get::<Function>("progressView")?.call::<()>((
        id.online(),
        state,
        order,
        descriptor,
    ))
}
impl Engine {
    // All callbacks in the chain share the enclosing VM's instruction
    // budget. A grant may affect a second skill, but a listener cannot
    // grant the originating player and skill again in that chain.
    pub(in crate::server) fn deliver_progress(&mut self, host: &mut Host<'_>) -> mlua::Result<()> {
        if !host.survival.has_notices() {
            return Ok(());
        }
        let lists = self.api.raw_get::<Table>("xpCallbacks")?;
        let awards = lists.raw_get::<Table>(1)?;
        let levels = lists.raw_get::<Table>(2)?;
        let imports = lists.raw_get::<Table>(3)?;
        let fire = self.api.raw_get::<Function>("fire")?;
        let perk = self.api.raw_get::<Function>("xpPerk")?;
        let mut visited = std::collections::BTreeSet::new();
        for _ in 0..32 {
            if !host.survival.has_notices() { return Ok(()) }
            let pending = host.survival.take_notices(&host.live).map_err(mlua::Error::external)?;
            if pending.is_empty() { return Ok(()) }
            if !pending.iter().any(|(_, n)| {
                if n.loaded {
                    imports.raw_len() != 0
                } else {
                    (levels.raw_len() != 0 && n.before != n.after)
                        || (awards.raw_len() != 0 && n.amount != 0.)
                }
            }) {
                return Ok(());
            }
            self.players(&host.world, &host.live, &host.survival, &host.fleet)?;
            for (id, n) in pending {
                visited.insert((id, n.skill.to_owned()));
                let player = self.player(id)?;
                let key = perk.call::<Table>(n.skill)?;
                if n.loaded {
                    fire.call::<()>(("LogLevelPerk", player, key, n.after, false))?;
                    continue;
                }
                let mut level = n.before;
                let gain = level < n.after;
                while level != n.after {
                    level = if gain { level + 1 } else { level - 1 };
                    fire.call::<()>(("LevelPerk", player.clone(), key.clone(), level, gain))?;
                }
                if n.amount != 0. {
                    fire.call::<()>(("AddXP", player, key, n.amount))?;
                }
            }
            self.publish_commands(host, Some(&mut visited))?;
        }
        if host.survival.has_notices() { Err(bad()) } else { Ok(()) }
    }
}
