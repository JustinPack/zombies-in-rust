use super::{ChunkMode, Lua};

pub(super) fn install(lua: &Lua, api: &mlua::Table) -> mlua::Result<()> {
    let cell_key = lua.create_function(|_, (x, y): (i32, i32)| {
        Ok((i64::from(y) << 32) | i64::from(x))
    })?;
    api.raw_set("spatialCellKey", cell_key.clone())?;
    let single = lua.create_function(|_, value: f32| Ok(value))?;
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>((cell_key.clone(), single.clone(), api.clone()))?;
    let map_key = lua.create_function(|_, (x, y): (i32, i32)| {
        Ok((i64::from(y) << 32).wrapping_add(i64::from(x)))
    })?;
    lua.load(MAP_GEOMETRY).set_mode(ChunkMode::Text).call::<()>((
        api.clone(), single.clone(), map_key, crc32fast::hash(b"WorldMapData"),
    ))?;
    lua.load(MAP_IMAGES).set_mode(ChunkMode::Text).call::<()>((
        api.clone(), single.clone(), lua.create_function(pyramid_archive)?, lua.create_function(decode_pyramid_image)?,
    ))?;
    lua.load(MAP_STYLE).set_mode(ChunkMode::Text).call::<()>((api.clone(), single.clone()))?;
    lua.load(MAP_SYMBOL_LAYOUT).set_mode(ChunkMode::Text).call::<()>((api.clone(), single.clone()))?;
    lua.load(MAP_VIEW).set_mode(ChunkMode::Text).call::<()>((api.clone(), single.clone(), cell_key))?;
    lua.load(VISIT_DATA).set_mode(ChunkMode::Text).call::<()>((
        api.clone(), single, lua.create_function(edit_visit_row)?, lua.create_function(inflate_visits)?,
    ))
}

// The script image is independent of account history. An edit copies only
// changed scanlines and keeps unchanged Lua strings shared across saves.
fn edit_visit_row(
    lua: &Lua,
    (row, left, right, bits, mode): (mlua::String, usize, usize, u8, u8),
) -> mlua::Result<(bool, Option<mlua::String>)> {
    let bytes = row.as_bytes();
    if bytes.len() > 8192 || left > right || right / 4 >= bytes.len() || bits > 3 || mode > 3 {
        return Err(mlua::Error::runtime("invalid map visit range"));
    }
    let mut edited = None::<Vec<u8>>;
    for x in left..=right {
        let index = x / 4;
        let mask = bits << ((x % 4) * 2);
        let old = bytes[index];
        match mode {
            0 if old & mask != mask => edited.get_or_insert_with(|| bytes.to_vec())[index] |= mask,
            1 if old & mask != 0 => edited.get_or_insert_with(|| bytes.to_vec())[index] &= !mask,
            2 if old & mask != 0 => return Ok((true, None)),
            3 if old & mask != mask => return Ok((false, None)),
            _ => {}
        }
    }
    match edited {
        Some(bytes) => Ok((true, Some(lua.create_string(&bytes)?))),
        None => Ok((mode == 3, None)),
    }
}

// Only staged VM bytes enter this reader. Retain a bounded central directory and
// expand individual tiles on demand without mounting or extracting a host archive.
struct PyramidMember {
    data: std::ops::Range<usize>,
    method: u16,
    unpacked: usize,
    crc: u32,
}
fn pyramid_members(bytes: &[u8]) -> Option<std::collections::HashMap<String, PyramidMember>> {
    if bytes.len()>64*1024*1024 { return None; }
    let u16le=|at:usize| -> Option<u16> { Some(u16::from_le_bytes(bytes.get(at..at+2)?.try_into().ok()?)) };
    let u32le=|at:usize| -> Option<u32> { Some(u32::from_le_bytes(bytes.get(at..at+4)?.try_into().ok()?)) };
    let tail=bytes.len().checked_sub(22)?;
    let end=(tail.saturating_sub(65535)..=tail).rev().find(|&i|
        bytes[i..i+4]==*b"PK\x05\x06" && u16le(i+20).is_some_and(|len| i+22+usize::from(len)==bytes.len()))?;
    let count=usize::from(u16le(end+10)?);
    let mut cursor=u32le(end+16)? as usize;
    if u32le(end+4)?!=0 || usize::from(u16le(end+8)?)!=count || count>16384 ||
        cursor.checked_add(u32le(end+12)? as usize)?!=end { return None; }
    let mut members=std::collections::HashMap::new();
    for _ in 0..count {
        let at=cursor;
        if bytes.get(at..at+4)?!=b"PK\x01\x02" || u16le(at+34)?!=0 { return None; }
        let name_len=usize::from(u16le(at+28)?);
        let name_end=at+46+name_len;
        cursor=name_end+usize::from(u16le(at+30)?)+usize::from(u16le(at+32)?);
        if cursor>end { return None; }
        if name_len>96 { continue; }
        let name=std::str::from_utf8(bytes.get(at+46..name_end)?).ok()?;
        if name!="pyramid.txt" {
            let Some((z,file))=name.split_once('/') else {continue};
            if !z.parse::<u8>().is_ok_and(|level| level<=30) { continue; }
            if !file.is_empty() && !(file.starts_with("tile") && file.ends_with(".png")
                && file[4..file.len()-4].bytes().all(|c| c.is_ascii_digit() || c==b'x')) { continue; }
        }
        let method=u16le(at+10)?;
        let local=u32le(at+42)? as usize;
        let unpacked=u32le(at+24)? as usize;
        if !matches!(method,0|8) || u16le(at+8)?&1!=0 || unpacked>1024*1024 ||
            local>=at || bytes.get(local..local+4)?!=b"PK\x03\x04" || u16le(local+8)?!=method ||
            u16le(local+6)?&1!=0 || usize::from(u16le(local+26)?)!=name_len ||
            bytes.get(local+30..local+30+name_len)?!=name.as_bytes() { return None; }
        let start=local+30+name_len+usize::from(u16le(local+28)?);
        let stop=start.checked_add(u32le(at+20)? as usize)?;
        if stop>at || stop-start>1024*1024 { return None; }
        let member=PyramidMember{data:start..stop,method,unpacked,crc:u32le(at+16)?};
        if members.insert(name.to_owned(),member).is_some() { return None; }
    }
    (cursor==end && members.contains_key("pyramid.txt")).then_some(members)
}
fn pyramid_archive(lua:&Lua, source:mlua::String) -> mlua::Result<Option<mlua::Table>> {
    let Some(members)=pyramid_members(source.as_bytes().as_ref()) else {return Ok(None)};
    let paths=lua.create_table()?;
    for name in members.keys() { paths.raw_set(name.as_str(),true)?; }
    let archive=lua.create_table()?;
    archive.raw_set("paths",paths)?;
    archive.raw_set("read",lua.create_function(move |lua,name:String| {
        let Some(m)=members.get(&name) else {return Ok(None)};
        let bytes=source.as_bytes();
        let packed=&bytes[m.data.clone()];
        let expanded;
        let raw=if m.method==8 {
            let Ok(data)=miniz_oxide::inflate::decompress_to_vec_with_limit(packed,m.unpacked) else {return Ok(None)};
            expanded=data;
            expanded.as_slice()
        } else {packed};
        if raw.len()!=m.unpacked || crc32fast::hash(raw)!=m.crc { return Ok(None); }
        lua.create_string(raw).map(Some)
    })?)?;
    Ok(Some(archive))
}
// Non-interlaced 8-bit PNG tiles. The detached image object stores CPU RGBA,
// with no graphics device or display resources owned by the server.
fn pyramid_pixels(png:&[u8]) -> Option<(usize,usize,Vec<u8>)> {
    if png.len()>1024*1024 || !png.starts_with(b"\x89PNG\r\n\x1a\n") {return None;}
    let number=|v:&[u8]| -> Option<usize> {Some(u32::from_be_bytes(v.try_into().ok()?) as usize)};
    let mut input=&png[8..];
    let (mut w,mut h,mut mode)=(0,0,0);
    let (mut palette,mut alpha):(&[u8],&[u8])=(&[],&[]);
    let mut compressed=Vec::new();
    loop {
        let n=number(input.get(..4)?)?;
        if n>input.len() || n+12>input.len() {return None;}
        let tag=&input[4..8];
        let data=&input[8..8+n];
        if crc32fast::hash(&input[4..n+8]) as usize!=number(&input[n+8..n+12])? {return None;}
        input=&input[n+12..];
        match tag {
            b"IHDR" if w==0 && n==13 => {
                w=number(&data[..4])?;
                h=number(&data[4..8])?;
                mode=data[9];
                if w==0 || h==0 || w>256 || h>256 || data[8]!=8 || data[10..]!=[0,0,0] {return None;}
            }
            b"PLTE" if w!=0 && n<=768 && n%3==0 => palette=data,
            b"tRNS" if n<=256 => alpha=data,
            b"IDAT" if w!=0 => compressed.extend_from_slice(data),
            b"IEND" if n==0 && w!=0 && input.is_empty() => break,
            _ if tag[0].is_ascii_lowercase() => {}
            _ => return None,
        }
    }
    let channels=match mode {0|3=>1,2=>3,4=>2,6=>4,_=>return None};
    let stride=w*channels;
    let expected=h*(1+stride);
    let filtered=miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&compressed,expected).ok()?;
    if filtered.len()!=expected {return None;}
    let mut above=vec![0u8;stride];
    let mut row=vec![0u8;stride];
    let mut pixels=Vec::with_capacity(w*h*4);
    for scan in filtered.chunks_exact(stride+1) {
        for j in 0..stride {
            let (a,c)=if j>=channels {(row[j-channels],above[j-channels])} else {(0,0)};
            let b=above[j];
            let predict=match scan[0] {
                0=>0, 1=>a, 2=>b, 3=>((u16::from(a)+u16::from(b))/2) as u8,
                4=>{
                    let p=i32::from(a)+i32::from(b)-i32::from(c);
                    let (da,db,dc)=((p-i32::from(a)).abs(),(p-i32::from(b)).abs(),(p-i32::from(c)).abs());
                    if da<=db && da<=dc {a} else if db<=dc {b} else {c}
                }
                _=>return None,
            };
            row[j]=scan[j+1].wrapping_add(predict);
        }
        for p in row.chunks_exact(channels) {
            let rgba=match mode {
                0=>[p[0],p[0],p[0],if alpha==[0,p[0]] {0} else {255}],
                2=>[p[0],p[1],p[2],if alpha==[0,p[0],0,p[1],0,p[2]] {0} else {255}],
                3=>{
                    let i=usize::from(p[0]);
                    let rgb=palette.get(3*i..3*i+3)?;
                    [rgb[0],rgb[1],rgb[2],alpha.get(i).copied().unwrap_or(255)]
                }
                4=>[p[0],p[0],p[0],p[1]],
                6=>[p[0],p[1],p[2],p[3]],
                _=>return None,
            };
            pixels.extend_from_slice(&rgba);
        }
        std::mem::swap(&mut row,&mut above);
    }
    Some((w,h,pixels))
}
fn decode_pyramid_image(lua:&Lua, input:mlua::String) -> mlua::Result<Option<mlua::Table>> {
    let Some((w,h,pixels))=pyramid_pixels(input.as_bytes().as_ref()) else {return Ok(None)};
    let image=lua.create_table()?;
    image.raw_set("width",w)?;
    image.raw_set("height",h)?;
    image.raw_set("pixels",lua.create_string(&pixels)?)?;
    Ok(Some(image))
}

fn inflate_visits(
    lua: &Lua,
    (source, expected): (mlua::String, usize),
) -> mlua::Result<mlua::String> {
    if expected == 0 || expected > 8 * 1024 * 1024 || source.as_bytes().len() > 8 * 1024 * 1024 {
        return Err(mlua::Error::runtime("invalid visited image size"));
    }
    let bytes = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(source.as_bytes().as_ref(), expected)
        .map_err(|_| mlua::Error::runtime("invalid compressed visited image"))?;
    if bytes.len() != expected {
        return Err(mlua::Error::runtime("incomplete visited image"));
    }
    lua.create_string(&bytes)
}

const MAP_GEOMETRY: &str = r#"
local api,f,cellKey,assetId=...
local floor,min,max=math.floor,math.min,math.max
local high,low=2147483647,-2147483648
local function record(class,t) return setmetatable(t,{__index=class,__metatable=false}) end
local function size(value)
    assert(type(value)=='number' and value%1==0 and value>=0 and value<=4194304,'invalid map buffer length')
    return value
end
local function short(value)
    assert(type(value)=='number' and value%1==0,'expected map coordinate')
    return (value+32768)%65536-32768
end
do
    local p={EARTH_RADIUS_METERS=6378137,EARTH_HALF_CIRCUMFERENCE_METERS=20037508.342789244,
        EARTH_CIRCUMFERENCE_METERS=40075016.68557849,MAX_LATITUDE_DEGREES=85.05112878,LOG_2=math.log(2)}
    MapProjection=p
    function p.new() return record(p,{}) end
    p.LngLat={new=function(x,y) return {longitude=x,latitude=y} end}
    p.BoundingBox={new=function(a,b) return {min=a,max=b} end}
    p.ProjectedMeters={new=function() return {x=0,y=0} end}
    function p.lngLatToProjectedMeters(v)
        local out=p.ProjectedMeters.new()
        out.x=v.longitude*p.EARTH_HALF_CIRCUMFERENCE_METERS/180
        out.y=math.log(math.tan(math.pi/4+v.latitude*math.pi/360))*p.EARTH_RADIUS_METERS
        return out
    end
    function p.exp2(n) return 2^n end
    function p.log2(n) return math.log(n)/p.LOG_2 end
    function p.metersPerTileAtZoom(zoom)
        local n=2^(zoom%32)
        if n>=2147483648 then n=n-4294967296 end
        return p.EARTH_CIRCUMFERENCE_METERS/n
    end
    function p.metersPerPixelAtZoom(zoom,tileSize) return p.EARTH_CIRCUMFERENCE_METERS/(p.exp2(zoom)*tileSize) end
    function p.zoomAtMetersPerPixel(meters,tileSize) return p.log2(p.EARTH_CIRCUMFERENCE_METERS/(meters*tileSize)) end
    function p.mapLngLatBounds()
        return p.BoundingBox.new({x=-180,y=-p.MAX_LATITUDE_DEGREES},{x=180,y=p.MAX_LATITUDE_DEGREES})
    end
    function p.mapProjectedMetersBounds()
        local b=p.mapLngLatBounds()
        local function convert(v) return p.lngLatToProjectedMeters(p.LngLat.new(v.x,v.y)) end
        return p.BoundingBox.new(convert(b.min),convert(b.max))
    end
end
local cell,geom,feature,points={}, {}, {}, {}
local data,map={},{}
local function resetBounds(t)
    t.minX,t.minY,t.maxX,t.maxY=high,high,low,low
end
local function expand(t,x,y,u,v)
    t.minX,t.minY=min(t.minX,x),min(t.minY,y)
    t.maxX,t.maxY=max(t.maxX,u),max(t.maxY,v)
end
WorldMapPoint={new=function() return {x=0,y=0} end}
WorldMapProperties={new=function() return HashMap.new() end}
WorldMapCell={new=function() return record(cell,{x=0,y=0,features=ArrayList.new(),priority=-1}) end}
do
    local buf={}
    function buf:position(n)
        if n==nil then return self.pos end
        assert(size(n)<=self.limitValue,'invalid map buffer position')
        self.pos=n
        return self
    end
    function buf:capacity() return self.cap end
    function buf:remaining() return self.limitValue-self.pos end
    function buf:flip() self.limitValue,self.pos=self.pos,0 return self end
    function buf:clear() self.limitValue,self.pos=self.cap,0 return self end
    function buf:put(i,v)
        local relative=v==nil
        if relative then v,i=i,self.pos end
        assert(size(i)<self.limitValue,'map buffer overflow')
        self.values[i]=self.convert(v)
        if relative then self.pos=i+1 end
        return self
    end
    function buf:get(i)
        local k=i or self.pos
        assert(size(k)<self.limitValue,'map buffer underflow')
        if not i then self.pos=k+1 end
        return self.values[k] or 0
    end
    for _,entry in ipairs({{'Point','pointBuffer',2,short},{'Index','indexBuffer',1,short},{'Triangle','triangleBuffer',1,f}}) do
        local name,field,scale,convert=entry[1],entry[2],entry[3],entry[4]
        cell['get'..name..'Buffer']=function(self,count)
            local b=self[field]
            local n=size(count*scale+(b and b.pos or 0))
            if not b then
                b=record(buf,{values={},cap=n,pos=0,limitValue=n,convert=convert})
                self[field]=b
            elseif b.cap<b.pos+n then b.cap,b.limitValue=n,n end
            return b
        end
    end
end
WorldMapPoints={new=function(owner)
    return record(points,{owner=owner,firstPoint=0,pointCount=0,minX=high,minY=0,maxX=0,maxY=0})
end}
function points:setPoints(first,count)
    self.firstPoint,self.pointCount=first,count
    self:invalidateBounds()
end
function points:numPoints() return self.pointCount end
function points:getX(i) return self.owner.cell.pointBuffer:get(self.firstPoint+i*2) end
function points:getY(i) return self.owner.cell.pointBuffer:get(self.firstPoint+i*2+1) end
function points:invalidateBounds() self.minX=high end
function points:calculateBoundIfNeeded() if self.minX==high then self:calculateBounds() end end
function points:calculateBounds()
    resetBounds(self)
    for i=0,self.pointCount-1 do
        local x,y=self:getX(i),self:getY(i)
        expand(self,x,y,x,y)
    end
end
for label,key in pairs({MinX='minX',MinY='minY',MaxX='maxX',MaxY='maxY'}) do
    points['get'..label]=function(self) self:calculateBoundIfNeeded() return self[key] end
    map['get'..label..'InSquares']=function(self) return self[key] end
    map['get'..label..'InCells']=function(self) local n=math.modf(self[key]/256) return n end
end
function points:isClockwise()
    local sum=0
    for i=0,self.pointCount-1 do
        local j=(i+1)%self.pointCount
        local value=(self:getX(j)-self:getX(i))*(self:getY(j)+self:getY(i))
        sum=f(sum+f((value+2147483648)%4294967296-2147483648))
    end
    return sum>0
end
function points:calculateLength(ui)
    local total,view=0,ui:getAPI()
    local x,y
    for i=0,self.pointCount-1 do
        local a,b=self:getX(i),self:getY(i)
        local u,v=view:worldToUIX(a,b),view:worldToUIY(a,b)
        if x then total=f(total+IsoUtils.DistanceTo(x,y,u,v)) end
        x,y=u,v
    end
    return total
end
WorldMapGeometry={
    Type=assert(api.enumClass('zombie.worldMap.WorldMapGeometry$Type')),
    PolygonHit=assert(api.enumClass('zombie.worldMap.WorldMapGeometry$PolygonHit')),
    TrianglesPerZoom={new=function() return {firstIndex=-1,indexCount=-1,delta=0} end},
}
function WorldMapGeometry.new(owner)
    return record(geom,{cell=owner,points=ArrayList.new(),minX=0,minY=0,maxX=0,maxY=0,firstIndex=-1,
        indexCount=-1,failedToTriangulate=false,vboIndex1=-1,vboIndex2=-1,vboIndex3=-1,vboIndex4=-1})
end
function geom:calculateBounds()
    resetBounds(self)
    for i=0,self.points:size()-1 do
        local p=self.points:get(i)
        p:calculateBounds()
        expand(self,p.minX,p.minY,p.maxX,p.maxY)
    end
end
function geom:isLeft(x,y,a,b,c,d)
    return f(f(f(a-x)*f(d-y))-f(f(c-x)*f(b-y)))
end
function geom:isPointInPolygon_WindingNumber(x,y,flags)
    local p,hits=self.points:get(0),0
    for i=0,p:numPoints()-1 do
        local j=(i+1)%p:numPoints()
        local x1,y1,x2,y2=p:getX(i),p:getY(i),p:getX(j),p:getY(j)
        if y1<=y then
            if y2>y and self:isLeft(x1,y1,x2,y2,x,y)>0 then hits=hits+1 end
        elseif y2<=y and self:isLeft(x1,y1,x2,y2,x,y)<0 then hits=hits-1 end
    end
    local kind=WorldMapGeometry.PolygonHit
    return hits==0 and kind.Outside or kind.Inside
end
function geom:containsPoint(x,y)
    return self.type==WorldMapGeometry.Type.Polygon and not self.points:isEmpty()
        and self:isPointInPolygon_WindingNumber(x,y,0)~=WorldMapGeometry.PolygonHit.Outside
end
function geom:findTriangles(delta)
    local list=self.trianglesPerZoom
    if list then for i=0,list:size()-1 do if list:get(i).delta==delta then return list:get(i) end end end
end
function geom:clearTriangles()
    self.firstIndex,self.indexCount=-1,-1
    if self.trianglesPerZoom then self.trianglesPerZoom:clear() self.trianglesPerZoom=nil end
end
function geom:dispose() self.points:clear() self:clearTriangles() end
WorldMapFeature={new=function(c) return record(feature,{cell=c,properties=WorldMapProperties.new()}) end}
for _,name in ipairs({'LineString','Point','Polygon'}) do
    feature['has'..name]=function(self) return self.geometry~=nil and self.geometry.type==WorldMapGeometry.Type[name] end
end
function feature:containsPoint(x,y) return self.geometry~=nil and self.geometry:containsPoint(x,y) end
function feature:clearTriangles() if self.geometry then self.geometry:clearTriangles() end end
function feature:dispose()
    if self.geometry then self.geometry:dispose() end
    self.properties:clear()
end
function cell:hitTest(x,y,result)
    x,y=f(x-self.x*256),f(y-self.y*256)
    for i=0,self.features:size()-1 do
        local item=self.features:get(i)
        if item:containsPoint(x,y) then result:add(item) end
    end
end
function cell:clearTriangles()
    self.priority,self.clipHigherPriorityCells=-1,nil
    for i=0,self.features:size()-1 do self.features:get(i):clearTriangles() end
    self.indexBuffer,self.triangleBuffer=nil,nil
end
function cell:dispose()
    for i=0,self.features:size()-1 do self.features:get(i):dispose() end
    self.features:clear()
    self.pointBuffer=nil
    self:clearTriangles()
end
local dataFiles={}
local function nameOf(path)
    if type(path)=='table' then return path.getPath and path:getPath() or path.path end
    return path
end
local function text(s) return type(s)=='string' and s:find('%S')~=nil end
WorldMapData={ASSET_TYPE={type=assetId}}
function WorldMapData.new(path,manager,params)
    return record(data,{path=path,manager=manager,cells=ArrayList.new(),cellLookup={},observers=ArrayList.new(),
        minX=0,minY=0,maxX=0,maxY=0,state='EMPTY'})
end
function data:getPath() return self.path end
function data:getType() return WorldMapData.ASSET_TYPE end
function data:getObserverCb() return self.observers end
function data:isReady() return self.state=='READY' end
function data:isEmpty() return self.state=='EMPTY' end
local function change(self,state)
    local old=self.state
    self.state=state
    if old==state then return end
    local list=ArrayList.new(self.observers)
    for i=0,list:size()-1 do list:get(i):onStateChanged(old,state,self) end
end
function data:clearTriangles()
    for i=0,self.cells:size()-1 do self.cells:get(i):clearTriangles() end
end
function data:clear()
    for i=0,self.cells:size()-1 do self.cells:get(i):dispose() end
    self.cells:clear()
    self.cellLookup={}
    self.minX,self.minY,self.maxX,self.maxY=0,0,0,0
end
function data:onBeforeEmpty()
    self:clear()
    change(self,'EMPTY')
end
function data:getCellKey(x,y) return cellKey(x,y) end
function data:getCell(x,y) return self.cellLookup[self:getCellKey(x,y)] end
function data:onLoaded()
    resetBounds(self)
    self.cellLookup={}
    for i=0,self.cells:size()-1 do
        local c=self.cells:get(i)
        self.cellLookup[self:getCellKey(c.x,c.y)]=c
        expand(self,c.x,c.y,c.x,c.y)
    end
    local key=nameOf(self.path)
    if key then dataFiles[key]=self end
    change(self,'READY')
end
function data:hitTest(x,y,out)
    local i,j=floor(f(x/256)),floor(f(y/256))
    if i>=self.minX and j>=self.minY and i<=self.maxX and j<=self.maxY then
        local c=self:getCell(i,j)
        if c then c:hitTest(x,y,out) end
    end
end
function WorldMapData.getOrCreateData(key)
    if dataFiles[key] then return dataFiles[key] end
    if type(key)=='string' and (key:sub(1,4)=='IGMB' or key:find('^%s*<') or api.mapResource(key) or api.mapResource(key..'.bin')) then
        local asset=WorldMapDataAssetManager.instance:createAsset(key)
        if asset.manager:startLoading(asset) then return asset end
    end
end
function WorldMapData.Reset() for _,d in pairs(dataFiles) do d:clearTriangles() end end
WorldMap={}
function WorldMap.new()
    return record(map,{data=ArrayList.new(),images=ArrayList.new(),streetData=ArrayList.new(),
        combinedStreets=WorldMapStreets.new('combined','combined'),lastDataInDirectory=ArrayList.new(),
        minDataX=0,minDataY=0,maxDataX=0,maxDataY=0,minX=0,minY=0,maxX=0,maxY=0,boundsFromData=false})
end
function map:setBoundsInCells(x,y,r,b) self:setBoundsInSquares(x*256,y*256,r*256+255,b*256+255) end
function map:setBoundsInSquares(x,y,r,b) self.minX,self.minY,self.maxX,self.maxY=x,y,r,b end
function map:setBoundsFromData()
    self.boundsFromData=true
    self:setBoundsInCells(self.minDataX,self.minDataY,self.maxDataX,self.maxDataY)
end
function map:setBoundsFromWorld()
    local g=getWorld():getMetaGrid()
    local x,y,r,b=g:getMinX(),g:getMinY(),g:getMaxX(),g:getMaxY()
    if x and y and r and b then self:setBoundsInCells(x,y,r,b) end
end
function map:addData(key)
    if not text(key) then return end
    local d=WorldMapData.getOrCreateData(key)
    if not d or self.data:contains(d) then return end
    d.relativeFileName=key
    self.data:add(d)
    d:getObserverCb():add(self)
    if d:isReady() then self:updateDataBounds() end
end
function map:getDataCount() return self.data:size() end
function map:getDataByIndex(i) return self.data:get(i) end
function map:hasData() return not self.data:isEmpty() end
function map:isDataLoaded()
    for i=0,self.data:size()-1 do if self.data:get(i):isEmpty() then return false end end
    return true
end
function map:clearData()
    for i=0,self.data:size()-1 do self.data:get(i):getObserverCb():remove(self) end
    self.data:clear()
    self.lastDataInDirectory:clear()
    self:updateDataBounds()
end
function map:isLastDataInDirectory(d) return self.lastDataInDirectory:contains(d) end
function map:endDirectoryData()
    if self:hasData() then
        local d=self.data:get(self.data:size()-1)
        if not self:isLastDataInDirectory(d) then self.lastDataInDirectory:add(d) end
    end
end
function map:updateDataBounds()
    local x,y,r,b=high,high,low,low
    for i=0,self.data:size()-1 do
        local d=self.data:get(i)
        if d:isReady() then x,y,r,b=min(x,d.minX),min(y,d.minY),max(r,d.maxX),max(b,d.maxY) end
    end
    if x>r then x,y,r,b=0,0,0,0 end
    self.minDataX,self.minDataY,self.maxDataX,self.maxDataY=x,y,r,b
end
function map:getCell(x,y)
    for i=0,self.data:size()-1 do
        local d=self.data:get(i)
        if d:isReady() then
            local c=d:getCell(x,y)
            if c then return c end
        end
    end
end
function map:onStateChanged(old,state,asset)
    self:updateDataBounds()
    if self.boundsFromData then self:setBoundsFromData() end
end
for label,axis in pairs({Width='X',Height='Y'}) do
    local a,b='min'..axis,'max'..axis
    data['get'..label..'InCells']=function(self) return self[b]-self[a]+1 end
    data['get'..label..'InSquares']=function(self) return (self[b]-self[a]+1)*256 end
    map['get'..label..'InCells']=function(self)
        return self['getMax'..axis..'InCells'](self)-self['getMin'..axis..'InCells'](self)+1
    end
    map['get'..label..'InSquares']=function(self) return self[b]-self[a]+1 end
    local function extent(self) return self['maxData'..axis]-self['minData'..axis]+1 end
    map['getData'..label..'InCells']=extent
    map['getData'..label..'InSquares']=function(self) return extent(self)*256 end
end
function map:addStreetData(name)
    if not text(name) then return end
    local group=WorldMapStreets.findRelative(name)
    if not group then
        local files=IsoLot and IsoLot.MapFiles
        if files then
            for i=0,files:size()-1 do
                local dir=files:get(i)
                local prefix='media/maps/'..dir.mapDirectoryName..'/'
                if name:sub(1,#prefix)==prefix then
                    group=WorldMapStreets.getOrCreateData(name,dir.mapDirectoryAbsolutePath..'/'..name:sub(#prefix+1))
                    break
                end
            end
        end
    end
    if not group or self.streetData:contains(group) then return end
    self.streetData:add(group)
    self.combinedStreets:combine(group)
    group:addListener(self)
end
function map:getStreetDataCount() return self.streetData:size() end
function map:getStreetDataByIndex(i) return self.streetData:get(i) end
function map:getStreetDataByRelativeFileName(name)
    for i=0,self.streetData:size()-1 do
        local group=self.streetData:get(i)
        if group:getRelativeFileName():lower()==name:lower() then return group end
    end
end
function map:clearStreetData()
    for i=0,self.streetData:size()-1 do self.streetData:get(i):removeListener(self) end
    self.streetData:clear()
    self.combinedStreets:clear()
end
for _,event in ipairs({'onAdd','onBeforeRemove','onAfterRemove','onBeforeModifyStreet','onAfterModifyStreet'}) do
    map[event]=function(self,street) self.combinedStreets:setDirty(true) end
end
local function appendImage(self,entry)
    if entry and not self.images:contains(entry) then self.images:add(entry) end
end
function map:addImages(dir)
    if not text(dir) then return end
    appendImage(self,WorldMapImages.getOrCreate(dir))
    self:addImagePyramid(ZomboidFileSystem.instance:getString(dir..'/forest.pyramid.zip'))
end
function map:addImagePyramid(path)
    if text(path) then appendImage(self,WorldMapImages.getOrCreateWithFileName(path)) end
end
function map:hasImages() return not self.images:isEmpty() end
function map:getImagesCount() return self.images:size() end
function map:getImagesByIndex(i) return self.images:get(i) end
function map:clearImages() self.images:clear() end
function map:getWorldMapImagesByFileName(name)
    if not text(name) then return end
    for i=0,self.images:size()-1 do
        local entry=self.images:get(i)
        if entry:getAbsolutePath():lower()==name:lower() then return entry end
    end
end
function WorldMap.Reset()
    for _,name in ipairs({'WorldMapSettings','WorldMapVisited','WorldMapData','WorldMapImages',
            'MapSymbolDefinitions','MapItem','MapFiles'}) do
        local resource=_G[name]
        if resource and resource.Reset then resource.Reset() end
    end
end
-- Binary and XML readers consume VM-local bytes only. The map key is
-- metadata, never an operating-system file name.
local xml,binary={},{}
WorldMapXML,WorldMapBinary={},{}
local function reader(methods)
    return record(methods,{properties=WorldMapProperties.new(),sharedProperties=ArrayList.new(),
        stringTable={},point=WorldMapPoint.new()})
end
function WorldMapXML.new() return reader(xml) end
function WorldMapBinary.new() return reader(binary) end
local function properties(self,source)
    for i=0,self.sharedProperties:size()-1 do
        local p=self.sharedProperties:get(i)
        if p:equals(source) then return p end
    end
    local p=WorldMapProperties.new()
    p:putAll(source)
    self.sharedProperties:add(p)
    return p
end
xml.getOrCreateProperties,binary.getOrCreateProperties=properties,properties
local function staged(d,parse)
    local temp=WorldMapData.new(nil,nil)
    parse(temp)
    d.cells:addAll(temp.cells)
    return true
end
function binary:readByte(input)
    local i=input.at
    local result=assert(input.raw:byte(i),'truncated world map')
    input.at=i+1
    return result
end
function binary:readInt(input)
    local a,b,c,d=self:readByte(input),self:readByte(input),self:readByte(input),self:readByte(input)
    return (a+b*256+c*65536+d*16777216+2147483648)%4294967296-2147483648
end
function binary:readShort(input)
    local a,b=self:readByte(input),self:readByte(input)
    return short(a+256*b)
end
function binary:readStringTable(input)
    local count=self:readInt(input)
    assert(count>=0 and count<=32768,'invalid map string count')
    local strings={}
    for i=0,count-1 do
        local n=self:readShort(input)
        assert(n>=0 and n<=1022 and input.at+n-1<=#input.raw,'invalid map string length')
        strings[i]=input.raw:sub(input.at,input.at+n-1)
        input.at=input.at+n
    end
    self.stringTable=strings
end
function binary:readStringIndexed(input)
    return assert(self.stringTable[self:readShort(input)],'unknown map string index')
end
function binary:parseGeometryCoordinates(c,input,path)
    local n=self:readShort(input)
    local storage=c:getPointBuffer(size(n))
    assert(storage:position()<=32767,'map coordinate offset too large')
    path:setPoints(storage:position(),n)
    for _=1,n do storage:put(self:readShort(input)) storage:put(self:readShort(input)) end
end
function binary:parseGeometry(c,input)
    local g=WorldMapGeometry.new(c)
    g.type=assert(WorldMapGeometry.Type[self:readStringIndexed(input)],'unknown map geometry')
    for _=1,self:readByte(input) do
        local p=WorldMapPoints.new(g)
        self:parseGeometryCoordinates(c,input,p)
        g.points:add(p)
    end
    g:calculateBounds()
    return g
end
function binary:parseFeatureProperties(input,item)
    local p=self.properties
    p:clear()
    for _=1,self:readByte(input) do
        local name,value=self:readStringIndexed(input),self:readStringIndexed(input)
        p:put(name,value)
    end
    item.properties=self:getOrCreateProperties(p)
end
function binary:parseFeature(c,input)
    local item=WorldMapFeature.new(c)
    item.geometry=self:parseGeometry(c,input)
    self:parseFeatureProperties(input,item)
    return item
end
function binary:parseCell(input)
    local x=self:readInt(input)
    if x==-1 then return end
    local c=WorldMapCell.new()
    c.x,c.y=x,self:readInt(input)
    local count=size(self:readInt(input))
    assert(4*count<=#input.raw-input.at+1,'invalid map feature count')
    for _=1,count do c.features:add(self:parseFeature(c,input)) end
    return c
end
function binary:read(bytes,d)
    assert(type(bytes)=='string' and #bytes<=8388608 and bytes:sub(1,4)=='IGMB','invalid map magic')
    local input={raw=bytes,at=5}
    assert(self:readInt(input)==2 and self:readInt(input)==256,'unsupported map geometry version')
    local w,h=size(self:readInt(input)),size(self:readInt(input))
    self:readStringTable(input)
    assert(4*w*h<=#bytes-input.at+1,'invalid map cell count')
    return staged(d,function(target)
        for _=1,w*h do
            local c=self:parseCell(input)
            if c then target.cells:add(c) end
        end
    end)
end
local entities={lt='<',gt='>',quot='"',apos="'",amp='&'}
local function unescape(value)
    return (value:gsub('&([^;]+);',function(key)
        if entities[key] then return entities[key] end
        local code=key:match('^#x(%x+)$')
        local n=code and tonumber(code,16) or tonumber(key:match('^#(%d+)$'))
        assert(n and n>0 and n<=1114111 and (n<55296 or n>57343),'invalid XML reference')
        local byte=string.char
        if n<128 then return byte(n) end
        local b=128+n%64
        if n<2048 then return byte(192+floor(n/64),b) end
        local c=128+floor(n/64)%64
        if n<65536 then return byte(224+floor(n/4096),c,b) end
        return byte(240+floor(n/262144),128+floor(n/4096)%64,c,b)
    end))
end
function WorldMapXML.parseDocument(bytes)
    assert(type(bytes)=='string' and #bytes<=8388608,'invalid XML size')
    local at=bytes:sub(1,3)==string.char(239,187,191) and 4 or 1
    local stack,root={},nil
    while at<=#bytes do
        local i=bytes:find('%S',at)
        if not i then break end
        if bytes:sub(i,i+3)=='<!--' then
            at=assert(bytes:find('-->',i+4,true),'unterminated XML comment')+3
        elseif bytes:sub(i,i+1)=='<?' then
            at=assert(bytes:find('?>',i+2,true),'unterminated XML declaration')+2
        else
            local start,last,closing,tag=bytes:find('<(/?)([%a_][%w_.:-]*)',i)
            assert(start==i,'invalid XML node')
            at=last+1
            if closing=='/' then
                local top=table.remove(stack)
                local endTag=bytes:find('%S',at)
                assert(top and top.tag==tag and endTag and bytes:sub(endTag,endTag)=='>','mismatched XML end tag')
                at=endTag+1
            else
                assert(#stack<64,'map XML nesting limit')
                local element={tag=tag}
                if #stack>0 then
                    local parent=stack[#stack]
                    parent[#parent+1]=element
                else assert(not root,'multiple XML roots') root=element end
                while true do
                    local j=assert(bytes:find('%S',at),'unterminated XML tag')
                    if bytes:sub(j,j+1)=='/>' then at=j+2 break end
                    if bytes:sub(j,j)=='>' then stack[#stack+1]=element at=j+1 break end
                    local first,finish,name,quote=bytes:find([=[([%a_][%w_.:-]*)%s*=%s*(["'])]=],j)
                    assert(first==j and element[name]==nil,'invalid XML attribute')
                    local close=assert(bytes:find(quote,finish+1,true),'unterminated XML value')
                    element[name]=unescape(bytes:sub(finish+1,close-1))
                    at=close+1
                end
            end
        end
    end
    assert(root and #stack==0,'missing map XML root or closing tag')
    return root
end
local function integer(s)
    local n=s and s:match('^[+-]?%d+$') and tonumber(s)
    return n and n>=low and n<=high and n or 0
end
function xml:parsePoint(node,p)
    p.x,p.y=integer(node.x),integer(node.y)
    return p
end
local function each(node,name,visit)
    for _,child in ipairs(node) do if child.tag:lower()==name then visit(child) end end
end
function xml:countPoints(node)
    local n=0
    each(node,'point',function() n=n+1 end)
    return n
end
function xml:parseGeometryCoordinates(node,path)
    local count=self:countPoints(node)
    if count==0 then return end
    local buf=path.owner.cell:getPointBuffer(count)
    local first=buf:position()
    assert(first<=32767 and count<=32767,'invalid map point span')
    each(node,'point',function(child)
        local p=self:parsePoint(child,self.point)
        buf:put(p.x) buf:put(p.y)
    end)
    -- The offset counts shorts, but the point accessor strides coordinate pairs.
    path:setPoints(first,(buf:position()-first)/2)
end
function xml:parseGeometry(c,node)
    local g=WorldMapGeometry.new(c)
    g.type=assert(WorldMapGeometry.Type[node.type],'unknown map geometry')
    each(node,'coordinates',function(child)
        local p=WorldMapPoints.new(g)
        self:parseGeometryCoordinates(child,p)
        g.points:add(p)
    end)
    g:calculateBounds()
    return g
end
function xml:parseFeatureProperties(node,item)
    local p=self.properties
    p:clear()
    each(node,'property',function(child) p:put(child.name or '',child.value or '') end)
    item.properties=self:getOrCreateProperties(p)
end
function xml:parseFeature(c,node)
    local item=WorldMapFeature.new(c)
    each(node,'geometry',function(child)
        assert(not item.geometry,'only one feature geometry is supported')
        item.geometry=self:parseGeometry(c,child)
    end)
    each(node,'properties',function(child) self:parseFeatureProperties(child,item) end)
    return item
end
function xml:parseCell(node)
    local c=WorldMapCell.new()
    c.x,c.y=integer(node.x),integer(node.y)
    each(node,'feature',function(child) c.features:add(self:parseFeature(c,child)) end)
    return c
end
function xml:parseWorld(root,d)
    each(root,'cell',function(node) d.cells:add(self:parseCell(node)) end)
end
function xml:read(bytes,d,file)
    local root
    if file and (bytes:find('x_include',1,true) or bytes:find('x_extends',1,true)) then
        root=PZXmlUtil.readMap(file)
    elseif not file and not bytes:find('<',1,true) and PZXmlUtil.hasDocument(bytes) then
        root=PZXmlUtil.readMap(bytes)
    else root=WorldMapXML.parseDocument(bytes) end
    if root.tag~='world' then return false end
    return staged(d,function(target) self:parseWorld(root,target) end)
end
local loader={}
WorldMapDataAssetManager={new=function() return record(loader,{}) end}
WorldMapDataAssetManager.instance=WorldMapDataAssetManager.new()
function loader:loadCallback(d,result)
    if result==true then d:onLoaded() else change(d,'FAILURE') end
end
local function direct(path)
    return type(path)=='string' and (path:sub(1,4)=='IGMB' or path:find('^%s*<'))
end
local function makeTask(parser)
    local task={}
    function task.new(target,file,fs,callback)
        return record(task,{worldMapData=target,filename=file,fileSystem=fs,callback=callback})
    end
    function task:getErrorMessage() return self.filename end
    function task:done() self.worldMapData,self.filename=nil,nil end
    function task:call()
        local file=self.filename
        if direct(file) then return parser.new():read(file,self.worldMapData)==true end
        local bytes=api.mapResource(file)
        if bytes then return parser.new():read(bytes,self.worldMapData,file)==true end
        return parser==WorldMapXML and PZXmlUtil.hasDocument(file)
            and parser.new():read(file,self.worldMapData)==true
    end
    return task
end
FileTask_LoadWorldMapBinary=makeTask(WorldMapBinary)
FileTask_LoadWorldMapXML=makeTask(WorldMapXML)
function loader:createAsset(path,params)
    local d=WorldMapData.new(path,self,params)
    local name=nameOf(path)
    if name and not direct(name) then
        d.changed=function() self:startLoading(d) end
        api.watchMapResource(name,d.changed)
        api.watchMapResource(name..'.bin',d.changed)
    end
    return d
end
function loader:destroyAsset(d)
    local name=nameOf(d.path)
    if d.changed then
        api.watchMapResource(name,nil,d.changed)
        api.watchMapResource(name..'.bin',nil,d.changed)
        d.changed=nil
    end
    if name and dataFiles[name]==d then dataFiles[name]=nil end
    d:onBeforeEmpty()
end
function loader:startLoading(d)
    local file=nameOf(d.path)
    if type(d.path)=='table' then file=d.path.binary or d.path.xml or file end
    if not file then return false end
    local binary=file:sub(1,4)=='IGMB'
    if not direct(file) and api.mapResource(file..'.bin') then file,binary=file..'.bin',true end
    local taskClass=binary and FileTask_LoadWorldMapBinary or FileTask_LoadWorldMapXML
    local stagedData=WorldMapData.new(nil,self)
    local task=taskClass.new(stagedData,file,ZomboidFileSystem.instance,function(ok)
        if ok then
            if d:isReady() then d:onBeforeEmpty() else d:clear() end
            d.cells=stagedData.cells
            self:loadCallback(d,true)
        elseif not d:isReady() then self:loadCallback(d,false) end
    end)
    task.priority=GameWindow and GameWindow.states and GameWindow.states.current and 4 or 6
    d.task=task
    local complete,result=api.protectedCall(task.call,task)
    task:done()
    d.task=nil
    task.callback(complete and result==true)
    if not complete then return false,result end
    return result
end
"#;

const MAP_IMAGES: &str = r#"
local api,f,archive,decode=...
local floor,min,max,ceil=math.floor,math.min,math.max,math.ceil
local function record(cls,t) return setmetatable(t,{__index=cls,__metatable=false}) end
local definitions={}
MapDefinitions=definitions
local active
function definitions.new() return record(definitions,{definitions=ArrayList.new()}) end
function definitions.getInstance()
    if not active then active=definitions.new() end
    return active
end
function definitions:initDefinitionsFromLua()
    local init=type(LootMaps)=='table' and rawget(LootMaps,'Init')
    if type(init)=='table' then
        for id in pairs(init) do if type(id)=='string' then self.definitions:add(id) end end
    end
end
function definitions:pickRandom()
    if self.definitions:isEmpty() then self:initDefinitionsFromLua() end
    if self.definitions:isEmpty() then return 'Default' end
    return self.definitions:get(ZombRand(self.definitions:size()))
end
function definitions.Reset()
    if active then active.definitions:clear() active=nil end
end

local p,images,cache={TILE_SIZE=256},{},{}
ImagePyramid,WorldMapImages=p,images
local xyz,yz,keys={},{},{}
p.ImageKeyXYZ,p.ImageKeyYZ=xyz,yz
function yz.new() return record(yz,{z={}}) end
function yz:get(x,y,z)
    if not self.z[z] then self.z[z]=string.format('%dx%dx%d',x,y,z) end
    return self.z[z]
end
function xyz.new() return record(xyz,{yz={}}) end
function xyz:get(x,y,z)
    if not self.yz[y] then self.yz[y]=yz.new() end
    return self.yz[y]:get(x,y,z)
end
function p.getKey(x,y,z)
    if not keys[x] then keys[x]=xyz.new() end
    return keys[x]:get(x,y,z)
end
local function tile(x,y,z) return string.format('%d/tile%dx%d.png',z,x,y) end
local function integer(s)
    local n=tonumber(s)
    if n and n==floor(n) and n>=-2147483648 and n<=2147483647 then return n end
    return -1
end
local function resetQueues(t)
    t.queueCancel,t.queueCalled,t.queueRender,t.queueLoading,t.fileTasks={},{},{},{},{}
end
function p.new()
    local t=record(p,{textures={},missing={},minX=0,minY=0,maxX=0,maxY=0,minZ=0,maxZ=0,
        imageWidth=-1,imageHeight=-1,resolution=1,clampS=33071,clampT=33071,minFilter=9729,magFilter=9728,
        requestNumber=0,texturesLoadedThisFrame=0,maxTextures=100,textureCount=0,destroyed=false})
    resetQueues(t)
    return t
end
function p:setDirectory(directory)
    self.zipFile,self.zipFs,self.directory=nil,nil,directory
end
function p:openZipFile()
    local bytes=api.readPyramidArchive(self.zipFile)
    if bytes then return archive(bytes) end
end
local clamp={clamp_to_edge=33071,['repeat']=10497}
local filter={linear=9729,nearest=9728}
function p:readInfoFile()
    local raw=self.zipFs and self.zipFs.read('pyramid.txt')
    if not raw or #raw>65536 then return end
    for line in raw:gmatch('[^\r\n]+') do
        local name,value=line:match('^([%a]+)=%s*(.-)%s*$')
        if name=='bounds' or name=='imageSize' then
            local values={}
            for s in value:gmatch('%S+') do values[#values+1]=integer(s) end
            if name=='bounds' and #values==4 then self.minX,self.minY,self.maxX,self.maxY=unpack(values)
            elseif name=='imageSize' and #values==2 then self.imageWidth,self.imageHeight=unpack(values) end
        elseif name=='clampS' or name=='clampT' then self[name]=clamp[value:lower()] or self[name]
        elseif name=='minFilter' or name=='magFilter' then self[name]=filter[value:lower()] or self[name]
        elseif name=='resolution' then self.resolution=f(tonumber(value) or 1) end
    end
end
function p:setZipFile(name)
    self.zipFile,self.directory=name,nil
    self.zipFs=self:openZipFile()
    self:readInfoFile()
    if self.imageWidth==-1 then self.imageWidth,self.imageHeight=self.maxX-self.minX,self.maxY-self.minY end
    self.resolution=f(f(self.maxX-self.minX)/f(self.imageWidth))
    self.minZ,self.maxZ=2147483647,-2147483648
    if self.zipFs then
        for path in pairs(self.zipFs.paths) do
            local z=tonumber(path:match('^(%d+)/'))
            if z then self.minZ,self.maxZ=min(z,self.minZ),max(z,self.maxZ) end
        end
    end
end
for _,name in ipairs({'MinFilter','MagFilter','ClampS','ClampT','MinX','MinY','MinZ','MaxX','MaxY','MaxZ','Resolution'}) do
    local key=name:sub(1,1):lower()..name:sub(2)
    p['get'..name]=function(self) return self[key] end
end
function p:isValidTile(x,y,z)
    if z<self.minZ or z>self.maxZ or x<0 or y<0 then return false end
    local divisor=256*2^z
    return x<=floor(max(0,self.imageWidth)/divisor) and y<=floor(max(0,self.imageHeight)/divisor)
end
function p:calculateMetersPerTile(z)
    local width=ceil(self.imageWidth/16)*16
    return 256*((width/self.imageWidth)*(self.maxX-self.minX)/floor(width/2^z))
end
function p:calculateTilesCoveringCellF(cx,cy,meters,out)
    local left,top=cx*256,cy*256
    if min(left+256,self.maxX)<=max(left,self.minX) or min(top+256,self.maxY)<=max(top,self.minY) then return false end
    local function bound(d) return floor(f(f(d)/meters)) end
    out[1],out[2]=bound(left-self.minX),bound(top-self.minY)
    out[3],out[4]=bound(left+256-self.minX),bound(top+256-self.minY)
    return true
end
function p:calculateTilesCoveringCell(cx,cy,z,out)
    return self:calculateTilesCoveringCellF(cx,cy,f(self:calculateMetersPerTile(z)),out)
end
local function mark(self,coords,z,byCell)
    if self.maxZ<0 or self.maxZ>30 then return end
    local count,required=0,{}
    local function need(x,y)
        if not self:isValidTile(x,y,z) then return end
        local key=p.getKey(x,y,z)
        if not required[key] then count=count+1 required[key]=true end
        local entry=self.textures[key]
        if entry then entry.requiredThisFrame=true end
    end
    if z<self.maxZ and z>=self.minZ then
        local meters,out=f(self:calculateMetersPerTile(z)),{}
        for i=0,coords:size()-2,2 do
            local x,y=coords:get(i),coords:get(i+1)
            if not byCell then need(x,y)
            elseif meters>0 and self:calculateTilesCoveringCellF(x,y,meters,out) then
                assert((out[3]-out[1]+1)*(out[4]-out[2]+1)<=16384,'pyramid cell span')
                for ty=out[2],out[4] do for tx=out[1],out[3] do need(tx,ty) end end
            end
        end
    end
    local div=2^self.maxZ
    local nx,ny=ceil(floor(self.imageWidth/div)/256),ceil(floor(self.imageHeight/div)/256)
    self.maxTextures=max(self.maxTextures,count+nx*ny)
end
function p:calculateRequiredTiles(coords,z) mark(self,coords,z,false) end
function p:calculateRequiredTilesForCells(coords,z) mark(self,coords,z,true) end
local tileType,task={},{}
p.TextureState=api.enumClass('zombie.worldMap.ImagePyramid$TextureState')
local state=p.TextureState
p.PyramidTexture=tileType
function tileType.new()
    return record(tileType,{x=0,y=0,z=0,requestNumber=0,requiredThisFrame=false,state=state.Init})
end
function tileType:getX() return self.x end
function tileType:getY() return self.y end
function tileType:getZ() return self.z end
function tileType:getTextureID() return self.textureId end
function tileType:isReady() return self.state==state.Ready end
local function push(q,v) q[#q+1]=v end
p.FileTaskRequest={new=function(owner,key,path) return {pyramid=owner,key=key,path=path} end}
p.FileTaskResult={new=function(key,data) return {key=key,imageData=data} end}
FileTask_LoadImagePyramidTexture=task
function task.new(owner,path,key,fs,cb)
    return record(task,{pyramid=owner,path=path,key=key,fileSystem=fs,cb=cb,priority=10,asyncOp=-1,cancelled=false})
end
function task:getErrorMessage() return '???' end
function task:call()
    if not self.cancelled and self.pyramid.zipFs then
        local data=self.pyramid.zipFs.read(self.path)
        if data then
            self.imageData=decode(data)
            self.pyramid:onFileTaskCalled(self)
        end
    end
    return self
end
function task:done()
    if self.cancelled then self.pyramid:onFileTaskCancelled(self)
    else self.pyramid:onFileTaskFinished(self) end
end
function p:disposeImageData(data)
    if data then data.pixels=nil end
end
function p:onFileTaskCalled(t) push(self.queueCalled,t) end
function p:onFileTaskCancelled(t)
    if self.fileTasks[t.key]==t then self.fileTasks[t.key]=nil end
    self:disposeImageData(t.imageData)
    t.imageData=nil
end
function p:onFileTaskFinished(t)
    if self.fileTasks[t.key]==t then
        self.fileTasks[t.key]=nil
        push(self.queueRender,p.FileTaskResult.new(t.key,t.imageData))
    else self:disposeImageData(t.imageData) end
    t.imageData=nil
end
function p:startLoadingFromZip(entry,path)
    if entry.state~=state.Loading then
        entry.state=state.Loading
        push(self.queueLoading,p.FileTaskRequest.new(self,entry.key,path))
    end
end
function p:cancelFileTask(t)
    t.cancelled,t.asyncOp=true,-1
    self:onFileTaskCancelled(t)
end
function p:checkCalledQueue()
    for _,t in ipairs(self.queueCalled) do if t.cancelled then self:onFileTaskCancelled(t) end end
    self.queueCalled={}
end
function p:checkCancelQueue()
    for _,key in ipairs(self.queueCancel) do
        local t=self.fileTasks[key]
        if t then self:cancelFileTask(t) end
    end
    self.queueCancel={}
end
function p:checkLoadingQueue()
    local pending=self.queueLoading
    self.queueLoading={}
    for _,request in ipairs(pending) do
        local key=request.key
        local entry=self.textures[key]
        if entry and entry.state==state.Loading then
            if #self.queueRender>=5 then push(self.queueLoading,request)
            else
                local old=self.fileTasks[key]
                if old then self:cancelFileTask(old) end
                local t=task.new(self,request.path,key,self.zipFs)
                self.fileTasks[key]=t
                t:call():done()
            end
        end
    end
end
local function dispose(entry)
    if entry.textureId then
        entry.textureId.pixels=nil
        entry.textureId:destroy()
        entry.textureId=nil
    end
    entry.state=state.Init
end
function p:replaceTextureData(entry,data)
    local id=entry.textureId
    if id and (id:getWidth()~=data.width or id:getHeight()~=data.height) then dispose(entry) id=nil end
    if not id then id=Texture.new(data.width,data.height,0) end
    id.pixels=data.pixels
    entry.textureId=id
    self:disposeImageData(data)
end
function p:checkQueue()
    while #self.queueRender>0 do
        local result=table.remove(self.queueRender,1)
        local entry=self.textures[result.key]
        if not entry or entry.state==state.Cancelled then self:disposeImageData(result.imageData)
        elseif not result.imageData then
            entry.requestNumber=0
            self.missing[entry.key]=true
        else
            self:replaceTextureData(entry,result.imageData)
            entry.state=state.Ready
            self.texturesLoadedThisFrame=self.texturesLoadedThisFrame+1
            if self.texturesLoadedThisFrame>=5 then break end
        end
    end
end
function p:resetRequestNumbers()
    local sorted={}
    for _,t in pairs(self.textures) do push(sorted,t) end
    table.sort(sorted,function(a,b) return a.requestNumber<b.requestNumber end)
    for i,t in ipairs(sorted) do t.requestNumber=i end
    self.requestNumber=#sorted+1
end
local function touch(self,entry)
    entry.requestNumber,entry.requiredThisFrame=self.requestNumber,true
    self.requestNumber=self.requestNumber+1
    if self.requestNumber>=2147483647 then self:resetRequestNumbers() end
    return entry
end
function p:checkTextureCache(x,y,z,key)
    local entry
    if self.textureCount>=self.maxTextures then
        for _,t in pairs(self.textures) do
            if t.z~=self.maxZ and not t.requiredThisFrame and (not entry or t.requestNumber<entry.requestNumber) then entry=t end
        end
        if entry then self.textures[entry.key]=nil
        elseif z==self.maxZ then self.maxTextures=self.maxTextures+1
        else return end
    end
    if not entry then entry=tileType.new() self.textureCount=self.textureCount+1 end
    entry.x,entry.y,entry.z,entry.key,entry.state=x,y,z,key,state.Init
    self.textures[key]=entry
    return touch(self,entry)
end
function p:getTexture(x,y,z)
    self:checkQueue()
    if self.destroyed or not self:isValidTile(x,y,z) then return end
    local key=p.getKey(x,y,z)
    local entry=self.textures[key]
    if entry then touch(self,entry)
    elseif self.missing[key] or not self.zipFs then return
    else
        if not self.zipFs.paths[tile(x,y,z)] then self.missing[key]=true return end
        entry=self:checkTextureCache(x,y,z,key)
    end
    if entry and (entry.state==state.Init or entry.state==state.Cancelled) then
        self:startLoadingFromZip(entry,tile(x,y,z))
    end
    return entry
end
function p:getImage(x,y,z)
    local key=p.getKey(x,y,z)
    if self.missing[key] or not self.directory then return end
    local path=self.directory..'/'..tile(x,y,z)
    if not fileExists(path) then self.missing[key]=true return end
    return Texture.getSharedTexture(ZomboidFileSystem.instance:getString(path))
end
function p:getReadyTexture(x,y,z)
    self:checkQueue()
    local t=self.textures[p.getKey(x,y,z)]
    if t and t:isReady() then return touch(self,t) end
end
function p:getLowerResTexture(x,y,z)
    if z<0 or self.maxZ>30 then return end
    local tx,ty=x,y
    for level=z+1,self.maxZ do
        tx,ty=floor(tx/2),floor(ty/2)
        local found=self:getReadyTexture(tx,ty,level)
        if found then return found end
    end
    if self:isValidTile(tx,ty,self.maxZ) then
        local t=self:getTexture(tx,ty,self.maxZ)
        if t and t:isReady() then return t end
    end
end
function p:startFrame()
    self.texturesLoadedThisFrame=0
    for _,t in pairs(self.textures) do t.requiredThisFrame=false end
end
function p:endFrame()
    for _,t in pairs(self.textures) do
        if t.z~=self.maxZ and not t.requiredThisFrame and t.state==state.Loading then
            t.state=state.Cancelled
            push(self.queueCancel,t.key)
        end
    end
end
function p:isDestroyed() return self.destroyed end
function p:destroy()
    self.destroyed=true
    for _,t in pairs(self.fileTasks) do self:cancelFileTask(t) end
    for _,result in ipairs(self.queueRender) do self:disposeImageData(result.imageData) end
    resetQueues(self)
    self.zipFs=nil
    for _,entry in pairs(self.textures) do dispose(entry) end
    self.missing,self.textures,self.textureCount={},{},0
end
function images.new() return record(images,{}) end
function images.getOrCreateWithFileName(name)
    if cache[name] then return cache[name] end
    if not api.readPyramidArchive(name) then return end
    local t=images.new()
    t.absolutePath=name
    t.pyramid=p.new()
    t.pyramid:setZipFile(name)
    if not t.pyramid.zipFs or t.pyramid.minZ>t.pyramid.maxZ or
        t.pyramid.imageWidth<=0 or t.pyramid.imageHeight<=0 then return end
    cache[name]=t
    return t
end
function images.getOrCreate(dir)
    return images.getOrCreateWithFileName(ZomboidFileSystem.instance:getString(dir..'/pyramid.zip'))
end
function images.checkLoadingQueue()
    for _,t in pairs(cache) do
        t.pyramid:checkCalledQueue()
        t.pyramid:checkCancelQueue()
        t.pyramid:checkLoadingQueue()
    end
end
function images.startFrame() for _,t in pairs(cache) do t.pyramid:startFrame() end end
function images.endFrame() for _,t in pairs(cache) do t.pyramid:endFrame() end end
function images:getAbsolutePath() return self.absolutePath end
function images:getPyramid() return self.pyramid end
for _,name in ipairs({'MinX','MinY','MaxX','MaxY','Resolution'}) do
    local get='get'..name
    images[get]=function(self) return self.pyramid[get](self.pyramid) end
end
function images:getWidthInSquares() return self:getMaxX()-self:getMinX()+1 end
function images:getHeightInSquares() return self:getMaxY()-self:getMinY()+1 end
function images:getZoom(zoom)
    local z=zoom>=16 and 0 or zoom>=15 and 1 or zoom>=14 and 2 or zoom>=13 and 3 or 4
    return min(self.pyramid.maxZ,max(self.pyramid.minZ,z))
end
function images:destroy() self.pyramid:destroy() end
function images.Reset()
    for _,t in pairs(cache) do t:destroy() end
    cache,keys={},{}
end
"#;

const MAP_VIEW: &str = r#"
local api,f,cellKey=...
local min,max,floor,abs,sqrt=math.min,math.max,math.floor,math.abs,math.sqrt
local function int(n) return n<0 and math.ceil(n) or floor(n) end
local function record(cls,t) return setmetatable(t,{__index=cls,__metatable=false}) end
local function mix(x,y,t) return f(x+f((y-x)*t)) end

-- The renderer's map camera is orthographic. Store its four columns in
-- JOML order and invert only the affine transform for pick rays.
local renderer={}
WorldMapRenderer=renderer
local function identity(m)
    for c=0,3 do for r=0,3 do m['m'..c..r]=c==r and 1 or 0 end end
    return m
end
local function product(dest,a,b)
    for c=0,3 do
        for r=0,3 do
            local v=0
            for k=0,3 do v=v+a['m'..k..r]*b['m'..c..k] end
            dest['m'..c..r]=f(v)
        end
    end
    return dest
end
local function quaternion(x,y,z,w) return {x=x or 0,y=y or 0,z=z or 0,w=w or 1} end
local function target(iso)
    if not iso then return quaternion() end
    local a,b=math.pi/6,math.pi/8
    local s,c=math.sin(a),math.cos(a)
    return quaternion(s*math.cos(b),-s*math.sin(b),c*math.sin(b),c*math.cos(b))
end
local function slerp(a,b,t)
    local d=a.x*b.x+a.y*b.y+a.z*b.z+a.w*b.w
    local x,y=1-t,t
    if abs(d)<0.999999 then
        local theta=math.acos(abs(d))
        x,y=math.sin(x*theta)/math.sin(theta),math.sin(y*theta)/math.sin(theta)
    end
    if d<0 then y=-y end
    return quaternion(x*a.x+y*b.x,x*a.y+y*b.y,x*a.z+y*b.z,x*a.w+y*b.w)
end
local function rotation(m,q)
    local x,y,z,w=q.x,q.y,q.z,q.w
    identity(m)
    m.m00,m.m01,m.m02=f(1-2*(y*y+z*z)),f(2*(x*y+z*w)),f(2*(x*z-y*w))
    m.m10,m.m11,m.m12=f(2*(x*y-z*w)),f(1-2*(x*x+z*z)),f(2*(y*z+x*w))
    m.m20,m.m21,m.m22=f(2*(x*z+y*w)),f(2*(y*z-x*w)),f(1-2*(x*x+y*y))
    return m
end
api.matrixMath={single=f,rotation=rotation,product=product}
local function unproject(m,x,y,z,out)
    x,y,z=x-m.m30,y-m.m31,z-m.m32
    local a,b,c=m.m00,m.m10,m.m20
    local d,e,g=m.m01,m.m11,m.m21
    local h,i,j=m.m02,m.m12,m.m22
    local det=a*(e*j-g*i)+b*(g*h-d*j)+c*(d*i-e*h)
    if det==0 then return out:set(0) end
    return out:set(((e*j-g*i)*x+(c*i-b*j)*y+(b*g-c*e)*z)/det,
        ((g*h-d*j)*x+(a*j-c*h)*y+(c*d-a*g)*z)/det,
        ((d*i-e*h)*x+(b*h-a*i)*y+(a*e-b*d)*z)/det)
end
for kind,create in pairs({
    Matrix4f=function() return identity({}) end,
    Quaternionf=quaternion,
    Vector2=function() return Vector2.new() end,
    Vector3f=function() return Vector3f.new() end,
    Ray=function() return {origin=Vector3f.new(),direction=Vector3f.new()} end,
    Plane=function() return {point=Vector3f.new(),normal=Vector3f.new()} end
}) do
    local storage
    local function pool()
        if not storage then storage=ObjectPool.new(create,'WorldMapRenderer.'..kind) end
        return storage
    end
    renderer['alloc'..kind]=function() return pool():alloc() end
    renderer['release'..kind]=function(value) pool():release(value) end
end
function renderer:calcMatrices(cx,cy,zoom,projection,view)
    identity(projection)
    projection.m00,projection.m11,projection.m22=f(2/self.width),f(-2/self.height),f(-1/2000)
    rotation(view,target(self.isometric:getValue()))
end
local function combine(self,a,b)
    if a and b then return product({},a,b) end
    if a then return a end
    local p,v=renderer.allocMatrix4f(),renderer.allocMatrix4f()
    self:calcMatrices(self.centerWorldX,self.centerWorldY,self.zoomF,p,v)
    local m=product({},p,v)
    renderer.releaseMatrix4f(p)
    renderer.releaseMatrix4f(v)
    return m
end
function renderer:getCameraRay(x,y,a,b,out)
    local m
    if not b then out,m=a,self.modelViewProjection
    elseif not out then out,m=b,a
    else m=combine(self,a,b) end
    local u,v=x*2/self.width-1,y*2/self.height-1
    local origin=unproject(m,u,v,-1,out.origin)
    local d=unproject(m,u,v,1,out.direction)
    d:set(d.x-origin.x,d.y-origin.y,d.z-origin.z)
    local length=d:length()
    if length>0 then d:mul(1/length) end
    return out
end
function renderer:intersect_ray_plane(plane,ray,out)
    local n,p,o,v=plane.normal,plane.point,ray.origin,ray.direction
    local dx,dy,dz=f(v.x*10000),f(v.y*10000),f(v.z*10000)
    local dot=f(n.x*dx+n.y*dy+n.z*dz)
    local offset=f(n.x*(p.x-o.x)+n.y*(p.y-o.y)+n.z*(p.z-o.z))
    if abs(dot)<1e-8 then return offset==0 and 2 or 0 end
    local t=f(offset/dot)
    if t<0 or t>1 then return 0 end
    out:set(o.x+f(dx*t),o.y+f(dy*t),o.z+f(dz*t))
    return 1
end
function renderer:uiToScene(x,y,a,b,out)
    if not out then out,b=b,nil end
    local plane=renderer.allocPlane()
    plane.point:set(0)
    plane.normal:set(0,0,1)
    local ray=self:getCameraRay(x,self.height-y,combine(self,a,b),renderer.allocRay())
    if self:intersect_ray_plane(plane,ray,out)~=1 then out:set(0) end
    renderer.releasePlane(plane)
    renderer.releaseRay(ray)
    return out
end
function renderer:sceneToUI(x,y,z,a,b,out)
    if not out then out,b=b,nil end
    local m=combine(self,a,b)
    local u=x*m.m00+y*m.m10+z*m.m20+m.m30
    local v=x*m.m01+y*m.m11+z*m.m21+m.m31
    local w=x*m.m02+y*m.m12+z*m.m22+m.m32
    return out:set((u+1)*self.width/2,(v+1)*self.height/2,(w+1)/2)
end
for _,axis in ipairs({'X','Y'}) do
    renderer['uiToWorld'..axis]=function(self,x,y,zoom,cx,cy,a,b)
        local v=self:uiToScene(x,y,combine(self,a,b),renderer.allocVector3f())
        v:mul(f(1/self:getWorldScale(zoom)))
        local out=axis=='X' and f(cx+v.x) or f(cy+v.y)
        renderer.releaseVector3f(v)
        return out
    end
    renderer['worldToUI'..axis]=function(self,x,y,zoom,cx,cy,a,b)
        local scale=self:getWorldScale(zoom)
        local v=self:sceneToUI(f(f(x-cx)*scale),f(f(y-cy)*scale),0,combine(self,a,b),renderer.allocVector3f())
        local out=axis=='X' and v.x or f(self.height-v.y)
        renderer.releaseVector3f(v)
        return out
    end
end
function renderer:worldOriginUIX(z,cx) return self:worldToUIX(0,0,z,cx,self.centerWorldY,self.modelViewProjection) end
function renderer:worldOriginUIY(z,cy) return self:worldToUIY(0,0,z,self.centerWorldX,cy,self.modelViewProjection) end
for _,kind in ipairs({'Boolean','Double'}) do
    local key='WorldMap'..kind..'Option'
    renderer[key]={new=function(self,name,...)
        local config=kind=='Boolean' and BooleanConfigOption or DoubleConfigOption
        local option=config.new(name,...)
        self.options:add(option)
        self.optionByName[option:getName()]=option
        return option
    end}
    renderer['get'..kind]=function(self,name,default)
        local option=self:getOptionByName(name)
        if option and option:getType()==kind:lower() then return option:getValue() end
        if kind=='Boolean' then return false end
        return default
    end
    renderer['set'..kind]=function(self,name,value)
        local option=self:getOptionByName(name)
        if option and option:getType()==kind:lower() then option:setValue(value) end
    end
end
function renderer.new()
    local r=record(renderer,{x=0,y=0,width=0,height=0,centerWorldX=0,centerWorldY=0,zoom=0,zoomF=0,
        displayZoomF=0,maxZoom=18,dropShadowWidth=12,zoomUiX=0,zoomUiY=0,zoomWorldX=0,zoomWorldY=0,
        projection=identity({}),modelView=identity({}),modelViewProjection=identity({}),orientation=quaternion(),
        options=ArrayList.new(),optionByName={}})
    r.allPrintMedia=renderer.WorldMapBooleanOption.new(r,'AllPrintMedia',false)
    r.allStashMaps=renderer.WorldMapBooleanOption.new(r,'AllStashMaps',false)
    r.animals=renderer.WorldMapBooleanOption.new(r,'Animals',false)
    r.animalTracks=renderer.WorldMapBooleanOption.new(r,'AnimalTracks',false)
    r.basements=renderer.WorldMapBooleanOption.new(r,'Basements',false)
    r.blurUnvisited=renderer.WorldMapBooleanOption.new(r,'BlurUnvisited',true)
    r.buildingsWithoutFeatures=renderer.WorldMapBooleanOption.new(r,'BuildingsWithoutFeatures',false)
    r.cellGrid=renderer.WorldMapBooleanOption.new(r,'CellGrid',false)
    r.cellGrid300=renderer.WorldMapBooleanOption.new(r,'CellGrid300',false)
    r.clampBaseZoomToPoint5=renderer.WorldMapBooleanOption.new(r,'ClampBaseZoomToPoint5',true)
    r.colorblindPatterns=renderer.WorldMapBooleanOption.new(r,'ColorblindPatterns',false)
    r.debugInfo=renderer.WorldMapBooleanOption.new(r,'DebugInfo',false)
    r.placeNames=renderer.WorldMapBooleanOption.new(r,'PlaceNames',true)
    r.tileGrid=renderer.WorldMapBooleanOption.new(r,'TileGrid',false)
    r.unvisitedGrid=renderer.WorldMapBooleanOption.new(r,'UnvisitedGrid',true)
    r.features=renderer.WorldMapBooleanOption.new(r,'Features',true)
    r.otherZones=renderer.WorldMapBooleanOption.new(r,'OtherZones',false)
    r.forestZones=renderer.WorldMapBooleanOption.new(r,'ForagingZones',false)
    r.zombieIntensity=renderer.WorldMapBooleanOption.new(r,'ZombieIntensity',false)
    r.zombieVoronoi=renderer.WorldMapBooleanOption.new(r,'ZombieVoronoi',false)
    r.zombieCutoff=renderer.WorldMapBooleanOption.new(r,'ZombieCutoff',false)
    r.biomeOverlay=renderer.WorldMapBooleanOption.new(r,'BiomeOverlay',false)
    r.hideUnvisited=renderer.WorldMapBooleanOption.new(r,'HideUnvisited',false)
    r.hitTest=renderer.WorldMapBooleanOption.new(r,'HitTest',false)
    r.highlightStreet=renderer.WorldMapBooleanOption.new(r,'HighlightStreet',true)
    r.largeStreetLabel=renderer.WorldMapBooleanOption.new(r,'LargeStreetLabel',true)
    r.outlineStreet=renderer.WorldMapBooleanOption.new(r,'OutlineStreets',false)
    r.showStreetNames=renderer.WorldMapBooleanOption.new(r,'ShowStreetNames',true)
    r.imagePyramid=renderer.WorldMapBooleanOption.new(r,'ImagePyramid',true)
    r.terrainImage=renderer.WorldMapBooleanOption.new(r,'TerrainImage',false)
    r.isometric=renderer.WorldMapBooleanOption.new(r,'Isometric',true)
    r.lineString=renderer.WorldMapBooleanOption.new(r,'LineString',true)
    r.players=renderer.WorldMapBooleanOption.new(r,'Players',false)
    r.playerModel=renderer.WorldMapBooleanOption.new(r,'PlayerModel',false)
    r.remotePlayers=renderer.WorldMapBooleanOption.new(r,'RemotePlayers',false)
    r.playerNames=renderer.WorldMapBooleanOption.new(r,'PlayerNames',false)
    r.symbols=renderer.WorldMapBooleanOption.new(r,'Symbols',true)
    r.remoteSymbols=renderer.WorldMapBooleanOption.new(r,'RemoteSymbols',true)
    r.wireframe=renderer.WorldMapBooleanOption.new(r,'Wireframe',false)
    r.worldBounds=renderer.WorldMapBooleanOption.new(r,'WorldBounds',true)
    r.miniMapSymbols=renderer.WorldMapBooleanOption.new(r,'MiniMapSymbols',false)
    r.visibleCells=renderer.WorldMapBooleanOption.new(r,'VisibleCells',false)
    r.visibleTiles=renderer.WorldMapBooleanOption.new(r,'VisibleTiles',false)
    r.dimUnsharedSymbols=renderer.WorldMapBooleanOption.new(r,'DimUnsharedSymbols',false)
    r.storyZones=renderer.WorldMapBooleanOption.new(r,'StoryZones',false)
    r.wgRoads=renderer.WorldMapBooleanOption.new(r,'WGRoads',false)
    r.infiniteZoom=renderer.WorldMapBooleanOption.new(r,'InfiniteZoom',false)
    r.virtualVehicles=renderer.WorldMapBooleanOption.new(r,'VirtualVehicles',false)
    r.waterFlow=renderer.WorldMapBooleanOption.new(r,'WaterFlow',false)
    return r
end
function renderer:getOptionByName(name) return self.optionByName[name] end
function renderer:getOptionCount() return self.options:size() end
function renderer:getOptionByIndex(i) return self.options:get(i) end
function renderer:isDimUnsharedSymbols() return self.dimUnsharedSymbols:getValue() end
for name,key in pairs({AbsoluteX='x',AbsoluteY='y',Width='width',Height='height',Zoom='zoom',ZoomF='zoomF',
    DisplayZoomF='displayZoomF',CenterWorldX='centerWorldX',CenterWorldY='centerWorldY',WorldMap='worldMap',
    Visited='visited',ProjectionMatrix='projection',ModelViewMatrix='modelView',ModelViewProjectionMatrix='modelViewProjection'}) do
    renderer['get'..name]=function(self) return self[key] end
end
function renderer:setVisited(visited) self.visited=visited end
function renderer:setDropShadowWidth(width) self.dropShadowWidth=width end
function renderer:setMap(map,x,y,w,h)
    self.worldMap,self.x,self.y,self.width,self.height=map,x,y,w,h
end
function renderer:zoomMult(zoom) return f(2^(zoom or self.zoomF)) end
function renderer:log2(x) return math.log(x)/math.log(2) end
function renderer:getWorldScale(zoom) return f(1/MapProjection.metersPerPixelAtZoom(zoom,self.height)) end
function renderer:getBaseZoom()
    local map=self.worldMap
    if not map or self.width<=0 or self.height<=0 then return 12 end
    local zoom=MapProjection.zoomAtMetersPerPixel(map:getHeightInSquares()/self.height,self.height)
    if map:getWidthInSquares()*self:getWorldScale(f(zoom))>self.width then
        zoom=MapProjection.zoomAtMetersPerPixel(map:getWidthInSquares()/self.width,self.height)
    end
    if self.clampBaseZoomToPoint5:getValue() then zoom=int(zoom*2)/2 end
    return self.infiniteZoom:getValue() and f(zoom) or max(12,f(zoom))
end
function renderer:setMaxZoom(zoom) self.maxZoom=f(min(24,max(0,zoom))) end
function renderer:getMaxZoom() return self.infiniteZoom:getValue() and 24 or self.maxZoom end
local function limit(self,z) return f(min(self:getMaxZoom(),max(self:getBaseZoom(),z))) end
function renderer:setZoom(z)
    self.zoomF=limit(self,z)
    self.zoom,self.displayZoomF=int(self.zoomF),self.zoomF
end
local function centerAnchor(self)
    self.zoomWorldX,self.zoomWorldY=self.centerWorldX,self.centerWorldY
    self.zoomUiX,self.zoomUiY=self.width/2,self.height/2
end
function renderer:resetView()
    self.zoomF=self.width*self.height<1 and 12 or self:getBaseZoom()
    self.zoom=int(self.zoomF)
    self.centerWorldX=f(self.worldMap:getMinXInSquares()+self.worldMap:getWidthInSquares()/2)
    self.centerWorldY=f(self.worldMap:getMinYInSquares()+self.worldMap:getHeightInSquares()/2)
    centerAnchor(self)
end
function renderer:centerOn(x,y)
    self.centerWorldX,self.centerWorldY=f(x),f(y)
    if self.displayZoomF~=self.zoomF then centerAnchor(self) end
end
function renderer:moveView(dx,dy) self:centerOn(self.centerWorldX+dx,self.centerWorldY+dy) end
function renderer:zoomAt(x,y,delta)
    self.zoomWorldX=self:uiToWorldX(x,y,self.displayZoomF,self.centerWorldX,self.centerWorldY)
    self.zoomWorldY=self:uiToWorldY(x,y,self.displayZoomF,self.centerWorldX,self.centerWorldY)
    self.zoomUiX,self.zoomUiY=x,y
    self.zoomF=limit(self,self.zoomF+delta/2)
    self.zoom=int(self.zoomF)
end
function renderer:transitionTo(x,y,zoom)
    self.transition={start=getTimestampMs(),x=self.centerWorldX,y=self.centerWorldY,z=self.displayZoomF,
        toX=f(x),toY=f(y),toZ=limit(self,zoom)}
end
function renderer:updateView()
    local map=self.worldMap
    if not map or map:getWidthInSquares()<=1 or map:getHeightInSquares()<=1 or self.width<1 or self.height<1 then return end
    local now=getTimestampMs()
    local elapsed=max(0,now-(self.lastUpdate or now))
    self.lastUpdate=now
    if self.displayZoomF==0 then self.displayZoomF=self.zoomF end
    if self.displayZoomF~=self.zoomF then
        local delta=self.zoomF-self.displayZoomF
        local step=f(f(elapsed/750)*max(1,abs(delta)*4))
        self.displayZoomF=f(self.displayZoomF+max(-step,min(step,delta)))
        self.centerWorldX=f(self.zoomWorldX-self:uiToWorldX(self.zoomUiX,self.zoomUiY,self.displayZoomF,0,0))
        self.centerWorldY=f(self.zoomWorldY-self:uiToWorldY(self.zoomUiX,self.zoomUiY,self.displayZoomF,0,0))
    end
    local iso=self.isometric:getValue()
    if self.wasIsometric~=nil and iso~=self.wasIsometric then
        if not self.change or self.change.start+175<now then self.change={from=self.orientation} end
        self.change.start=now
    end
    self.wasIsometric=iso
    local t=self.transition
    if t then
        local alpha=f(min(1,max(0,now-t.start)/600))
        if alpha==1 then
            self.transition=nil
            self.centerWorldX,self.centerWorldY,self.zoomF=t.toX,t.toY,t.toZ
        else
            alpha=f(alpha<0.5 and 2*alpha^2 or 1-2*(1-alpha)^2)
            self.centerWorldX,self.centerWorldY,self.zoomF=mix(t.x,t.toX,alpha),mix(t.y,t.toY,alpha),mix(t.z,t.toZ,alpha)
        end
        self.zoom,self.displayZoomF=floor(self.zoomF),self.zoomF
    end
    self:calcMatrices(self.centerWorldX,self.centerWorldY,self.displayZoomF,self.projection,self.modelView)
    self.orientation=target(iso)
    if self.change and now<self.change.start+175 then
        local a,b=renderer.allocQuaternionf(),renderer.allocQuaternionf()
        for k,v in pairs(self.change.from) do a[k]=v end
        for k,v in pairs(self.orientation) do b[k]=v end
        self.orientation=slerp(a,b,max(0,now-self.change.start)/175)
        rotation(self.modelView,self.orientation)
        renderer.releaseQuaternionf(a)
        renderer.releaseQuaternionf(b)
    else self.change=nil end
    product(self.modelViewProjection,self.projection,self.modelView)
end
local marker,grid,markers={},{},{}
WorldMapMarker,WorldMapGridSquareMarker,WorldMapMarkers=marker,grid,markers
local markerPool
local function getPool()
    if not markerPool then markerPool=ObjectPool.new(grid.new,'WorldMapMarkers.s_gridSquareMarkerPool') end
    return markerPool
end
function marker.new() return record(marker,{}) end
function grid.new()
    local t=record(grid,{worldX=0,worldY=0,radius=10,minScreenRadius=64,blink=true,r=1,g=1,b=1,a=1})
    t.texture1=Texture.getSharedTexture('media/textures/worldMap/circle_center.png')
    t.texture2=Texture.getSharedTexture('media/textures/worldMap/circle_only_highlight.png')
    return t
end
function grid:init(x,y,radius,r,g,b,a)
    self.worldX,self.worldY,self.radius=x,y,radius
    self.r,self.g,self.b,self.a=f(r),f(g),f(b),f(a)
    return self
end
function grid:setBlink(on) self.blink=on end
function grid:setMinScreenRadius(pixels) self.minScreenRadius=pixels end
function markers.new() return record(markers,{markers=ArrayList.new()}) end
function markers:addGridSquareMarker(...)
    local row=getPool():alloc():init(...)
    self.markers:add(row)
    return row
end
function markers:removeMarker(row)
    if self.markers:contains(row) then self.markers:remove(row) getPool():release(row) end
end
function markers:clear()
    for i=0,self.markers:size()-1 do getPool():release(self.markers:get(i)) end
    self.markers:clear()
end
local markerAPI,gridAPI,viewMarkers={},{},{}
WorldMapMarkersV1=viewMarkers
viewMarkers.WorldMapMarkerV1,viewMarkers.WorldMapGridSquareMarkerV1=markerAPI,gridAPI
function markerAPI.new(row) return record(markerAPI,{marker=row}) end
function gridAPI.new(row) return record(gridAPI,{marker=row,gridSquareMarker=row}) end
function gridAPI:setBlink(on) self.gridSquareMarker:setBlink(on) end
function gridAPI:setMinScreenRadius(pixels) self.gridSquareMarker:setMinScreenRadius(pixels) end
function viewMarkers.new(ui) return record(viewMarkers,{ui=assert(ui),markers=ArrayList.new()}) end
function viewMarkers:addGridSquareMarker(...)
    local v=gridAPI.new(self.ui:getAPIv1():getMarkers():addGridSquareMarker(...))
    self.markers:add(v)
    return v
end
function viewMarkers:removeMarker(v)
    if self.markers:remove(v) then self.ui:getAPIv1():getMarkers():removeMarker(v.marker) end
end
function viewMarkers:clear()
    self.ui:getAPIv1():getMarkers():clear()
    self.markers:clear()
end
function viewMarkers.setExposed(exposer)
    exposer:setExposed(viewMarkers)
    exposer:setExposed(markerAPI)
    exposer:setExposed(gridAPI)
end
function EditStreetsV1.setExposed(exposer)
    exposer:setExposed(EditStreetsV1)
    exposer:setExposed(EditStreetV1)
end
function WorldMapStreetsV1.setExposed(exposer)
    exposer:setExposed(WorldMapStreetsV1)
    exposer:setExposed(WorldMapStreetV1)
    EditStreetsV1.setExposed(exposer)
end

local ui,v1={},{}
local v2=record(v1,{})
local v3=record(v2,{})
UIWorldMap,UIWorldMapV1,UIWorldMapV2,UIWorldMapV3=ui,v1,v2,v3
for _,version in ipairs({v1,v2,v3}) do
    function version.new(owner)
        return record(version,{ui=owner,worldMap=owner.worldMap,style=owner.style,renderer=owner.renderer,markers=owner.markers})
    end
end
function ui.new(data)
    local t=record(ui,{table=data,worldMap=WorldMap.new(),style=WorldMapStyle.new(),renderer=renderer.new(),
        markers=markers.new(),doStencil=true,mapEditor=false,x=0,y=0,width=0,height=0,
        color=WorldMapStyleLayer.RGBAf.new():init(0.85882354,0.84313726,0.7529412,1)})
    t.symbolsLayoutData=SymbolsLayoutData.new(t)
    t.apiV1,t.apiV2,t.apiV3=v1.new(t),v2.new(t),v3.new(t)
    t.renderer.style=t.style
    return t
end
function ui:getAPI() return self.apiV3 end
function ui:getAPIv1() return self.apiV1 end
function ui:getAPIv2() return self.apiV2 end
function ui:getAPIv3() return self.apiV3 end
function ui:getTable() return self.table end
function ui:getSymbolsDirect() return self.symbols end
function ui:checkSymbolsLayout() self.renderer:updateView() self.symbolsLayoutData:checkLayout() end
function ui:getSymbolsLayoutData() return self.symbolsLayoutData end
function ui:getWorldMap() return self.worldMap end
function ui:setMapItem(item)
    local paper=item:getSymbols()
    if self.symbols~=paper then
        self.symbols=paper
        self.symbolsLayoutData.modificationCount=-1
        for _,view in ipairs({self.apiV1,self.apiV2,self.apiV3}) do view.symbolsV1,view.symbolsV2=nil,nil end
    end
end
function ui:isMapEditor() return self.mapEditor end
function ui:setMapEditor(value) self.mapEditor=value end
function ui:setDoStencil(value) self.doStencil=value end
function ui:getAbsoluteX() return self.x+(self.parent and self.parent:getAbsoluteX() or 0) end
function ui:getAbsoluteY() return self.y+(self.parent and self.parent:getAbsoluteY() or 0) end
function ui:getAbsolutePosition(...) return WorldMapBaseSymbol.getAbsolutePosition(...) end
function ui:worldToUI(point) WorldMapBaseSymbol.worldToUI(self,self,point) end
local function position(self)
    self.renderer:setMap(self.worldMap,int(self:getAbsoluteX()),int(self:getAbsoluteY()),int(self.width),int(self.height))
end
for name,key in pairs({X='x',Y='y',Width='width',Height='height'}) do
    ui['get'..name]=function(self) return self[key] end
    ui['set'..name]=function(self,value)
        self[key]=value
        if self.renderer:getWorldMap() then position(self) end
    end
end
function ui:scaleWidthToHeight()
    local zoom=MapProjection.zoomAtMetersPerPixel(self.worldMap:getHeightInSquares()/self.height,self.height)
    self:setWidth(f(self.worldMap:getWidthInSquares()*self.renderer:getWorldScale(f(zoom))))
    if self.table then rawset(self.table,'width',self.width) end
    position(self)
    self.renderer:resetView()
    self.renderer:updateView()
end
function v1:setMapItem(item) self.ui:setMapItem(item) end
function v1:getRenderer() return self.renderer end
function v1:getMarkers() return self.markers end
function v1:getStyle() return self.style end
function v1:getMarkersAPI()
    if not self.markersV1 then self.markersV1=viewMarkers.new(self.ui) end
    return self.markersV1
end
function v1:getStyleAPI()
    if not self.styleV1 then self.styleV1=WorldMapStyleV1.new(self.ui) end
    return self.styleV1
end
function v1:getSymbolsAPI()
    if not self.symbolsV1 then self.symbolsV1=WorldMapSymbolsV1.new(self.ui,self.ui.symbols) end
    return self.symbolsV1
end
function v2:getSymbolsAPIv2()
    if not self.symbolsV2 then self.symbolsV2=WorldMapSymbolsV2.new(self.ui,self.ui.symbols) end
    return self.symbolsV2
end
v2.getSymbolsAPI=v2.getSymbolsAPIv2
function v2:isDimUnsharedSymbols() return self.renderer:isDimUnsharedSymbols() end
function v3:getStreetsAPI()
    if not self.streetsV1 then self.streetsV1=WorldMapStreetsV1.new(self.ui) end
    return self.streetsV1
end
function v3:getStyleAPI()
    if not self.styleV2 then self.styleV2=WorldMapStyleV2.new(self.ui) end
    return self.styleV2
end
local function forward(class,source,names)
    for name in names:gmatch('%S+') do
        class[name]=function(self,...) return self[source][name](self[source],...) end
    end
end
forward(v1,'worldMap','getDataCount clearData endDirectoryData getImagesCount setBoundsFromWorld setBoundsFromData')
for _,axis in ipairs({'MinX','MinY','MaxX','MaxY','Width','Height'}) do
    forward(v1,'worldMap','get'..axis..'InCells get'..axis..'InSquares')
end
forward(v1,'renderer','worldOriginUIX worldOriginUIY zoomMult getBaseZoom getCenterWorldX getCenterWorldY setZoom setDropShadowWidth')
forward(v1,'renderer','getOptionCount getOptionByIndex setBoolean getBoolean setDouble getDouble')
forward(v3,'worldMap','isDataLoaded getDataWidthInCells getDataHeightInCells clearImages')
forward(v3,'renderer','setMaxZoom getMaxZoom')
function v1:getDataFileByIndex(i) return self.worldMap:getDataByIndex(i).relativeFileName end
local function live(self)
    return self.worldMap:hasData() or self.worldMap:hasImages()
end
local function ready(self)
    local map=self.worldMap
    return (map:hasData() and map:isDataLoaded() or map:hasImages()) and self.renderer:getWorldMap()~=nil
end
function v1:resetView()
    if ready(self) then
        self.renderer:resetView()
        self.renderer:updateView()
    end
end
for method,predicate in pairs({addData='hasData',addImages='hasImages'}) do
    v1[method]=function(self,path)
        local map=self.worldMap
        local had=map[predicate](map)
        map[method](map,path)
        if not had and self.ui.width>0 and self.ui.height>0 then position(self.ui) self:resetView() end
    end
end
function v1:setBoundsInCells(x,y,r,b)
    local map=self.worldMap
    local changed=x*256~=map.minX or y*256~=map.minY or r*256+255~=map.maxX or b+511~=map.maxY
    map:setBoundsInCells(x,y,r,b)
    if changed and map:hasData() then self:resetView() end
end
function v1:setBoundsInSquares(x,y,r,b)
    local map=self.worldMap
    local changed=x~=map.minX or y~=map.minY or r~=map.maxX or b~=map.maxY
    map:setBoundsInSquares(x,y,r,b)
    if not self.renderer:getWorldMap() and self.ui.width>0 then position(self.ui) end
    if changed and live(self) then self:resetView() end
end
function v1:getZoomF() return self.renderer:getDisplayZoomF() end
function v1:getWorldScale(z) return self.renderer:getWorldScale(z or self:getZoomF()) end
function v1:worldOriginX() return self.renderer:worldOriginUIX(self:getZoomF(),self:getCenterWorldX()) end
function v1:worldOriginY() return self.renderer:worldOriginUIY(self:getZoomF(),self:getCenterWorldY()) end
for _,axis in ipairs({'X','Y'}) do
    for _,prefix in ipairs({'worldToUI','uiToWorld'}) do
        local key=prefix..axis
        v1[key]=function(self,x,y,z,cx,cy,a,b)
            if not z then
                if not live(self) then return 0 end
                z,cx,cy=self:getZoomF(),self:getCenterWorldX(),self:getCenterWorldY()
                if key=='uiToWorldY' then cx=cy end
            end
            local r=self.renderer
            return r[key](r,x,y,z,cx,cy,a or r:getModelViewProjectionMatrix(),b)
        end
    end
    v1['mouseToWorld'..axis]=function(self)
        local t=self.ui:getTable()
        local x=Mouse and Mouse.getXA and Mouse.getXA() or t and t.mouseX or 0
        local y=Mouse and Mouse.getYA and Mouse.getYA() or t and t.mouseY or 0
        return self['uiToWorld'..axis](self,x-int(self.ui:getAbsoluteX()),y-int(self.ui:getAbsoluteY()))
    end
end
function v1:centerOn(x,y) if live(self) then self.renderer:centerOn(x,y) end end
function v1:moveView(dx,dy) if live(self) then self.renderer:moveView(int(dx),int(dy)) end end
function v1:zoomAt(x,y,n) if live(self) then self.renderer:zoomAt(int(x),int(y),-int(n)) end end
function v1:setBackgroundRGBA(...) self.ui.color:init(...) end
function v1:setUnvisitedRGBA(...) WorldMapVisited.getInstance():setUnvisitedRGBA(...) end
function v1:setUnvisitedGridRGBA(...) WorldMapVisited.getInstance():setUnvisitedGridRGBA(...) end
function v3:addImagePyramid(path)
    if path:sub(1,6)=='media/' then path=ZomboidFileSystem.instance:getString(path) end
    local had=self.worldMap:hasImages()
    self.worldMap:addImagePyramid(path)
    if not had and self:getWidthInSquares()>1 and self.ui:getWidth()>0 then position(self.ui) self:resetView() end
end
for _,name in ipairs({'MinX','MinY','MaxX','MaxY','WidthInSquares','HeightInSquares'}) do
    v3['getImagePyramid'..name]=function(self,path)
        local layer=self.worldMap:getWorldMapImagesByFileName(path)
        if not layer then return -1 end
        return layer['get'..name](layer)
    end
end
function v3:transitionTo(x,y,z)
    if ready(self) then self.renderer:transitionTo(x,y,z) end
end
function v3:setDisplayedArea(x,y,r,b)
    local renderer=self.renderer
    renderer:centerOn(x+(r-x)/2,y+(b-y)/2)
    local w,h=renderer:getWidth(),renderer:getHeight()
    local zoom
    if h<=w then zoom=MapProjection.zoomAtMetersPerPixel(f((b-y)/h),h)
    else zoom=MapProjection.zoomAtMetersPerPixel(f(w/(r-x)),w) end
    self:setZoom(f(zoom))
end
function ui.setExposed(exposer)
    for _,class in ipairs({MapItem,MapSymbolDefinitions,MapSymbolDefinitions.MapSymbolDefinition,ui,v1,v2,v3,
        grid,markers,renderer.WorldMapBooleanOption,renderer.WorldMapDoubleOption,WorldMapVisited}) do
        exposer:setExposed(class)
    end
    for _,class in ipairs({viewMarkers,WorldMapStreetsV1,WorldMapStyleV1,WorldMapStyleV2,WorldMapSymbolsV1,WorldMapSymbolsV2}) do
        class.setExposed(exposer)
    end
    if WorldMapEditorState then exposer:setExposed(WorldMapEditorState) end
    exposer:setExposed(WorldMapSettings)
    exposer:setExposed(WorldMapClient)
end
local edge,raster={},{}
Rasterize=raster
raster.Edge=edge
function edge.new() return record(edge,{x0=0,y0=0,x1=0,y1=0,dx=0,dy=0}) end
function edge:init(x,y,u,v)
    if y>v then x,y,u,v=u,v,x,y end
    self.x0,self.y0,self.x1,self.y1=x,y,u,v
    self.dx,self.dy=f(u-x),f(v-y)
    return self
end
raster.ICallback={accept=function(cb,x,y)
    if type(cb)=='function' then cb(x,y) else cb:accept(x,y) end
end}
function raster.new() return record(raster,{edge1=edge.new(),edge2=edge.new(),edge3=edge.new()}) end
function raster:scanLine(x0,x1,y,cb)
    assert(x1-x0<=1048576,'map scanline too long')
    for x=x0,x1-1 do raster.ICallback.accept(cb,x,y) end
end
function raster:scanSpan(a,b,lo,hi,cb)
    local first,last=max(lo,floor(b.y0)),min(hi,math.ceil(b.y1))
    local d=f(f(b.dy/a.dy)*a.dx)
    if a.x0==b.x0 and a.y0==b.y0 then
        if f(a.x0+d)<b.x1 then a,b=b,a end
    elseif f(a.x1-d)<b.x0 then a,b=b,a end
    local ma,mb=f(a.dx/a.dy),f(b.dx/b.dy)
    local da,db=a.dx>0 and 1 or 0,b.dx<0 and 1 or 0
    assert(last-first<=1048576,'map span too long')
    for y=first,last-1 do
        local right=ma*max(0,min(a.dy,y+da-a.y0))+a.x0
        local left=mb*max(0,min(b.dy,y+db-b.y0))+b.x0
        self:scanLine(floor(left),math.ceil(right),y,cb)
    end
end
function raster:scanTriangle(x0,y0,x1,y1,x2,y2,lo,hi,cb)
    local a,b,c=self.edge1:init(x0,y0,x1,y1),self.edge2:init(x1,y1,x2,y2),self.edge3:init(x2,y2,x0,y0)
    if a.dy>c.dy then a,c=c,a end
    if b.dy>c.dy then b,c=c,b end
    if a.dy>0 then self:scanSpan(c,a,lo,hi,cb) end
    if b.dy>0 then self:scanSpan(c,b,lo,hi,cb) end
end

-- Detached snapshots keep the feature selection and tile queries available
-- without constructing a client window or submitting draw commands.
local renderCell,renderLayer,drawer={},{},{}
WorldMapRenderCell,WorldMapRenderLayer=renderCell,renderLayer
renderer.Drawer=drawer
renderer.ListOfRenderLayers={new=function() return ArrayList.new() end}
function renderCell.new() return record(renderCell,{cellX=0,cellY=0,renderLayers=ArrayList.new()}) end
function renderLayer.new() return record(renderLayer,{features=ArrayList.new()}) end
local function setupPools()
    if not renderCell.pool then
        renderCell.pool=ObjectPool.new(renderCell.new,'WorldMapRenderCell.pool',4096)
        renderLayer.pool=ObjectPool.new(renderLayer.new,'WorldMapRenderLayer.pool',4096)
    end
end
function renderCell.alloc() setupPools() return renderCell.pool:alloc() end
function drawer.new()
    setupPools()
    return record(drawer,{style=WorldMapStyle.new(),rasterize=raster.new(),rasterizeSet={},rasterizeXy=ArrayList.new(),
        rasterizePyramidXy=ArrayList.new(),renderCells=ArrayList.new(),renderLayersForStyleLayer={},renderCellLookup={},
        filterArgs=WorldMapStyleLayer.FilterArgs.new(),renderArgs=WorldMapStyleLayer.RenderArgs.new(),
        symbolsRenderData=SymbolsRenderData.new(),symbolsLayoutData=SymbolsLayoutData.new()})
end
function drawer:init(view,owner)
    self.renderer,self.worldMap,self.fill=view,view.worldMap,owner.color
    self.style:copyFrom(view.style)
    for _,k in ipairs({'x','y','width','height','centerWorldX','centerWorldY'}) do self[k]=view[k] end
    for _,k in ipairs({'modelView','projection','modelViewProjection'}) do
        local copy={}
        for field,v in pairs(view[k]) do copy[field]=v end
        self[k]=copy
    end
    self.zoomF,self.zoom=view.displayZoomF,int(view.displayZoomF)
    self.worldScale=self:getWorldScale()
    self.renderOriginX=f((self.worldMap:getMinXInSquares()-self.centerWorldX)*self.worldScale)
    self.renderOriginY=f((self.worldMap:getMinYInSquares()-self.centerWorldY)*self.worldScale)
    self.worldOriginUiX,self.worldOriginUiY=self:worldOriginUIX(self.centerWorldX),self:worldOriginUIY(self.centerWorldY)
    self.symbolsRenderData:renderMain(owner,owner.symbols,self.symbolsLayoutData,self.style)
end
function drawer:getAbsoluteX() return self.x end
function drawer:getAbsoluteY() return self.y end
function drawer:getWidth() return self.width end
function drawer:getHeight() return self.height end
function drawer:getWorldScale() return self.renderer:getWorldScale(self.zoomF) end
for _,axis in ipairs({'X','Y'}) do
    for _,prefix in ipairs({'worldToUI','uiToWorld'}) do
        local key=prefix..axis
        drawer[key]=function(self,x,y)
            return self.renderer[key](self.renderer,x,y,self.zoomF,self.centerWorldX,self.centerWorldY,self.modelViewProjection)
        end
    end
    local key='worldOriginUI'..axis
    drawer[key]=function(self,c) return self.renderer[key](self.renderer,self.zoomF,c) end
end
function drawer:triangleArea(x,y,u,v,a,b)
    local function length(dx,dy) return f(sqrt(dx*dx+dy*dy)) end
    local l,m,n=length(u-x,v-y),length(a-u,b-v),length(x-a,y-b)
    local s=f(f(l+m)+n)/2
    return f(sqrt(s*(s-l)*(s-m)*(s-n)))
end
local function append(coords,x,y)
    assert(coords:size()<2097152,'map cell limit')
    coords:add(x)
    coords:add(y)
end
function drawer:rasterizeCellsCallback(x,y)
    local map=self.worldMap
    local id=x+y*map:getWidthInCells()
    if self.rasterizeSet[id] then return end
    local m=self.rasterizeMult
    for j=max(y*m,map:getMinYInCells()),min(y*m+m-1,map:getMaxYInCells()) do
        for i=max(x*m,map:getMinXInCells()),min(x*m+m-1,map:getMaxXInCells()) do
            self.rasterizeSet[id]=true
            append(self.rasterizeXy,i,j)
        end
    end
end
function drawer:rasterizeTilesCallback(x,y)
    local id=x+y*1000
    if self.rasterizeSet[id] or x<self.rasterizeMinTileX or y<self.rasterizeMinTileY
        or x>self.rasterizeMaxTileX or y>self.rasterizeMaxTileY then return end
    self.rasterizeSet[id]=true
    append(self.rasterizePyramidXy,x,y)
end
local function scan(self,pad,left,top,unit,cells,cb)
    local function corner(x,y) return f((self:uiToWorldX(x,y)-left)/unit),f((self:uiToWorldY(x,y)-top)/unit) end
    local x0,y0=corner(pad,self.height-pad)
    local x1,y1=corner(self.width-pad,self.height-pad)
    local x2,y2=corner(self.width-pad,pad)
    local x3,y3=corner(pad,pad)
    local m=1
    if cells then
        while self:triangleArea(x0/m,y0/m,x1/m,y1/m,x2/m,y2/m)+self:triangleArea(x2/m,y2/m,x3/m,y3/m,x0/m,y0/m)>80 do
            m=m+1
            assert(m<=65536,'map span limit')
        end
    end
    self.rasterizeMult=m
    self.rasterizeSet={}
    self.rasterize:scanTriangle(x0/m,y0/m,x1/m,y1/m,x2/m,y2/m,-1000,1000,cb)
    self.rasterize:scanTriangle(x2/m,y2/m,x3/m,y3/m,x0/m,y0/m,-1000,1000,cb)
end
function drawer:calculateVisibleCells()
    local map,list=self.worldMap,self.rasterizeXy
    list:clear()
    if 1/self.worldScale>100 then
        for y=map:getMinYInCells(),map:getMaxYInCells() do
            for x=map:getMinXInCells(),map:getMaxXInCells() do append(list,x,y) end
        end
    else
        local pad=Core.debug and self.renderer.visibleCells:getValue() and 200 or 0
        scan(self,pad,0,0,256,true,function(x,y) self:rasterizeCellsCallback(x,y) end)
    end
    self.rasterizeXyInts={}
    for i=0,list:size()-1 do self.rasterizeXyInts[i+1]=list:get(i) end
end
function drawer:getZoomAdjustedForPyramidScale(zoom,images)
    local mpp=MapProjection.metersPerPixelAtZoom(zoom,f(self.height*images:getResolution()*2))
    return MapProjection.zoomAtMetersPerPixel(mpp,self.height)
end
function drawer:calcVisiblePyramidTiles(images,z)
    local left,top=images:getMinX(),images:getMinY()
    local map,list=self.worldMap,self.rasterizePyramidXy
    local unit=f(images:getPyramid():calculateMetersPerTile(z))
    local pad=Core.debug and self.renderer.visibleTiles:getValue() and min(int(self.width/20),200) or 0
    list:clear()
    self.rasterizeMinTileX=int(f((map:getMinXInSquares()-left)/unit))
    self.rasterizeMinTileY=int(f((map:getMinYInSquares()-top)/unit))
    self.rasterizeMaxTileX=f((map:getMaxXInSquares()-left)/unit)
    self.rasterizeMaxTileY=f((map:getMaxYInSquares()-top)/unit)
    scan(self,pad,left,top,unit,false,function(x,y) self:rasterizeTilesCallback(x,y) end)
    local b={2147483647,2147483647,-2147483648,-2147483648}
    for i=0,list:size()-2,2 do
        local x,y=list:get(i),list:get(i+1)
        b[1],b[2],b[3],b[4]=min(b[1],x),min(b[2],y),max(b[3],x),max(b[4],y)
    end
    self.rasterizeTileBounds=b
end
function drawer:hasAnyImagePyramidStyleLayers()
    for i=0,self.style:getLayerCount()-1 do
        if self.style:getLayerByIndex(i).typeName=='Pyramid' then return true end
    end
    return false
end
function drawer:findPyramidStyleLayer(images)
    local path=images:getAbsolutePath():gsub('\\','/')
    local args=self.renderArgs
    args.renderer,args.drawer,args.cellX,args.cellY=self.renderer,self,-2147483648,-2147483648
    local found
    for i=0,self.style:getLayerCount()-1 do
        local layer=self.style:getLayerByIndex(i)
        if layer.typeName=='Pyramid' and layer.fileName and path:sub(-#layer.fileName-1)=='/'..layer.fileName then
            found=layer
            if layer:isVisible(args) then return layer end
        end
    end
    return found
end
local function clearLayers(self)
    for i=0,self.renderCells:size()-1 do
        local cell=self.renderCells:get(i)
        for j=0,cell.renderLayers:size()-1 do
            local group=cell.renderLayers:get(j)
            group.features:clear()
            group.styleLayer,group.renderCell=nil,nil
            renderLayer.pool:release(group)
        end
        cell.renderLayers:clear()
        renderCell.pool:release(cell)
    end
    self.renderCells:clear()
    self.renderCellLookup={}
    for _,list in ipairs(self.renderLayersForStyleLayer) do list:clear() end
end
local function filterCell(self,features,args,cell)
    for i=0,self.style:getLayerCount()-1 do
        local style=self.style:getLayerByIndex(i)
        if not style:ignoreFeatures() and style.minZoom<=self.zoomF then
            local group
            for j=0,features:size()-1 do
                local feature=features:get(j)
                if style:filter(feature,args) then
                    if not group then
                        group=renderLayer.pool:alloc()
                        group.renderCell,group.styleLayer=cell,style
                        group.features:clear()
                        cell.renderLayers:add(group)
                    end
                    group.features:add(feature)
                end
            end
            if group then self.renderLayersForStyleLayer[i+1]:add(group) end
        end
    end
end
function drawer:filterFeatures(features,args,cell)
    if not features then clearLayers(self) end
    for i=#self.renderLayersForStyleLayer+1,self.style:getLayerCount() do
        self.renderLayersForStyleLayer[i]=renderer.ListOfRenderLayers.new()
    end
    if features then return filterCell(self,features,args,cell) end
    local visited,list=self.renderer.visited,self.rasterizeXyInts
    self.filterArgs.renderer=self.renderer
    local all=ArrayList.new()
    for i=1,#list-1,2 do
        local x,y=list[i],list[i+1]
        if not visited or visited:isCellVisible(x,y) then
            all:clear()
            for k=0,self.worldMap:getDataCount()-1 do
                local asset=self.worldMap:getDataByIndex(k)
                local source=asset:isReady() and asset:getCell(x,y)
                if source and not source.features:isEmpty() then
                    if source.priority==-1 and asset.relativeFileName then
                        local files=MapFiles.getCurrentMapFiles()
                        for j=0,files:size()-1 do
                            local prefix='media/maps/'..files:get(j).mapDirectoryName
                            if asset.relativeFileName:sub(1,#prefix)==prefix then source.priority=j break end
                        end
                    end
                    all:addAll(source.features)
                end
            end
            if not all:isEmpty() then
                local target=renderCell.alloc()
                target.cellX,target.cellY=x,y
                filterCell(self,all,self.filterArgs,target)
                if target.renderLayers:isEmpty() then renderCell.pool:release(target)
                else
                    self.renderCells:add(target)
                    self.renderCellLookup[cellKey(x,y)]=target
                end
            end
        end
    end
end
function drawer:postRender()
    self.symbolsRenderData:postRender()
    self.symbolsLayoutData:initMainThread()
    clearLayers(self)
end
function ui:prepareMapSnapshot()
    if self.width<=0 or self.height<=0 then return end
    position(self)
    local r=self.renderer
    r:updateView()
    local snapshot=self.snapshot or drawer.new()
    if self.snapshot then snapshot:postRender() end
    snapshot:init(r,self)
    snapshot:calculateVisibleCells()
    snapshot:filterFeatures()
    if snapshot:hasAnyImagePyramidStyleLayers() then
        for i=0,self.worldMap:getImagesCount()-1 do
            local images=self.worldMap:getImagesByIndex(i)
            if snapshot:findPyramidStyleLayer(images) then
                local z=images:getZoom(f(snapshot:getZoomAdjustedForPyramidScale(snapshot.zoomF,images)))
                snapshot:calcVisiblePyramidTiles(images,z)
                images:getPyramid():calculateRequiredTiles(snapshot.rasterizePyramidXy,z)
            end
        end
    end
    self.snapshot=snapshot
    return snapshot
end
"#;

const MAP_SYMBOL_LAYOUT: &str = r#"
local api,f=...
local function record(cls,t) return setmetatable(t,{__index=cls,__metatable=false}) end
do
    local users,hidden={},{}
    HiddenAuthors=hidden
    local localHidden={}
    function hidden.new() return record(hidden,{}) end
    hidden.UserData={new=function() return {hidden=HashSet.new()} end}
    function hidden.clearLocal() localHidden={} end
    function hidden.read()
        local staged={}
        local input=api.authorPreferences(false)
        if input then
            while input:ready() do
                local name=input:readLine()
                if not name or name=='' then break end
                local list=input:readLine()
                if not list then break end
                local row=hidden.UserData.new()
                row.userName=name
                for author in list:gmatch('[^,]+') do row.hidden:add((author:gsub('&comma;',','))) end
                staged[name]=row
            end
            input:close()
        end
        users=staged
    end
    function hidden.write()
        local saved={}
        for name,row in pairs(users) do
            local list={}
            local it=row.hidden:iterator()
            while it:hasNext() do
                local author=it:next()
                assert(not author:find('[\r\n%z]'),'invalid author')
                list[#list+1]=author:gsub(',','&comma;')
            end
            if #list>0 then saved[#saved+1]=name..'\r\n'..table.concat(list,',')..',\r\n' end
        end
        table.sort(saved)
        local output=api.authorPreferences(true)
        if output then output:write(table.concat(saved)) output:close() end
    end
    function hidden.serverSetAuthorHidden(name,author,value)
        assert(type(name)=='string' and name~='' and not name:find('[\r\n%z]'),'invalid user')
        assert(type(author)=='string' and not author:find('[\r\n%z]'),'invalid author')
        local row=users[name]
        if not row then row=hidden.UserData.new() row.userName=name users[name]=row end
        if value then row.hidden:add(author) else row.hidden:remove(author) end
    end
    function hidden.clientSetAuthorHidden(name,value) localHidden[name]=value and true or nil end
    function hidden.setAuthorHidden(name,value) hidden.clientSetAuthorHidden(name,value) end
    function hidden.isAuthorHidden(name) return localHidden[name]==true end
    function hidden.getSetForUser(name) if users[name] then return users[name].hidden end end
    local client={}
    WorldMapClient=client
    function client.new() return record(client,{symbolById={},receivedRequestData=false,mapLoaded=false}) end
    client.instance=client.new()
    function client.getInstance() return client.instance end
    function client:checkBuffer()
        if not self.byteBuffer then
            self.byteBuffer=ByteBuffer.allocate(1048576)
            self.byteBufferWriter=ByteBufferWriter.new(self.byteBuffer)
        end
    end
    function client:setAuthorHidden(name,value) hidden.setAuthorHidden(name,value) end
    function client:isAuthorHidden(name) return hidden.isAuthorHidden(name) end
    function client:Reset() self.receivedRequestData,self.mapLoaded,self.symbolById=false,false,{} end
end
local point,points={},{}
DoublePoint,DoublePointPool=point,points
function point.new(x,y) return record(point,{x=x or 0,y=y or 0}) end
function point:set(x,y) self.x,self.y=x,y return self end
function point:translate(dx,dy) return self:set(self.x+dx,self.y+dy) end
local reusable
local function pointCache()
    if not reusable then reusable=ObjectPool.new(point.new,'DoublePointPool.s_pool') end
    return reusable
end
function points.new() return record(points,{}) end
function points.alloc() return pointCache():alloc() end
function points.release(p) pointCache():release(p) end

local text,layout,layouts,render={},{},{},{}
TextLayout,SymbolLayout,SymbolsLayoutData,SymbolsRenderData=text,layout,layouts,render
local replacements=setmetatable({},{__mode='kv'})
local function format(src)
    local result=replacements[src]
    if not result then
        result=src:gsub('<br>','\n'):gsub('<BR>','\n')
        replacements[src]=result
    end
    return result
end
-- Java symbol ranges use inclusive UTF-16 indices. Retain byte slices
-- separately so a measurement never splits a multibyte code point.
local function units(s)
    local n=0
    for i=1,#s do
        local b=s:byte(i)
        if b<128 or b>=192 then n=n+(b>=240 and 2 or 1) end
    end
    return n
end
function text.new()
    return record(text,{numLines=0,maxLineLength=0,lineStartEnd={},lineLength={},lines={}})
end
function text:addLine(a,b)
    local i=self.numLines+1
    self.numLines=i
    self.lineStartEnd[i*2-1],self.lineStartEnd[i*2]=a,b
end
function text:splitLines(src)
    self.text,self.textWithoutFormatting=src,format(src)
    local s=self.textWithoutFormatting
    self.numLines,self.lineStartEnd,self.lines=0,{},{}
    local first,offset=1,0
    while first<=#s do
        local nl=s:find('\n',first,true) or #s+1
        local line=s:sub(first,nl-1)
        local length=units(line)
        self:addLine(offset,offset+length-1)
        self.lines[self.numLines]=line
        first,offset=nl+1,offset+length+1
    end
    return self
end
function text:calculateLineLengths(layer)
    self.textLayer,self.maxLineLength,self.lineLength=layer,0,{}
    local manager=TextManager and TextManager.instance
    for i=1,self.numLines do
        -- Dedicated MeasureStringX returns zero when there is no server GUI.
        local width=manager and manager:MeasureStringX(layer:getFont(),self.lines[i]) or 0
        width=(width+32768)%65536-32768
        self.lineLength[i]=width
        self.maxLineLength=math.max(self.maxLineLength,width)
    end
end
function text:set(src,layer)
    if type(src)=='table' then
        self.text,self.textWithoutFormatting,self.numLines=src.text,src.textWithoutFormatting,src.numLines
        self.textLayer,self.maxLineLength=src.textLayer,src.maxLineLength
        for _,key in ipairs({'lineStartEnd','lines','lineLength'}) do
            local values={}
            for i,v in ipairs(src[key]) do values[i]=v end
            self[key]=values
        end
    elseif self.text~=src or self.textLayer~=layer then
        self:splitLines(src)
        self:calculateLineLengths(layer)
    end
    return self
end
function text:getMaxLineLength() return self.maxLineLength end
function text:getLineLength(i) return self.lineLength[i+1] end
function text:getLineOffsetX(i) return (self.maxLineLength-self:getLineLength(i))/2 end
function text:getFirstChar(i) return self.lineStartEnd[i*2+1] end
function text:getLastChar(i) return self.lineStartEnd[i*2+2] end
function text.fontHeight(layer)
    local manager=TextManager and TextManager.instance
    if manager and manager.getFontHeight then return manager:getFontHeight(layer:getFont()) end
    return 40
end
function WorldMapTextStyleLayer:calculateScale(view) return f(self.lineHeight/text.fontHeight(self)) end
function layout.new()
    return record(layout,{x=0,y=0,collided=false,isAuthorHidden=false,textLayout=text.new()})
end
function layout:set(src)
    self.x,self.y,self.collided,self.isAuthorHidden=src.x,src.y,src.collided,src.isAuthorHidden
    self.textLayout:set(src.textLayout)
    return self
end
local pool
function layouts.new(ui)
    if not pool then pool=ObjectPool.new(layout.new,'SymbolsLayoutData.s_layoutPool') end
    return record(layouts,{ui=ui,modificationCount=-1,worldScale=0,isometric=true,miniMapSymbols=false,
        collision=WorldMapSymbolCollisions.new(),symbolToLayout={}})
end
function layouts:getMiniMapSymbols() return self.miniMapSymbols end
function layouts:getWorldScale() return self.worldScale end
function layouts:getLayout(row)
    local found=self.symbolToLayout[row]
    if not found then found=pool:alloc() self.symbolToLayout[row]=found end
    return found
end
function layouts:initMainThread(original,copy,source,style)
    if not original then
        for _,v in pairs(self.symbolToLayout) do pool:release(v) end
        self.symbolToLayout={}
        return
    end
    local found=self:getLayout(copy):set(source:getLayout(original))
    found.isAuthorHidden=original:isShared() and WorldMapClient and
        WorldMapClient.getInstance():isAuthorHidden(original:getNetworkInfo():getAuthor()) or false
    if copy[14] then found.textLayout.textLayer=style:getTextStyleLayerOrDefault(copy:getLayerID()) end
end
function layouts:checkLayout()
    local ui=self.ui
    local rows=ui:getSymbolsDirect()
    if not rows then return end
    local view=ui:getAPI()
    local rev,scale=rows:getModificationCount(),view:getWorldScale()
    local iso,mini=view:getBoolean('Isometric'),view:getBoolean('MiniMapSymbols')
    local matrix=view:getRenderer():getModelViewMatrix()
    local orientation=matrix and table.concat({matrix.m00,matrix.m01,matrix.m10,matrix.m11},'/')
    if rev==self.modificationCount and scale==self.worldScale and self.isometric==iso
        and self.miniMapSymbols==mini and self.layoutRotation==orientation then return end
    self.worldScale,self.isometric,self.miniMapSymbols,self.layoutRotation=scale,iso,mini,orientation
    self:initMainThread()
    for i=#self.collision,1,-1 do self.collision[i]=nil end
    local x,y=view:worldOriginX(),view:worldOriginY()
    local collided=false
    for _,row in ipairs(rows) do
        local data=self:getLayout(row)
        row:layout(ui,self.collision,x,y,data)
        collided=collided or data.collided
    end
    if collided then
        for i,row in ipairs(rows) do
            local data=self:getLayout(row)
            if not data.collided and self.collision:isCollision(i-1) then data.collided=true end
        end
    end
    self.modificationCount=rev
end
function render.new() return record(render,{symbols=ArrayList.new(),miniMapSymbols=false,mapEditor=false,userEditing=false}) end
function render:renderMain(ui,rows,target,style)
    self.symbols:clear()
    self.miniMapSymbols=ui:getSymbolsLayoutData():getMiniMapSymbols()
    self.mapEditor=ui:isMapEditor()
    self.userEditing=ui:getSymbolsDirect()~=nil and ui:getSymbolsDirect():isUserEditing()
    if not rows then return end
    ui:checkSymbolsLayout()
    target:initMainThread()
    for _,row in ipairs(rows) do
        if rows:isSymbolVisible(ui,row) and row:isOnScreen(ui) then
            local copy=row:createCopy()
            copy:setNetworkInfo(row:getNetworkInfo())
            self.symbols:add(copy)
            target:initMainThread(row,copy,ui:getSymbolsLayoutData(),style)
        end
    end
end
function render:postRender()
    for i=0,self.symbols:size()-1 do self.symbols:get(i):release() end
    self.symbols:clear()
end
"#;

const MAP_STYLE: &str = r#"
local api,f=...
local function record(mt,t) return setmetatable(t,{__index=mt,__metatable=false}) end
local min,max=math.min,math.max
do
    local class={VERSION=1,VERSION1=1}
    WorldMapSettings=class
    local current
    function class:newOption(name,a,b,value)
        local option
        if b==nil then option=BooleanConfigOption.new(name,a)
        else option=DoubleConfigOption.new(name,a,b,value) end
        self.options:add(option)
        return option
    end
    class.MiniMap={new=function(owner)
        local fields={}
        fields.zoom=owner:newOption('MiniMap.Zoom',0.0, 24.0, 19.0)
        fields.isometric=owner:newOption('MiniMap.Isometric',true)
        fields.showSymbols=owner:newOption('MiniMap.ShowSymbols',false)
        fields.startVisible=owner:newOption('MiniMap.StartVisible',true)
        fields.terrainImage=owner:newOption('MiniMap.TerrainImage',false)
        return fields
    end}
    class.WorldMap={new=function(owner)
        local fields={}
        fields.centerX=owner:newOption('WorldMap.CenterX',-1.7976931348623157e308, 1.7976931348623157e308, 0.0)
        fields.centerY=owner:newOption('WorldMap.CenterY',-1.7976931348623157e308, 1.7976931348623157e308, 0.0)
        fields.highlightStreet=owner:newOption('WorldMap.HighlightStreet',true)
        fields.isometric=owner:newOption('WorldMap.Isometric',true)
        fields.largeStreetLabel=owner:newOption('WorldMap.LargeStreetLabel',true)
        fields.placeNames=owner:newOption('WorldMap.PlaceNames',true)
        fields.players=owner:newOption('WorldMap.Players',true)
        fields.showPrintMedia=owner:newOption('WorldMap.ShowPrintMedia',false)
        fields.showStreetNames=owner:newOption('WorldMap.ShowStreetNames',true)
        fields.showSymbolsUi=owner:newOption('WorldMap.ShowSymbolsUI',true)
        fields.symbols=owner:newOption('WorldMap.Symbols',true)
        fields.terrainImage=owner:newOption('WorldMap.TerrainImage',false)
        fields.zoom=owner:newOption('WorldMap.Zoom',0.0, 24.0, 0.0)
        return fields
    end}
    function class.new()
        local t=record(class,{options=ArrayList.new(),readVersion=0})
        t.mWorldMap=class.WorldMap.new(t)
        t.mMiniMap=class.MiniMap.new(t)
        return t
    end
    function class.getInstance()
        if not current then current=class.new() current:load() end
        return current
    end
    function class:getOptionByName(name)
        for i=0,self.options:size()-1 do
            local o=self.options:get(i)
            if o:getName()==name then return o end
        end
    end
    function class:getOptionByIndex(i) return self.options:get(i) end
    function class:getOptionCount() return self.options:size() end
    function class:getFileVersion() return self.readVersion end
    for suffix,kind in pairs({Boolean='boolean',Double='double'}) do
        class['set'..suffix]=function(self,name,value)
            local o=self:getOptionByName(name)
            if o and o:getType()==kind then o:setValue(value) end
        end
        class['get'..suffix]=function(self,name,fallback)
            local o=self:getOptionByName(name)
            if o and o:getType()==kind then return o:getValue() end
            if kind=='boolean' then return false end
            return fallback
        end
    end
    function class:save()
        if getCore().isNoSave and getCore():isNoSave() then return end
        if ConfigFile.new():write('InGameMap.ini',1,self.options) then self.readVersion=1 end
    end
    function class:load()
        self.readVersion=0
        local cfg=ConfigFile.new()
        if not cfg:read('InGameMap.ini') then return end
        self.readVersion=cfg:getVersion()
        if self.readVersion~=1 then return end
        local list=cfg:getOptions()
        for i=0,list:size()-1 do
            local entry=list:get(i)
            local o=self:getOptionByName(entry:getName())
            if o then api.protectedCall(o.parse,o,entry:getValueAsString()) end
        end
    end
    function class.Reset()
        if current then current.options:clear() current=nil end
    end
end
local base,rgba,style={},{},{}
WorldMapStyleLayer=base
base.TextureScaling=assert(api.enumClass('zombie.worldMap.styles.WorldMapStyleLayer$TextureScaling'))
base.FilterArgs={new=function() return {} end}
base.RenderArgs={new=function() return {cellX=0,cellY=0} end}
base.Stop={new=function(zoom) return {zoom=f(zoom)} end}
base.FloatStop={new=function(zoom,value) return {zoom=f(zoom),f=f(value)} end}
base.ColorStop={new=function(zoom,r,g,b,a) return {zoom=f(zoom),r=r,g=g,b=b,a=a} end}
local function scaling(value)
    if type(value)=='string' then return base.TextureScaling.valueOf(value) end
    return value or base.TextureScaling.IsoGridSquare
end
base.TextureStop={new=function(zoom,path,mode)
    return {zoom=f(zoom),texturePath=path,texture=Texture.getTexture(path),scaling=scaling(mode)}
end}
base.RGBAf=rgba
function rgba.new() return record(rgba,{r=1,g=1,b=1,a=1}) end
function rgba:init(r,g,b,a) self.r,self.g,self.b,self.a=f(r),f(g),f(b),f(a) return self end
local function color()
    if not rgba.s_pool then rgba.s_pool=ObjectPool.new(rgba.new,'RGBAf.s_pool') end
    return rgba.s_pool:alloc()
end
function base.findStop(zoom,stops)
    if stops:isEmpty() then return -2 end
    if zoom<=stops:get(0).zoom then return -1 end
    for i=0,stops:size()-2 do if zoom<=stops:get(i+1).zoom then return i end end
    return stops:size()-1
end
local function pair(arg,stops)
    local zoom=f(type(arg)=='number' and arg or arg.drawer.zoomF)
    local n=base.findStop(zoom,stops)
    if n==-2 then return end
    local left,right=max(0,n),min(n+1,stops:size()-1)
    local a,b=stops:get(left),stops:get(right)
    local t=left==right and 1 or f(f(min(b.zoom,max(a.zoom,zoom))-a.zoom)/f(b.zoom-a.zoom))
    return a,b,t,zoom
end
local function lerp(a,b,t) return f(f(a)+f(f(b-a)*t)) end
function base:evalColor(arg,stops)
    local a,b,t=pair(arg,stops)
    if not a then return color():init(1,1,1,1) end
    local function channel(k) return f(lerp(a[k],b[k],t)/255) end
    return color():init(channel('r'),channel('g'),channel('b'),channel('a'))
end
function base:evalFloat(arg,stops,empty)
    local a,b,t=pair(arg,stops)
    if not a then return empty or 1 end
    return lerp(a.f,b.f,t)
end
function base:evalTextureStop(arg,stops)
    local a,b,t,zoom=pair(arg,stops)
    if not a or zoom<a.zoom or a~=b and zoom>b.zoom then return end
    return t<0.5 and a or b
end
function base:evalTexture(arg,stops)
    local s=self:evalTextureStop(arg,stops)
    if s then return s.texture end
end
function base:evalTextureScaling(arg,stops,default)
    local s=self:evalTextureStop(arg,stops)
    return s and s.scaling or default
end
base.IWorldMapStyleFilter={}
function base.IWorldMapStyleFilter.filter(predicate,item,args)
    if type(predicate)=='function' then return predicate(item,args) end
    return predicate:filter(item,args)
end
function base:filter(item,args)
    return self.predicate~=nil and not self:ignoreFeatures() and base.IWorldMapStyleFilter.filter(self.predicate,item,args)
end
function base:getTypeString() return self.typeName end
function base:ignoreFeatures() return self.typeName=='Texture' or self.typeName=='Pyramid' or self.typeName=='Text' end
local kinds={'Line','Polygon','Texture','Pyramid','Text'}
local classes={}
local function layer(id,name,methods)
    local v=record(methods or base,{id=id,typeName=name,minZoom=0,fill=ArrayList.new()})
    if name=='Line' then v.lineWidth=ArrayList.new()
    elseif name=='Polygon' then v.texture,v.scale=ArrayList.new(),ArrayList.new()
    elseif name=='Texture' then
        v.texture=ArrayList.new()
        v.worldX1,v.worldY1,v.worldX2,v.worldY2=0,0,0,0
        v.tile,v.useWorldBounds=false,false
    elseif name=='Text' then v.font,v.lineHeight=UIFont.Handwritten,40 end
    return v
end
function base.new(id) return layer(id,nil,base) end
for _,kind in ipairs(kinds) do
    local class=record(base,{})
    function class.new(id) return layer(id,kind,class) end
    classes[kind]=class
    _G['WorldMap'..kind..'StyleLayer']=class
end
function classes.Text:getFont() return self.font end
function classes.Pyramid:getFill(args) return self:evalColor(args,self.fill) end
function classes.Pyramid:isVisible(args)
    local c=self:getFill(args)
    local visible=c.a>0
    rgba.s_pool:release(c)
    return visible
end
WorldMapStyle=style
local events={'onAdd','onBeforeRemove','onAfterRemove','onMoveLayer','onBeforeClear','onAfterClear'}
local observer={}
IWorldMapStyleListener=observer
function observer.new(handlers) return record(observer,{handlers=handlers or {}}) end
for _,event in ipairs(events) do
    observer[event]=function(self,...)
        local fn=self.handlers[event]
        if fn then return fn(self,...) end
    end
end
local function emit(self,event,...)
    for i=0,self.listeners:size()-1 do
        local listener=self.listeners:get(i)
        local notify=listener[event]
        if notify then notify(listener,...) end
    end
end
function style.new()
    local default=classes.Text.new('text-note')
    default.fill:add(base.ColorStop.new(0,0,0,0,255))
    return record(style,{layers=ArrayList.new(),layerByName={},listeners=ArrayList.new(),defaultTextLayer=default})
end
function style:getLayerCount() return self.layers:size() end
function style:getLayerByIndex(i) return self.layers:get(i) end
function style:getLayerByID(id) return self.layerByName[id] end
function style:getDefaultTextLayer() return self.defaultTextLayer end
function style:getTextStyleLayerOrDefault(id)
    local row=self:getLayerByID(id)
    if row and row.typeName=='Text' then return row end
    return self.defaultTextLayer
end
function style:insertLayer(i,row)
    self.layers:add(i,row)
    self.layerByName[row.id]=row
    emit(self,'onAdd',row)
end
function style:addLayer(row) self:insertLayer(self:getLayerCount(),row) end
function style:removeLayer(row)
    emit(self,'onBeforeRemove',row)
    self.layers:remove(row)
    self.layerByName[row.id]=nil
    emit(self,'onAfterRemove',row)
end
function style:removeAt(i)
    local row=self:getLayerByIndex(i)
    self:removeLayer(row)
    return row
end
local function move(rows,a,b)
    local row=rows:remove(a)
    rows:add(b,row)
end
function style:moveLayer(a,b)
    move(self.layers,a,b)
    emit(self,'onMoveLayer',a,b)
end
function style:setLayerID(row,id)
    self.layerByName[row.id]=nil
    row.id=id
    self.layerByName[id]=row
end
function style:indexOf(row) return self.layers:indexOf(row) end
function style:copyFrom(other)
    self.layers:clear()
    self.layerByName={}
    self.layers:addAll(other.layers)
    for id,row in pairs(other.layerByName) do self.layerByName[id]=row end
end
function style:addListener(listener)
    if listener and not self.listeners:contains(listener) then self.listeners:add(listener) end
end
function style:clear()
    emit(self,'onBeforeClear')
    self.layers:clear()
    self.layerByName={}
    emit(self,'onAfterClear')
end
local view,wrapper={},{}
local v2=record(view,{})
WorldMapStyleV1,WorldMapStyleV2=view,v2
view.WorldMapStyleLayerV1=wrapper
function wrapper.new(owner,row) return record(wrapper,{owner=owner,layer=row}) end
function wrapper:getTypeString() return self.layer:getTypeString() end
function wrapper:setId(id) self.owner.style:setLayerID(self.layer,id) end
function wrapper:getId() return self.layer.id end
wrapper.getID=wrapper.getId
function wrapper:setMinZoom(zoom) self.layer.minZoom=f(zoom) end
function wrapper:getMinZoom() return self.layer.minZoom end
function view:getLayerCount() return self.layers:size() end
function view:getLayerByIndex(i) return self.layers:get(i) end
function view:indexOfLayer(arg)
    for i=0,self:getLayerCount()-1 do
        local layer=self:getLayerByIndex(i).layer
        if layer==arg or layer.id==arg then return i end
    end
    return -1
end
function view:getLayerByName(id)
    local i=self:indexOfLayer(id)
    if i>=0 then return self:getLayerByIndex(i) end
end
function view:moveLayer(a,b) self.style:moveLayer(a,b) end
function view:removeLayerByIndex(i) self.style:removeAt(i) end
function view:removeLayerById(id)
    local i=self:indexOfLayer(id)
    if i>=0 then self:removeLayerByIndex(i) end
end
function view:clear() self.style:clear() end
local function typeOf(kind) return 'WorldMap'..kind..'StyleLayerV1' end
local function apiOf(kind) return (kind=='Text' or kind=='Pyramid') and v2 or view end
for _,version in ipairs({view,v2}) do
    local listener={}
    version.Listener=listener
    function listener.new(owner) return record(listener,{api=owner,byLayer={}}) end
    function listener:onAdd(row)
        local ctor=version[typeOf(row.typeName)]
        if not ctor then return end
        local item=self.byLayer[row] or ctor.new(self.api,row)
        local i=self.api.style:indexOf(row)
        self.api.layers:add(min(i,self.api:getLayerCount()),item)
        self.byLayer[row]=item
    end
    function listener:onBeforeRemove(row)
        local i=self.api:indexOfLayer(row)
        if i>=0 then self.api.layers:remove(i) end
    end
    function listener:onAfterRemove(row) self.byLayer[row]=nil end
    function listener:onMoveLayer(a,b) move(self.api.layers,a,b) end
    function listener:onBeforeClear() self.byLayer={} end
    function listener:onAfterClear() self.api.layers:clear() end
    function version:_initListener()
        self.listener=listener.new(self)
        self.style:addListener(self.listener)
    end
    function version.new(ui)
        local target=ui:getAPIv1()
        local t=record(version,{ui=ui,api=target,style=target:getStyle(),layers=ArrayList.new()})
        t:_initListener()
        for i=0,t.style:getLayerCount()-1 do t.listener:onAdd(t.style:getLayerByIndex(i)) end
        return t
    end
    function version.setExposed(exposer)
        exposer:setExposed(version)
        if version==view then exposer:setExposed(wrapper) end
        for _,kind in ipairs(kinds) do
            if apiOf(kind)==version then exposer:setExposed(version[typeOf(kind)]) end
        end
    end
end
local function stops(methods,name,field,all)
    methods['remove'..name]=function(self,i) self.layer[field]:remove(i) end
    if all then methods['removeAll'..name]=function(self) self.layer[field]:clear() end end
    methods['move'..name]=function(self,a,b) move(self.layer[field],a,b) end
    methods['get'..name..'Stops']=function(self) return self.layer[field]:size() end
    methods['set'..name..'Zoom']=function(self,i,n) self.layer[field]:get(i).zoom=f(min(24,max(0,n))) end
    if name~='Scale' then methods['get'..name..'Zoom']=function(self,i) return self.layer[field]:get(i).zoom end end
end
for _,kind in ipairs(kinds) do
    local version=apiOf(kind)
    local methods=record(wrapper,{})
    version[typeOf(kind)]=methods
    function methods.new(owner,row)
        local t=record(methods,{owner=owner,layer=row})
        t[kind:lower()..(kind=='Text' and 'Layer' or 'Style')]=row
        return t
    end
    version['new'..kind..'Layer']=function(self,id)
        local row=classes[kind].new(id)
        self.style:addLayer(row)
        return self.listener.byLayer[row]
    end
    function methods:addFill(zoom,r,g,b,a) self.layer.fill:add(base.ColorStop.new(zoom,r,g,b,a)) end
    if kind~='Line' then
        stops(methods,'Fill','fill',kind~='Polygon')
        function methods:setFillRGBA(i,r,g,b,a)
            local stop=self.layer.fill:get(i)
            stop.r,stop.g,stop.b,stop.a=r,g,b,a
        end
        for name,key in pairs({Red='r',Green='g',Blue='b',Alpha='a'}) do
            methods['getFill'..name]=function(self,i) return self.layer.fill:get(i)[key] end
        end
    end
    if kind=='Polygon' or kind=='Texture' then
        stops(methods,'Texture','texture',kind=='Texture')
        function methods:addTexture(zoom,path,mode) self.layer.texture:add(base.TextureStop.new(zoom,path,mode)) end
        function methods:setTexturePath(i,path)
            local stop=self.layer.texture:get(i)
            stop.texturePath=path
            stop.texture=Texture.getTexture(path)
        end
        function methods:getTexturePath(i) return self.layer.texture:get(i).texturePath end
        function methods:getTexture(i) return self.layer.texture:get(i).texture end
    end
    if kind=='Line' then
        function methods:addLineWidth(zoom,width) self.layer.lineWidth:add(base.FloatStop.new(zoom,width)) end
        function methods:setFilter(key,value)
            self.layer.predicate=function(item)
                return item:hasLineString() and item.properties:get(key)==value
            end
        end
    elseif kind=='Polygon' then
        stops(methods,'Scale','scale',false)
        function methods:setFilter(key,value)
            self.layer.filterKey,self.layer.filterValue=key,value
            self.layer.predicate=function(item)
                if not item:hasPolygon() then return false end
                if value=='*' then return item.properties:containsKey(key) end
                return item.properties:get(key)==value
            end
        end
        function methods:getFilterKey() return self.layer.filterKey end
        function methods:getFilterValue() return self.layer.filterValue end
        function methods:addScale(zoom,n) self.layer.scale:add(base.FloatStop.new(zoom,n)) end
        function methods:setScaleValue(i,n) self.layer.scale:get(i).f=f(min(3.4028234663852886e38,max(0,n))) end
        function methods:setTextureScaling(i,mode) self.layer.texture:get(i).scaling=base.TextureScaling.valueOf(mode) end
        function methods:getTextureScaling(i) return self.layer.texture:get(i).scaling:name() end
    elseif kind=='Texture' then
        function methods:setBoundsInSquares(x1,y1,x2,y2)
            local v=self.layer
            v.worldX1,v.worldY1,v.worldX2,v.worldY2=x1,y1,x2,y2
        end
        for suffix,key in pairs({MinX='worldX1',MinY='worldY1',MaxX='worldX2',MaxY='worldY2'}) do
            methods['get'..suffix..'InSquares']=function(self) return self.layer[key] end
        end
        function methods:getWidthInSquares() return self.layer.worldX2-self.layer.worldX1 end
        function methods:getHeightInSquares() return self.layer.worldY2-self.layer.worldY1 end
        function methods:isTile() return self.layer.tile end
        function methods:setTile(value) self.layer.tile=value end
        function methods:isUseWorldBounds() return self.layer.useWorldBounds end
        function methods:setUseWorldBounds(value) self.layer.useWorldBounds=value end
    elseif kind=='Pyramid' then
        function methods:getPyramidFileName() return self.layer.fileName end
        function methods:setPyramidFileName(name) self.layer.fileName=name end
    elseif kind=='Text' then
        function methods:getFont() return self.layer:getFont() end
        function methods:setFont(font)
            self.layer.font=font
            local symbols=self.owner.ui:getSymbolsDirect()
            if symbols then symbols:invalidateLayout() end
        end
        function methods:getLineHeight() return self.layer.lineHeight end
        function methods:setLineHeight(n) self.layer.lineHeight=n end
    end
end
"#;

const VISIT_DATA: &str = r#"
local api,f,edit,inflate=...
local floor,min,max=math.floor,math.min,math.max
local class,methods={},{}
WorldMapVisited=class
local meta={__index=methods,__metatable=false}
local instance,saved
local maxBytes=8388608
local function extent()
    local grid=assert(getWorld():getMetaGrid(),'missing world grid')
    local x,y,x2,y2=grid:getMinX(),grid:getMinY(),grid:getMaxX(),grid:getMaxY()
    if not x or not y or not x2 or not y2 then return 0,0,-1,-1 end
    return x,y,x2,y2
end
local function width(x,x2) return max(1,x2-x+1) end
function class.getWidthInCells()
    local x,_,x2=extent()
    return width(x,x2)
end
function class.getHeightInCells()
    local _,y,_,y2=extent()
    return width(y,y2)
end
function class.getSpan() return class.getWidthInCells()*2 end
function class.getVisitedLength() return class.getSpan()*class.getHeightInCells()*8 end
local function pow2(n)
    local v=1
    while v<n do v=v*2 end
    return v
end
function methods:calcTextureWidth() return pow2(self.width*8+2) end
function methods:calcTextureHeight() return pow2(self.height*8+2) end
local function color(r,g,b,a) return {r=f(r),g=f(g),b=f(b),a=f(a)} end
function methods:setUnvisitedRGBA(...) self.color=color(...) end
function methods:setUnvisitedGridRGBA(...) self.gridColor=color(...) end
local function resetPlayers(t)
    t.updateMinX,t.updateMinY,t.updateMaxX,t.updateMaxY={},{},{},{}
    for i=0,3 do t.updateMinX[i],t.updateMinY[i],t.updateMaxX[i],t.updateMaxY[i]=-1,-1,-1,-1 end
end
function class.new()
    local c=color(0.85882354,0.84313726,0.7529412,1)
    local t=setmetatable({minX=0,minY=0,maxX=0,maxY=0,color=c,gridColor=color(c.r*f(0.85),c.g*f(0.85),c.b*f(0.85),1),
        changed=false,saveChanged=false,mainMenu=false,client=false},meta)
    resetPlayers(t)
    return t
end
local function savedRange(t)
    t.saveChanged=false
    t.saveChangeX1,t.saveChangeY1=2147483647,2147483647
    t.saveChangeX2,t.saveChangeY2=-2147483648,-2147483648
end
local function matrix()
    local x,y,r,b=extent()
    local w,h=width(x,r),width(y,b)
    local span=w*2
    assert(span<=8192 and span*h*8<=maxBytes,'visited map is too large')
    return {rows={},originX=x*256,originY=y*256,width=w,height=h,span=span,length=span*h*8,zero=string.rep(string.char(0),span)}
end
function methods:setBounds(x,y,r,b)
    if x>r or y>b then x,y,r,b=0,0,0,0 self.mainMenu=true end
    local bytes=matrix()
    self.minX,self.minY,self.maxX,self.maxY=x,y,r,b
    self.width,self.height,self.span,self.visited=bytes.width,bytes.height,bytes.span,bytes
    self.changed=true
    self.changeX1,self.changeY1,self.changeX2,self.changeY2=0,0,self.width*8-1,self.height*8-1
    savedRange(self)
    self.textureW,self.textureH=self:calcTextureWidth(),self:calcTextureHeight()
end
function methods:getMinX() return self.minX end
function methods:getMinY() return self.minY end
local function normalized(v,origin,cells) return min(max(v-origin,0),cells*256-1) end
function class.normalizeX(v)
    local x,_,r=extent()
    return normalized(v,x*256,width(x,r))
end
function class.normalizeY(v)
    local _,y,_,b=extent()
    return normalized(v,y*256,width(y,b))
end
function class.coordToUnit(coord,upper)
    local u=math.modf(coord/32)
    -- The mutation path checks divisibility of the quotient, while queries use the original coordinate.
    if upper and u%32==0 then u=u-1 end
    return u
end
local function byteIndex(t,x,y)
    assert(x>=0 and x<t.span*4 and y>=0 and y<t.height*8,'visited unit outside map')
    return floor(x/4)+1,4^(x%4)
end
local function row(t,y) return t.rows[y] or t.zero end
local function putRow(t,y,line)
    if line==t.zero then t.rows[y]=nil else t.rows[y]=line end
end
local function replace(line,i,data) return line:sub(1,i-1)..data..line:sub(i+#data) end
function class.getFlags(x,y,t)
    if t.rows then
        local i,n=byteIndex(t,x,y)
        return floor(row(t,y):byte(i)/n)%4
    end
    local i=floor(x/4)+y*class.getSpan()+1
    return floor(t[i]/4^(x%4))%4
end
function methods:getFlags(x,y) return class.getFlags(x,y,self.visited) end
local function unit(t,x,y,bits)
    assert(bits%1==0 and bits>=0 and bits<=3,'invalid visited flags')
    if not t.rows then
        local i=floor(x/4)+y*class.getSpan()+1
        t[i]=(t[i]+(bits-class.getFlags(x,y,t))*4^(x%4)+128)%256-128
        return
    end
    local i,n=byteIndex(t,x,y)
    local line=row(t,y)
    local value=line:byte(i)+(bits-class.getFlags(x,y,t))*n
    putRow(t,y,replace(line,i,string.char(value)))
end
local function mark(self,x,y,r,b)
    self.changed,self.saveChanged=true,true
    self.changeX1,self.changeY1=min(x,self.changeX1),min(y,self.changeY1)
    self.changeX2,self.changeY2=max(r,self.changeX2),max(b,self.changeY2)
    self.saveChangeX1,self.saveChangeY1=min(x,self.saveChangeX1),min(y,self.saveChangeY1)
    self.saveChangeX2,self.saveChangeY2=max(r,self.saveChangeX2),max(b,self.saveChangeY2)
end
local function range(t,x,y,r,b,bits,mode,self)
    local raw
    if not t.rows then raw,t=t,matrix() end
    local query=mode>=2
    local ox,oy=t.originX,t.originY
    if query then ox,oy=self.minX*256,self.minY*256 end
    x,y=normalized(x,ox,t.width),normalized(y,oy,t.height)
    r,b=normalized(r,ox,t.width),normalized(b,oy,t.height)
    if x==r or y==b then return false end
    x,y=class.coordToUnit(x,false),class.coordToUnit(y,false)
    if query then r,b=floor((r-1)/32),floor((b-1)/32)
    else r,b=class.coordToUnit(r,true),class.coordToUnit(b,true) end
    if x>r or y>b then return mode==3 end
    local changed,last,lineResult,matched=false
    for j=y,b do
        local line=row(t,j)
        if raw then
            local bytes={}
            for i=1,t.span do bytes[i]=string.char(raw[j*t.span+i]%256) end
            line=table.concat(bytes)
        end
        if line~=last then
            matched,lineResult=edit(line,x,r,bits,mode)
            last=line
        end
        if query then
            if mode==2 and matched then return true end
            if mode==3 and not matched then return false end
        elseif matched then
            changed=true
            if raw then
                for i=1,t.span do raw[j*t.span+i]=(lineResult:byte(i)+128)%256-128 end
            else putRow(t,j,lineResult) end
        end
    end
    if query then return mode==3 end
    if self and changed then mark(self,x,y,r,b) end
    return changed
end
function class.setFlags(x,y,r,b,bits,bytes)
    if not bytes then return unit(b,x,y,r) end
    return range(bytes,x,y,r,b,bits,0)
end
function methods:setFlags(x,y,r,b,bits)
    if not bits then return unit(self.visited,x,y,r) end
    range(self.visited,x,y,r,b,bits,0,self)
end
function methods:clearFlags(x,y,r,b,bits) range(self.visited,x,y,r,b,bits,1,self) end
function methods:hasFlags(x,y,r,b,bits,any) return range(self.visited,x,y,r,b,bits,any and 2 or 3,self) end
function methods:isCellVisible(x,y) return self:hasFlags(x*256-1,y*256-1,(x+1)*256+1,(y+1)*256+1,3,true) end
for name,bits in pairs({Known=2,Visited=1}) do
    methods['is'..name]=function(self,x,y,r,b)
        return self:hasFlags(x-1,y-1,(r or x)+1,(b or y)+1,bits,true)
    end
    for prefix,mode in pairs({set=0,clear=1}) do
        methods[prefix..name..'InSquares']=function(self,x,y,r,b)
            range(self.visited,x,y,r,b,bits,mode,self)
        end
        methods[prefix..name..'InCells']=function(self,x,y,r,b)
            local include=bits==2 and 1 or 0
            range(self.visited,x*256,y*256,(r+include)*256,(b+include)*256,bits,mode,self)
        end
    end
end
function class.setKnownInSquares(x,y,r,b,t) range(t,x,y,r,b,2,0) end
function methods:forget()
    self:clearKnownInCells(self.minX,self.minY,self.maxX,self.maxY)
    self:clearVisitedInCells(self.minX,self.minY,self.maxX,self.maxY)
    resetPlayers(self)
end
function methods:updateTextureData(buffer,stride)
    if not self.changed then return false end
    local right,bottom=self.changeX2,self.changeY2
    assert(not buffer:isReadOnly() and stride>=right+2 and buffer:limit()>=((bottom+1)*stride+right+2)*4,
        'invalid visited texture extent')
    for y=self.changeY1,bottom do
        buffer:position(((1+y)*stride+1+self.changeX1)*4)
        for x=self.changeX1,right do
            local bits=self:getFlags(x,y)
            buffer:put(bits>=2 and 0 or -1)
            buffer:put(bits%2==1 and 0 or -1)
            buffer:put(-1)
            buffer:put(-1)
        end
    end
    buffer:position(0)
    self.changed=false
    self.changeX1,self.changeY1,self.changeX2,self.changeY2=2147483647,2147483647,-2147483648,-2147483648
    return true
end
local function allKnown()
    local setting=getSandboxOptions():getOptionByName('Map.MapAllKnown')
    return setting and setting:getValue()
end
local function bytesAt(get,start,size)
    local chunks={}
    for base=0,size-1,1024 do
        local line={}
        for i=base,min(base+1023,size-1) do line[#line+1]=string.char(get(start+i)%256) end
        chunks[#chunks+1]=table.concat(line)
    end
    return table.concat(chunks)
end
function methods:processDataChunk(pos,chunk)
    local t=self.visited
    local n=#chunk
    assert(pos>=0 and pos%1==0 and pos+n<=t.length,'invalid visited block extent')
    if type(chunk)~='string' then chunk=bytesAt(function(i) return chunk[i] end,1,n) end
    local at=1
    while at<=n do
        local y,i=floor(pos/t.span),pos%t.span+1
        local count=min(t.span-i+1,n-at+1)
        putRow(t,y,replace(row(t,y),i,chunk:sub(at,at+count-1)))
        pos,at=pos+count,at+count
    end
end
function methods:receiveRequestData(reader)
    local b=api.bufferCursor(reader.bb)
    local size,n=b:getInt(),b:getInt()
    if size>0 and n>0 then
        assert(n<=maxBytes and size<=self.visited.length and n<=b:remaining(),'visited image length out of bounds')
        local raw=bytesAt(function(i) return b:get(i) end,b:position(),n)
        self:processDataChunk(0,inflate(raw,size))
        b:position(b:position()+n)
        if allKnown() then self:setKnownInCells(self.minX,self.minY,self.maxX,self.maxY) end
    end
    reader.bb:position(b:position())
end
function methods:saveHeader(out)
    for _,n in ipairs({251,2,self.minX,self.minY,self.maxX,self.maxY,8}) do out:putInt(n) end
    assert(out:position()==28,'invalid visited header size')
end
local function canSave(t)
    return not t.client and not (getCore().isNoSave and getCore():isNoSave())
end
local function snapshot(self)
    local header=ByteBuffer.allocate(28)
    self:saveHeader(header)
    local rows={}
    for y,line in pairs(self.visited.rows) do rows[y]=line end
    return {header=header:flip(),rows=rows,span=self.span,height=self.height*8,zero=self.visited.zero}
end
function methods:save()
    if canSave(self) then saved=snapshot(self) end
end
function methods:load()
    if not saved then return end
    local header=api.bufferCursor(saved.header)
    assert(header:getInt()==251 and header:getInt()==2,'unsupported saved visited format')
    local x,y,r,b=header:getInt(),header:getInt(),header:getInt(),header:getInt()
    assert(header:getInt()==8,'unsupported visited scale')
    if x==self.minX and y==self.minY and r==self.maxX and b==self.maxY and self.span==saved.span
            and self.height*8==saved.height then
        local rows={}
        for j,line in pairs(saved.rows) do rows[j]=line end
        self.visited.rows=rows
    else
        for j,line in pairs(saved.rows) do
            for i=0,#line*4-1 do
                local bits=floor(line:byte(floor(i/4)+1)/4^(i%4))%4
                if bits~=0 then
                    local a,c=x*256+i*32,y*256+j*32
                    self:setFlags(a,c,a+31,c+31,bits)
                end
            end
        end
    end
end
local fileKey='map_visited.bin'
function class.writeBufferMap(key,buffer)
    assert(key==fileKey and saved,'missing visited base image')
    local b=buffer:slice()
    local x,y,r,last=b:getInt(),b:getInt(),b:getInt(),b:getInt()
    assert(x>=0 and y>=0 and x<=r and y<=last and r<saved.span*4 and last<saved.height,
        'invalid visited patch bounds')
    local first,count=floor(x/4),floor(r/4)-floor(x/4)+1
    assert(b:remaining()==count*(last-y+1),'invalid visited patch length')
    local rows={}
    for j=y,last do
        local line=bytesAt(function(i) return b:get(i) end,b:position(),count)
        b:position(b:position()+count)
        rows[j]=replace(row(saved,j),first+1,line)
    end
    for j,line in pairs(rows) do putRow(saved,j,line) end
end
function methods:saveToBufferMap(target)
    if not canSave(self) then return end
    local incremental=saved and saved.span==self.span and saved.height==self.height*8
    if incremental and not self.saveChanged then return end
    local x,y,r,last=0,0,self.span*4-1,self.height*8-1
    if incremental then x,y,r,last=self.saveChangeX1,self.saveChangeY1,self.saveChangeX2,self.saveChangeY2 end
    local first,stop=floor(x/4)+1,floor(r/4)+1
    local size=(incremental and 16 or 28)+(last-y+1)*(stop-first+1)
    local output=api.itemBuffer()
    assert(size<=output:capacity(),'visited image exceeds private save pool limit')
    if incremental then
        output:putInt(x) output:putInt(y) output:putInt(r) output:putInt(last)
    else self:saveHeader(output) end
    for j=y,last do
        local line=row(self.visited,j)
        for i=first,stop do output:put((line:byte(i)+128)%256-128) end
    end
    local data=target:allocate(size)
    data:put(output:array(),0,size)
    target:put(fileKey,data,incremental and class.writeBufferMap or nil)
    if incremental then savedRange(self) end
end
function class.getInstance()
    if not instance then
        local t=class.new()
        t.client=isClient()
        t:setBounds(extent())
        if not t.mainMenu and not t.client then
            t:load()
            if allKnown() then t:setKnownInCells(t.minX,t.minY,t.maxX,t.maxY) end
            t:save()
        end
        instance=t
    end
    return instance
end
function class.updatePlayer(player,t)
    local x,y=math.modf(player:getX()),math.modf(player:getY())
    range(t,x-25,y-25,x+25,y+25,3,0)
end
function class.update()
    local v=class.getInstance()
    for i=0,3 do
        local player=getSpecificPlayer(i)
        if player and not player:isDead() then
            local x,y=math.modf(player:getX()),math.modf(player:getY())
            local x1,y1=math.modf((x-25)/32),math.modf((y-25)/32)
            local x2,y2=math.modf((x+25)/32),math.modf((y+25)/32)
            if (x+25)%32==0 then x2=x2-1 end
            if (y+25)%32==0 then y2=y2-1 end
            if x1~=v.updateMinX[i] or y1~=v.updateMinY[i] or x2~=v.updateMaxX[i] or y2~=v.updateMaxY[i] then
                v.updateMinX[i],v.updateMinY[i],v.updateMaxX[i],v.updateMaxY[i]=x1,y1,x2,y2
                v:setFlags(x-25,y-25,x+25,y+25,3)
            end
        end
    end
end
function class.SaveAll() if instance then instance:save() end end
function methods:destroy() self.textureBuffer,self.visited=nil,nil end
function class.Reset() if instance then instance:destroy() instance=nil end end
"#;

// Detached map geometry. Edits affect only the collection supplied by the calling script.
const METHODS: &str = r#"
local cellKey, f, api = ...
local floor, min, max = math.floor, math.min, math.max
local huge, tiny = f(3.4028234663852886e38), f(1.401298464324817e-45)
-- CPU stroke meshes are local to the calling map data. Recycle corner
-- points only once even when two adjacent triangles share a vertex.
do
local stroke,point={},{}
StrokeGeometry=stroke
stroke.Attrs={new=function() return {cap='butt',join='bevel',width=1,miterLimit=10} end}
stroke.Point=point
local head,tail
local pointMeta={__index=point,__metatable=false}
function point.new(x,y) return setmetatable({x=x or 0,y=y or 0},pointMeta) end
function point:set(x,y) self.x,self.y=x,y return self end
function point:scalarMult(scale) return self:set(self.x*scale,self.y*scale) end
function point:perpendicular() return self:set(-self.y,self.x) end
function point:invert() return self:set(-self.x,-self.y) end
function point:length() return math.sqrt(self.x*self.x+self.y*self.y) end
function point:normalize() local d=self:length() return self:set(self.x/d,self.y/d) end
function point:angle() return self.y/self.x end
function point.Angle(a,b) return math.atan2(b.x-a.x,b.y-a.y) end
function stroke.newPoint(x,y)
if not head then return point.new(x,y) end
local result=head
head,result.next=result.next,nil
if tail==result then tail=nil end
return result:set(x,y)
end
function stroke.release(value)
if value.size then
for i=0,value:size()-1 do stroke.release(value:get(i)) end
elseif not value.next and value~=tail then
value.next,head=head,value
if not tail then tail=value end
end
end
local alloc=stroke.newPoint
function point.Add(a,b) return alloc(a.x+b.x,a.y+b.y) end
function point.Sub(a,b) return alloc(a.x-b.x,a.y-b.y) end
function point.Middle(a,b) return point.Add(a,b):scalarMult(0.5) end
local add,sub=point.Add,point.Sub
local function triangle(out,a,b,c)
out:add(a)
out:add(b)
out:add(c)
end
function stroke.signedArea(a,b,c)
return (b.x-a.x)*(c.y-a.y)-(c.x-a.x)*(b.y-a.y)
end
function stroke.lineIntersection(a,b,c,d)
local u,v,w,t=b.y-a.y,a.x-b.x,d.y-c.y,c.x-d.x
local determinant=u*t-w*v
if math.abs(determinant)<0.0001 then return nil end
local lhs,rhs=u*a.x+v*a.y,w*c.x+t*c.y
return alloc((t*lhs-v*rhs)/determinant,(u*rhs-w*lhs)/determinant)
end
function stroke.createSquareCap(a,b,forward,out)
triangle(out,a,add(a,forward),add(b,forward))
triangle(out,b,add(b,forward),a)
end
function stroke.createRoundCap(center,a,b,neighbor,out)
local radius=sub(center,a):length()
local start=math.atan2(b.y-center.y,b.x-center.x)
local last=math.atan2(a.y-center.y,a.x-center.x)
local origin=start
if last>start then
if last-start>=math.pi-0.0001 then last=last-2*math.pi end
elseif start-last>=math.pi-0.0001 then start=start-2*math.pi end
local span=last-start
if math.abs(span)>=math.pi-0.0001 and math.abs(span)<=math.pi+0.0001 then
local axis=sub(center,neighbor)
if axis.x==0 and axis.y>0 or axis.x~=0 and axis.x>=-0.0001 then span=-span end
end
local count=floor(math.abs(span*radius)/7)+1
assert(count>0 and count<=65536,'stroke arc outside map geometry bounds')
local step=span/count
local function arc(i)
local angle=origin+step*i
return alloc(center.x+radius*math.cos(angle),center.y+radius*math.sin(angle))
end
for i=0,count-1 do triangle(out,alloc(center.x,center.y),arc(i),arc(i+1)) end
end
function stroke.createTriangles(a,b,c,out,width,join,limit)
local u,v=sub(b,a):perpendicular(),sub(c,b):perpendicular()
if stroke.signedArea(a,b,c)>0 then u:invert() v:invert() end
u:normalize():scalarMult(width)
v:normalize():scalarMult(width)
local tip=stroke.lineIntersection(add(u,a),add(u,b),add(v,c),add(v,b))
local anchor=tip and sub(tip,b)
local length=anchor and anchor:length() or math.huge
local ratio=length/width
local miter=join=='miter' and tip and ratio==ratio and min(2147483647,floor(ratio))<limit
local bevel=join=='bevel' or join=='miter' and not miter
if anchor and length<=sub(a,b):length() and length<=sub(b,c):length() then
triangle(out,add(a,u),sub(a,u),sub(b,anchor))
triangle(out,add(a,u),sub(b,anchor),add(b,u))
if join=='round' then
local left,right,back=add(b,u),add(b,v),sub(b,anchor)
triangle(out,left,b,back)
stroke.createRoundCap(b,left,right,back,out)
triangle(out,b,right,back)
elseif bevel then triangle(out,add(b,u),add(b,v),sub(b,anchor))
elseif miter then triangle(out,tip,add(b,u),add(b,v)) end
triangle(out,add(c,v),sub(b,anchor),add(b,v))
triangle(out,add(c,v),sub(b,anchor),sub(c,v))
else
triangle(out,add(a,u),sub(a,u),add(b,u))
triangle(out,sub(a,u),add(b,u),sub(b,u))
if join=='round' then stroke.createRoundCap(b,add(b,u),add(b,v),c,out)
elseif miter then
triangle(out,add(b,u),b,tip)
triangle(out,add(b,v),b,tip)
elseif bevel then triangle(out,b,add(b,u),add(b,v)) end
triangle(out,add(c,v),sub(b,v),add(b,v))
triangle(out,add(c,v),sub(b,v),sub(c,v))
end
end
function stroke.getStrokeGeometry(points,attrs)
local n=points.size and points:size() or points.length or points.n or #points
if n<2 then return nil end
assert(n<=32768 and n%1==0,'invalid stroke point count')
local function at(i)
if points.get then return points:get(i) end
return points[points[0] and i or i+1]
end
local width,limit=f(attrs.width/2),f(attrs.miterLimit)
local vertices=ArrayList.new()
local first,last=at(0),at(n-1)
if n==2 then
stroke.createTriangles(first,point.Middle(first,last),last,vertices,width,'bevel',limit)
else
local previous=first
for i=1,n-2 do
local endpoint=i==n-2 and last or point.Middle(at(i),at(i+1))
stroke.createTriangles(previous,at(i),endpoint,vertices,width,attrs.join,limit)
previous=endpoint
end
end
local count=vertices:size()
local a,b=vertices:get(0),vertices:get(1)
local c,d=vertices:get(count-1),vertices:get(count-3)
if attrs.cap=='round' then
stroke.createRoundCap(first,a,b,at(1),vertices)
stroke.createRoundCap(last,c,d,at(n-2),vertices)
elseif attrs.cap=='square' then
stroke.createSquareCap(a,b,sub(first,at(1)):normalize():scalarMult(sub(first,a):length()),vertices)
stroke.createSquareCap(c,d,sub(last,at(n-2)):normalize():scalarMult(sub(d,last):length()),vertices)
end
return vertices
end
end
local points, street, chunk, cell, lookup, data = {}, {}, {}, {}, {}, {}
local function record(class, fields) return setmetatable(fields, {__index=class}) end
StreetPoints = {new=function()
    return record(points,{values=ArrayList.new(),minX=0,minY=0,maxX=0,maxY=0})
end}
function points:size() return self.values:size() end
function points:numPoints() return floor(self:size()/2) end
function points:add(x,y)
    self.values:add(f(x))
    if y~=nil then self.values:add(f(y)) end
    return true
end
function points:get(i) return self.values:get(i) end
function points:getX(i) return self:get(2*i) end
function points:getY(i) return self:get(2*i+1) end
function points:invalidateBounds() self.minX=huge end
function points:calculateBoundIfNeeded() if self.minX==huge then self:calculateBounds() end end
function points:calculateBounds()
    self.minX,self.minY,self.maxX,self.maxY=huge,huge,tiny,tiny
    for i=0,self:numPoints()-1 do
        local x,y=self:getX(i),self:getY(i)
        self.minX,self.minY=min(x,self.minX),min(y,self.minY)
        self.maxX,self.maxY=max(x,self.maxX),max(y,self.maxY)
    end
end
for _,suffix in ipairs({"MinX","MinY","MaxX","MaxY"}) do
    local key=suffix:sub(1,1):lower()..suffix:sub(2)
    points["get"..suffix]=function(self) self:calculateBoundIfNeeded() return self[key] end
    street["get"..suffix]=function(self) return self.points["get"..suffix](self.points) end
end
function points:isClockwise()
    local sum,n=0,self:numPoints()
    for i=0,n-1 do
        local j=(i+1)%n
        sum=f(sum+f(f(self:getX(j)-self:getX(i))*f(self:getY(j)+self:getY(i))))
    end
    return sum>0
end
function points:setReverse(dest)
    dest.values:clear()
    for i=self:numPoints()-1,0,-1 do dest:add(self:getX(i),self:getY(i)) end
end
local function project(p,i,ui)
    local x,y=p:getX(i),p:getY(i)
    if not ui then return x,y end
    local view=ui:getAPI()
    return f(view:worldToUIX(x,y)),f(view:worldToUIY(x,y))
end
local function length(x,y)
    return f(math.sqrt(f(f(x*x)+f(y*y))))
end
function points:calculateLength(ui)
    local total=0
    for i=1,self:numPoints()-1 do
        local x,y=project(self,i-1,ui)
        local u,v=project(self,i,ui)
        total=f(total+length(f(u-x),f(v-y)))
    end
    return total
end
WorldMapStreet={new=function(owner,key,p)
    local result=record(street,{width=5,intersections=ArrayList.new(),splitStreets=ArrayList.new()})
    if p then result:init(owner,key,p) end
    return result
end}
function street:init(owner,key,p)
    self.owner,self.untranslatedText,self.points,self.changeCount=owner,key,p,0
    p:calculateBounds()
    self.intersections:clear()
    self.splitStreets:clear()
    return self
end
function street:getOwner() return self.owner end
function street:getPoints() return self.points end
function street:getNumPoints() return self.points:numPoints() end
function street:getPointX(i) return self.points:getX(i) end
function street:getPointY(i) return self.points:getY(i) end
function street:getLength(ui) return self.points:calculateLength(ui) end
function street:getLengthSquared(ui) local n=self:getLength(ui) return f(n*n) end
function street:addPoint(x,y)
    self.points:add(x,y)
    self.points:invalidateBounds()
end
function street:insertPoint(i,x,y)
    self.points.values:add(2*i,f(x))
    self.points.values:add(2*i+1,f(y))
    self.points:invalidateBounds()
end
function street:removePoint(i)
    self.points.values:remove(2*i)
    self.points.values:remove(2*i)
    self.points:invalidateBounds()
end
function street:setPoint(i,x,y)
    self.points.values:set(2*i,f(x))
    self.points.values:set(2*i+1,f(y))
    self.points:invalidateBounds()
end
function street:reverseDirection()
    local a=self.points.values
    for i=0,floor(a:size()/2)-1 do
        local j=a:size()-1-i
        local x=a:get(j)
        a:set(j,a:get(i))
        a:set(i,x)
    end
end
function street:setWidth(v) self.width=v end
function street:getWidth() return self.width end
function street:splitAtOccludedIntersections(split)
local source={}
for i=0,self.points:size()-1 do source[i+1]=self.points:get(i) end
local function push(path)
split:add(0,WorldMapStreet.new(self.owner,self:getUntranslatedText(),path))
end
for i=self.intersections:size()-1,0,-1 do
local edge=self.intersections:get(i)
local other=edge.street:getMatchingIntersection(edge.street,edge.worldX,edge.worldY)
if other and other.renderedLabelOver then
local path=StreetPoints.new()
path:add(edge.worldX,edge.worldY)
local first=(edge.segment+1)*2+1
for j=first,#source do path:add(source[j]) end
push(path)
for j=#source,first,-1 do source[j]=nil end
source[first],source[first+1]=edge.worldX,edge.worldY
end
end
if #source>0 and not split:isEmpty() then
local path=StreetPoints.new()
for _,value in ipairs(source) do path:add(value) end
push(path)
end
end
function street:createPolygon(out)
out:clear()
if self:getNumPoints()<2 or self:getNumPoints()>384 then return end
local contour=api.zoneOutline({points=self.points,polylineWidth=self.width},0)
if contour then for _,v in ipairs(contour) do out:add(v) end end
end
function street:isClockwise(ring)
-- The street stream compares the same point on both sides of each
-- term. Other geometry types use their own winding conventions.
local sum,count=0,floor(ring:size()/2)
for i=0,count-1 do
local j=i%count
local dx=f(ring:get(2*j)-ring:get(2*i))
local sy=f(ring:get(2*j+1)+ring:get(2*i+1))
sum=f(sum+f(dx*sy))
end
return sum>0
end
function street:triangulate(ring,out)
out:clear()
local count=ring:size()
if count<6 or count%2~=0 or count>768 then return end
local values,reverse={},self:isClockwise(ring)
for i=0,count-2,2 do
local pos=reverse and count-2-i or i
values[i+1],values[i+2]=ring:get(pos),ring:get(pos+1)
end
local vertices=api.triangulateOutline(values)
if vertices then for _,coord in ipairs(vertices) do out:add(f(coord)) end end
end
function street:createHighlightPolygons(polygon,triangles)
local staged=ArrayList.new()
for i=0,self.splitStreets:size()-1 do
local road=self.splitStreets:get(i)
road:createPolygon(polygon)
road:triangulate(polygon,staged)
for j=0,staged:size()-1 do triangles:add(staged:get(j)) end
end
end
function street:isOnScreen(ui)
local view=ui:getAPI()
local lowX,lowY,highX,highY=math.huge,math.huge,-math.huge,-math.huge
for _,x in ipairs({self:getMinX(),self:getMaxX()}) do
for _,y in ipairs({self:getMinY(),self:getMaxY()}) do
local u,v=view:worldToUIX(x,y),view:worldToUIY(x,y)
lowX,lowY,highX,highY=min(lowX,u),min(lowY,v),max(highX,u),max(highY,v)
end
end
return lowX<ui:getWidth() and highX>0 and lowY<ui:getHeight() and highY>0
end
function street:getTranslatedText() return getText(self:getUntranslatedText()) end
function street:getUntranslatedText() return self.untranslatedText end
function street:setUntranslatedText(key)
    self.untranslatedText=key and key:find("%S") and key or ""
end
function street:getIntersections() return self.intersections end
function street:createCopy(owner)
    local p=StreetPoints.new()
    p.values:addAll(self.points.values)
    local copy=WorldMapStreet.new(owner,self.untranslatedText,p)
    copy:setWidth(self.width)
    return copy
end
local function lerp(x,y,t) return f(x+f(f(y-x)*t)) end
function street:getPointOn(ui,t,out)
    out.x,out.y,out.worldX,out.worldY,out.segment=0,0,0,0,-1
    local total=self:getLength(ui)
    if total<=0 then return false end
    local target,offset=f(total*max(0,min(1,f(t)))),0
    for i=0,self:getNumPoints()-2 do
        local x,y=project(self.points,i,ui)
        local u,v=project(self.points,i+1,ui)
        local span=length(f(u-x),f(v-y))
        if f(offset+span)>=target then
            local part=f(target-offset)
            local ratio=f(part/span)
            out.x,out.y=lerp(x,u,ratio),lerp(y,v,ratio)
            out.worldX=lerp(self:getPointX(i),self:getPointX(i+1),ratio)
            out.worldY=lerp(self:getPointY(i),self:getPointY(i+1),ratio)
            out.segment,out.distFromSegmentStart,out.distanceFromStart=i,part,target
            return true
        end
        offset=f(offset+span)
    end
    return false
end
function street:getClosestPointOn(ui,x,y,out)
    if out==nil then ui,x,y,out=nil,ui,x,y end
    local best,offset=math.huge,0
    for i=0,self:getNumPoints()-2 do
        local a,b=project(self.points,i,ui)
        local u,v=project(self.points,i+1,ui)
        local dx,dy=u-a,v-b
        local hit={}
        local d=PZMath.closestPointOnLineSegment(a,b,u,v,x,y,0,hit)
        local px,py=hit.x,hit.y
        if d<best then
            best=d
            px,py=f(px),f(py)
            out.x,out.y=px,py
            if ui then
                out.x,out.y=ui:getAPI():uiToWorldX(px,py),ui:getAPI():uiToWorldY(px,py)
            end
            out.distSq,out.index=f(d),i
            out.distanceFromStart=f(offset+length(f(px-a),f(py-b)))
        end
        offset=f(offset+length(f(dx),f(dy)))
    end
    return out.distSq
end
function street:pickPoint(ui,x,y)
    local best,index=100,-1
    for i=0,self:getNumPoints()-1 do
        local a,b=project(self.points,i,ui)
        local d=f(f((x-a)^2)+f((y-b)^2))
        if d<best then best,index=d,i end
    end
    return index
end
function street:getAddPointLocation(ui,x,y,out)
    if self:getClosestPointOn(ui,x,y,out)>=100 then return nil end
    out.x,out.y=floor(out.x*2+0.5)/2,floor(out.y*2+0.5)/2
    return out
end
local function clip(a,d,low,high,start,stop)
    if d==0 then
        if a<low or a>high then return 1,0 end
        return start,stop
    end
    local u,v=(low-a)/d,(high-a)/d
    return max(start,min(u,v)),min(stop,max(u,v))
end
local function intersects(s,l,t,r,b)
    for i=1,s:getNumPoints()-1 do
        local x,y=s:getPointX(i-1),s:getPointY(i-1)
        local u,v=clip(x,s:getPointX(i)-x,l,r,0,1)
        if u<=v then
            u,v=clip(y,s:getPointY(i)-y,t,b,u,v)
            if u<=v then return true end
        end
    end
    return false
end
local function trunc(n) return n<0 and math.ceil(n) or floor(n) end
function chunk:indexOf(s) return self.streets:indexOf(s) end
function chunk:contains(s) return self:indexOf(s)>=0 end
function chunk:addStreet(s)
    if not self:contains(s) then self.streets:add(s) self.streetCount=self.streetCount+1 end
end
function chunk:removeStreet(s)
    if self.streets:remove(s) then self.streetCount=self.streetCount-1 end
end
function chunk:Dispose() self.streets:clear() self.streetCount=0 end
function cell:getChunk(x,y) return self.chunks[x+10*y] end
function cell:createChunk(x,y)
    local c=record(chunk,{streets=ArrayList.new(),streetCount=0})
    self.chunks[x+10*y]=c
    return c
end
function cell:getOrCreateChunk(x,y) return self:getChunk(x,y) or self:createChunk(x,y) end
function cell:addStreet(s)
    local ox,oy=self.cellX*200,self.cellY*200
    local left,top=floor(s:getMinX()-ox),floor(s:getMinY()-oy)
    local right,bottom=floor(s:getMaxX()-ox),floor(s:getMaxY()-oy)
    for y=max(0,trunc(top/20)),min(9,trunc(bottom/20)) do
        for x=max(0,trunc(left/20)),min(9,trunc(right/20)) do
            local l,t=ox+x*20,oy+y*20
            if intersects(s,l,t,l+20,t+20) then self:getOrCreateChunk(x,y):addStreet(s) end
        end
    end
end
function cell:removeStreet(s)
    for _,c in pairs(self.chunks) do c:removeStreet(s) end
end
function cell:getStreetsOverlapping(l,t,r,b,out)
    for y=max(0,trunc(t/20)),min(9,trunc(b/20)) do
        for x=max(0,trunc(l/20)),min(9,trunc(r/20)) do
            local list=self:getChunk(x,y)
            if list then
                for i=0,list.streetCount-1 do out:add(list.streets:get(i)) end
            end
        end
    end
end
function cell:Dispose()
    for _,c in pairs(self.chunks) do c:Dispose() end
    self.chunks={}
end
StreetLookup={new=function() return record(lookup,{cells={}}) end, streetIntersects=intersects}
function lookup:getCellKey(x,y) return cellKey(x,y) end
function lookup:getCell(x,y) return self.cells[self:getCellKey(x,y)] end
function lookup:createCell(x,y)
    local c=record(cell,{cellX=x,cellY=y,chunks={}})
    self.cells[self:getCellKey(x,y)]=c
    return c
end
function lookup:getOrCreateCell(x,y) return self:getCell(x,y) or self:createCell(x,y) end
local function indexStreet(self,s,adding)
    for y=floor(f(s:getMinY()/200)),floor(f(s:getMaxY()/200)) do
        for x=floor(f(s:getMinX()/200)),floor(f(s:getMaxX()/200)) do
            if adding then
                if intersects(s,x*200,y*200,x*200+200,y*200+200) then self:getOrCreateCell(x,y):addStreet(s) end
            else
                local c=self:getCell(x,y)
                if c then c:removeStreet(s) end
            end
        end
    end
end
function lookup:addStreet(s) indexStreet(self,s,true) end
function lookup:addStreets(all)
    for i=0,all:size()-1 do self:addStreet(all:get(i)) end
end
function lookup:removeStreet(s) indexStreet(self,s,false) end
function lookup:getStreetsOverlapping(l,t,r,b,out)
    for y=trunc(t/200),trunc(b/200) do
        for x=trunc(l/200),trunc(r/200) do
            local c=self:getCell(x,y)
            if c then c:getStreetsOverlapping(l-x*200,t-y*200,r-x*200,b-y*200,out) end
        end
    end
end
function lookup:Dispose()
    for _,c in pairs(self.cells) do c:Dispose() end
    self.cells={}
end
WorldMapStreets={new=function(relative,absolute)
    return record(data,{relative=relative,absolute=absolute,dirty=false,changeCount=0,
        lookup=StreetLookup.new(),streets=ArrayList.new(),listeners=ArrayList.new()})
end}
function getStreets(collection) return collection:getStreets() end
function data:getRelativeFileName() return self.relative end
function data:getAbsoluteFileName() return self.absolute end
function data:getLookup() return self.lookup end
function data:getStreets() return self.streets end
function data:getStreetCount() return self.streets:size() end
function data:getStreetByIndex(i) return self.streets:get(i) end
function data:setDirty(b) self.dirty=b end
function data:isDirty() return self.dirty end
function data:indexOf(s) return self.streets:indexOf(s) end
function data:addListener(value)
    if not self.listeners:contains(value) then self.listeners:add(value) end
end
function data:removeListener(value) self.listeners:remove(value) end
local function emit(self,method,s)
    for i=0,self.listeners:size()-1 do
        local listener=self.listeners:get(i)
        if listener[method] then listener[method](listener,s) end
    end
end
function data:addStreet(s)
    if self.streets:contains(s) then return end
    self.streets:add(s)
    self.lookup:addStreet(s)
    self.changeCount=self.changeCount+1
    emit(self,"onAdd",s)
end
function data:removeStreet(s)
    emit(self,"onBeforeRemove",s)
    self.streets:remove(s)
    self.lookup:removeStreet(s)
    self.changeCount=self.changeCount+1
    emit(self,"onAfterRemove",s)
end
function data:onBeforeModifyStreet(s)
    self.lookup:removeStreet(s)
    self.changeCount=self.changeCount+1
    emit(self,"onBeforeModifyStreet",s)
end
function data:onAfterModifyStreet(s)
    self.lookup:addStreet(s)
    self.changeCount=self.changeCount+1
    emit(self,"onAfterModifyStreet",s)
end
function data:splitStreet(s,index)
    if self:indexOf(s)<0 or index<=0 or index>=s:getNumPoints() then return nil end
    local p=StreetPoints.new()
    for i=index,s:getNumPoints()-1 do p:add(s:getPointX(i),s:getPointY(i)) end
    self:onBeforeModifyStreet(s)
    while index+1<s:getNumPoints() do s:removePoint(index+1) end
    self:onAfterModifyStreet(s)
    local nextStreet=WorldMapStreet.new(self,s:getUntranslatedText(),p)
    nextStreet:setWidth(s:getWidth())
    self.streets:add(self:indexOf(s)+1,nextStreet)
    self.lookup:addStreet(nextStreet)
    emit(self,"onAdd",nextStreet)
    return nextStreet
end
function data:clear()
    self.lookup:Dispose()
    self.streets:clear()
    self.dirty=false
end
function data:getStreetsOverlapping(ui,x1,y1,x2,y2,out)
    out:clear()
    local view=ui:getAPI()
    if view:getZoomF()<13 then return end
    local l,t,r,b=huge,huge,-huge,-huge
    for _,x in ipairs({x1,x2}) do
        for _,y in ipairs({y1,y2}) do
            local a,d=view:uiToWorldX(x,y),view:uiToWorldY(x,y)
            l,t,r,b=min(l,a),min(t,d),max(r,a),max(b,d)
        end
    end
    self.lookup:getStreetsOverlapping(floor(l),floor(t),math.ceil(r),math.ceil(b),out)
end
function data:canPickStreet(ui,x,y)
    local view=ui:getAPI()
    local renderer=view:getRenderer()
    local bounds=renderer:getVisited()
    return bounds==nil or not renderer:getBoolean("HideUnvisited")
        or bounds:isKnown(floor(view:uiToWorldX(x,y)),floor(view:uiToWorldY(x,y)))
end
function data:pickStreet(ui,x,y,dist)
    local hits=HashSet.new()
    self:getStreetsOverlapping(ui,x-dist,y-dist,x+dist,y+dist,hits)
    local best,result=huge,nil
    local it=hits:iterator()
    while it:hasNext() do
        local s=it:next()
        local d=s:getClosestPointOn(ui,x,y,{distSq=huge})
        local r=max(10,s:getWidth()*ui:getAPI():getWorldScale()/2)
        if d<best and d<r*r then best,result=d,s end
    end
    return result
end
local edit,editor,view,handle={},{},{},{}
EditStreetV1={new=function() return record(edit,{}) end}
WorldMapStreetV1={new=function() return record(handle,{}) end}
function edit:init(owner,s)
    self.owner,self.street=owner,s
    return self
end
handle.init=edit.init
function handle:getTranslatedText() return self.street:getTranslatedText() end
for _,name in ipairs({"getNumPoints","getPointX","getPointY","getTranslatedText","getWidth","setWidth","reverseDirection"}) do
    edit[name]=function(self,...) return self.street[name](self.street,...) end
end
local function modify(object,name,...)
    local group,s=object.owner:getStreetData(),object.street
    group:onBeforeModifyStreet(s)
    s[name](s,...)
    group:onAfterModifyStreet(s)
end
for _,name in ipairs({"addPoint","removePoint","setPoint","setUntranslatedText"}) do
    edit[name]=function(self,...) modify(self,name,...) end
end
function edit:insertPoint(x,y)
    local ui=self.owner:getUI()
    local api,p=ui:getAPI(),{index=0}
    self.street:getClosestPointOn(ui,api:worldToUIX(x,y),api:worldToUIY(x,y),p)
    modify(self,"insertPoint",p.index+1,x,y)
end
function edit:pickPoint(x,y) return self.street:pickPoint(self.owner:getUI(),x,y) end
function edit:getAddPointLocation(x,y,closest)
    local p=self.street:getAddPointLocation(self.owner:getUI(),x,y,{distSq=huge})
    if p then return closest:set(p.x,p.y) end
end
EditStreetsV1={new=function(ui)
    assert(ui~=nil,"street editor requires a map")
    return record(editor,{ui=ui,streets=ArrayList.new()})
end}
function editor:getUI() return self.ui end
function editor:getStreetData() return self.group end
function editor:clear() self.streets:clear() end
function editor:init()
    for i=0,self.group:getStreetCount()-1 do
        self.streets:add(EditStreetV1.new():init(self,self.group:getStreetByIndex(i)))
    end
end
function editor:reinit() self:clear() self:init() end
function editor:setStreetData(relative)
    local group=self.ui:getWorldMap():getStreetDataByRelativeFileName(relative)
    if group==self.group then return end
    if self.group then self.group:removeListener(self) end
    self:clear()
    self.group=group
    if group then group:addListener(self) self:reinit() end
end
function editor:getStreetCount() return self.streets:size() end
function editor:getStreetByIndex(i) return self.streets:get(i) end
function editor:findStreet(s)
    if s then
        for i=0,self:getStreetCount()-1 do
            local row=self.streets:get(i)
            if row.street==s then return row end
        end
    end
end
function editor:onAdd(s)
    if not self:findStreet(s) then
        self.streets:add(self.group:indexOf(s),EditStreetV1.new():init(self,s))
    end
end
function editor:onBeforeRemove(s)
    local row=self:findStreet(s)
    if row then self.streets:remove(row) end
end
function editor:canPickStreet(x,y) return self.group:canPickStreet(self.ui,x,y) end
function editor:pickStreet(x,y)
    return self:findStreet(self.group:pickStreet(self.ui,x,y,20,self.ui:isMapEditor()))
end
function editor:createEditorStreet()
    local s=WorldMapStreet.new(self.group,"Street",StreetPoints.new())
    self.active=EditStreetV1.new():init(self,s)
    return self.active
end
function editor:forgetEditorStreet() self.active=nil end
function editor:freeEditorStreet(row)
    if self.active==row and row then
        self.group:getLookup():removeStreet(row.street)
        self.active=nil
    end
end
function editor:addStreet(row)
    assert(row,"street is required")
    if row==self.active then self.active=nil end
    if not self.streets:contains(row) then
        self.streets:add(row)
        self.group:addStreet(row.street)
    end
end
function editor:removeStreet(row)
    if self.streets:contains(row) then self.group:removeStreet(row.street) end
end
function editor:splitStreet(row,i)
    return self:findStreet(self.group:splitStreet(row.street,i))
end
function editor:setMouseOverStreet(row,x,y)
    local api=self.ui:getAPI():getStreetsAPI()
    api:setMouseOverStreet(api:getStreetV1(row.street),x,y)
end
WorldMapStreetsV1={new=function(ui)
    return record(view,{ui=ui,map=ui:getWorldMap(),editor=EditStreetsV1.new(ui),cache={},x=0,y=0})
end}
for _,name in ipairs({"addStreetData","getStreetDataCount","getStreetDataByIndex","getStreetDataByRelativeFileName","clearStreetData"}) do
    view[name]=function(self,...) return self.map[name](self.map,...) end
end
function view:getStreetV1(s)
    if not s then return nil end
    if not self.cache[s] then self.cache[s]=WorldMapStreetV1.new():init(self,s) end
    return self.cache[s]
end
function view:getEditorAPI() return self.editor end
function view:setMouseOverStreet(row,x,y)
    self.hover,self.x,self.y=row and row.street,f(x),f(y)
end
function view:getMouseOverStreet() return self.hover end
function view:getMouseOverStreetWorldX() return self.x end
function view:getMouseOverStreetWorldY() return self.y end
function view:canPickStreet(x,y) return data.canPickStreet(nil,self.ui,x,y) end
function view:pickStreet(x,y)
    return self:getStreetV1(self.map.combinedStreets:pickStreet(self.ui,x,y,20,self.ui:isMapEditor()))
end
local intersection={}
Intersection={new=function()
    return record(intersection,{worldX=0,worldY=0,segment=0,distanceFromStart=0,renderedLabelOver=false})
end}
function intersection:getDistanceFromStart(ui,owner)
    local total=0
    local x,y=project(owner.points,0,ui)
    for i=1,self.segment do
        local a,b=project(owner.points,i,ui)
        total=f(total+length(f(a-x),f(b-y)))
        x,y=a,b
    end
    local u,v=self.worldX,self.worldY
    if ui then u,v=ui:getAPI():worldToUIX(u,v),ui:getAPI():worldToUIY(u,v) end
    return f(total+length(f(u-x),f(v-y)))
end
function street:resetIntersectionRenderFlag()
    for i=0,self.intersections:size()-1 do self.intersections:get(i).renderedLabelOver=false end
end
function street:setIntersectionRenderFlag(ui,left,right)
    local changed=false
    for i=0,self.intersections:size()-1 do
        local p=self.intersections:get(i)
        local distance=p:getDistanceFromStart(ui,self)
        if distance>=left-10 and distance<=right+10 then p.renderedLabelOver,changed=true,true end
    end
    return changed
end
function street:getDistanceAlongOriginalStreet(ui,t,original)
    local p,out={},{}
    self:getPointOn(ui,t,p)
    original:getClosestPointOn(ui,p.x,p.y,out)
    return out.distanceFromStart
end
function street:getMatchingIntersection(other,x,y)
    for i=0,self.intersections:size()-1 do
        local p=self.intersections:get(i)
        if (not other or p.street==other) and PZMath.equal(p.worldX,x,0.01) and PZMath.equal(p.worldY,y) then return p end
    end
end
function street:calculateIntersections(other)
    local v,distance={},0
    for i=0,self:getNumPoints()-2 do
        local x,y,u,w=self:getPointX(i),self:getPointY(i),self:getPointX(i+1),self:getPointY(i+1)
        for j=0,other:getNumPoints()-2 do
            if PZMath.intersectLineSegments(x,y,u,w,other:getPointX(j),other:getPointY(j),
                    other:getPointX(j+1),other:getPointY(j+1),v) and not self:getMatchingIntersection(other,v.x,v.y) then
                local p=Intersection.new()
                p.street,p.worldX,p.worldY,p.segment=other,v.x,v.y,i
                p.distanceFromStart=f(distance+length(f(v.x-x),f(v.y-y)))
                self.intersections:add(p)
            end
        end
        distance=f(distance+length(f(u-x),f(w-y)))
    end
end
function data:calculateIntersections(s,group,count,seen)
    if group then
        for i=0,count-1 do
            local other=group:get(i)
            if other~=s and not seen:contains(other) then
                seen:add(other)
                s:calculateIntersections(other)
            end
        end
        return
    end
    s.intersections:clear()
    local done=HashSet.new()
    for y=floor(s:getMinY()/200),floor(s:getMaxY()/200) do
        for x=floor(s:getMinX()/200),floor(s:getMaxX()/200) do
            local c=self.lookup:getCell(x,y)
            if c then
                for j=0,99 do
                    local bucket=c.chunks[j]
                    if bucket and bucket:contains(s) then
                        self:calculateIntersections(s,bucket.streets,bucket.streetCount,done)
                    end
                end
            end
        end
    end
    s.intersections:sort(function(a,b)
        if a.distanceFromStart==b.distanceFromStart then return 0 end
        return a.distanceFromStart<b.distanceFromStart and -1 or 1
    end)
end
function data:initConnectedStreets(s,i)
    if s:getNumPoints()==0 then return end
    if not i then
        s.connectedToStart=self:initConnectedStreets(s,0)
        s.connectedToEnd=self:initConnectedStreets(s,s:getNumPoints()-1)
        return
    end
    local x,y=s:getPointX(i),s:getPointY(i)
    local nearby=HashSet.new()
    self.lookup:getStreetsOverlapping(floor(x-1),floor(y-1),floor(x+1),floor(y+1),nearby)
    local iter=nearby:iterator()
    while iter:hasNext() do
        local other=iter:next()
        if other~=s and other.untranslatedText==s.untranslatedText then
            local p={}
            other:getClosestPointOn(x,y,p)
            if p.distSq and p.distSq<4 then return other end
        end
    end
end
function data:getConnectedStreets(s,seen,out)
    if not out then out,seen=seen,HashSet.new() out:clear() end
    local pending={s}
    while #pending>0 do
        local current=table.remove(pending)
        if not seen:contains(current) then
            seen:add(current)
            out:add(current)
            if current.connectedToStart then pending[#pending+1]=current.connectedToStart end
            if current.connectedToEnd then pending[#pending+1]=current.connectedToEnd end
            for i=0,current.intersections:size()-1 do
                local ix=current.intersections:get(i)
                if ix.street.untranslatedText==current.untranslatedText and (ix.segment==0
                        or ix.segment==current:getNumPoints()-2) then pending[#pending+1]=ix.street end
            end
        end
    end
end
function data:initObscuredCells()
    self.obscuredCells=ArrayList.new()
    local groups=IsoLot and IsoLot.MapFiles
    if not groups or not self.absolute then return end
    for i=0,groups:size()-1 do
        local files=groups:get(i)
        local dir=files.mapDirectoryAbsolutePath
        if dir and self.absolute:sub(1,#dir)==dir and files.bgHasCell300 then
            for y=files.minCell300Y,files.maxCell300Y do
                for x=files.minCell300X,files.maxCell300X do
                    if files:hasCell300(x,y) then
                        for j=0,min(files.priority,groups:size())-1 do
                            if groups:get(j):hasCell300(x,y) then
                                self.obscuredCells:add(x)
                                self.obscuredCells:add(y)
                                break
                            end
                        end
                    end
                end
            end
            break
        end
    end
end
-- Clip a segment against obscured 300-square lot cells. Subtract the
-- covered intervals before stitching adjacent visible pieces.
local function clip(x,y,dx,dy,left,top)
    local a,b=0,1
    local function axis(start,delta,edge)
        if delta==0 then return start>=edge and start<=edge+300 end
        local lo,hi=(edge-start)/delta,(edge+300-start)/delta
        a,b=max(a,min(lo,hi)),min(b,max(lo,hi))
        return a<b
    end
    if axis(x,dx,left) and axis(y,dy,top) then return {a,b} end
end
function street:clipToObscuredCells()
    self.splitStreets:clear()
    local hidden=self.owner and self.owner.obscuredCells
    local p
    local function finish()
        if p and p:numPoints()>=2 then
            local split=WorldMapStreet.new(self.owner,self:getTranslatedText(),p)
            split:setWidth(self.width)
            self.splitStreets:add(split)
        end
        p=nil
    end
    local reverse=self.points:isClockwise()
    local count=self:getNumPoints()
    for i=0,count-2 do
        local a,b=i,i+1
        if reverse then a,b=count-1-i,count-2-i end
        local x,y=self:getPointX(a),self:getPointY(a)
        local dx,dy=self:getPointX(b)-x,self:getPointY(b)-y
        local blocks={}
        if hidden then
            for j=0,hidden:size()-2,2 do
                local interval=clip(x,y,dx,dy,hidden:get(j)*300,hidden:get(j+1)*300)
                if interval then blocks[#blocks+1]=interval end
            end
        end
        table.sort(blocks,function(u,v) return u[1]<v[1] end)
        local from=0
        local function append(to)
            if to<=from then return end
            if not p then p=StreetPoints.new() p:add(x+dx*from,y+dy*from) end
            p:add(x+dx*to,y+dy*to)
        end
        for _,block in ipairs(blocks) do
            append(block[1])
            finish()
            from=max(from,block[2])
        end
        append(1)
    end
    finish()
end
function data:checkForEdits()
    local changed=false
    for i=0,self.streets:size()-1 do
        local s=self.streets:get(i)
        if s.changeCount~=self.changeCount then
            s.changeCount=self.changeCount
            s:clipToObscuredCells()
            self:calculateIntersections(s)
            self:initConnectedStreets(s)
            changed=true
        end
    end
    return changed
end
function data:combine(other)
    other:checkForEdits()
    for i=0,other:getStreetCount()-1 do
        local list=other:getStreetByIndex(i).splitStreets
        for j=0,list:size()-1 do self:addStreet(list:get(j):createCopy(self)) end
    end
end
do
    -- Logical map assets stay in this VM. Street edits never write to a
    -- content directory or open a script-supplied host path.
    local files,relative={}, {}
    local xml={}
    WorldMapStreetsXML={new=function() return record(xml,{point={x=0,y=0}}) end}
    function xml:write(key,collection)
        local document=PZXmlUtil.createNewDocument()
        local root=document:appendChild(document:createElement('streets'))
        root:setAttribute('version','1')
        for i=0,collection:getStreetCount()-1 do
            local s=collection:getStreetByIndex(i)
            local entry=root:appendChild(document:createElement('street'))
            entry:setAttribute('name',s:getTranslatedText())
            entry:setAttribute('width',tostring(s:getWidth()))
            local path=entry:appendChild(document:createElement('points'))
            for j=0,s:getNumPoints()-1 do
                local point=path:appendChild(document:createElement('point'))
                point:setAttribute('x',string.format('%.1f',s:getPointX(j)))
                point:setAttribute('y',string.format('%.1f',s:getPointY(j)))
            end
        end
        PZXmlUtil.write(document,key)
    end
    function xml:parsePoint(node,p)
        p.x,p.y=f(tonumber(node.x) or 0),f(tonumber(node.y) or 0)
        return p
    end
    function xml:parsePoints(node,path)
        for _,point in ipairs(node) do
            if point.tag:lower()=='point' then
                local v=self:parsePoint(point,self.point)
                path:add(v.x,v.y)
            end
        end
    end
    function xml:parseStreet(node)
        local path=StreetPoints.new()
        for _,entry in ipairs(node) do if entry.tag=='points' then self:parsePoints(entry,path) end end
        assert(node.name and node.name:find('%S') and path:numPoints()>0,'missing street name or points')
        local s=WorldMapStreet.new(self.streets,node.name,path)
        local n=tonumber(node.width)
        s:setWidth(n and n%1==0 and n>=-2147483648 and n<=2147483647 and n or 5)
        return s
    end
    function xml:parseWorld(root)
        assert(tonumber(root.version)==1,'invalid street document version')
        local pending={}
        for _,node in ipairs(root) do
            assert(node.tag=='street','unexpected street document element')
            pending[#pending+1]=self:parseStreet(node)
        end
        for _,s in ipairs(pending) do self.streets:addStreet(s) end
    end
    function xml:read(key,collection)
        local root
        if type(key)=='string' and key:find('^%s*<') then root=WorldMapXML.parseDocument(key)
        elseif PZXmlUtil.hasDocument(key) then root=PZXmlUtil.readMap(key) end
        if not root or root.tag~='streets' then return false end
        self.streets=collection
        self:parseWorld(root)
        return true
    end
    function data:read(key) return WorldMapStreetsXML.new():read(key,self) end
    function WorldMapStreets.getOrCreateData(name,key)
        key=key or name
        local result=files[key]
        if not result then
            result=WorldMapStreets.new(name,key)
            result:initObscuredCells()
            if key:find('^%s*<') or PZXmlUtil.hasDocument(key) then result:read(key) end
            files[key]=result
        end
        relative[name]=result
        return result
    end
    function WorldMapStreets.findRelative(name)
        if relative[name] then return relative[name] end
        if PZXmlUtil.hasDocument(name) then return WorldMapStreets.getOrCreateData(name,name) end
    end
end
function street:registerNavZone2(x,y,w,h)
    assert(w<=2147483647 and h<=2147483647 and w>=0 and h>=0,'invalid navigation zone extent')
    local world=getWorld()
    local nx,ny=max(1,math.ceil(w/512)),max(1,math.ceil(h/512))
    assert(nx*ny<=65536,'too many navigation segments')
    for i=0,nx-1 do for j=0,ny-1 do
        world:registerZone('','Nav',x+i*512,y+j*512,0,min(w-i*512,512),min(h-j*512,512))
    end end
end
function street:registerNavZone(x,y,u,v)
    local width=self:getWidth()
    local left=x==u and x-trunc(width/2) or min(x,u)
    local top=y==v and y-trunc(width/2) or min(y,v)
    self:registerNavZone2(left,top,y==v and math.abs(u-x) or width,x==u and math.abs(v-y) or width)
end
function street:registerNavZonePolyline(path)
    if path:size()>0 then
        getWorld():getMetaGrid():registerGeometryZone('','Nav',0,ZoneGeometryType.Polyline,path,nil,self:getWidth())
    end
end
function street:registerNavZones()
    local name=self:getUntranslatedText():lower()
    if name:find('railroad',1,true) or name:find('branch line',1,true) then return end
    local path=ArrayList.new()
    for i=0,self:getNumPoints()-2 do
        local a,b=trunc(self:getPointX(i)),trunc(self:getPointY(i))
        local x,y=trunc(self:getPointX(i+1)),trunc(self:getPointY(i+1))
        if a~=x and b~=y then
            if path:size()>0 and (math.abs(x-path:get(0))>512 or math.abs(y-path:get(1))>512) then
                self:registerNavZonePolyline(path)
            end
            path:add(a) path:add(b) path:add(x) path:add(y)
        else
            self:registerNavZonePolyline(path)
            self:registerNavZone(a,b,x,y)
        end
    end
    self:registerNavZonePolyline(path)
end
function data:registerNavZones()
    for i=0,self.streets:size()-1 do self.streets:get(i):registerNavZones() end
end
"#;
