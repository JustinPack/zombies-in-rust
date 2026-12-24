use super::{Function,Host,Table,bad,stock};
use crate::server::network_frame::ConnectionPlayer;
use crate::server::network_frame::PacketKind;

pub(super) fn install(lua:&super::Lua,api:&Table)->mlua::Result<()> {
    lua.load(PACKETS).set_mode(super::ChunkMode::Text).call::<()>(api)
}

// These packet objects resolve only players on private VM connections.
// The host request path below never accepts client-provided travel distance.
const PACKETS:&str=r#"
local api=...
local function private(actor)
    return api.isPreviewPlayer(actor) and api.scratchCell(actor:getCell())
end
local function token(value,empty)
    assert(type(value)=='string' and #value<=256 and (empty or #value>0)
        and not value:find('%c'),'invalid forage token')
    return value
end
local function endpoint(actor)
    if not private(actor) then return end
    local view,found,preview=api.chatEndpoint(actor,true)
    if not view or not preview or actor~=found or not api.soundConnectionIndex(view) or not view:isReady() then return end
    local slot=actor:getIndex()
    local role=view:getRole()
    if slot<0 or slot>=4 or view:getPlayerAt(slot)~=actor or not role
        or not role:hasCapability(api.enumClass('zombie.characters.Capability').LoginOnServer) then return end
    return view
end
local function distance(value)
    assert(type(value)=='number' and value>=0 and value<=3.4028234663852886e38,'invalid forage distance')
    return value
end
local function packet(event,pool,report)
    local class={}
    local records=setmetatable({},{__mode='k'})
    local mt={__index=class,__metatable=false}
    function class.new()
        local obj=setmetatable({},mt)
        records[obj]={player=ConnectionPlayer.new()}
        return obj
    end
    function class:setData(actor,key,value)
        if not private(actor) and type(actor)=='table' then actor,key,value=actor[1],actor[2],actor[3] end
        assert(records[self] and private(actor) and key~=nil,'private forager required')
        local player=ConnectionPlayer.new()
        player:set(actor)
        if not pool then player:setId(actor:getIndex()) end
        if pool then assert(type(value)=='table','invalid icon table')
        elseif report then value=distance(value) end
        records[self]={player=player,key=token(tostring(key),event=='OnForageRequestZone'),
value=value,cell=actor:getCell()}
    end
    function class:isConsistent(view)
        local row=records[self]
        if not row or not row.player:isConsistent(view) then return false end
        local actor=row.player:getPlayer()
        if not private(actor) or actor:getCell()~=row.cell then return false end
        if row.view and (row.view~=view or row.id~=actor:getOnlineID() or row.slot~=actor:getIndex()) then return false end
        return view==nil or endpoint(actor)==view
    end
    function class:write(out)
        local row=records[self]
        assert(self:isConsistent(row.view),'stale forage reference')
        local b=api.itemBuffer()
        row.player:write(b)
        b:putUTF(row.key)
        if report then b:putFloat(row.value) elseif pool then api.saveModFields(b,row.value) end
        assert(b:position()<=60000,'oversized forage packet')
        local dest=out.bb or out
        dest:put(b:flip())
    end
    function class:parse(input,view)
        assert(records[self] and api.soundConnectionIndex(view) and view:isReady(),'private connection required')
        records[self]={player=ConnectionPlayer.new()}
        local src=input.bb or input
        local b,player=api.bufferCursor(src),ConnectionPlayer.new()
        assert(b:remaining()<=60000,'oversized forage packet')
        if pool then
local id=b:getShort()
assert(id>=0,'invalid pool recipient')
player:setId(id)
for i=0,3 do
    local actor=view:getPlayerAt(i)
    if private(actor) and actor:getOnlineID()==id then
        assert(not player:getPlayer(),'ambiguous pool recipient')
        player:setPlayer(actor)
    end
end
        else player:parse(b,view) end
        local actor=player:getPlayer()
        if not player:isConsistent(view) or endpoint(actor)~=view then return false end
        local key=token(b:getUTF(),event=='OnForageRequestZone')
        local value
        if report then value=distance(b:getFloat()) elseif pool then value=api.loadModFields(b) end
        assert(b:remaining()==0,'trailing forage data')
        src:position(b:position())
        records[self]={player=player,key=key,value=value,cell=actor:getCell(),view=view,
id=actor:getOnlineID(),slot=actor:getIndex()}
        return true
    end
    local function process(self,view)
        local row=records[self]
        if not row or not view or row.view~=view or row.sent or not self:isConsistent(view) then return false end
        row.sent=true
        if pool or report then api.fire(event,row.player:getPlayer(),row.key,row.value)
        else api.fire(event,row.player:getPlayer(),row.key) end
        return true
    end
    if pool then function class:processClient(view) return process(self,view) end
    else function class:processServer(kind,view) return process(self,view) end end
    return class
end
ForageItemFoundPacket=packet('OnItemFound',false,true)
ForageRequestZonePacket=packet('OnForageRequestZone',false,false)
ForageSpotPacket=packet('OnForageSpot',false,false)
ForagePoolPacket=packet('OnForagePool',true,false)
local function request(class,actor,text)
    local view=endpoint(actor)
    if not view then return end
    local p,b=class.new(),api.itemBuffer()
    p:setData(actor,text)
    p:write(b)
    local incoming=class.new()
    if incoming:parse(b:flip(),view) then return incoming:processServer(nil,view) end
end
function sendIconFound(actor,item,travel)
    if private(actor) then api.fire('OnItemFound',actor,token(item,false),distance(travel)) end
end
function sendForageRequestZone(actor,focus) return request(ForageRequestZonePacket,actor,focus) end
function sendForageSpot(actor,id) return request(ForageSpotPacket,actor,id) end
local livePool=sendForagePool
function sendForagePool(actor,zone,icons)
    if not api.isPreviewPlayer(actor) then return livePool(actor,zone,icons) end
    local view=endpoint(actor)
    if not view then return end
    local p,b=ForagePoolPacket.new(),api.itemBuffer()
    p:setData(actor,zone,icons)
    p:write(b)
    api.deliverPreviewFrame(actor:getCell(),actor,actor:getX(),actor:getY(),'ForagePool',b:flip(),nil,view)
end
"#;
pub(super) fn request(host:&mut Host<'_>,i:usize,kind:u8,mut body:&[u8],ms:u64)->bool {
    let event=match kind {
        30=>"OnForageRequestZone",
        32=>"OnForageSpot",
        _=>return false,
    };
    let Some(actor)=ConnectionPlayer::parse(&host.live[i],&mut body) else {return false};
    let Some(value)=stock::text(&mut body,256).and_then(|s|std::str::from_utf8(s).ok()) else {return false};
    if !body.is_empty() || value.chars().any(char::is_control) || (kind==32 && value.is_empty()) {
        return false
    }
    let Some((id,position,_))=host.world.viewer(&host.live[i]) else {return false};
    if id!=actor.player() || !host.live[i].downloads.received_chunk(
        (i32::from(position.x).div_euclid(8),i32::from(position.y).div_euclid(8))
    ) {return false}
    let Some(e)=&host.scripts else {return true};
    if !e.api.raw_get::<Table>("events")
        .and_then(|events|events.raw_get::<Table>(event)).is_ok_and(|t|t.raw_len()>0) {
        return true
    }
    let deadline=&mut host.live[i].script_until;
    if *deadline>ms.saturating_add(1000) {return true}
    *deadline=(*deadline).max(ms).saturating_add(100);
    // A request supplies only the focus or icon token. No client position,
    // inventory, skill award, or distance travelled is accepted.
    host.script_event(|vm,fire:Function,_|fire.call((event,vm.player(id.online())?,value)));
    true
}

pub(super) fn pool(host:&Host<'_>,row:&Table,icons:mlua::String)->mlua::Result<Option<Vec<u8>>> {
    let Some(target)=host.packet_recipient(row.raw_get("recipient")?) else {return Ok(None)};
    let zone=row.raw_get::<String>("zoneId")?;
    if zone.is_empty() || zone.len()>256 || zone.chars().any(char::is_control) {return Err(bad())}
    let mut out=PacketKind::ForagePool.start_packet();
    ConnectionPlayer::write(target.actor,&mut out);
    stock::utf(&mut out,zone.as_bytes());
    out.extend_from_slice(&icons.as_bytes());
    if out.len()>60_000 {return Err(bad())}
    Ok(Some(out))
}
