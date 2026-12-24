use super::{ChunkMode,Lua,Table};
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let parse=lua.create_function(|lua,source:mlua::String| {
        super::radio_programs::read_tree(lua,source,false)
    })?;
    lua.load(DOCUMENTS).set_mode(ChunkMode::Text).call::<()>((api,parse))
}

// These are virtual document names and staged XML resources. Imports never
// reach a host filesystem, a general entity resolver or a network device.
const DOCUMENTS:&str=r#"
local api,parse=...
local U,doc,element,entries,buckets={},{},{},{},{}
PZXmlUtil=U
local function create(class,fields) return setmetatable(fields,{__index=class,__metatable=false}) end
local function key(path)
    if type(path)=='table' and path.getPath then path=path:getPath() end
    assert(type(path)=='string' and #path>0 and #path<=32767 and not path:find('%z'),'invalid logical XML path')
    local fs=ZomboidFileSystem.instance
    return fs:getRelativeFile(fs:resolveFileOrGUID(path))
end
local function relative(base,path)
    local fs=ZomboidFileSystem.instance
    if not fs:isValidFilePathGuid(path) then path=fs:resolveRelativePath(base,path) end
    return key(path)
end
local images={}
function U.hasDocument(path)
    local k=key(path)
    return images[k]~=nil or api.mapResource(k)~=nil
end
-- Resolve only the records visible to parseXml. Virtual documents do not
-- necessarily have a directory entry in the staged media tree.
function api.documentsIn(path,recursive)
    local out,dirs,seen={}, {}, {}
    local fs=ZomboidFileSystem and ZomboidFileSystem.instance
    if not fs then return out,dirs end
    local root=key(path):gsub('/+$','')..'/'
    local function collect(k)
        if seen[k] or k:sub(1,#root)~=root or k:sub(-4)~='.xml' then return end
        local tail=k:sub(#root+1)
        local sub=tail:match('^([^/]+)/')
        if sub and not seen[sub] then seen[sub]=true dirs[#dirs+1]=sub end
        if recursive or not sub then seen[k]=true out[#out+1]=k end
    end
    for k in pairs(images) do collect(k) end
    for _,file in ipairs(fs:resolveAllFiles(root,nil,recursive==true)) do
        local k=key(file)
        if api.mapResource(k) then collect(k) end
    end
    for _,folder in ipairs(fs:resolveAllDirectories(root,nil,false)) do
        local k=key(folder):gsub('/+$',''):match('([^/]+)$')
        if k and not seen[k] then dirs[#dirs+1]=k seen[k]=true end
    end
    table.sort(out)
    table.sort(dirs)
    return out,dirs
end
function U.createNewDocument() return create(doc,{}) end
local function nameOf(s)
    assert(type(s)=='string' and #s<=128 and s:match('^[%a_:][%w_:.%-]*$'),'invalid XML name')
    return s
end
function doc:createElement(name)
    return create(element,{name=nameOf(name),attr={},text='',children={}})
end
function doc:appendChild(root)
    assert(not self.root,'multiple document roots')
    self.root=root
    return root
end
function doc:getDocumentElement() return self.root end
function element:getTagName() return self.name end
element.getNodeName=element.getTagName
function element:getNodeType() return 1 end
function element:getChildNodes() return self.children end
function element:getTextContent()
    if #self.children==0 then return self.text end
    local values={}
    local function visit(node,depth)
        assert(depth<64 and #values<65536,'XML text depth or node count exceeded')
        values[#values+1]=node.text
        for _,child in ipairs(node.children) do visit(child,depth+1) end
    end
    visit(self,0)
    return table.concat(values)
end
function element:getAttribute(name) return self.attr[name] or '' end
function element:setAttribute(name,text)
    assert(type(text)=='string' and #text<=65535,'invalid attribute')
    self.attr[nameOf(name)]=text
end
function element:appendChild(node)
    assert(node~=self and node.name,'invalid XML child')
    self.children[#self.children+1]=node
    return node
end
function U.forEachElement(root,fn)
    for _,child in ipairs(root.children) do
        if type(fn)=='function' then fn(child) else fn:accept(child) end
    end
end
local function attach(node)
    create(element,node)
    U.forEachElement(node,attach)
    return node
end
local function scoped(state,depth)
    state.nodes=state.nodes+1
    assert(state.nodes<=32768 and depth<=48,'XML tree limit')
end
local function copy(node,state,depth)
    scoped(state,depth)
    local dest=doc:createElement(node.name)
    dest.text=node.text
    for k,v in pairs(node.attr) do dest:setAttribute(k,v) end
    for _,child in ipairs(node.children) do dest:appendChild(copy(child,state,depth+1)) end
    return dest
end
function U.isTextOnly(root)
    return #root.children==0 and root.text:find('%S')~=nil
end
function entries:getUniqueKey()
    if self.name:find('%S') then return self.name end
    return 'node_'..self.index
end
function buckets:getNodeName(node) return node:getAttribute('x_name') end
function buckets:getTagIndex(tag)
    local group=self.tags[tag]
    return group and group.count or 0
end
function buckets:getOrCreateTableEntry(tag)
    if not self.tags[tag] then self.tags[tag]={named={},ordered={},count=0} end
    return self.tags[tag]
end
function buckets:addEntry(row)
    if not row.element then
        row=create(entries,{element=row,tag=row.name,index=self:getTagIndex(row.name),name=self:getNodeName(row)})
    end
    self.rows[#self.rows+1]=row
    local group=self:getOrCreateTableEntry(row.tag)
    local id=row:getUniqueKey()
    local old=group.named[id]
    if not old then group.count=group.count+1
    elseif group.ordered[old.index]==old then group.ordered[old.index]=nil end
    group.named[id]=row
    group.ordered[row.index]=row
end
function buckets:getEntry(row)
    local group=self.tags[row.tag]
    if not group then return end
    if row.name:find('%S') then return group.named[row.name] end
    return group.ordered[row.index]
end
local function createTagTable(node)
    local set=create(buckets,{tags={},rows={}})
    U.forEachElement(node,function(child) set:addEntry(child) end)
    return set
end
local merge
function buckets:resolveWith(child,state,depth)
    for _,row in ipairs(child.rows) do
        local parent=self:getEntry(row)
        if not parent then self:addEntry(row)
        else parent.element=merge(row.element,parent.element,state,depth+1) end
    end
end
function merge(root,parent,state,depth)
    scoped(state,depth)
    if U.isTextOnly(root) then return root end
    local output=doc:createElement(root.name)
    for k,v in pairs(parent.attr) do output:setAttribute(k,v) end
    for k,v in pairs(root.attr) do output:setAttribute(k,v) end
    local tags=createTagTable(parent)
    tags:resolveWith(createTagTable(root),state,depth)
    for _,row in ipairs(tags.rows) do output:appendChild(row.element) end
    return output
end
function U.resolve(root,parent,document)
    local state={nodes=0}
    return merge(copy(root,state,0),copy(parent,state,0),{nodes=0},0)
end
local function parseXmlInternal(path,state)
    local s=assert(images[path] or api.mapResource(path),'missing staged XML')
    state.bytes=state.bytes+#s
    assert(state.bytes<=4194304,'XML import size limit')
    return attach(assert(parse(s),'invalid XML'))
end
local loadTree
local function includeAnotherFile(root,file,state)
    local src=root:getAttribute('x_include')
    if src:find('%S') then
        local other=loadTree(relative(file,src),state)
        if root.name==other.name then
            for _,child in ipairs(root.children) do other:appendChild(child) end
            root.children=other.children
        end
    end
    return root
end
function loadTree(file,state)
    assert(not state.active[file] and state.remaining>0,'cyclic or excessive XML imports')
    state.remaining=state.remaining-1
    state.active[file]=true
    local root=includeAnotherFile(parseXmlInternal(file,state),file,state)
    local base=root:getAttribute('x_extends')
    if base:find('%S') then
        root=merge(root,loadTree(relative(file,base),state),state,0)
    end
    state.active[file]=nil
    return root
end
function U.parseXml(path)
    return loadTree(key(path),{active={},bytes=0,nodes=0,remaining=32})
end
local function toMap(node)
    local out={tag=node.name}
    for k,v in pairs(node.attr) do
        assert(k~='tag','reserved map field')
        out[k]=v
    end
    U.forEachElement(node,function(child) out[#out+1]=toMap(child) end)
    return out
end
function U.readMap(path)
    return toMap(U.parseXml(path))
end
local function escape(s)
    assert(type(s)=='string' and not s:find('[%z\1-\8\11\12\14-\31]'),'invalid XML text')
    return (s:gsub('&','&amp;'):gsub('<','&lt;'):gsub('>','&gt;'):gsub('"','&quot;'))
end
function U.elementToPrettyString(root)
    local lines,size,state={},0,{nodes=0}
    local function line(s)
        size=size+#s+2
        assert(size<=4194304,'XML output size limit')
        lines[#lines+1]=s
    end
    local function build(node,depth)
        scoped(state,depth)
        local tag=nameOf(node.name)
        local indent=string.rep('    ',depth)
        local start={indent,'<',tag}
        local keys={}
        for k in pairs(node.attr) do keys[#keys+1]=nameOf(k) end
        assert(#keys<=32,'XML attribute count')
        table.sort(keys)
        for _,k in ipairs(keys) do
            local value=escape(node.attr[k]):gsub('\r','&#13;'):gsub('\n','&#10;'):gsub('\t','&#9;')
            start[#start+1]=' '..k..'="'..value..'"'
        end
        local open=table.concat(start)
        if #node.children==0 then
            if node.text=='' then line(open..'/>')
            else line(open..'>'..escape(node.text)..'</'..tag..'>') end
            return
        end
        assert(not node.text:find('%S'),'mixed text and element content')
        line(open..'>')
        for _,child in ipairs(node.children) do build(child,depth+1) end
        line(indent..'</'..tag..'>')
    end
    build(root,0)
    return table.concat(lines,'\r\n')..'\r\n'
end
function U.elementToPrettyStringSafe(node)
    local ok,result=api.protectedCall(U.elementToPrettyString,node)
    if ok then return result end
end
local styleWatch={}
function api.watchStyleXML(path,fn,previous)
    local address=key(path)
    if previous and styleWatch[address]~=previous then return end
    styleWatch[address]=fn
    api.watchMapResource(address,fn,previous)
end
function U.write(document,path)
    local address=key(path)
    assert(not api.mapResource(address),'cannot replace staged XML')
    local image=U.elementToPrettyString(assert(document:getDocumentElement(),'missing root'))
    assert(parse(image),'invalid XML output')
    images[address]=image
    if styleWatch[address] then styleWatch[address]() end
    if api.animDocumentChanged then api.animDocumentChanged(address) end
end
function U.tryWrite(document,path)
    local ok=api.protectedCall(U.write,document,path)
    return ok
end
"#;
