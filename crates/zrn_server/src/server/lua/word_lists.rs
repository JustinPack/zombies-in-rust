use super::{ChunkMode,Lua,Table};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let encode=lua.create_function(|lua,(text,lower):(String,Option<bool>)|{
        let text=if lower==Some(true) {text.to_lowercase()} else {text};
        lua.create_sequence_from(text.encode_utf16())
    })?;
    let decode=lua.create_function(|_,units:Vec<u16>|Ok(String::from_utf16_lossy(&units)))?;
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>((api.clone(),encode,decode))
}

// Each VM owns its dictionaries. Logical filenames refer to staged strings only.
const METHODS:&str=r#"
local api,units,decode=...
local kinds=api.enumClass("zombie.core.WordsFilter$WordType")
local filters,files,replacements={},{},{}
local skip,any={},{}
for _,n in ipairs(units("* .,!@$#%&~")) do skip[n]=true end
for _,n in ipairs(units("*@#$%&!")) do any[n]=true end
local function node(n) return {value=n,type=kinds.None,children={},order={}} end
local function append(parent,n)
    local child=node(n)
    parent.children[n]=child
    parent.order[#parent.order+1]=child
    return child
end
local function label(r) return "Match["..r.startPosition.."-"..r.endPosition.."]'" end
local function match(a,b)
    return setmetatable({startPosition=a,endPosition=b,toString=label},{__tostring=label})
end
local function fresh() return setmetatable({root=node(32)},{__index=filters}) end
local shared
local policies={"Ban","Kick","Log","Mute","Nothing"}
local policy={name=function(i) return policies[i] or "Unknown" end}
for i,name in ipairs(policies) do policy[name]=i end
WordsFilter={new=fresh,WordType=kinds,TreeNode={new=node},SearchResult={new=match},Policy=policy}
function WordsFilter.getInstance()
    if not shared then shared=fresh() end
    return shared
end
function WordsFilter.stageText(name,text)
    assert(type(name)=="string" and type(text)=="string")
    files[name]=text
end
function filters:insertWord(word,kind)
    local n=self.root
    for _,ch in ipairs(units(word)) do
        n=n.children[ch] or append(n,ch)
        if n.type==kinds.Bad then break end
    end
    n.type=kind
end
function filters:buildTree(words,kind)
    if words.size then
        for i=0,words:size()-1 do self:insertWord(words:get(i),kind) end
    else
        for _,word in ipairs(words) do self:insertWord(word,kind) end
    end
end
function filters:loadWords(bad,good)
    local function load(file,kind)
        if not file or file=="" or not files[file] then return end
        local text=files[file]:gsub("\r\n","\n"):gsub("\r","\n")
        if text~="" and text:sub(-1)~="\n" then text=text.."\n" end
        for word in text:gmatch("([^\n]*)\n") do
            self:insertWord(decode(units(word:match("^%s*(.-)%s*$"),true)),kind)
        end
    end
    load(good,kinds.Good)
    load(bad,kinds.Bad)
end
function filters:loadReplacementsFromFile(file)
    for line in (files[file] or ""):gmatch("[^\r\n]+") do
        local left,right=line:match("^([^=]+)=([^=]+)$")
        if left then
            local set={}
            for token in right:gmatch("[^,]+") do set[units(token)[1]]=true end
            replacements[units(left)[1]]=set
        end
    end
end
-- The stack preserves depth-first traversal without depending on the native call depth.
local function walk(root,text,start,bad,good)
    local stack={{root,start,0}}
    while #stack>0 do
        local entry=table.remove(stack)
        local current,at,count=entry[1],entry[2],entry[3]
        local code=text[at+1]
        if code and count<=3 then
            local child=current.children[code]
            if child then
                if child.type==kinds.Bad then bad:add(match(start,at))
                elseif child.type==kinds.Good then good:add(match(start,at)) end
                stack[#stack+1]={child,at+1,count}
            elseif start~=at and any[code] then
                for i=#current.order,1,-1 do stack[#stack+1]={current.order[i],at+1,count+1} end
            elseif replacements[code] then
                for i=#current.order,1,-1 do
                    local row=current.order[i]
                    if replacements[code][row.value] then stack[#stack+1]={row,at+1,count} end
                end
            end
        end
    end
end
local function exclude(bad,good)
    for j=0,good:size()-1 do
        local allowed=good:get(j)
        for i=bad:size()-1,0,-1 do
            local r=bad:get(i)
            if r.startPosition>=allowed.startPosition and r.endPosition<=allowed.endPosition then bad:remove(i) end
        end
    end
end
local function search(self,text,first)
    local bad,good=ArrayList.new(),ArrayList.new()
    if not text then return bad end
    local raw,lower=units(text),units(text,true)
    local i=0
    while i<#raw do
        if not skip[raw[i+1]] then
            walk(self.root,lower,i,bad,good)
            if first then
                exclude(bad,good)
                if not bad:isEmpty() then return bad end
            elseif not bad:isEmpty() then
                i=math.max(i,bad:get(bad:size()-1).endPosition)
            end
        end
        i=i+1
    end
    exclude(bad,good)
    return bad
end
function filters:searchText(text) return search(self,text,false) end
function filters:detectBadWords(text) return not search(self,text,true):isEmpty() end
function detectBadWords(text) return WordsFilter.getInstance():detectBadWords(text) end
local function space(c)
    return c>=9 and c<=13 or c>=28 and c<=32 or c==5760 or c>=8192 and c<=8198
        or c>=8200 and c<=8202 or c==8232 or c==8233 or c==8287 or c==12288
end
function filters:hideBadWords(text,bad,mask)
    if not text or text=="" or not bad or bad:isEmpty() then return text end
    local result,replace=units(text),units(mask)
    for i=bad:size()-1,0,-1 do
        local row=bad:get(i)
        local a,b=row.startPosition,row.endPosition
        if a>=0 and b<=#result and a<=b then
            while a>0 and not space(result[a]) do a=a-1 end
            while b<#result and not space(result[b+1]) do b=b+1 end
            if #replace==1 then
                for k=a+1,b do result[k]=replace[1] end
            else
                local fresh={}
                for j=1,a do fresh[j]=result[j] end
                for j=1,#replace do fresh[#fresh+1]=replace[j] end
                for j=b+1,#result do fresh[#fresh+1]=result[j] end
                result=fresh
            end
        end
    end
    return decode(result)
end
local trees={}
function filters:saveTreeToFile(file)
    local stack,image={self.root},{}
    while #stack>0 do
        local n=table.remove(stack)
        image[#image+1]=n.value
        image[#image+1]=n.type:ordinal()
        image[#image+1]=#n.order
        for i=#n.order,1,-1 do stack[#stack+1]=n.order[i] end
    end
    trees[file]=image
end
function filters:loadTreeFromFile(file)
    local image=assert(trees[file],"missing staged word tree")
    local kindsById={[0]=kinds.None,kinds.Good,kinds.Bad}
    local holder=node(32)
    local stack={{holder,1}}
    for i=1,#image,3 do
        local parent=stack[#stack]
        local child=append(parent[1],image[i])
        child.type=kindsById[image[i+1]]
        parent[2]=parent[2]-1
        if parent[2]==0 then table.remove(stack) end
        if image[i+2]>0 then stack[#stack+1]={child,image[i+2]} end
    end
    self.root=holder.order[1]
end
"#;
