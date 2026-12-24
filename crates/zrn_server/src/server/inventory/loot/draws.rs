//! The Lua environment has its own entropy, separate from picker state.
//! Narrow bounds at the same points as the stock overloads. In particular,
//! long ranges narrow the difference, not the two endpoints.
use super::{Random, io};

impl Random {
    pub(super) fn signed(&mut self, end: i32) -> io::Result<i32> {
        Ok(self.below(end.max(0) as u32)? as i32)
    }

    fn wide(&mut self, end: i64) -> io::Result<i64> {
        self.signed(end as i32).map(i64::from)
    }

    fn between_long(&mut self, a: i64, b: i64) -> io::Result<i64> {
        if a == b {
            return Ok(a);
        }
        let lo = a.min(b);
        let span = a.max(b).wrapping_sub(lo) as i32;
        if span <= 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid random bound",
            ));
        }
        Ok(lo.wrapping_add(self.wide(i64::from(span))?))
    }

    pub(super) fn between(&mut self, a: i32, b: i32) -> io::Result<i32> {
        Ok(self.between_long(a.into(), b.into())? as i32)
    }

    pub(super) fn inclusive(&mut self, a: i32, b: i32) -> io::Result<i32> {
        self.between(a, b.wrapping_add(1))
    }

    pub(in crate::server::inventory) fn fraction(&mut self, a: f32, b: f32) -> io::Result<f32> {
        if a == b {
            return Ok(a);
        }
        let (lo, hi) = if a > b { (b, a) } else { (a, b) };
        let scale = 1 << 24;
        let unit = self.below(scale)? as f32 / scale as f32;
        Ok(lo + unit * (hi - lo))
    }

    fn probability(&mut self,chance:f32)->io::Result<bool> {
        Ok(self.fraction(0.,1.)?<chance.clamp(0.,1.))
    }

    pub(super) fn one_in(&mut self, bound: i32) -> io::Result<bool> {
        Ok(self.signed(bound)? == 0)
    }

    pub(super) fn choose_from<'a, T>(&mut self, list: &'a [T]) -> io::Result<&'a T> {
        let len = i32::try_from(list.len()).map_err(|_| super::invalid())?;
        list.get(self.signed(len)? as usize)
            .ok_or_else(super::invalid)
    }
}

fn lua_error(e: io::Error) -> mlua::Error {
    mlua::Error::external(e)
}

pub(in crate::server) fn adjusted_chance(chance:i32)->i32 {
    (chance as f32 * 0.33333334_f32) as i32
}

fn install_rand(lua:&mlua::Lua)->mlua::Result<()> {
    let class=lua.create_table()?;
    class.raw_set("AdjustForFramerate",lua.create_function(|_,v:i32|Ok(adjusted_chance(v)))?)?;
    let mut integers=Random::new();
    class.raw_set("Next",lua.create_function_mut(move |_,(a,b):(f64,Option<f64>)| {
        match b {
            Some(b) if a.fract()!=0. || b.fract()!=0. =>
                integers.fraction(a as f32,b as f32).map(f64::from).map_err(lua_error),
            Some(b)=>integers.between_long(a as i64,b as i64).map(|v|v as f64).map_err(lua_error),
            None=>integers.wide(a as i64).map(|v|v as f64).map_err(lua_error),
        }
    })?)?;
    let mut draws=Random::new();
    class.raw_set("NextBool",lua.create_function_mut(move |_,v:f64| {
        if v.fract()==0. {draws.one_in(v as i32).map_err(lua_error)}
        else {draws.probability(v as f32).map_err(lua_error)}
    })?)?;
    // Lua 5.1 erases the distinction between 0 and 0.0.
    let mut fractions=Random::new();
    class.raw_set("NextBoolFloat",lua.create_function_mut(move |_,v:f32| {
        fractions.probability(v).map_err(lua_error)
    })?)?;
    let mut ticks=Random::new();
    class.raw_set("PerThirtiethOfASecond",lua.create_function_mut(move |lua,chance:i32| {
        use mlua::ObjectLike;
        let clock=lua.globals().raw_get::<mlua::Function>("getGameTime")?.call::<mlua::Table>(())?;
        let scale=clock.call_method::<f32>("getThirtyFPSMultiplier",())?;
        Ok(ticks.fraction(0.,chance as f32*scale).map_err(lua_error)?<scale)
    })?)?;
    lua.globals().raw_set("Rand",class)
}

pub(in crate::server) fn install_draws(lua: &mlua::Lua) -> mlua::Result<()> {
    install_rand(lua)?;
    let globals = lua.globals();
    // Mutable closures keep the buffers inside the VM. All arguments and
    // results are numeric and no callback can enter Lua while drawing.
    let mut integers = Random::new();
    globals.raw_set(
        "ZombRand",
        lua.create_function_mut(move |_, (a, b): (f64, Option<f64>)| {
            if let Some(b) = b {
                return integers
                    .between(a as i32, b as i32)
                    .map(f64::from)
                    .map_err(lua_error);
            }
            let end = a as i64;
            if a < 0.0 {
                integers
                    .wide(end.wrapping_neg())
                    .map(|n| -(n as f64))
                    .map_err(lua_error)
            } else {
                integers.wide(end).map(|n| n as f64).map_err(lua_error)
            }
        })?,
    )?;
    let mut longs = Random::new();
    globals.raw_set(
        "ZombRandBetween",
        lua.create_function_mut(move |_, (a, b): (f64, f64)| {
            longs
                .between_long(a as i64, b as i64)
                .map(|n| n as f64)
                .map_err(lua_error)
        })?,
    )?;
    let mut fractions = Random::new();
    globals.raw_set(
        "ZombRandFloat",
        lua.create_function_mut(move |_, (a, b): (f32, f32)| {
            fractions.fraction(a, b).map_err(lua_error)
        })?,
    )
}
