use super::{Lua,Table,ChunkMode};
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>(api.clone())
}

// Faction records in operator scripts are projections. Only the authenticated
// roster transaction can grant membership, accept a transfer or route chat.
const METHODS:&str=r#"
local api=...
local class,methods={},{}
local mt={__index=methods}
local byChannel={}
local factions=ArrayList.new()
Faction=class
class.factions=factions
local function randomColor()
    return ColorInfo.new(ZombRandFloat(0.3,1),ZombRandFloat(0.3,1),ZombRandFloat(0.3,1),1)
end
function class.new(name,owner)
    return setmetatable({name=name,owner=owner,members=ArrayList.new(),invites={},
        color=name and randomColor() or nil},mt)
end
local function user(player)
    if type(player)=='string' then return player end
    return player:getUsername()
end
function class.getFactions() return factions end
function class.getFaction(name)
    for i=0,factions:size()-1 do
        local f=factions:get(i)
        if f.name==name then return f end
    end
    return nil
end
function class.factionExist(name) return class.getFaction(name)~=nil end
function class.tagExist(tag)
    if tag~=nil then
        for i=0,factions:size()-1 do if factions:get(i).tag==tag then return true end end
    end
    return false
end
function class.getPlayerFaction(player)
    local name=user(player)
    for i=0,factions:size()-1 do
        local f=factions:get(i)
        if f:isOwner(name) or f:isMember(name) then return f end
    end
    return nil
end
function class.isAlreadyInFaction(player) return class.getPlayerFaction(player)~=nil end
function class.isInSameFaction(player,other)
    local f=class.getPlayerFaction(player)
    return f~=nil and (f:isOwner(user(other)) or f:isMember(user(other)))
end
function class.canCreateFaction(player)
    local o=getServerOptions()
    if not o:getBoolean('Faction') then return false end
    local days=o:getInteger('FactionDaySurvivedToCreate')
    return days==0 or player:getHoursSurvived()>=days*24
end
function methods:canCreateTag()
    return self.members:size()+1>=getServerOptions():getInteger('FactionPlayersRequiredForTag')
end
function methods:getName() return self.name end
function methods:setName(name) self.name=name end
function methods:getOwner() return self.owner end
function methods:setOwner(name)
    if self.owner and not self:isMember(self.owner) then
        self.members:add(self.owner)
        self.members:remove(name)
    end
    self.owner=name
end
function methods:isOwner(name) return self.owner==name end
function methods:isMember(name) return self.members:contains(name) end
function methods:getPlayers() return self.members end
function methods:addPlayer(name)
    if not class.isAlreadyInFaction(name) then self.members:add(name) end
end
function methods:removePlayer(name) self.members:remove(name) end
function methods:getTag() return self.tag end
function methods:setTag(v) self.tag=v end
function methods:getTagColor() return self.color end
function methods:setTagColor(c)
    c.r,c.g,c.b=math.max(c.r,0.19),math.max(c.g,0.19),math.max(c.b,0.19)
    self.color=c
end
function methods:hasInvite(name) return self.invites[name]==true end
function methods:addInvite(name) self.invites[name]=true end
function methods:removeInvite(name) self.invites[name]=nil end
local function save(self,b)
    b:putUTF(self.name) b:putUTF(self.owner) b:putInt(self.members:size())
    if b:putBoolean(self.tag~=nil) then
        b:putUTF(self.tag)
        local c=self.color
        b:putFloat(c.r) b:putFloat(c.g) b:putFloat(c.b)
    end
    for i=0,self.members:size()-1 do b:putUTF(self.members:get(i)) end
end
function methods:save(out) save(self,out.bb or out) end
function methods:writeToBuffer(out,remove)
    local b=out.bb or out
    save(self,b)
    b:putBoolean(remove)
end
function methods:load(input,version)
    assert(version<=251,'future faction record')
    local b=api.bufferCursor(input)
    local name,owner,count=b:getUTF(),b:getUTF(),b:getInt()
    assert(count>=0 and count<=math.floor(b:remaining()/2),'invalid faction count')
    local tag,color
    if b:getBoolean() then
        tag=b:getUTF()
        color=ColorInfo.new(b:getFloat(),b:getFloat(),b:getFloat(),1)
    else color=randomColor() end
    local members=ArrayList.new()
    for i=1,count do members:add(b:getUTF()) end
    self.name,self.owner,self.tag,self.members=name,owner,tag,members
    self:setTagColor(color)
    input:position(b:position())
end
function api.projectFactions(rows)
    local current={}
    factions:clear()
    for _,row in ipairs(rows) do
        local f=byChannel[row.channel] or class.new(row.name,row.owner)
        current[row.channel]=f
        f.name,f.owner,f.tag=row.name,row.owner,row.tag
        if row.color then
            local color=ColorInfo.new()
            color:setABGR(row.color)
            f:setTagColor(color)
        end
        f.members:clear()
        for _,member in ipairs(row.members) do f.members:add(member) end
        f.invites={}
        for _,name in ipairs(row.invites) do f.invites[name]=true end
        factions:add(f)
    end
    byChannel=current
end
"#;
