use super::{Lua,Table,ChunkMode};
// Data streams count modified UTF-8 bytes. The game packet string
// codec uses a different encoding and must not share this length field.
fn stream_utf(lua:&Lua,(value,read,low):(mlua::String,bool,bool))->mlua::Result<mlua::String> {
    let invalid=|| mlua::Error::runtime("invalid modified UTF-8 stream");
    if !read {
        let text=value.to_str()?;
        if text.len()>196608 {return Err(invalid())}
        let mut result=Vec::with_capacity(text.len());
        for unit in text.encode_utf16() {
            let a=unit as u8;
            if low || (1..=127).contains(&unit) {result.push(a)}
            else if unit<2048 {
                result.extend([192|(unit>>6) as u8,128|(a&63)]);
            } else {
                result.extend([224|(unit>>12) as u8,128|((unit>>6) as u8&63),128|(a&63)]);
            }
            if !low && result.len()>65535 {return Err(invalid())}
        }
        return lua.create_string(result)
    }
    let data=value.as_bytes();
    if data.len()>65535 {return Err(invalid())}
    let mut units=Vec::with_capacity(data.len());
    let mut bytes=data.iter().copied();
    while let Some(first)=bytes.next() {
        let (mut unit,n)=match first {
            0..=127=>(u16::from(first),0),
            192..=223=>(u16::from(first&31),1),
            224..=239=>(u16::from(first&15),2),
            _=>return Err(invalid()),
        };
        for _ in 0..n {
            let b=bytes.next().filter(|b|(*b&192)==128).ok_or_else(invalid)?;
            unit=unit<<6 | u16::from(b&63);
        }
        units.push(unit);
    }
    lua.create_string(String::from_utf16_lossy(&units))
}
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    api.raw_set("streamUTF",lua.create_function(stream_utf)?)?;
    lua.load(PATHS).set_mode(ChunkMode::Text).call::<()>((api.clone(),lua.create_function(|_,v:String|{
        Ok(v.encode_utf16().map(|unit|match unit {
            45|46|48..=57|65..=90|95|97..=122=>unit as u8 as char,
            _=>'_'
        }).collect::<String>())
    })?))
}
// The namespace contains staged VM resources only. No File value is a
// host path, and nothing in this module opens or modifies the host.
const PATHS:&str=r#"
local api,sanitize=...
local files,dirs,mods,fold,cache={},{},{},{},'Zomboid'
local modified,serial={},0
local function touch(directory)
    serial=serial+1
    modified[directory:lower()]=serial
end
local fs={}
ZomboidFileSystem={instance=fs}
local Z=ZomboidFileSystem
local function path(v)
    if type(v)=='table' then return v:getPath() end
    assert(type(v)=='string' and not v:find('%z'),'invalid resource path')
    return v
end
local function forward(v) return (path(v):gsub('\\','/')) end
local function normal(v)
    local steps={}
    for piece in forward(v):gmatch('[^/]+') do
        if piece=='..' then
            assert(#steps>0,'resource outside logical root')
            steps[#steps]=nil
        elseif piece~='.' then steps[#steps+1]=piece end
    end
    return table.concat(steps,'/')
end
local function windows(v) return (v:gsub('/','\\')) end
local function join(a,...)
    local r=path(a)
    for i=1,select('#',...) do r=r..'/'..path(select(i,...)) end
    return windows(normal(r))
end
local function ensure(v)
    local d=''
    for part in normal(v):gmatch('[^/]+') do
        d=(d=='' and '' or d..'/')..part
        local key=d:lower()
        assert(not files[key],'directory conflicts with a staged file')
        if not dirs[key] then
            dirs[key]=d
            touch(key)
            touch(key:match('^(.*)/') or '')
        end
    end
    return windows(d)
end
local permitted={ini=true,cfg=true,txt=true,log=true,json=true}
function fs:getSaveDir() return ensure(self:getCacheDirSub('Saves')) end
function fs:getScreenshotDir() return ensure(self:getCacheDirSub('Screenshots')) end
function fs:getMessagingDir() return ensure(self:getCacheDirSub('messaging')) end
function fs:getSaveDirSub(sub) return join(self:getSaveDir(),sub) end
function fs:getScreenshotDirSub(sub) return join(self:getScreenshotDir(),sub) end
function fs:getCacheDirSub(sub) return join(self:getCacheDir(),sub) end
function fs:getMessagingDirSub(sub) return join(self:getMessagingDir(),sub) end
function fs:getLocalWorkDirSub(sub) return join(self:getLocalWorkDir(),sub) end
local workdir='media'
local anims='anims'
local animsX='anims_X'
local animSets='AnimSets'
local actiongroups='actiongroups'
function Z.processFilePath(s,sep)
    if type(sep)=='number' then sep=string.char(sep) end
    return (s:gsub('[/\\]',function() return sep end))
end
function Z.getFileName(s)
    if not s then return '' end
    return (forward(s):match('[^/]*$'):match('^%s*(.-)%s*$'))
end
function Z.getFileNameNoExtension(s)
    local name=Z.getFileName(s)
    return (name:match('^(.*)%.') or name):match('^%s*(.-)%s*$')
end
function Z.getFileExtension(s)
    local name=forward(s):gsub('/+$',''):match('[^/]*$')
    return name:match('%.([^%.]*)$') or ''
end
function Z.isValidFileNameCharacter(v)
    if type(v)=='number' then return v>=0 and v<=127 and Z.isValidFileNameCharacter(string.char(v)) end
    return v:match('^[A-Za-z0-9_.%-]$')~=nil
end
function Z.trimTrailingDots(s) return (s:gsub('%.+$','')) end
function Z.ensureOnlySingleDots(s)
    return (s:gsub('%.%.+',function(run) return '.'..string.rep('_',#run-1) end))
end
function Z.ensureMaxLength(s) return s:sub(1,255) end
Z.ensureOnlyValidCharacters=sanitize
function Z.processStringToValidFileName(s)
    if not s then return end
    s=Z.trimTrailingDots(s:match('^%s*(.-)%s*$'))
    if #s==0 then return end
    s=Z.trimTrailingDots(Z.ensureMaxLength(Z.ensureOnlySingleDots(sanitize(s))))
    if #s>0 then return s end
end
function fs:normalizeFolderPath(s)
    return ((forward(s):lower()..'/'):gsub('///','/'):gsub('//','/'))
end
local file={}
local function resource(v)
    local p=normal(v)
    return setmetatable({name=p},{__index=file,__tostring=function(f) return windows(f.name) end})
end
function file:getName() return Z.getFileName(self.name) end
function file:getPath() return windows(self.name) end
file.getAbsolutePath=file.getPath
function file:isDirectory() return dirs[self.name:lower()]~=nil end
function file:isFile() return files[self.name:lower()]~=nil end
function file:exists() return self:isDirectory() or self:isFile() end
function file:getParent() local d=self.name:match('^(.*)/') if d then return windows(d) end end
function file:getParentFile() local d=self:getParent() if d then return resource(d) end end
function file:length() local f=files[self.name:lower()] return f and #f.text or 0 end
function fs:getCanonicalFile(v,child)
    local p=child and normal(join(v,child)) or normal(v)
    local row=files[p:lower()]
    return resource(row and row.path or dirs[p:lower()] or p)
end
function fs:getCanonicalPath(v) return self:getCanonicalFile(v):getPath() end
function fs:getCanonicalURI(v) return normal(self:getCanonicalPath(v)) end
function fs:getRelativeFile(root,v)
    if not v then root,v='',root end
    local base=normal(root):lower()
    local s=normal(v):lower()
    if base~='' then
        if s==base then return '' end
        if s:sub(1,#base+1)~=base..'/' then return path(v) end
        s=s:sub(#base+2)
    end
    return s..(path(v):sub(-1)=='/' and '/' or '')
end
function fs:resolveRelativePath(src,rel)
    local dir=forward(src):match('^(.*)/') or ''
    return self:getRelativeFile(join(dir,rel))
end
function fs:getAnimName(root,v)
    local p=self:getRelativeFile(root,v):lower():gsub('%.[^%.]*$','')
    return (p:gsub('^anims/',''):gsub('^anims_x/',''))
end
function fs:getLocalWorkDir() return workdir end
fs.getAbsoluteWorkDir=fs.getLocalWorkDir
fs.getMediaRootPath=fs.getLocalWorkDir
function fs:getMediaRootFile() return resource(workdir) end
function fs:getMediaLowercaseURI() return workdir..'/' end
function fs:getMediaFile(v) return resource(join(workdir,v)) end
function fs:getMediaPath(v) return self:getMediaFile(v):getPath() end
function fs:getAnimsXFile() return self:getMediaFile(animsX) end
function fs:getAnimSetsPath() return self:getMediaPath(animSets) end
function fs:getActionGroupsPath() return self:getMediaPath(actiongroups) end
function fs:setCacheDir(d) cache=ensure(d) end
function fs:getCacheDir() return ensure(cache) end
function fs:getGameModeCacheDir() return join(self:getSaveDir(),tostring(getCore():getGameMode())) end
function fs:getCurrentSaveDir() return join(self:getGameModeCacheDir(),Core.gameSaveWorld) end
function fs:getFileNameInCurrentSave(...) return join(self:getCurrentSaveDir(),...) end
function fs:getFileInCurrentSave(...) return resource(self:getFileNameInCurrentSave(...)) end
function fs:getAbsolutePath(rel)
    local k=normal(rel):lower()
    local hit=fold[k]
    if hit then return windows(hit) end
end
function fs:getString(s) return self:getAbsolutePath(s) or s end
function fs:getDirectoryString(s)
    return self:getAbsolutePath(s) or self:getString(s:sub(-1)=='/' and s:sub(1,-2) or s..'/')
end
function fs:isKnownFile(v) return self:getAbsolutePath(v)~=nil end
function fs:getAllPathsContaining(a,b)
    local out={}
    for k,v in pairs(fold) do
        if k:find(a,1,true) and (not b or k:find(b,1,true)) then out[#out+1]=windows(v) end
    end
    table.sort(out)
    out.n=#out
    return out
end

FileGuidPair={new=function() return {} end}
local guids={}
FileGuidTable={new=function()
    return setmetatable({files=ArrayList.new(),forward={},reverse={}},{__index=guids})
end}
function guids:setModID(mod)
    for i=0,self.files:size()-1 do
        local entry=self.files:get(i)
        entry.guid=mod..'-'..entry.guid
    end
end
function guids:mergeFrom(t)
    for i=0,t.files:size()-1 do self.files:add(t.files:get(i)) end
end
function guids:loaded()
    for i=0,self.files:size()-1 do
        local p=self.files:get(i)
        self.forward[p.guid:lower()]=p.path
        self.reverse[p.path:lower()]=p.guid
    end
end
function guids:clear() self.files:clear() self.forward={} self.reverse={} end
function guids:getFilePathFromGuid(g) return self.forward[g:lower()] end
function guids:getGuidFromFilePath(p) return self.reverse[p:lower()] end
local ids
function fs:getFileGuidTable()
    if not ids then ids=FileGuidTable.new() end
    return ids
end
function fs:getFilePathFromGuid(g) return self:getFileGuidTable():getFilePathFromGuid(g) end
function fs:getGuidFromFilePath(p) return self:getFileGuidTable():getGuidFromFilePath(p) end
function fs:isValidFilePathGuid(g) return self:getFilePathFromGuid(g)~=nil end
function fs:resolveFileOrGUID(v) return self:getString(self:getFilePathFromGuid(v) or v) end
local mapWatch={}
local function mapKey(path)
    if type(path)~='string' or #path>32767 or path:find('%z') then return end
    local key=normal(path):lower()
    if key:match('%.xml$') or key:match('%.xml%.bin$') then return key end
end
function api.mapResource(path)
    local key=mapKey(path)
    local row=key and files[key]
    if row and not row.private then return row.text end
end
function api.stagedModelSource(path)
    if type(path)~='string' or #path>32767 or path:find('%z') then return end
    local key=normal(path):lower()
    local category=key:match('^media/([^/]+)/.+%.txt$')
    if category~='models' and category~='models_x' and category~='anims' and category~='anims_x' then return end
    local row=files[key]
    if row and not row.private and #row.text<=8388608 then return row.text end
end
function api.watchMapResource(path,fn,previous)
    local key=mapKey(path)
    if not key then return end
    if not previous or mapWatch[key]==previous then mapWatch[key]=fn end
end
function api.stageResource(rel,body,mod)
    rel=normal(rel)
    assert(rel~='' and type(body)=='string','invalid resource')
    local k=rel:lower()
    assert(not dirs[k],'file conflicts with a staged directory')
    ensure(rel:match('^(.*)/') or '')
    files[k]={text=body,path=rel,mod=mod}
    touch(k:match('^(.*)/') or '')
    fold[k]=rel
    if mod and mod~='' then mods[mod]=true end
    if mapWatch[k] then mapWatch[k]() end
    if api.animDocumentChanged then api.animDocumentChanged(k) end
end
function fs:isInitialized() return dirs[workdir]~=nil end
function fs:init()
    dirs['']=''
    for _,d in ipairs({anims,animsX,animSets,actiongroups}) do ensure(join(workdir,d)) end
end
fs:init()
local stamp
function Z.getTimeStampString(date,fmt) return fmt:format(date) end
function Z.getTimeStampStringNow(fmt) return fmt:format(getTimeInMillis()) end
function Z.getDateTimeStampString(date) return SimpleDateFormat.new('yyyy-MM-dd_HH-mm'):format(date) end
function Z.getDateTimeStampStringNow() return Z.getDateTimeStampString(getTimeInMillis()) end
function Z.getDateStampString(date) return SimpleDateFormat.new('yyyy-MM-dd'):format(date) end
function Z.getStartupTimeStamp()
    if not stamp then stamp=Z.getDateTimeStampStringNow() end
    return stamp
end

local function children(parent,filter)
    local out={}
    local base=normal(parent):lower()
    local prefix=base=='' and '' or base..'/'
    local function collect(k,v)
        if k~=base and k:sub(1,#prefix)==prefix and not k:find('/',#prefix+1,true) then
            local f=resource(v)
            if not filter or type(filter)=='function' and filter(f)
                or type(filter)=='table' and filter:accept(f) then out[#out+1]=f end
        end
    end
    for k,v in pairs(dirs) do collect(k,v) end
    for k,v in pairs(files) do collect(k,v.path) end
    table.sort(out,function(a,b) return a.name:lower()<b.name:lower() end)
    out.n=#out
    return out
end
function file:listFiles(filter) if self:isDirectory() then return children(self,filter) end end
local function walk(parent,recurse,visit)
    local todo={normal(parent)}
    while #todo>0 do
        local dir=table.remove(todo)
        local queue={}
        for _,v in ipairs(children(dir)) do
            visit(v,dir)
            if recurse and v:isDirectory() then queue[#queue+1]=v.name end
        end
        for i=#queue,1,-1 do todo[#todo+1]=queue[i] end
    end
end
function fs:walkGameAndModFiles(root,rec,action)
    walk(root,rec,function(f,dir)
        if type(action)=='function' then action(f,dir) else action:accept(f,dir) end
    end)
end
local function selectFiles(root,filter,recursive,wantDir,asString)
    local result={}
    walk(root,recursive,function(f,dir)
        if f:isDirectory()==wantDir and (not filter or type(filter)=='function' and filter(f)
            or type(filter)=='table' and filter:accept(f)) then
            result[#result+1]=asString and f.name or f
        end
    end)
    result.n=#result
    return result
end
function Z.listAllFiles(root,filter,recursive) return selectFiles(root,filter,recursive,false,false) end
function Z.listAllDirectories(root,filter,recursive) return selectFiles(root,filter,recursive,true,false) end
function fs:resolveAllFiles(root,filter,rec) return selectFiles(root,filter,rec,false,true) end
function fs:resolveAllDirectories(root,filter,rec) return selectFiles(root,filter,rec,true,true) end
function fileExists(s) return resource(fs:getString(s)):exists() end
function getAbsoluteSaveFolderName(f) return fs:getSaveDirSub(f) end
function getSaveDirectory(folder)
    ensure(folder)
    local result=ArrayList.new()
    for _,f in ipairs(children(folder)) do if f:isDirectory() then result:add(f) end end
    return result
end
local function luaRoot() return ensure(fs:getCacheDirSub('Lua')) end
function getLuaCacheDir() return luaRoot() end
function api.sandboxCacheDir() return ensure(fs:getCacheDirSub('Sandbox Presets')) end
local function permittedPath(name)
    return type(name)=='string' and #name>0 and not name:find('..',1,true)
        and not name:find('[:%z]') and not name:match('^[/\\]')
end
local function record(dir,name,create)
    if not permittedPath(name) then return end
    local p=normal(join(dir,name))
    local key=p:lower()
    local row=files[key]
    if dirs[key] then return end
    if not row and create then
        ensure(p:match('^(.*)/') or '')
        row={text='',path=p,private=true}
        files[key]=row
        touch(key:match('^(.*)/') or '')
    end
    return row
end
local function reader(row)
    if not row then return end
    local src,pos=row.text,1
    local handle={}
    function handle:readLine()
        assert(src,'closed reader')
        if pos>#src then return nil end
        local a=src:find('[\r\n]',pos)
        if not a then local line=src:sub(pos) pos=#src+1 return line end
        local line=src:sub(pos,a-1)
        pos=a+(src:sub(a,a+1)=='\r\n' and 2 or 1)
        return line
    end
    function handle:ready() return src~=nil and pos<=#src end
    function handle:close() src=nil end
    return handle
end
local function writer(row,append)
    if not row or not row.private then return end
    if row.stream then row.stream:close() end
    if not append then row.text='' end
    local handle={}
    function handle:write(s)
        assert(row and not row.stream and files[row.path:lower()]==row
            and type(s)=='string','invalid write')
        row.text=row.text..s
    end
    function handle:writeln(s) self:write(s..'\r\n') end
    function handle:close() row=nil end
    return handle
end
-- map_t.bin is a private byte string in the same namespace as
-- the VM's other saves. Never replace a staged read-only file.
-- VM-only save images use the same normalized names as the file devices.
-- An imported resource can be read but never replaced by a snapshot.
function api.chunkSaveImage(name,buffer)
    local root=fs:getCurrentSaveDir()
    local localName=fs:getRelativeFile(root,name)
    assert(permittedPath(localName) and (localName:match('%.bin$') or localName:match('%.dat$')),
        'invalid private save filename')
    local image=api.deviceBytes(buffer:array(),buffer:position())
    local row=record(root,localName,true)
    assert(row and row.private,'cannot replace a staged save image')
    row.text=image
end
function api.discardChunkImage(x,y)
    local key=string.format('map/%d/%d.bin',x,y)
    local row=record(fs:getCurrentSaveDir(),key,false)
    if not row or not row.private then return false end
    files[row.path:lower()]=nil
    return true
end
function api.chunkFailure(x,y,message)
    local key=string.format('blam/%d/%d_error.txt',x,y)
    local row=record(fs:getCurrentSaveDir(),key,true)
    if row and row.private then row.text=message:sub(1,16384) end
end
function api.prepareRegionDirectory()
    return ensure(join(fs:getCurrentSaveDir(),'isoregiondata'))
end
function api.saveClimatePalette(stamp,image)
assert(type(stamp)=='string' and #stamp==15 and stamp:match('^%d%d%d%d%d%d%d%d_%d+$'))
assert(type(image)=='string' and #image<=1048576,'palette exceeds VM file limit')
local row=record(fs:getCacheDir(),'ClimateMain_'..stamp..'.lua',true)
assert(row and row.private and not row.stream,'palette path unavailable')
row.text=image
end
function api.saveClimateReports(stamp,images)
assert(type(stamp)=='string' and #stamp==14 and stamp:match('^%d+$'),'invalid climate report stamp')
local staged={}
for i,suffix in ipairs({'','_DATA','_PATTERNS'}) do
local image=images[i]
assert(type(image)=='string' and #image<=1048576,'climate report exceeds VM file limit')
local row=record(fs:getCurrentSaveDir(),'climate/'..stamp..suffix..'.txt',true)
assert(row and row.private and not row.stream,'climate report path unavailable')
staged[i]=row
end
for i,row in ipairs(staged) do row.text=images[i] end
end
function api.chunkDirectory(x)
    assert(type(x)=='number' and x%1==0 and math.abs(x)<=2147483648,'invalid chunk directory')
    return ensure(join(fs:getCurrentSaveDir(),'map',tostring(x)))
end
function api.chunkFolders()
    local result={}
    for _,f in ipairs(children(fs:getFileNameInCurrentSave('map'))) do
        local x=tonumber(f:getName())
        if f:isDirectory() and x and x%1==0 then result[x]=true end
    end
    return result
end
function api.sandboxImage(buffer)
    if not buffer then
        return api.deviceBuffer(fs:getFileNameInCurrentSave('map_sand.bin'))
    end
    local image=api.deviceBytes(buffer:array(),buffer:position())
    local row=record(fs:getCurrentSaveDir(),'map_sand.bin',true)
    assert(row and row.private,'cannot replace staged sandbox settings')
    row.text=image
end
function api.clockImage(buffer)
    if not buffer then
        return api.deviceBuffer(fs:getFileNameInCurrentSave('map_t.bin'))
    end
    local image=api.deviceBytes(buffer:array(),buffer:position())
    local row=record(fs:getCurrentSaveDir(),'map_t.bin',true)
    assert(row and row.private,'cannot replace staged clock')
    row.text=image
end
function api.modDataImage(image)
    local row=record(fs:getCurrentSaveDir(),'global_mod_data.bin',image~=nil)
    if image==nil then
        if row then return row.text end
        return
    end
    assert(row and row.private and #image<=1048576,'invalid mod data image')
    row.text=image
end
-- Restrict the file devices to staged inputs and the VM's own
-- writable namespace. An open descriptor cannot replace a newer image.
function api.deviceImage(path,write)
    if not permittedPath(path) then return end
    local key=normal(path):lower()
    local row=files[key]
    if not row then row=record(luaRoot(),path,false) end
    if row and row.stream then
        if write then return end
        row.stream:flush()
    end
    if not write then
        if row then return row.text end
        return
    end
    if not permitted[Z.getFileExtension(path)] then return end
    if not row then row=record(luaRoot(),path,true) end
    if not row or not row.private then return end
    local function commit(nextValue,expected)
        if row.stream or row.text~=expected or files[row.path:lower()]~=row then return false end
        row.text=nextValue
        return true
    end
    return row.text,commit
end
-- Dictionary backups live in the same private device as script save files.
-- Remember identity as well as contents to reject a replaced or open file.
function api.dictionaryFiles(expected,priorText)
    local dir=fs:getCurrentSaveDir()
    local function file(name,create) return record(dir,name,create) end
    local function current() return file('WorldDictionary.bin',false) end
    local function companion() return file('WorldDictionaryReadable.lua',false) end
    local readable=companion()
    assert((not readable and priorText==nil) or (readable and readable.private and
        not readable.stream and readable.text==priorText),'stale readable dictionary')
    local row=current()
    assert((not row and expected==nil) or
        (row and row.private and not row.stream and row.text==expected),'stale world dictionary')
    local stamp=tostring(getTimestamp())
    local function exclusive(name,image)
        if file(name,false) then return end
        local target=file(name,true)
        if target and target.private and not target.stream then target.text=image return target end
    end
    local backup
    if row then
        backup=assert(exclusive('WorldDictionary_'..stamp..'.bak',row.text),'dictionary backup exists')
    end
    local function finish()
        if backup then
            local key=backup.path:lower()
            if files[key]==backup and not backup.stream and backup.text==expected then
                files[key]=nil
                touch(key:match('^(.*)/') or '')
            end
        end
    end
    local function failed()
        local folder='WD_ERROR_'..stamp..'/'
        if backup then exclusive(folder..'WorldDictionary_backup.bin',expected) end
        for _,name in ipairs({'WorldDictionary.bin','WorldDictionaryLog.lua','WorldDictionaryReadable.lua'}) do
            local f=file(name,false)
            if f and f.private and not f.stream then exclusive(folder..name,f.text) end
        end
    end
    local function save(image,text)
        assert(current()==row and (not row or row.private and not row.stream and row.text==expected),
            'dictionary changed during reload')
        assert(companion()==readable and (not readable or readable.private and
            not readable.stream and readable.text==priorText),'readable dictionary changed during reload')
        local binary=row or exclusive('WorldDictionary.bin','')
        assert(binary,'dictionary device unavailable')
        local target=readable or exclusive('WorldDictionaryReadable.lua','')
        if not target then
            if not row then files[binary.path:lower()]=nil end
            error('readable dictionary unavailable')
        end
        binary.text,target.text=image,text
    end
    return save,finish,failed
end
function api.appendDictionaryLog(name,text)
    assert(type(name)=='string' and (name=='WorldDictionaryLog.lua' or
        name:match('^[%w_.%-]+%.log$') or name:match('^[%w_.%-]+%.txt$')),'invalid dictionary log name')
    local row=record(fs:getCurrentSaveDir(),name,true)
    assert(row and row.private and #row.text+#text<=1048576,'dictionary log unavailable')
    row.text=row.text..text
end
function api.authorPreferences(write)
    local row=record(fs:getCurrentSaveDir(),'hidden_authors.ini',write)
    if write then return writer(row,false) end
    return reader(row)
end
function api.readPyramidArchive(name)
    if type(name)~='string' then return end
    if name:sub(1,4)=='PK\003\004' then return name end
    if not name:lower():match('%.zip$') or name:find('%z') then return end
    local row=files[normal(name):lower()] or record(luaRoot(),name,false)
    if row and row.text:sub(1,4)=='PK\003\004' then return row.text end
end
function getFileReader(name,create)
    local row=record(luaRoot(),name,create)
    if row and row.stream then row.stream:flush() end
    return reader(row)
end
function getFileWriter(name,create,append)
    if not permittedPath(name) or not permitted[Z.getFileExtension(name)] then return end
    return writer(record(luaRoot(),name,true),append)
end
local function modRoot(id)
    local root=fs:getCacheDirSub('mods')
    if id==nil then return root end
    if not permittedPath(id) or not mods[id] then return end
    return join(root,id,'common')
end
function getModFileReader(id,name,create)
    local root=modRoot(id)
    if not root or not permittedPath(name) then return end
    local staged=files[normal(name):lower()]
    if staged and id and staged.mod==id then return reader(staged) end
    return reader(record(root,name,create))
end
function getModFileWriter(id,name,create,append)
    local root=id and modRoot(id)
    if root then return writer(record(root,name,true),append) end
end
local function relativeName(path)
    return path=='' or permittedPath(path)
end
function cacheFileExists(name)
    return permittedPath(name) and resource(join(luaRoot(),name)):exists()
end
function serverFileExists(name)
    return permittedPath(name) and (resource(join(fs:getCacheDirSub('Server'),name)):exists()
        or ServerSettingsManager.instance:hasDocument(windows(normal(name))))
end
function checkSaveFileExists(name)
    return permittedPath(name) and fs:getFileInCurrentSave(name):exists()
end
function checkSaveFolderExists(name)
    return permittedPath(name) and resource(fs:getSaveDirSub(name)):exists()
end
function getCurrentSaveName() return fs:getCurrentSaveDir() end
function getSaveName(f)
    return f:getParentFile():getName()..'\\'..f:getName()
end
function getFullSaveDirectoryTable()
    local rows={}
    for _,mode in ipairs(children(fs:getSaveDir())) do
        if mode:isDirectory() and mode:getName()~='Multiplayer' then
            local folder=getSaveDirectory(mode:getPath())
            for i=0,folder:size()-1 do rows[#rows+1]=folder:get(i) end
        end
    end
    table.sort(rows,function(a,b)
        local x,y=modified[a.name:lower()] or 0,modified[b.name:lower()] or 0
        if x~=y then return x>y end
        return a.name<b.name
    end)
    for i,f in ipairs(rows) do rows[i]=getSaveName(f) end
    return rows
end
function getLatestSave()
    local stream=reader(record(fs:getCacheDir(),'latestSave.ini',false))
    local result={}
    if stream then
        while true do
            local line=stream:readLine()
            if not line then break end
            result[#result+1]=line
        end
        stream:close()
    end
    return result
end
function getServerSavedWorldVersion(folder)
    if not permittedPath(folder) then return 0 end
    local row=record(fs:getSaveDirSub(folder),'map_t.bin',false)
    if not row or #row.text<4 then return 0 end
    if row.text:sub(1,4)~='GMTM' then return 1 end
    if #row.text<8 then return 0 end
    local a,b,c,d=row.text:byte(5,8)
    return (((a>=128 and a-256 or a)*256+b)*256+c)*256+d
end
local function listFilesInDirectoryAux(path,result)
    for _,f in ipairs(children(path)) do
        if f:isFile() then result:add(f:getName()) end
    end
end
function listFilesInZomboidLuaDirectory(dir)
    if not relativeName(dir) then return end
    local result=ArrayList.new()
    listFilesInDirectoryAux(join(luaRoot(),dir),result)
    return result
end
function listFilesInModDirectory(id,dir)
    if type(id)~='string' or not id:find('%S') or not relativeName(dir) then return end
    local mod=ChooseGameInfo.getModDetails(id)
    if not mod then return end
    local result=ArrayList.new()
    listFilesInDirectoryAux(join(mod:getCommonDir(),dir),result)
    listFilesInDirectoryAux(join(mod:getVersionDir(),dir),result)
    return result
end
function createRegionFile()
    local map=getWorld():getMap()
    if map=='DEFAULT' then
        local groups=MapGroups.new()
        groups:createGroups()
        assert(groups:getNumberOfGroups()==1,'default map requires one group')
        groups:setWorld(0)
        map=getWorld():getMap()
    end
    local output={}
    for directory in map:gmatch('[^;]+') do
        local name=directory:match('^%s*(.-)%s*$')
        if name~='' and permittedPath(name) then
            local key='media/maps/'..name..'/spawnpoints.lua'
            if resource(fs:getString(key)):isFile() or SpawnRegions.new():loadPointsFile(key) then
                output[#output+1]={name=name,file=key}
            end
        end
    end
    return output
end
do
    local input,output,textInput
    local function endStream(handle) if handle then handle:close() end end
    function endFileInput() endStream(input) input=nil end
    function endFileOutput() endStream(output) output=nil end
    function endTextFileInput() endStream(textInput) textInput=nil end
    local function binaryReader(row)
        if not row or #row.text>1048576 then return end
        local image=row.text
        local bytes=api.itemBuffer()
        api.unpackDevice(bytes:array(),image,0,#image)
        bytes:limit(#image)
        local handle={}
        local function open() return assert(bytes,'closed input stream') end
        local function number(kind)
            handle['read'..kind]=function() return open()['get'..kind](bytes) end
        end
        for _,k in ipairs({'Byte','Short','Char','Int','Long','Float','Double','Boolean'}) do number(k) end
        function handle:available() return open():remaining() end
        function handle:readUnsignedByte() return self:readByte()%256 end
        function handle:readUnsignedShort() return self:readShort()%65536 end
        function handle:skipBytes(n)
            local count=math.min(math.max(0,n),self:available())
            open():position(bytes:position()+count)
            return count
        end
        function handle:readFully(dst,first,n)
            first=first or 0
            open():get(dst,first,n or #dst-first)
        end
        function handle:read(dst,first,n)
            if dst==nil then
                if self:available()==0 then return -1 end
                return self:readUnsignedByte()
            end
            first=first or 0
            n=n or #dst-first
            if n==0 then return 0 end
            if self:available()==0 then return -1 end
            n=math.min(n,self:available())
            self:readFully(dst,first,n)
            return n
        end
        function handle:readUTF()
            local n=self:readUnsignedShort()
            local pos=bytes:position()
            assert(n<=bytes:remaining(),'short UTF record')
            local s=api.streamUTF(image:sub(pos+1,pos+n),true,false)
            bytes:position(pos+n)
            return s
        end
        function handle:close() bytes,image=nil,nil end
        return handle
    end
    local function staged(name)
        if not permittedPath(name) or not fs:isKnownFile(name) then return end
        local row=files[normal(name):lower()]
        if row and not row.private then return row end
    end
    function getGameFilesInput(name)
        local h=binaryReader(staged(name))
        if h then input=h end
        return h
    end
    function getGameFilesTextInput(name)
        if not getDebug() then return end
        local h=reader(staged(name))
        if h then textInput=h end
        return h
    end
    function getFileInput(name)
        local row=record(luaRoot(),name,false)
        if not row then return end
        if row.stream then row.stream:flush() end
        input=binaryReader(row)
        return input
    end
    function getFileOutput(name)
        if not permittedPath(name) then return end
        local ext=Z.getFileExtension(name)
        if not permitted[ext] and ext~='bin' and ext~='dat' then return end
        local row=record(luaRoot(),name,true)
        if not row or not row.private then return end
        if row.stream then row.stream:close() end
        local out,bytes=api.clockOutput()
        local writer=ByteBufferOutputStream.new(bytes,false)
        local expected=''
        local handle={}
        row.text,row.stream='',handle
        local function active()
            assert(bytes and row.stream==handle and files[row.path:lower()]==row and row.text==expected,
                'stale or closed output')
        end
        local function primitive(kind)
            local name='write'..kind
            handle[name]=function(_,v) active() out[name](out,v) end
        end
        for _,kind in ipairs({'Byte','Int','Double','Float','Boolean','Chars'}) do primitive(kind) end
        function handle:write(v,offset,n) active() writer:write(v,offset,n) end
        function handle:writeShort(n) active() bytes:putShort(n) end
        function handle:writeChar(n) active() bytes:putChar(n) end
        function handle:writeLong(n) active() bytes:putLong(n) end
        function handle:size() active() return bytes:position() end
        local function text(s,low)
            active()
            local body=api.streamUTF(s,false,low)
            assert(#body+(low and 0 or 2)<=bytes:remaining(),'stream capacity exceeded')
            if not low then bytes:putShort(#body) end
            local octets={}
            api.unpackDevice(octets,body,0,#body)
            bytes:put(octets,0,#body)
        end
        function handle:writeBytes(s) text(s,true) end
        function handle:writeUTF(s) text(s,false) end
        function handle:flush()
            active()
            expected=api.deviceBytes(bytes:array(),bytes:position())
            row.text=expected
        end
        function handle:close()
            if bytes then
                self:flush()
                bytes,writer,out,row.stream=nil,nil,nil,nil
            end
        end
        output=handle
        return handle
    end
end
api.canonicalResource=normal
"#;
