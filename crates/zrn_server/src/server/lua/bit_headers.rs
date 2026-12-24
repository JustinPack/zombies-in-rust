//! Fixed-width signed masks for inventory and component save streams.
//! Use the long-value codec for masks outside Lua's exact integer range.
use super::{ChunkMode, Lua, Table, bad};
use super::entity_arrays::{long, long_value};
use crate::server::climate;

fn mask(lua:&Lua, (op,width,input,flag,bound):(u8,u8,mlua::Value,mlua::Value,mlua::Value))
    -> mlua::Result<mlua::Value>
{
    if !matches!(width, 1 | 2 | 4 | 8) { return Err(bad()); }
    let bits=u32::from(width)*8;
    let value=long(input)?;
    let sign=64-bits;
    if (value << sign) >> sign != value { return Err(bad()); }
    if op==6 {
        use std::fmt::Write;
        let mut out=String::new();
        if value==0 {
            out.push_str("No bits saved, 0x0.");
        } else {
            write!(out,"Bits({}):",bits-1).map_err(|_| bad())?;
            for n in 1..bits {
                write!(out," [{n}]{}",(value >> (n-1)) & 1).map_err(|_| bad())?;
            }
        }
        return Ok(mlua::Value::String(lua.create_string(out)?));
    }
    let flags=long(flag)?;
    if op==5 { return Ok(mlua::Value::Boolean(flags==value)); }
    let max=if matches!(bound,mlua::Value::Nil) {1i64 << (bits-2)} else {long(bound)?};
    if flags<0 || flags>max { return Err(mlua::Error::runtime("mask exceeds flag range")); }
    match op {
        0=>long_value(lua,value|flags),
        1=>long_value(lua,value & !flags),
        2=>Ok(mlua::Value::Boolean(value & flags == flags)),
        3=>Ok(mlua::Value::Boolean(value & flags != 0)),
        4=>Ok(mlua::Value::Boolean(value & flags == 0)),
        _=>Err(bad()),
    }
}

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let constants=lua.create_table()?;
    for i in 1..=63 {
        constants.raw_set(format!("BIT_{i}"),long_value(lua,1i64 << (i-1))?)?;
    }
    let pack=lua.create_function(|_,(v,debug):(f32,bool)| {
        if debug && (v<0. || v>1.) { return Err(bad()); }
        Ok(climate::pack_erosion_unit(v))
    })?;
    let unpack=lua.create_function(|_,v:i8| Ok(climate::unpack_erosion_unit(v)))?;
    lua.load(HEADERS).set_mode(ChunkMode::Text)
        .call::<()>((api.clone(),constants,lua.create_function(mask)?,pack,unpack))
}

const HEADERS: &str = r#"
local api,bits,mask,pack,unpackUnit=...
local function variants(names)
    local tokens,byName={},{}
    local meta={__tostring=function(self) return self:name() end,__metatable=false}
    for i,name in ipairs(names) do
        local t=setmetatable({name=function() return name end,ordinal=function() return i-1 end},meta)
        tokens[i],byName[name]=t,t
    end
    function byName.values() return {unpack(tokens)} end
    function byName.valueOf(name)
        local token=byName[name]
        assert(type(token)=='table','unknown enum value')
        return token
    end
    return byName
end
local compare=variants({'ContainsAll','HasEither','NotHas'})
local sizes=variants({'Byte','Short','Integer','Long'})
local lengths={[sizes.Byte]=1,[sizes.Short]=2,[sizes.Integer]=4,[sizes.Long]=8}
local operations={[compare.ContainsAll]=2,[compare.HasEither]=3,[compare.NotHas]=4}
local function width(size,n)
    if size then
        local w=lengths[size] or size
        assert(w==1 or w==2 or w==4 or w==8,'invalid mask width')
        return w
    end
    if type(n)=='string' or n>2147483647 or n< -2147483648 then return 8 end
    return 4
end
Bits=bits
bits.BIT_0,bits.ENABLED,bits.CompareOption=0,true,compare
bits.BIT_BYTE_MAX,bits.BIT_SHORT_MAX=bits.BIT_7,bits.BIT_15
bits.BIT_INT_MAX,bits.BIT_LONG_MAX=bits.BIT_31,bits.BIT_63
function bits.packFloatUnitToByte(n) return pack(n,Core~=nil and Core.debug==true) end
bits.unpackByteToFloatUnit=unpackUnit
for i,key in ipairs({'addFlags','removeFlags','hasFlags','hasEitherFlags','notHasFlags'}) do
    bits[key]=function(n,f,size) return mask(i-1,width(size,n),n,f) end
end
function bits.checkFlags(n,flags,limit,option)
    return mask(assert(operations[option]),8,n,flags,limit)
end
function bits.getLen(n,size) return width(size,n) end
function bits.getBitsString(n,size) return mask(6,width(size,n),n) end

BitHeader={HeaderSize=sizes}
local pool,open={},{}
setmetatable(open,{__mode='k'})
local methods={}
local metatable={__index=methods,__metatable=false}
local function state(h) return assert(open[h],'inactive bit header') end
local function writer(h)
    local s=state(h)
    assert(s.write,'read-only header')
    return s
end
local function allocate(size,buffer,write,delay)
    local len=lengths[size]
    if not len then return nil end
    local list=pool[len]
    if not list then list={} pool[len]=list end
    local s=table.remove(list) or {len=len,position=-1,value=0}
    local h=setmetatable({},metatable)
    s.buffer,s.write=buffer,write
    open[h]=s
    if not delay then
        if write then h:create() else h:read() end
    end
    return h
end
function BitHeader.allocWrite(size,buffer,delay) return allocate(size,buffer,true,delay) end
function BitHeader.allocRead(size,buffer,delay) return allocate(size,buffer,false,delay) end
local puts={[1]='put',[2]='putShort',[4]='putInt',[8]='putLong'}
local gets={[1]='get',[2]='getShort',[4]='getInt',[8]='getLong'}
function methods:release()
    local s=state(self)
    open[self]=nil
    s.buffer,s.position,s.write,s.value=nil,-1,false,0
    local list=pool[s.len]
    if #list<32 then list[#list+1]=s end
end
function methods:getLen() return state(self).len end
function methods:getStartPosition() return state(self).position end
function methods:create()
    local s=writer(self)
    s.position,s.value=s.buffer:position(),0
    s.buffer[puts[s.len]](s.buffer,0)
end
function methods:write()
    local s=writer(self)
    assert(s.position>=0,'unreserved bit header')
    local buffer=s.buffer
    local after=buffer:position()
    buffer:position(s.position)
    buffer[puts[s.len]](buffer,s.value)
    buffer:position(after)
end
function methods:read()
    local s=state(self)
    assert(not s.write,'write-only header')
    s.position=s.buffer:position()
    s.value=s.buffer[gets[s.len]](s.buffer)
end
function methods:addFlags(f)
    local s=writer(self)
    s.value=mask(0,s.len,s.value,f)
end
function methods:hasFlags(f) local s=state(self) return mask(2,s.len,s.value,f) end
function methods:equals(n) local s=state(self) return mask(5,s.len,s.value,n) end
-- Internal users can reject unknown fields before consuming a payload.
function api.readShortFlags(buffer)
    local header=allocate(sizes.Short,buffer,false)
    local value=state(header).value
    header:release()
    return value
end
function api.writeShortFlags(buffer,flags)
    local header=allocate(sizes.Short,buffer,true)
    header:addFlags(flags)
    header:write()
    header:release()
end
"#;
