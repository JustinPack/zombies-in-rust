use super::{Lua,Table,ChunkMode,climate::WeatherRandom};

// Matcher.find() advances through the original string, but replaceFirst()
// always operates on the latest output, including fields just inserted.
fn next_field(text:&str)->Option<(usize,usize)> {
    let mut index=0;
    while let Some(left)=text[index..].find("${") {
        let start=index+left;
        index=start+2;
        let len=text[index..].find('}')?;
        if len>0 {return Some((start,index+len+1))}
        index+=1;
    }
    None
}
fn template_keys(lua:&Lua,text:String)->mlua::Result<Table> {
    let mut source=text.as_str();
    let keys=lua.create_table()?;
    let mut n=0;
    while let Some((start,end))=next_field(source) {
        n+=1;
        if n>4096 {return Err(mlua::Error::runtime("too many template fields"))}
        keys.raw_set(n,source[start+2..end-1].trim_matches(|c:char|c<=' ').to_lowercase())?;
        source=&source[end..];
    }
    Ok(keys)
}
fn replace_template_field(_: &Lua,(text,value):(String,String))->mlua::Result<Option<String>> {
    let Some((left,right))=next_field(&text) else {return Ok(Some(text))};
    let mut out=String::with_capacity(text.len());
    out.push_str(&text[..left]);
    let mut iter=value.chars().peekable();
    while let Some(c)=iter.next() {
        match c {
            '\\'=>if let Some(ch)=iter.next(){out.push(ch)}else{return Ok(None)},
            '$'=>{
                let mut group=match iter.next() {
                    Some('0')=>0,
                    Some('1')=>1,
                    _=>return Ok(None),
                };
                while group==0 {
                    match iter.peek() {
                        Some('0')=>{iter.next();}
                        Some('1')=>{group=1;iter.next();}
                        _=>break,
                    }
                }
                out.push_str(if group==0 {&text[left..right]} else {&text[left+2..right-1]});
            }
            _=>out.push(c),
        }
        if out.len()+text.len()-right>1_048_576 {return Ok(None)}
    }
    out.push_str(&text[right..]);
    Ok(Some(out))
}
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let mut rng=WeatherRandom::seeded(4_397_238);
    let draw=lua.create_function_mut(move |_,bound:Option<u32>| {
        match bound {
            Some(n) if n>0 && n<=i32::MAX as u32=>Ok(f64::from(rng.next_int(n))),
            None=>Ok(f64::from(rng.next_float())),
            _=>Err(mlua::Error::runtime("invalid template random bound")),
        }
    })?;
    let lower=lua.create_function(|_,s:String|Ok(s.to_lowercase()))?;
    let float=lua.create_function(|_,n:f32|Ok(n))?;
    lua.load(TEMPLATES).set_mode(ChunkMode::Text).call::<()>((api.clone(),draw,lower,float,
        lua.create_function(template_keys)?,lua.create_function(replace_template_field)?))
}
const TEMPLATES:&str=r#"
local api,draw,lower,float,fields,replace=...
local text,build,provider,luaProvider,single,list={},{},{},{},{},{}
TemplateText,TemplateTextBuilder,ReplaceProvider,ReplaceProviderLua,ReplaceSingle,ReplaceList=text,build,provider,luaProvider,single,list
local function instance(methods,init)
    return setmetatable(init or {},{__index=methods,__metatable=false})
end
local function normalize(key)
    return (lower(key):gsub('^[%z\1-\32]+',''):gsub('[%z\1-\32]+$',''))
end
function text.RandNext(a,b,asFloat)
    local fractional=asFloat or a%1~=0 or b~=nil and b%1~=0
    if not b then
        if fractional then return float(draw()*float(a)) end
        assert(a>0 and a<=2147483647,'invalid template random bound')
        return draw(a)
    end
    if fractional then a,b=float(a),float(b) end
    if a==b then return a end
    -- Preserve the pinned reversed-bound assignment. Both endpoints
    -- become the smaller one. The integer path then has an empty range.
    if a>b then a=b end
    if fractional then return float(a+float(draw()*float(b-a))) end
    assert(b-a>0 and b-a<=2147483647,'invalid template random range')
    return a+draw(b-a)
end
function single.new(value) return instance(single,{value=value or ''}) end
function single:getValue() return self.value end
function single:setValue(value) self.value=value end
function single:getString() return self.value end
function list.new(values) return instance(list,{replacements=values or ArrayList.new()}) end
function list:getReplacements() return self.replacements end
function list:getString()
    if self.replacements:isEmpty() then return '!ERROR_EMPTY_LIST!' end
    return self.replacements:get(text.RandNext(self.replacements:size()))
end
local function populate(row,values)
    local n=#values
    if n==0 then return false end
    for i=1,n do
        local v=rawget(values,i)
        if type(v)~='string' then return false end
        row:getReplacements():add(v)
    end
    return true
end
function provider.new() return instance(provider,{keys={}}) end
function provider:addReplacer(key,replacer) self.keys[lower(key)]=replacer end
function provider:hasReplacer(key) return self.keys[key]~=nil end
function provider:getReplacer(key) return self.keys[key] end
local function fixed(value)
    return {getString=function() return value end}
end
function provider:addKey(key,value)
    if type(value)=='string' then self:addReplacer(key,fixed(value))
    elseif type(value)=='table' then
        local row=list.new()
        if populate(row,value) then self:addReplacer(key,row) end
    end
end
local function forename(actor)
    local d=actor and actor:getDescriptor()
    return d and d:getForename() or 'Bob'
end
local function surname(actor)
    local d=actor and actor:getDescriptor()
    return d and d:getSurname() or 'Smith'
end
ReplaceProviderCharacter={}
function ReplaceProviderCharacter.new(actor)
    local p=provider.new()
    p:addReplacer('firstname',{getString=function() return forename(actor) end})
    p:addReplacer('lastname',{getString=function() return surname(actor) end})
    return p
end
local singles,lists,providers={},{},{}
local function take(pool,make)
    if #pool==0 then return make() end
    return table.remove(pool,1)
end
local function recycle(pool,item) if #pool<128 then pool[#pool+1]=item end end
local function alloc_single() return take(singles,single.new) end
local function alloc_list() return take(lists,list.new) end
local function release_single(item)
    item:setValue('')
    recycle(singles,item)
end
local function release_list(item)
    item:getReplacements():clear()
    recycle(lists,item)
end
setmetatable(luaProvider,{__index=provider,__metatable=false})
local function newProvider() return instance(luaProvider,{keys={},owned={}}) end
function luaProvider.Alloc()
    local p=take(providers,newProvider)
    p:reset()
    p.free=false
    return p
end
function luaProvider:reset()
    for row,release in pairs(self.owned) do release(row) end
    self.keys,self.owned={},{}
end
function luaProvider:release()
    if self.free then return end
    self:reset()
    self.free=true
    recycle(providers,self)
end
function luaProvider:addKey(key,value)
    assert(not self.free,'released template provider')
    if type(value)=='table' then return provider.addKey(self,key,value) end
    local row=alloc_single()
    self.owned[row]=release_single
    row:setValue(value)
    self:addReplacer(key,row)
end
function luaProvider:fromLuaTable(values)
    assert(not self.free,'released template provider')
    for key,value in pairs(values) do
        if type(key)=='string' then
            if type(value)=='string' then self:addKey(key,value)
            elseif type(value)=='table' then
                local row=alloc_list()
                self.owned[row]=release_list
                if #value>0 then
                    assert(populate(row,value),'invalid template list')
                    self:addReplacer(key,row)
                else self.owned[row]=nil release_list(row) end
            end
        end
    end
end
local builders=setmetatable({},{__mode='k'})
function build.new()
    local b=instance(build)
    builders[b]={}
    return b
end
function build:Reset() builders[self]={} end
function build:CopyFrom(other)
    if not builders[other] then return end
    for name,row in pairs(builders[other]) do builders[self][name]=row end
end
function build:localRegisterKey(key,row) builders[self][normalize(key)]=row end
function build:RegisterKey(key,value)
    if type(value)=='function' then self:localRegisterKey(key,{getString=value})
    elseif type(value)=='table' and type(value.getString)=='function' then self:localRegisterKey(key,value)
    elseif type(value)=='table' then
        local row=list.new()
        if populate(row,value) then self:localRegisterKey(key,row) end
    end
end
function build:format(input,p)
    assert(type(input)=='string' and #input<=1048576,'invalid template input')
    local result,remaining=input,16777216
    for _,name in ipairs(fields(input)) do
        local row
        if p and p:hasReplacer(name) then row=p:getReplacer(name) else row=builders[self][name] end
        local value=row and row:getString() or 'missing_'..name
        assert(type(value)=='string' and #value<=1048576,'invalid template replacement')
        remaining=remaining-#result-#value
        assert(remaining>=0,'template exceeds expansion limit')
        result=assert(replace(result,value),'invalid template replacement')
    end
    return result
end
local function fromTable(self,input,p,values)
    p:fromLuaTable(values)
    return self:format(input,p)
end
local function isProvider(p)
    return p and type(p.hasReplacer)=='function' and type(p.getReplacer)=='function'
end
function build:Build(input,values)
    if values==nil or isProvider(values) then return self:format(input,values) end
    local p=luaProvider.Alloc()
    local ok,result=api.protectedCall(fromTable,self,input,p,values)
    p:release()
    if not ok then error(result,0) end
    return result
end
local global=build.new()
function text.CreateBlanc() return build.new() end
function text.CreateCopy()
    local result=build.new()
    result:CopyFrom(global)
    return result
end
function text.Build(input,values)
    if values==nil or isProvider(values) then return global:Build(input,values) end
    local ok,result=api.protectedCall(build.Build,global,input,values)
    if not ok then return input end
    return result
end
function text.RegisterKey(key,value) global:RegisterKey(key,value) end
function text.Reset() global:Reset() end
local function lastName() return SurvivorFactory.getRandomSurname() end
local function firstName() return SurvivorFactory.getRandomForename(text.RandNext(100)>50) end
local function maleName() return SurvivorFactory.getRandomForename(false) end
local function femaleName() return SurvivorFactory.getRandomForename(true) end
function text.Initialize()
    text.RegisterKey('lastname',lastName)
    text.RegisterKey('firstname',firstName)
    text.RegisterKey('maleName',maleName)
    text.RegisterKey('femaleName',femaleName)
    api.fire('OnTemplateTextInit')
end
api.initializeTemplates=text.Initialize
"#;
