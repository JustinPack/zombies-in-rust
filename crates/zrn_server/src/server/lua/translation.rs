//! Hash-pinned translation data. Parse before VM construction, retain text on the
//! host, and copy only the strings requested by a script into its memory budget.
use super::{Lua,Table,ChunkMode};
use std::{collections::BTreeMap,io,sync::Arc};

type Strings=BTreeMap<String,String>;
struct Language {
    code:String, label:String, base:String, azerty:bool,
    files:BTreeMap<String,Strings>,
}
pub(in crate::server) struct Catalog {
    digest:String,
    selected:String,
    languages:Vec<Language>,
}
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self,n:usize)->Option<&'a [u8]> {
        let (bytes,tail)=self.0.split_at_checked(n)?;
        self.0=tail;
        Some(bytes)
    }
    fn count(&mut self,limit:usize)->Option<usize> {
        let n=u32::from_be_bytes(self.take(4)?.try_into().ok()?) as usize;
        (n<=limit).then_some(n)
    }
    fn string(&mut self,limit:usize)->Option<String> {
        let size=self.count(limit)?;
        Some(std::str::from_utf8(self.take(size)?).ok()?.to_owned())
    }
    fn code(&mut self)->Option<String> {
        let s=self.string(16)?;
        s.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'_'|b'-')).then_some(s)
    }
    fn catalog(&mut self,digest:String)->Option<Catalog> {
        if self.take(5)?!=b"PZTR\x01" {return None}
        let selected=self.code()?;
        let mut languages=Vec::<Language>::new();
        let mut left=200_000;
        for _ in 0..self.count(16)? {
            let code=self.code()?;
            if code.is_empty() || languages.iter().any(|l|l.code.eq_ignore_ascii_case(&code)) {return None}
            let label=self.string(512)?;
            if label.trim().is_empty() {return None}
            let base=self.code()?;
            let azerty=match self.take(1)? { [0]=>false,[1]=>true,_=>return None };
            let mut files=BTreeMap::new();
            for _ in 0..self.count(512)? {
                let file=self.string(512)?;
                let mut entries=Strings::new();
                let n=self.count(left)?;
                left-=n;
                for _ in 0..n {
                    let name=self.string(262144)?;
                    let value=self.string(262144)?;
                    if entries.insert(name,value).is_some() {return None}
                }
                if files.insert(file,entries).is_some() {return None}
            }
            languages.push(Language{code,label,base,azerty,files});
        }
        let has=|code:&str|languages.iter().any(|l|l.code.eq_ignore_ascii_case(code));
        if !self.0.is_empty() || !has("EN") || !has(&selected)
            || languages.iter().any(|l|!l.base.is_empty()&&!has(&l.base)) {return None}
        Some(Catalog{digest,selected,languages})
    }
}
impl Catalog {
    pub(in crate::server) fn read(digest:String,bytes:&[u8])->io::Result<Arc<Self>> {
        Reader(bytes).catalog(digest).map(Arc::new)
            .ok_or_else(||io::Error::other("invalid translation catalog"))
    }
    pub(super) fn checkpoint(&self,script:&str)->String {
        let both=format!("lua51-translations-v1:{script}:{}",self.digest);
        let hash=ring::digest::digest(&ring::digest::SHA256,both.as_bytes());
        let id:String=hash.as_ref().iter().map(|v|format!("{v:02x}")).collect();
        format!("lua51-v1:{id}")
    }
    fn file(&self,code:&str,section:&str)->Option<&Strings> {
        self.languages.iter().find(|l|l.code.eq_ignore_ascii_case(code))?.files.get(section)
    }
    pub(in crate::server) fn perk_label(&self,key:&str)->Option<&str> {
        self.plain_label("IG_UI",key)
    }
    pub(in crate::server) fn publication_text(&self,file:&str,key:&str)->Option<&str> {
        self.plain_label(file,key)
    }
    pub(in crate::server) fn subject_label(&self,item:&str,key:&str)->Option<String> {
        let name=self.plain_label("ItemName",&format!("Base.{item}"))?;
        let title=self.plain_label("IG_UI",key)?;
        let pattern=self.plain_label("IG_UI","IGUI_MagazineNameNoIssue")?;
        let format=pattern.replace("%1$s","%1").replace("%2$s","%2");
        if !format.contains("%1") || !format.contains("%2") { return None; }
        Some(format.replace("%1",name).replace("%2",title))
    }
    pub(in crate::server) fn command_label(&self,key:&str)->Option<&str> {
        self.plain_label("UI",key)
    }
    fn plain_label(&self,section:&str,key:&str)->Option<&str> {
        let mut code=self.selected.as_str();
        let mut seen=Vec::new();
        while let Some(lang)=self.languages.iter().find(|lang|lang.code.eq_ignore_ascii_case(code)) {
            if seen.contains(&lang.code.as_str()) { break; }
            seen.push(lang.code.as_str());
            code=lang.base.as_str();
        }
        seen.into_iter().chain(["EN"]).find_map(|lang| {
            let value=self.file(lang,section)?.get(key)?;
            // Perk names are plain text inside a formatted label.
            (!value.is_empty() && value.len()<=512 && !value.contains(['[',']'])
                && !value.chars().any(char::is_control)).then_some(value.as_str())
        })
    }
    // Native handcraft actions may run without a Lua VM. Resolve the two
    // short labels through the same selected, base and English data files.
    pub(in crate::server) fn dice_roll_label(&self, item: &str, fallback: &str) -> Option<String> {
        let mut codes = Vec::new();
        let mut code = self.selected.as_str();
        while let Some(language) = self.languages.iter().find(|l| l.code.eq_ignore_ascii_case(code)) {
            if codes.contains(&language.code.as_str()) { break; }
            codes.push(language.code.as_str());
            code = language.base.as_str();
        }
        codes.push("EN");
        let lookup = |file: &str, key: &str| {
            codes.iter().find_map(|code| self.file(code, file)?.get(key).filter(|s| !s.is_empty() && s.len() <= 512))
        };
        let name = lookup("ItemName", &format!("Base.{item}")).map(String::as_str).unwrap_or(fallback);
        let template = lookup("IG_UI", "IGUI_RollDice").map(String::as_str).unwrap_or("With a %1");
        let marker = ["%1$s", "%1", "%s"].into_iter().find(|m| template.contains(*m));
        let result = marker.map_or_else(|| template.to_owned(), |m| template.replacen(m, name, 1));
        (result.len() <= 1024 && !result.chars().any(char::is_control)).then_some(result)
    }
}
fn fix_format(input:&str)->String {
    let mut s=String::with_capacity(input.len());
    let mut it=input.chars().peekable();
    while let Some(c)=it.next() {
        s.push(c);
        if c=='%' {
            match it.peek().copied() {
                Some('%')=>{it.next();s.push('%');}
                Some(n @ '1'..='9')=>{it.next();s.push(n);s.push_str("$s");}
                _=>{}
            }
        }
    }
    s
}
fn argument(_: &Lua,n:f64)->mlua::Result<String> {
    let whole=n as i64;
    Ok(if n==whole as f64 { whole.to_string() }
        else if n.is_infinite() { (if n.is_sign_negative() {"-Infinity"} else {"Infinity"}).to_owned() }
        else if n.is_nan() || (0.001..10_000_000.0).contains(&n.abs()) {format!("{n:?}")}
        else {
            let raw=format!("{n:e}");
            let (value,exp)=raw.split_once('e').ok_or_else(||mlua::Error::runtime("invalid number"))?;
            let fraction=if value.contains('.') {""} else {".0"};
            format!("{value}{fraction}E{exp}")
        })
}
// Only string, newline and percent conversions are used by the data tables.
// A missing argument preserves the whole untranslated template.
fn render(_: &Lua,(s,args):(String,Table))->mlua::Result<String> {
    if s.len()>262144 {return Err(mlua::Error::runtime("translation too long"))}
    let mut out=String::with_capacity(s.len());
    let mut next=1usize;
    let mut start=0;
    while let Some(off)=s[start..].find('%') {
        let i=start+off;
        out.push_str(&s[start..i]);
        let tail=&s.as_bytes()[i+1..];
        let (n,len)=match tail {
            [b'%',..]=>{out.push('%');start=i+2;continue}
            [b'n',..]=>{out.push_str("\r\n");start=i+2;continue}
            [b's',..]=>{next+=1;(next-1,1)}
            [digit @ b'1'..=b'9',b'$',b's',..]=>((*digit-b'0') as usize,3),
            [digit @ b'1'..=b'9',..]=>((*digit-b'0') as usize,1),
            _=>{out.push('%');start=i+1;continue}
        };
        let Some(v)=args.raw_get::<Option<mlua::String>>(n)? else {return Ok(s)};
        let text=v.to_str()?;
        if out.len()+text.len()>1_048_576 {return Err(mlua::Error::runtime("translation output too long"))}
        out.push_str(&text);
        start=i+1+len;
    }
    out.push_str(&s[start..]);
    Ok(out)
}
pub(super) fn install(lua:&Lua, source:Option<&Arc<Catalog>>)->mlua::Result<()> {
    let langs=lua.create_table()?;
    if let Some(catalog)=source {
        langs.raw_set("selected",catalog.selected.as_str())?;
        for (i,l) in catalog.languages.iter().enumerate() {
            let row=lua.create_table_with_capacity(4,0)?;
            row.raw_set(1,l.code.as_str())?;
            row.raw_set(2,l.label.as_str())?;
            row.raw_set(3,(!l.base.is_empty()).then_some(l.base.as_str()))?;
            row.raw_set(4,l.azerty)?;
            langs.raw_set(i+1,row)?;
        }
    }
    let files=source.cloned();
    let lookup=lua.create_function(move |_,(lang,category,key):(String,String,String)| {
        Ok(files.as_ref().and_then(|c|c.file(&lang,&category)).and_then(|f|f.get(&key))
            .map(|s|fix_format(s)))
    })?;
    let files=source.cloned();
    let keys=lua.create_function(move |lua,(lang,category):(String,String)| {
        let values=files.as_ref().and_then(|c|c.file(&lang,&category));
        lua.create_sequence_from(values.into_iter().flat_map(|m|m.keys().map(String::as_str)))
    })?;
    lua.load(MESSAGES).set_mode(ChunkMode::Text).call::<()>((
        langs,lookup,keys,lua.create_function(argument)?,lua.create_function(render)?,
        lua.create_function(|_,text:String|Ok(fix_format(&text)))?,
    ))
}
const MESSAGES:&str=r#"
local manifest,read,keys,number,render,fix=...
local t,langs,lang={},{},{}
local ordered=ArrayList.new()
local view=PZUnmodifiableList.wrap(ordered)
local langMT={__index=lang,__metatable=false,__tostring=function(self) return self.code end}
local function language(code,text,base,azerty)
    assert(type(code)=='string' and code~='' and type(text)=='string' and text:find('%S'),'invalid language')
    return setmetatable({code=code,label=text,parent=base,azerty=azerty==true},langMT)
end
Language={new=language}
function lang:name() return self.code end
function lang:text() return self.label end
function lang:base() return self.parent end
function lang:isAzerty() return self.azerty end
function lang:toString() return self.code end
function langs:getIndexByName(code)
    if type(code)=='string' then
        code=code:lower()
        for i=0,ordered:size()-1 do if ordered:get(i).code:lower()==code then return i end end
    end
    return -1
end
function langs:getByIndex(i)
    if i>=0 and i<ordered:size() then return ordered:get(i) end
end
function langs:getByName(code) return self:getByIndex(self:getIndexByName(code)) end
function langs:getDefaultLanguage() return ordered:get(0) end
function langs:getLanguages() return view end
function langs:init()
    ordered:clear()
    ordered:add(language('EN','English'))
    for _,row in ipairs(manifest) do
        local i=self:getIndexByName(row[1])
        local v=language(row[1],row[2],row[3],row[4])
        if i>=0 then ordered:set(i,v) else ordered:add(v) end
    end
end
Languages={instance=langs}
langs:init()
local selected=langs:getByName(manifest.selected) or langs:getDefaultLanguage()
function t.getLanguage() return selected end
function t.getDefaultLanguage() return langs:getDefaultLanguage() end
function t.getAvailableLanguage() return view end
function t.setLanguage(v)
    if type(v)=='number' then v=ordered:get(v) end
    selected=v or t.getDefaultLanguage()
end
local azerty=ArrayList.new()
azerty:add('FR')
function t.getAzertyMap() return azerty end
function t.forLanguageStack(consumer)
    local stack,seen={},{}
    local v=selected
    while v and not seen[v] do
        stack[#stack+1],seen[v]=v,true
        v=langs:getByName(v:base())
    end
    v=t.getDefaultLanguage()
    if not seen[v] then stack[#stack+1]=v end
    for i=#stack,1,-1 do
        if type(consumer)=='function' then consumer(stack[i]) else consumer:accept(stack[i]) end
    end
end
local files,layers,cache,ui,defaults
-- Overlay dictionaries are authenticated script data. Walk base files first,
-- then overlays in the order in which the script supplies them.
function t.loadFiles(overlays)
    files,layers,cache,ui,defaults={},overlays or layers or {},{},nil,{}
    t.forLanguageStack(function(v) files[#files+1]=v:name() end)
end
t.loadFiles()
local function choose(value,row)
    if row~=nil and (value==nil or row~='') then return row end
    return value
end
local function overlay(group,lang,file)
    local entry=group[lang]
    if entry then return entry[file] end
end
local function source(file,key,stack,overrides)
    local result
    for _,code in ipairs(stack) do
        result=choose(result,read(code,file,key))
        for _,layer in ipairs(overrides) do
            local values=overlay(layer,code,file)
            if values and type(values[key])=='string' then result=choose(result,fix(values[key])) end
        end
    end
    return result
end
local function lookup(file,key)
    if not key then return nil end
    if ui and file=='UI' then return ui:get(key) end
    local group=cache[file]
    if not group then group={} cache[file]=group end
    if group[key]==nil then
        local value=source(file,key,files,layers)
        if value~=nil then group[key]=value end
    end
    return group[key]
end
function t.getUI()
    if not ui then
        local result=HashMap.new()
        local function add(k) result:put(k,lookup('UI',k)) end
        for _,code in ipairs(files) do
            for _,key in ipairs(keys(code,'UI')) do add(key) end
            for _,layer in ipairs(layers) do
                for key in pairs(overlay(layer,code,'UI') or {}) do add(key) end
            end
        end
        ui=result
    end
    return ui
end
local prefix={UI='UI',Moodles='Moodles',SurvivalGuide='SurvivalGuide',Farming='Farming',
    IGUI='IG_UI',ContextMenu='ContextMenu',GameSound='GameSound',Sandbox='Sandbox',Tooltip='Tooltip',
    Challenge='Challenge',Stash='Stash',RM='Recorded_Media',SurvivorName='SurvivorNames',
    SurvivorSurname='SurvivorNames',Attributes='Attributes',Fluid='Fluids',EC='Entity',RD='RadioData',
    BODYPART='BodyParts',MapLabel='MapLabel',credits='Credits',AEBS='DynamicRadio'}
local function resolve(key,optional)
    local group=prefix[key:match('^([^_]+)_')]
    if key:sub(1,6)=='MakeUp' then group='MakeUp'
    elseif key:sub(1,12)=='Print_Media_' then group='Print_Media'
    elseif key:sub(1,11)=='Print_Text_' then group='Print_Text' end
    local value=group and lookup(group,key)
    if value==nil and optional then return nil end
    return ((value or key):gsub('<br>','\n'):gsub('<BR>','\n'))
end
local function format(s,...)
    if s==nil or not s:find('%',1,true) then return s end
    local args={}
    for i=1,select('#',...) do
        local v=select(i,...)
        if v==nil then args[i]=''
        elseif type(v)=='number' then args[i]=number(v)
        else args[i]=tostring(v) end
    end
    return render(s,args)
end
function t.getText(key,...) return format(resolve(key,false),...) end
function t.getTextOrNull(key,...) return format(resolve(key,true),...) end
function t.getTextMediaEN(key)
    local v=key:sub(1,3)=='RM_' and source('Recorded_Media',key,{'EN'},layers)
    return ((v or key):gsub('<br>','\n'))
end
function t.getDisplayItemName(name)
    return lookup('Items',(name:gsub('[ %-]','_'))) or name
end
local function itemName(file,key)
    assert(key:find('.',1,true),'expected a module-qualified item name')
    local label=lookup(file,key)
    if label then return label end
    if file=='EvolvedRecipeName' and defaults[key] then return defaults[key] end
    local item=getScriptManager():getItem(key)
    return item and item:getDisplayName() or key
end
function t.getItemNameFromFullType(key) return itemName('ItemName',key) end
function t.itemLabel(key) return lookup('ItemName',key) end
function t.getItemEvolvedRecipeName(key) return itemName('EvolvedRecipeName',key) end
function t.setDefaultItemEvolvedRecipeName(key,value)
    if selected==t.getDefaultLanguage() then
        assert(key:find('.',1,true),'expected a module-qualified item name')
        defaults[key]=defaults[key] or value
    end
end
function t.getMoveableDisplayNameOrNull(s)
    return lookup('Moveables',(s:gsub('[ %-]','_'):gsub("'",""):gsub('\\%.','')))
end
function t.getMoveableDisplayName(name)
    if type(name)=='table' then
        local props=name:getProperties()
        if not props then return nil end
        local custom=props:get(IsoPropertyType.CUSTOM_NAME)
        if not custom or custom=='' then return nil end
        local group=props:get(IsoPropertyType.GROUP_NAME)
        name=group and group~='' and group..' '..custom or custom
    end
    return t.getMoveableDisplayNameOrNull(name) or name
end
local function recipe(file,key)
    local label=lookup(file,key)
    return label and label~='' and label or key
end
function t.getRecipeName(k) return recipe('Recipes',k) end
function t.getRecipeGroupName(k) return recipe('RecipeGroups',k) end
function t.getFluidText(k) return lookup('Fluids',k) or k end
function t.getEntityText(k) return lookup('Entity',k) or k end
function t.getMapLabelText(k) return lookup('MapLabel',k) or k end
function t.getAttributeTextOrNull(k) return lookup('Attributes',k) end
function t.getAttributeText(k,optional)
    local v=t.getAttributeTextOrNull(k)
    if not v and not optional then return k end
    return v
end
function t.readMapTranslation(map,dir)
    map:setTitle(lookup(dir,'title') or map:getTitle())
    map:setDescription(lookup(dir,'description') or map:getDescription())
end
function t.readModTranslation(mod)
    local data=mod.translations or layers
    mod:setName(source('Mod','name',files,data) or mod:getName())
    mod:setDescription(source('Mod','description',files,data) or mod:getDescription())
end
Translator=t
getText,getTextOrNull,getTextMediaEN=t.getText,t.getTextOrNull,t.getTextMediaEN
getItemText,getItemNameFromFullType,getRecipeDisplayName=t.getDisplayItemName,t.getItemNameFromFullType,t.getRecipeName
function getTwoLetters(text)
    local cleaned=text:gsub('[^a-zA-Z%s]','')
    local first,second=cleaned:match('^([a-zA-Z]*)%s*([a-zA-Z]*)')
    return ((first~='' and first:sub(1,1) or '-')..(second~='' and second:sub(1,1) or ' ')):upper()
end
function getEvolvedRecipes() return getScriptManager():getAllEvolvedRecipes() end
function getAllVehicles()
    local values=getScriptManager():getAllVehicleScripts()
    local a={}
    for i=0,values:size()-1 do a[#a+1]=values:get(i):getFullName() end
    table.sort(a)
    local out=ArrayList.new()
    for _,v in ipairs(a) do out:add(v) end
    return out
end
function getDebug() return getCore():getDebug() end
function isDebugEnabled() return getCore():getDebug() end
"#;
