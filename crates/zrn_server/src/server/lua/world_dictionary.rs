//! Retain registry metadata separately from the signed item factory. A dictionary
//! entry (especially a removed, modded or historical one) never grants an item.
use super::{ChunkMode,Lua,Table};
use std::{collections::BTreeMap,sync::Arc};
struct Record {
    module:Arc<str>, name:String, flags:u8, origin:Arc<str>, overrides:Vec<Arc<str>>,
}
#[derive(Default)]
struct Records {
    ids:BTreeMap<i16,Record>,
    names:BTreeMap<String,i16>,
}
#[derive(Default)]
struct Names {
    ids:BTreeMap<i32,String>,
    names:BTreeMap<String,i32>,
}
#[derive(Default)]
struct Directory {
    items:Records, entities:Records, objects:Names, sprites:Names,
    modules:Vec<Arc<str>>, mods:Vec<Arc<str>>,
    words:Vec<(i16,String,bool)>, next_word:i16,
    next_info:i16, next_object:u8,
    next_sprite:i32, registers:[BTreeMap<String,Vec<u8>>;2],
}
struct Input<'a>(&'a [u8]);
impl<'a> Input<'a> {
    fn take(&mut self,n:usize)->Option<&'a [u8]> {
        let (a,b)=self.0.split_at_checked(n)?;
        self.0=b;
        Some(a)
    }
    fn int(&mut self)->Option<i32> {Some(i32::from_be_bytes(self.take(4)?.try_into().ok()?))}
    fn size(&mut self,max:usize)->Option<usize> {
        let n=usize::try_from(self.int()?).ok()?;
        (n<=max).then_some(n)
    }
    fn byte(&mut self)->Option<u8> {self.take(1)?.first().copied()}
    fn short(&mut self)->Option<i16> {Some(i16::from_be_bytes(self.take(2)?.try_into().ok()?))}
    fn text(&mut self)->Option<&'a str> {
        let n=usize::try_from(self.short()?).ok()?;
        std::str::from_utf8(self.take(n)?).ok()
    }
    fn strings(&mut self)->Option<Vec<Arc<str>>> {
        (0..self.size(32768)?).map(|_|self.text().map(Arc::<str>::from)).collect()
    }
    fn symbol(&mut self,list:&[Arc<str>])->Option<Arc<str>> {
        let pos=if list.len()>127 {usize::try_from(self.short()?).ok()?} else {self.byte()? as usize};
        list.get(pos).cloned()
    }
    fn entries(&mut self,modules:&[Arc<str>],mods:&[Arc<str>],budget:&mut usize)->Option<Records> {
        let mut records=Records::default();
        let vanilla=Arc::<str>::from("pz-vanilla");
        for _ in 0..self.size(32768)? {
            let id=self.short()?;
            let module=self.symbol(modules)?;
            let name=self.text()?;
            let flags=self.byte()?;
            if id<0 || flags & !63!=0 || flags&48==32 {return None}
            let origin=if flags&1!=0 {self.symbol(mods)?} else {vanilla.clone()};
            let count=if flags&16==0 {0} else if flags&32==0 {1} else {self.byte()? as usize};
            if count>127 {return None}
            *budget=budget.checked_sub(module.len()+name.len()+count*16)?;
            let overrides=(0..count).map(|_|self.symbol(mods)).collect::<Option<Vec<_>>>()?;
            let path=format!("{module}.{name}");
            let row=Record{module,name:name.to_string(),flags,origin,overrides};
            if records.ids.insert(id,row).is_some() || records.names.insert(path,id).is_some() {return None}
        }
        Some(records)
    }
    fn names(&mut self,bytes:bool)->Option<Names> {
        let mut map=Names::default();
        for _ in 0..self.size(if bytes {128} else {262144})? {
            let id=if bytes {i32::from(self.byte()? as i8)} else {self.int()?};
            let key=self.text()?;
            if id<0 || map.ids.insert(id,key.to_owned()).is_some()
                || map.names.insert(key.to_owned(),id).is_some() {return None}
        }
        Some(map)
    }
    fn read_directory(&mut self)->Option<Directory> {
        let len=self.size(64*1024*1024)?;
        if len!=self.0.len() {return None}
        let d=self.read_body()?;
        (self.text()?=="DICTIONARY_PACKET_END" && self.0.is_empty()).then_some(d)
    }
    fn read_body(&mut self)->Option<Directory> {
        if self.int()?!=1 {return None}
        let next_info=self.short()?;
        let next_object=self.byte()?;
        if next_info<0 || next_object>127 {return None}
        let next_sprite=self.int()?;
        let mods=self.strings()?;
        let modules=self.strings()?;
        let mut budget=16*1024*1024;
        let items=self.entries(&modules,&mods,&mut budget)?;
        let entities=self.entries(&modules,&mods,&mut budget)?;
        let objects=self.names(true)?;
        let sprites=self.names(false)?;
        let mut d=Directory{items,entities,objects,sprites,modules,mods,next_info,next_object,next_sprite,..Directory::default()};
        // Each script/string register is independently length framed. Preserve
        // unknown registers in the original packet; never infer their schema.
        for group in 0..2 {
            let mut seen=std::collections::BTreeSet::new();
            for _ in 0..self.size(4096)? {
                let name=self.text()?;
                if !seen.insert(name) {return None}
                let available=self.0.len();
                let size=self.size(available)?;
                let mut r=Input(self.take(size)?);
                d.registers[group].insert(name.to_owned(),r.0.to_vec());
                if group!=0 || name!="Generic" {continue}
                d.next_word=r.short()?;
                let mut ids=std::collections::BTreeSet::new();
                let mut words=std::collections::BTreeSet::new();
                for _ in 0..r.size(usize::try_from(d.next_word).ok()?)? {
                    let flags=r.byte()?;
                    let id=r.short()?;
                    let raw=r.text()?;
                    if flags>3 || id<0 || id>=d.next_word || !ids.insert(id) {return None}
                    let key=if flags&1!=0 {format!("Base.{raw}")} else {raw.to_string()};
                    if !words.insert(key.clone()) {return None}
                    d.words.push((id,key,flags&2!=0));
                }
                if !r.0.is_empty() {return None}
            }
        }
        Some(d)
    }
}
const IMAGE_LIMIT:usize=5*1024*1024;
const SCRIPT_REGISTERS:[&str;3]=["SpriteConfigs","SpriteOverlayConfigs","ContextMenuConfigs"];
// Text is for the private file device. Escape byte controls and quotes
// so a name cannot break out of its field. Never evaluate this output.
fn quoted_name(s:&str)->String {
    let mut text=String::with_capacity(s.len()+2);
    text.push('"');
    for ch in s.chars() {
        match ch {
            '"'|'\\'=>{text.push('\\'); text.push(ch);}
            '\0'..='\x1f'|'\x7f'=>text.push_str(&format!("\\{:03}",ch as u32)),
            _=>text.push(ch),
        }
    }
    text.push('"');
    text
}
const TEXT_LIMIT:usize=12*1024*1024;
fn readable_register(text:&mut String,body:&[u8],script:bool)->Option<()> {
    use std::fmt::Write;
    let mut data=Input(body);
    let next=data.short()?;
    for _ in 0..data.size(usize::try_from(next).ok()?)? {
        let flags=data.byte()?;
        let id=data.short()?;
        let version=if script {Some(i64::from_be_bytes(data.take(8)?.try_into().ok()?))} else {None};
        let raw=data.text()?;
        let key=if flags&1==0 {raw.to_owned()} else {format!("Base.{raw}")};
        write!(text,"\t\t{{\r\n\t\t\tregistryID = {id},\r\n").ok()?;
        if let Some(version)=version {
            write!(text,"\t\t\tname = {},\r\n\t\t\tversion = \"{version}\",\r\n",quoted_name(&key)).ok()?;
        } else {
            write!(text,"\t\t\tstring = {},\r\n",quoted_name(&key)).ok()?;
        }
        write!(text,"\t\t\tisLoaded = {},\r\n\t\t}},\r\n",flags&2!=0).ok()?;
        if text.len()>TEXT_LIMIT {return None}
    }
    data.0.is_empty().then_some(())
}
fn readable_directory(bytes:&[u8])->Option<String> {
    use std::fmt::Write;
    let mut input=Input(bytes);
    let d=input.read_body()?;
    if !input.0.is_empty() {return None}
    let mut text=String::new();
    let heading=|out:&mut String,name:&str| {
        out.push_str(&format!("--[[ ---- {} ---- --]]\r\n{name} = {{\r\n",name.to_ascii_uppercase()));
    };
    for (name,set) in [("items",&d.items),("entities",&d.entities)] {
        heading(&mut text,name);
        for (id,row) in &set.ids {
            let path=quoted_name(&format!("{}.{}",row.module,row.name));
            write!(text,"\t{{\r\n\t\tregistryID = {id},\r\n\t\tfulltype = {path},\r\n\t\tmodID = {},\r\n",
                quoted_name(&row.origin)).ok()?;
            for (key,mask) in [("existsAsVanilla",2),("isModded",1),("obsolete",4),("removed",8)] {
                write!(text,"\t\t{key} = {},\r\n",row.flags&mask!=0).ok()?;
            }
            if row.flags&16!=0 {
                text.push_str("\t\tmodOverrides = { ");
                for (i,key) in row.overrides.iter().enumerate() {
                    if i!=0 {text.push_str(", ")}
                    text.push_str(&quoted_name(key));
                    if text.len()>TEXT_LIMIT {return None}
                }
                text.push_str(" },\r\n");
            }
            text.push_str("\t},\r\n");
            if text.len()>TEXT_LIMIT {return None}
        }
        text.push_str("}\r\n\r\n");
    }
    for (name,set) in [("objects",&d.objects),("sprites",&d.sprites)] {
        heading(&mut text,name);
        for (id,key) in &set.ids {
            write!(text,"\t{id} = {},\r\n",quoted_name(key)).ok()?;
            if text.len()>TEXT_LIMIT {return None}
        }
        text.push_str("}\r\n\r\n");
    }
    for (group,name) in ["strings","scripts"].iter().enumerate() {
        heading(&mut text,name);
        for (key,body) in &d.registers[group] {
            if group==0 && key!="Generic" || group==1 && !SCRIPT_REGISTERS.contains(&key.as_str()) {continue}
            write!(text,"\t{key} = {{\r\n").ok()?;
            readable_register(&mut text,body,group==1)?;
            text.push_str("\t},\r\n");
        }
        text.push_str("}\r\n\r\n");
    }
    (text.len()<=TEXT_LIMIT).then_some(text)
}
fn put_size(out:&mut Vec<u8>,count:usize)->Option<()> {
    out.extend_from_slice(&i32::try_from(count).ok()?.to_be_bytes());
    Some(())
}
fn put_text(out:&mut Vec<u8>,s:&str)->Option<()> {
    if out.len().checked_add(s.len()+2)?>IMAGE_LIMIT {return None}
    out.extend_from_slice(&i16::try_from(s.len()).ok()?.to_be_bytes());
    out.extend_from_slice(s.as_bytes());
    Some(())
}
struct Symbols<'a>(BTreeMap<&'a str,i16>);
impl<'a> Symbols<'a> {
    fn write(out:&mut Vec<u8>,values:&'a [Arc<str>])->Option<Self> {
        put_size(out,values.len())?;
        let mut ids=BTreeMap::new();
        for (i,s) in values.iter().enumerate() {
            put_text(out,s)?;
            if ids.insert(s.as_ref(),i16::try_from(i).ok()?).is_some() {return None}
        }
        Some(Self(ids))
    }
    fn index(&self,out:&mut Vec<u8>,key:&str)->Option<()> {
        let id=*self.0.get(key)?;
        if self.0.len()>127 {out.extend_from_slice(&id.to_be_bytes())}
        else {out.push(u8::try_from(id).ok()?)}
        Some(())
    }
}
impl Records {
    fn write_merged(&self,out:&mut Vec<u8>,overlay:&Records,other:&Records,
                    modules:&Symbols<'_>,mods:&Symbols<'_>)->Option<()> {
        let mut rows:BTreeMap<_,_>=self.ids.iter().map(|(&id,r)|(id,r)).collect();
        for (&id,r) in &overlay.ids {
            let path=format!("{}.{}",r.module,r.name);
            if self.names.get(&path).is_some_and(|&old|old!=id) {return None}
            if let Some(old)=rows.insert(id,r) {
                if old.module!=r.module || old.name!=r.name {return None}
            } else if other.ids.contains_key(&id) { return None }
        }
        put_size(out,rows.len())?;
        for (id,r) in rows {
            out.extend_from_slice(&id.to_be_bytes());
            modules.index(out,&r.module)?;
            put_text(out,&r.name)?;
            out.push(r.flags);
            if r.flags&1!=0 {mods.index(out,&r.origin)?}
            if r.flags&32!=0 {out.push(u8::try_from(r.overrides.len()).ok()?)}
            for v in &r.overrides {mods.index(out,v)?}
        }
        Some(())
    }
}
// Register data can contain independent versioned formats. Only replace
// decoded groups, and require every original id to retain its identity.
fn register_keys(bytes:&[u8],script:bool)->Option<(i16,BTreeMap<i16,String>)> {
    let mut src=Input(bytes);
    let next=src.short()?;
    let mut keys=BTreeMap::new();
    let mut names=std::collections::BTreeSet::new();
    for _ in 0..src.size(usize::try_from(next).ok()?)? {
        let flags=src.byte()?;
        let id=src.short()?;
        if flags>3 || id<0 || id>=next {return None}
        if script {src.take(8)?;}
        let s=src.text()?;
        let key=if flags&1==0 {s.to_owned()} else {format!("Base.{s}")};
        if !names.insert(key.clone()) || keys.insert(id,key).is_some() {return None}
    }
    src.0.is_empty().then_some((next,keys))
}
impl Directory {
    fn encode_overlay(&self,bytes:&[u8])->Option<Vec<u8>> {
        let mut src=Input(bytes);
        let patch=src.read_body()?;
        if !src.0.is_empty() || patch.next_info<self.next_info || patch.next_object<self.next_object
            || !patch.sprites.ids.is_empty() || patch.items.ids.keys().any(|id|patch.entities.ids.contains_key(id)) {
            return None
        }
        let mut out=Vec::new();
        out.extend_from_slice(&1i32.to_be_bytes());
        out.extend_from_slice(&patch.next_info.to_be_bytes());
        out.push(patch.next_object);
        out.extend_from_slice(&self.next_sprite.to_be_bytes());
        let mods=Symbols::write(&mut out,&patch.mods)?;
        let modules=Symbols::write(&mut out,&patch.modules)?;
        self.items.write_merged(&mut out,&patch.items,&self.entities,&modules,&mods)?;
        self.entities.write_merged(&mut out,&patch.entities,&self.items,&modules,&mods)?;
        put_size(&mut out,self.objects.ids.len()+patch.objects.ids.len())?;
        for (&id,name) in &patch.objects.ids {
            if id>=i32::from(patch.next_object) || self.objects.ids.contains_key(&id)
                || self.objects.names.contains_key(name) {return None}
        }
        for (&id,name) in self.objects.ids.iter().chain(&patch.objects.ids) {
            out.push(u8::try_from(id).ok()?);
            put_text(&mut out,name)?;
        }
        put_size(&mut out,self.sprites.ids.len())?;
        for (id,name) in &self.sprites.ids {
            out.extend_from_slice(&id.to_be_bytes());
            put_text(&mut out,name)?;
        }
        for (index,group) in self.registers.iter().enumerate() {
            let mut merged:BTreeMap<_,_>=group.iter().collect();
            for (name,body) in &patch.registers[index] {
                if index==0 && name!="Generic" || index==1 && !SCRIPT_REGISTERS.contains(&name.as_str()) {
                    return None
                }
                let (next,keys)=register_keys(body,index==1)?;
                if let Some(old)=merged.insert(name,body) {
                    let (limit,before)=register_keys(old,index==1)?;
                    if limit>next || before.iter().any(|(id,s)|keys.get(id)!=Some(s)) {return None}
                }
            }
            if merged.len()>4096 {return None}
            put_size(&mut out,merged.len())?;
            for (name,body) in merged {
                put_text(&mut out,name)?;
                put_size(&mut out,body.len())?;
                if body.len()+out.len()>IMAGE_LIMIT {return None}
                out.extend_from_slice(body);
            }
        }
        (out.len()<=IMAGE_LIMIT).then_some(out)
    }
    fn lookup(&self,lua:&Lua,entity:bool,id:Option<i16>,path:Option<String>)->mlua::Result<Option<Table>> {
        let records=if entity {&self.entities} else {&self.items};
        let Some(id)=id.or_else(||records.names.get(path.as_deref()?).copied()) else {return Ok(None)};
        let Some(row)=records.ids.get(&id) else {return Ok(None)};
        let v=lua.create_table_with_capacity(6,0)?;
        v.raw_set(1,id)?;
        v.raw_set(2,row.module.as_ref())?;
        v.raw_set(3,row.name.as_str())?;
        v.raw_set(4,row.flags)?;
        v.raw_set(5,row.origin.as_ref())?;
        if row.flags&16!=0 {v.raw_set(6,lua.create_sequence_from(row.overrides.iter().map(|s|s.as_ref()))?)?;}
        Ok(Some(v))
    }
}
pub(super) fn install(lua:&Lua,api:&Table,packet:&[u8])->mlua::Result<()> {
    // Older minimal preparations have only a signed item subset. A partial
    // directory is never published; those bindings keep their original lookup.
    let directory=Input(packet).read_directory();
    let complete=directory.is_some();
    let d=Arc::new(directory.unwrap_or_default());
    let lookup=d.clone();
    let rows=lua.create_function(move |l,(entity,id,path):(bool,Option<i16>,Option<String>)|
        lookup.lookup(l,entity,id,path))?;
    let names=d.clone();
    let name=lua.create_function(move |_,(sprite,id):(bool,i32)|{
        let map=if sprite {&names.sprites} else {&names.objects};
        Ok(map.ids.get(&id).cloned())
    })?;
    let ids=d.clone();
    let id=lua.create_function(move |_,(sprite,key):(bool,String)|{
        let map=if sprite {&ids.sprites} else {&ids.objects};
        Ok(map.names.get(&key).copied())
    })?;
    let meta=lua.create_table()?;
    meta.raw_set("next",d.next_word)?;
    meta.raw_set("nextInfo",d.next_info)?;
    meta.raw_set("nextObject",d.next_object)?;
    if complete {
        let seeds=lua.create_table()?;
        for name in SCRIPT_REGISTERS {
            if let Some(body)=d.registers[1].get(name) {
                if body.len()>1048572 || register_keys(body,true).is_none() {
                    seeds.raw_set(name,false)?;
                } else {
                    let mut frame=(body.len() as i32).to_be_bytes().to_vec();
                    frame.extend_from_slice(body);
                    seeds.raw_set(name,lua.create_string(&frame)?)?;
                }
            }
        }
        meta.raw_set("scripts",seeds)?;
        let directory=d.clone();
        meta.raw_set("encode",lua.create_function(move |l,bytes:mlua::String|{
            let view=bytes.as_bytes();
            if view.len()>1048576 {return Ok((None,None))}
            let Some(image)=directory.encode_overlay(&view) else {return Ok((None,None))};
            let Some(readable)=readable_directory(&image) else {return Ok((None,None))};
            Ok((Some(l.create_string(&image)?),Some(l.create_string(readable.as_bytes())?)))
        })?)?;
    }
    meta.raw_set("mods",lua.create_sequence_from(d.mods.iter().map(|s|s.as_ref()))?)?;
    meta.raw_set("modules",lua.create_sequence_from(d.modules.iter().map(|s|s.as_ref()))?)?;
    for (i,(id,word,active)) in d.words.iter().enumerate() {
        let row=lua.create_table_with_capacity(3,0)?;
        row.raw_set(1,*id)?;
        row.raw_set(2,word.as_str())?;
        row.raw_set(3,*active)?;
        meta.raw_set(i+1,row)?;
    }
    lua.load(LOOKUP).set_mode(ChunkMode::Text).call::<()>((api,rows,name,id,meta.clone()))?;
    let length=lua.create_function(|_,word:String|Ok(word.encode_utf16().count()))?;
    lua.load(STRINGS).set_mode(ChunkMode::Text).call::<()>((meta,length,api))
}
const LOOKUP:&str=r#"
local api,find,nameById,idByName,meta=...
local W=WorldDictionary
local knownType,knownId=W.getItemTypeFromID,W.getItemRegistryID
local knownEntry=W.getItemInfoFromID
local info={}
local mt={__index=info,__metatable=false}
local function new(entity)
    return setmetatable({entity=entity,registryId=0,modded=false,vanilla=false,
        removed=false,obsolete=false,loaded=false},mt)
end
ItemInfo.new=function() return new(false) end
EntityInfo={new=function() return new(true) end}
function info:getInfoType() return self.entity and 'entity' or 'item' end
function info:getName() return self.name end
function info:getFullType() return self.fullType end
function info:getRegistryID() return self.registryId end
function info:isExistsAsVanilla() return self.vanilla end
function info:isModded() return self.modded end
function info:getModID() return self.modId end
function info:isObsolete() return self.obsolete end
function info:isRemoved() return self.removed end
function info:isLoaded() return self.loaded end
function info:getGameEntityScript() return self.entityScript end
function info:getModOverrides() return self.modOverrides end
function info:getScriptItem() return self.scriptItem end
function info:isValid() return self.loaded and not self.obsolete and not self.removed end
function info:copyFrom(source)
    self.name,self.itemName,self.moduleName=source.name,source.itemName,source.moduleName
    self.fullType,self.registryId=source.fullType,source.registryId
    self.vanilla,self.modded,self.modId=source.vanilla,source.modded,source.modId
    self.obsolete,self.removed,self.loaded=source.obsolete,source.removed,source.loaded
    self.modOverrides=source.modOverrides and ArrayList.new(source.modOverrides) or nil
    self.entityScript=source.entityScript
end
function info:copy()
    local d=new(self.entity)
    d:copyFrom(self)
    d.scriptItem=self.scriptItem
    return d
end
local function entry(entity,row)
    local value=new(entity)
    value.registryId,value.moduleName,value.name,value.itemName=row[1],row[2],row[3],row[3]
    value.fullType=row[2]..'.'..row[3]
    value.modId,value.modded,value.vanilla=row[5],row[4]%2==1,row[4]%4>=2
    value.obsolete,value.removed=row[4]%8>=4,row[4]%16>=8
    if row[6] then
        value.modOverrides=ArrayList.new()
        for _,id in ipairs(row[6]) do value.modOverrides:add(id) end
    end
    return value
end
local items,entities={},{}
local function record(entity,key)
    local id,path
    if type(key)=='number' then id=(math.modf(key)+32768)%65536-32768
    elseif type(key)=='string' then path=key
    else return nil end
    local cache=entity and entities or items
    local value=cache[id or path]
    if not value then
        local row=find(entity,id,path)
        if not row and not entity then
            local k=id or knownId(path)
            local label=knownType(k)
            if label then row={k,'Base',label:sub(6),2,'pz-vanilla'} end
        end
        if not row then return nil end
        value=entry(entity,row)
        cache[row[1]],cache[value.fullType]=value,value
    end
    if not value.loaded then
        if entity then
            local scripts=getScriptManager()
            if scripts.getGameEntityScript then value.entityScript=scripts:getGameEntityScript(value.fullType) end
            value.loaded=value.entityScript~=nil
        else
            local signed=knownEntry(value.registryId)
            if signed and signed.fullType==value.fullType then
                value.scriptItem=signed:getScriptItem()
                value.loaded=value.scriptItem~=nil
            end
        end
    end
    return value
end
-- Only local script records enter these overlays. The signed directory and
-- the native item factory remain immutable across script reloads.
local overlay={{},{}}
local objectIds,objectNames={},{}
local nextId,nextObject=meta.nextInfo,meta.nextObject
local function getRecord(entity,key)
    return overlay[entity and 2 or 1][key] or record(entity,key)
end
function api.stageLoadedDirectory(itemRows,entityRows,objects,selected)
    local after={{},{}}
    local cursor,number=nextId,nextObject
    local changes,assignments={},{}
    local logger=WorldDictionaryLogger
    local function report(event) changes[#changes+1]=event end
    local function parseInfoLoadList(entity,rows)
        local n=entity and 2 or 1
        local old,target=overlay[n],after[n]
        local touched=selected==nil or selected:contains(entity and ScriptType.Entity or ScriptType.Item)
        if not touched then after[n]=old return end
        for _,incoming in ipairs(rows) do
            local key=incoming.fullType
            local previous=getRecord(entity,key)
            local v
            if previous then
                v=previous:copy()
                if v.removed and not incoming.obsolete then
                    v.removed=false
                    report(logger.Log.ReinstateItem.new(v:copy()))
                end
                if v.modId~=incoming.modId then
                    local origin=v.modId
                    v.modId,v.modded=incoming.modId,incoming.modded
                    report(logger.Log.ModIDChangedItem.new(v:copy(),origin,v.modId))
                end
                if incoming.obsolete and not (v.removed and v.obsolete) then
                    v.obsolete,v.removed=true,true
                    report(logger.Log.ObsoleteItem.new(v:copy()))
                end
            elseif not incoming.obsolete then
                -- Minimal signed subsets may have older ids outside the header.
                while cursor<32767 and (knownType(cursor) or find(false,cursor,nil)
                    or find(true,cursor,nil)) do cursor=cursor+1 end
                assert(cursor<32767,'dictionary registry full')
                v=incoming:copy()
                v.registryId,v.loaded=cursor,true
                cursor=cursor+1
                report(logger.Log.RegisterItem.new(v:copy()))
            end
            if v then
                v.entityScript,v.scriptItem=incoming.entityScript,incoming.scriptItem
                v.loaded=true
                target[key],target[v.registryId]=v,v
                assignments[#assignments+1]={incoming,v.registryId}
            end
        end
        -- A selective reload must never retire another collection or an
        -- entry which lives exclusively in the host's signed directory.
        for id,last in pairs(old) do
            if type(id)=='number' and not target[id] then
                local v=last:copy()
                v.removed,v.loaded,v.entityScript,v.scriptItem=true,false,nil,nil
                if not last.removed then report(logger.Log.RemovedItem.new(v:copy(),false)) end
                target[id],target[v.fullType]=v,v
            end
        end
    end
    parseInfoLoadList(false,itemRows)
    parseInfoLoadList(true,entityRows)
    local add={}
    for i=0,objects:size()-1 do
        local name=objects:get(i)
        if not objectIds[name] and not idByName(false,name) and not add[name] then
            while number<127 and nameById(false,number) do number=number+1 end
            if number>=127 then
                assert(not Core.debug,'object name registry full')
                report('Object name registry full')
                break
            end
            add[name]=number
            report(logger.Log.RegisterObject.new(name,number))
            number=number+1
        end
    end
    local function serialize(writeStrings,writeScripts)
        local out=api.itemBuffer()
        out:putInt(1):putShort(cursor):put(number):putInt(0)
        local modules,mods=ArrayList.new(),ArrayList.new()
        local function include(list,key)
            if key and not list:contains(key) then list:add(key) end
        end
        for _,k in ipairs(meta.mods) do include(mods,k) end
        for _,k in ipairs(meta.modules) do include(modules,k) end
        local ordered={{},{}}
        for i,set in ipairs(after) do
            for id,v in pairs(set) do
                if type(id)=='number' then ordered[i][#ordered[i]+1]=id end
            end
            table.sort(ordered[i])
            for _,id in ipairs(ordered[i]) do
                local v=set[id]
                assert(v.registryId==id and v.fullType==v.moduleName..'.'..v.name,'changed dictionary identity')
                include(modules,v.moduleName)
                include(mods,v.modId)
                if v.modOverrides then
                    for j=0,v.modOverrides:size()-1 do include(mods,v.modOverrides:get(j)) end
                end
            end
        end
        for _,list in ipairs({mods,modules}) do
            out:putInt(list:size())
            for i=0,list:size()-1 do GameWindow.WriteString(out,list:get(i)) end
        end
        for i,ids in ipairs(ordered) do
            out:putInt(#ids)
            for _,id in ipairs(ids) do info.save(after[i][id],out,mods,modules) end
        end
        local keys,n={},0
        for id,k in pairs(objectNames) do keys[id]=k n=n+1 end
        for k,id in pairs(add) do keys[id]=k n=n+1 end
        out:putInt(n)
        for id=0,number-1 do
            if keys[id] then out:put(id) GameWindow.WriteString(out,keys[id]) end
        end
        out:putInt(0)
        writeStrings(out)
        writeScripts(out)
        local bytes=api.deviceBytes(out:array(),out:position())
        local image,readable=meta.encode(bytes)
        assert(image and readable,'invalid dictionary image or identity change')
        return image,readable
    end
    local function publish()
        for _,pair in ipairs(assignments) do
            local incoming,id=pair[1],pair[2]
            local script=incoming.entityScript
            incoming.registryId,incoming.loaded=id,true
            if script and script.getRegistry_id and script.setRegistry_id and script:getRegistry_id()==-1 then
                script:setRegistry_id(id)
            end
        end
        for key,id in pairs(add) do objectIds[key],objectNames[id]=id,key end
        nextId,nextObject,overlay=cursor,number,after
        for _,change in ipairs(changes) do logger.log(change) end
    end
    return publish,serialize
end
local function bind(kind,entity)
    local function read(k) return getRecord(entity,k) end
    W['get'..kind..'InfoFromType']=read
    W['get'..kind..'InfoFromID']=read
    W['get'..kind..'RegistryID']=function(k)
        local v=read(k)
        return v and v.registryId or -1
    end
    W['get'..kind..'TypeFromID']=function(k)
        local v=read(k)
        if v then return v.fullType end
    end
    W['get'..kind..'TypeDebugString']=function(k)
        local v=read(k)
        return v and v.fullType or 'Unknown'
    end
    W['get'..kind..'ModID']=function(k)
        local v=read(k)
        if v then return v.modId end
    end
end
bind('Item',false)
bind('Entity',true)
function W.getModNameFromID(id)
    if id=='pz-vanilla' then return 'Project Zomboid' end
    local mod=getModInfoByID and getModInfoByID(id)
    return mod and mod:getName() or 'Unknown mod'
end
function W.getObjectNameFromID(id)
    if id and id>=0 then return objectNames[id] or nameById(false,id) end
end
function W.getIdForObjectName(k) return k and (objectIds[k] or idByName(false,k)) or -1 end
function W.getSpriteNameFromID(id)
    if not id or id<0 then return nil end
    local text=nameById(true,id)
    if text then return text end
    local sprite=getSpriteManager():getSprite(id)
    if sprite then return sprite:getName() end
end
function W.getIdForSpriteName(k)
    if k then
        local id=idByName(true,k)
        if id then return id end
        local sprite=getSpriteManager():getNamedMap():get(k)
        if sprite and sprite.id and sprite.id>=0 and sprite.id~=20000000 and sprite:getName()==k then return sprite.id end
    end
    return -1
end
local function collect(dest,keys,clear)
    if clear then dest:clear() end
    for _,v in ipairs(keys) do if not dest:contains(v) then dest:add(v) end end
end
local function collectOverlay(dest,field)
    for _,set in ipairs(overlay) do
        for k,v in pairs(set) do
            if type(k)=='number' then
                if v[field] and not dest:contains(v[field]) then dest:add(v[field]) end
                if field=='modId' and v.modOverrides then
                    for i=0,v.modOverrides:size()-1 do
                        local mod=v.modOverrides:get(i)
                        if not dest:contains(mod) then dest:add(mod) end
                    end
                end
            end
        end
    end
end
function W.getModuleList(dest)
    collect(dest,meta.modules,false)
    collectOverlay(dest,'moduleName')
end
function W.getDictionaryMods(dest)
    collect(dest,meta.mods,true)
    collectOverlay(dest,'modId')
end
local function writeIndex(out,values,key)
    local i=values:indexOf(key)
    assert(i>=0 and i<32768,'missing dictionary symbol')
    if values:size()>127 then out:putShort(i) else out:put(i) end
end
function info:save(out,mods,modules)
    local n=self.modOverrides and self.modOverrides:size() or 0
    assert(n<=127,'too many dictionary overrides')
    local flags=(self.modded and 1 or 0)+(self.vanilla and 2 or 0)+(self.obsolete and 4 or 0)
        +(self.removed and 8 or 0)+(n>0 and 16 or 0)+(n>1 and 32 or 0)
    out:putShort(self.registryId)
    writeIndex(out,modules,self.moduleName)
    GameWindow.WriteString(out,self.name)
    out:put(flags)
    if self.modded then writeIndex(out,mods,self.modId) end
    if n>1 then out:put(n) end
    for i=0,n-1 do writeIndex(out,mods,self.modOverrides:get(i)) end
end
local function readIndex(b,list)
    local i=list:size()>127 and b:getShort() or b:get()
    assert(i>=0 and i<list:size(),'invalid dictionary symbol')
    return list:get(i)
end
function info:load(input,version,mods,modules)
    local b=api.bufferCursor(input)
    local row={b:getShort(),readIndex(b,modules),GameWindow.ReadString(b),b:get(),'pz-vanilla'}
    local flags=row[4]
    assert(row[1]>=0 and flags>=0 and flags<64 and (flags<32 or flags>=48),'invalid info header')
    if flags%2==1 then row[5]=readIndex(b,mods) end
    if flags%32>=16 then
        local n=flags>=32 and b:get() or 1
        assert(n>=1,'invalid override count')
        row[6]={}
        for i=1,n do row[6][i]=readIndex(b,mods) end
    end
    self:copyFrom(entry(self.entity,row))
    self.scriptItem=nil
    input:position(b:position())
end
local function describe(v)
    return {'registryID = '..v.registryId,'fulltype = "'..tostring(v.fullType)..'"',
        'modID = "'..tostring(v.modId)..'"','existsAsVanilla = '..tostring(v.vanilla),
        'isModded = '..tostring(v.modded),'obsolete = '..tostring(v.obsolete),'removed = '..tostring(v.removed)}
end
function info:ToString()
    return 'TYPE = '..self:getInfoType()..','..table.concat(describe(self),',')..',modOverrides = '..
        (self.modOverrides and self.modOverrides:size() or 0)
end
function info:DebugPrint() DebugLog.log(self:GetDebugString()) end
function info:saveAsText(writer,pad)
    for _,line in ipairs(describe(self)) do writer:write(pad..line..',\r\n') end
    if self.modOverrides then
        local list={}
        for i=0,self.modOverrides:size()-1 do list[#list+1]=string.format('%q',self.modOverrides:get(i)) end
        writer:write(pad..'modOverrides = { '..table.concat(list,', ')..' },\r\n')
    end
end
local function debugRecord(entity,key)
    local kind=entity and 'entity' or 'item'
    local id
    if type(key)=='table' then
        if entity and key.getGameEntityType and not key.getFullName then
            if Core.debug then error('No script dictionary entry for a live entity') end
            return
        end
        local script=not entity and key.getScriptItem and key:getScriptItem() or key
        id=script.getRegistry_id and script:getRegistry_id() or nil
        key=script.getFullName and script:getFullName() or script.getFullType and script:getFullType() or nil
    end
    local result=getRecord(entity,key)
    if not result and id and id>=0 then result=getRecord(entity,id) end
    if result then result:DebugPrint() return end
    local label=type(key)=='number' and ' id: ' or ': '
    DebugLog.log('WorldDictionary: Cannot debug print '..kind..label..tostring(key or 'unknown'))
end
function W.DebugPrintEntity(key) debugRecord(true,key) end
function W.DebugPrintItem(key) debugRecord(false,key) end
function info:GetDebugString()
    local n=self.modOverrides and self.modOverrides:size() or 0
    local s='=== Dictionary '..self:getInfoType()..' Debug Print ===\n'..table.concat(describe(self),',\n')
        ..',\nisModdedOverride = '..n..',\n'
    if self.modOverrides then
        local list={}
        for i=0,n-1 do list[i+1]='"'..self.modOverrides:get(i)..'"' end
        s=s..'modOverrides = { '..(self.vanilla and 'PZ-Vanilla, ' or '')..table.concat(list,', ')..' },\n'
    end
    return s..'-----------------------------------\n'
end
"#;
const STRINGS:&str=r#"
local seeds,length,api=...
local w=WorldDictionary
local byName,registers={},{}
local current=false
local info,reg={},{}
local infoMT,regMT={__index=info,__metatable=false},{__index=reg,__metatable=false}
local function value(id,s,active) return setmetatable({id=id,text=s,active=active},infoMT) end
DictionaryStringInfo={new=function() return value(0,nil,false) end}
function info:getString() return self.text end
function info:getRegistryID() return self.id end
function info:isLoaded() return self.active end
function info:copy() return value(self.id,self.text,self.active) end
function info:save(out)
    local base=#self.text>5 and self.text:sub(1,5)=='Base.'
    out:put((base and 1 or 0)+(self.active and 2 or 0))
    out:putShort(self.id)
    GameWindow.WriteString(out,base and self.text:sub(6) or self.text)
end
function info:load(input,version)
    local flags,id,s=input:get(),input:getShort(),GameWindow.ReadString(input)
    assert(flags>=0 and flags<=3 and id>=0 and s~=nil,'invalid string registry entry')
    self.id,self.text,self.active=id,flags%2==1 and ('Base.'..s) or s,flags>=2
end
local function add(row,v)
    assert(not row.ids[v.id] and not row.names[v.text],'duplicate string identity')
    row.ids[v.id],row.names[v.text],row.entries[#row.entries+1]=v,v,v
end
local function empty()
    return {ids={},names={},entries={},next=0}
end
function reg:reset() self.store=empty() self:onStartScriptLoading() end
function reg:onStartScriptLoading() self.waiting,self.sequence={},{} end
local function create(maxLen,name)
    assert(type(name)=='string' and #name>0)
    local v=setmetatable({maxLen=maxLen,name=name},regMT)
    v:reset()
    return v
end
local function install(v)
    assert(not byName[v.name],'duplicate string register')
    registers[#registers+1],byName[v.name]=v,v
    return v
end
local d={StringRegister={new=create},Generic=install(create(64,'Generic'))}
StringDictionary=d
d.Generic.store.next=seeds.next
for _,row in ipairs(seeds) do add(d.Generic.store,value(row[1],row[2],row[3])) end
function reg:getInfoForName(s) return self.store.names[s] end
function reg:getInfoForID(id) return self.store.ids[id] end
function reg:getIdFor(s) local v=self.store.names[s] return v and v.id or -1 end
function reg:get(id) local v=self.store.ids[id] if v then return v.text end end
function reg:canRegister(s) return type(s)=='string' and length(s)<self.maxLen end
function reg:isRegistered(s)
    if current then return self.waiting[s]~=nil end
    local v=self.store.names[s]
    return v~=nil and v.active
end
function reg:register(s)
    if current and self:canRegister(s) and not self.waiting[s] then
        self.waiting[s]=true
        self.sequence[#self.sequence+1]=s
    end
end
local function pending(r)
    local needed=0
    for _,s in ipairs(r.sequence) do if not r.store.names[s] then needed=needed+1 end end
    assert(r.store.next+needed<=32767,'string registry full')
end
function reg:parseLoadList()
    pending(self)
    for _,s in ipairs(self.sequence) do
        local stored=self.store.names[s]
        if stored then stored.active=true
        else
            add(self.store,value(self.store.next,s,true))
            local logger=WorldDictionaryLogger
            logger.log(logger.Log.RegisterString.new(self.name,s,self.store.next,true))
            self.store.next=self.store.next+1
        end
    end
end
function reg:saveString(out,s)
    local id=self:getIdFor(s)
    if id>=0 then out:put(1) out:putShort(id)
    else out:put(0) GameWindow.WriteString(out,s) end
end
function reg:loadString(input,version)
    if input:get()~=0 then return self:get(input:getShort()) end
    return GameWindow.ReadString(input)
end
function reg:save(out)
    local b=ByteBlock.Start(out,ByteBlock.Mode.Save)
    out:putShort(self.store.next)
    out:putInt(#self.store.entries)
    for _,v in ipairs(self.store.entries) do v:save(out) end
    ByteBlock.End(out,b)
end
local function decode(input,version)
    local block=ByteBlock.Start(input,ByteBlock.Mode.Load)
    local store=empty()
    store.next=input:getShort()
    local n=input:getInt()
    assert(n>=0 and n<=store.next and 6+n*5<=block:length(),'invalid string register size')
    for i=1,n do
        local v=DictionaryStringInfo.new()
        v:load(input,version)
        assert(v.id<store.next,'invalid string id')
        add(store,v)
    end
    ByteBlock.End(input,block)
    return store
end
function reg:load(input,version) self.store=decode(input,version) end
function d.StringRegister.loadEmpty(input,version)
    local block=ByteBlock.Start(input,ByteBlock.Mode.Load)
    block:safelyForceSkipOnEnd(true)
    ByteBlock.End(input,block)
end
function d.StartScriptLoading() for _,r in ipairs(registers) do r:onStartScriptLoading() end end
function d.reset() for _,r in ipairs(registers) do r:reset() end end
function d.parseRegisters()
    for _,r in ipairs(registers) do pending(r) end
    for _,r in ipairs(registers) do r:parseLoadList() end
end
function d.saveToByteBuffer(out)
    out:putInt(#registers)
    for _,r in ipairs(registers) do GameWindow.WriteString(out,r.name) r:save(out) end
end
function d.loadFromByteBuffer(input,version)
    local n=input:getInt()
    assert(n>=0 and n<=input:remaining()/6,'invalid register count')
    local changes,seen={},{}
    for i=1,n do
        local name=GameWindow.ReadString(input)
        assert(name and not seen[name],'duplicate register')
        seen[name]=true
        local r=byName[name]
        if r then changes[r]=decode(input,version)
        else d.StringRegister.loadEmpty(input,version) end
    end
    for r,nextStore in pairs(changes) do r.store=nextStore end
end
local items,entities=HashMap.new(),HashMap.new()
local itemRows,entityRows={},{}
local staged=false
function w.getItemLoadList() return items end
function w.getEntityLoadList() return entities end
function w.isAllowScriptItemLoading() return current end
function w.StartScriptLoading()
    staged=true
    itemRows,entityRows={},{}
    WorldDictionaryLogger.startLogging()
    current=true
    items:clear()
    entities:clear()
    ScriptsDictionary.StartScriptLoading()
    d.StartScriptLoading()
end
local function load(script,isItem)
    if not current then return end
    local list=isItem and items or entities
    local name=script:getFullName()
    if not name then return end
    local row=list:get(name)
    if not row then
        row=isItem and ItemInfo.new() or EntityInfo.new()
        row.name,row.moduleName,row.fullType=script:getName(),script:getModuleName(),name
        row.itemName=row.name
        local queue=isItem and itemRows or entityRows
        queue[#queue+1]=row
        list:put(name,row)
    end
    local mod=script:getModID() or 'pz-vanilla'
    if row.modId and row.modId~=mod then
        row.modOverrides=row.modOverrides or ArrayList.new()
        if not row.modOverrides:contains(row.modId) then row.modOverrides:add(row.modId) end
    end
    row.modded,row.modId=mod~='pz-vanilla',mod
    row.vanilla=row.vanilla or not row.modded
    row.obsolete=script.getObsolete and script:getObsolete()==true or false
    row.entityScript=script
    if isItem then row.scriptItem=script end
end
function w.onLoadItem(script) load(script,true) end
function w.onLoadEntity(script) load(script,script.getItemType~=nil) end
function w.ScriptsLoaded() current=false end
local function collectObjectNames()
    local names,buffer=ArrayList.new(),ArrayList.new()
    local regions=ErosionRegions.regions
    for i=0,regions:size()-1 do
        local categories=regions:get(i).categories
        for j=0,categories:size()-1 do
            buffer:clear()
            categories:get(j):getObjectNames(buffer)
            for k=0,buffer:size()-1 do
                local name=buffer:get(k)
                if not names:contains(name) then names:add(name) end
            end
        end
    end
    return names
end
local function collectStrings()
    local layouts=XuiManager.GetAllLayouts()
    for i=0,layouts:size()-1 do
        local name=layouts:get(i):getXuiLayoutName()
        if name~=nil then d.Generic:register(name) end
    end
end
local function writeStrings(out)
    out:putInt(#registers)
    for _,r in ipairs(registers) do
        GameWindow.WriteString(out,r.name)
        local block=ByteBlock.Start(out,ByteBlock.Mode.Save)
        local count=0
        for _,s in ipairs(r.sequence) do
            if not r.store.names[s] then count=count+1 end
        end
        out:putShort(r.store.next+count):putInt(#r.store.entries+count)
        for _,entry in ipairs(r.store.entries) do
            local active=entry.active or r.waiting[entry.text]~=nil
            info.save(value(entry.id,entry.text,active),out)
        end
        local nextId=r.store.next
        for _,s in ipairs(r.sequence) do
            if not r.store.names[s] then
                info.save(value(nextId,s,true),out)
                nextId=nextId+1
            end
        end
        ByteBlock.End(out,block)
    end
end
local saved,savedText,loading
local function reloadDirectory(selected,save)
    current=true
    collectStrings()
    current=false
    local publish,serialize=api.stageLoadedDirectory(itemRows,entityRows,collectObjectNames(),selected)
    for _,r in ipairs(registers) do pending(r) end
    local commit,writeScripts=api.stageScriptRegisters(seeds.scripts)
    if save then
        local image,readable=serialize(writeStrings,writeScripts)
        save(image,readable)
        saved,savedText=image,readable
    end
    commit()
    seeds.scripts=nil
    d.parseRegisters()
    publish()
end
function w.init(selected)
    if not staged or current then return end
    assert(not loading,'recursive dictionary reload')
    local save,finish,failed
    if seeds.encode and not (getCore().isNoSave and getCore():isNoSave()) then
        save,finish,failed=api.dictionaryFiles(saved,savedText)
    end
    loading=true
    local ok,err=api.protectedCall(reloadDirectory,selected,save)
    current,loading=false,false
    if not ok then
        if failed then failed() finish() end
        error(err)
    end
    if finish then finish() end
    staged=false
    items:clear()
    entities:clear()
    itemRows,entityRows={},{}
end
"#;
