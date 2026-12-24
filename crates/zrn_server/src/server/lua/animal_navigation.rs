//! Detached path queries read polygon snapshots. The navigator never transfers
//! ownership of a square or moves a live actor.
use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua:&Lua, api:&Table) -> mlua::Result<()> {
    lua.load(NAVIGATION).set_mode(ChunkMode::Text).call::<()>(api)
}

const NAVIGATION:&str = r#"
local api=...
local abs,min,max,floor=math.abs,math.min,math.max,math.floor
local function object(t,fields) return setmetatable(fields or {},{__index=t,__metatable=false}) end
local function equal(a,b,eps)
    return abs(a.x-b.x)<=eps and abs(a.y-b.y)<=eps
end
local function distance(a,b)
    local x,y=a.x-b.x,a.y-b.y
    return x*x+y*y
end
local function edge(mesh,t,e)
    return mesh.triangles:get(t+e),mesh.triangles:get(t+(e+1)%3)
end
local function packed(i,t)
    local value=(i%65536)*65536+t%65536
    return value<2147483648 and value or value-4294967296
end
local function unpacked(v) return floor(v/65536)%65536,v%65536 end
local Mesh,MeshList,Connection={},{},{}
local columns={'polygon','triangles','adjacentTriangles','trianglesOnBoundaries','edgesOnBoundaries'}
function Mesh.new()
    local m=object(Mesh,{offMeshConnections=ArrayList.new(),offMeshDone=false,centroidX=0,centroidY=0})
    for _,name in ipairs(columns) do m[name]=ArrayList.new() end
    return m
end
function Mesh:initFrom(other)
    self.zone,self.meshList=other.zone,other.meshList
    self.centroidX,self.centroidY=other.centroidX,other.centroidY
    for _,name in ipairs(columns) do self[name]:addAll(other[name]) end
end
function Mesh:isSameEdge(a,b,c,d)
    return equal(a,c,0.01) and equal(b,d,0.01) or equal(a,d,0.01) and equal(b,c,0.01)
end
function Mesh:isEdgeOnBoundary(a,b)
    local polygon=self.polygon
    for i=0,polygon:size()-1 do
        local c,d=polygon:get(i),polygon:get((i+1)%polygon:size())
        if equal(a,c,0) and equal(b,d,0) or equal(a,d,0) and equal(b,c,0) then return true end
    end
    return false
end
function Mesh:getSharedEdge(tri,index,other)
    local a,b=edge(self,tri,index)
    for j=0,2 do if self:isSameEdge(a,b,edge(self,other,j)) then return j end end
    return -1
end
function Mesh:initEdges()
    self.edgesOnBoundaries:clear()
    self.trianglesOnBoundaries:clear()
    for t=0,self.triangles:size()-1,3 do
        local mask=0
        for e=0,2 do if self:isEdgeOnBoundary(edge(self,t,e)) then mask=mask+2^e end end
        if mask>0 then self.edgesOnBoundaries:add(mask) self.trianglesOnBoundaries:add(t) end
    end
end
function Mesh:initAdjacentTriangles(tri)
    if tri==nil then
        for t=0,self.triangles:size()-1,3 do self:initAdjacentTriangles(t) end
        return
    end
    local adj=self.adjacentTriangles
    local first=adj:size()
    for e=0,2 do adj:add(-1) end
    for t=0,self.triangles:size()-1,3 do
        if t~=tri then
            for e=0,2 do
                local other=self:getSharedEdge(tri,e,t)
                if other>=0 then adj:set(first+e,packed(t,other)) break end
            end
        end
    end
end
function Mesh:initFromZone(zone)
    local triangles=zone:getPolygonTriangles()
    assert(triangles and #triangles>0 and #triangles%6==0 and #triangles<=65532
        and self.triangles:isEmpty() and zone.points:size()%2==0,'invalid animal zone polygon')
    self.zone=zone
    for i=0,zone.points:size()-1,2 do
        self.polygon:add(Vector2f.new(zone.points:get(i),zone.points:get(i+1)))
    end
    local x0,y0,x1,y1=math.huge,math.huge,0,0
    for i=1,#triangles,2 do
        local p=Vector2f.new(triangles[i],triangles[i+1])
        self.triangles:add(p)
        x0,y0,x1,y1=min(x0,p.x),min(y0,p.y),max(x1,p.x),max(y1,p.y)
    end
    self:initEdges()
    self:initAdjacentTriangles()
    self.centroidX,self.centroidY=(x1-x0)/2,(y1-y0)/2
end
function Mesh.testPointInTriangle(px,py,pz,ax,ay,az,bx,by,bz,cx,cy,cz)
    local ux,uy,uz,vx,vy,vz=bx-ax,by-ay,bz-az,cx-ax,cy-ay,cz-az
    local x,y,z=px-ax,py-ay,pz-az
    local uu,uv,vv=ux*ux+uy*uy+uz*uz,ux*vx+uy*vy+uz*vz,vx*vx+vy*vy+vz*vz
    local pu,pv=x*ux+y*uy+z*uz,x*vx+y*vy+z*vz
    local s,t=pu*vv-pv*uv,pv*uu-pu*uv
    return s>=0 and t>=0 and s+t<uu*vv-uv*uv
end
function Mesh:getTriangleAt(x,y)
    local list=self.triangles
    for t=0,list:size()-1,3 do
        local a,b,c=list:get(t),list:get(t+1),list:get(t+2)
        if Mesh.testPointInTriangle(x,y,0,a.x,a.y,0,b.x,b.y,0,c.x,c.y,0) then return t end
    end
    return -1
end
function Mesh:pickRandomPointInTriangle(t,out)
    local a,b,c=self.triangles:get(t),self.triangles:get(t+1),self.triangles:get(t+2)
    local u,v=ZombRandFloat(0.01,0.99),ZombRandFloat(0.01,0.99)
    if u+v>1 then u,v=1-u,1-v end
    return out:set(a.x+u*(b.x-a.x)+v*(c.x-a.x),a.y+u*(b.y-a.y)+v*(c.y-a.y))
end
function Mesh:pickRandomPoint(out)
    return self:pickRandomPointInTriangle(ZombRand(self.triangles:size()/3)*3,out)
end
function Mesh:indexOf() return self.meshList:indexOf(self) end
function Connection.new() return object(Connection,{edge1=Vector2f.new(),edge2=Vector2f.new()}) end
function Mesh:addConnection(t,e,target,u,f,p,q)
    assert(target~=self,'self link in animal mesh')
    local link=Connection.new()
    link.triFrom,link.edgeFrom,link.meshTo,link.triTo,link.edgeTo=t,e,target,u,f
    link.edge1:set(p)
    link.edge2:set(q)
    self.offMeshConnections:add(link)
end
function Mesh:gatherConnectedMeshes(added)
    local pending={{self,0}}
    while #pending>0 do
        local cursor=pending[#pending]
        local list=cursor[1].offMeshConnections
        if cursor[2]>=list:size() then pending[#pending]=nil
        else
            local m=list:get(cursor[2]).meshTo
            cursor[2]=cursor[2]+1
            if not added:contains(m) then added:add(m) pending[#pending+1]={m,0} end
        end
    end
end
local function axisEdge(m,t,axis,value)
    for e=0,2 do
        local a,b=edge(m,t,e)
        if abs(a[axis]-b[axis])<0.001 and abs(a[axis]-value)<0.001 then return e end
    end
    return -1
end
function Mesh:getTriangleEdgeOnX(t,x) return axisEdge(self,t,'x',x) end
function Mesh:getTriangleEdgeOnY(t,y) return axisEdge(self,t,'y',y) end
function Mesh:getEdgeMidPointX(t,e) local a,b=edge(self,t,e) return (a.x+b.x)/2 end
function Mesh:getEdgeMidPointY(t,e) local a,b=edge(self,t,e) return (a.y+b.y)/2 end
function MeshList.new() return object(MeshList,{z=0,meshes=ArrayList.new()}) end
function MeshList:size() return self.meshes:size() end
function MeshList:get(index) return self.meshes:get(index) end
function MeshList:indexOf(m) return self.meshes:indexOf(m) end
function MeshList:getTriangleAt(x,y)
    for i=0,self:size()-1 do
        local t=self:get(i):getTriangleAt(x,y)
        if t>=0 then return packed(i,t) end
    end
    return -1
end
function MeshList:getMeshAt(x,y,z)
    local key=self:getTriangleAt(x,y)
    if key~=-1 then return self:get((unpacked(key))) end
end
local Envelope,Orientation,Intersection={},{},{NO_INTERSECTION=0,POINT_INTERSECTION=1,COLLINEAR_INTERSECTION=2}
function Envelope.intersects(a,b,c,d)
    d=d or c
    return min(a.x,b.x)<=max(c.x,d.x) and max(a.x,b.x)>=min(c.x,d.x)
        and min(a.y,b.y)<=max(c.y,d.y) and max(a.y,b.y)>=min(c.y,d.y)
end
function Orientation.signum(x) return x>0 and 1 or x<0 and -1 or 0 end
function Orientation.orientationIndexFilter(a,b,c)
    local left,right=(a.x-c.x)*(b.y-c.y),(a.y-c.y)*(b.x-c.x)
    local d=left-right
    if left*right>0 and abs(d)<1e-15*abs(left+right) then return 2 end
    return Orientation.signum(d)
end
function Orientation.index(a,b,c)
    local n=Orientation.orientationIndexFilter(a,b,c)
    if n<=1 then return n end
    return Orientation.signum((b.x-a.x)*(c.y-b.y)-(b.y-a.y)*(c.x+b.x))
end
function Intersection.computeCollinearIntersection(a,b,c,d,p,q)
    local cIn,dIn=Envelope.intersects(a,b,c),Envelope.intersects(a,b,d)
    local aIn,bIn=Envelope.intersects(c,d,a),Envelope.intersects(c,d,b)
    local u,v,count
    if cIn and dIn then u,v,count=c,d,2
    elseif aIn and bIn then u,v,count=a,b,2
    elseif (cIn or dIn) and (aIn or bIn) then
        u,v=cIn and c or d,aIn and a or b
        count=equal(u,v,0) and 1 or 2
    else return 0 end
    if p and q then p:set(u) q:set(v) end
    return count
end
function Intersection.computeIntersection(a,b,c,d,p,q)
    if not Envelope.intersects(a,b,c,d) or Orientation.index(a,b,c)~=0 or Orientation.index(a,b,d)~=0
        or Orientation.index(c,d,a)~=0 or Orientation.index(c,d,b)~=0 then return 0 end
    return Intersection.computeCollinearIntersection(a,b,c,d,p,q)
end
local Low,High={},{}
local navigator
local Paths={Mesh=Mesh,MeshList=MeshList,OffMeshConnection=Connection,Envelope=Envelope,
    Orientation=Orientation,RobustLineIntersector=Intersection,LowLevelAStar=Low,HighLevelAStar=High}
function Paths.new()
    local list=MeshList.new()
    return object(Paths,{meshList=list,meshZoneHashMap={},zoneMeshHashMap={},cdAStar=Low.new(list)})
end
function Paths.getInstance()
    if not navigator then navigator=Paths.new() end
    return navigator
end
function Paths:createMeshesFromZonesInArea(x,y,width,height,grid)
    local cell=(grid or api.metaGrid):getCellData(math.modf((x+300)/300),math.modf((y+300)/300))
    if not cell then return end
    local list=self.meshList
    for i=0,cell:getAnimalZonesSize()-1 do
        local zone=cell:getAnimalZone(i)
        local m=self.zoneMeshHashMap[zone]
        if not m and zone:getPolygonTriangles() then
            m=Mesh.new()
            m.meshList=list
            m:initFromZone(zone)
            self.meshZoneHashMap[m],self.zoneMeshHashMap[zone]=zone,m
        end
        if m and list:indexOf(m)<0 then
            assert(list:size()<65535,'animal mesh list too large')
            list.meshes:add(m)
        end
    end
    for i=0,list:size()-1 do
        local m=list:get(i)
        m.offMeshConnections:clear()
        m.offMeshDone=false
    end
end
function Low.new(list) return object(Low,{meshList=list,nodeMap={}}) end
function Low:setMeshList(list) self.meshList=list end
function Low:makeKey(i,t) return packed(i,t) end
function Low:triFromKey(k) return floor(k/256)%65536 end
function Low:edgeFromKey(k) return k%256 end
function Low:packEdges(e,f) return f*256+e end
function Low:unpackEdge1(k) return k%256 end
function Low:unpackEdge2(k) return floor(k/256)%256 end
function Low:isPointEqual(p,q) return abs(p.x-q.x)<0.001 and abs(p.y-q.y)<0.001 end
function Low:isPointEqualToAnyOf2(a,b,c) return self:isPointEqual(a,b) or self:isPointEqual(a,c) end
function Low:isPointEqualToAnyOf3(a,b,c,d)
    return self:isPointEqualToAnyOf2(a,b,c) or self:isPointEqual(a,d)
end
function Low:anyTwoPointsEqual(a,b,c,d,e,f)
    local bc=self:isPointEqualToAnyOf3(b,d,e,f)
    local ac=self:isPointEqualToAnyOf3(a,d,e,f)
    return ac and bc or (ac or bc) and self:isPointEqualToAnyOf3(c,d,e,f)
end
function Low:getSharedEdge(m,t,n,u,from,to,p,q)
    for i=0,2 do
        local a,b=edge(m,t,i)
        if from then from:set(a) to:set(b) end
        for j=0,2 do
            local c,d=edge(n,u,j)
            if Intersection.computeIntersection(a,b,c,d,p,q)==2 then return self:packEdges(i,j) end
        end
    end
    return -1
end
local function eachBoundary(m,fn)
    for j=0,m.trianglesOnBoundaries:size()-1 do
        local t,mask=m.trianglesOnBoundaries:get(j),m.edgesOnBoundaries:get(j)
        for e=0,2 do if floor(mask/2^e)%2==1 and fn(t,e) then break end end
    end
end
function Low:findOverlappingEdges(m,t,e,other)
    if not other then
        local list=t
        eachBoundary(m,function(u,f)
            for i=0,list:size()-1 do
                local n=list:get(i)
                if m~=n then self:findOverlappingEdges(m,u,f,n) end
            end
        end)
        return
    end
    local a,b=edge(m,t,e)
    local p,q=Vector2f.new(),Vector2f.new()
    eachBoundary(other,function(u,f)
        local c,d=edge(other,u,f)
        if Intersection.computeIntersection(a,b,c,d,p,q)==2 then
            m:addConnection(t,e,other,u,f,p,q)
            return true
        end
    end)
end
function Low:initOffMeshConnections(m)
    if m.offMeshDone then return end
    m.offMeshConnections:clear()
    if not m.trianglesOnBoundaries:isEmpty() then self:findOverlappingEdges(m,m.meshList) end
    m.offMeshDone=true
end
-- The two searches share the frontier, but never share node identities. A
-- later call cannot mutate the path or parent chain from an earlier query.
local triangleNode,meshNode,triangleGoal,meshGoal={},{},{},{}
local function attachNodes(node,goal)
    local nextId=0
    function node.new()
        nextId=nextId+1
        return object(node,{id=nextId})
    end
    function node:keyCode() return self.id end
    function node:getParent() return self.parent end
    function node:setParent(other) self.parent=other end
    function node:c(other)
        local dx,dy=self:getX()-other:getX(),self:getY()-other:getY()
        return math.sqrt(dx*dx+dy*dy)
    end
    function node:h() return self:c(self.astar.goalNode.searchNode) end
    function node:getSuccessors(out) self.astar:getSuccessors(self,out) end
    function goal.new() return object(goal) end
    function goal:inGoal(other) return other==self.searchNode end
end
attachNodes(triangleNode,triangleGoal)
attachNodes(meshNode,meshGoal)
Paths.LowLevelSearchNode,Paths.LowLevelGoalNode=triangleNode,triangleGoal
Paths.HighLevelSearchNode,Paths.HighLevelGoalNode=meshNode,meshGoal
function meshGoal:init(node) self.searchNode=node return self end
function meshNode:getX() return self.mesh.centroidX end
function meshNode:getY() return self.mesh.centroidY end
function meshNode:getZ() return self.mesh.meshList.z end
local function centroid(n,k)
    local list,t=n.meshList:get(n.meshIdx).triangles,n.triangleIdx
    return (list:get(t)[k]+list:get(t+1)[k]+list:get(t+2)[k])/3
end
function triangleNode:getCentroidX() return centroid(self,'x') end
function triangleNode:getCentroidY() return centroid(self,'y') end
function triangleNode:getEdgeMidPointX()
    if self.edgeIdx==-1 then return self:getCentroidX() end
    return self.meshList:get(self.meshIdx):getEdgeMidPointX(self.triangleIdx,self.edgeIdx)
end
function triangleNode:getEdgeMidPointY()
    if self.edgeIdx==-1 then return self:getCentroidY() end
    return self.meshList:get(self.meshIdx):getEdgeMidPointY(self.triangleIdx,self.edgeIdx)
end
function triangleNode:getX() return self.x==self.x and self.x or self:getEdgeMidPointX() end
function triangleNode:getY() return self.y==self.y and self.y or self:getEdgeMidPointY() end
function triangleNode:getZ() return self.meshList.z end
local function cheaper(a,b) return a.f<b.f or a.f==b.f and a.id<b.id end
local function shortest(start,goal)
    local queue,serial,rows,best={},0,ArrayList.new(),{}
    local function push(v,g)
        serial=serial+1
        best[v]=g
        local row={node=v,f=g+v:h(),g=g,id=serial}
        local i=#queue+1
        while i>1 do
            local parent=floor(i/2)
            if not cheaper(row,queue[parent]) then break end
            queue[i]=queue[parent]
            i=parent
        end
        queue[i]=row
    end
    local function pop()
        local first,last=queue[1],table.remove(queue)
        if #queue>0 then
            local i=1
            while i*2<=#queue do
                local c=i*2
                if c<#queue and cheaper(queue[c+1],queue[c]) then c=c+1 end
                if not cheaper(queue[c],last) then break end
                queue[i],i=queue[c],c
            end
            queue[i]=last
        end
        return first
    end
    push(start,0)
    while #queue>0 do
        local row=pop()
        local n=row.node
        if row.g==best[n] then
            if goal:inGoal(n) then
                local reverse,path={},ArrayList.new()
                while n do reverse[#reverse+1]=n n=n:getParent() end
                for i=#reverse,1,-1 do path:add(reverse[i]) end
                return path
            end
            rows:clear()
            n:getSuccessors(rows)
            for i=0,rows:size()-1 do
                local nextNode=rows:get(i)
                local cost=row.g+n:c(nextNode)
                if not best[nextNode] or cost<best[nextNode] then
                    nextNode:setParent(n)
                    push(nextNode,cost)
                end
            end
        end
    end
end
function High.new(list) return object(High,{meshList=list,nodeMap={},links=Low.new(list)}) end
function High:getSearchNode(mesh)
    local n=self.nodeMap[mesh]
    if not n then
        n=meshNode.new()
        n.astar,n.mesh=self,mesh
        self.nodeMap[mesh]=n
    end
    return n
end
function High:addSuccessor(mesh,out)
    local n=self:getSearchNode(mesh)
    if not out:contains(n) then out:add(n) end
end
function High:getSuccessors(n,out)
    self.links:initOffMeshConnections(n.mesh)
    local links=n.mesh.offMeshConnections
    for i=0,links:size()-1 do self:addSuccessor(links:get(i).meshTo,out) end
end
function High:findPath(x,y,z,tx,ty,tz)
    local start=self.meshList:getMeshAt(x,y,z)
    local finish=self.meshList:getMeshAt(tx,ty,tz)
    if not start or not finish then return nil end
    self.nodeMap={}
    self.initialNode=self:getSearchNode(start)
    self.goalNode=meshGoal.new():init(self:getSearchNode(finish))
    local path=shortest(self.initialNode,self.goalNode)
    self.nodeMap={}
    return path
end
local function triangleNodeAt(astar,list,i,t,e,x,y)
    local n=triangleNode.new()
    n.astar,n.meshList,n.meshIdx,n.triangleIdx,n.edgeIdx=astar,list,i,t,e
    n.x,n.y=x,y
    return n
end
function Low:getSearchNode(list,i,t,e)
    local key=self:makeKey(i,t)
    local n=self.nodeMap[key]
    if not n then
        n=triangleNodeAt(self,list,i,t,e)
        if e==-1 then n.x,n.y=n:getCentroidX(),n:getCentroidY() end
        self.nodeMap[key]=n
    end
    return n
end
function Low:addSuccessor(list,i,t,e,x,y,out)
    local existing=self.nodeMap[self:makeKey(i,t)]
    local n=self:getSearchNode(list,i,t,e)
    if not out:contains(n) then
        if not existing then n.x,n.y=x,y end
        out:add(n)
    end
end
function Low:getSuccessors(n,out)
    out:clear()
    local list,i,t=n.meshList,n.meshIdx,n.triangleIdx
    local m=list:get(i)
    for e=0,2 do
        local v=m.adjacentTriangles:get(t+e)
        if v~=-1 then
            local u,f=unpacked(v)
            self:addSuccessor(list,i,u,f,nil,nil,out)
        end
    end
    local goal=self.goalNode.searchNode
    if list==goal.meshList and i==goal.meshIdx and t==goal.triangleIdx and n~=goal then out:add(goal) end
    self:initOffMeshConnections(m)
    for j=0,m.offMeshConnections:size()-1 do
        local link=m.offMeshConnections:get(j)
        if link.triFrom==t then
            local dest,a,b=link.meshTo,link.edge1,link.edge2
            self:addSuccessor(dest.meshList,dest:indexOf(),link.triTo,link.edgeTo,(a.x+b.x)/2,(a.y+b.y)/2,out)
        end
    end
end
function Low:triarea2(a,b,c) return (c.x-a.x)*(b.y-a.y)-(b.x-a.x)*(c.y-a.y) end
function Low:getPortalEdges(nodes)
    local result=ArrayList.new()
    local function pair(x,y,x2,y2,z)
        result:add(Vector3f.new(x,y,z))
        result:add(Vector3f.new(x2,y2,z))
    end
    local function point(n) pair(n:getX(),n:getY(),n:getX(),n:getY(),n:getZ()) end
    point(nodes:get(0))
    local a,b,p,q=Vector2f.new(),Vector2f.new(),Vector2f.new(),Vector2f.new()
    for j=0,nodes:size()-3 do
        local s,t=nodes:get(j),nodes:get(j+1)
        if s:getZ()~=t:getZ() then
            local x,y=math.modf(t:getX()),math.modf(t:getY())
            local alongX=abs(t:getX()-s:getX())>abs(t:getY()-s:getY())
            pair(x,y,x+(alongX and 0 or 1),y+(alongX and 1 or 0),t:getZ())
        else
            local m,n=s.meshList:get(s.meshIdx),t.meshList:get(t.meshIdx)
            local packedEdges=self:getSharedEdge(m,s.triangleIdx,n,t.triangleIdx,a,b,p,q)
            if packedEdges==-1 then return nil end
            local l1=distance(edge(m,s.triangleIdx,self:unpackEdge1(packedEdges)))
            local l2=distance(edge(n,t.triangleIdx,self:unpackEdge2(packedEdges)))
            if abs(l1-l2)>=0.01 then
                local x,y=(p.x+q.x)/2,(p.y+q.y)/2
                pair(x,y,x,y,s:getZ())
            else
                local x,y=s:getX(),s:getY()
                local left=(t:getX()-x)*(a.y-y)-(a.x-x)*(t:getY()-y)>0
                if left then pair(a.x,a.y,b.x,b.y,s:getZ())
                else pair(b.x,b.y,a.x,a.y,s:getZ()) end
            end
        end
    end
    point(nodes:get(nodes:size()-1))
    return result
end
function Low:stringPull(nodes)
    local portals=self:getPortalEdges(nodes)
    if not portals or portals:size()<6 then return nil end
    local result=ArrayList.new()
    local apex,left,right=portals:get(0),portals:get(0),portals:get(1)
    local i,li,ri=1,0,0
    result:add(Vector3f.new(apex))
    while i<portals:size()/2 do
        local l,r=portals:get(i*2),portals:get(i*2+1)
        local restart
        if self:triarea2(apex,right,r)<=0 then
            if not self:isPointEqual(apex,right) and self:triarea2(apex,left,r)<=0 then
                apex,restart=left,li
            else right,ri=r,i end
        end
        if not restart and self:triarea2(apex,left,l)>=0 then
            if not self:isPointEqual(apex,left) and self:triarea2(apex,right,l)>=0 then
                apex,restart=right,ri
            else left,li=l,i end
        end
        if restart then
            result:add(Vector3f.new(apex))
            left,right,li,ri,i=apex,apex,restart,restart,restart
        end
        i=i+1
    end
    result:add(Vector3f.new(portals:get(portals:size()-1)))
    return result
end
function Low:findPath(x,y,z,tx,ty,tz,out)
    local m=self.meshList:getMeshAt(x,y,z)
    local n=self.meshList:getMeshAt(tx,ty,tz)
    if not m or not n then return nil end
    local t,u=m:getTriangleAt(x,y),n:getTriangleAt(tx,ty)
    local path=out or ArrayList.new()
    if m==n and t==u then
        path:add(Vector2f.new(x,y))
        path:add(Vector2f.new(tx,ty))
        return path
    end
    self:initOffMeshConnections(n)
    self.nodeMap={}
    self.initialNode=triangleNodeAt(self,self.meshList,m:indexOf(),t,-1,x,y)
    self.goalNode=triangleGoal.new()
    self.goalNode.searchNode=triangleNodeAt(self,self.meshList,n:indexOf(),u,-1,tx,ty)
    local route=shortest(self.initialNode,self.goalNode)
    self.nodeMap={}
    local points=route and self:stringPull(route)
    if not points then return nil end
    for i=0,points:size()-1 do path:add(Vector2f.new(points:get(i))) end
    return path
end
-- Queries use fresh cell geometry. Published waypoints are vector copies,
-- independent of both the navigator and any subsequent edit to the zone.
function Paths:findPath(x,y,z,tx,ty,tz,grid)
    if z~=tz then return nil end
    self.meshList.meshes:clear()
    self.meshList.z=z
    self.meshZoneHashMap,self.zoneMeshHashMap={},{}
    self:createMeshesFromZonesInArea(math.modf(x)-300,math.modf(y)-300,600,600,grid)
    if not High.new(self.meshList):findPath(x,y,z,tx,ty,tz) then return nil end
    return self.cdAStar:findPath(x,y,z,tx,ty,tz)
end
do
-- Reconstruct the boundaries of an inset or a group of overlapping zones.
-- The local triangulator accepts simple rings. Reject holes and point-only
-- junctions that could otherwise turn an excluded area into a shortcut.
local function perimeter(p)
    local total=0
    for i=1,#p,2 do
        local dx,dy=p[(i+1)%#p+1]-p[i],p[(i+2)%#p+1]-p[i+1]
        total=total+math.sqrt(dx*dx+dy*dy)
    end
    return total
end
local function orientation(points,x,y,n)
    local sum=0
    for i=0,n-1 do
        local j=(i+1)%n
        sum=sum+(x(points,j)-x(points,i))*(y(points,j)+y(points,i))
    end
    return sum>0
end
local function intersectRing(rings)
    local edges,epsilon={},1e-7
    for _,ring in ipairs(rings) do
        for i,a in ipairs(ring) do
            local b=ring[i%#ring+1]
            if not equal(a,b,epsilon) then
                local dx,dy=b.x-a.x,b.y-a.y
                edges[#edges+1]={a=a,b=b,x=dx,y=dy,len2=dx*dx+dy*dy,cuts={0,1}}
            end
        end
    end
    if #edges<3 or #edges>384 then return {} end
    local function project(e,p)
        local t=((p.x-e.a.x)*e.x+(p.y-e.a.y)*e.y)/e.len2
        if t>0 and t<1 then e.cuts[#e.cuts+1]=t end
    end
    for i,e in ipairs(edges) do
        for j=i+1,#edges do
            local other=edges[j]
            if Envelope.intersects(e.a,e.b,other.a,other.b) then
                local x,y=other.a.x-e.a.x,other.a.y-e.a.y
                local d=e.x*other.y-e.y*other.x
                if abs(d)>1e-10 then
                    local t,u=(x*other.y-y*other.x)/d,(x*e.y-y*e.x)/d
                    if t>=0 and t<=1 and u>=0 and u<=1 then
                        e.cuts[#e.cuts+1],other.cuts[#other.cuts+1]=t,u
                    end
                elseif abs(x*e.y-y*e.x)<epsilon then
                    project(e,other.a) project(e,other.b)
                    project(other,e.a) project(other,e.b)
                end
            end
        end
    end
    local function inside(x,y)
        local winding=0
        for _,e in ipairs(edges) do
            if e.a.y<=y and e.b.y>y then
                if e.x*(y-e.a.y)>e.y*(x-e.a.x) then winding=winding+1 end
            elseif e.a.y>y and e.b.y<=y then
                if e.x*(y-e.a.y)<e.y*(x-e.a.x) then winding=winding-1 end
            end
        end
        return winding>0
    end
    local lookup,ordered={},{}
    local function vertex(e,t)
        local x,y=e.a.x+e.x*t,e.a.y+e.y*t
        local key=floor(x/epsilon+0.5)..':'..floor(y/epsilon+0.5)
        if not lookup[key] then
            local v={x=x,y=y}
            lookup[key],ordered[#ordered+1]=v,v
        end
        return lookup[key]
    end
    local count=0
    for _,e in ipairs(edges) do
        table.sort(e.cuts)
        local len=math.sqrt(e.len2)
        for i=2,#e.cuts do
            local s,t=e.cuts[i-1],e.cuts[i]
            if (t-s)*len>epsilon then
                count=count+1
                if count>2048 then return {} end
                local x,y=e.a.x+e.x*(s+t)/2,e.a.y+e.y*(s+t)/2
                local scale=min(0.00001/len,(t-s)/4)
                local left=inside(x-e.y*scale,y+e.x*scale)
                local right=inside(x+e.y*scale,y-e.x*scale)
                if left~=right then
                    local a,b=vertex(e,s),vertex(e,t)
                    if right then a,b=b,a end
                    if a==b or a.next and a.next~=b or b.prev and b.prev~=a then return {} end
                    a.next,b.prev=b,a
                end
            end
        end
    end
    local result={}
    for _,a in ipairs(ordered) do
        if not a.used then
            local ring,v,sum={},a,0
            repeat
                if not v or not v.next or v.used then return {} end
                local b=v.next
                sum=sum+(v.x*b.y-v.y*b.x)
                ring[#ring+1],v.used=v,true
                v=b
            until v==a
            if sum<0 then return {} end
            if sum>epsilon and #ring>=3 then result[#result+1]=ring end
        end
    end
    return result
end
local function normal(a,b)
    local d=math.sqrt(distance(a,b))
    if d>1e-7 then return {x=(a.y-b.y)/d,y=(b.x-a.x)/d} end
end
local function insetRing(ring,inset)
    local shifted,previous={},normal(ring[#ring],ring[1])
    for i,v in ipairs(ring) do
        local n=normal(v,ring[i%#ring+1])
        if not n or not previous then return {} end
        local q=1+n.x*previous.x+n.y*previous.y
        if q<1e-7 then return {} end
        shifted[i]={x=v.x+inset*(previous.x+n.x)/q,y=v.y+inset*(previous.y+n.y)/q}
        previous=n
    end
    return intersectRing({shifted})
end
local function flatten(ring)
    local points,x0,y0,x1,y1={},math.huge,math.huge,-math.huge,-math.huge
    for i,p in ipairs(ring) do
        points[i*2-1],points[i*2]=p.x,p.y
        x0,y0,x1,y1=min(x0,p.x),min(y0,p.y),max(x1,p.x),max(y1,p.y)
    end
    return points,x0,y0,x1,y1
end
local function interpolate(points,length,t,out,endIndex)
    out:set(0,0)
    if length<=0 then return false end
    local target,at=length*max(0,min(1,t)),0
    for i=1,endIndex,2 do
        local x,y=points[i],points[i+1]
        local dx,dy=points[(i+1)%#points+1]-x,points[(i+2)%#points+1]-y
        local segment=math.sqrt(dx*dx+dy*dy)
        if segment>0 and (at+segment>=target or i==endIndex) then
            local f=min(1,(target-at)/segment)
            out:set(x+dx*f,y+dy*f)
            return true
        end
        at=at+segment
    end
    return false
end
local Loop,Loops,Wander={},{},{}
function Loop.new() return object(Loop,{points={},inset=0,length=0,minX=0,maxX=0,minY=0,maxY=0}) end
function Loop:getNumPoints() return #self.points/2 end
function Loop:getX(index) return self.points[index*2+1] end
function Loop:getY(index) return self.points[index*2+2] end
function Loop:getLength() return self.length end
function Loop:getPointOn(t,out) return interpolate(self.points,self.length,t,out,#self.points-1) end
function Loop:pickRandomPointOn(out) return self:getPointOn(ZombRandFloat(0,1),out) end
function Loop:getDistanceOfPointFromStart(index)
    local length,n=0,self:getNumPoints()
    for i=0,min(index,n)-1 do
        local dx=self:getX((i+1)%n)-self:getX(i)
        local dy=self:getY((i+1)%n)-self:getY(i)
        length=length+math.sqrt(dx*dx+dy*dy)
    end
    return length
end
function Loop:getClosestPointOn(px,py,out)
    local n,along,length,best=self:getNumPoints(),0,0,math.huge
    for i=0,n-1 do
        local x,y=self:getX(i),self:getY(i)
        local dx,dy=self:getX((i+1)%n)-x,self:getY((i+1)%n)-y
        local total=dx*dx+dy*dy
        if total>0 then
            local t=max(0,min(1,((px-x)*dx+(py-y)*dy)/total))
            local u,v=x+dx*t,y+dy*t
            local d=(px-u)^2+(py-v)^2
            local step=math.sqrt(total)
            if d<best then
                out:set(u,v)
                along,best=length+t*step,d
            end
            length=length+step
        end
    end
    return length>0 and along/length or 0
end
function Loops.new() return object(Loops,{paths=ArrayList.new()}) end
function Loops:numPoints(p) return floor(p:size()/2) end
function Loops:getX(p,i) return p:get(i*2) end
function Loops:getY(p,i) return p:get(i*2+1) end
function Loops:getLength(points) return perimeter(points) end
function Loops:isClockwise(p)
    return orientation(p,function(a,i) return self:getX(a,i) end,function(a,i) return self:getY(a,i) end,self:numPoints(p))
end
function Loops:generatePolygon(points,inset)
    local n=self:numPoints(points)
    if n<3 or n>384 or n*2~=points:size() or inset<=0 then return false end
    local ring,reverse={},self:isClockwise(points)
    for i=0,n-1 do
        local j=reverse and n-1-i or i
        local p={x=self:getX(points,j),y=self:getY(points,j)}
        if #ring==0 or not equal(ring[#ring],p,0) then ring[#ring+1]=p end
    end
    if #ring>1 and equal(ring[1],ring[#ring],0) then table.remove(ring) end
    if #ring<3 then return false end
    local _,x0,y0,x1,y1=flatten(ring)
    if min(x1-x0,y1-y0)<inset*2+5 then return false end
    local added=false
    for _,inner in ipairs(insetRing(ring,inset)) do
        local flat,l,t,r,b=flatten(inner)
        if r-l>=5 and b-t>=5 and l>=x0+inset-1e-5 and t>=y0+inset-1e-5
            and r<=x1-inset+1e-5 and b<=y1-inset+1e-5 then
            local path=Loop.new()
            path.points,path.inset,path.length=flat,inset,self:getLength(flat)
            path.minX,path.minY,path.maxX,path.maxY=l,t,r,b
            self.paths:add(path)
            added=true
        end
    end
    return added
end
function Loops:init(zone)
    local inset=5
    while inset<=1280 and self.paths:size()<512 and self:generatePolygon(zone.points,inset) do inset=inset+5 end
end
function Wander.new()
    return object(Wander,{x=0,y=0,moveForwardOnPath=true,switchPathTimer=0})
end
function Wander:pickAnotherPath()
    local list,pos,dir=self.paths.paths,Vector2f.new(),ZombRand(2)==0 and -1 or 1
    local j=list:indexOf(self.path)+dir
    while j>=0 and j<list:size() do
        local path=list:get(j)
        if path.inset==self.path.inset+dir*5 then
            path:getClosestPointOn(self.x,self.y,pos)
            if distance(self,pos)<100 then self.path=path return end
        end
        j=j+dir
    end
end
function Wander:moveAlongPath(amount)
    local length=self.path:getLength()
    if length<=0 then return end
    local pos=Vector2f.new()
    local t=self.path:getClosestPointOn(self.x,self.y,pos)
    t=(t+(self.moveForwardOnPath and amount or -amount)/length)%1
    if self.path:getPointOn(t,pos) then self.x,self.y=pos.x,pos.y end
end
NestedPath,NestedPaths,NestedPathWanderer=Loop,Loops,Wander
local Combined,Base={},{}
local transitions={Eat='Sleep',Sleep='Follow',Follow='Eat'}
local function makeState(animal,kind)
    return object(Base,{animal=animal,kind=kind,path=ArrayList.new(),pathLength=0,distanceAlongPath=0,counter=5})
end
function Base.new(animal) return makeState(animal,nil) end
Combined.BaseState=Base
for kind in pairs(transitions) do
    local k=kind
    Combined['State'..k]={new=function(animal) return makeState(animal,k) end}
end
function Base:getPolylineLength(path)
    local total=0
    for i=1,path:size()-1 do total=total+math.sqrt(distance(path:get(i-1),path:get(i))) end
    return total
end
function Base:getPointOnPath(t,out)
    local points={}
    for i=0,self.path:size()-1 do
        local p=self.path:get(i)
        points[i*2+1],points[i*2+2]=p.x,p.y
    end
    return interpolate(points,self.pathLength,t,out,#points-3)
end
local function begin(combined,mesh,kind)
    local s=Combined['State'..kind].new(combined.virtualAnimal)
    s.combinedZones,s.mesh=combined,mesh
    combined.virtualAnimal:setState(s)
end
function Base:reachedEnd()
    self.path:clear()
    self.counter=self.counter-1
    if self.counter>0 then return end
    self.counter=5
    local c=self.combinedZones
    self.mesh=c.meshList:get(ZombRand(c.meshList:size()))
    local nextKind=transitions[self.kind]
    if nextKind then
        for i=0,c.meshList:size()-1 do
            local m=c.meshList:get(i)
            if m.zone and m.zone.getAction and m.zone:getAction()==nextKind then
                begin(c,m,nextKind)
                break
            end
        end
    end
end
function Base:update()
    if not self.mesh then return end
    local out,c=Vector2f.new(),self.combinedZones
    if self.path:isEmpty() then
        local target=self.mesh:pickRandomPoint(out)
        if self.renderer then self.renderer:drawRect(target.x-0.5,target.y-0.5,1,1,1,0,0,1) end
        local x,y=self.animal:getX(),self.animal:getY()
        local here=c.meshList:getMeshAt(x,y,0)
        local there=c.meshList:getMeshAt(target.x,target.y,0)
        if not here or not there then return end
        c.cdAStar:setMeshList(here==there and c.zoneMeshListMap[here.zone] or c.combinedMeshList)
        if not c.cdAStar:findPath(x,y,0,target.x,target.y,0,self.path) then return end
        self.pathLength,self.distanceAlongPath=self:getPolylineLength(self.path),0
    end
    if self.pathLength<=0 then self:reachedEnd() return end
    if self.renderer then
        for i=1,self.path:size()-1 do
            local a,b=self.path:get(i-1),self.path:get(i)
            self.renderer:drawLine(a.x,a.y,b.x,b.y,0,1,1,1)
        end
    end
    local t=self.distanceAlongPath+1/self.pathLength
    if self:getPointOnPath(t,out) then
        self.animal:setX(out.x)
        self.animal:setY(out.y)
        self.distanceAlongPath=t
        if t>=1 then self:reachedEnd() end
    end
end
function Combined.new()
    return object(Combined,{zoneMeshListMap={},meshList=MeshList.new(),combinedMeshList=MeshList.new(),
        cdAStar=Low.new(nil),virtualAnimal=VirtualAnimal.new()})
end
function Combined:isClockwise(p)
    return orientation(p,function(a,i) return a:get(i).x end,function(a,i) return a:get(i).y end,p:size())
end
Combined.getLength=Loops.getLength
function Combined:init(list)
    local rings,byZone,source,together={}, {},MeshList.new(),MeshList.new()
    if list:size()==0 or list:size()>128 then return false end
    for i=0,list:size()-1 do
        local m,copy,one=list:get(i),Mesh.new(),MeshList.new()
        if not m.zone or m.triangles:isEmpty() then return false end
        copy:initFrom(m)
        copy.meshList=one
        one.meshes:add(copy)
        byZone[m.zone]=one
        source.meshes:add(copy)
        local reverse,ring=self:isClockwise(m.polygon),{}
        for j=0,m.polygon:size()-1 do
            ring[#ring+1]=m.polygon:get(reverse and m.polygon:size()-1-j or j)
        end
        rings[#rings+1]=ring
    end
    local union=intersectRing(rings)
    if #union==0 then return false end
    for _,ring in ipairs(union) do
        local points=flatten(ring)
        local triangles=api.tessellateAnimalZone(points)
        if not triangles then return false end
        local m=Mesh.new()
        m.meshList=together
        for _,v in ipairs(ring) do m.polygon:add(Vector2f.new(v.x,v.y)) end
        for i=1,#triangles,2 do m.triangles:add(Vector2f.new(triangles[i],triangles[i+1])) end
        m:initEdges()
        m:initAdjacentTriangles()
        together.meshes:add(m)
    end
    local m=source:get(0)
    local kind=m.zone.getAction and m.zone:getAction()
    if not transitions[kind] then return false end
    self.zoneMeshListMap,self.meshList,self.combinedMeshList=byZone,source,together
    self.cdAStar.renderer=Paths.getInstance()
    begin(self,m,kind)
    local p=m:pickRandomPoint(Vector2f.new())
    self.virtualAnimal:setX(p.x)
    self.virtualAnimal:setY(p.y)
    return true
end
CombinedZones=Combined
Paths.CombinedZones=Combined
Paths.NestedPath,Paths.NestedPaths,Paths.NestedPathWanderer=Loop,Loops,Wander
-- Headless map consumers retain projected line segments for the current
-- route. They have no access to a display device or a host drawing queue.
local function projected(self,v,x,y,u,w,r,g,b,a)
    self.lines=self.lines or ArrayList.new()
    if self.lines:size()>=32768 then return end
    local rr=v:getRenderer()
    local zoom,cx,cy=rr:getDisplayZoomF(),rr:getCenterWorldX(),rr:getCenterWorldY()
    local matrix=rr:getModelViewProjectionMatrix()
    local function at(x,y)
        return math.modf(rr:worldToUIX(x,y,zoom,cx,cy,matrix)),math.modf(rr:worldToUIY(x,y,zoom,cx,cy,matrix))
    end
    local x1,y1=at(x,y)
    local x2,y2=at(u,w)
    self.lines:add({x1=x1,y1=y1,x2=x2,y2=y2,r=r,g=g,b=b,a=a,width=1})
end
local function rectangle(line,x,y,w,h,...)
    line(x,y,x+w,y,...)
    line(x+w,y,x+w,y+h,...)
    line(x,y+h,x+w,y+h,...)
    line(x,y,x,y+h,...)
end
local function centroid(m,t)
    local p,q=edge(m,t,0)
    local v=m.triangles:get(t+2)
    return (p.x+q.x+v.x)/3,(p.y+q.y+v.y)/3
end
function Loops:drawLine(v,...) projected(self,v,...) end
function Loops:render(ui)
    self.lines=ArrayList.new()
    local v=ui:getAPIv1()
    for i=0,self.paths:size()-1 do
        local path=self.paths:get(i)
        for j=0,path:getNumPoints()-1 do
            local k=(j+1)%path:getNumPoints()
            self:drawLine(v,path:getX(j),path:getY(j),path:getX(k),path:getY(k),0,0,1,1)
        end
    end
    return self.lines
end
function Wander:drawLine(ui,...) projected(self,ui:getAPIv1(),...) end
function Wander:drawRect(ui,...) rectangle(function(...) self:drawLine(ui,...) end,...) end
function Wander:render(ui)
    self.lines=ArrayList.new()
    self.switchPathTimer=self.switchPathTimer+1
    if self.switchPathTimer>=90 then
        self:pickAnotherPath()
        self.switchPathTimer=0
    end
    self:moveAlongPath(1)
    self:drawRect(ui,self.x-1,self.y-1,2,2,0,1,0,1)
    return self.lines
end
function Paths:drawLine(...) projected(self,self.uiWorldMapV1,...) end
function Paths:drawRect(...) rectangle(function(...) self:drawLine(...) end,...) end
function Paths:drawTriangleCentroid(m,t,...)
    local x,y=centroid(m,t)
    self:drawRect(x-1,y-1,2,2,...)
end
function Paths:renderPath(ui,zone,x,y,tx,ty,grid)
    self.uiWorldMap,self.uiWorldMapV1,self.lines=ui,ui:getAPIv1(),ArrayList.new()
    self.cdAStar.renderer=self
    local list=self.meshList
    list.meshes:clear()
    self:createMeshesFromZonesInArea(math.modf(x)-300,math.modf(y)-300,600,600,grid)
    for i=0,list:size()-1 do self.cdAStar:initOffMeshConnections(list:get(i)) end
    local first=list:getMeshAt(x,y,0)
    if first then
        list.meshes:clear()
        list.meshes:add(first)
        first:gatherConnectedMeshes(list.meshes)
    end
    return list
end
local function worldLines(m)
    local out={lines=ArrayList.new(),z=m.meshList.z}
    function out:drawLine(x,y,u,v,r,g,b,a,z)
        self.lines:add({x1=x,y1=y,z1=self.z,x2=u,y2=v,z2=z or self.z,r=r,g=g,b=b,a=a})
    end
    return out
end
local function drawEdge(m,t,e,renderer,...)
    local a,b=edge(m,t,e)
    renderer:drawLine(a.x,a.y,b.x,b.y,...)
end
function Mesh:renderOutline(renderer,...)
    if not renderer then
        local world=worldLines(self)
        eachBoundary(self,function(t,e) drawEdge(self,t,e,world,0,1,0,1) end)
        return world.lines
    end
    for i=0,self.polygon:size()-1 do
        local a,b=self.polygon:get(i),self.polygon:get((i+1)%self.polygon:size())
        renderer:drawLine(a.x,a.y,b.x,b.y,...)
    end
end
function Mesh:renderPoints(renderer,...)
    for i=0,self.polygon:size()-1 do
        local p=self.polygon:get(i)
        renderer:drawRect(p.x-0.5,p.y-0.5,1,1,...)
    end
end
function Mesh:renderTriangles(renderer,...)
    for t=0,self.triangles:size()-1,3 do
        for i=0,2 do drawEdge(self,t,i,renderer,...) end
    end
end
function Mesh:renderTriangleEdges()
    local renderer=worldLines(self)
    self:renderTriangles(renderer,1,1,1,1)
    return renderer.lines
end
function Mesh:renderOffMeshConnections(renderer,...)
    local world=not renderer and worldLines(self)
    for i=0,self.offMeshConnections:size()-1 do
        local link=self.offMeshConnections:get(i)
        if world then
            if link.edgeFrom~=-1 then drawEdge(self,link.triFrom,link.edgeFrom,world,1,0,0,1) end
            local x,y=centroid(self,link.triFrom)
            local u,v=centroid(link.meshTo,link.triTo)
            world:drawLine(x,y,u,v,1,0,0,1,link.meshTo.meshList.z)
        else
            local x,y=(link.edge1.x+link.edge2.x)/2,(link.edge1.y+link.edge2.y)/2
            renderer:drawRect(x-0.5,y-0.5,1,1,...)
        end
    end
    if world then return world.lines end
end
function Combined:render(renderer,x,y,tx,ty)
    for i=0,self.combinedMeshList:size()-1 do
        local m=self.combinedMeshList:get(i)
        m:renderTriangles(renderer,1,1,1,1)
        eachBoundary(m,function(t,e) drawEdge(m,t,e,renderer,0,0,1,1) end)
        m:renderOffMeshConnections(renderer,1,0,0,1)
        m:renderPoints(renderer,1,1,1,1)
    end
    local s=self.virtualAnimal:getState()
    s.mesh:renderOutline(renderer,0,1,0,1)
    self.cdAStar:setMeshList(self.combinedMeshList)
    self.cdAStar:findPath(x,y,0,tx,ty,0)
    s.renderer=renderer
    s:update()
    s.renderer=nil
    renderer:drawRect(self.virtualAnimal:getX()-0.5,self.virtualAnimal:getY()-0.5,1,1,0,0,1,1)
end
local combinedByZone=setmetatable({},{__mode='kv'})
function Combined.renderPath(ui,zone,x,y,tx,ty)
    local renderer=Paths.getInstance()
    local list=renderer.meshList
    if list:size()==0 or not zone then return end
    local c=combinedByZone[zone]
    if not c or c.meshList:size()~=list:size() or not c.zoneMeshListMap[list:get(0).zone] then
        c=Combined.new()
        if not c:init(list) then return end
        for i=0,list:size()-1 do combinedByZone[list:get(i).zone]=c end
    end
    renderer.uiWorldMapV1,renderer.lines=ui:getAPIv1(),ArrayList.new()
    c:render(renderer,x,y,tx,ty)
    local actor=c.virtualAnimal
    local view,state=ui:getAPIv1(),actor:getState()
    local label={text='State'..state.kind..' / '..state.mesh.zone:getAction(),
        x=floor(view:worldToUIX(actor:getX(),actor:getY())),
        y=floor(view:worldToUIY(actor:getX(),actor:getY()))+4}
    renderer.currentCombined=c
    return renderer.lines,label
end
local MeshWalker={}
function MeshWalker.new()
    return object(MeshWalker,{triangleIndex=0,x=0,y=0,targetTriangleIndex=0,targetTriangleEdge=0,
        targetX=0,targetY=0,movingToOtherTriangle=false})
end
local function towardEdge(self,t,e)
    self.targetX=self.mesh:getEdgeMidPointX(t,e)
    self.targetY=self.mesh:getEdgeMidPointY(t,e)
    self.targetTriangleEdge=e
    return t
end
function MeshWalker:chooseNextTriangle(t)
    local choices={}
    for i=0,2 do
        local adj=self.mesh.adjacentTriangles:get(t+i)
        if adj~=-1 then choices[#choices+1]=adj end
    end
    if #choices==0 then return towardEdge(self,t,ZombRand(3)) end
    return towardEdge(self,unpacked(choices[1+ZombRand(#choices)]))
end
function MeshWalker:update()
    local dx,dy=self.targetX-self.x,self.targetY-self.y
    local len=math.sqrt(dx*dx+dy*dy)
    if len>1 then
        self.x,self.y=self.x+dx/len,self.y+dy/len
        return
    end
    if self.movingToOtherTriangle then
        self.triangleIndex=self.targetTriangleIndex
        self.targetTriangleIndex=self:chooseNextTriangle(self.triangleIndex)
        self.movingToOtherTriangle=false
    elseif ZombRand(2)==0 then
        towardEdge(self,self.targetTriangleIndex,self.targetTriangleEdge)
        self.movingToOtherTriangle=true
        return
    end
    local pt=self.mesh:pickRandomPointInTriangle(self.triangleIndex,Vector2f.new())
    self.targetX,self.targetY=pt.x,pt.y
end
function MeshWalker:renderPath(ui,zone,x,y,tx,ty,renderer,m,zones)
    local selected=zones.get and zones:get(m) or zones[m]
    if not self.mesh or self.zone~=selected then
        self.zone,self.mesh,self.triangleIndex=selected,m,0
        for i=0,2 do
            local adj=m.adjacentTriangles:get(i)
            if adj~=-1 then
                self.targetTriangleIndex=towardEdge(self,unpacked(adj))
                break
            elseif i==2 then self.targetTriangleIndex=self:chooseNextTriangle(0) end
        end
        self.x,self.y=m.triangles:get(0).x,m.triangles:get(0).y
    end
    self:update()
    renderer:drawLine(self.x,self.y,self.targetX,self.targetY,1,1,0,1)
    renderer:drawRect(self.x-1,self.y-1,2,2,0,1,0,1)
    renderer:drawTriangleCentroid(m,self.targetTriangleIndex,1,0,0,1)
    for i=0,2 do
        local adj=m.adjacentTriangles:get(self.triangleIndex+i)
        if adj~=-1 then renderer:drawTriangleCentroid(m,(unpacked(adj)),1,0,1,1) end
    end
end
MeshWanderer,Paths.MeshWanderer=MeshWalker,MeshWalker
end
AnimalPathfind=Paths
"#;
