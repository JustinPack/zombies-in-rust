use super::{Lua,Table,ChunkMode};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let pack=lua.create_function(|lua,(data,len):(Table,usize)| {
        if len>1_048_576 {return Err(mlua::Error::runtime("file exceeds VM limit"))}
        let mut out=Vec::with_capacity(len);
        for i in 1..=len {
            let b=data.raw_get::<i32>(i)?;
            if !(-128..=255).contains(&b) {return Err(mlua::Error::runtime("invalid byte"))}
            out.push(b as u8);
        }
        lua.create_string(out)
    })?;
    let unpack=lua.create_function(|_,(target,body,start,len):(Table,mlua::String,usize,usize)|{
        let data=body.as_bytes();
        let src=data.get(start..).and_then(|s|s.get(..len))
            .filter(|s|s.len()<=1_048_576).ok_or_else(||mlua::Error::runtime("invalid file range"))?;
        for (i,b) in src.iter().enumerate() {target.raw_set(i+1,*b as i8)?;}
        Ok(())
    })?;
    lua.load(DEVICES).set_mode(ChunkMode::Text).call::<()>((api.clone(),pack,unpack))
}

const DEVICES:&str=r#"
local api,pack,copy=...
local function object(proto,data)
    return setmetatable(data or {},{__index=proto,__metatable=false})
end
local function has(n,bit) return math.floor(n/bit)%2==1 end
local function valid(n)
    return type(n)=='number' and n%1==0 and n>=0 and n<=1048576
end
FileOpenMode={NONE=0,READ=1,WRITE=2,OPEN=4,CREATE=8,STREAM=16,CREATE_AND_WRITE=10,OPEN_AND_READ=5}
function FileOpenMode.toStringMode(n) return (has(n,1) and 'r' or '')..(has(n,2) and 'w' or '') end
local function destination(mode,n,position,size)
    if type(mode)=='table' then mode=mode:name() end
    if mode=='BEGIN' then return n end
    if mode=='CURRENT' then return position+n end
    if mode=='END' then return size-n end
end
local devices,mem,disk,stream={},{},{},{}
local states=setmetatable({},{__mode='k'})
local fileMethods={}
IFile=fileMethods
for key in ('open close read write getBuffer size seek pos getInputStream getDevice release'):gmatch('%S+') do
    fileMethods[key]=function(file,...)
        local state=assert(states[file],'invalid file receiver')
        return state.driver[key](file,...)
    end
end
local function create(proto,device,child)
    local f=object(fileMethods)
    states[f]={driver=proto,device=device,child=child,position=0}
    return f
end
local function input(bytes) return object(stream,{body=bytes,at=0}) end
function stream:available() return #self.body-self.at end
function stream:close() self.body=nil end
function stream:read(dst,off,n)
    if not dst then
        if self:available()==0 then return -1 end
        self.at=self.at+1
        return self.body:byte(self.at)
    end
    off,n=off or 0,n or #dst
    assert(valid(off) and valid(n) and valid(off+n),'invalid byte range')
    if n==0 then return 0 end
    n=math.min(n,self:available())
    if n==0 then return -1 end
    local dest=off==0 and dst or {}
    copy(dest,self.body,self.at,n)
    if off>0 then for i=1,n do dst[off+i]=dest[i] end end
    self.at=self.at+n
    return n
end
function stream:skip(n)
    n=math.max(0,math.min(self:available(),math.floor(n)))
    self.at=self.at+n
    return n
end
MemoryFileDevice={new=function() return object(devices,{memory=true,label='memory'}) end}
DiskFileDevice={new=function(name) return object(devices,{label=name}) end}
function devices:name() return self.label end
function devices:createFile(child) return create(self.memory and mem or disk,self,child) end
function devices:createStream(path,child)
    if self.memory then return nil end
    local bytes=api.deviceImage(path)
    if bytes then return input(bytes) end
end
function disk:getDevice() return states[self].device end
function disk:open(path,mode)
    local s=states[self]
    assert(not s.open,'file already open')
    local read,write=has(mode,1),has(mode,2)
    local bytes,commit=api.deviceImage(path,write)
    if not bytes then
        if read and s.child then
            s.fallback=s.child:open(path,mode)
            s.open=s.fallback
            return s.open
        end
        return false
    end
    if #bytes>1048576 or write and not commit then return false end
    if has(mode,16) then
        if write then return false end
        s.stream=input(bytes)
    elseif not (read or write) then return false
    else s.body,s.commit=bytes,commit end
    s.open,s.position=true,0
    return true
end
function disk:close()
    local s=states[self]
    if s.fallback then s.child:close() end
    if s.stream then s.stream:close() end
    s.stream,s.body,s.commit,s.fallback,s.open=nil,nil,nil,nil,nil
end
function disk:release()
    if states[self].open then self:close() end
end
function disk:getInputStream() return states[self].stream end
function disk:getBuffer()
    local s=states[self]
    if s.fallback then return s.child:getBuffer() end
end
function disk:size()
    local s=states[self]
    if s.fallback then return s.child:size() end
    return s.body and #s.body or 0
end
function disk:pos()
    local s=states[self]
    if s.fallback then return s.child:pos() end
    return s.body and s.position or 0
end
function disk:seek(mode,n)
    local s=states[self]
    if s.fallback then return s.child:seek(mode,n) end
    local p=destination(mode,n,self:pos(),self:size())
    if not s.body or not valid(p) then return false end
    s.position=p
    return true
end
function disk:read(dst,n)
    local s=states[self]
    if s.fallback then return s.child:read(dst,n) end
    if not s.body or not valid(n) then return false end
    local count=math.min(n,math.max(0,#s.body-s.position))
    if count>0 then copy(dst,s.body,s.position,count) s.position=s.position+count end
    return count==n
end
function disk:write(src,n)
    local s=states[self]
    if s.fallback then return s.child:write(src,n) end
    if not s.commit or not valid(n) or not valid(s.position+n) then return false end
    local bytes=pack(src,n)
    local p=s.position
    local body=s.body:sub(1,p)..string.rep('\0',math.max(0,p-#s.body))..bytes..s.body:sub(p+n+1)
    if not s.commit(body,s.body) then return false end
    s.body,s.position=body,p+n
    return true
end
mem.getDevice=disk.getDevice
function mem:open(path,mode)
    local s=states[self]
    assert(not s.open,'file already open')
    s.writable=has(mode,2)
    if s.child then
        if not s.child:open(path,mode) then return false end
    elseif not s.writable then return false end
    s.buffer,s.size,s.position,s.open={},0,0,true
    if s.child and has(mode,1) then
        s.size=s.child:size()
        if not valid(s.size) then s.child:close() s.open=false return false end
        s.child:read(s.buffer,s.size)
    end
    return true
end
function mem:close()
    local s=states[self]
    if s.open and s.child then
        local ok=true
        if s.writable then ok=s.child:seek('BEGIN',0) and s.child:write(s.buffer,s.size) end
        s.child:close()
        s.buffer,s.open=nil,false
        assert(ok,'file changed while open')
    else s.buffer,s.open=nil,false end
end
function mem:release() states[self].buffer=nil end
function mem:getInputStream()
    local child=states[self].child
    if child then return child:getInputStream() end
end
function mem:getBuffer() return states[self].buffer end
function mem:size() return states[self].size or 0 end
function mem:pos() return states[self].position end
function mem:read(dst,n)
    local s=states[self]
    if not s.buffer or not valid(n) then return false end
    local count=math.min(n,s.size-s.position)
    for i=1,count do dst[i]=s.buffer[s.position+i] end
    s.position=s.position+count
    -- The reference memory device reports false even after copying data.
    return false
end
function mem:write(src,n)
    local s=states[self]
    if not s.buffer or not valid(n) or not valid(s.position+n) then return false end
    local bytes=pack(src,n)
    for i=1,n do
        local b=bytes:byte(i)
        s.buffer[s.position+i]=b>=128 and b-256 or b
    end
    s.position=s.position+n
    s.size=math.max(s.size,s.position)
    return true
end
function mem:seek(mode,n)
    local s=states[self]
    local pos=destination(mode,n,s.position,s.size)
    if not valid(pos) then return false end
    s.position=math.min(pos,s.size)
    return pos<=s.size
end
DeviceList={new=function() return object(DeviceList,{items={}}) end}
function DeviceList:add(device) if #self.items<8 then self.items[#self.items+1]=device end end
function DeviceList:createFile()
    local child
    for _,device in ipairs(self.items) do child=device:createFile(child) end
    return child
end
function DeviceList:createStream(path)
    local child
    for _,device in ipairs(self.items) do child=device:createStream(path,child) end
    return child
end
local function notify(cb,...)
    if type(cb)=='function' then cb(...)
    elseif cb then cb:onFileTaskFinished(...) end
end
FileTask={}
function FileTask.new(fs,cb) return object(FileTask,{fileSystem=fs,cb=cb,priority=5}) end
function FileTask:setPriority(n) self.priority=math.modf(n) end
function FileTask:handleResult(result) notify(self.cb,result) end
local function ioTask(fs,file,path,mode,cb)
    local task=FileTask.new(fs,cb)
    task.file,task.path,task.mode=file,path,mode
    function task:call()
        if self.path then return self.file:open(self.path,self.mode) end
        self.fileSystem:close(self.file)
    end
    function task:handleResult(result) notify(self.cb,self.file,result) end
    function task:done()
        if self.mode and has(self.mode,1) and has(self.mode,4) then self.fileSystem:closeAsync(self.file) end
        self.file,self.path,self.cb=nil,nil,nil
    end
    return task
end
local engines=setmetatable({},{__mode='k'})
local fsAPI={INVALID_ASYNC=-1}
FileSystem=fsAPI
FileSystemImpl={}
local systemOperations='mount unMount open close openAsync closeAsync cancelAsync openStream closeStream runAsync updateAsyncTransactions hasWork getDefaultDevice'
for key in systemOperations:gmatch('%S+') do
    fsAPI[key]=function(fs,...)
        assert(engines[fs],'invalid filesystem receiver')
        return FileSystemImpl[key](fs,...)
    end
end
function FileSystemImpl.new()
    local fs=object(fsAPI)
    local list=DeviceList.new()
    list:add(DiskFileDevice.new('disk'))
    list:add(MemoryFileDevice.new())
    engines[fs]={device=list,devices={},last=0,added=CappedConcurrentQueue.new(1024),
        pending={},running={},ids={},size=0}
    return fs
end
function FileSystemImpl:getDefaultDevice() return engines[self].device end
function FileSystemImpl:mount(device)
    local devices=engines[self].devices
    if #devices>=32 then return false end
    devices[#devices+1]=device
    return true
end
function FileSystemImpl:unMount(device)
    local devices=engines[self].devices
    for i,d in ipairs(devices) do if d==device then table.remove(devices,i) return true end end
    return false
end
function FileSystemImpl:open(list,path,mode)
    local file=list:createFile()
    if file then
        if file:open(path,mode) then return file end
        file:release()
    end
end
function FileSystemImpl:close(file) file:close() file:release() end
function FileSystemImpl:openStream(list,path) return list:createStream(path) end
-- The caller retains ownership of the device's stream.
function FileSystemImpl:closeStream(stream) end
function FileSystemImpl:runAsync(task)
    local s=engines[self]
    if s.size>=1024 then return -1 end
    local id=s.last
    while s.ids[id] do id=(id+1)%2147483648 end
    local entry={id=id,task=task}
    s.last=(id+1)%2147483648
    s.ids[id]=entry
    assert(s.added:add(entry),'file task queue is full')
    s.size=s.size+1
    return id
end
function FileSystemImpl:openAsync(list,path,mode,cb)
    local f=list:createFile()
    if not f then return -1 end
    return self:runAsync(ioTask(self,f,path,mode,cb))
end
function FileSystemImpl:closeAsync(file,cb)
    if self:runAsync(ioTask(self,file,nil,nil,cb))==-1 then
        self:close(file)
        notify(cb,file,nil)
    end
end
function FileSystemImpl:cancelAsync(id)
    local item=engines[self].ids[id]
    if item then item.cancelled=true end
end
function FileSystemImpl:hasWork() return engines[self].size>0 end
local function finish(s,entry)
    s.ids[entry.id]=nil
    s.size=s.size-1
    local task=entry.task
    if not entry.cancelled then task:handleResult(entry.result) end
    task:done()
end
function FileSystemImpl:updateAsyncTransactions()
    local s=engines[self]
    if s.updating then return end
    s.updating=true
    -- Complete the preceding turn before sorting new submissions. A callback
    -- can enqueue a close, cancel another operation or submit a higher priority.
    local completed=s.running
    s.running={}
    for _,entry in ipairs(completed) do finish(s,entry) end
    while not s.added:isEmpty() do
        local entry=s.added:poll()
        local index=#s.pending+1
        for i,other in ipairs(s.pending) do
            if entry.task.priority>other.task.priority then index=i break end
        end
        table.insert(s.pending,index,entry)
    end
    while #s.running<16 and #s.pending>0 do
        local entry=table.remove(s.pending,1)
        if entry.cancelled then finish(s,entry)
        else
            s.running[#s.running+1]=entry
            entry.result=entry.task:call()
        end
    end
    s.updating=false
end
local system=FileSystemImpl.new()
fsAPI.instance=system
api.registerAssetManagers(system)
api.deviceBytes=pack
api.unpackDevice=copy
function api.deviceBuffer(path)
    local file=system:open(system:getDefaultDevice(),path,FileOpenMode.OPEN_AND_READ)
    if not file then return end
    local buffer=api.itemBuffer()
    buffer:put(file:getBuffer(),0,file:size())
    system:close(file)
    return buffer:flip()
end
local previous=api.replaceTime
function api.replaceTime(values)
    previous(values)
    if system:hasWork() then system:updateAsyncTransactions() end
    AdvancedAnimator.checkModifiedFiles()
end
"#;
