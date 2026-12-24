use super::{Lua,Table,ChunkMode};
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    lua.load(CELLS).set_mode(ChunkMode::Text).call::<()>(api.clone())
}
const CELLS:&str=r#"
local api=...
local floor,min,max=math.floor,math.min,math.max
local function key(x,y) return x..','..y end
local function valid(x,y) return x>=0 and x<8 and y>=0 and y<8 end
local function lookup(map,x,y)
    if map.live then return api.retainedChunk(x,y) end
    return map.source and map.source:getChunk(x,y)
end
local cell={}
local function makeCell(map,x,y)
    return setmetatable({wx=x,wy=y,owner=map,soft={},isLoaded=false},{__index=cell})
end
function cell:getWX() return self.wx end
function cell:getWY() return self.wy end
function cell:getChunk(x,y)
    if not valid(x,y) then return end
    return self.soft[y*8+x] or lookup(self.owner,self.wx*8+x,self.wy*8+y)
end
function cell:Unload()
    self.isLoaded=false
    self.soft={}
end
local function refresh(c)
    c.isLoaded=next(c.soft)~=nil
    if c.isLoaded then return end
    for i=0,63 do
        if c:getChunk(i%8,floor(i/8)) then c.isLoaded=true return end
    end
end

local order={}
function order:init()
    local players=getOnlinePlayers()
    self.pos={}
    for i=0,players:size()-1 do
        local p=players:get(i)
        self.pos[#self.pos+1]={p:getX(),p:getY(),p.onlineChunkGridWidth}
    end
end
function order:distToCell(x,y,c)
    local l,t=c.wx*64,c.wy*64
    local a=x-min(l+64,max(l,x))
    local b=y-min(t+64,max(t,y))
    return a*a+b*b
end
function order:compare(a,b)
    local left,right=math.huge,math.huge
    for _,p in ipairs(self.pos) do
        left=min(left,self:distToCell(p[1],p[2],a))
        right=min(right,self:distToCell(p[1],p[2],b))
    end
    return left==right and 0 or left<right and -1 or 1
end
local function comparator() return setmetatable({pos={}},{__index=order}) end
local map={}
local function instance(live)
    return setmetatable({live=live,cells={},now={},rank=comparator()},{__index=map})
end
function map:toServerCellX(x) return x*4 end
map.toServerCellY=map.toServerCellX
function map:toWorldCellX(x) return floor(x/4) end
map.toWorldCellY=map.toWorldCellX
function map:worldSquareToServerCellXY(x) return floor(x/64) end
function map:worldChunkToServerCellXY(x) return floor(x/8) end
function map:getMinX() local g=self.grid or api.metaGrid return (g:getMinX() or 0)*4 end
function map:getMinY() local g=self.grid or api.metaGrid return (g:getMinY() or 0)*4 end
function map:getMaxX() local g=self.grid or api.metaGrid return ((g:getMaxX() or -1)+1)*4-1 end
function map:getMaxY() local g=self.grid or api.metaGrid return ((g:getMaxY() or -1)+1)*4-1 end
function map:init(grid,private)
    if self.live and grid~=api.metaGrid then return end
    self.grid=grid
    if not self.live then self.source=private end
    self.width=self:getMaxX()-self:getMinX()+1
    self.height=self:getMaxY()-self:getMinY()+1
    self.cells,self.now={},{}
end
function map:isInvalidCell(x,y)
    if x<0 or y<0 then return true end
    if self.live then
        return x>self:getMaxX()-self:getMinX() or y>self:getMaxY()-self:getMinY()
    end
    return x>=(self.width or 0) or y>=(self.height or 0)
end
local function obtain(m,x,y,create)
    local k=key(x,y)
    local c=m.cells[k]
    if not c then
        c=makeCell(m,x,y)
        refresh(c)
        if not create and not c.isLoaded then return end
        m.cells[k]=c
    else refresh(c) end
    return c
end
function map:getCell(x,y)
    if self:isInvalidCell(x,y) then return end
    return obtain(self,x+self:getMinX(),y+self:getMinY(),false)
end
function map:getChunk(x,y)
    local cx,cy=floor(x/8),floor(y/8)
    local c=self.cells[key(cx,cy)]
    if c then return c:getChunk(x%8,y%8) end
    return lookup(self,x,y)
end
function map:getGridSquare(x,y,z)
    if type(x)=='table' then x,y,z=floor(x.x),floor(x.y),floor(x.z) end
    if z< -32 or z>31 then return end
    local ch=self:getChunk(floor(x/8),floor(y/8))
    if ch then return ch:getGridSquare(x%8,y%8,z) end
end
function map:setGridSquare(x,y,z,s)
    if self.live then return end
    local ch=self:getChunk(floor(x/8),floor(y/8))
    if ch and ch.setSquare then ch:setSquare(x%8,y%8,z,s) end
end
function map:setSoftResetChunk(ch)
    if self.live then return end
    local x,y=floor(ch.wx/8),floor(ch.wy/8)
    if self:isInvalidCell(x-self:getMinX(),y-self:getMinY()) then return end
    local c=obtain(self,x,y,true)
    c.soft[ch.wy%8*8+ch.wx%8]=ch
    c.isLoaded=true
end
function map:clearSoftResetChunk(ch)
    if self.live then return end
    local c=self.cells[key(floor(ch.wx/8),floor(ch.wy/8))]
    local i=ch.wy%8*8+ch.wx%8
    if c and c.soft[i]==ch then c.soft[i]=nil refresh(c) end
end
function map:loadOrKeepRelevent(x,y)
    if self:isInvalidCell(x,y) then return end
    local a,b=x+self:getMinX(),y+self:getMinY()
    if a==-1 and b==-1 then return end
    local c=obtain(self,a,b,true)
    self.now[c]=true
end
function map:importantAreaIn(a,b)
    self:loadOrKeepRelevent(a-self:getMinX(),b-self:getMinY())
end
function map:characterIn(a,b,width)
    local l,t,r,d
    if type(a)=='table' then
        local half=floor(a.onlineChunkGridWidth/2)*8
        l,t=floor((a:getX()-half)/64),floor((a:getY()-half)/64)
        r,d=floor((a:getX()+half)/64),floor((a:getY()+half)/64)
    else
        local half=floor(width/2)*8
        local cx,cy=floor(a/8),floor(b/8)
        local x,y=(a-math.modf(a/8)*8)*8,(b-math.modf(b/8)*8)*8
        l,t=cx-(x<half and 1 or 0),cy-(y<half and 1 or 0)
        r,d=cx+(x>64-half and 1 or 0),cy+(y>64-half and 1 or 0)
    end
    for y=t,d do for x=l,r do self:importantAreaIn(x,y) end end
end
function map:outsidePlayerInfluence(c)
    local x,y=c.wx*64,c.wy*64
    for _,p in ipairs(self.rank.pos) do
        local radius=(floor(p[3]/2)+2)*8
        local function edge(a,v) return math.abs(v-a)<=radius or math.abs(v-a-64)<=radius end
        if edge(x,p[1]) and edge(y,p[2]) then return false end
    end
    return true
end
function map:preupdate()
    self.rank:init()
    self.now={}
    local queued={}
    for _,c in pairs(self.cells) do if not c.isLoaded then queued[#queued+1]=c end end
    table.sort(queued,function(a,b) return self.rank:compare(a,b)<0 end)
    for _,c in ipairs(queued) do refresh(c) end
end
function map:postupdate()
    for k,c in pairs(self.cells) do
        if self.now[c] or not self:outsidePlayerInfluence(c) then refresh(c)
        else
            if not c.isLoaded then c.cancelLoading=true c.loadingWasCancelled=true end
            c:Unload()
            self.cells[k]=nil
        end
    end
end
ServerMap=ServerMap or {}
local active=ServerMap.instance or {}
for n,v in pairs(instance(true)) do active[n]=v end
ServerMap.instance=setmetatable(active,{__index=map})
function ServerMap.new() return instance(false) end
function ServerMap.getGridSquare(v) return active:getGridSquare(v) end
ServerMap.DistToCellComparator={new=comparator}
ServerMap.ServerCell={new=function() return makeCell(active,0,0) end}
"#;
