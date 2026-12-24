//! Script access to the same recording order the host advertises on login.
//! Never imports dialogue. History is read from the current player snapshot.
use super::*;

const LINES: &str = r#"
local data, catalog, source=...
local line={}
local mt={__index=line,__metatable=false}
local function translate(key)
    if key~=nil then return getText and getText(key) or key end
end
function line:getTranslatedText() return translate(self[1]) end
function line:getTextGuid() return self[1] end
function line:getCodes() return self[2] end
function line:getColor() return self[3] end
function line:getR() return self[3].r end
function line:getG() return self[3].g end
function line:getB() return self[3].b end
MediaLineData={}
function MediaLineData.new(guid,r,g,b,codes)
    if r==0 and g==0 and b==0 then r,g,b=1,1,1 end
    return setmetatable({guid,codes,Color.new(r,g,b)},mt)
end
local function make(guid,codes,r,g,b)
    return MediaLineData.new(guid,r,g,b,codes)
end
function data:getLineCount() return self[6] end
function data:getLine(n)
    if type(n)~='number' or n%1~=0 or n<0 or n>=self[6] then return nil end
    local cache=self[8]
    if not cache[n] then cache[n]=make(source(self[2],n)) end
    return cache[n]
end
function data:addLine(guid,r,g,b,codes)
    local n=self[6]
    self[8][n]=make(guid,codes,r,g,b)
    self[6]=n+1
end
function data:getTranslatedItemDisplayName() return translate(self[9]) end
local function label(i,has,set,translated,english)
    data[has]=function(self) return self[7][i]~=nil end
    data[set]=function(self,key) self[7][i]=key end
    data[translated]=function(self) return translate(self[7][i]) end
    data[english]=function(self)
        local key=self[7][i]
        if key~=nil then return getTextMediaEN and getTextMediaEN(key) or key end
    end
end
label(1,'hasTitle','setTitle','getTranslatedTitle','getTitleEN')
label(2,'hasSubTitle','setSubtitle','getTranslatedSubTitle','getSubtitleEN')
label(3,'hasAuthor','setAuthor','getTranslatedAuthor','getAuthorEN')
label(4,'hasExtra','setExtra','getTranslatedExtra','getExtraEN')
function catalog:hasListenedToLine(player,guid)
    return player:isKnownMediaLine(guid)
end
function catalog:hasListenedToAll(player,clip)
    if not player and getSpecificPlayer then player=getSpecificPlayer(0) end
    if not player or not clip then return false end
    local n=clip:getLineCount()
    for i=0,n-1 do
        if not player:isKnownMediaLine(clip:getLine(i):getTextGuid()) then return false end
    end
    return n>0
end
"#;

const METHODS: &str = r#"
local api,entries,categories,lines,source,seenHome,asciiName,sortKey=...
local data={}
local mt={__index=data,__metatable=false}
function data:getId() return self[1] end
function data:getIndex() return self[2] end
data.getIndexForLua=data.getIndex
function data:getMediaType() return self[3] end
function data:getCategory() return self[4] end
function data:getSpawning() return self[5] end
local common={}
lines(data,common,source)
MediaData={MediaLineData=MediaLineData}
function MediaData.new(id,display,tier)
    assert(type(id)=='string' and type(display)=='string')
    assert(type(tier)=='number' and tier%1==0 and tier>=-2147483648 and tier<=2147483647)
    return setmetatable({id,0,-1,nil,tier,0,{},{},display},mt)
end
RecordedMedia={VERSION1=1,VERSION2=2,VERSION=2,SAVE_FILE='recorded_media.bin'}
RecordedMedia.toAscii=asciiName
function RecordedMedia.getMediaTypeForCategory(category)
    if not category then return -1 end
    return string.lower(category)=='cds' and 0 or 1
end

-- Native sort keys contain one folded Unicode scalar per four bytes.
-- Return the first scalar difference or the UTF-16 length difference.
local function scalar(key,i)
    local a,b,c,d=key:byte(i,i+3)
    return ((a*256+b)*256+c)*256+d
end
local function units(key)
    local n=#key/4
    for i=1,#key,4 do if key:byte(i+1)>0 then n=n+1 end end
    return n
end
local sorter={}
local sorterMeta={__index=sorter,__metatable=false}
-- Decorate each row once for a stable sort. Repeated comparisons need
-- no translation, case folding or allocation.
function sorter:less(a,b)
    if a[2]==b[2] then return a[3]<b[3] end
    return a[2]<b[2]
end
RecordedMedia.MediaNameSorter={new=function() return setmetatable({},sorterMeta) end}
local function compare(a,b)
    if a==b then return 0 end
    for i=1,math.min(#a,#b),4 do
        local delta=scalar(a,i)-scalar(b,i)
        if delta~=0 then return delta end
    end
    return units(a)-units(b)
end
local function nameKey(clip) return sortKey(clip:getTranslatedItemDisplayName()) end
function sorter:compare(left,right)
    return compare(nameKey(left),nameKey(right))
end

-- A request-data frame carries index order, not definitions or ownership.
-- Commit its private cursor and table only after a complete bounded read.
local pending
local function readIndex(b)
    local n=b:getInt()
    if n<0 or n>32768 or n>math.floor(b:remaining()/2) then return end
    local ids,slots={},{}
    for i=1,n do
        local id=GameWindow.ReadString(b)
        if not id or slots[id]~=nil then return end
        ids[i],slots[id]=id,i-1
    end
    return {ids=ids,slots=slots}
end
function RecordedMedia.receiveRequestData(reader)
    local buffer=reader.bb or reader
    local b=api.bufferCursor(buffer)
    local nextIndex=assert(readIndex(b),'invalid media registration index')
    buffer:position(b:position())
    pending=nextIndex
end
local function makeCatalog(entries,seenHome,signed)
    local catalog=setmetatable({},{__index=common,__metatable=false})
    local categoryList,byCategory,retail=ArrayList.new(),{},{}
    local ids,slots,byId={},{},{}
    local started,modified=false,true
    local savedMedia
    local function include(entry,constructed)
        local id=entry[1]
        local index=slots[id]
        if index==nil then
index=#ids
ids[index+1],slots[id]=id,index
        end
        if constructed then entry[2]=index
        else
assert(index==entry[2],'inconsistent recorded media index')
setmetatable(entry,mt)
        end
        byId[id]=entry
        local category=entry[4]
        if not byCategory[category] then
byCategory[category]={}
categoryList:add(category)
        end
        local list=byCategory[category]
        list[#list+1]=entry
        return entry
    end
    for _,entry in ipairs(entries) do include(entry) end
    function catalog:getMediaData(id) return byId[id] end
    function catalog:getMediaDataFromIndex(n)
        if type(n)=='number' and n>=0 and n%1==0 then return byId[ids[n+1]] end
    end
    function catalog:getIndexForMediaData(clip)
        return clip and slots[clip:getId()] or -1
    end
    function catalog:sendRequestData(buffer)
        -- The lobby publishes only the original signed stream.
        buffer:putInt(#ids)
        for _,id in ipairs(ids) do GameWindow.WriteString(buffer,id) end
    end
    function catalog:save()
        if not modified then return end
        local indices={}
        for i,on in pairs(seenHome) do if on then indices[#indices+1]=i end end
        table.sort(indices)
        local b=api.itemBuffer()
        b:putInt(2)
        self:sendRequestData(b)
        b:putInt(#indices)
        for _,index in ipairs(indices) do b:putShort(index) end
        b:flip()
        savedMedia,modified=b,false
    end
    function catalog:load()
        -- Never change a signed or already-bound index in response to a
        -- detached reader. Local registrations can fill imported gaps.
        if not signed and pending and #entries==0 and not savedMedia then
ids,slots,pending=pending.ids,pending.slots,nil
        end
        if not savedMedia then return end
        local b=api.bufferCursor(savedMedia)
        if b:getInt()~=2 then return end
        local order=readIndex(b)
        if not order or #order.ids>#ids then return end
        for i,key in ipairs(order.ids) do if ids[i]~=key then return end end
        local count=b:getInt()
        if count<0 or count>#order.ids or b:remaining()~=2*count then return end
        local history={}
        for i=1,count do
local index=b:getShort()
if index<0 or index>=#order.ids or history[index] then return end
history[index]=true
        end
        -- Authenticated character history survives local reloads.
        for index in pairs(history) do seenHome[index]=true end
    end
    function catalog:init()
        if started then return end
        self:load()
        started=true
        api.fire('OnInitRecordedMedia',catalog)
        -- Late registrations stay searchable without changing initial rarity bins.
        for _,category in ipairs({'CDs','Retail-VHS'}) do
local bins={[0]={},{},{}}
retail[category]=bins
for _,entry in ipairs(byCategory[category] or {}) do
    local bin=bins[entry[5]] or bins[0]
    bin[#bin+1]=entry
end
        end
    end
    function catalog:register(category,id,display,tier)
        assert(type(category)=='string' and type(id)=='string' and type(display)=='string')
        assert(type(tier)=='number' and tier%1==0 and tier>=-2147483648 and tier<=2147483647)
        if byId[id] or #entries>=32768 or slots[id]==nil and #ids>=32768 then return nil end
        local row=MediaData.new(id,display,math.max(tier,0))
        row[3],row[4]=RecordedMedia.getMediaTypeForCategory(category),category
        entries[#entries+1]=include(row,true)
        modified=true
        return row
    end
    function catalog:getCategories() return categoryList end
    local function matching(predicate)
        local matches={}
        for i,clip in ipairs(entries) do
if predicate(clip) then matches[#matches+1]={clip,nameKey(clip),i} end
        end
        local order=RecordedMedia.MediaNameSorter.new()
        table.sort(matches,function(a,b) return order:less(a,b) end)
        local list=ArrayList.new()
        for _,pair in ipairs(matches) do list:add(pair[1]) end
        return list
    end
    function catalog:getAllMediaForType(kind)
        return matching(function(clip) return clip[3]==kind end)
    end
    function catalog:getAllMediaForCategory(category)
        local key=string.lower(category)
        return matching(function(clip) return string.lower(clip[4])==key end)
    end
    local function remember(index)
        if seenHome[index] then return false end
        seenHome[index],modified=true,true
        return true
    end
    function catalog:getRandomFromCategory(category)
        local list=byCategory[category]
        if not list then return nil end
        local bins=retail[category]
        if bins then
local draw=ZombRand(1000)
local bin=bins[draw<100 and 2 or draw<400 and 1 or 0]
if #bin==0 then bin=bins[0] end
if #bin>0 then return bin[ZombRand(#bin)+1] end
        elseif category=='Home-VHS' and #list>0 and ZombRand(1000)<200 then
local entry=list[ZombRand(#list)+1]
if remember(entry[2]) then return entry end
        end
    end
    return catalog,remember
end
function RecordedMedia.new() return (makeCatalog({},{},false)) end
local catalog,remember=makeCatalog(entries,seenHome,true)
local initialize=catalog.init
function api.initializeRecordedMedia() initialize(catalog) end
local radio={}
function radio:getRecordedMedia() return catalog end
function getZomboidRadio() return radio end
local function mediaCategory(self) return categories[self[1]] end
local scripts=getScriptManager():getAllItems()
for i=0,scripts:size()-1 do scripts:get(i).getRecordedMediaCat=mediaCategory end

local methods=api.itemMethods
function methods:getRecordedMediaIndex() return self.clipIndex or -1 end
function methods:getMediaType() return self.clipType or -1 end
function methods:isRecordedMedia() return self:getRecordedMediaIndex()>=0 end
function methods:getMediaData() return self.recording end
local function completed(item,player,video)
    if not item:isRecordedMedia() then return false end
    local script=item:getScriptItem()
    local category=script and script:getRecordedMediaCat()
    if not category or (category=='Retail-VHS' or category=='Home-VHS')~=video then return false end
    return catalog:hasListenedToAll(player,item:getMediaData())
end
function methods:hasBeenSeen(player) return completed(self,player,true) end
function methods:hasBeenHeard(player) return completed(self,player,false) end
function methods:setMediaType(value)
    assert(type(value)=='number' and value%1==0 and value>=-128 and value<=127)
    self.clipType=value
end
function methods:setRecordedMediaIndex(index)
    assert(type(index)=='number' and index%1==0 and index>=-32768 and index<=32767)
    local clip=catalog:getMediaDataFromIndex(index)
    self.recording=clip
    self.clipType=clip and clip[3] or -1
    self.clipIndex=(index<0 or clip) and index or -1
    if clip then
        self:setName(clip:getTranslatedItemDisplayName())
    elseif index<0 then
        local script=self:getScriptItem()
        self:setName(script and script:getDisplayName() or self[3])
    end
end
function methods:setRecordedMediaIndexInteger(index)
    assert(type(index)=='number' and index%1==0 and index>=-2147483648 and index<=2147483647)
    self:setRecordedMediaIndex((index+32768)%65536-32768)
end
function methods:setRecordedMediaData(clip)
    if clip and clip:getIndex()>=0 then self:setRecordedMediaIndex(clip:getIndex()) end
end
function api.recordedItems(rows,bindings)
    for i,row in ipairs(rows) do
        local index=bindings[i]
        if index~=nil then
local clip=assert(entries[index+1])
row.recording,row.clipIndex,row.clipType=clip,index,clip[3]
row.explicitCustomName=row[19]~=nil
row[19]=clip:getTranslatedItemDisplayName()
if clip[4]=='Home-VHS' then remember(index) end
        end
    end
end
"#;

// RecordedMedia retains ASCII code units after canonical decomposition.
// Generated by grouping the non-ASCII scalars in Unicode 15 by the
// ASCII subsequence of their NFD form. Each nonempty result is one
// character. Compatibility expansions such as ligatures stay absent.
fn media_ascii(_: &Lua, text: String) -> mlua::Result<String> {
    const BASES: &[(char, &str)] = &[
        (';', ";"),
        ('<', "≮"),
        ('=', "≠"),
        ('>', "≯"),
        ('A', "ÀÁÂÃÄÅĀĂĄǍǞǠǺȀȂȦḀẠẢẤẦẨẪẬẮẰẲẴẶÅ"),
        ('B', "ḂḄḆ"),
        ('C', "ÇĆĈĊČḈ"),
        ('D', "ĎḊḌḎḐḒ"),
        ('E', "ÈÉÊËĒĔĖĘĚȄȆȨḔḖḘḚḜẸẺẼẾỀỂỄỆ"),
        ('F', "Ḟ"),
        ('G', "ĜĞĠĢǦǴḠ"),
        ('H', "ĤȞḢḤḦḨḪ"),
        ('I', "ÌÍÎÏĨĪĬĮİǏȈȊḬḮỈỊ"),
        ('J', "Ĵ"),
        ('K', "ĶǨḰḲḴK"),
        ('L', "ĹĻĽḶḸḺḼ"),
        ('M', "ḾṀṂ"),
        ('N', "ÑŃŅŇǸṄṆṈṊ"),
        ('O', "ÒÓÔÕÖŌŎŐƠǑǪǬȌȎȪȬȮȰṌṎṐṒỌỎỐỒỔỖỘỚỜỞỠỢ"),
        ('P', "ṔṖ"),
        ('R', "ŔŖŘȐȒṘṚṜṞ"),
        ('S', "ŚŜŞŠȘṠṢṤṦṨ"),
        ('T', "ŢŤȚṪṬṮṰ"),
        ('U', "ÙÚÛÜŨŪŬŮŰŲƯǓǕǗǙǛȔȖṲṴṶṸṺỤỦỨỪỬỮỰ"),
        ('V', "ṼṾ"),
        ('W', "ŴẀẂẄẆẈ"),
        ('X', "ẊẌ"),
        ('Y', "ÝŶŸȲẎỲỴỶỸ"),
        ('Z', "ŹŻŽẐẒẔ"),
        ('`', "`"),
        ('a', "àáâãäåāăąǎǟǡǻȁȃȧḁạảấầẩẫậắằẳẵặ"),
        ('b', "ḃḅḇ"),
        ('c', "çćĉċčḉ"),
        ('d', "ďḋḍḏḑḓ"),
        ('e', "èéêëēĕėęěȅȇȩḕḗḙḛḝẹẻẽếềểễệ"),
        ('f', "ḟ"),
        ('g', "ĝğġģǧǵḡ"),
        ('h', "ĥȟḣḥḧḩḫẖ"),
        ('i', "ìíîïĩīĭįǐȉȋḭḯỉị"),
        ('j', "ĵǰ"),
        ('k', "ķǩḱḳḵ"),
        ('l', "ĺļľḷḹḻḽ"),
        ('m', "ḿṁṃ"),
        ('n', "ñńņňǹṅṇṉṋ"),
        ('o', "òóôõöōŏőơǒǫǭȍȏȫȭȯȱṍṏṑṓọỏốồổỗộớờởỡợ"),
        ('p', "ṕṗ"),
        ('r', "ŕŗřȑȓṙṛṝṟ"),
        ('s', "śŝşšșṡṣṥṧṩ"),
        ('t', "ţťțṫṭṯṱẗ"),
        ('u', "ùúûüũūŭůűųưǔǖǘǚǜȕȗṳṵṷṹṻụủứừửữự"),
        ('v', "ṽṿ"),
        ('w', "ŵẁẃẅẇẉẘ"),
        ('x', "ẋẍ"),
        ('y', "ýÿŷȳẏẙỳỵỷỹ"),
        ('z', "źżžẑẓẕ"),
    ];
    Ok(text.chars().filter_map(|c| {
        if c.is_ascii() {
            return Some(c);
        }
        BASES.iter().find_map(|(base, set)| set.contains(c).then_some(*base))
    }).collect())
}

pub(super) fn media_sort_key(lua: &Lua, name: String) -> mlua::Result<mlua::String> {
    // Java compareToIgnoreCase uses simple upper then lower case,
    // without locale-specific expansion of a single character.
    let mut key = Vec::with_capacity(name.len());
    for c in name.chars() {
        let mut upper = c.to_uppercase();
        let first = upper.next().unwrap_or(c);
        let one = if upper.next().is_none() { first } else { c };
        let folded = one.to_lowercase().next().unwrap_or(one);
        key.extend((folded as u32).to_be_bytes());
    }
    lua.create_string(key)
}

// Use the authenticated live station frame, including television.
// Portable presets keep the narrower station selection in Definitions.
fn station_rows(lua: &Lua, api: &Table, frame: &[u8]) -> mlua::Result<()> {
    let rows = lua.create_table()?;
    let mut count = 0;
    let silent = crate::server::wave::stations(frame, |category, frequency, name| {
        count += 1;
        let row = lua.create_table_with_capacity(3, 0).ok()?;
        row.raw_set(1, lua.create_string(category).ok()?).ok()?;
        row.raw_set(2, frequency as i32).ok()?;
        row.raw_set(3, lua.create_string(name).ok()?).ok()?;
        rows.raw_set(count, row).ok()
    });
    if let Some(value) = silent {
        api.raw_set("scriptChannelRoster", rows)?;
        api.raw_set("scriptRadioSilence", value.unwrap_or(false))?;
    }
    Ok(())
}

pub(super) fn install(
    lua: &Lua, api: &Table, defs: &inventory::Definitions, storage: &inventory::Storage,
    station_frame: &[u8],
) -> mlua::Result<()> {
    station_rows(lua, api, station_frame)?;
    api.raw_set("scriptRadioStations", defs.radio_stations(lua)?)?;
    let entries = lua.create_table_with_capacity(defs.media_entries().len(), 0)?;
    let history = lua.create_table()?;
    for index in storage.tape_history() {
        history.raw_set(index, true)?;
    }
    for clip in defs.media_entries() {
        let row = lua.create_table_with_capacity(9, 0)?;
        row.raw_set(1, clip.id.as_str())?;
        row.raw_set(2, clip.index)?;
        row.raw_set(3, clip.media_type)?;
        row.raw_set(4, clip.category)?;
        row.raw_set(5, clip.tier)?;
        row.raw_set(6, clip.lines.len())?;
        let labels = lua.create_table_with_capacity(4, 0)?;
        for (n, key) in clip.labels.iter().enumerate() {
            labels.raw_set(n + 1, key.as_deref())?;
        }
        row.raw_set(7, labels)?;
        row.raw_set(8, lua.create_table()?)?;
        row.raw_set(9, clip.display_key.as_str())?;
        entries.raw_push(row)?;
    }
    let categories = lua.create_table()?;
    for (registry, script) in defs.scripts() {
        if let Some(category) = &script.media_category {
            categories.raw_set(registry, category.as_str())?;
        }
    }
    // Keep the catalog shared with the host. Allocate Lua line and color
    // objects on first access and retain identity within this VM.
    let source: Vec<_> = defs
        .media_entries()
        .iter()
        .map(|clip| clip.lines.clone())
        .collect();
    let read = lua.create_function(move |_, (clip, n): (usize, usize)| {
        let line = source
            .get(clip)
            .and_then(|rows| rows.get(n))
            .ok_or_else(bad)?;
        let [r, g, b] = line.color;
        Ok((line.guid.clone(), line.codes.clone(), r, g, b))
    })?;
    let lines = lua.load(LINES).set_mode(ChunkMode::Text).into_function()?;
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>((
        api.clone(),
        entries,
        categories,
        lines,
        read,
        history,
        lua.create_function(media_ascii)?,
        lua.create_function(media_sort_key)?,
    ))
}

pub(super) fn indexes(view: &inventory::InventoryView<'_>) -> Vec<(usize, i32, i16)> {
    view.items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let clip = item.state.as_ref()?.recorded?;
            Some((i + 1, item.id, clip.index))
        })
        .collect()
}

pub(super) fn attach(
    lua: &Lua,
    api: &Table,
    rows: &Table,
    recorded: Vec<(usize, i32, i16)>,
) -> mlua::Result<()> {
    let bindings = lua.create_table()?;
    for (i, id, index) in recorded {
        if rows.raw_get::<Table>(i)?.raw_get::<i32>(1)? != id {
            return Err(bad());
        }
        bindings.raw_set(i, index)?;
    }
    api.raw_get::<Function>("recordedItems")?
        .call::<()>((rows.clone(), bindings))
}
