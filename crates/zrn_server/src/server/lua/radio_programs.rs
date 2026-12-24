//! Program input is a bounded, VM-local collection of text documents.
//! Filenames identify overlays only. No XML entity, path or mod name
//! can cause a filesystem lookup or network access.
use super::{ChunkMode, Lua, Table};

struct Element {
    name: String,
    attr: Vec<(String, String)>,
    text: String,
    children: Vec<Element>,
}

impl Element {
    fn root(&self) -> Option<&Self> {
        if self.name == "RadioData" { Some(self) }
        else { self.children.iter().find_map(Self::root) }
    }
    fn project(&self, lua: &Lua) -> mlua::Result<Table> {
        let node = lua.create_table()?;
        let attrs = lua.create_table()?;
        for (key, value) in &self.attr { attrs.raw_set(key.as_str(), value.as_str())?; }
        let children = lua.create_table_with_capacity(self.children.len(), 0)?;
        for child in &self.children { children.raw_push(child.project(lua)?)?; }
        node.raw_set("name", self.name.as_str())?;
        node.raw_set("attr", attrs)?;
        node.raw_set("text", self.text.as_str())?;
        node.raw_set("children", children)?;
        Ok(node)
    }
}

fn xml_string(mut input: &str) -> Option<String> {
    let mut out = String::with_capacity(input.len());
    while let Some((plain, rest)) = input.split_once('&') {
        out.push_str(plain);
        let (code, tail) = rest.split_once(';')?;
        let ch = match code {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "apos" => '\'',
            "quot" => '"',
            _ => {
                let code = code.strip_prefix('#')?;
                let n = if let Some(hex) = code.strip_prefix('x') {
                    u32::from_str_radix(hex, 16).ok()?
                } else {
                    code.parse::<u32>().ok()?
                };
                char::from_u32(n)?
            }
        };
        if ch < ' ' && !matches!(ch, '\t' | '\r' | '\n') { return None; }
        out.push(ch);
        input = tail;
    }
    out.push_str(input);
    Some(out)
}

struct Xml<'a> {
    input: &'a str,
    nodes: u32,
}
impl<'a> Xml<'a> {
    fn trim(&mut self) {
        self.input = self.input.trim_start_matches([' ', '\t', '\r', '\n']);
    }
    fn take(&mut self, prefix: &str) -> bool {
        if let Some(rest) = self.input.strip_prefix(prefix) {
            self.input = rest;
            true
        } else { false }
    }
    fn until(&mut self, stop: &str) -> Option<&'a str> {
        let (text, rest) = self.input.split_once(stop)?;
        self.input = rest;
        Some(text)
    }
    fn ignored(&mut self) -> Option<bool> {
        if self.take("<!--") {
            if self.until("-->")?.contains("--") { return None; }
        } else if self.take("<?") {
            self.until("?>")?;
        } else { return Some(false); }
        Some(true)
    }
    fn outside(&mut self) -> Option<()> {
        self.trim();
        while self.ignored()? { self.trim(); }
        Some(())
    }
    fn name(&mut self) -> Option<String> {
        let n = self.input.bytes().take_while(|&b| b.is_ascii_alphanumeric()
            || matches!(b, b'_' | b'.' | b'-' | b':')).count();
        if !(1..=128).contains(&n) { return None; }
        let (name, rest) = self.input.split_at(n);
        self.input = rest;
        Some(name.to_owned())
    }
    fn element(&mut self, depth: usize) -> Option<Element> {
        if depth > 24 || !self.take("<") { return None; }
        self.nodes = self.nodes.checked_sub(1)?;
        let mut node = Element {
            name: self.name()?, attr: Vec::new(), text: String::new(), children: Vec::new(),
        };
        loop {
            let before = self.input.len();
            self.trim();
            if self.take("/>") { return Some(node); }
            if self.take(">") { break; }
            if self.input.len() == before || node.attr.len() >= 32 { return None; }
            let key = self.name()?;
            if node.attr.iter().any(|(k, _)| k == &key) { return None; }
            self.trim();
            if !self.take("=") { return None; }
            self.trim();
            let quote = if self.take("\"") { "\"" } else if self.take("'") { "'" } else { return None; };
            let raw = self.until(quote)?;
            if raw.contains('<') || raw.len() > 65535 { return None; }
            node.attr.push((key, xml_string(raw)?));
        }
        loop {
            if self.take("</") {
                if self.name()? != node.name { return None; }
                self.trim();
                return self.take(">").then_some(node);
            }
            if self.ignored()? { continue; }
            if self.take("<![CDATA[") {
                node.text.push_str(self.until("]]>")?);
            } else if self.input.starts_with('<') {
                node.children.push(self.element(depth + 1)?);
            } else {
                let pos = self.input.find('<')?;
                let (text, rest) = self.input.split_at(pos);
                node.text.push_str(&xml_string(text)?);
                self.input = rest;
            }
        }
    }
}

pub(super) fn advance_programs(
    lua: &Lua,
    api: &Table,
    listeners: &std::collections::BTreeSet<u32>,
) -> mlua::Result<Vec<(u32, Vec<u8>)>> {
    let enabled = lua.create_table_with_capacity(0, listeners.len())?;
    for &frequency in listeners {
        enabled.raw_set(frequency, true)?;
    }
    let scheduled = api.raw_get::<mlua::Function>("advanceStationScripts")?.call::<Table>(enabled)?;
    let mut frames = Vec::new();
    let mut bytes = 0;
    for &frequency in listeners {
        let Some(line) = scheduled.raw_get::<Option<Table>>(frequency)? else { continue };
        let text = line.raw_get::<String>(1)?;
        let codes = line.raw_get::<Option<String>>(2)?;
        let rgb = [line.raw_get(3)?, line.raw_get(4)?, line.raw_get(5)?];
        let Some(frame) = crate::server::wave::program_frame(frequency, &text, codes.as_deref(), rgb) else { continue };
        bytes += frame.len();
        if bytes > 65536 { break; }
        frames.push((frequency, frame));
    }
    Ok(frames)
}

fn read_radio_xml(lua: &Lua, source: mlua::String) -> mlua::Result<Option<Table>> {
    read_tree(lua, source, true)
}
pub(super) fn read_tree(lua:&Lua, source:mlua::String, radio:bool) -> mlua::Result<Option<Table>> {
    if source.as_bytes().len() > 4 * 1024 * 1024 { return Ok(None); }
    let Ok(text) = source.to_str() else { return Ok(None); };
    if text.chars().any(|c| c < ' ' && !matches!(c, '\t' | '\r' | '\n')) {
        return Ok(None);
    }
    let mut parser = Xml { input: text.trim_start_matches('\u{feff}'), nodes: 32768 };
    if parser.outside().is_none() { return Ok(None); }
    let Some(doc) = parser.element(0) else { return Ok(None); };
    if parser.outside().is_none() || !parser.input.is_empty() { return Ok(None); }
    if radio {
        doc.root().map(|root| root.project(lua)).transpose()
    } else {
        doc.project(lua).map(Some)
    }
}

pub(super) fn install(lua: &Lua, api: &Table) -> mlua::Result<()> {
    let parse = lua.create_function(read_radio_xml)?;
    let float = lua.create_function(|_, n: f32| Ok(n))?;
    let decimal = lua.create_function(|_, n: f32| Ok(super::world_objects::channel_string(n)))?;
    lua.load(SOURCES).set_mode(ChunkMode::Text).call::<()>((api.clone(), parse, float, decimal))
}

const SOURCES: &str = r#"
local api,parse,f,decimal=...
local data=RadioData
local mark=api.markRadioSource
api.markRadioSource=nil
local translation={}
RadioTranslationData=translation
local supplied={}
local function trim(text)
    return (text:match('^[%z\1-\32]*(.-)[%z\1-\32]*$'))
end
local function lower(name) return string.lower(name) end
local function integer(text)
    if not text or not text:match('^[+-]?%d+$') then return end
    local n=tonumber(text)
    if n and n>=-2147483648 and n<=2147483647 then return n end
end
local function lines(text)
    return (text:gsub('\r\n','\n'):gsub('\r','\n')..'\n'):gmatch('([^\n]*)\n')
end
local function content(path,source)
    if source~=nil then
        if type(source)=='string' and #source<=4194304 then return source end
        return
    end
    for _,row in ipairs(supplied) do if row.path==path then return row.text end end
end
function translation.new(path)
    return setmetatable({path=path,version=-1,authors=ArrayList.new(),values={},count=0},
        {__index=translation,__metatable=false})
end
function translation:getFilePath() return self.path end
function translation:getGuid() return self.guid end
function translation:getLanguage() return self.code end
function translation:getLanguageEnum() return self.lang end
function translation:getVersion() return self.version end
function translation:getTranslationCount() return self.count end
function translation:getTranslators() return self.authors end
function translation:getTranslation(guid) return self.values[guid] end
function translation:validate() return self.guid~=nil and self.code~=nil and self.version>=0 end
function translation.parseLanguageFromFilename(name)
    if lower(name):sub(1,10)~='radiodata_' then return end
    return Languages.instance:getByName((name:gsub('RadioData_','',1):gsub('%.txt','')))
end
function translation.ReadFile(path,source)
    local text=content(path,source)
    if not text then return end
    local t=translation.new(path)
    for line in lines(text) do
        local key,value=line:match('^([^=]*)=(.*)$')
        if key and value:find('[^=]') then
            key,value=trim(key),trim((value:gsub('=','')))
            if key=='guid' then t.guid=value
            elseif key=='language' then t.code=value
            elseif key=='version' then t.version=integer(value) or -1
            elseif key=='translator' then
                for author in (value:gsub(',+$','')..','):gmatch('([^,]*),') do t.authors:add(author) end
            end
        end
        if trim(line)=='[/Info]' then break end
    end
    if not t:validate() then return end
    t.lang=Languages.instance:getByName(t.code)
    if not t.lang or t.lang:toString()~=t.code then return end
    t.source=text
    return t
end
function translation:loadTranslations()
    if self.lang~=Translator.getLanguage() or not self.source then return false end
    local open,collection,shared=false
    local function set(key,value)
        if self.values[key]==nil then self.count=self.count+1 end
        self.values[key]=value
    end
    for raw in lines(self.source) do
        local line=trim(raw)
        if collection then
            if line=='[/Collection]' then
                if shared then for _,id in ipairs(collection) do set(id,shared) end end
                collection,shared=nil,nil
            else
                local key,value=line:match('^([^=]*)=(.*)$')
                if key and trim(key)=='text' then shared=trim(value)
                elseif key and trim(key)=='member' then collection[#collection+1]=trim(value) end
            end
        elseif line=='[Translations]' then open=true
        elseif open and line=='[/Translations]' then return true
        elseif open and line=='[Collection]' then collection={}
        elseif open then
            local key,value=line:match('^([^=]*)=(.*)$')
            if key then set(trim(key),trim(value)) end
        end
    end
    return false
end

local function children(node) return ipairs(node.children) end
local function named(node,key) return node.name==key end
local function attr(node,key,strip,fold)
    local value=node.attr[key]
    if not value then return nil end
    if strip~=false then value=trim(value) end
    return fold and lower(value) or value
end
local function loadRootInfo(self,root)
    self.version=0
    for _,section in children(root) do
        if named(section,'RootInfo') then
            for _,field in children(section) do
                if named(field,'Version') then
                    self.version=integer(field.text)
                    if self.version==nil then return false end
                elseif named(field,'FileGUID') then self.guid=field.text end
            end
        end
    end
    return self.guid~=nil and self.version>=0
end
function data.ReadFile(path,source)
    local text=content(path,source)
    if not text then return end
    local root=parse(text)
    local self=data.new(path)
    if not root or not loadRootInfo(self,root) then return end
    self.rootNode=root
    return self
end
function data:checkForTranslation(id,text)
    return self.currentTranslation and self.currentTranslation:getTranslation(id) or text
end
local function timer(text,line)
    local start,finish,token=text:find('%$%{t:([^}]+)%}')
    if not start then return trim(text) end
    local n=tonumber(trim(lower(token)))
    local value=n and f(n)
    local result=trim(text:sub(1,start-1)..text:sub(finish+1))
    if value and math.abs(value)<math.huge then
        line:setAirTime(value)
        if value>=0 then return '[cdt='..decimal(value)..']'..result end
    end
    return result
end
local function channelValue(node,key)
    local n=tonumber(attr(node,key))
    if n and math.abs(n)<=3.4028234663852886e38 then return f(f(n)/255) end
end
local function loadBroadcast(self,node,script)
    local id,first,last=attr(node,'ID'),integer(attr(node,'timestamp')),integer(attr(node,'endstamp'))
    local segment,category=attr(node,'isSegment',true,true),attr(node,'advertCat')
    if not id or not first or not last or not segment or not category then return false end
    segment=segment=='true'
    local broadcast=RadioBroadCast.new(id,first,last)
    local ads=self.adverts[category]
    if not segment and lower(category)~='none' and ads and ZombRand(101)<75 then
        local list=ads:getBroadcastList()
        if not list:isEmpty() then
            local before=ZombRand(101)<50
            local item=list:get(ZombRand(list:size()))
            if before then broadcast:setPreSegment(item) else broadcast:setPostSegment(item) end
        end
    end
    for _,entry in children(node) do
        if named(entry,'LineEntry') then
            local key=attr(entry,'ID')
            local r,g,b=channelValue(entry,'r'),channelValue(entry,'g'),channelValue(entry,'b')
            if not key or not r or not g or not b then return false end
            local text=Translator.getText('RD_'..key)
            local line=RadioLine.new(text,r,g,b,attr(entry,'codes'))
            broadcast:AddRadioLine(line)
            text=trim(text)
            if lower(text):sub(1,4)=='$'..'{t:' then line:setText(timer(text,line)) end
        end
    end
    script:AddBroadcast(broadcast,segment)
    return true
end
local function loadExitOptions(node,script)
    for _,exit in children(node) do
        if named(exit,'ExitOption') then
            local next=attr(exit,'script')
            local chance,days=integer(attr(exit,'chance')),integer(attr(exit,'delay'))
            if not next or not chance or not days then return false end
            script:AddExitOption(next,chance,days)
        end
    end
    return true
end
local function loadScripts(self,parent,advert)
    local result={}
    for _,entry in children(parent) do
        if named(entry,'ScriptEntry') then
            local id,name=attr(entry,'ID'),attr(entry,'name')
            local lo,hi=integer(attr(entry,'loopmin')),integer(attr(entry,'loopmax'))
            if not id or not name or not lo or not hi then return end
            local script=RadioScript.new(name,lo,hi,id)
            for _,child in children(entry) do
                if named(child,'BroadcastEntry') then
                    if not loadBroadcast(self,child,script) then return end
                elseif not advert and named(child,'ExitOptions') then
                    if not loadExitOptions(child,script) then return end
                end
            end
            result[#result+1]=script
        end
    end
    return result
end
local function loadAdverts(self,parent)
    local scripts=loadScripts(self,parent,true)
    if not scripts then return false end
    for _,script in ipairs(scripts) do
        if not self.adverts[script:GetName()] then self.adverts[script:GetGUID()]=script end
    end
    return true
end
local function loadChannels(self,parent,out)
    for _,entry in children(parent) do
        if named(entry,'ChannelEntry') then
            local id,name=attr(entry,'ID'),attr(entry,'name')
            local key,frequency=attr(entry,'cat'),integer(attr(entry,'freq'))
            local start=attr(entry,'startscript')
            local category=key and ChannelCategory[key]
            if not id or not name or not category or not frequency or not start then return false end
            local channel=RadioChannel.new(name,frequency,category,id)
            local scripts=loadScripts(self,entry,false)
            if not scripts then return false end
            for _,script in ipairs(scripts) do channel:AddRadioScript(script) end
            channel:setActiveScript(start,0)
            channel:setRadioData(self)
            out:add(channel)
        end
    end
    return true
end
function data:loadRadioScripts()
    local root=self.rootNode
    if not root then return false end
    self.adverts,self.currentTranslation={},nil
    if getCore():getContentTranslationsEnabled() and Translator.getLanguage()~=Translator.getDefaultLanguage() then
        for i=0,self.translationDataList:size()-1 do
            local t=self.translationDataList:get(i)
            if t:getLanguageEnum()==Translator.getLanguage() and t:loadTranslations() then
                self.currentTranslation=t
            end
        end
    end
    for _,section in children(root) do
        if named(section,'Adverts') and not loadAdverts(self,section) then return false end
    end
    local found,channels=false,ArrayList.new()
    for _,section in children(root) do
        if named(section,'Channels') then
            if not loadChannels(self,section,channels) then return false end
            found=true
        end
    end
    self.rootNode=nil
    if found then self.radioChannels:addAll(channels) end
    return found
end

-- Source order is base, then each mod in load order. A common XML
-- document wins over a version-specific copy at the same relative path.
-- Translation files are retained in both layers.
function data.loadFiles(entries)
    local base,mods,byId,total={},{},{},0
    for index,row in ipairs(entries) do
        assert(index<=512 and type(row.path)=='string' and #row.path<=512 and type(row.text)=='string',
            'invalid radio document')
        total=total+#row.text
        assert(total<=8388608 and #row.text<=4194304,'radio collection too large')
        local entry={path=row.path,text=row.text,mod=row.mod}
        if row.mod then
            assert(type(row.mod)=='string','invalid radio overlay')
            local group=byId[row.mod]
            if not group then
                group={{},{}}
                byId[row.mod]=group
                mods[#mods+1]=group
            end
            local layer=group[row.version and 2 or 1]
            layer[#layer+1]=entry
        else base[#base+1]=entry end
    end
    for _,group in ipairs(mods) do
        for _,layer in ipairs(group) do
            for _,row in ipairs(layer) do base[#base+1]=row end
        end
    end
    supplied=base
end
local function searchForFiles(suffix,mods)
    local files,seen={},{}
    for _,entry in ipairs(supplied) do
        local path=lower(entry.path):gsub('\\','/')
        if (mods or not entry.mod) and path:find(suffix,1,true) then
            local duplicate=false
            if entry.mod and suffix=='xml' then
                local index=seen[entry.mod] or {}
                duplicate=index[path]
                index[path]=true
                seen[entry.mod]=index
            end
            if not duplicate then files[#files+1]=entry end
        end
    end
    return files
end
function data.fetchRadioData(mods,verbose)
    local list,guids=ArrayList.new(),{}
    for _,file in ipairs(searchForFiles('xml',mods)) do
        local source=data.ReadFile(file.path,file.text)
        if source then
            if not file.mod then mark(source) end
            list:add(source)
            local entries=guids[source.guid] or {}
            entries[#entries+1]=source
            guids[source.guid]=entries
        end
    end
    for _,file in ipairs(searchForFiles('txt',mods)) do
        local t=translation.ReadFile(file.path,file.text)
        if t and guids[t:getGuid()] then
            for _,source in ipairs(guids[t:getGuid()]) do source.translationDataList:add(t) end
        end
    end
    return list
end
function data.getTranslatorNames(lang)
    local names=ArrayList.new()
    if lang==Translator.getDefaultLanguage() then return names end
    local sources=data.fetchRadioData(false)
    for i=0,sources:size()-1 do
        local translations=sources:get(i).translationDataList
        for j=0,translations:size()-1 do
            local row=translations:get(j)
            if row:getLanguageEnum()==lang then
                local authors=row:getTranslators()
                for k=0,authors:size()-1 do
                    local name=authors:get(k)
                    if not names:contains(name) then names:add(name) end
                end
            end
        end
    end
    return names
end
function data.fetchAllRadioData()
    local list=data.fetchRadioData(true)
    for i=list:size()-1,0,-1 do
        local source=list:get(i)
        if source:loadRadioScripts() then
            source.currentTranslation=nil
            source.translationDataList:clear()
        else list:remove(i) end
    end
    return list
end
function api.loadRadioPrograms(manager)
    if #supplied==0 then return end
    local all=data.fetchAllRadioData()
    for i=0,all:size()-1 do
        local channels=all:get(i):getRadioChannels()
        for j=0,channels:size()-1 do
            local channel=channels:get(j)
            ZomboidRadio.ObfuscateChannelCheck(channel)
            local old=manager:getChannels():get(channel:GetFrequency())
            if not old or old:isVanilla() and not channel:isVanilla() then
                manager:AddChannel(channel,true)
            end
        end
    end
end
"#;
