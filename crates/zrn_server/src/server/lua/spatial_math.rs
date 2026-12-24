use super::{ChunkMode, Lua, Table};

pub(super) fn install(lua:&Lua, api:&Table)->mlua::Result<()> {
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>(
        (api.clone(),lua.create_function(|_,n:f32|Ok(n))?)
    )
}

const METHODS:&str=r#"
local api,f=...
local M=PZMath
local scalar=M.lerp
local function dot(a,b,c,d) return f(f(a*c)+f(b*d)) end
local function det(a,b,c,d) return f(f(a*d)-f(b*c)) end
local function dot3(a,b,c,x,y,z) return f(dot(a,b,x,y)+f(c*z)) end
local function xy(out,x,y)
    if out.set then out:set(x,y) else out.x,out.y=x,y end
    return out
end
local function xyz(out,x,y,z)
    if out.set then out:set(x,y,z) else out.x,out.y,out.z=x,y,z end
    return out
end
function M.isZero(v) return v.x==0 and v.y==0 end
function M.isNullOrZero(v) return v==nil or M.isZero(v) end
function M.angleBetween(ax,ay,bx,by)
    if bx==nil then ax,ay,bx,by=ax.x,ax.y,ay.x,ay.y end
    local a,b=f(math.sqrt(dot(ax,ay,ax,ay))),f(math.sqrt(dot(bx,by,bx,by)))
    if a==0 or b==0 then return 0 end
    return M.angleBetweenNormalized(f(ax/a),f(bx/b),f(ay/a),f(by/b))
end
function M.calculateBearing(position,direction,target)
    return f(M.angleBetween(direction.x,direction.y,f(target.x-position.x),f(target.y-position.y))*f(180/f(math.pi)))
end
function M.testSideOfLine(x,y,u,v,a,b)
    local side=api.enumClass("zombie.core.math.PZMath$SideOfLine")
    local n=det(f(a-x),f(b-y),f(u-x),f(v-y))
    return n>0 and side.Left or n<0 and side.Right or side.OnLine
end
function M.lerp(a,b,c,d)
    if type(a)=="number" then
        if d==nil then return scalar(a,b,c) end
        local mode=api.enumClass("zombie.core.math.interpolators.LerpType")
        if d==mode.EaseOutQuad then c=M.lerpFunc_EaseOutQuad(c)
        elseif d==mode.EaseInQuad then c=M.lerpFunc_EaseInQuad(c)
        elseif d==mode.EaseOutInQuad then c=M.lerpFunc_EaseOutInQuad(c)
        elseif d~=mode.Linear then error("unknown interpolation") end
        return scalar(a,b,c)
    end
    local x,y=scalar(b.x,c.x,d),scalar(b.y,c.y,d)
    if b.z==nil then return xy(a,x,y) end
    return xyz(a,x,y,scalar(b.z,c.z,d))
end
function M.slerp(out,a,b,t)
    local cosine=f(dot3(a.x,a.y,a.z,b.x,b.y,b.z)+f(a.w*b.w))
    local x,y=f(1-t),f(t)
    if 1-math.abs(cosine)>.1 then
        local angle=math.acos(math.abs(cosine))
        local sin=math.sin(angle)
        x,y=math.sin((1-t)*angle)/sin,math.sin(t*angle)/sin
    end
    if cosine<0 then y=-y end
    out.x,out.y,out.z,out.w=f(x*a.x+y*b.x),f(x*a.y+y*b.y),f(x*a.z+y*b.z),f(x*a.w+y*b.w)
    return out
end
function M.setFromAxisAngle(x,y,z,angle,out)
    local gain=f(math.sin(angle/2)/f(math.sqrt(dot3(x,y,z,x,y,z))))
    out.x,out.y,out.z,out.w=f(x*gain),f(y*gain),f(z*gain),f(math.cos(angle/2))
    return out
end
function M.cross(x,y,z,a,b,c,out)
    if a==nil then x,y,z,a,b,c,out=x.x,x.y,x.z,y.x,y.y,y.z,z end
    return xyz(out,det(y,z,b,c),det(z,x,c,a),det(x,y,a,b))
end
function M.rotateVector(x,y,z,a,b,c,w,out)
    local plane=false
    if a==nil then
        x,y,z,a,b,c,w,out=x.x,x.y,x.z,y.x,y.y,y.z,y.w,z
    elseif out==nil then
        plane=true
        z,a,b,c,w,out=0,z,a,b,c,w
    end
    local factor=f(2*dot3(a,b,c,x,y,z))
    local k=f(f(w*w)-dot3(a,b,c,a,b,c))
    local function rotate(v,u,cross) return f(f(f(factor*u)+f(k*v))+f(2*w*cross)) end
    local px=rotate(x,a,det(b,c,y,z))
    local py=rotate(y,b,det(c,a,z,x))
    if plane then return xy(out,px,py) end
    return xyz(out,px,py,rotate(z,c,det(a,b,x,y)))
end
function M.convertMatrix(src,dest)
    local values={}
    for i=0,3 do
        for j=0,3 do
            local key="m"..i..j
            local slot=src[key]
            values[#values+1]=f(type(slot)=="function" and slot(src) or slot)
        end
    end
    dest=dest or {}
    if dest.set and type(src.m00)=="number" then dest:set(unpack(values))
    else
        for i=0,3 do
            for j=0,3 do dest["m"..i..j]=values[i*4+j+1] end
        end
    end
    return dest
end
function M.normalize(list,read,write)
    local array=type(list.size)~="function"
    local n=array and (list.n or #list) or list:size()
    local values,total={},0
    local function at(i)
        if array then return list[i] end
        return list:get(i-1)
    end
    for i=1,n do
        local v=at(i)
        if type(read)=="function" then v=read(v) elseif read then v=read:get(v) end
        values[i]=f(v)
    end
    for i=n,1,-1 do total=f(total+values[i]) end
    if not write and not array then list:clear() end
    for i=1,n do
        local v=total==0 and values[i] or f(values[i]/total)
        if type(write)=="function" then write(at(i),v)
        elseif write then write:set(at(i),v)
        elseif array then list[i]=v
        else list:add(v) end
    end
    if not write then return list end
end
local function clamp(t)
    if t<0 then return 0 elseif t>1 then return 1 else return t end
end
function M.closestVector3(x,y,z,a,b,c,u,v,w)
    local dx,dy,dz=f(a-x),f(b-y),f(c-z)
    local t=clamp(f(dot3(f(u-x),f(v-y),f(w-z),dx,dy,dz)/dot3(dx,dy,dz,dx,dy,dz)))
    return Vector3.new(f(x+f(dx*t)),f(y+f(dy*t)),f(z+f(dz*t)))
end
function M.intersectLineSegments(x,y,u,v,a,b,c,d,out)
    if type(x)~="number" then x,y,u,v,a,b,c,d,out=x.x,x.y,y.x,y.y,u.x,u.y,v.x,v.y,a end
    local dx,dy,ex,ey=f(u-x),f(v-y),f(c-a),f(d-b)
    local den=det(dx,dy,ex,ey)
    if den==0 then return false end
    local s,t=f(x-a),f(y-b)
    local p,q=f(det(ex,ey,s,t)/den),f(det(dx,dy,s,t)/den)
    if p<0 or p>1 or q<0 or q>1 then return false end
    if out then xy(out,f(x+f(dx*p)),f(y+f(dy*p))) end
    return true
end
function M.lineSegmentsIntersect(...) return M.intersectLineSegments(...) end
function M.closestPointOnLineSegment(x,y,u,v,px,py,snap,out)
    local dx,dy=f(u-x),f(v-y)
    local size=dx*dx+dy*dy
    local ax,ay=f(px-x),f(py-y)
    local t=size<1e-12 and 0 or (ax*dx+ay*dy)/size
    if size<1e-12 or t<=snap then
        if out then xy(out,x,y) end
    elseif t>=1-snap then
        if out then xy(out,u,v) end
        ax,ay=f(px-u),f(py-v)
    else
        local a,b=x+t*dx,y+t*dy
        if out then xy(out,f(a),f(b)) end
        ax,ay=px-a,py-b
    end
    return ax*ax+ay*ay
end
function M.closestPointsOnLineSegments(x,y,u,v,a,b,c,d,p,q)
    local rx,ry=f(a-x),f(b-y)
    local dx,dy,ex,ey=f(u-x),f(v-y),f(c-a),f(d-b)
    local ru,rv=dot(rx,ry,dx,dy),dot(rx,ry,ex,ey)
    local uu,uv,vv=dot(dx,dy,dx,dy),dot(dx,dy,ex,ey),dot(ex,ey,ex,ey)
    local den=det(uu,uv,uv,vv)
    local s,t
    if den<1e-6*uu*vv then s,t=clamp(f(ru/uu)),0
    else s,t=clamp(f(det(ru,rv,uv,vv)/den)),clamp(f(det(ru,rv,uu,uv)/den)) end
    local left,right=clamp(f(f(f(t*uv)+ru)/uu)),clamp(f(f(f(s*uv)-rv)/vv))
    xy(p,f(x+f(dx*left)),f(y+f(dy*left)))
    xy(q,f(a+f(ex*right)),f(b+f(ey*right)))
    local mx,my=f(p.x-q.x),f(p.y-q.y)
    return dot(mx,my,mx,my)
end
"#;
