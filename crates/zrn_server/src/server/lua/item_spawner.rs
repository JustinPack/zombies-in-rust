use super::{ChunkMode,Lua,Table};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(SPAWNER).set_mode(ChunkMode::Text).call::<()>(api.clone())
}

const SPAWNER:&str=r#"
local api=...
-- Counters, report text, and saved images stay in this VM. Tracker
-- filenames never identify host files or live world statistics.
local groups,tracker={},{}
local function i32(n) return (n+2147483648)%4294967296-2147483648 end
function tracker.get(group,key)
    if key==nil then group,key='',group end
    local entries=groups[group]
    return entries and entries[key] or 0
end
function tracker.set(group,key,n)
    if n==nil then group,key,n='',group,key end
    if group==nil or key==nil or not key:find('%S') then return end
    local entries=groups[group] or {}
    entries[key]=i32(n)
    groups[group]=entries
end
function tracker.adj(group,key,n)
    if n==nil then group,key,n='',group,key end
    tracker.set(group,key,tracker.get(group,key)+n)
end
function tracker.inc(group,key)
    if key==nil then group,key='',group end
    tracker.adj(group,key,1)
end
function tracker.dec(group,key)
    if key==nil then group,key='',group end
    tracker.adj(group,key,-1)
end
tracker.DEFAULT,tracker.ITEMS,tracker.CONTAINERS,tracker.STATS='','Item Spawns','Container Rolls','Stats'
local function enum(name) return api.enumClass('zombie.iso.InstanceTracker$'..name) end
setmetatable(tracker,{__index=function(self,k)
    if k=='Format' or k=='Sort' then
        local value=enum(k)
        rawset(self,k,value)
        return value
    end
end,__metatable=false})
function tracker.new() return setmetatable({},{__index=tracker,__metatable=false}) end
local function mode(v) return type(v)=='table' and v:name() or v end
local function keys(entries)
    local result={}
    for name in pairs(entries) do result[#result+1]=name end
    return result
end
function tracker.sort(group,order)
    local counts=assert(groups[group],'missing tracker group')
    local names=keys(counts)
    local rank=mode(order)
    if rank=='KEY' then table.sort(names)
    elseif rank=='COUNT' then
        local index={}
        for i,key in ipairs(names) do index[key]=i end
        table.sort(names,function(a,b)
            if counts[a]==counts[b] then return index[a]<index[b] end
            return counts[a]>counts[b]
        end)
    end
    local list=ArrayList.new()
    for _,key in ipairs(names) do list:add(key) end
    return list
end
function tracker.exportGroup(group,format,order)
    if not groups[group] then return '' end
    local list=tracker.sort(group,order)
    local csv=mode(format)=='CSV'
    local lines={}
    if not csv then lines[1]='['..group..'] ; '..list:size()..' entries\r\n' end
    for i=0,list:size()-1 do
        local key=list:get(i)
        local prefix=csv and group..','..key..',' or key..' = '
        lines[#lines+1]=prefix..tracker.get(group,key)..'\r\n'
    end
    return table.concat(lines)..'\r\n'
end
local reports,saved={},{}
function tracker.exportFile(list,name,format,order)
    assert(not name:find('..',1,true),'invalid tracker report path')
    if not name:find('%S') or name:match('^[/\\]') or name:find('[:%z]') then return end
    local all={}
    if list and list.size then for i=0,list:size()-1 do all[#all+1]=list:get(i) end
    elseif list then for _,key in ipairs(list) do all[#all+1]=key end end
    if #all==0 then all=keys(groups) end
    local lines={}
    if mode(format)=='CSV' then lines[1]='group,key,count\r\n' end
    for _,group in ipairs(all) do lines[#lines+1]=tracker.exportGroup(group,format,order) end
    local text=table.concat(lines)
    reports[name]=text
    return text
end
function api.trackerReport(name) return reports[name] end
local function noSave() return getCore().isNoSave and getCore():isNoSave() end
local function scope() return ZomboidFileSystem.instance:getCurrentSaveDir() end
function tracker.save(target)
    if isClient() or noSave() then return end
    local size=8
    for group,data in pairs(groups) do
        assert(#group<=32767,'tracker group too long')
        size=size+6+#group
        for key in pairs(data) do
            assert(#key<=32767,'tracker key too long')
            size=size+6+#key
        end
    end
    local out=api.entityBuffer(size)
    out:putInt(251)
    out:putInt(#keys(groups))
    for group,data in pairs(groups) do
        GameWindow.WriteString(out,group)
        out:putInt(#keys(data))
        for key,count in pairs(data) do GameWindow.WriteString(out,key) out:putInt(count) end
    end
    if target then api.putSaveImages(target,{{'iTrack.bin',out}}) end
    out:flip()
    saved[scope()]=out
    tracker.exportFile({tracker.ITEMS,tracker.CONTAINERS},'ItemTracker.log',tracker.Format.TEXT,tracker.Sort.KEY)
end
function tracker.load(target)
    if noSave() then groups={} return end
    local src
    if target then src=target:get('iTrack.bin') else src=saved[scope()] end
    if not src then groups={} return end
    local input=api.bufferCursor(src)
    local staged={}
    local version,num=input:getInt(),input:getInt()
    assert(version>=0 and version<=251 and num>=0 and num<=input:remaining()/6,'invalid tracker header')
    for i=1,num do
        local group=input:getUTF()
        local counts={}
        local n=input:getInt()
        assert(n>=0 and n<=input:remaining()/6,'invalid tracker entry count')
        for j=1,n do
            local key,value=input:getUTF(),input:getInt()
            if key:find('%S') then counts[key]=value end
        end
        staged[group]=counts
    end
    assert(input:remaining()==0,'trailing tracker data')
    groups=staged
end
InstanceTracker=tracker
api.instanceTracker=tracker
local function inc(v,n)
    if v then tracker.adj('Item Spawns',v:getFullType(),n) end
end
function api.scriptMethods:getNumSpawned()
    return tracker.get('Item Spawns',self:getScriptObjectFullType())
end
local function spawnItems(value,n,container)
    if not api.isScratchContainer(container) then return ArrayList.new() end
    if type(value)~='string' and not api.editablePreview(value) then return ArrayList.new() end
    local result=container:AddItems(value,n)
    if not result:isEmpty() then inc(result:get(0),result:size()) end
    return result
end
local function fillBag(v)
    local inv=v:getInventory()
    if not inv or not api.isScratchContainer(inv) then return end
    local picker=ItemPickerJava
    if not picker or not picker.containers or not api.rollContainerItem then return end
    local kind=v:getType()
    if not picker.containers:containsKey(kind) then return end
    local dist=picker:getItemPickerContainers():get(kind)
    if not dist then return end
    api.rollContainerItem(v,nil,dist)
    api.fire('OnFillContainer','Container',kind,inv)
end
local function spawnItem(value,destination,x,y,z,fill)
    if not destination or not value then return nil end
    local bag=api.isScratchContainer(destination)
    if not bag and not api.isDropSquare(destination) then return nil end
    local v=value
    if type(value)=='string' then v=InventoryItemFactory.CreateItem(value) end
    if not v or not api.editablePreview(v) then return nil end
    if type(x)=='boolean' then fill,x=x,nil end
    if bag then
        if not destination:isItemAllowed(v) or destination:AddItem(v)~=v then return nil end
    else
        if destination:AddWorldInventoryItem(v,x or 0,y or 0,z or 0)~=v then return nil end
        local drop=v:getWorldItem()
        if drop then drop:setIgnoreRemoveSandbox(true) end
    end
    inc(v,1)
    if fill~=false then fillBag(v) end
    if v.setAutoAge then
        v:setAutoAge()
        if bag then v:setAutoAge() end
    end
    return v
end
api.spawnItem,api.spawnItems=spawnItem,spawnItems
ItemSpawner={spawnItem=spawnItem,spawnItems=spawnItems}
"#;
