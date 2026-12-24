use super::{Lua,Table,ChunkMode};

// Only detached value objects reach these accessors. Text and collection
// identities belong to this Lua instance, including arbitrary string bytes.
fn directory_values(lua: &Lua) -> mlua::Result<Table> {
    fn read<T: mlua::FromLua + mlua::IntoLua + 'static>(
        lua: &Lua, methods: &Table, name: &'static str, field: &'static str,
        get: fn(&Option<()>) -> Option<()>,
    ) -> mlua::Result<()> {
        methods.raw_set(name, lua.create_function(move |_, row: Table| {
            let value = row.raw_get::<Option<T>>(field)?;
            Ok(get(&value.as_ref().map(|_| ())).and(value))
        })?)
    }
    fn write<T: mlua::FromLua + mlua::IntoLua + 'static>(
        lua: &Lua, methods: &Table, name: &'static str, field: &'static str,
        set: fn(&mut Option<bool>, Option<bool>),
    ) -> mlua::Result<()> {
        methods.raw_set(name, lua.create_function(move |_, (row, value): (Table, Option<T>)| {
            let prior = row.raw_get::<Option<T>>(field)?;
            let mut slot = prior.as_ref().map(|_| false);
            set(&mut slot, value.as_ref().map(|_| true));
            row.raw_set(field, slot.and_then(|new| if new { value } else { prior }))
        })?)
    }
    let classes = lua.create_table()?;
    let result = lua.create_table()?;
    let entry = lua.create_table()?;
    let event = lua.create_table()?;
    read::<mlua::String>(lua, &entry, "getIp", "ip", crate::native_methods::migrated_d4f3164dfa8097f729ad)?;
    read::<mlua::String>(lua, &entry, "getReason", "reason", crate::native_methods::migrated_6477ea1fbc8e19dde5fc)?;
    read::<mlua::String>(lua, &entry, "getUsername", "username", crate::native_methods::migrated_e34bea83451dc0f612a1)?;
    write::<mlua::String>(lua, &entry, "setIp", "ip", crate::native_methods::migrated_f99d88a7494c102f24cb)?;
    write::<mlua::String>(lua, &entry, "setReason", "reason", crate::native_methods::migrated_e6668aa9703c95929071)?;
    write::<mlua::String>(lua, &entry, "setUsername", "username", crate::native_methods::migrated_f396f95ad1918eb6fa31)?;
    read::<Table>(lua, &result, "getColumns", "columns", crate::native_methods::migrated_4fb87c8576b9fb7a409f)?;
    read::<mlua::String>(lua, &result, "getTableName", "tableName", crate::native_methods::migrated_73a417015178b10c4554)?;
    read::<mlua::String>(lua, &result, "getType", "type", crate::native_methods::migrated_679b9773feab3bd10f6c)?;
    read::<Table>(lua, &result, "getValues", "values", crate::native_methods::migrated_52012f337d3a3ab02045)?;
    write::<Table>(lua, &result, "setColumns", "columns", crate::native_methods::migrated_e12dcc1676679978dfd3)?;
    write::<mlua::String>(lua, &result, "setTableName", "tableName", crate::native_methods::migrated_67ea084ee22a26573ea4)?;
    write::<mlua::String>(lua, &result, "setType", "type", crate::native_methods::migrated_01d4e31c784817b8553c)?;
    event.raw_set("getX", lua.create_function(|_, row: Table| Ok(crate::native_methods::migrated_fe21835b8ad961df540c(&row.raw_get::<f32>("x")?)))?)?;
    event.raw_set("getY", lua.create_function(|_, row: Table| Ok(crate::native_methods::migrated_c43a1f9e34ad1b0bc408(&row.raw_get::<f32>("y")?)))?)?;
    event.raw_set("getZ", lua.create_function(|_, row: Table| Ok(crate::native_methods::migrated_c5f7e9b7d8c394e4d9d7(&row.raw_get::<f32>("z")?)))?)?;
    #[derive(Copy, Clone, PartialEq, Eq)]
    enum Field { Event, Format, Calendar, Date, Timestamp, Wielder, Target }
    use Field::*;
    type Text = Option<mlua::String>;
    fn assign(row: Table, stamp: Text, wielder: Text, target: Text, x: f32, y: f32, z: f32) -> mlua::Result<()> {
        let mut fields = (row, stamp, wielder, target);
        let (at, who, to) = (fields.1.as_ref().map(|_| Timestamp),
            fields.2.as_ref().map(|_| Wielder), fields.3.as_ref().map(|_| Target));
        crate::native_methods::migrated_ead4049dea1f7dce21e8(&mut fields, Event, at, who, to, x, y, z,
            |s, _, n| s.0.raw_set("x", n),
            |s, _, n| s.0.raw_set("y", n),
            |s, _, n| s.0.raw_set("z", n),
            |s, _, h| s.0.raw_set("wielder", h.and(s.2.clone())),
            |s, _, h| s.0.raw_set("target", h.and(s.3.clone())),
            |s, _, h| s.0.raw_set("timestamp", h.and(s.1.clone())))
    }
    event.raw_set("isSet", lua.create_function(|_, row: Table| {
        let mut names = (row.raw_get::<Text>("wielder")?, row.raw_get::<Text>("target")?);
        crate::native_methods::migrated_76691a5ac23b7edda292(&mut names, Event, |s, _| Ok::<_, mlua::Error>(s.0.as_ref().map(|_| Wielder)),
            |s, token| match token {
                Some(Wielder) => Ok(s.0.as_ref().is_none_or(|v| v.as_bytes().is_empty())),
                Some(Target) => Ok(s.1.as_ref().is_none_or(|v| v.as_bytes().is_empty())),
                None => Ok(true),
                _ => Err(mlua::Error::runtime("invalid event string")),
            },
            |s, _| Ok(s.1.as_ref().map(|_| Target)))
    })?)?;
    classes.raw_set("dated", lua.create_function(|_, (r,t,w,d,x,y,z): (Table,Text,Text,Text,f32,f32,f32)| {
        assign(r,t,w,d,x,y,z)
    })?)?;
    classes.raw_set("current", lua.create_function(|_, (r,w,d,x,y,z,clock,format):
        (Table,Text,Text,f32,f32,f32,mlua::Function,mlua::Function)| {
        let (who, to) = (w.as_ref().map(|_| Wielder), d.as_ref().map(|_| Target));
        let mut dates = (0i64, None::<mlua::String>);
        crate::native_methods::migrated_a9f114e82189b16e5a8a(&mut dates, Event, who, to, x,y,z,
            |_| Ok::<_,mlua::Error>(Some(Format)),
            |s| { s.0 = clock.call::<i64>(())?; Ok(Some(Calendar)) },
            |_, h| match h {
                Some(Calendar) => Ok(Some(Date)),
                _ => Err(mlua::Error::runtime("invalid event calendar")),
            },
            |s, _, _| { s.1 = Some(format.call::<mlua::String>(s.0)?); Ok(Some(Timestamp)) },
            |s, _, at, a, b, x, y, z| assign(r.clone(), at.and(s.1.clone()),
                a.and(w.clone()), b.and(d.clone()), x, y, z))
    })?)?;
    classes.raw_set("result", result)?;
    classes.raw_set("entry", entry)?;
    classes.raw_set("event", event)?;
    Ok(classes)
}

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    // Clip at the Java UTF-16 boundary without splitting a scalar.
    let clip=lua.create_function(|_,s:String|{
        let mut remaining=256usize;
        Ok(s.chars().take_while(|ch| match remaining.checked_sub(ch.len_utf16()) {
            Some(n)=>{remaining=n;true}
            None=>false,
        }).collect::<String>())
    })?;
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>((api.clone(),clip,directory_values(lua)?))
}
const METHODS:&str=r#"
local api,clip,records=...
local db=ServerWorldDatabase.instance
local cap=api.enumClass('zombie.characters.Capability')
local packet=api.enumClass('zombie.network.PacketTypes$PacketType')
local kinds=api.enumClass('zombie.network.Userlog$UserlogType')
local auth=api.enumClass('zombie.characters.NetworkUser$AuthType')
local transport=api.enumClass('zombie.core.raknet.UdpConnection$ConnectionType')
local function object(class) return setmetatable({},{__index=class,__metatable=false}) end
do
    DBResult,DBBannedIP,PVPEvent=records.result,records.entry,records.event
    function DBResult.new()
        local value=object(records.result)
        value.values,value.columns=HashMap.new(),ArrayList.new()
        return value
    end
    function DBBannedIP.new(username,ip,reason)
        local value=object(records.entry)
        value:setUsername(username)
        value:setIp(ip)
        value:setReason(reason)
        return value
    end
    local function formatEvent(stamp)
        return SimpleDateFormat.new('dd-MM-yy HH:mm:ss.SSS'):format(stamp)
    end
    function PVPEvent.new(wielder,target,x,y,z)
        local value=object(records.event)
        value:reset(wielder,target,x,y,z)
        return value
    end
    function PVPEvent:reset(...)
        local n=select('#',...)
        if n==6 then return records.dated(self,...) end
        assert(n==5,'invalid event argument count')
        local wielder,target,x,y,z=...
        return records.current(self,wielder,target,x,y,z,getTimestampMs,formatEvent)
    end
end
local function clean(value,n)
    return type(value)=='string' and #value<=n and value:find('%S') and not value:find('%c')
end
local function positive(n)
    return type(n)=='number' and n>=1 and n<=2147483647 and n%1==0
end
local function count(input,limit)
    local n=input:getInt()
    assert(n>=0 and n<=limit,'invalid directory size')
    return n
end
local function values(list)
    if list.iterator then
        local it=list:iterator()
        return function() if it:hasNext() then return it:next() end end
    end
    local k,v
    return function() k,v=next(list,k) return v end
end
local function lookup(map,key)
    if type(map.get)=='function' then return map:get(key) end
    return map[key]
end
local function store(map,key,value)
    if type(map.put)=='function' then map:put(key,value) else map[key]=value end
end
local typeList=kinds.values()
function kinds.fromIndex(n)
    assert(type(n)=='number' and n%1==0 and n>=0 and n<#typeList,'unknown user log type')
    return typeList[n+1]
end
function kinds.FromString(name) return kinds.valueOf(name) end
local function logIndex(value) return value:ordinal() end
for _,value in ipairs(typeList) do value.index=logIndex end
local log={}
Userlog={UserlogType=kinds}
function Userlog.new(name,kind,text,author,amount,stamp)
    if type(name)~='string' then
        local b=name
        name,kind,text,author,stamp,amount=b:getUTF(),b:getUTF(),b:getUTF(),b:getUTF(),b:getUTF(),b:getInt()
    end
    local e=object(log)
    e.username,e.type,e.text,e.issuedBy,e.lastUpdate,e.amount=name,kind,text,author,stamp,amount
    return e
end
function log:getUsername() return self.username end
function log:getType() return self.type end
function log:getText() return self.text end
function log:getIssuedBy() return self.issuedBy end
function log:getAmount() return self.amount end
function log:setAmount(n) self.amount=n end
function log:getLastUpdate() return self.lastUpdate end
function log:write(b)
    b:putUTF(self.username) b:putUTF(self.type) b:putUTF(self.text)
    b:putUTF(self.issuedBy) b:putUTF(self.lastUpdate) b:putInt(self.amount)
end

-- This database contains detached users only. No password, IP, or
-- external account records are imported from the operator's database.
local rows,roster={},{}
local rowCount,byteCount,rosterCount=0,0,0
local function footprint(r) return #r.username+#r.type+#r.text+#r.issuedBy+#r.lastUpdate+14 end
function db:getUserlog(name)
    local list=ArrayList.new()
    for _,r in ipairs(rows[name] or {}) do
        list:add(Userlog.new(name,r.type,r.text,r.issuedBy,r.amount,r.lastUpdate))
    end
    return list
end
function db:addUserlog(name,kind,text,issuer,amount)
    if not clean(name,256) or not clean(text,2048) or not clean(issuer,256) or not positive(amount)
        or not kind or kinds[kind:name()]~=kind then return false end
    local date=SimpleDateFormat.new('yyyy-MM-dd HH:mm:ss'):format(getTimestampMs())
    local code=kind:name()
    local list=rows[name] or {}
    local mergeText=kind==kinds.LuaChecksum or kind==kinds.DupeItem
    if kind~=kinds.AdminLog and kind~=kinds.WarningPoint then
        for _,row in ipairs(list) do
            if row.type==code and (mergeText or row.text==text and row.issuedBy==issuer) then
                local nextSize=byteCount-#row.text+#text
                if row.amount==2147483647 or nextSize>524288 then return false end
                row.text,row.lastUpdate,row.amount=text,date,row.amount+1
                byteCount=nextSize
                return true
            end
        end
    end
    local r=Userlog.new(name,code,text,issuer,amount,date)
    local nextSize=byteCount+footprint(r)
    if rowCount>=4096 or nextSize>524288 then return false end
    list[#list+1]=r
    rows[name],rowCount,byteCount=list,rowCount+1,nextSize
    return true
end
function db:addWarningPoint(name,reason,amount,issuer)
    if not roster[name] then return "User "..name.." doesn't exist.",false end
    if self:addUserlog(name,kinds.WarningPoint,reason,issuer,amount) then
        return 'Added a warning point on '..name..' reason: '..reason,true
    end
    return nil,false
end
local function erase(name,kind,text)
    local keep={}
    for _,r in ipairs(rows[name] or {}) do
        if not kind or r.type==kind and r.text==text then
            rowCount,byteCount=rowCount-1,byteCount-footprint(r)
        else keep[#keep+1]=r end
    end
    rows[name]=#keep>0 and keep or nil
end
function db:removeUserLog(name,kind,text) if kind and text then erase(name,kind,text) end end
function db:removeWholeUserLog(name) erase(name) end
function db:getUserCounter(name,kind)
    local total=0
    for _,r in ipairs(rows[name] or {}) do
        if r.type==kind then total=(total+r.amount)%4294967296 end
    end
    return total>=2147483648 and total-4294967296 or total
end
function db:updateUserCounters(users)
    for user in values(users) do
        local name=user:getUsername()
        user:setWarningPoints(self:getUserCounter(name,'WarningPoint'))
        user:setSuspicionPoints(self:getUserCounter(name,'SuspiciousActivity'))
        user:setKicks(self:getUserCounter(name,'Kicked'))
    end
end
local user={}
NetworkUser={AuthType=auth}
function NetworkUser.new(world,name,last,role,mode,external,display,online)
    local u=object(user)
    u.world,u.username,u.lastConnection,u.role=world,name,last,role
    u.authType=mode and auth.values()[mode]
    u.steamid,u.displayName,u.online=external,display,online==true
    u.inWhitelist,u.connectionType=false,transport.Disconnected
    u.warningPoints,u.suspicionPoints,u.kicks,u.ping=0,0,0,name and -1 or 0
    return u
end
function user:getSteamIdBanned() return self.steamIdBanned end
function user:getIpBanned() return self.ipBanned end
function user:getWorld() return self.world end
function user:getUsername() return self.username end
function user:getLastConnection() return self.lastConnection end
function user:getRole() return self.role end
function user:getAuthType() return self.authType end
function user:getAuthTypeName() return self.authType and self.authType:name() or '-' end
function user:getSteamid() return self.steamid end
function user:getDisplayName() return self.displayName end
function user:isOnline() return self.online end
function user:getConnectionType() return self.connectionType end
function user:setConnectionType(t) self.connectionType=t end
function user:isConnectedDirectly() return self.online and self.connectionType==transport.UDPRakNet end
function user:setWarningPoints(n) self.warningPoints=n end
function user:getWarningPoints() return self.warningPoints end
function user:setSuspicionPoints(n) self.suspicionPoints=n end
function user:getSuspicionPoints() return self.suspicionPoints end
function user:setKicks(n) self.kicks=n end
function user:getKicks() return self.kicks end
function user:setInWhitelist(v) self.inWhitelist=v end
function user:isInWhitelist() return self.inWhitelist end
function user:setPing(n) self.ping=n end
function user:getPing() return self.ping end
function user:send(b)
    b:putUTF(self.world) b:putUTF(self.username) b:putUTF(self.lastConnection) b:putUTF(self.role:getName())
    b:putEnum(self.authType) b:putUTF(self.steamid or '') b:putUTF(self.displayName or '') b:putBoolean(self.online)
    b:putEnum(self.connectionType or transport.Disconnected)
    b:putInt(self.warningPoints) b:putInt(self.suspicionPoints) b:putInt(self.kicks)
    b:putBoolean(self.inWhitelist) b:putUTF(self.ipBanned or '') b:putUTF(self.steamIdBanned or '') b:putShort(self.ping)
end
function user:parse(b,snapshot)
    local u=NetworkUser.new()
    u.world,u.username,u.lastConnection=b:getUTF(),b:getUTF(),b:getUTF()
    local name=b:getUTF()
    if snapshot then u.role=assert(snapshot:getRole(name),'invalid user role') else u.role=Roles.getRole(name) end
    u.authType,u.steamid,u.displayName,u.online=b:getEnum(auth),b:getUTF(),b:getUTF(),b:getBoolean()
    u.connectionType=b:getEnum(transport)
    u.warningPoints,u.suspicionPoints,u.kicks=b:getInt(),b:getInt(),b:getInt()
    u.inWhitelist,u.ipBanned,u.steamIdBanned,u.ping=b:getBoolean(),b:getUTF(),b:getUTF(),b:getShort()
    for k,v in pairs(u) do self[k]=v end
    self.role=u.role
end
local directory={}
NetworkUsers={}
function NetworkUsers.new()
    local list=object(directory)
    list.users=ArrayList.new()
    return list
end
NetworkUsers.instance=NetworkUsers.new()
function directory:getUsers() return self.users end
function directory:getUser(name)
    for u in values(self.users) do if u.username==name then return u end end
end
function NetworkUsers.send(b,list)
    b:putInt(list:size())
    for u in values(list) do u:send(b) end
end
function directory:parse(b,snapshot)
    local users=ArrayList.new()
    for i=1,count(b,8192) do
        local u=NetworkUser.new()
        u:parse(b,snapshot)
        users:add(u)
    end
    self.users=users
end

-- Only explicit private directory rows represent whitelisted accounts.
-- Merely joining a scratch cell does not enroll a user.
function ServerWorldDatabase.setDirectoryUser(u)
    local name=u:getUsername()
    local r=u:getRole()
    if not clean(name,256) or not r or Roles.getRole(r:getName())~=r then return false end
    if not u:isInWhitelist() then
        if roster[name] then roster[name],rosterCount=nil,rosterCount-1 end
        return true
    end
    if not roster[name] and rosterCount>=1024 then return false end
    local display=u:getDisplayName() or ''
    local last=u:getLastConnection() or ''
    local mode=u:getAuthType()
    if type(display)~='string' or #display>256 or type(last)~='string' or #last>64
        or not mode or auth[mode:name()]~=mode then return false end
    if not roster[name] then rosterCount=rosterCount+1 end
    roster[name]={display=display,last=last,role=r:getId(),mode=mode:ordinal()+1}
    return true
end
function db:getWhitelistUsers(users,cell)
    for name,row in pairs(roster) do
        local view,p=api.chatEndpoint(name,true)
        local online=view~=nil and api.privateRoleConnection(view) and (not cell or p:getCell()==cell)
        local u=NetworkUser.new(GameServer.serverName,name,row.last,Roles.getRoleById(row.role) or Roles.getDefaultForUser(),
            row.mode,'',row.display,online)
        u:setInWhitelist(true)
        store(users,name,u)
    end
end
function db:getUserlogUsers(users)
    for name in pairs(rows) do
        if not lookup(users,name) then
            store(users,name,NetworkUser.new(GameServer.serverName,name,'',Roles.getDefaultForUser(),1,'','',false))
        end
    end
end
local function collect(cell)
    local users,names=CoreHashMap.new(),{}
    db:getWhitelistUsers(users,cell)
    db:getUserlogUsers(users)
    api.eachInventoryConnection(cell,function(view,actor)
        local name=actor:getUsername()
        local u=users:get(name)
        if not u then
            local role=actor.getRole and actor:getRole() or view:getRole() or Roles.getDefaultForUser()
            local display=actor.getDisplayName and actor:getDisplayName() or name
            u=NetworkUser.new(GameServer.serverName,name,'',role,1,'',display,true)
            users:put(name,u)
        end
        u.online=true
        u:setConnectionType(view:getConnectionType())
        u:setPing(view:getLastPing())
    end)
    local rows=users:iterator()
    while rows:advance() do names[#names+1]=rows:getKey() end
    table.sort(names)
    local result=ArrayList.new()
    for _,name in ipairs(names) do result:add(users:get(name)) end
    db:updateUserCounters(result)
    return result
end
local issued=setmetatable({},{__mode='k'})
local function bind(p,view)
    issued[p]=api.privateIdentity(view)
    return issued[p]~=nil
end
local function consume(p,view,permission)
    local s=issued[p]
    issued[p]=nil
    if s and api.currentIdentity(s,view) and s.role and s.role:hasCapability(permission) then
        return s.cell,s.username
    end
end
local listPacket,requestList={},{}
NetworkUsersPacket,RequestNetworkUsersPacket=listPacket,requestList
function listPacket.new(cell)
    local p=object(listPacket)
    p.catalog,p.directory,p.cell=RolesPacket.new(),NetworkUsers.new(),cell
    return p
end
function listPacket:setData()
    self.catalog:setData()
    self.directory.users=collect(self.cell)
end
function listPacket:write(b)
    self.catalog:write(b)
    NetworkUsers.send(b,self.directory:getUsers())
end
function listPacket:parse(input,view)
    issued[self]=nil
    local b=api.bufferCursor(input)
    local snapshot,list=RolesPacket.new(),NetworkUsers.new()
    snapshot:parse(b,view)
    list:parse(b,snapshot)
    assert(b:remaining()==0,'trailing directory data')
    input:position(b:position())
    self.catalog,self.directory=snapshot,list
    return bind(self,view)
end
function listPacket:processClient(view)
    if not consume(self,view,cap.SeeNetworkUsers) then return false end
    view.receivedRoles,view.receivedRoleDefaults=self.catalog.roles,self.catalog.defaults
    view.receivedUsers=self.directory
    NetworkUsers.instance=self.directory
    api.fire('OnNetworkUsersReceived')
    return true
end
function GameServer.canModifyPlayerStats(view,actor)
    local s=api.privateIdentity(view)
    if not s or not api.isPreviewPlayer(actor) or actor:getCell()~=s.cell then return false end
    return view:hasPlayer(actor) or s.role~=nil and s.role:hasCapability(cap.CanModifyPlayerStatsInThePlayerStatsUI)
end
local peace={}
SyncNonPvpZonePacket=peace
function peace.new() return object(peace) end
function peace:set(zone,remove)
    assert(zone and zone.getTitle and type(remove)=='boolean','invalid non-PvP record')
    self.zone,self.doRemove=zone,remove
end
function peace:setData(zone,remove) self:set(zone,remove) end
function peace:isConsistent()
    return self.zone~=nil and self.zone:getTitle()~=nil and self.zone:getTitle()~=''
end
function peace:getDescription()
    local z=self.zone
    return string.format('"%s" remove=%s size=%d (%d;%d) (%d;%d)',z:getTitle(),tostring(self.doRemove),
        z:getSize(),z:getX(),z:getY(),z:getX2(),z:getY2())
end
function peace:parse(input,view)
    issued[self]=nil
    local z,b=NonPvpZone.new(),api.bufferCursor(input)
    z:load(b,251)
    local remove=b:get()
    if remove~=0 and remove~=1 or b:remaining()~=0 then return false end
    self:set(z,remove==1)
    if not self:isConsistent() then return false end
    input:position(b:position())
    return bind(self,view)
end
function peace:write(out)
    self.zone:save(out.bb or out)
    out:putBoolean(self.doRemove)
end
local function sameTitle(row,z) return row:getTitle()==z:getTitle() end
function peace:process()
    local list,z=NonPvpZone.getAllZones(),self.zone
    if self.doRemove then
        for i=list:size()-1,0,-1 do
            if sameTitle(list:get(i),z) then list:remove(i) end
        end
    elseif not NonPvpZone.getZoneByTitle(z:getTitle()) then
        if list:size()>=4096 then return false end
        list:add(z)
    end
    return true
end
function peace:processServer(kind,view)
    if not consume(self,view,cap.CanSetupNonPVPZone) or not self:isConsistent() then return false end
    if not self:process() then return false end
    INetworkPacket.sendToAll(packet.SyncNonPvpZone,view,self.zone,self.doRemove)
    return true
end
function peace:processClient(view)
    if not consume(self,view,cap.LoginOnServer) or not self:isConsistent() then return false end
    return self:process()
end
function requestList.new() return object(requestList) end
function requestList:write(b) end
function requestList:parse(input,view)
    issued[self]=nil
    return input:remaining()==0 and bind(self,view)
end
function requestList:processServer(kind,view)
    if not consume(self,view,cap.SeeNetworkUsers) then return false end
    return INetworkPacket.send(view,packet.NetworkUsers)
end

local add,remove,warning,request,world={},{},{},{},{}
AddUserlogPacket,RemoveUserlogPacket,AddWarningPointPacket,RequestUserLogPacket,WorldMessagePacket=add,remove,warning,request,world
local function fields(p,name,code,text)
    assert(clean(name,256) and clean(text,2048),'invalid log entry')
    kinds.FromString(code)
    p.username,p.type,p.text=name,code,text
end
local function writeFields(p,b) b:putUTF(p.username) b:putUTF(p.type) b:putUTF(p.text) end
local function parseFields(p,b,view)
    issued[p]=nil
    fields(p,b:getUTF(),b:getUTF(),b:getUTF())
    return b:remaining()==0 and bind(p,view)
end
function add.new() return object(add) end
function add:setData(name,code,text) fields(self,name,code,text) end
function add:parse(b,view) return parseFields(self,b,view) end
function add:write(b) writeFields(self,b) end
function add:processServer(kind,view)
    local cell,issuer=consume(self,view,cap.AddUserlog)
    if not cell then return false end
    return db:addUserlog(self.username,kinds.FromString(self.type),self.text,issuer,1)
end
function remove.new() return object(remove) end
function remove:setData(name,code,text) fields(self,name,code,text) end
function remove:parse(b,view) return parseFields(self,b,view) end
function remove:write(b) writeFields(self,b) end
function remove:processServer(kind,view)
    if not consume(self,view,cap.WorkWithUserlog) or not self.type then return false end
    db:removeUserLog(self.username,self.type,self.text)
    return true
end
function warning.new() return object(warning) end
function warning:setData(name,reason,n)
    assert(clean(name,256) and clean(reason,2048) and positive(n),'invalid warning')
    self.username,self.reason,self.amount=name,reason,n
end
function warning:write(b) b:putUTF(self.username) b:putUTF(self.reason) b:putInt(self.amount) end
function warning:parse(b,view)
    issued[self]=nil
    self:setData(b:getUTF(),b:getUTF(),b:getInt())
    return b:remaining()==0 and bind(self,view)
end
function warning:processServer(kind,view)
    local cell,issuer=consume(self,view,cap.AddUserlog)
    if not cell then return false end
    local _,ok=db:addWarningPoint(self.username,self.reason,self.amount,issuer)
    if not ok then return false end
    local target,p=api.chatEndpoint(self.username,true)
    if target and p:getCell()==cell and p:getUsername()==self.username then
        INetworkPacket.send(target,packet.WorldMessage,issuer,' gave you '..self.amount..' warning point(s), reason: '..self.reason..' ')
    end
    return true
end
function world.new() return object(world) end
function world:setData(name,text)
    assert(clean(name,256) and type(text)=='string' and #text<=32767,'invalid message')
    self.username,self.message=name,text
end
function world:write(b) b:putUTF(self.username) b:putUTF(self.message) end
function world:parse(b,view)
    issued[self]=nil
    self:setData(b:getUTF(),b:getUTF())
    return b:remaining()==0 and bind(self,view)
end
function world:processServer(kind,view)
    local cell,name=consume(self,view,cap.WorkWithUserlog)
    if not cell or view:isAllChatMuted() or self.username~=name then return false end
    self.message=clip(self.message)
    local sent={}
    api.eachInventoryConnection(cell,function(target)
        if not sent[target] then
            sent[target]=true
            INetworkPacket.sendToClient(self,packet.WorldMessage,target)
        end
    end)
    return true
end
function world:processClient(view)
    if not consume(self,view,cap.LoginOnServer) then return false end
    local line=self.message:gsub('<','&lt;'):gsub('>','&gt;')
    ChatManager.getInstance():addMessage(self.username,line)
    return true
end
function request.new()
    local p=object(request)
    p.userLog,p.suspiciousActivity=ArrayList.new(),{}
    return p
end
function request:setData(name,validator)
    assert(clean(name,256),'invalid username')
    self.username,self.userLog,self.suspiciousActivity=name,db:getUserlog(name),{}
    if validator then
        local counters=validator:getCounters()
        for key in values(counters:keySet()) do self.suspiciousActivity[key:name()]=counters:get(key) end
    end
end
function request:write(b)
    b:putUTF(self.username)
    b:putInt(self.userLog:size())
    for r in values(self.userLog) do r:write(b) end
    local keys={}
    for k in pairs(self.suspiciousActivity) do keys[#keys+1]=k end
    table.sort(keys)
    b:putInt(#keys)
    for _,k in ipairs(keys) do b:putUTF(k) b:putInt(self.suspiciousActivity[k]) end
end
function request:parse(b,view)
    issued[self]=nil
    self.username=b:getUTF()
    return clean(self.username,256) and b:remaining()==0 and bind(self,view)
end
function request:parseClient(input,view)
    issued[self]=nil
    local b=api.bufferCursor(input)
    local name,list,counters=b:getUTF(),ArrayList.new(),{}
    assert(clean(name,256),'invalid username')
    for i=1,count(b,4096) do
        local r=Userlog.new(b)
        assert(r:getUsername()==name,'mismatched user log')
        list:add(r)
    end
    for i=1,count(b,256) do
        local key=b:getUTF()
        assert(clean(key,128) and not counters[key],'invalid user counter')
        counters[key]=b:getInt()
    end
    assert(b:remaining()==0,'trailing log bytes')
    input:position(b:position())
    self.username,self.userLog,self.suspiciousActivity=name,list,counters
    return bind(self,view)
end
function request:processServer(kind,view)
    if not consume(self,view,cap.ReadUserLog) then return false end
    -- No host validator or live network counters are exposed to Lua.
    return INetworkPacket.send(view,packet.RequestUserLog,self.username,nil)
end
function request:processClient(view)
    if not consume(self,view,cap.ReadUserLog) then return false end
    local t
    for key,value in pairs(self.suspiciousActivity) do t=t or {} t[key]=tostring(value) end
    api.fire('OnReceiveUserlog',self.username,self.userLog,t)
    return true
end
"#;
