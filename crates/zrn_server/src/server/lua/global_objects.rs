use super::{Lua,Table,ChunkMode,codec,bad,stock};
use mlua::{Function,Value};

// Previously impossible as a ModData tag (control characters are forbidden).
// Only the checkpoint copy holds this private entry, never the script database.
const STORAGE:&str="\u{1}GOS1";

// Preserve the order and bytes of prepared systems. Replace only named
// empty object lists. Unknown, malformed or populated input stays intact.
pub(super) fn initial(lua:&Lua, api:&Table, prepared:&[u8]) -> mlua::Result<Option<Vec<u8>>> {
    let rows = api.raw_get::<Function>("initialObjects")?.call::<Table>(())?;
    if rows.is_empty() { return Ok(None) }
    let mut updates = std::collections::BTreeMap::new();
    let mut total=0;
    for pair in rows.pairs::<String,Table>() {
        let (name,fields)=pair?;
        let bytes=codec::encode(&fields)?;
        total+=bytes.len()+name.len()+3;
        if total>60_000 {return Err(bad())}
        updates.insert(name,bytes);
    }
    let Some((&count,mut rest))=prepared.split_first() else {return Ok(None)};
    let mut out=vec![count];
    let mut seen=std::collections::HashSet::new();
    for _ in 0..count {
        let start=rest;
        let Some(name)=stock::text(&mut rest,256).and_then(|s|std::str::from_utf8(s).ok()) else {return Ok(None)};
        if !seen.insert(name) {return Ok(None)}
        let Some((&present,body))=rest.split_first() else {return Ok(None)};
        rest=body;
        let empty=match present {
            0=>true,
            1=>{
                let Ok((old,n))=codec::decode_prefix(lua,rest) else {return Ok(None)};
                rest=&rest[n..];
                old.raw_get::<Table>("_objects").is_ok_and(|v|v.is_empty())
                    && old.clone().pairs::<Value,Value>().all(|p|matches!(p,
                        Ok((Value::String(k),_)) if k.as_bytes().as_ref()==b"_objects"
                            || (name=="farming" && k.as_bytes().as_ref()==b"hoursElapsed"
                                && old.raw_get::<f64>("hoursElapsed").ok()==Some(0.0))))
            }
            _=>return Ok(None),
        };
        if let Some(payload)=updates.remove(name).filter(|_|empty) {
            stock::utf(&mut out,name.as_bytes());
            out.push(1);
            out.extend(payload);
        } else {
            out.extend_from_slice(&start[..start.len()-rest.len()]);
        }
    }
    if !rest.is_empty() || count as usize+updates.len()>127 {return Ok(None)}
    out[0]+=updates.len() as u8;
    for (name,payload) in updates {
        stock::utf(&mut out,name.as_bytes());
        out.push(1);
        out.extend(payload);
    }
    Ok(Some(out))
}


pub(super) fn install(lua:&Lua,api:&Table) -> mlua::Result<()> {
    let db = api.raw_get::<Table>("db")?;
    let archive = db.raw_get::<Option<Table>>(STORAGE)?;
    db.raw_set(STORAGE,Value::Nil)?;
    let capture = lua.create_function(|lua, row:Table| {
        let mut out = crate::server::network_frame::PacketKind::GlobalObjects.start_packet();
        let action = row.raw_get::<u8>("action")?;
        out.push(action);
        let name = row.raw_get::<String>("system")?;
        if !(1..=256).contains(&name.len()) || name.chars().any(char::is_control) {return Err(bad())}
        stock::utf(&mut out,name.as_bytes());
        match action {
            1 => {
                let method=row.raw_get::<String>("method")?;
                if !(1..=48).contains(&method.len()) || method.chars().any(char::is_control) {return Err(bad())}
                stock::utf(&mut out,method.as_bytes());
                match row.raw_get::<Option<Table>>("data")?.filter(|t|!t.is_empty()) {
                    Some(args)=>{ out.push(1); out.extend(codec::encode(&args)?); }
                    None=>out.push(0),
                }
            }
            3..=5 => {
                out.extend(row.raw_get::<i32>("x")?.to_be_bytes());
                out.extend(row.raw_get::<i32>("y")?.to_be_bytes());
                out.push(row.raw_get::<i8>("z")? as u8);
                if action!=4 {out.extend(codec::encode(&row.raw_get::<Table>("data")?)?);}
            }
            _=>return Err(bad()),
        }
        lua.create_string(&out)
    })?;
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>((api.clone(),archive,capture))
}

pub(super) fn image(lua:&Lua,api:&Table,db:&Table) -> mlua::Result<Vec<u8>> {
    let archive = api.raw_get::<Function>("globalObjectImage")?.call::<Table>(())?;
    if archive.is_empty() {return codec::encode(db)}
    if db.metatable().is_some() {return Err(bad())}
    let root = lua.create_table()?;
    for pair in db.clone().pairs::<Value,Value>() {
        let (key,value)=pair?;
        root.raw_set(key,value)?;
    }
    root.raw_set(STORAGE,archive)?;
    codec::encode(&root)
}

const METHODS:&str=r#"
local api,saved,capture=...
saved=saved or {}
local systems,named,pool={},{},{}
-- Keep one sparse index for server systems. The retained script
-- grid can be a subset of the map, so it cannot bound saved data.
local function sharedIndex() return {cells={}} end
local serverIndex=sharedIndex()
local cells=serverIndex.cells
api.objectIndexChanged=false
local sys,obj={},{}
local states=setmetatable({},{__mode='k'})
local records=setmetatable({},{__mode='k'})
local gos={}
SGlobalObjects=gos
local function integer(v,min,max)
    assert(type(v)=='number' and v>=min and v<=max and v%1==0,'invalid global object coordinate')
    return v
end
local function keys(list)
    local result={}
    if list then
        for _,s in pairs(list) do assert(type(s)=='string','expected string key') result[s]=true end
    end
    return result
end
local function filtered(data,selection)
    local out={}
    for k in pairs(selection) do out[k]=rawget(data,k) end
    return out
end
local function clear(t) for k in pairs(t) do rawset(t,k,nil) end end
local function merge(t,values) for k,v in pairs(values) do rawset(t,k,v) end end
local floor=math.floor
local function cellAt(x,y,create)
    local cx,cy=floor(x/256),floor(y/256)
    local row=cells[cy]
    if not row and create then row={} cells[cy]=row end
    if not row then return end
    if not row[cx] and create then row[cx]={cx=cx,cy=cy,chunks={}} end
    return row[cx]
end
local function lookupChunk(cell,x,y,create)
    if not cell then return end
    local slot=floor((x-cell.cx*256)/8)+32*floor((y-cell.cy*256)/8)
    if not cell.chunks[slot] and create then cell.chunks[slot]={} end
    return cell.chunks[slot],slot
end
local function chunkAt(x,y,create)
    return (lookupChunk(cellAt(x,y,create),x,y,create))
end
local function cellForObject(o,create)
    local r=records[o]
    return cellAt(r.x,r.y,create)
end
local function chunkForObject(cell,o,create)
    local r=records[o]
    return lookupChunk(cell,r.x,r.y,create)
end
local function resetCell(cell)
    for _,bucket in pairs(cell.chunks) do clear(bucket) end
    clear(cell.chunks)
end
local function resetIndex()
    for _,row in pairs(cells) do
        for _,cell in pairs(row) do resetCell(cell) end
    end
    clear(cells)
    api.objectIndexChanged=true
end
local function getChunk(wx,wy) return chunkAt(wx*8,wy*8,false) end
local function remove(list,value)
    for i,v in ipairs(list) do if rawequal(v,value) then table.remove(list,i) return true end end
    return false
end
local function fields(self) return assert(states[self],'invalid global object system') end
function sys:getName() return fields(self).name end
function sys:getModData() return fields(self).data end
function sys:setModDataKeys(list) fields(self).fields=keys(list) end
function sys:setObjectModDataKeys(list) fields(self).persist=keys(list) end
function sys:setObjectSyncKeys(list) fields(self).sync=keys(list) end
function sys:loadedWorldVersion() return fields(self).version end
function sys:getObjectCount() return #fields(self).objects end
function sys:getObjectByIndex(i) return fields(self).objects[i+1] end
function sys:allocList()
    return #pool>0 and table.remove(pool,1) or ArrayList.new()
end
function sys:finishedWithList(list)
    if not list then return end
    for _,old in ipairs(pool) do if rawequal(list,old) then return end end
    list:clear()
    pool[#pool+1]=list
end
function sys:getObjectAt(x,y,z)
    if y==nil then x,y,z=x:getX(),x:getY(),x:getZ() end
    for _,o in ipairs(chunkAt(x,y,false) or {}) do
        local r=records[o]
        if r.owner==self and r.x==x and r.y==y and r.z==z then return o end
    end
    return nil
end
function sys:hasObjectsInChunk(wx,wy)
    for _,o in ipairs(getChunk(wx,wy) or {}) do if records[o].owner==self then return true end end
    return false
end
function sys:getObjectsInChunk(wx,wy)
    local result=self:allocList()
    for _,o in ipairs(getChunk(wx,wy) or {}) do if records[o].owner==self then result:add(o) end end
    return result
end
function sys:getObjectsAdjacentTo(x,y,z)
    local result=self:allocList()
    for j=y-1,y+1 do for i=x-1,x+1 do
        local o=self:getObjectAt(i,j,z)
        if o then result:add(o) end
    end end
    return result
end
function obj:getSystem() return records[self].owner end
function obj:getX() return records[self].x end
function obj:getY() return records[self].y end
function obj:getZ() return records[self].z end
function obj:getModData() return records[self].data end
function obj:getSquare()
    local r=records[self]
    return getCell():getGridSquare(r.x,r.y,r.z)
end
function obj:isValidIsoObject(other)
    if not other or self:getSystem():getName()~='farming' then return false end
    local data=self:getModData()
    return rawget(data,'state')~=nil and rawget(data,'nbOfGrow')~=nil and rawget(data,'health')~=nil
end
function obj:getIsoObject()
    local square=self:getSquare()
    if square then
        local list=square:getObjects()
        for i=0,list:size()-1 do if self:isValidIsoObject(list:get(i)) then return list:get(i) end end
    end
    return nil
end
function obj:destroyThisObject()
    local name,fn=self:getSystem():getName()
    if name=='farming' then
        if rawget(self:getModData(),'state')=='destroyed' then return end
        playServerSound('RemovePlant',self:getSquare())
        fn=api.scriptFunction('SFarmingSystem.destroyPlant')
    elseif name=='campfire' then fn=api.scriptFunction('SCampfireSystem.putOut') end
    if fn then fn(self:getSquare()) end
end
local function coordinates(x,y,z)
    return integer(x,-2147483648,2147483647),integer(y,-2147483648,2147483647),integer(z,-128,127)
end
local function makeObject(owner,x,y,z)
    local o=setmetatable({},{__index=obj})
    records[o]={owner=owner,x=x,y=y,z=z,data={}}
    return o
end
function sys:newObject(x,y,z)
    coordinates(x,y,z)
    assert(not self:getObjectAt(x,y,z),'object already exists')
    api.objectIndexChanged=true
    local list=fields(self).objects
    local o=makeObject(self,x,y,z)
    list[#list+1]=o
    local bucket=chunkForObject(cellForObject(o,true),o,true)
    bucket[#bucket+1]=o
    return o
end
local function owned(self,o)
    local r=records[o]
    assert(r and r.owner==self,'object not in this system')
    return r
end
local function resetObject(o)
    local r=records[o]
    api.objectIndexChanged=true
    local cell=cellForObject(o,false)
    local bucket,slot=chunkForObject(cell,o,false)
    assert(bucket and remove(bucket,o),'global object missing from chunk')
    if #bucket==0 then
        cell.chunks[slot]=nil
        if not next(cell.chunks) then
            local row=cells[cell.cy]
            row[cell.cx]=nil
            if not next(row) then cells[cell.cy]=nil end
        end
    end
    r.owner=nil
    clear(r.data)
end
function sys:removeObject(o)
    owned(self,o)
    assert(remove(fields(self).objects,o))
    resetObject(o)
end
function sys:Reset()
    local s=fields(self)
    for _,o in ipairs(s.objects) do resetObject(o) end
    clear(s.data)
    s.objects,s.fields,s.persist,s.sync={},{},{},{}
end
local function readData(b)
    if b:getBoolean() then return api.loadModFields(b) end
    return {}
end
local function writeData(b,data)
    if b:putBoolean(next(data)~=nil) then api.saveModFields(b,data) end
end
function obj:load(input,version)
    integer(version,0,251)
    local b=api.bufferCursor(input)
    merge(self:getModData(),readData(b))
    input:position(b:position())
end
function obj:save(output)
    local r=records[self]
    local b=output.bb or output
    b:putInt(r.x) b:putInt(r.y) b:put(r.z)
    writeData(b,filtered(r.data,fields(r.owner).persist))
end
local function snapshot(s)
    local list={}
    for i,o in ipairs(s.objects) do
        local r=records[o]
        list[i]={r.x,r.y,r.z,filtered(r.data,s.persist)}
    end
    return {version=251,objects=list,data=filtered(s.data,s.fields)}
end
local function restore(self,image)
    local s=fields(self)
    local version=integer(image.version,0,251)
    assert(type(image.data)=='table' and type(image.objects)=='table','invalid global system')
    local seen={}
    for i,row in pairs(image.objects) do
        integer(i,1,#image.objects)
        local x,y,z=coordinates(row[1],row[2],row[3])
        local key=string.format('%d,%d,%d',x,y,z)
        assert(type(row[4])=='table' and not seen[key] and not self:getObjectAt(x,y,z),'invalid global object')
        seen[key]=true
    end
    merge(s.data,image.data)
    for _,row in ipairs(image.objects) do merge(self:newObject(row[1],row[2],row[3]):getModData(),row[4]) end
    s.version=version
end
function sys:load(input,version)
    local s=fields(self)
    if input==nil then
        if saved[s.name] then restore(self,saved[s.name]) end
        return
    end
    local b=api.bufferCursor(input)
    local image={version=version,data=readData(b),objects={}}
    local count=integer(b:getInt(),0,floor(b:remaining()/10))
    for i=1,count do
        local x,y,z=b:getInt(),b:getInt(),b:get()
        image.objects[i]={x,y,z,readData(b)}
    end
    restore(self,image)
    input:position(b:position())
end
function sys:save(output)
    local s=fields(self)
    if not output then saved[s.name]=snapshot(s) return end
    local b=output.bb or output
    writeData(b,filtered(s.data,s.fields))
    b:putInt(#s.objects)
    for _,o in ipairs(s.objects) do o:save(b) end
end
local function invoke(self,key,...)
    local data=fields(self).data
    local fn=rawget(data,key)
    assert(type(fn)=='function',key..' undefined for global object system '..self:getName())
    return fn(data,...)
end
function sys:chunkLoaded(wx,wy)
    if self:hasObjectsInChunk(wx,wy) then invoke(self,'OnChunkLoaded',wx,wy) end
end
function sys:receiveClientCommand(cmd,player,args) invoke(self,'OnClientCommand',cmd,player,args) end
function sys:getInitialStateForClient()
    local t=invoke(self,'getInitialStateForClient')
    if type(t)=='table' then return t end
end
function sys:sendCommand(cmd,args)
    api.emitGlobalObject(capture({action=1,system=self:getName(),method=cmd,data=args}))
end
local function method(key,action)
    sys[key]=function(self,o)
        local r=owned(self,o)
        local s=fields(self)
        api.emitGlobalObject(capture({action=action,system=s.name,x=r.x,y=r.y,z=r.z,
            data=action~=4 and api.selectNetworkFields(r.data,s.sync) or nil}))
    end
end
method('addGlobalObjectOnClient',3)
method('removeGlobalObjectOnClient',4)
method('updateGlobalObjectOnClient',5)
local function callback(key)
    sys[key]=function(self,o)
        local square=o and o:getSquare()
        if square and self:getObjectAt(square) then invoke(self,key,o) end
    end
    gos[key]=function(name,o)
        local s=named[name]
        if s then s[key](s,o) end
    end
end
callback('OnIsoObjectChangedItself')
callback('OnModDataChangeItself')
function gos.newSystem(name)
    assert(type(name)=='string' and #name>0 and #name<=256 and not name:find('..',1,true)
        and not name:find('%c'),'invalid global object system name')
    assert(not named[name] and #systems<127,'duplicate or excessive global object systems')
    local h=setmetatable({},{__index=sys})
    states[h]={name=name,objects={},data={},version=-1,fields={},persist={},sync={}}
    named[name],systems[#systems+1]=h,h
    return h
end
function gos.registerSystem(name)
    if named[name] then return named[name] end
    local h=gos.newSystem(name)
    h:load()
    return h
end
function gos.getSystemCount() return #systems end
function gos.getSystemByIndex(i) return systems[i+1] end
function gos.getSystemByName(name) return named[name] end
function gos.chunkLoaded(wx,wy)
    for i=1,#systems do systems[i]:chunkLoaded(wx,wy) end
end
api.dispatchObjectChunk=gos.chunkLoaded
function api.objectChunks()
    local result={}
    for cy,row in pairs(cells) do
        for cx,cell in pairs(row) do
            for slot,bucket in pairs(cell.chunks) do
                if #bucket~=0 then
                    result[#result+1]={cx*32+slot%32,cy*32+floor(slot/32)}
                end
            end
        end
    end
    return result
end
function gos.receiveClientCommand(name,cmd,player,args)
    local h=assert(named[name],'missing global object system')
    h:receiveClientCommand(cmd,player,args)
    return true
end
function gos.initSystems() api.fire('OnSGlobalObjectSystemInit') end
local function clientState(h)
    local s=fields(h)
    local data=h:getInitialStateForClient() or {}
    local list={}
    rawset(data,'_objects',list)
    for i,o in ipairs(s.objects) do
        local r=records[o]
        local row={x=r.x,y=r.y,z=r.z}
        for k in pairs(s.sync) do row[k]=rawget(r.data,k) end
        list[i]=row
    end
    return data
end
function gos.saveInitialStateForClient(output)
    local b=output.bb or output
    b:put(#systems)
    for _,h in ipairs(systems) do
        b:putUTF(h:getName())
        local data=clientState(h)
        if b:putBoolean(next(data)~=nil) then api.writeNetworkTable(data,b) end
    end
end
function api.initialObjects()
    local rows={}
    for _,h in ipairs(systems) do
        if type(rawget(h:getModData(),'getInitialStateForClient'))=='function' then
            rows[h:getName()]=clientState(h)
        end
    end
    return rows
end
function gos.save()
    for _,h in ipairs(systems) do h:save() end
end
function gos.Reset()
    for _,h in ipairs(systems) do h:Reset() end
    clear(named) clear(systems) resetIndex() clear(pool)
end
function api.globalObjectImage()
    gos.save()
    return saved
end
function api.globalObjectCommand(name,cmd,player,args)
    local h=named[name]
    if h and type(rawget(fields(h).data,'OnClientCommand'))=='function' then
        gos.receiveClientCommand(name,cmd,player,args)
    end
end
api.initGlobalObjects=gos.initSystems
"#;
// Track only occupied 8x8 chunks. One coordinate can belong to several
// systems. Each load invokes the shared dispatcher exactly once for it.
#[derive(Default)]
pub(super) struct Interest {
    watched: std::collections::BTreeMap<(i32,i32),Option<u64>>,
    seen: Option<u64>,
}
impl Interest {
    pub(super) fn refresh(&mut self,api:&Table,world:&super::WorldHost<'_>,boot:bool)->mlua::Result<()> {
        if !api.raw_get::<bool>("objectIndexChanged")? {return Ok(())}
        let coords=api.raw_get::<Function>("objectChunks")?.call::<Table>(())?;
        let mut next=std::collections::BTreeMap::new();
        for cell in coords.sequence_values::<Table>() {
            let cell=cell?;
            let xy=(cell.raw_get::<i32>(1)?,cell.raw_get::<i32>(2)?);
            // Newly created objects in an already loaded area are not a
            // new chunk load. Existing watches retain any pending callback.
            let last=self.watched.get(&xy).copied().unwrap_or_else(|| {
                if boot { None } else { world.map.script_residency(xy) }
            });
            next.insert(xy,last);
        }
        self.watched=next;
        api.raw_set("objectIndexChanged",false)
    }

    pub(super) fn arrivals(&mut self,world:&super::WorldHost<'_>)->Vec<(i32,i32)> {
        let revision=world.map.script_load_revision();
        if self.seen==Some(revision) {return Vec::new()}
        self.seen=Some(revision);
        let mut loaded=Vec::new();
        for (&xy,previous) in &mut self.watched {
            let active=world.map.script_residency(xy);
            if active.is_some() && active!=*previous {loaded.push(xy)}
            *previous=active;
        }
        loaded
    }
}
