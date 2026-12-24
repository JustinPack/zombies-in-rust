use super::{ChunkMode,Lua,Table};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>((api.clone(),lua.create_function(|_,value:f32|Ok(value))?))
}

const METHODS:&str=r#"
local api,single=...
local record,pool={},{}
local labels={admin="Admin",moderator="Moderator",overseer="Overseer",gm="GM",observer="Observer"}
local function short(v) return (v+32768)%65536-32768 end
WorldMapRemotePlayer={new=function(id)
    return setmetatable({onlineId=short(id),revision=0,user="???",first="???",last="???",
        role="None",power=0,x=0,y=0,invisible=false,disguised=false,full=false,seeHidden=false},{__index=record})
end}
function record:setPosition(x,y) self.x,self.y=single(x),single(y) end
function record:setFullData(revision,user,first,last,role,power,x,y,invisible,disguised,seeHidden)
    self.revision,self.user,self.first,self.last=short(revision),user,first,last
    self.role,self.power,self.invisible,self.disguised=role,power,invisible,disguised
    self.seeHidden,self.full=seeHidden,true
    self:setPosition(x,y)
end
function record:setPlayer(player)
    local desc,role=player:getDescriptor(),player:getRole()
    local user,first,last=player:getUsername(),desc:getForename(),desc:getSurname()
    local name=role:getName()
    local hidden=player.isInvisible and player:isInvisible() or false
    local disguised=player.usernameDisguised==true
    if self.user~=user or self.first~=first or self.last~=last or self.role~=name
        or self.invisible~=hidden or self.disguised~=disguised then
        self.revision=short(self.revision+1)
    end
    if self.role~=name then
        self.role,self.power=name,role:getCapabilities():size()
        self.seeHidden=role:hasCapability(api.enumClass("zombie.characters.Capability").SeesInvisiblePlayers)
    end
    self.user,self.first,self.last=user,first,last
    self.invisible,self.disguised=hidden,disguised
    self:setPosition(player:getX(),player:getY())
end
function record:getOnlineID() return self.onlineId end
function record:getUsername(showFirst) return self.user end
function record:getForename() return self.first end
function record:getSurname() return self.last end
function record:getX() return self.x end
function record:getY() return self.y end
function record:getChangeCount() return self.revision end
function record:getAccessLevel() return labels[self.role] or "None" end
function record:getAccessLevel2() return self.role end
function record:getRolePower() return self.power end
function record:hasFullData() return self.full end
function record:isInvisible() return self.invisible end
function record:isDisguised() return self.disguised end
function record:canSeeInvisiblePlayer() return self.seeHidden end
function record:isAccessLevel(name) return name~=nil and name:lower()==self:getAccessLevel():lower() end
WorldMapRemotePlayers={new=function()
    return setmetatable({ordered=ArrayList.new(),byId={}},{__index=pool})
end}
WorldMapRemotePlayers.instance=WorldMapRemotePlayers.new()
function pool:getOrCreatePlayerByID(id)
    id=short(id)
    if not self.byId[id] then
        local row=WorldMapRemotePlayer.new(id)
        self.ordered:add(row)
        self.byId[id]=row
    end
    return self.byId[id]
end
function pool:getOrCreatePlayer(player) return self:getOrCreatePlayerByID(player:getOnlineID()) end
function pool:getPlayerByID(id) return self.byId[short(id)] end
function pool:getPlayers() return self.ordered end
function pool:removePlayerByID(id)
    id=short(id)
    for i=self.ordered:size()-1,0,-1 do
        if self.ordered:get(i):getOnlineID()==id then self.ordered:remove(i) end
    end
    self.byId[id]=nil
end
function pool:Reset() self.ordered:clear() self.byId={} end
"#;
