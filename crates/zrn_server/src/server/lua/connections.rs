use super::{Lua,Table,ChunkMode};
fn packet_defaults(lua: &Lua) -> mlua::Result<Table> {
    let defaults = lua.create_table()?;
    defaults.raw_set("getPacketSizeBytes", lua.create_function(|_, _: Table| Ok(crate::native_methods::migrated_1cd9fd7bd04e684c8742()))?)?;
    defaults.raw_set("isConsistent", lua.create_function(|_, _: Table| Ok(crate::native_methods::migrated_cd232fece86d4045f9e0()))?)?;
    defaults.raw_set("isPostponed", lua.create_function(|_, _: Table| Ok(crate::native_methods::migrated_fc035531232675defa01()))?)?;
    defaults.raw_set("shouldInstantiate", lua.create_function(|_, _: Table| Ok(crate::native_methods::migrated_8f1eb7c0b25168676d5c()))?)?;
    Ok(defaults)
}
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let float=lua.create_function(|_,n:f32|Ok(n))?;
    lua.load(CONNECTIONS).set_mode(ChunkMode::Text).call::<()>((api.clone(),float,packet_defaults(lua)?))
}
const CONNECTIONS:&str=r#"
local api,float,defaults=...
local floor,abs=math.floor,math.abs
local idToPlayer,online=getPlayerByOnlineID,getOnlinePlayers
local map={}
ClientServerMap={}
function ClientServerMap.new(index,x,y,range)
    assert(range>0 and range<=255 and range%1==0,'bad map width')
    local w=math.ceil((range-1)/8)+1
    local state={playerIndex=index,centerX=x,centerY=y,chunkGridWidth=range,width=w,loaded={}}
    for i=0,w*w-1 do state.loaded[i]=false end
    return setmetatable(state,{__index=map})
end
local function origin(center,range) return floor((floor(center/8)-floor(range/2))/8) end
function map:getMinX() return origin(self.centerX,self.chunkGridWidth) end
function map:getMinY() return origin(self.centerY,self.chunkGridWidth) end
function map:getMaxX() return self:getMinX()+self.width-1 end
function map:getMaxY() return self:getMinY()+self.width-1 end
function map:getChunkGridWidth() return self.chunkGridWidth end
function map:isValidCell(x,y) return x>=0 and y>=0 and x<self.width and y<self.width end
function map:setLoaded()
    local source=ServerMap.instance
    local x0,y0=self:getMinX()-source:getMinX(),self:getMinY()-source:getMinY()
    local changed=false
    for y=0,self.width-1 do for x=0,self.width-1 do
        local cell=source:getCell(x0+x,y0+y)
        local index=x+y*self.width
        local value=cell~=nil and cell.isLoaded==true
        if value~=self.loaded[index] then changed=true self.loaded[index]=value end
    end end
    return changed
end
function map:setPlayerPosition(x,y)
    local a,b=self:getMinX(),self:getMinY()
    self.centerX,self.centerY=x,y
    return self:setLoaded() or self:getMinX()~=a or self:getMinY()~=b
end

local con={}
local private=setmetatable({},{__mode='k'})
local bound={}
local function create(index)
    local c=setmetatable({},{__index=con,__metatable=false})
    private[c]={index=index,players={},playerIds={[0]=-1,-1,-1,-1},usernames={},connectArea={},
        releventPos={[0]=Vector3.new()},loadedCells={},chunkGridWidth=0,relevantRange=0,
        ready=false,fullyConnected=false,wasInLoadingQueue=false,maxPlayers=0,lastConnection=0}
    return c
end
local function connected(d)
    if d.retiring or d.closed then return false end
    return not d.projected or rawequal(d.players[0],idToPlayer(d.playerIds[0]))
end
local function slot(i)
    assert(type(i)=='number' and i>=0 and i<4 and i%1==0,'bad slot')
    return i
end
local function mutable(c)
    local d=private[c]
    assert(d and not d.projected and not d.closed and not d.retiring,'connection is read only')
    return d
end
local function loaded(d)
    if not d.flags then return end
    local at=d.releventPos[0]
    local current=ClientServerMap.new(0,floor(at.x),floor(at.y),d.chunkGridWidth)
    assert(#d.flags==current.width*current.width,'bad ready map')
    for i=1,#d.flags do current.loaded[i-1]=d.flags:byte(i)~=0 end
    d.loadedCells[0]=current
    d.flags=nil
end
for _,record in ipairs({
    {'getMaxPlayers','maxPlayers',false,false},
    {'setMaxPlayers','maxPlayers',false,true},
    {'wasInLoadingQueue','wasInLoadingQueue',false,false},
    {'setWasInLoadingQueue','wasInLoadingQueue',false,true},
    {'getPlayerAt','players',true,false},
    {'setPlayerAt','players',true,true},
    {'getLastConnection','lastConnection',false,false},
    {'setLastConnection','lastConnection',false,true},
    {'getUserName','usernames',true,false},
    {'setRelevantRange','relevantRange',false,true},
    {'getRelevantRange','relevantRange',false,false},
    {'getPlayerId','playerIds',true,false},
    {'setChunkGridWidth','chunkGridWidth',false,true},
    {'setLoadedCells','loadedCells',true,true},
    {'getLoadedCell','loadedCells',true,false},
    {'setConnectArea','connectArea',true,true},
    {'getRelevantPos','releventPos',true,false},
    {'getChunkGridWidth','chunkGridWidth',false,false},
    {'getIndex','index',false,false},
    {'setUserName','usernames',true,true},
    {'setRelevantPos','releventPos',true,true},
    {'setPlayerId','playerIds',true,true},
    {'isReady','ready',false,false},
    {'setReady','ready',false,true},
    {'getRole','role',false,false},
    {'setRole','role',false,true},
}) do
    local method,key,indexed,write=record[1],record[2],record[3],record[4]
    if write then
        con[method]=function(self,...)
            local d=mutable(self)
            local a,b=...
            if method=='setUserName' and select('#',...)==1 then d.userName=a
            elseif indexed then d[key][slot(a)]=b
            else d[key]=a end
        end
    else
        con[method]=function(self,i)
            local d=private[self]
            if not connected(d) then return nil end
            if method=='getUserName' and i==nil then return d.userName end
            if key=='loadedCells' and d.flags then loaded(d) end
            if not indexed then return d[key] end
            return d[key][slot(i)]
        end
    end
end
function con:getRoleName() local r=self:getRole() return r and r:getName() or '' end
function con:isFullyConnected() local d=private[self] return connected(d) and d.fullyConnected end
function con:getZombieListHash()
    local d=private[self]
    if connected(d) then return d.zombieListHash or 0 end
end
function con:setZombieListHash(n)
    assert(type(n)=='number' and n%1==0 and n>=-2147483648 and n<=2147483647,'invalid zombie list hash')
    mutable(self).zombieListHash=n
end
function con:hasPlayer(v)
    if v==nil or v=='' then return false end
    for i=0,3 do
        local p=self:getPlayerAt(i)
        if p and (rawequal(p,v) or p:getUsername()==v or p:getOnlineID()==v) then return true end
    end
    return false
end
function con:getPlayerIndex(p)
    for i=0,3 do if self:getPlayerId(i)==p:getOnlineID() then return i end end
    return -1
end
local function relevant(d,i,x,y,r)
    local area=d.connectArea[i]
    if area then
        local width=math.modf(area.z)
        local a=floor(area.x-floor(width/2))*8
        local b=floor(area.y-floor(width/2))*8
        if x>=a and x<a+width*8 and y>=b and y<b+width*8 then return true end
    end
    local p=d.releventPos[i]
    return p~=nil and abs(p.x-x)<=r and abs(p.y-y)<=r
end
function con:RelevantToPlayerIndex(i,x,y)
    local d=private[self]
    return connected(d) and relevant(d,slot(i),x,y,d.relevantRange*8)
end
function con:RelevantTo(x,y,r)
    local d=private[self]
    if connected(d) then
        for i=0,3 do if relevant(d,i,x,y,r) then return true end end
    end
    return false
end
function con:isRelevantTo(x,y) return self:RelevantTo(x,y,private[self].relevantRange*8) end
function con:getRelevantAndDistance(x,y,z)
    local d=private[self]
    local r=d.relevantRange*8
    if connected(d) then
        for i=0,3 do
            local p=d.releventPos[i]
            if p and abs(p.x-x)<=r and abs(p.y-y)<=r then
                return math.sqrt((p.x-x)^2+(p.y-y)^2)
            end
        end
    end
    return math.huge
end
function con:calcCountPlayersInRelevantPosition()
    local d=private[self]
    if not self:isFullyConnected() then return end
    d.neighbor=false
    local players=online()
    for i=0,players:size()-1 do
        local p=players:get(i)
        if not self:hasPlayer(p) and self:RelevantTo(p:getX(),p:getY(),120) then d.neighbor=true break end
    end
end
function con:isNeighborPlayer()
    self:calcCountPlayersInRelevantPosition()
    return self:isFullyConnected() and private[self].neighbor==true
end
UdpConnection=UdpConnection or {}
function UdpConnection.new(engine,guid,index)
    local view=create(index)
    local d=private[view]
    d.engine,d.guid,d.allChatMuted=engine,guid,false
    view:setConnectionTimestamp(15000)
    return view
end
function con:getConnectedGUID() return private[self].guid end
function con:getPeer()
    local e=private[self].engine
    if e then
        if e.getPeer then return e:getPeer() end
        return e.peer
    end
end
function con:setIDStr(v) mutable(self).idStr=v end
function con:getIDStr() return private[self].idStr end
function con:setIP(v)
    assert(v==nil or type(v)=='string' and #v<=255 and not v:find('%z'),'invalid private address')
    mutable(self).ip=v
end
function con:getIP() return private[self].ip end
function con:setPinged(v) mutable(self).ping=v==true end
function con:getPlayerDownloadServer() return private[self].downloader end
function con:setPlayerDownloadServer(v) mutable(self).downloader=v end
function con:isAllChatMuted() return private[self].allChatMuted==true end
function con:setAllChatMuted(v) mutable(self).allChatMuted=v==true end
function con:setConnectionTimestamp(interval)
    assert(type(interval)=='number' and interval%1==0 and math.abs(interval)<2^52,'invalid connection interval')
    local d=mutable(self)
    d.deadline,d.ready=getTimestampMs()+interval,false
end
function con:setFullyConnected()
    local d=mutable(self)
    d.fullyConnected=true
    self:setConnectionTimestamp(15000)
    for i=0,3 do
        local p=d.players[i]
        if api.isPreviewPlayer(p) then SafetySystemManager.restoreSafety(p) end
    end
end
function con:checkReady()
    local d=mutable(self)
    if not d.ready and getTimestampMs()>d.deadline then d.ready=true end
end
function con:isConnectionAttemptTimeout()
    local deadline=private[self].deadline
    return deadline~=nil and getTimestampMs()>deadline+5000
end
function con:isConnectionGraceIntervalTimeout()
    local deadline=private[self].deadline
    return deadline~=nil and getTimestampMs()>deadline+60000
end
function con:forceDisconnect(message)
    local d=mutable(self)
    if d.engine and rawequal(d.engine:getActiveConnection(d.guid),self) then
        d.engine:forceDisconnect(d.guid,message)
    end
end
function api.privateRoleConnection(view)
    local d=private[view]
    return d and not d.projected and d.ready and api.soundConnectionIndex(view)~=nil
end
function api.toggleStatistics(connection)
    local d=private[connection]
    if not d or d.projected or not d.ready or not d.role
        or not d.role:hasCapability(Capability.GetStatistic) then return false end
    d.statisticTransmissionEnabled=not d.statisticTransmissionEnabled
    return d.statisticTransmissionEnabled
end
function con:isStatisticTransmissionEnabled()
    local d=private[self]
    return not d.projected and d.ready and d.statisticTransmissionEnabled==true
end
function api.soundConnectionIndex(view)
    local d=private[view]
    local i=d and d.index
    if type(i)=='number' and i%1==0 and i>=0 and i<256 and connected(d)
        and (not d.projected or bound[d.playerIds[0]]==view) then return i end
end
function api.eachInventoryConnection(cell,visit)
    for view,d in pairs(private) do
        if not d.projected and d.ready and api.soundConnectionIndex(view) then
            for i=0,3 do
                local actor=d.players[i]
                if api.isPreviewPlayer(actor) and actor:getCell()==cell then
                    visit(view,actor,i)
                end
            end
        end
    end
end
-- Resolve the actor and its current connection together. Projected
-- players and detached players must never shadow one another.
function api.chatEndpoint(key,preview)
    local number=type(key)=='number'
    local name=type(key)=='string' and key:lower()
    local function matches(p)
        if rawequal(key,p) then return true end
        if number then return key==p:getOnlineID() end
        if name then return name==p:getUsername():lower() end
        return false
    end
    if not preview then
        for id,view in pairs(bound) do
            local p=idToPlayer(id)
            if p and matches(p) and private[view].players[0]==p and view:isFullyConnected() then
                return view,p,false
            end
        end
    end
    for view,d in pairs(private) do
        if not d.projected and d.ready then
            for i=0,3 do
                local p=d.players[i]
                if api.isPreviewPlayer(p) and matches(p) then return view,p,true end
            end
        end
    end
end
function GameServer.getConnectionByPlayerOnlineID(id)
    local c=bound[id]
    if c and c:isFullyConnected() then return c end
end
function GameServer.getConnectionFromPlayer(p)
    if type(p)~='table' or not p.getOnlineID then return end
    local c=GameServer.getConnectionByPlayerOnlineID(p:getOnlineID())
    if c and rawequal(c:getPlayerAt(0),p) then return c end
end
function GameServer.getAnyPlayerFromConnection(c)
    for i=0,3 do
        local p=c:getPlayerAt(i)
        if p then return p end
    end
end
do
    local safety,manager,packet={},{},{}
    Safety,SafetySystemManager,SafetyPacket=safety,manager,packet
    local mt={__index=safety,__metatable=false}
    local packetMT={__index=packet,__metatable=false}
    setmetatable(packet,{__index=safety})
    local function option(k) return getServerOptions():getBoolean(k) end
    local function seconds(k) return getServerOptions():getInteger(k) end
    local function timer(n)
        assert(type(n)=='number' and math.abs(n)<3.4028235e38,'invalid timer')
        return float(n)
    end
    function safety.new(p)
        return setmetatable({enabled=p~=nil,last=p~=nil,cooldown=0,toggle=0,character=p},mt)
    end
    function safety:copyFrom(other)
        self.enabled,self.last=other.enabled,other.last
        self.cooldown,self.toggle=other.cooldown,other.toggle
    end
    function safety:getCharacter() return self.character end
    function safety:isEnabled() return self.enabled end
    function safety:setEnabled(v) self.enabled=v==true end
    function safety:isLast() return self.last end
    function safety:setLast(v) self.last=v==true end
    function safety:getCooldown() return self.cooldown end
    function safety:setCooldown(v) self.cooldown=timer(v) end
    function safety:getToggle() return self.toggle end
    function safety:setToggle(v) self.toggle=timer(v) end
    function safety:isToggleAllowed()
        return option('PVP') and self.character~=nil and not NonPvpZone.isInNonPvpZone(self.character)
            and (not option('SafetySystem') or self.cooldown==0 and self.toggle==0)
    end
    function safety:toggleSafety()
        if not self:isToggleAllowed() then return end
        local t=seconds('SafetyToggleTimer')
        self:setToggle(t==0 and 0.0001 or t)
        self.last=self.enabled
        self.enabled=false
        if isServer() then GameServer.sendChangeSafety(self) end
    end
    function safety:getDescription()
        return 'enabled='..tostring(self.enabled)..' last='..tostring(self.last)..
            ' cooldown='..self.cooldown..' toggle='..self.toggle
    end
    function safety:load(input,version)
        local enabled,last=input:getBoolean(),input:getBoolean()
        local cooldown,toggle=timer(input:getFloat()),timer(input:getFloat())
        self.enabled,self.last,self.cooldown,self.toggle=enabled,last,cooldown,toggle
    end
    function safety:save(out)
        out:putBoolean(self.enabled)
        out:putBoolean(self.last)
        out:putFloat(self.cooldown)
        out:putFloat(self.toggle)
    end
    local states,delays,order={},{},{}
    local zones=setmetatable({},{__mode='k'})
    local function forget(name)
        states[name],delays[name]=nil,nil
        for i,k in ipairs(order) do if k==name then table.remove(order,i) break end end
    end
    local function mark(name)
        if delays[name]==nil then
            if #order>=getServerOptions():getMaxPlayers()*1000 and order[1] then forget(order[1]) end
            order[#order+1]=name
        end
        delays[name]=getTimestampMs()
    end
    function manager.clear() states,delays,order={},{},{} end
    function manager.clearSafety(p)
        if not api.isPreviewPlayer(p) then return end
        forget(p:getUsername())
        local s=p:getSafety()
        s:setCooldown(0)
        s:setToggle(0)
    end
    function manager.storeSafety(p)
        if not api.isPreviewPlayer(p) or not p:isAlive() then return end
        local name,s=p:getUsername(),p:getSafety()
        mark(name)
        states[name]={enabled=s:isEnabled(),cooldown=s:getCooldown()}
    end
    function manager.restoreSafety(p)
        if not api.isPreviewPlayer(p) then return end
        local name,s=p:getUsername(),p:getSafety()
        local row=states[name]
        if row then
            s:setEnabled(row.enabled)
            s:setCooldown(row.cooldown)
            states[name]=nil
        end
        mark(name)
    end
    function manager.isPlayerSafetyChangeDelayed(p)
        local name=p:getUsername()
        local at=delays[name]
        if not at then return false end
        if getTimestampMs()<at+1500 then return true end
        if states[name] then delays[name]=false else forget(name) end
        return false
    end
    local function updateTimers(s)
        local elapsed=float(getGameTime():getRealworldSecondsSinceLastUpdate())
        if s.toggle>0 then
            s:setToggle(s.toggle-elapsed)
            if s.toggle<=0 then
                s.toggle=0
                if not s.last then s.enabled=not s.enabled end
            end
        elseif s.cooldown>0 then s:setCooldown(s.cooldown-elapsed)
        else s.cooldown=0 end
    end
    local function updateNonPvpZone(p,inside)
        local ai=p:getNetworkCharacterAI()
        local was=ai and ai.wasNonPvpZone or zones[p]
        if inside and not was then
            manager.storeSafety(p)
            GameServer.sendChangeSafety(p:getSafety())
        elseif was and not inside then
            manager.restoreSafety(p)
            GameServer.sendChangeSafety(p:getSafety())
        end
        zones[p]=inside
        if ai then ai.wasNonPvpZone=inside end
    end
    function manager.update(p)
        if not api.isPreviewPlayer(p) then return end
        local inside=NonPvpZone.isInNonPvpZone(p)
        if not inside then updateTimers(p:getSafety()) end
        if isServer() then updateNonPvpZone(p,inside) end
    end
    function manager.updateOptions()
        local pvp=option('PVP')
        if pvp and option('SafetySystem') then return end
        manager.clear()
        local seen={}
        for _,d in pairs(private) do
            if not d.projected and not d.closed then
                for i=0,3 do
                    local p=d.players[i]
                    if api.isPreviewPlayer(p) and not seen[p] then
                        seen[p]=true
                        local s=p:getSafety()
                        s.enabled,s.last,s.toggle,s.cooldown=not pvp,false,0,0
                        GameServer.sendChangeSafety(s)
                    end
                end
            end
        end
    end
    function manager.getCooldown(view)
        local d=private[view]
        if not d or d.projected or not option('PVP') or not option('SafetySystem') then return 0 end
        local delay=seconds('SafetyDisconnectDelay')
        for i=0,3 do
            local p=d.players[i]
            if api.isPreviewPlayer(p) then
                local s=p:getSafety()
                if s:getToggle()+s:getCooldown()>0 then return delay end
            end
        end
        return 0
    end
    function packet.new(s)
        local v=setmetatable({id=0,enabled=false,last=false,cooldown=0,toggle=0},packetMT)
        if s then
            v:copyFrom(s)
            local p=s:getCharacter()
            if api.isPreviewPlayer(p) then v.id,v.player=p:getOnlineID(),p end
        end
        return v
    end
    function packet:write(out) out:putShort(self.id) self:save(out) end
    function packet:getPacketSizeBytes() return 12 end
    function packet:parse(input,view)
        self.player,self.view=nil,nil
        self.id=input:getShort()
        self:load(input,251)
        local d=private[view]
        if d and d.ready and not d.projected and connected(d) and self.id>=0 and self.id<4 then
            local p=d.players[self.id]
            if api.isPreviewPlayer(p) then self.player,self.view=p,view end
        end
    end
    function packet:isConsistent(view)
        if not self.player then return false end
        if not self.view then return true end
        local d=private[view]
        return view==self.view and d and d.ready and connected(d) and d.players[self.id]==self.player
    end
    function packet:getDescription()
        local name=self.player and (' "'..self.player:getUsername()..'"') or ''
        return 'SafetyPacket:'..name..' id='..self.id..' '..safety.getDescription(self)
    end
    function packet:processClient(view)
        if self:isConsistent(view) and isServer() and self.view==view and view then
            self.player:getSafety():toggleSafety()
        end
    end
    function packet:processServer(kind,view)
        -- The serialized fields are descriptive. Only the current slot can request a toggle.
        if self.view==view then self:processClient(view) end
    end
    function GameServer.sendChangeSafety(s)
        local p=s:getCharacter()
        if not api.isPreviewPlayer(p) or not p:getCell() then return end
        local image=api.itemBuffer()
        packet.new(s):write(image)
        image:flip()
        local sent={}
        api.eachInventoryConnection(p:getCell(),function(view)
            if sent[view] then return end
            sent[view]=true
            api.deliverPreviewFrame(p:getCell(),nil,0,0,'ChangeSafety',image,nil,view)
        end)
    end
end
-- Detached sessions have their own GUID and slot indexes. They have no
-- socket, host admission or route into the authenticated player table.
do
    local server=GameServer
    local engine={connections=ArrayList.new()}
    function engine:getPeer() return self.peer end
    server.udpEngine=engine
    local sessions,slots,queue,delayed={},{},{},{}
    local delayedCount=0
    local owners=setmetatable({},{__mode='kv'})
    local action={}
    local actionMT={__index=action,__metatable=false}
    local function username(d) return d.userName or d.usernames[0] end
    local function event(view,opening)
        local d=private[view]
        return setmetatable({connection=view,opening=opening,hostString=opening and d.ip or nil,
            name=username(d),timestamp=getTimestampMs()+getServerOptions():getInteger('SafetyDisconnectDelay')*2000},actionMT)
    end
    function action:isConnect() return self.opening end
    function action:isDisconnect() return not self.opening end
    function action:isCooldown() return getTimestampMs()>self.timestamp end
    function engine:getMaxConnections() return getServerOptions():getMaxPlayers() end
    function engine:getActiveConnection(guid) return sessions[guid] end
    local function unregister(view,d)
        if sessions[d.guid]==view then sessions[d.guid]=nil end
        if slots[d.index]==view then slots[d.index]=nil end
    end
    function engine:addConnection(id,guid)
        assert(type(id)=='number' and id%1==0 and id>=0 and id<self:getMaxConnections(),'invalid slot')
        assert((type(guid)=='number' and guid%1==0 and math.abs(guid)<2^53) or
            (type(guid)=='string' and #guid<=20 and guid:match('^%-?%d+$')),'invalid connection id')
        assert(not sessions[guid] and not slots[id],'occupied connection')
        local view=UdpConnection.new(self,guid,id)
        server.addConnection(view)
        return view
    end
    function server.addConnection(view)
        local d=mutable(view)
        assert(d.engine==engine and d.guid~=nil and type(d.index)=='number' and d.index%1==0
            and d.index>=0 and d.index<engine:getMaxConnections(),'expected detached session')
        if sessions[d.guid]==view and slots[d.index]==view then return end
        assert(not sessions[d.guid] and not slots[d.index] and #queue<512,'connection queue full')
        local nextEvent=event(view,true)
        sessions[d.guid],slots[d.index]=view,view
        queue[#queue+1]=nextEvent
    end
    function con:setPlayerAt(i,p)
        local d=mutable(self)
        slot(i)
        local old=d.players[i]
        if old==p then return end
        d.generation=(d.generation or 0)+1
        if api.isPreviewPlayer(p) then
            assert(not owners[p],'player already attached')
            owners[p]=self
        end
        if old and owners[old]==self then owners[old]=nil end
        d.players[i]=p
    end
    function action:connect()
        local view=self.connection
        local d=private[view]
        if sessions[d.guid]~=view or slots[d.index]~=view or d.retiring or d.closed or d.listed then return end
        engine.connections:add(view)
        d.listed=true
    end
    function server.getConnectionByIp(ip)
        if ip==nil then return end
        for i=0,engine.connections:size()-1 do
            local view=engine.connections:get(i)
            local d=private[view]
            if d and d.listed and not d.retiring and d.ip==ip then return view end
        end
    end
    local function clearSlot(d,i)
        d.players[i],d.usernames[i],d.playerIds[i]=nil,nil,-1
        d.releventPos[i],d.connectArea[i],d.loadedCells[i]=nil,nil,nil
    end
    local function disconnectPlayer(p,view,d,i)
        if not api.isPreviewPlayer(p) or owners[p]~=view then clearSlot(d,i) return end
        SafetySystemManager.storeSafety(p)
        local cell,id=p:getCell(),p:getOnlineID()
        local vehicle=p:getVehicle()
        if vehicle and api.previewCar(vehicle) then
            VehiclesDB2.instance:updateVehicleAndTrailer(vehicle)
            local seat=vehicle:getSeat(p)
            if seat and seat>=0 then vehicle:clearPassenger(seat) end
            p:setVehicle(nil)
        end
        NetworkZombieManager.getInstance():clearTargetAuth(view,p)
        p:removeFromWorld()
        p:removeFromSquare()
        owners[p]=nil
        clearSlot(d,i)
        if cell then
            local image=api.itemBuffer()
            image:putShort(id):flip()
            local sent={}
            api.eachInventoryConnection(cell,function(c)
                if not sent[c] then
                    sent[c]=true
                    api.deliverPreviewFrame(cell,nil,0,0,'PlayerTimeout',image,nil,c)
                end
            end)
        end
    end
    function action:disconnect()
        local view=self.connection
        local d=private[view]
        if d.closed or d.retiring~=self then return end
        if self.name and delayed[self.name]==self then delayed[self.name]=nil delayedCount=delayedCount-1 end
        unregister(view,d)
        if d.listed then engine.connections:remove(view) d.listed=false end
        d.fullyConnected,d.ready,d.closed=false,false,true
        local serverFile=d.downloader
        d.downloader=nil
        if serverFile and serverFile.destroy then serverFile:destroy() end
        for i=0,3 do disconnectPlayer(d.players[i],view,d,i) end
        d.retiring=nil
    end
    local function retire(view,later)
        local d=private[view]
        if not d or d.projected or d.retiring or d.closed or d.engine~=engine
            or sessions[d.guid]~=view or slots[d.index]~=view then return end
        local removal=event(view,false)
        local name=removal.name
        later=later and delayedCount<256 and type(name)=='string' and name~='' and not delayed[name]
        if not later then assert(#queue<512,'connection queue full') end
        d.ready,d.retiring=false,removal
        unregister(view,d)
        if later then
            delayed[name]=removal
            delayedCount=delayedCount+1
            for i=0,3 do
                local p=d.players[i]
                if api.isPreviewPlayer(p) then
                    local ai=p:getNetworkCharacterAI()
                    if ai then
                        if ai.setDisconnected then ai:setDisconnected(true) end
                        ai.moving=false
                    end
                    NetworkZombieManager.getInstance():clearTargetAuth(view,p)
                end
            end
        else queue[#queue+1]=removal end
    end
    function server.addDisconnect(view) retire(view,false) end
    function server.addDelayedDisconnect(view) retire(view,true) end
    function engine:removeConnection(guid)
        local view=sessions[guid]
        if not view then return end
        if SafetySystemManager.getCooldown(view)>0 then server.addDelayedDisconnect(view)
        else server.addDisconnect(view) end
    end
    function engine:forceDisconnect(guid,message)
        local view=sessions[guid]
        if view then private[view].reason=message self:removeConnection(guid) end
    end
    local function pending(key)
        if type(key)=='string' then return delayed[key] end
        local view=private[key] and key or owners[key]
        local d=view and private[view]
        local removal=d and d.retiring
        if removal and removal.name and delayed[removal.name]==removal then return removal end
    end
    function server.isDelayedDisconnect(key) return pending(key)~=nil end
    function server.doDelayedDisconnect(key)
        local removal=pending(key)
        if removal then removal:disconnect() end
    end
    function server.addDelayToDelayedConnection(name,seconds)
        local removal=delayed[name]
        if not removal then return end
        local ms=math.modf(float(float(seconds)*1000))
        assert(math.abs(ms)<2^52 and math.abs(ms+removal.timestamp)<2^53,'invalid deadline')
        removal.timestamp=removal.timestamp+ms
    end
    -- Generated by tools/packet_kinds.py --private-routes. An ordinal by
    -- itself cannot enroll another packet or authorize any live traffic.
    local deliveryByName={
        Checksum={false,false,1,3,0,7,'LoginOnServer',false},
        Login={false,false,1,3,0,1,'None',false},
        LoginQueueRequest={false,false,0,3,0,5,'LoginOnServer',false},
        LoginQueueDone={false,false,0,3,0,5,'LoginOnServer',false},
        LoadPlayerProfile={false,false,1,3,0,3,'LoginOnServer',false},
        CreatePlayer={false,false,1,3,0,7,'LoginOnServer',false},
        PlayerConnect={false,false,1,3,0,1,'LoginOnServer',false},
        ConnectedPlayer={false,false,1,3,0,2,'LoginOnServer',false},
        ConnectCoop={false,false,1,2,0,1,'LoginOnServer',false},
        ConnectedCoop={false,false,1,2,0,2,'LoginOnServer',false},
        GoogleAuthKey={false,false,0,2,0,7,'None',false},
        GoogleAuth={false,false,0,2,0,1,'None',false},
        GoogleAuthRequest={false,false,0,2,0,4,'None',false},
        PlayerUpdateReliable={'PlayerPacket',false,1,3,5,3,'LoginOnServer',false},
        PlayerUpdateUnreliable={'PlayerPacket',false,2,1,5,3,'LoginOnServer',false},
        PlayerDataRequest={false,false,1,2,0,1,'LoginOnServer',false},
        HumanVisual={'HumanVisualPacket',false,1,2,0,3,'LoginOnServer',false},
        SyncClothing={'SyncClothingPacket',false,1,3,0,3,'LoginOnServer',false},
        SyncVisuals={'SyncVisualsPacket',false,1,3,0,3,'LoginOnServer',false},
        Equip={'EquipPacket',false,1,3,0,3,'LoginOnServer',false},
        AddXPMultiplier={'AddXPMultiplierPacket',false,2,2,0,2,'LoginOnServer',false},
        HaloText={false,false,1,2,0,2,'LoginOnServer',false},
        PlayerDeath={false,false,0,3,0,2,'LoginOnServer',false},
        ChangeSafety={'SafetyPacket',false,1,2,0,3,'LoginOnServer',false},
        BodyDamageUpdate={'BodyDamageUpdatePacket',false,1,2,5,3,'LoginOnServer',false},
        GameCharacterAttachedItem={'GameCharacterAttachedItemPacket',true,1,2,0,3,'LoginOnServer',false},
        VariableSync={'VariableSyncPacket',false,1,3,0,7,'LoginOnServer',false},
        SyncPlayerStats={false,false,1,2,0,3,'CanModifyBodyStats',false},
        SyncPlayerFields={false,false,1,2,0,2,'LoginOnServer',false},
        ForageItemFound={'ForageItemFoundPacket',false,1,2,0,1,'LoginOnServer',false},
        ForageRequestZone={'ForageRequestZonePacket',false,1,2,0,1,'LoginOnServer',false},
        ForagePool={false,false,1,2,0,2,'LoginOnServer',false},
        ForageSpot={'ForageSpotPacket',false,1,2,0,1,'LoginOnServer',false},
        PlayerDropHeldItems={'PlayerDropHeldItemsPacket',false,1,3,1,1,'LoginOnServer',false},
        ClothingWetness={false,false,1,2,0,2,'LoginOnServer',false},
        RequestMedicalCheck={'RequestMedicalCheckPacket',false,1,2,0,3,'LoginOnServer',false},
        AcceptMedicalCheck={'AcceptMedicalCheckPacket',false,1,2,0,3,'LoginOnServer',false},
        RejectMedicalCheck={'RejectMedicalCheckPacket',false,1,2,0,1,'LoginOnServer',false},
        HiddenAuthors={false,false,1,3,0,3,'LoginOnServer',false},
        ServerMap={false,false,0,3,4,6,'LoginOnServer',false},
        SentChunk={false,false,0,2,4,0,'LoginOnServer',false},
        RequestZipList={false,false,1,2,4,1,'LoginOnServer',false},
        NotRequiredInZip={false,false,0,2,4,1,'LoginOnServer',false},
        RequestData={false,false,1,2,4,7,'LoginOnServer',false},
        ChunkNotReady={false,false,1,2,4,0,'LoginOnServer',false},
        ZombieList={false,false,1,0,0,2,'LoginOnServer',false},
        ZombieSimulationUnreliable={false,false,2,0,0,1,'LoginOnServer',false},
        ZombieSimulationReliable={false,false,0,2,0,1,'LoginOnServer',false},
        ZombieSynchronizationUnreliable={false,false,2,0,0,2,'LoginOnServer',false},
        ZombieSynchronizationReliable={false,false,0,2,0,2,'LoginOnServer',false},
        ZombieDeleteOnClient={false,false,1,2,0,2,'LoginOnServer',false},
        ZombieRequest={false,false,1,2,0,1,'LoginOnServer',false},
        ZombieStagger={false,false,0,3,0,3,'LoginOnServer',false},
        ZombieDeath={false,false,0,3,0,2,'LoginOnServer',false},
        SlowFactor={false,false,1,2,0,2,'LoginOnServer',false},
        ZombieControl={false,false,0,2,0,2,'LoginOnServer',false},
        Thump={false,false,1,2,0,3,'LoginOnServer',false},
        ZombieFall={false,false,0,3,0,3,'LoginOnServer',false},
        AnimalCommand={'AnimalCommandPacket',true,1,3,1,3,'AnimalCheats',false},
        AnimalOwnership={false,false,0,3,7,2,'LoginOnServer',false},
        AnimalPacket={false,false,2,0,7,3,'LoginOnServer',false},
        AnimalUpdateReliable={'AnimalUpdateReliablePacket',true,0,2,7,3,'LoginOnServer',false},
        AnimalUpdateUnreliable={'AnimalUpdateUnreliablePacket',true,2,0,7,3,'LoginOnServer',false},
        AnimalEvent={false,false,2,2,7,3,'LoginOnServer',false},
        AnimalDeath={false,false,0,3,0,2,'LoginOnServer',false},
        AnimalTracks={false,false,1,2,0,3,'LoginOnServer',false},
        AddTrack={false,false,1,2,0,2,'LoginOnServer',false},
        ManageAnimalTrackOnWorldMap={false,false,2,2,7,2,'AnimalCheats',false},
        VehicleRequest={false,false,1,2,0,1,'LoginOnServer',false},
        VehicleFullUpdate={false,false,1,3,0,2,'LoginOnServer',false},
        VehicleUpdate={false,false,1,3,0,2,'LoginOnServer',false},
        VehiclePhysicsReliable={'VehiclePhysicsReliablePacket',true,1,2,8,3,'LoginOnServer',false},
        VehiclePhysicsUnreliable={'VehiclePhysicsUnreliablePacket',true,2,0,8,3,'LoginOnServer',false},
        VehicleTowingAttach={false,false,1,3,0,2,'LoginOnServer',false},
        VehicleTowingDetach={false,false,1,3,0,2,'LoginOnServer',false},
        VehicleTowingState={false,false,1,2,0,2,'LoginOnServer',false},
        VehicleRemove={false,false,1,3,0,2,'LoginOnServer',false},
        VehicleCollide={false,false,1,2,0,1,'LoginOnServer',false},
        VehiclePassengerPosition={false,false,1,2,0,3,'LoginOnServer',false},
        VehiclePassengerRequest={false,false,1,2,0,1,'LoginOnServer',false},
        VehiclePassengerResponse={false,false,1,2,0,2,'LoginOnServer',false},
        VehicleEnter={false,false,1,3,0,3,'LoginOnServer',false},
        VehicleExit={false,false,1,3,0,3,'LoginOnServer',false},
        VehicleSwitchSeat={false,false,1,3,0,3,'LoginOnServer',false},
        VehicleSoundAddVehicle={false,false,2,2,8,6,'LoginOnServer',false},
        VehicleSoundRemoveVehicle={false,false,2,2,8,6,'LoginOnServer',false},
        VehicleSoundUpdateVehicle={false,false,2,2,8,6,'LoginOnServer',false},
        State={false,false,0,3,0,3,'LoginOnServer',false},
        Helicopter={false,false,1,2,0,2,'LoginOnServer',false},
        SmashWindow={false,false,1,2,0,3,'LoginOnServer',false},
        EatFood={'EatFoodPacket',false,1,2,0,3,'LoginOnServer',false},
        Drink={false,false,1,2,0,1,'LoginOnServer',false},
        BurnCorpse={false,false,2,2,0,1,'LoginOnServer',false},
        SneezeCough={false,false,3,0,0,2,'LoginOnServer',false},
        AddBlood={false,false,3,2,0,2,'LoginOnServer',false},
        RemoveBlood={false,false,2,2,0,3,'LoginOnServer',false},
        WakeUpPlayer={false,false,2,2,0,3,'LoginOnServer',false},
        EatBody={false,false,1,2,0,3,'LoginOnServer',false},
        ReadAnnotedMap={false,false,1,2,0,1,'LoginOnServer',false},
        ZombieHelmetFalling={false,false,1,2,0,2,'LoginOnServer',false},
        TimeSync={false,false,0,2,0,7,'LoginOnServer',false},
        SetMultiplier={false,false,2,2,0,2,'LoginOnServer',false},
        AccessDenied={false,false,0,2,0,4,'LoginOnServer',false},
        StartPause={false,false,1,3,0,2,'LoginOnServer',false},
        StopPause={false,false,1,3,0,2,'LoginOnServer',false},
        PlayerTimeout={false,false,1,2,0,6,'LoginOnServer',false},
        SyncClock={false,false,1,2,0,6,'LoginOnServer',false},
        SandboxOptions={false,false,1,2,0,3,'SandboxOptions',false},
        ServerQuit={false,false,0,2,0,2,'LoginOnServer',false},
        MessageForAdmin={false,false,2,2,0,2,'CanSeeMessageForAdmin',false},
        MetaData={false,false,1,2,0,6,'None',false},
        MetaGrid={false,false,1,2,0,2,'LoginOnServer',false},
        WorldMessage={'WorldMessagePacket',false,2,2,0,1,'WorkWithUserlog',false},
        ReceiveCommand={false,false,2,3,0,1,'LoginOnServer',false},
        ReloadOptions={false,false,1,2,0,2,'LoginOnServer',false},
        Kicked={false,false,0,2,0,6,'LoginOnServer',false},
        Ping={false,false,0,0,0,7,'None',false},
        SpawnRegion={false,false,1,2,0,6,'LoginOnServer',false},
        WorldMapPlayerPosition={false,false,1,1,0,3,'LoginOnServer',false},
        WorldMap={false,false,1,2,0,7,'LoginOnServer',false},
        ItemTransaction={false,false,1,3,1,3,'LoginOnServer',false},
        GeneralAction={false,false,1,3,1,1,'LoginOnServer',false},
        NetTimedAction={false,false,1,3,1,3,'LoginOnServer',false},
        BuildAction={false,false,1,3,1,3,'LoginOnServer',false},
        FishingAction={false,false,1,3,1,3,'LoginOnServer',false},
        AddInventoryItemToContainer={false,false,1,3,1,2,'LoginOnServer',false},
        RemoveInventoryItemFromContainer={'RemoveInventoryItemFromContainerPacket',true,1,3,1,3,'EditItem',false},
        ReplaceInventoryItemInContainer={false,false,1,3,1,2,'LoginOnServer',false},
        SyncItemDelete={false,false,1,3,1,3,'EditItem',false},
        AddItemToMap={false,false,1,3,1,2,'LoginOnServer',false},
        AddObjectToMap={false,false,1,3,1,3,'AddItem',false},
        AddCorpseToMap={false,false,1,3,0,3,'LoginOnServer',false},
        RemoveItemFromSquare={false,false,1,3,1,2,'LoginOnServer',false},
        RemoveCorpseFromMap={false,false,1,2,0,3,'LoginOnServer',false},
        RequestItemsForContainer={'RequestItemsForContainerPacket',true,1,2,0,1,'LoginOnServer',false},
        RemoveContestedItemsFromInventory={false,false,1,2,0,2,'LoginOnServer',false},
        ItemStats={'ItemStatsPacket',true,1,3,0,3,'LoginOnServer',false},
        AddBrokenGlass={false,false,1,2,0,3,'LoginOnServer',false},
        AddExplosiveTrap={false,false,1,2,0,2,'LoginOnServer',false},
        SledgehammerDestroy={false,false,1,2,0,3,'UseDebugContextMenu',false},
        SyncPlayerAlarmClock={false,false,1,2,0,3,'LoginOnServer',false},
        SyncWorldAlarmClock={false,false,1,2,0,3,'LoginOnServer',false},
        SyncExtendedPlacement={false,false,1,2,0,3,'LoginOnServer',false},
        SyncItemActivated={'SyncItemActivatedPacket',false,1,3,1,3,'LoginOnServer',false},
        GlobalObjects={false,false,1,2,0,3,'LoginOnServer',false},
        ReceiveModData={false,false,1,2,0,3,'LoginOnServer',false},
        ReceiveContainerModData={'ReceiveContainerModDataPacket',true,1,2,0,3,'LoginOnServer',false},
        GlobalModData={false,false,0,2,0,3,'LoginOnServer',false},
        GlobalModDataRequest={false,false,0,2,0,1,'LoginOnServer',false},
        SyncItemFields={'SyncItemFieldsPacket',true,1,2,1,3,'LoginOnServer',false},
        SyncItemModData={false,false,2,2,1,2,'LoginOnServer',false},
        SyncHandWeaponFields={false,false,1,2,1,2,'LoginOnServer',false},
        PlayerHit={false,false,0,3,0,3,'LoginOnServer',false},
        PlayerHitSquare={false,false,0,3,0,0,'LoginOnServer',false},
        PlayerHitObject={false,false,0,3,0,0,'LoginOnServer',false},
        PlayerHitVehicle={false,false,0,3,0,0,'LoginOnServer',false},
        PlayerHitZombie={false,false,0,3,0,0,'LoginOnServer',false},
        PlayerHitPlayer={false,false,0,3,0,0,'LoginOnServer',false},
        PlayerHitAnimal={false,false,0,3,0,0,'LoginOnServer',false},
        ZombieHitPlayer={false,false,0,3,0,3,'LoginOnServer',false},
        AnimalHitPlayer={false,false,0,3,0,2,'LoginOnServer',false},
        AnimalHitAnimal={false,false,0,3,0,2,'LoginOnServer',false},
        AnimalHitThumpable={false,false,0,3,0,2,'LoginOnServer',false},
        ZombieHitThumpable={false,false,0,3,0,3,'LoginOnServer',false},
        VehicleHitZombie={false,false,0,3,0,3,'LoginOnServer',false},
        VehicleHitPlayer={false,false,0,3,0,3,'LoginOnServer',false},
        VehicleHitAnimal={false,false,0,3,0,1,'LoginOnServer',false},
        PlayerDamage={false,false,2,3,10,2,'LoginOnServer',false},
        PlayerStats={false,false,2,3,12,2,'LoginOnServer',false},
        PlayerHealth={false,false,2,3,14,2,'LoginOnServer',false},
        PlayerInjuries={false,false,2,3,9,2,'LoginOnServer',false},
        PlayerEffects={false,false,2,3,13,2,'LoginOnServer',false},
        PlayerXp={false,false,2,3,11,3,'CanModifyPlayerStatsInThePlayerStatsUI',false},
        AttackCollisionCheckPacket={false,false,0,3,0,1,'LoginOnServer',false},
        PlayerEmptyShot={false,false,2,0,5,3,'LoginOnServer',false},
        PlayerSteppedOnGlass={'PlayerSteppedOnGlassPacket',false,2,2,0,1,'LoginOnServer',false},
        HitStatistic={false,false,2,2,0,2,'LoginOnServer',false},
        PlaySound={false,false,1,2,0,3,'LoginOnServer',false},
        RangedWeaponSound={false,false,1,2,0,3,'LoginOnServer',false},
        LoopedRangedWeaponSound={false,false,1,2,0,3,'LoginOnServer',false},
        WorldSoundPacket={'WorldSoundPacket',false,1,2,0,3,'LoginOnServer',false},
        AddAmbient={false,false,1,2,0,2,'LoginOnServer',false},
        ZombieSound={false,false,1,2,0,2,'LoginOnServer',false},
        PlayWorldSound={false,false,1,2,0,3,'LoginOnServer',false},
        StopSound={false,false,1,2,0,3,'LoginOnServer',false},
        PlaySoundEveryPlayer={false,false,1,2,0,2,'LoginOnServer',false},
        Statistics={false,false,3,1,0,3,'GetStatistic',false},
        ScoreboardUpdate={false,false,1,2,0,3,'LoginOnServer',false},
        Weather={false,false,1,2,0,2,'LoginOnServer',false},
        StartRain={false,false,1,2,0,2,'LoginOnServer',false},
        StopRain={false,false,1,2,0,2,'LoginOnServer',false},
        ClimateManagerPacket={false,false,1,2,0,3,'ClimateManager',false},
        SyncPuddles={false,false,1,2,0,2,'LoginOnServer',false},
        IsoRegionServerPacket={false,false,1,2,0,2,'LoginOnServer',false},
        IsoRegionClientRequestFullUpdate={false,false,1,2,0,1,'LoginOnServer',false},
        SyncNonPvpZone={'SyncNonPvpZonePacket',false,1,2,0,3,'CanSetupNonPVPZone',false},
        SyncThumpable={'SyncThumpablePacket',true,1,2,0,3,'LoginOnServer',false},
        SyncIsoObject={false,false,1,2,3,3,'LoginOnServer',false},
        ClientCommand={false,false,1,2,0,3,'LoginOnServer',false},
        ObjectModData={false,false,2,3,1,3,'LoginOnServer',false},
        ObjectChange={false,false,1,3,0,2,'LoginOnServer',false},
        BloodSplatter={false,false,1,2,0,2,'LoginOnServer',false},
        ZombieDescriptors={false,false,1,2,0,2,'LoginOnServer',false},
        StartFire={false,false,1,2,0,2,'LoginOnServer',false},
        StopFire={false,false,1,2,0,3,'LoginOnServer',false},
        UpdateItemSprite={false,false,1,2,0,3,'LoginOnServer',false},
        SendCustomColor={false,false,2,2,0,2,'LoginOnServer',false},
        SyncCompost={false,false,1,2,0,3,'LoginOnServer',false,'receiveSyncCompost'},
        GetModData={false,false,2,2,0,1,'LoginOnServer',false},
        SyncPerks={false,false,1,2,0,3,'LoginOnServer',false,'receiveSyncPerks'},
        SyncEquippedRadioFreq={false,false,1,2,0,3,'LoginOnServer',false},
        UpdateOverlaySprite={false,false,1,2,0,3,'LoginOnServer',false},
        AddAlarm={false,false,1,2,0,2,'LoginOnServer',false},
        ChangeTextColor={false,false,1,2,0,3,'LoginOnServer',false,'receiveChangeTextColor'},
        SyncCustomLightSettings={false,false,1,2,0,3,'LoginOnServer',false},
        ChunkObjectStateResponse={false,false,1,2,3,2,'LoginOnServer',false},
        ChunkObjectStateRequest={false,false,1,2,3,1,'LoginOnServer',false},
        StartFishSplash={false,false,1,2,0,3,'LoginOnServer',false,'receiveBigWaterSplash'},
        FishingData={false,false,1,2,0,3,'LoginOnServer',false},
        ToxicBuilding={false,false,1,2,0,2,'LoginOnServer',false},
        AddItemInInventory={false,false,1,2,0,2,'LoginOnServer',false},
        PlayerInventory={'PlayerInventoryPacket',false,1,2,0,3,'InspectPlayerInventory',false},
        ExtraInfo={false,false,1,2,0,3,'LoginOnServer',false},
        Teleport={false,false,0,2,0,3,'TeleportToCoordinates',false},
        InvMngReqItem={false,false,1,2,0,1,'InspectPlayerInventory',false},
        InvMngRemoveItem={false,false,1,2,0,3,'InspectPlayerInventory',false},
        InvMngUpdateItem={false,false,1,2,0,1,'InspectPlayerInventory',false},
        ChangePlayerStats={false,false,1,2,0,3,'CanSeePlayersStats',false},
        NetworkUsers={'NetworkUsersPacket',true,2,2,0,2,'SeeNetworkUsers',false},
        PVPEvents={false,false,2,2,0,3,'PVPLogTool',false},
        RequestNetworkUsers={'RequestNetworkUsersPacket',false,2,2,0,1,'SeeNetworkUsers',false},
        NetworkUserAction={false,false,2,2,0,1,'ModifyNetworkUsers',false},
        BanUnbanUserAction={false,false,1,3,0,1,'BanUnbanUser',false},
        TeleportUserAction={false,false,1,3,0,1,'TeleportPlayerToAnotherPlayer',false},
        TeleportToHimUserAction={false,false,1,3,0,1,'TeleportToPlayer',false},
        Roles={false,false,2,2,0,2,'LoginOnServer',false},
        RequestRoles={'RequestRolesPacket',false,2,2,0,1,'RolesRead',false},
        RolesEdit={'RolesEditPacket',false,2,2,0,1,'RolesWrite',false},
        RequestUserLog={'RequestUserLogPacket',false,2,2,0,3,'ReadUserLog',false},
        AddUserlog={'AddUserlogPacket',false,2,2,0,1,'AddUserlog',false},
        RemoveUserlog={'RemoveUserlogPacket',false,2,2,0,1,'WorkWithUserlog',false},
        AddWarningPoint={'AddWarningPointPacket',false,2,2,0,1,'AddUserlog',false},
        ConstructedZone={false,false,1,2,0,3,'LoginOnServer',false,'receiveConstructedZone'},
        RegisterZone={'RegisterZonePacket',false,1,2,0,3,'LoginOnServer',false},
        SyncZone={false,false,2,2,0,3,'LoginOnServer',false},
        FactionInvite={false,false,1,2,0,3,'LoginOnServer',false},
        FactionAccept={false,false,1,2,0,3,'LoginOnServer',false},
        FactionRemoveMember={false,false,1,2,0,1,'LoginOnServer',false},
        FactionChangeOwner={false,false,1,2,0,1,'LoginOnServer',false},
        FactionChangeTag={false,false,1,2,0,1,'LoginOnServer',false},
        FactionChangeTitle={false,false,1,2,0,3,'LoginOnServer',false},
        FactionDisband={false,false,1,2,0,3,'LoginOnServer',false},
        FactionCreate={false,false,1,2,0,1,'LoginOnServer',false},
        FactionSync={false,false,1,2,0,2,'LoginOnServer',false},
        FactionStats={false,false,3,2,0,3,'LoginOnServer',false},
        AddTicket={false,false,2,2,0,1,'LoginOnServer',false},
        ViewedTicket={false,false,2,2,0,1,'AnswerTickets',false},
        ViewTickets={false,false,2,2,0,3,'LoginOnServer',false},
        RemoveTicket={false,false,2,2,0,1,'AnswerTickets',false},
        ViewBannedIPs={false,false,1,2,0,3,'BanUnbanUser',false},
        ViewBannedSteamIDs={false,false,1,2,0,3,'BanUnbanUser',false},
        RequestTrading={'RequestTradingPacket',false,1,2,0,3,'LoginOnServer',false},
        AcceptTrading={'AcceptTradingPacket',false,1,2,0,3,'LoginOnServer',false},
        RejectTrading={'RejectTradingPacket',false,1,2,0,3,'LoginOnServer',false},
        TradingUIAddItem={'TradingUIAddItemPacket',false,1,3,0,3,'LoginOnServer',false},
        TradingUIRemoveItem={'TradingUIRemoveItemPacket',false,1,3,0,3,'LoginOnServer',false},
        TradingUIUpdateState={'TradingUIUpdateStatePacket',false,1,3,0,3,'LoginOnServer',false},
        WarStateSync={false,false,1,2,0,1,'LoginOnServer',false},
        WarSync={false,false,1,2,0,2,'LoginOnServer',false},
        InitPlayerChat={false,false,1,2,0,2,'LoginOnServer',false},
        PlayerJoinChat={false,false,1,2,0,2,'LoginOnServer',false},
        PlayerLeaveChat={false,false,1,2,0,2,'LoginOnServer',false},
        ChatMessageFromPlayer={false,false,1,2,0,1,'LoginOnServer',false},
        ChatMessageToPlayer={false,false,1,2,0,2,'LoginOnServer',false},
        PlayerStartPMChat={false,false,1,2,0,1,'LoginOnServer',false},
        AddChatTab={false,false,1,2,0,2,'LoginOnServer',false},
        RemoveChatTab={false,false,1,2,0,2,'LoginOnServer',false},
        PlayerConnectedToChat={false,false,1,2,0,2,'LoginOnServer',false},
        PlayerNotFound={false,false,1,2,0,2,'LoginOnServer',false},
        SafehouseInvite={false,false,1,2,0,3,'LoginOnServer',false},
        SafehouseAccept={false,false,1,2,0,3,'LoginOnServer',false},
        SafehouseChangeMember={false,false,1,2,0,1,'LoginOnServer',false},
        SafehouseChangeOwner={false,false,1,2,0,1,'LoginOnServer',false},
        SafehouseChangeRespawn={false,false,1,2,0,1,'LoginOnServer',false},
        SafehouseChangeTitle={false,false,1,2,0,1,'LoginOnServer',false},
        SafehouseRelease={false,false,1,2,0,3,'LoginOnServer',false},
        SafehouseClaim={false,false,1,2,0,1,'LoginOnServer',false},
        SafezoneClaim={false,false,1,2,0,1,'CanSetupSafehouses',false},
        SafehouseSync={false,false,1,2,0,2,'LoginOnServer',false},
        PopmanDebugCommand={false,false,1,0,0,3,'ConnectWithDebug',false},
        ServerDebugInfo={false,false,1,0,0,3,'ConnectWithDebug',false},
        ServerLOS={false,false,1,0,0,3,'ConnectWithDebug',false},
        WaveSignal={false,false,1,2,0,3,'LoginOnServer',false},
        PlayerListensChannel={false,false,1,2,0,1,'LoginOnServer',false,'receivePlayerListensChannel'},
        RadioServerData={false,false,1,2,0,3,'LoginOnServer',false},
        RadioDeviceDataState={false,false,1,2,0,3,'LoginOnServer',false},
        RadioPostSilenceEvent={false,false,0,2,0,2,'LoginOnServer',false},
        SyncRadioData={false,false,0,3,0,3,'LoginOnServer',false},
        BodyPartSync={false,false,1,2,0,2,'LoginOnServer',false},
        DebugStory={false,false,2,2,0,1,'CreateStory',false},
        SendItemListNet={false,false,1,2,0,3,'LoginOnServer',false},
        GameEntity={false,false,1,3,0,3,'LoginOnServer',false},
        SyncEntityResource={false,false,1,3,0,2,'LoginOnServer',false},
    }
    local routes={}
    routes.PlayerUpdateReliable=deliveryByName.PlayerUpdateReliable
    routes.PlayerUpdateUnreliable=deliveryByName.PlayerUpdateUnreliable
    routes.HumanVisual=deliveryByName.HumanVisual
    routes.SyncClothing=deliveryByName.SyncClothing
    routes.SyncVisuals=deliveryByName.SyncVisuals
    routes.Equip=deliveryByName.Equip
    routes.AddXPMultiplier=deliveryByName.AddXPMultiplier
    routes.ChangeSafety=deliveryByName.ChangeSafety
    routes.BodyDamageUpdate=deliveryByName.BodyDamageUpdate
    routes.GameCharacterAttachedItem=deliveryByName.GameCharacterAttachedItem
    routes.VariableSync=deliveryByName.VariableSync
    routes.ForageItemFound=deliveryByName.ForageItemFound
    routes.ForageRequestZone=deliveryByName.ForageRequestZone
    routes.ForageSpot=deliveryByName.ForageSpot
    routes.PlayerDropHeldItems=deliveryByName.PlayerDropHeldItems
    routes.RequestMedicalCheck=deliveryByName.RequestMedicalCheck
    routes.AcceptMedicalCheck=deliveryByName.AcceptMedicalCheck
    routes.RejectMedicalCheck=deliveryByName.RejectMedicalCheck
    routes.AnimalCommand=deliveryByName.AnimalCommand
    routes.AnimalUpdateReliable=deliveryByName.AnimalUpdateReliable
    routes.AnimalUpdateUnreliable=deliveryByName.AnimalUpdateUnreliable
    routes.VehiclePhysicsReliable=deliveryByName.VehiclePhysicsReliable
    routes.VehiclePhysicsUnreliable=deliveryByName.VehiclePhysicsUnreliable
    routes.EatFood=deliveryByName.EatFood
    routes.WorldMessage=deliveryByName.WorldMessage
    routes.RemoveInventoryItemFromContainer=deliveryByName.RemoveInventoryItemFromContainer
    routes.RequestItemsForContainer=deliveryByName.RequestItemsForContainer
    routes.ItemStats=deliveryByName.ItemStats
    routes.SyncItemActivated=deliveryByName.SyncItemActivated
    routes.ReceiveContainerModData=deliveryByName.ReceiveContainerModData
    routes.SyncItemFields=deliveryByName.SyncItemFields
    routes.PlayerSteppedOnGlass=deliveryByName.PlayerSteppedOnGlass
    routes.WorldSoundPacket=deliveryByName.WorldSoundPacket
    routes.SyncNonPvpZone=deliveryByName.SyncNonPvpZone
    routes.SyncThumpable=deliveryByName.SyncThumpable
    routes.SyncCompost=deliveryByName.SyncCompost
    routes.SyncPerks=deliveryByName.SyncPerks
    routes.ChangeTextColor=deliveryByName.ChangeTextColor
    routes.StartFishSplash=deliveryByName.StartFishSplash
    routes.PlayerInventory=deliveryByName.PlayerInventory
    routes.NetworkUsers=deliveryByName.NetworkUsers
    routes.RequestNetworkUsers=deliveryByName.RequestNetworkUsers
    routes.RequestRoles=deliveryByName.RequestRoles
    routes.RolesEdit=deliveryByName.RolesEdit
    routes.RequestUserLog=deliveryByName.RequestUserLog
    routes.AddUserlog=deliveryByName.AddUserlog
    routes.RemoveUserlog=deliveryByName.RemoveUserlog
    routes.AddWarningPoint=deliveryByName.AddWarningPoint
    routes.ConstructedZone=deliveryByName.ConstructedZone
    routes.RegisterZone=deliveryByName.RegisterZone
    routes.RequestTrading=deliveryByName.RequestTrading
    routes.AcceptTrading=deliveryByName.AcceptTrading
    routes.RejectTrading=deliveryByName.RejectTrading
    routes.TradingUIAddItem=deliveryByName.TradingUIAddItem
    routes.TradingUIRemoveItem=deliveryByName.TradingUIRemoveItem
    routes.TradingUIUpdateState=deliveryByName.TradingUIUpdateState
    routes.PlayerListensChannel=deliveryByName.PlayerListensChannel
    local net,arena={},{}
    ZomboidNetData,ZomboidNetDataPool=net,arena
    local netMT,arenaMT={__index=net,__metatable=false},{__index=arena,__metatable=false}
    local pools=setmetatable({},{__mode='k'})
    local parked=setmetatable({},{__mode='k'})
    local function kinds() return api.enumClass('zombie.network.PacketTypes$PacketType') end
    function net.new(size)
        local b=api.entityBuffer(size or 2048)
        return setmetatable({length=0,time=0,connection=0,buffer=ByteBufferReader.new(b)},netMT)
    end
    function net:reset()
        self.type,self.length,self.connection,self.time=nil,0,0,0
        self.source,self.identities,self.generation,self.cell=nil,nil,nil,nil
        self.buffer:clear()
    end
    function net:read(id,src,view)
        assert(not parked[self] and private[view] and not private[view].projected,'invalid packet owner')
        local raw=src.bb or src
        local n=raw:remaining()
        assert(n<=self.buffer:capacity(),'oversized packet')
        self:reset()
        self.type=kinds().getById(id)
        self.connection,self.length,self.source=view:getConnectedGUID(),n,view
        self.buffer:put(raw)
        self.buffer:flip()
    end
    function net:isConnect() return false end
    function net:isDisconnect() return false end
    function arena.new()
        local v=setmetatable({},arenaMT)
        pools[v]={}
        return v
    end
    function arena:get()
        local store=assert(pools[self])
        local data=table.remove(store)
        if not data then return net.new() end
        parked[data]=nil
        return data
    end
    function arena:getLong(size) return net.new(size) end
    function arena:discard(data)
        local store=assert(pools[self])
        assert(not parked[data],'packet already released')
        data:reset()
        if data.buffer:capacity()==2048 and #store<32 then
            parked[data]=true
            store[#store+1]=data
        end
    end
    arena.instance=arena.new()
    -- The scheduler owns a separate pool. No caller can keep an alias to a
    -- recycled receive buffer by borrowing from the public script pool.
    local pool=arena.new()
    local motion,ordinary={},{}
    local queuedBytes,queueCount=0,0
    local function identify(view)
        local d=private[view]
        if not d or d.projected or not d.ready or not connected(d) or not d.listed
            or sessions[d.guid]~=view or slots[d.index]~=view or not username(d) then return end
        local cell,ids=nil,{}
        for i=0,3 do
            local p=d.players[i]
            if p then
                if owners[p]~=view or not api.isPreviewPlayer(p) or not api.scratchCell(p:getCell()) or
                    cell and cell~=p:getCell() then return end
                cell=p:getCell()
                ids[i]={p,p:getOnlineID(),p:getUsername()}
            end
        end
        if cell then return d,cell,ids end
    end
    local function boundPacket(data)
        local view=sessions[data.connection]
        if not view or view~=data.source then return end
        local d,cell,ids=identify(view)
        if not d or d.generation~=data.generation or cell~=data.cell or username(d)~=data.username then return end
        for i=0,3 do
            local p,q=ids[i],data.identities[i]
            if p and (not q or p[1]~=q[1] or p[2]~=q[2] or p[3]~=q[3]) or q and not p then return end
        end
        return view
    end
    local capabilityClass=assert(api.enumClass("zombie.characters.Capability"))
    function api.privateIdentity(view)
        local d,cell,ids=identify(view)
        if not d then return end
        return {connection=d.guid,source=view,cell=cell,identities=ids,generation=d.generation,
            username=username(d),role=d.role}
    end
    function api.currentIdentity(s,view)
        return s and view and s.source==view and boundPacket(s)==view and private[view].role==s.role
    end
    function con:updatePing()
        local d=mutable(self)
        local peer=self:getPeer()
        if not peer then return end
        local a,b,c=peer:GetAveragePing(d.guid),peer:GetLowestPing(d.guid),peer:GetLastPing(d.guid)
        if connected(d) and peer==self:getPeer() then d.averagePing,d.lowestPing,d.lastPing=a,b,c end
    end
    function con:getAveragePing() return private[self].averagePing or 0 end
    function con:getLowestPing() return private[self].lowestPing or 0 end
    function con:getMTUSize()
        local peer=self:getPeer()
        if peer then return peer:GetMTUSize(self:getConnectedGUID()) end
    end
    function con:getLastPing() return private[self].lastPing or 0 end
    function con:getConnectionType()
        local types=api.enumClass('zombie.core.raknet.UdpConnection$ConnectionType')
        local d=private[self]
        if not connected(d) then return types.Disconnected end
        local peer=self:getPeer()
        if peer and peer.GetConnectionType then
            return types.values()[peer:GetConnectionType(d.guid)+1] or types.Disconnected
        end
        return d.projected and types.UDPRakNet or types.Disconnected
    end
    local function authorized(d,route)
        if not route or route[6]%2==0 then return false end
        local role=d.role
        local capability=capabilityClass[route[7]]
        return route[7]=='None' or role~=nil and capability~=nil and role:hasCapability(capability)
    end
    local function cache(d)
        if not d.cache then d.cache={packets={},hashes={},times={}} end
        return d.cache
    end
    local function packetRoute(kind)
        if kind and kind.getId and kinds().getById(kind:getId())==kind then return routes[kind:name()] end
    end
    local function newPacket(route,cell)
        local class=route and route[1] and rawget(_G,route[1])
        if not class or not class.new then return end
        if route[2] then return class.new(cell) end
        return class.new()
    end
    function con:getPacket(kind)
        local d,cell=identify(self)
        local route=packetRoute(kind)
        if not d or not route then return end
        local packets=cache(d).packets
        local entry=packets[kind]
        if not entry or entry.cell~=cell or entry.generation~=d.generation then
            local packet=newPacket(route,cell)
            if not packet then return end
            entry={value=packet,cell=cell,generation=d.generation}
            packets[kind]=entry
        end
        return entry.value
    end
    function con:isHashEquals(kind,hash)
        local hashes=cache(mutable(self)).hashes
        local old=hashes[kind]
        hashes[kind]=hash
        return old==hash
    end
    local function expireTimes(entries,now)
        local n=0
        for _,at in ipairs(entries) do
            if now<=at+1000 and now>=at then n=n+1 entries[n]=at end
        end
        for i=#entries,n+1,-1 do entries[i]=nil end
    end
    function con:isLimitExceeded(kind)
        local all=cache(mutable(self)).times
        assert(kinds().getById(kind:getId())==kind,'invalid packet kind')
        local now=getTimestampMs()
        for _,entries in pairs(all) do expireTimes(entries,now) end
        local entries=all[kind] or {}
        all[kind]=entries
        if #entries>getServerOptions():getInteger('MaxPacketsPerSecond') then return true end
        entries[#entries+1]=now
        return false
    end
    function con:isOwnPlayerOnServer(p)
        return not isServer() or api.isPreviewPlayer(p) and self:hasPlayer(p)
    end
    local function start(view,ping)
        local d,cell=identify(view)
        assert(d,'unbound private sender')
        local field=ping and 'pingWriter' or 'writer'
        assert(not d[field],'packet writer in use')
        local out=ByteBufferWriter.new(api.entityBuffer(ping and 50 or 1000000))
        d[field]={out=out,generation=d.generation,cell=cell}
        if not ping then d.lastPosition=0 end
        return out
    end
    function con:startPacket() return start(self,false) end
    function con:startPingPacket() return start(self,true) end
    function con:getBufferPosition()
        local d=private[self]
        return d.writer and d.writer.out:position() or d.lastPosition or 0
    end
    function con:cancelPacket()
        local d=mutable(self)
        if d.writer then d.lastPosition=d.writer.out:position() d.writer=nil end
    end
    local function flipSendUnlock(view,ping,priority,reliability,channel)
        local d,cell=identify(view)
        local field=ping and 'pingWriter' or 'writer'
        local state=private[view][field]
        private[view][field]=nil
        if not state or not d or d.generation~=state.generation or cell~=state.cell then return false end
        local b=state.out.bb
        local n=b:position()
        b:flip()
        if not ping then d.lastPosition=0 end
        local kind
        if ping then
            if n<4 or b:getInt()~=28 then return false end
        else
            if n<3 or b:get()%256~=134 then return false end
            kind=kinds().getById(b:getShort())
            if not kind then return false end
        end
        local payload=api.entityBuffer(b:remaining())
        payload:put(b):flip()
        local attributes={priority=priority,reliability=reliability,channel=channel,bytes=n}
        local name=ping and 'Ping' or kind:name()
        local sent=api.deliverPreviewFrame(cell,nil,0,0,name,payload,nil,view,attributes)
        if sent then
            d.outBytes=(d.outBytes or 0)+n
            d.outPackets=(d.outPackets or 0)+1
        end
        return sent
    end
    function con:endPacket(priority,reliability,channel)
        return flipSendUnlock(self,false,priority or 1,reliability or 3,channel or 0)
    end
    function con:endPacketImmediate() return self:endPacket(0,3,0) end
    function con:endPacketUnordered() return self:endPacket(2,2,0) end
    function con:endPacketUnreliable() return flipSendUnlock(self,false,2,1,0) end
    function con:endPacketSuperHighUnreliable() return self:endPacket(0,1,0) end
    function con:endPingPacket() return flipSendUnlock(self,true,0,1,0) end
    local packetClass=kinds()
    PacketTypes={PacketType=packetClass}
    local settings=setmetatable({},{__mode='k'})
    local setting={}
    local settingMT={__index=setting,__metatable=false}
    PacketSetting={HandlingType={None=0,Server=1,Client=2,ClientLoading=4,All=7}}
    function PacketSetting.HandlingType.getType(server,client,loading)
        return (server and 1 or 0)+(client and 2 or 0)+(loading and 4 or 0)
    end
    function setting:priority() return settings[self][3] end
    function setting:reliability() return settings[self][4] end
    function setting:ordering() return settings[self][5] end
    function setting:handlingType() return settings[self][6] end
    function setting:requiredCapability() return capabilityClass[settings[self][7]] end
    function setting:isCached() return settings[self][8] end
    local function getPacketSetting(kind)
        if not kind or not kind.getId or packetClass.getById(kind:getId())~=kind then return end
        local route=deliveryByName[kind:name()]
        if not route then return end
        local value=setmetatable({},settingMT)
        settings[value]=route
        return value
    end
    function PacketTypes.doPingPacket(out) out:putInt(28) end
    local function doPacket(kind,out)
        out:putByte(134)
        out:putShort(kind:getId())
    end
    local function logPacket(kind,view,packet)
        local detail=kind:name()
        if packet and packet.getDescription then detail=packet:getDescription() end
        print('['..tostring(view:getIDStr() or view:getConnectedGUID())..'] '..detail)
    end
    local function send(kind,view)
        local route=packetRoute(kind)
        if not route then view:cancelPacket() return false end
        local sent=view:endPacket(route[3],route[4],route[5])
        if sent and kind:isLogEnabled() then logPacket(kind,view,view:getPacket(kind)) end
        return sent
    end
    local logging={}
    local function isLogEnabled(kind) return logging[kind]==true end
    local function setLogEnabled(kind,value) logging[kind]=value==true end
    local function configurePacket(kind)
        kind.doPacket,kind.send=doPacket,send
        kind.isLogEnabled,kind.setLogEnabled=isLogEnabled,setLogEnabled
        local data=assert(getPacketSetting(kind),'unconfigured packet')
        kind.packetPriority,kind.packetReliability,kind.orderingChannel=data:priority(),data:reliability(),data:ordering()
        local mask=data:handlingType()
        kind.handlingType=PacketSetting.HandlingType.getType(mask%2==1,mask%4>=2,mask>=4)
        kind.requiredCapability,kind.isCached=data:requiredCapability(),data:isCached()
    end
    for i=0,packetClass.values():size()-1 do
        configurePacket(packetClass.getById(i))
    end
    local function destination(target)
        if private[target] then return target end
        if owners[target] then return owners[target] end
        if type(target)=='string' then
            for _,view in pairs(sessions) do
                if view:hasPlayer(target) then return view end
            end
        end
    end
    INetworkPacket=INetworkPacket or {}
    INetworkPacket.getPacketSizeBytes=defaults.getPacketSizeBytes
    INetworkPacket.isConsistent=defaults.isConsistent
    INetworkPacket.isPostponed=defaults.isPostponed
    INetworkPacket.shouldInstantiate=defaults.shouldInstantiate
    local function encodePacket(p,view,kind,out)
        kind:doPacket(out)
        p:write(out)
        local r=packetRoute(kind)
        if r[8] then
            local image=api.bufferCursor(out)
            image:flip()
            if view:isHashEquals(kind,image:hashCode()) then view:cancelPacket() return false end
        end
        return kind:send(view)
    end
    function INetworkPacket.sendToClient(packet,kind,target)
        local view=destination(target)
        if not view or not identify(view) or not packetRoute(kind) then return false end
        local out=view:startPacket()
        local ok,result=api.protectedCall(encodePacket,packet,view,kind,out)
        if not ok then
            local d=private[view]
            if d.writer and d.writer.out==out then d.writer=nil end
        end
        return ok and result==true
    end
    function INetworkPacket.send(target,kind,...)
        local view=destination(target)
        if not view or not identify(view) then return false end
        local packet=view:getPacket(kind)
        if not packet or not packet.setData then return false end
        packet:setData(...)
        return INetworkPacket.sendToClient(packet,kind,view)
    end
    local function broadcast(kind,excluded,cell,...)
        local sent=0
        local omit=excluded and private[excluded]
        if excluded and not omit then return 0 end
        for i=0,engine.connections:size()-1 do
            local view=engine.connections:get(i)
            local d,current=identify(view)
            if d and (not omit or d.guid~=omit.guid) and view:isFullyConnected()
                and (not cell or cell==current) and INetworkPacket.send(view,kind,...) then sent=sent+1 end
        end
        return sent
    end
    function INetworkPacket.sendToAll(kind,...)
        local first=...
        if first==nil or private[first] then
            if select('#',...)==0 then return broadcast(kind,nil,nil) end
            local cell
            if first then
                local state=api.privateIdentity(first)
                if not state then return 0 end
                cell=state.cell
            end
            return broadcast(kind,first,cell,select(2,...))
        end
        return broadcast(kind,nil,nil,...)
    end
    function api.callbackIdentity(view,kind,method)
        local d=identify(view)
        local route=packetRoute(kind)
        if d and authorized(d,route) and route[9]==method then return api.privateIdentity(view) end
    end
    function api.privateBroadcast(cell,excluded,x,y,radius,kind,packet)
        local sent=0
        for i=0,engine.connections:size()-1 do
            local target=engine.connections:get(i)
            if target~=excluded and target:isFullyConnected() then
                local d,current=identify(target)
                if d and (not cell or current==cell) and (not x or
                    radius and target:RelevantTo(x,y,radius) or not radius and target:isRelevantTo(x,y))
                    and INetworkPacket.sendToClient(packet,kind,target) then sent=sent+1 end
            end
        end
        return sent
    end
    function server.addIncoming(id,input,view)
        local d,cell,ids=identify(view)
        local kind=kinds().getById(id)
        if not d or not kind or not authorized(d,packetRoute(kind)) then return false end
        local src=input.bb or input
        local n=src:remaining()
        if queueCount>=128 or queuedBytes+n>262144 or src:limit()>1048576 then return false end
        local data=src:limit()>2048 and pool:getLong(src:limit()) or pool:get()
        data:read(id,input,view)
        data.cell,data.identities,data.time=cell,ids,getTimestampMs()
        data.generation,data.username=d.generation,username(d)
        local name=kind:name()
        local target=queue
        if name=='PlayerUpdateReliable' or name=='PlayerUpdateUnreliable' then target=motion
        elseif name=='VehiclePhysicsReliable' or name=='VehiclePhysicsUnreliable' then target=ordinary end
        target[#target+1]=data
        queuedBytes,queueCount=queuedBytes+n,queueCount+1
        return true
    end
    local function parseServer(packet,view,reader)
        local parse=packet.parseServer or packet.parse
        if not parse or not packet.processServer then return false end
        if parse(packet,reader,view)==false or reader:remaining()~=0 then return false end
        local consistent=packet.isConsistent or defaults.isConsistent
        if not consistent(packet,view) then return false end
        return true
    end
    local function onServerPacket(data,view)
        local kind=data.type
        local route=routes[kind:name()]
        if not authorized(private[view],route) then return false end
        if view:isLimitExceeded(kind) then
            private[view].excessPackets=(private[view].excessPackets or 0)+1
        end
        local bytes=api.entityBuffer(data.length)
        bytes:put(api.bufferCursor(data.buffer)):flip()
        local reader=ByteBufferReader.new(bytes:asReadOnlyBuffer())
        if route[9] then
            local receiver=server[route[9]]
            if not receiver or boundPacket(data)~=view then return false end
            if kind:isLogEnabled() then logPacket(kind,view) end
            return receiver(reader,view,kind:getId())==true and reader:remaining()==0
        end
        local packet=view:getPacket(kind)
        if not packet then return false end
        local delayed=packet.isPostponed or defaults.isPostponed
        if delayed(packet) or (packet.shouldInstantiate or defaults.shouldInstantiate)(packet) then
            packet=newPacket(route,data.cell)
            if not packet then return false end
        end
        if boundPacket(data)~=view or not authorized(private[view],route) then return false end
        if not parseServer(packet,view,reader) or boundPacket(data)~=view then return false end
        if not authorized(private[view],route) then return false end
        if kind:isLogEnabled() then logPacket(kind,view,packet) end
        return packet:processServer(kind,view)~=false
    end
    local function mainLoopDealWithNetData(data)
        local view=boundPacket(data)
        local ok,result=false,false
        if view then ok,result=api.protectedCall(onServerPacket,data,view) end
        if view then
            local d=private[view]
            if ok and result then d.processed=(d.processed or 0)+1
            else d.rejected=(d.rejected or 0)+1 end
        end
        queuedBytes,queueCount=queuedBytes-data.length,queueCount-1
        data.username=nil
        pool:discard(data)
    end
    function api.advanceConnectionQueues()
        local due={}
        for _,removal in pairs(delayed) do
            local expired=removal:isCooldown()
            if not expired then
                local d=private[removal.connection]
                for i=0,3 do
                    local p=d.players[i]
                    if api.isPreviewPlayer(p) and p:isDead() and p:isOnDeathDone() then expired=true break end
                end
            end
            if expired then due[#due+1]=removal end
        end
        for _,removal in ipairs(due) do removal:disconnect() end
        if #queue==0 and queueCount==0 and not next(sessions) then return end
        local jobs,updates,background=queue,motion,ordinary
        queue,motion,ordinary={},{},{}
        for _,job in ipairs(jobs) do
            if job:isConnect() then job:connect()
            elseif job:isDisconnect() then job:disconnect()
            else mainLoopDealWithNetData(job) end
        end
        for _,data in ipairs(updates) do mainLoopDealWithNetData(data) end
        for _,data in ipairs(background) do mainLoopDealWithNetData(data) end
        for _,view in pairs(sessions) do
            local d=private[view]
            if d.fullyConnected and not d.ready then view:checkReady() end
        end
    end
end
function api.connectionView(id,range,flags)
    local p=idToPlayer(id)
    local c=bound[id]
    if not c or not rawequal(private[c].players[0],p) then c=create(floor(id/4)) bound[id]=c end
    local d=private[c]
    d.projected,d.fullyConnected,d.ready=true,true,true
    d.players[0],d.playerIds[0],d.usernames[0]=p,id,p:getUsername()
    d.userName=d.usernames[0]
    d.chunkGridWidth,d.relevantRange=range,floor(range/2)+2
    d.releventPos[0]=Vector3.new(p:getX(),p:getY(),p:getZ())
    d.role=p.getRole and p:getRole()
    d.flags,d.loadedCells[0]=flags,nil
end
local release=api.remove
function api.remove(id)
    bound[id]=nil
    return release(id)
end
"#;
