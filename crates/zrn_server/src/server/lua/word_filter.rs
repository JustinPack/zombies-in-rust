use super::{ChunkMode,Lua};

pub(super) fn install(lua:&Lua)->mlua::Result<()> {
    let upper=lua.create_function(|_,s:String|Ok(s.to_uppercase()))?;
    let lower=lua.create_function(|_,s:String|Ok(s.to_lowercase()))?;
    let length=lua.create_function(|_,s:String|Ok(s.encode_utf16().count()))?;
    let normalize=lua.create_function(|_,s:String| {
        let mut result=String::with_capacity(s.len());
        let mut vowels=0;
        let mut last=None;
        for b in s.bytes() {
            let mapped=match b {
                b'$'=>b'S', b'4'|b'@'=>b'A', b'3'=>b'E',
                b'7'=>b'T', b'0'=>b'O', b'1'=>b'I',
                b'A'..=b'Z'|b'\t'..=b'\r'|b' '=>b,
                _=>continue,
            };
            if last==Some(mapped) && mapped.is_ascii_uppercase() {continue}
            last=Some(mapped);
            if matches!(mapped,b'A'|b'O'|b'U'|b'I'|b'E') {
                vowels+=1;
                if vowels>3 { continue }
            }
            result.push(char::from(mapped));
        }
        Ok(result)
    })?;
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>((upper,lower,length,normalize))
}

// Only explicit in-memory word lists are accepted. Operator scripts cannot
// resolve paths, access the server's files or change any other VM's filters.
const METHODS:&str=r#"
local upper,lower,length,normalize=...
local function trim(s) return (s:gsub('^[%z\1-\32]+',''):gsub('[%z\1-\32]+$','')) end
local definitions={
    {"English","q",[[(?<q>Q)]],"K"},
    {"English","xKS",[[(?<xKS>(?<=\w)X)]],"KS"},
    {"English","c",[[(?<c>C(?=[AUOIE]))]],"K"},
    {"English","strt",[[(?<strt>^(?:KN|GN|PN|AE|WR))]],":second"},
    {"English","dropB",[[(?<dropB>(?<=M)B$)]],""},
    {"English","v",[[(?<v>V)]],"F"},
    {"English","ck",[[(?<ck>CK)]],"K"},
    {"English","ph",[[(?<ph>PH)]],"F"},
    {"English","z",[[(?<z>Z)]],"S"},
    {"English","xS",[[(?<xS>^X)]],"S"},
    {"English","dropY",[[(?<dropY>(?<=M)B$)]],""},
    {"German","ringelS",[[(?<ringelS>ß)]],"S"},
}
local rule={}
local ruleMT={__index=rule}
function rule:getName() return self.name end
function rule:getRegex() return self.regex end
function rule:execute(value)
    if self.replacement==':second' then return value:sub(2,2) end
    if self.replacement==nil then return value end
    return self.replacement
end
local locale={}
local localeMT={__index=locale}
function locale:getID() return self.tag end
function locale:getPhoneticRules() return self.rules end
function locale:addPhonizer(p)
    if p and not self.byName[p:getName()] then
        self.byName[p:getName()]=p
        self.order[#self.order+1]=p
    end
end
function locale:finalizeData()
    local patterns={}
    for _,p in ipairs(self.order) do patterns[#patterns+1]=p:getRegex() end
    self.rules=table.concat(patterns,'|')
end
local function listAdd(list,word)
    if not word or word=='' then return end
    local key=upper(word)
    if not list[key] then list[key]=true list[#list+1]=key end
end
local function listRemove(list,word)
    local key=upper(word)
    if list[key] then
        list[key]=nil
        for i,v in ipairs(list) do if v==key then table.remove(list,i) break end end
    end
end
function locale:addFilterRawWord(word) listAdd(self.exact,word) end
function locale:removeFilterWordRaw(word) listRemove(self.exact,word) end
function locale:addFilterContains(word) listAdd(self.contains,word) end
function locale:removeFilterContains(word) listRemove(self.contains,word) end
function locale:addWhiteListWord(word) self.allowed[trim(upper(word))]=true end
function locale:removeWhiteListWord(word) self.allowed[trim(upper(word))]=nil end
function locale:isWhiteListedWord(word) return self.allowed[trim(upper(word))]==true end
function locale:Init(language)
    if language=='Chinese' then return end
    self:addFilterRawWord('ass')
    for _,row in ipairs(definitions) do
        if row[1]=='English' or language==row[1] then
            self:addPhonizer(setmetatable({name=row[2],regex=row[3],replacement=row[4]},ruleMT))
        end
    end
end
local function newLocale(tag,language)
    local t=setmetatable({tag=tag,byName={},order={},allowed={},exact={},words={},count=0,contains={}},localeMT)
    t:Init(language)
    t:finalizeData()
    return t
end
local initial={KN=true,GN=true,PN=true,AE=true,WR=true}
local single={Q='q',V='v',Z='z'}
local pair={PH='ph',CK='ck'}
function locale:preProcessWord(s) return normalize(s) end
function locale:phonizeWord(s)
    local input=trim(upper(s))
    if self.allowed[input] then return input end
    local text=self:preProcessWord(input)
    if #self.order==0 then return text end
    local out,i={},1
    while i<=#text do
        local ch,two=text:sub(i,i),text:sub(i,i+1)
        local key,n=single[ch],1
        if i==1 and initial[two] then key,n='strt',2
        elseif pair[two] then key,n=pair[two],2
        elseif ch=='C' and two:match('^C[AUOIE]') then key='c'
        elseif ch=='B' and i==#text and i>1 and text:sub(i-1,i-1)=='M' then key='dropB'
        elseif ch=='X' then
            if i==1 then key='xS' elseif text:sub(i-1,i-1):match('%w') then key='xKS' end
        end
        local transform=self.byName[key]
        out[#out+1]=transform and transform:execute(text:sub(i,i+n-1)) or ch
        i=i+n
    end
    return table.concat(out)
end
locale.returnPhonizedWord=locale.phonizeWord
function locale:returnMatchSetForWord(s) return self.words[self:phonizeWord(s)] end
function locale:getFilterWordsCount() return self.count end
function locale:addFilterWord(word)
    local k=self:phonizeWord(word)
    if length(k)<=2 then return end
    local old=self.words[k]
    if not old then self.count=self.count+1 end
    self.words[k]=(old and old..',' or '')..lower(word)
end
function locale:removeFilterWord(word)
    local key=self:phonizeWord(word)
    if self.words[key] then self.count=self.count-1 self.words[key]=nil end
end
local function load(self,source,method,comments)
    local body=source:gsub('\r\n','\n'):gsub('\r','\n')
    if body~='' and body:sub(-1)~='\n' then body=body..'\n' end
    for line in body:gmatch('([^\n]*)\n') do
        if not comments or line:sub(1,2)~='//' then method(self,line) end
    end
end
function locale:loadFilterWords(text) load(self,text,self.addFilterWord,false) end
function locale:loadFilterContains(text) load(self,text,self.addFilterContains,true) end
function locale:loadWhiteListWords(text) load(self,text,self.addWhiteListWord,false) end
function locale:repeatString(count,ch) return ch:rep(count) end
function locale:containsIgnoreCase(s,k) return s~=nil and k~=nil and upper(s):find(upper(k),1,true)~=nil end
local function exact(t,word) return t:returnMatchSetForWord(word)~=nil or t.exact[upper(word)] end
function locale:validateWord(word,substrings)
    if self:isWhiteListedWord(word) then return nil end
    if exact(self,word) then return word end
    if substrings then
        for _,piece in ipairs(self.contains) do
            if self:containsIgnoreCase(word,piece) then return lower(piece) end
        end
    end
end
function locale:filterWord(word,substrings)
    if self:isWhiteListedWord(word) then return word end
    if exact(self,word) then return self:repeatString(length(word),'*') end
    if substrings then
        for _,key in ipairs(self.contains) do
            local source=upper(word)
            local from,pieces=1,{}
            while true do
                local i,j=source:find(key,from,true)
                if not i then break end
                pieces[#pieces+1]=word:sub(from,i-1)
                pieces[#pieces+1]=self:repeatString(length(key),'*')
                from=j+1
            end
            if from~=1 then word=table.concat(pieces)..word:sub(from) end
        end
    end
    return word
end
local filter={enabled=true,locales={}}
function filter:addLocale(t,default)
    self.locales[t:getID()]=t
    if default then self.current,self.default=t,t end
end
function filter:setLocale(tag) self.current=self.locales[tag] or self.default end
function filter:getLocale() return self.current end
function filter:enable(value) self.enabled=value end
function filter:isEnabled() return self.enabled end
function filter:getFilterWordsCount() return self.current and self.current:getFilterWordsCount() or 0 end
for _,method in ipairs({'addWhiteListWord','removeWhiteListWord','addFilterWord','removeFilterWord'}) do
    local name=method
    filter[name]=function(self,word) if self.current then self.current[name](self.current,word) end end
end
local function separator(s,i)
    return i<=#s and s:sub(i,i):match('[^%w_]')~=nil
end
local function scan(self,text,validate,ordinary,contains,spaced)
    local output,i={},1
    local function token(v,spread)
        if validate then
            if spread and not spaced or not spread and not ordinary then return end
            local bad=self.current:validateWord(v,not spread and contains)
            if bad then output[#output+1]=bad end
        else
            output[#output+1]=(spread and ' ' or '')..self.current:filterWord(v,not spread)
        end
    end
    while i<=#text do
        local stop=i
        while stop-i<40 and separator(text,stop) and separator(text,stop+2)
            and text:sub(stop+1,stop+1):find('[%w_$@]') do stop=stop+2 end
        if stop>=i+4 then
            token((text:sub(i,stop-1):gsub('%s+','')),true)
            i=stop
        else
            local a,b=text:find("^[%w_'$@%-]+",i)
            if a then token(text:sub(a,b),false) i=b+1
            else
                if not validate then output[#output+1]=text:sub(i,i) end
                i=i+1
            end
        end
    end
    if validate then
        if #output>0 then return table.concat(output,', ') end
        return nil
    end
    return table.concat(output)
end
function filter:filterString(s)
    if not self.enabled or s==nil or self:getFilterWordsCount()==0 then return s end
    return scan(self,s,false,true,true,true)
end
function filter:validateString(s,ordinary,contains,spaced)
    if not self.enabled or s==nil or self:getFilterWordsCount()==0 then return 'Failed to parse string :(.' end
    if ordinary==nil then ordinary,contains,spaced=true,true,true end
    return scan(self,s,true,ordinary,contains,spaced)
end
filter:addLocale(newLocale('EN','English'),true)
filter:addLocale(newLocale('GER','German'))
filter:addLocale(newLocale('CHIN','Chinese'))
ProfanityFilter={getInstance=function() return filter end}
function profanityFilterCheck(text)
    local result=filter:validateString(text)
    return result~=nil and result~=''
end
"#;
