//! ServerLua diagnostics use a local, rate-limited sink. No file handle,
//! platform logger or exception internals cross the VM boundary.
use super::{ChunkMode,Lua,Table};
use std::io::Write;
use std::time::{Duration,Instant};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let mut window=Instant::now();
    let mut left=64usize;
    let sink=lua.create_function_mut(move |_,(raw,err,newline):(mlua::String,bool,bool)| {
        if window.elapsed()>=Duration::from_secs(1) {
            window=Instant::now();
            left=64;
        }
        if left==0 {return Ok(())}
        left-=1;
        let bytes=raw.as_bytes();
        let text=String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
        let mut safe=String::new();
        for c in text.chars() {
            if c.is_control() || matches!(c,'\u{2028}'|'\u{2029}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
                safe.extend(c.escape_default());
            } else {safe.push(c)}
        }
        if bytes.len()>4096 {safe.push_str("...")}
        if newline {safe.push('\n')}
        if err {let _=std::io::stderr().lock().write_all(safe.as_bytes());}
        else {let _=std::io::stdout().lock().write_all(safe.as_bytes());}
        Ok(())
    })?;
    lua.load(LOGGING).set_mode(ChunkMode::Text).call::<()>((api,sink))
}
const LOGGING:&str=r#"
local api,write=...
local category,severity=DebugType,LogSeverity
local levels,streams,registered,orWith={},{},{},{}
local log={serverTime=false,localTime=false,traceLocation=false}
local stream,formatters={},{}
local fmt,flags=string.format,{}
local function text(v)
    if v==nil then return 'null' end
    if type(v)=='table' and v.toString then return v:toString() end
    return tostring(v)
end
local function line(pattern,...)
    if type(pattern)=='function' then pattern=pattern() end
    local s=text(pattern)
    local n=select('#',...)
    if n==0 then return s end
    local args={...}
    local pos=0
    return (s:gsub('%%([%d]*%$?)([-+0-9.]*)([a-zA-Z%%])',function(ref,mod,spec)
        if spec=='%' then return '%' end
        if spec=='n' then return '\r\n' end
        local id=ref:match('^(%d+)%$$')
        local index
        if id then index=tonumber(id) else pos=pos+1 index=pos mod=ref..mod end
        if index>n then return '%'..ref..mod..spec end
        local v=args[index]
        if spec=='s' or spec=='S' then
            local value=text(v)
            if spec=='S' then value=value:upper() end
            return value
        end
        if spec=='b' then return tostring(v~=false and v~=nil) end
        if type(v)=='number' and spec:find('^[difegxX]$') and
            (mod=='' or mod:match('^[-+]?%d?%d?%.?%d?%d?$')) then
            local whole,frac=mod:match('^([-+]?%d*)%.?(%d*)$')
            if whole and #(whole:gsub('[-+]',''))<=2 and #frac<=2 then
                return fmt('%'..mod..spec,v)
            end
        end
        return text(v)
    end))
end
local function values(class)
    local list=ArrayList.new()
    for _,v in ipairs(class.values()) do list:add(v) end
    return list
end
local function same(self,name) return api.textEqual(self:name(),name) end
local function allows(self,level)
    return self~=severity.Off and level:ordinal()>=self:ordinal()
end
local prefixes={'TRACE: ','NOISE: ','DEBUG: ','LOG  : ','WARN : ','ERROR: ','!OFF!'}
for i,v in ipairs(severity.values()) do
    v.logPrefix=prefixes[i]
    v.isName,v.isLogEnabled=same,allows
    flags[v]=true
end
severity.All=severity.Trace
severity.getValueList=function() return values(severity) end
category.Default=category.General
for _,name in ipairs({'General','Animation','ActionSystem','ActionSystemEvents','Death','Vehicle',
    'VehicleHit','Ragdoll','Context'}) do orWith[category[name]]=category.AnimationRecorder end
local function enabled(tag,level)
    local gate=levels[tag]
    if gate and ((not level and gate~=severity.Off) or (level and gate:isLogEnabled(level))) then return true end
    local other=orWith[tag]
    return other~=nil and enabled(other,level)
end
local function setLevel(tag,level)
    assert(flags[level],'unknown log severity')
    levels[tag]=level
end
local function getLevel(tag) return levels[tag] end
function log.getDefaultLogSeverity() return getCore():getDebug() and severity.General or severity.Warning end
function log.setDefaultLogSeverity()
    local baseline=log.getDefaultLogSeverity()
    for tag in pairs(registered) do
        if (tag~=category.DetailedInfo or getCore():getDebug()) and levels[tag]:ordinal()>baseline:ordinal() then
            levels[tag]=baseline
        end
    end
end
function log.isEnabled(tag) return enabled(tag) end
function log.isLogEnabled(tag,level) return enabled(tag,level) end
function log.setLogEnabled(tag,value)
    if enabled(tag)~=value then setLevel(tag,value and log.getDefaultLogSeverity() or severity.Off) end
end
function log.getDebugTypes()
    local list=category.values()
    table.sort(list,function(a,b) return a:name():lower()<b:name():lower() end)
    local result=ArrayList.new()
    for _,v in ipairs(list) do result:add(v) end
    return result
end
function log.getInstance() return log end
function log:isLogServerTimeMsEnabled() return self.serverTime end
function log:setLogServerTimeMsEnabled(v) self.serverTime=v==true end
function log:isLogTraceFileLocationEnabled() return self.traceLocation end
function log:shouldLogIncludeTimeMs() return self.localTime end
function log:shouldLogIncludeServerTime() return isServer() or self.serverTime end
function log.generateCurrentTimeMillisStr() return fmt('%.0f',getTimeInMillis()) end
function log.generateCurrentServerTimeMillisStr()
    local s=fmt('%.0f',GameTime.getServerTimeMills())
    return (s:reverse():gsub('(%d%d%d)','%1,'):reverse():gsub('^,',''))
end
function log:formatLogStringForConsole(tag,level,caller,message)
    local world=getWorld and getWorld()
    local frame=world and world.getFrameNo and world:getFrameNo()
    local header=level.logPrefix..StringUtils.leftJustify((tag or category.General):name(),12)
    if frame then header=header..' f:'..frame end
    if self:shouldLogIncludeTimeMs() then header=header..' t:'..log.generateCurrentTimeMillisStr() end
    if self:shouldLogIncludeServerTime() then header=header..' st:'..log.generateCurrentServerTimeMillisStr() end
    if caller and caller~='' then header=header..' at '..caller end
    return header..'> '..text(message)
end
local function format(_,tag,level,caller,message) return log:formatLogStringForConsole(tag,level,caller,message) end
local function formatter(tag)
    if not formatters[tag] then formatters[tag]={format=format} end
    return formatters[tag]
end
local streamMT={__index=stream,__metatable=false}
local function create(tag)
    local dedicated=flags[tag]
    return setmetatable({tag=not dedicated and tag or nil,threshold=dedicated and tag or nil,
        once={},count=0},streamMT)
end
function log:createLogStream(tag) return create(tag) end
local function getStream(tag)
    local v=streams[tag]
    if not v then v=log:createLogStream(tag) streams[tag]=v end
    return v
end
function stream:getDebugType() return self.tag end
function stream:getLogSeverity() return self.tag and levels[self.tag] or self.threshold end
function stream:setLogSeverity(v) if self.tag then setLevel(self.tag,v) else self.threshold=v end end
function stream:isEnabled() return self:getLogSeverity()~=severity.Off end
function stream:isLogEnabled(v) return self:getLogSeverity():isLogEnabled(v) end
function stream:getFormatter() return formatter(self.tag or category.General) end
local function send(self,level,newline,once,caller,pattern,...)
    if not self:isLogEnabled(level) or level==severity.Off then return end
    if (level==severity.Debug or level==severity.Noise) and not getCore():getDebug() then return end
    local msg=line(pattern,...)
    if once then
        -- Untrusted script data cannot inspect stack frames. Deduplicate the
        -- same channel, priority and message within this VM instead.
        local key=level:name()..msg:sub(1,384)
        if self.once[key] then return end
        if self.count>=256 then self.count,self.once=0,{} end
        self.once[key],self.count=true,self.count+1
    end
    write(self:getFormatter():format(self.tag,level,caller,msg),level:ordinal()>=4,newline)
end
local function printTo(self,v,...)
    return send(self,severity.General,false,false,nil,v,...)
end
function stream:println(...)
    if select('#',...)==0 then return send(self,severity.General,true,false,nil,'') end
    return send(self,severity.General,true,false,nil,...)
end
stream.print,stream.printf=printTo,printTo
function stream:printException(ex,a,b,...)
    local level,msg,caller=severity.Error,nil,nil
    if flags[a] then level=a if b then msg=line(b,...) end
    elseif flags[b] then level,msg=b,a
    elseif a~=nil or b~=nil then
        msg,caller=a,b
        local v=select(1,...)
        if flags[v] then level=v end
    end
    return send(self,level,true,false,caller,(msg and text(msg)..': ' or '')..text(ex))
end
local routes={debugln=severity.Debug,debugOnceln=severity.Debug,noise=severity.Noise,
    trace=severity.Trace,warn=severity.Warning,warnOnce=severity.Warning,error=severity.Error}
local function bind(key,level)
    local once=key=='debugOnceln' or key=='warnOnce'
    local function emit(self,...) return send(self,level,true,once,'ServerLua',...) end
    stream[key]=emit
    stream[key..'WithTraceOffset']=function(self,offset,...) return emit(self,...) end
end
for key,level in pairs(routes) do bind(key,level) end
local function route(tag,level,message) return send(getStream(tag),level,true,false,nil,message) end
local function routed(tag,offset,level,message) return route(tag,level,message) end
local function forward(method) return function(self,...) return method(getStream(self),...) end end
local delegates={}
for key in pairs(routes) do delegates[key]=forward(stream[key]) end
for _,key in ipairs({'print','printf','println','printException'}) do delegates[key]=forward(stream[key]) end
for _,v in ipairs(category.values()) do
    registered[v],levels[v]=true,severity.Off
    v.isEnabled,v.isName=enabled,same
    v.setLogSeverity,v.getLogSeverity=setLevel,getLevel
    v.getFormatter,v.getLogStream=formatter,getStream
    v.write,v.routedWrite=route,routed
    for key,fn in pairs(delegates) do v[key]=fn end
end
function log.log(tag,s)
    if registered[tag] then tag:println(s) else category.General:println(tag) end
end
log.setDefaultLogSeverity()
for _,k in ipairs({'ClientCommand','General','Lua','Mod','Multiplayer','Network'}) do
    category[k]:setLogSeverity(severity.General)
end
DebugLog=log
DebugLogStream={new=function(out,warn,err,tag) return create(tag or out) end,getFormattedOutputStr=line}
local exceptions=0
ExceptionLogger={}
function ExceptionLogger.logException(ex,...)
    local message,tag,level=...
    local caller
    if select('#',...)==4 then caller,message,tag,level=... end
    exceptions=exceptions+1
    return send(getStream(tag or category.General),level or severity.Error,true,false,caller,
        (message and text(message)..': ' or '')..text(ex))
end
"#;
