use super::{ChunkMode, Lua, Table};

fn sector_index(_: &Lua, (angle, cardinal): (f32, bool)) -> mlua::Result<i32> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Direction { Values, At(i32) }
    fn values(_: &mut ()) -> mlua::Result<Option<Direction>> { Ok(Some(Direction::Values)) }
    fn at(_: &mut (), array: Option<Direction>, n: i32) -> mlua::Result<Option<Direction>> {
        if array != Some(Direction::Values) || !(0..8).contains(&n) {
            return Err(mlua::Error::runtime("invalid direction index"));
        }
        Ok(Some(Direction::At(n)))
    }
    let result = if cardinal {
        crate::native_methods::migrated_6406534fbfbb6efa9b2f(&mut (), angle, values, at)?
    } else {
        crate::native_methods::migrated_c4a98ac4d3c44d27cba4(&mut (), angle, values, at)?
    };
    match result {
        Some(Direction::At(n)) => Ok(n),
        _ => Err(mlua::Error::runtime("missing direction")),
    }
}

// Vectors in the script VM are detached values. They never borrow a character
// or terrain position. Round component writes to single precision.
pub(super) fn install(lua: &Lua, directions: Table, direction_methods: Table) -> mlua::Result<()> {
    let single = lua.create_function(|_, value: f64| Ok(value as f32))?;
    let sector = lua.create_function(sector_index)?;
    lua.load(GEOMETRY)
        .set_mode(ChunkMode::Text)
        .call::<()>((directions, direction_methods, single, sector))
}

const GEOMETRY: &str = r#"
local directions,dir,f,sector=...
local atan2,sqrt,cos,sin,abs,acos=math.atan2,math.sqrt,math.cos,math.sin,math.abs,math.acos
local max,min,fmt=math.max,math.min,string.format
local attach,kind,rand,mathApi=setmetatable,type,ZombRand,PZMath
local v2,v3={},{}
local mt2,mt3={__index=v2,__metatable=false},{__index=v3,__metatable=false}
local function pair(x,y)
    if kind(x)=='table' then return x.x,x.y end
    return x,y
end
local function triple(x,y,z)
    if kind(x)=='table' then return x.x,x.y,x.z end
    return x,y,z
end
function v2:set(x,y)
    x,y=pair(x,y)
    self.x,self.y=f(x),f(y)
    return self
end
function v3:set(x,y,z)
    x,y,z=triple(x,y,z)
    self.x,self.y,self.z=f(x),f(y),f(z)
    return self
end
function v2.new(x,y)
    if x==nil then x,y=0,0 end
    return attach({},mt2):set(x,y)
end
function v3.new(x,y,z)
    if x==nil then x,y,z=0,0,0 end
    return attach({},mt3):set(x,y,z)
end
function v2:clone() return v2.new(self) end
function v3:clone() return v3.new(self) end
function v2:equals(b) return kind(b)=='table' and b.z==nil and self.x==b.x and self.y==b.y end
function v3:equals(b) return kind(b)=='table' and self.x==b.x and self.y==b.y and self.z==b.z end
mt2.__eq,mt3.__eq=v2.equals,v3.equals
function v2:getX() return self.x end
function v2:getY() return self.y end
function v2:setX(x) self.x=f(x) end
function v2:setY(y) self.y=f(y) end
function v2:floorX() return mathApi.fastfloor(self.x) end
function v2:floorY() return mathApi.fastfloor(self.y) end
function v2.getDirection(x,y)
    x,y=pair(x,y)
    return mathApi.wrap(f(atan2(y,x)),-mathApi.PI,mathApi.PI)
end
function v2:getDirectionNeg() return f(atan2(self.x,self.y)) end
v3.getDirection=v2.getDirectionNeg
function v2:angleTo(b) return f(atan2(f(b.y-self.y),f(b.x-self.x))) end
function v2:angleBetween(b)
    local t=f(self:dot(b)/f(self:getLength()*b:getLength()))
    return f(acos(mathApi.clampFloat(t,-1,1)))
end
function v2:setLengthAndDirection(angle,length)
    self.x,self.y=f(cos(angle)*length),f(sin(angle)*length)
    return self
end
function v2.fromLengthDirection(length,angle)
    return v2.new():setLengthAndDirection(angle,length)
end
function v2:setDirection(angle) return self:setLengthAndDirection(angle,self:getLength()) end
function v2:aimAt(b) return self:setDirection(self:angleTo(b)) end
function v2:rotate(angle)
    local c,s=cos(angle),sin(angle)
    self.x,self.y=f(self.x*c-self.y*s),f(self.x*s+self.y*c)
end
function v3:rotatey(angle)
    local c,s=cos(angle),sin(angle)
    self.x,self.z=f(self.x*c-self.z*s),f(self.x*s+self.z*c)
end
function v2:tangent() self:rotate(math.pi/2) end
function v2:add(b) return self:set(self.x+b.x,self.y+b.y) end
function v3:add(b) return v2.new(self.x+b.x,self.y+b.y) end
function v3:addToThis(b) return self:set(self.x+b.x,self.y+b.y,self.z+(b.z or 0)) end
function v2.addScaled(a,b,scale,out)
    return out:set(a.x+f(b.x*scale),a.y+f(b.y*scale))
end
function v3.sub(a,b,out) return out:set(a.x-b.x,a.y-b.y,a.z-b.z) end
function v3:div(scale) return self:set(self.x/scale,self.y/scale,self.z/scale) end
function v2:mul(scale) return self:set(self.x*scale,self.y*scale) end
v2.scale=v2.mul
function v2.dot(a,b,c,d)
    if kind(a)=='table' then c,d=pair(b,c); a,b=a.x,a.y end
    return f(f(a*c)+f(b*d))
end
function v3:dot3d(b) return f(self:dot(b)+f(self.z*b.z)) end
function v2:getLengthSquared() return self:dot(self) end
function v3:getLengthSq() return self:dot3d(self) end
function v2:getLength() return f(sqrt(self:getLengthSquared())) end
function v3:getLength() return f(sqrt(self:getLengthSq())) end
function v2:normalize()
    local sq=self:getLengthSquared()
    if abs(sq-1)<1e-5 then return 1 end
    if sq==0 then self:set(0,0); return 0 end
    local length=f(sqrt(sq))
    self:set(self.x/length,self.y/length)
    return length
end
function v3:normalize()
    local length=self:getLength()
    if length==0 then self:set(0,0,0) else self:div(length) end
end
function v2:setLength(n) self:normalize(); return self:mul(n) end
function v3:setLength(n) self:normalize(); return self:set(self.x*n,self.y*n,self.z*n) end
function v2:setMaxLength(n)
    local length=self:getLength()
    if length>n then self:setLength(n); return n end
    return length
end
local function lengthSq(x,y,z)
    return x*x+y*y+z*z
end
function v2:distanceTo(b) return f(sqrt(lengthSq(f(b.x-self.x),f(b.y-self.y),0))) end
function v3:distanceTo(x,y,z)
    x,y,z=triple(x,y,z)
    return f(sqrt(lengthSq(f(x-self.x),f(y-self.y),z and f(z-self.z) or 0)))
end
function v2.moveTowards(a,b,step)
    local dx,dy=f(b.x-a.x),f(b.y-a.y)
    local sq=v2.dot(dx,dy,dx,dy)
    if sq==0 or step>=0 and sq<=f(step*step) then return b end
    local length=f(sqrt(sq))
    return v2.new(a.x+f(f(dx/length)*step),a.y+f(f(dy/length)*step))
end
function v2:toString()
    return fmt('Vector2 (X: %f, Y: %f) (L: %f, D:%f)',self.x,self.y,self:getLength(),self:getDirection())
end
mt2.__tostring,mt3.__tostring=v2.toString,v2.toString
for _,key in ipairs({'toString','rotate','angleTo','dot','setLengthAndDirection','setDirection',
        'aimAt','fromLengthDirection'}) do v3[key]=v2[key] end
Vector2,Vector3=v2,v3

local vectors={{0,-1},{-1,-1},{-1,0},{-1,1},{0,1},{1,1},{1,0},{1,-1}}
local members=directions.values()
local function at(i) return members[i%8+1] end
function directions.fromString(name) return directions.valueOf(name:match('^%s*(.-)%s*$'):upper()) end
directions.fromIndex=at
function dir:RotLeft(n) return at(self:ordinal()+(n or 1)) end
function dir:RotRight(n) return at(self:ordinal()-(n or 1)) end
function dir:Rot180() return at(self:ordinal()+4) end
local function orientation(x,y)
    x,y=pair(x,y)
    if y==nil then return mathApi.wrap(x,-mathApi.PI,mathApi.PI) end
    return f(atan2(y,x))
end
function directions.fromAngle(x,y) return at(sector(orientation(x,y),false)) end
function directions.cardinalFromAngle(x,y) return at(sector(orientation(x,y),true)) end
function dir:dx() return vectors[self:ordinal()+1][1] end
function dir:dy() return vectors[self:ordinal()+1][2] end
function dir:isCardinal() return self:ordinal()%2==0 end
function dir:isDiagonal() return self:ordinal()%2~=0 end
function dir:ToVector(out)
    out=out or v2.new()
    out:set(self:dx(),self:dy())
    out:normalize()
    return out
end
function dir:addToVector(a,out) return out:set(a.x+self:dx(),a.y+self:dy()) end
function dir:toAngle() return f(f(self:ordinal()*mathApi.PI2)/8) end
function dir:toAngleDegrees() return mathApi.radToDeg(self:toAngle()) end
function directions.getRandom() return at(rand(8)) end
local setMethods={}
local setMT={__index=setMethods,__metatable=false}
IsoDirectionSet={}
function IsoDirectionSet.new() return attach({set=0},setMT) end
function IsoDirectionSet.rotate(direction,amount) return at(direction:ordinal()+amount) end
function setMethods:getNext()
    for i=0,7 do
        local bit=2^i
        if self.set%(2*bit)>=bit then
            self.set=self.set-bit
            return at(i)
        end
    end
end

local iso={}
function iso.clamp(x,lo,hi) return min(max(x,lo),hi) end
function iso.lerp(v,lo,hi)
    if lo==hi then return lo end
    return f(f(iso.clamp(v,lo,hi)-lo)/f(hi-lo))
end
function iso.smoothstep(a,b,x)
    local t=iso.clamp(f(f(x-a)/f(b-a)),0,1)
    return f(f(t*t)*f(3-2*t))
end
local function distance(ax,ay,b,c,d,e)
    if e then return lengthSq(f(c-ax),f(d-ay),f(e-b)) end
    return lengthSq(f(b-ax),f(c-ay),0)
end
function iso.DistanceTo(...) return f(sqrt(distance(...))) end
iso.DistanceTo2D=iso.DistanceTo
function iso.DistanceToSquared(...) return f(distance(...)) end
function iso.DistanceManhatten(x,y,a,b,z,c)
    local planar=f(abs(f(a-x))+abs(f(b-y)))
    return z and f(planar+2*abs(f(c-z))) or planar
end
function iso.DistanceManhattenSquare(x,y,a,b) return max(abs(f(a-x)),abs(f(b-y))) end
IsoUtils=iso
"#;
