//! Project bound paper items and character reading history into a server
//! VM. A Lua table is never accepted as a source of bookmarks or grants.
use super::*;

const METHODS: &str = r#"
local api,definitions,pageText=...
local manager=getScriptManager()
local function list(t)
    return {size=function() return #t end,get=function(_,i) return t[i+1] end,
        isEmpty=function() return #t==0 end,
        contains=function(_,x)
for _,v in ipairs(t) do if v==x then return true end end
return false
        end}
end
local function map(t)
    local size=0
    for _ in pairs(t) do size=size+1 end
    return {get=function(_,i) return t[i] end,containsKey=function(_,i) return t[i]~=nil end,
        size=function() return size end,isEmpty=function() return size==0 end}
end
local all,byId=manager:getAllItems(),{}
local function scriptRecipes(self)
    local names=definitions[self[1]].recipes
    if names then return list(names) end
end
local function field(key)
    return function(self) return definitions[self[1]][key] end
end
local metadata={'NumberOfPages','SkillTrained','NumLevelsTrained','ReadType'}
for i=0,all:size()-1 do
    local s=all:get(i)
    local id=s[1]
    byId[id]=s
    if definitions[id] then
        s.getLearnedRecipes=scriptRecipes
        for _,key in ipairs(metadata) do s['get'..key]=field(key) end
    end
end
-- Each snapshot owns its map, including writes to a page obtained
-- through getCustomPages. Only the packet path may submit an edit.
local function pages(self,insertBlank)
    local b=self.book
    if not b.pageMap then
        local result=HashMap.new()
        for index,text in ipairs(b.notes) do result:put(index,text) end
        if insertBlank and result:isEmpty() then result:put(1,'') end
        b.pageMap=result
    end
    return b.pageMap
end
local function learned(self)
    local data=self:hasModData() and self:getModData()
    local legacy=data and data.learnedRecipe
    if type(legacy)=='string' then
        self.book.recipes={legacy}
        self.book.recipeList=nil
        data.learnedRecipe=nil
    end
    if not self.book.recipeList and self.book.recipes then
        local recipes=ArrayList.new()
        for _,name in ipairs(self.book.recipes) do recipes:add(name) end
        self.book.recipeList=recipes
    end
    return self.book.recipeList
end
local function known(self,player,filter,any)
    local names=learned(self)
    local actual=player and player:getKnownRecipes()
    local found=ArrayList.new()
    for i=0,(names and names:size() or 0)-1 do
        local name=names:get(i)
        if (not filter or filter(name)) and (not actual or actual:contains(name)) then
if any then return true end
found:add(name)
        end
    end
    if any then return false end
    return found
end
local function callRecipe(test,name)
    if type(test)~='function' then return false end
    return test(name)==true
end
local function misc(name)
    return callRecipe(doesMiscRecipeExist,name)
end
local function season(name)
    return callRecipe(doesSeasonRecipeExist,name)
end
local function craft(name)
    return manager.getCraftRecipe and manager:getCraftRecipe(name)~=nil
end
local function build(name)
    return manager.getBuildableRecipe and manager:getBuildableRecipe(name)~=nil
end
local book={}
function book:IsLiterature() return self.book~=nil end
function book:getCategory() return self.mainCategory or 'Literature' end
function book:finishupdate() return true end
book.getLearnedRecipes=learned
function book:hasRecipe(name)
    local names=learned(self)
    return names~=nil and names:contains(name)
end
function book:getKnownRecipes(p) return known(self,assert(p),nil,false) end
function book:containsKnownRecipe(p) return known(self,assert(p),nil,true) end
function book:containsCraftRecipe() return known(self,nil,craft,true) end
function book:containsBuildRecipe() return known(self,nil,build,true) end
function book:containsCraftOrBuildRecipe() return self:containsCraftRecipe() or self:containsBuildRecipe() end
function book:containsGrowingSeason() return known(self,nil,season,true) end
function book:containsMiscRecipe() return known(self,nil,misc,true) end
function book:getKnownMiscRecipes(p) return known(self,assert(p),misc,false) end
function book:getCustomPages() return pages(self,true) end
function book:seePage(index) return pages(self,true):get(index) end
function book:addPage(index,text)
    assert(type(index)=='number' and index%1==0 and index>=-2147483648 and index<=2147483647)
    assert(type(text)=='string')
    pages(self,false):put(index,pageText(text))
end
function book:setCustomPages(notes)
    if notes~=nil then
        assert(type(notes)=='table' and notes.values and notes.get and notes.put)
    end
    self.book.pageMap,self.book.notes=notes,{}
end
function book:isEmptyPages()
    local b=self.book
    if not b.pageMap and #b.notes==0 then return true end
    local it=pages(self,false):values():iterator()
    while it:hasNext() do if it:next()~='' then return false end end
    return true
end
function book:setLearnedRecipes(values)
    if values==nil then
        self.book.recipes=definitions[self[2]].recipes
        self.book.recipeList=nil
        return
    end
    local n=values:size()
    assert(n>=0 and n<=64 and n%1==0)
    local replacement={}
    for i=0,n-1 do
        local name=values:get(i)
        assert(type(name)=='string' and #name<=256)
        replacement[i+1]=name
    end
    self.book.recipes,self.book.recipeList=replacement,values
end
local function bounded(key,lo,hi)
    return function(self,n)
        assert(type(n)=='number' and n%1==0 and n>=lo and n<=hi)
        self.book[key]=n
    end
end
book.setNumberOfPages=bounded('NumberOfPages',-1,2147483647)
book.setAlreadyReadPages=bounded('AlreadyReadPages',-2147483648,2147483647)
book.setLvlSkillTrained=bounded('LvlSkillTrained',-1,10)
book.setNumLevelsTrained=bounded('NumLevelsTrained',0,10)
book.setPageToWrite=bounded('PageToWrite',0,255)
function book:getMaxLevelTrained() return self.book.LvlSkillTrained+self.book.NumLevelsTrained-1 end
function book:setBookName(name) assert(type(name)=='string' and #name<=256) self.book.BookName=name end
function book:setSkillTrained(name) assert(type(name)=='string' and #name<=128) self.book.SkillTrained=name end
function book:setCanBeWrite(value) assert(type(value)=='boolean') self.book.writable=value end
local function modifier(key)
    return function(self)
        if self.alreadyRead then return 0 end
        return definitions[self[2]][key]
    end
end
book.getBoredomChange=modifier('boredom')
book.getStressChange=modifier('stress')
book.getUnhappyChange=modifier('unhappy')
local function isMap(item) return item.entries~=nil end
function api.paperRows(rows)
    for _,item in ipairs(rows) do
        if item.book and definitions[item[2]] then
for name,method in pairs(book) do item[name]=method end
        elseif item.mapID then item.IsMap=isMap end
    end
end
function api.readHistory(p,stamps,media,magazines,day,cooldown)
    local books={}
    for _,id in ipairs(magazines) do
        if byId[id] then books[#books+1]=byId[id]:getFullName() end
    end
    local titles,printed,read=map(stamps),list(media),list(books)
    p.getAlreadyReadBook=function() return read end
    p.getReadLiterature=function() return titles end
    p.getReadPrintMedia=function() return printed end
    p.isPrintMediaRead=function(_,name) return printed:contains(name) end
    p.isLiteratureRead=function(_,name)
        local prior=stamps[name]
        if prior==nil then return false end
        if cooldown then return day<prior+cooldown end
    end
end
"#;

pub(super) fn install(lua: &Lua, api: &Table, defs: &inventory::Definitions) -> mlua::Result<()> {
    let metadata = lua.create_table()?;
    for (registry, d) in defs.scripts() {
        let Some(b) = d.literature() else { continue };
        let row = lua.create_table()?;
        row.raw_set("NumberOfPages", b.pages)?;
        row.raw_set("SkillTrained", b.skill.as_str())?;
        row.raw_set("NumLevelsTrained", b.levels)?;
        row.raw_set("ReadType", b.style.as_deref())?;
        row.raw_set("boredom", b.boredom)?;
        row.raw_set("unhappy", b.unhappy)?;
        row.raw_set("stress", b.stress)?;
        if let Some(names) = &b.recipes {
            row.raw_set(
                "recipes",
                lua.create_sequence_from(names.iter().map(String::as_str))?,
            )?;
        }
        metadata.raw_set(registry, row)?;
    }
    let page_text = lua.create_function(|_, text: String| {
        let units: Vec<_> = text.encode_utf16().take(16_384).collect();
        Ok(String::from_utf16_lossy(&units))
    })?;
    lua.load(METHODS)
        .set_mode(ChunkMode::Text)
        .call::<()>((api.clone(), metadata, page_text))
}

pub(super) fn history(
    e: &Engine,
    who: Identity,
    survival: &survival::Simulation,
    body: &[u8],
    day: u32,
    cooldown: Option<u32>,
) -> mlua::Result<()> {
    let history = survival.print_records(who.owner, body).ok_or_else(bad)?;
    let titles = e.lua.create_table()?;
    for (key, n) in history.titles {
        titles.raw_set(key, n)?;
    }
    e.api.raw_get::<Function>("readHistory")?.call::<()>((
        e.player(who.online())?,
        titles,
        e.lua.create_sequence_from(history.media)?,
        e.lua.create_sequence_from(history.magazines)?,
        day,
        cooldown,
    ))
}
