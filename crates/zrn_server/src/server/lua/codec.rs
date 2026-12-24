//! Common primitive subset of KahluaTableImpl.save and TableNetworkUtils.
//! Neither endpoint may provide userdata, executable values or metatables.
use super::*;
use mlua::{Lua, Table, Value};
const ENTRIES: usize = 4096;
const DEPTH: usize = 16;
const BYTES: usize = 60_000;
fn invalid() -> mlua::Error {
    mlua::Error::runtime("invalid or excessive stock table")
}
struct Reader<'a> {
    data: &'a [u8],
    left: usize,
}
impl Reader<'_> {
    fn value(&mut self, lua: &Lua, depth: usize, key: bool) -> mlua::Result<Value> {
        let (&tag, rest) = self.data.split_first().ok_or_else(invalid)?;
        self.data = rest;
        match tag {
            0 => {
                let b = stock::text(&mut self.data, 8192).ok_or_else(invalid)?;
                std::str::from_utf8(b).map_err(|_| invalid())?;
                Ok(Value::String(lua.create_string(b)?))
            }
            1 => {
                let (b, t) = self.data.split_at_checked(8).ok_or_else(invalid)?;
                self.data = t;
                let n = f64::from_be_bytes(b.try_into().unwrap());
                if !n.is_finite() {
                    return Err(invalid());
                }
                Ok(Value::Number(n))
            }
            2 if !key => Ok(Value::Table(self.table(lua, depth + 1)?)),
            3 if !key => {
                let [v @ 0..=1, rest @ ..] = self.data else {
                    return Err(invalid());
                };
                self.data = rest;
                Ok(Value::Boolean(*v == 1))
            }
            _ => Err(invalid()),
        }
    }
    fn table(&mut self, lua: &Lua, depth: usize) -> mlua::Result<Table> {
        if depth > DEPTH {
            return Err(invalid());
        }
        let count = stock::int(&mut self.data).ok_or_else(invalid)? as usize;
        self.left = self.left.checked_sub(count).ok_or_else(invalid)?;
        let result = lua.create_table()?;
        for _ in 0..count {
            let key = self.value(lua, depth, true)?;
            if !result.raw_get::<Value>(key.clone())?.is_nil() {
                return Err(invalid());
            }
            result.raw_set(key, self.value(lua, depth, false)?)?;
        }
        Ok(result)
    }
}
pub(super) fn decode_prefix(lua:&Lua,b:&[u8])->mlua::Result<(Table,usize)> {
    let mut reader=Reader {data:b,left:ENTRIES};
    let table=reader.table(lua,0)?;
    let len=b.len()-reader.data.len();
    if len>BYTES { return Err(invalid()); }
    Ok((table,len))
}
pub(super) fn decode(lua: &Lua, b: &[u8]) -> mlua::Result<Table> {
    if b.len() > BYTES {
        return Err(invalid());
    }
    let mut reader = Reader {
        data: b,
        left: ENTRIES,
    };
    let result = reader.table(lua, 0)?;
    if !reader.data.is_empty() {
        return Err(invalid());
    }
    Ok(result)
}
fn primitive(v: Value, key: bool) -> mlua::Result<Vec<u8>> {
    let mut out = Vec::new();
    match v {
        Value::String(s) if s.as_bytes().len() <= 8192 => {
            s.to_str()?;
            out.push(0);
            stock::utf(&mut out, &s.as_bytes());
        }
        Value::Integer(n) => {
            out.push(1);
            out.extend((n as f64).to_be_bytes());
        }
        Value::Number(n) if n.is_finite() => {
            out.push(1);
            out.extend(n.to_be_bytes());
        }
        Value::Boolean(v) if !key => out.extend([3, u8::from(v)]),
        _ => return Err(invalid()),
    }
    Ok(out)
}
fn write(t: &Table, depth: usize, left: &mut usize, out: &mut Vec<u8>) -> mlua::Result<()> {
    if depth > DEPTH || t.metatable().is_some() {
        return Err(invalid());
    }
    let mut pairs = Vec::new();
    let mut bytes = 0;
    for pair in t.clone().pairs::<Value, Value>() {
        *left = left.checked_sub(1).ok_or_else(invalid)?;
        let (k, v) = pair?;
        let k = primitive(k, true)?;
        bytes += k.len();
        if bytes > BYTES {
            return Err(invalid());
        }
        pairs.push((k, v));
    }
    // Stable ordering makes unchanged snapshots compare equal even on a
    // fresh Lua VM with a different table iteration order.
    pairs.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    out.extend((pairs.len() as u32).to_be_bytes());
    for (k, v) in pairs {
        out.extend(k);
        if let Value::Table(nested) = v {
            out.push(2);
            write(&nested, depth + 1, left, out)?;
        } else {
            out.extend(primitive(v, false)?);
        }
        if out.len() > BYTES {
            return Err(invalid());
        }
    }
    Ok(())
}
pub(super) fn encode(t: &Table) -> mlua::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut left = ENTRIES;
    write(t, 0, &mut left, &mut out)?;
    Ok(out)
}
