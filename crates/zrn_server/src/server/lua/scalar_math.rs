use super::{Lua, bad};
use std::f32::consts::{PI, TAU};

fn sign(x: f32) -> i32 {
    if x > 0. { 1 } else if x < 0. { -1 } else { 0 }
}

fn fast_floor(value: f64) -> i32 {
    let n = value as i32;
    n.wrapping_sub(i32::from(value < f64::from(n)))
}

fn floor_float(x: f32) -> f32 {
    fast_floor(x as f64) as f32
}

fn fraction(x: f32) -> f32 {
    x - floor_float(x)
}

fn bound<T: PartialOrd>(v: T, min: T, max: T) -> T {
    if v < min { min } else if v > max { max } else { v }
}

// Negative exact multiples land at the upper endpoint in this API.
fn wrap(value: f32, range: f32) -> f32 {
    if range <= 0. {
        0.
    } else if value < 0. {
        (1. - fraction(-value / range)) * range
    } else {
        fraction(value / range) * range
    }
}

fn wrap_range(value: f32, a: f32, b: f32) -> f32 {
    let (lo, hi) = if b > a { (a, b) } else { (b, a) };
    lo + wrap(value - lo, hi - lo)
}

fn nearest_angle(a: f32, b: f32) -> f32 {
    wrap_range(wrap(b, TAU) - wrap(a, TAU), -PI, PI)
}

fn signed_angle(ax: f32, bx: f32, ay: f32, by: f32) -> f32 {
    let dot = bound(ax * bx + ay * by, -1., 1.);
    let angle = f64::from(dot).acos() as f32;
    angle * sign(ax * by - ay * bx) as f32
}

fn length(x: f32, y: f32) -> f32 {
    (x*x + y*y).sqrt()
}

fn crossed((ax,ay,bx,by,cx,cy,dx,dy): (f32,f32,f32,f32,f32,f32,f32,f32)) -> bool {
    let cross = (dy-cy)*(bx-ax) - (dx-cx)*(by-ay);
    if cross == 0. { return false; }
    let a = ((dx-cx)*(ay-cy) - (dy-cy)*(ax-cx)) / cross;
    let b = ((bx-ax)*(ay-cy) - (by-ay)*(ax-cx)) / cross;
    (0.0..=1.0).contains(&a) && (0.0..=1.0).contains(&b)
}

fn quadratic_in(x: f32) -> f32 {
    let remaining = 1. - x;
    1. - remaining * remaining
}

fn nearest(x: f32) -> f32 {
    floor_float(x + 0.5 * sign(x) as f32)
}

fn scaled_round(value: f32, scale: i32, positive_only: bool) -> f32 {
    // JVM multiplication overflows at 32 bits. Exponentiation avoids an
    // unbounded loop on a scale supplied by a script.
    let factor = 10_i32.wrapping_pow(scale.max(1) as u32) as f32;
    let scaled = value * factor;
    let diff = scaled - (scaled as i32) as f32;
    let adjusted = if diff >= 0.5 {
        scaled + 1.
    } else if !positive_only && diff < -0.5 {
        scaled - 1.
    } else {
        scaled
    };
    (adjusted as i32) as f32 / factor
}

pub(super) fn parse_float(text: Option<String>) -> Option<f64> {
    crate::server::strings::floating(text.as_deref()?, false)
}

pub(super) fn install_math(lua: &Lua) -> mlua::Result<()> {
    let api = lua.create_table()?;
    let deg = (std::f64::consts::PI / 180.) as f32;
    let rad = 180.0f32 / PI;
    for (name, value) in [("PI",PI),("PI2",TAU),("halfPI",PI/2.),("degToRads",deg),("radToDegs",rad)] {
        api.raw_set(name, value)?;
    }
    for name in ["microsToNanos","millisToMicros","secondsToMillis"] {
        api.raw_set(name, 1000)?;
    }
    api.raw_set("secondsToNanos", 1_000_000_000)?;
    macro_rules! op {
        ($name:literal, $args:tt, $ty:ty, $body:expr) => {
            api.raw_set($name, lua.create_function(move |_, $args: $ty| Ok($body))?)?
        };
    }
    op!("almostUnitIdentity", x, f32, x*x*(2.-x));
    op!("almostIdentity", (x,m,n), (f32,f32,f32), {
        if x > m { x } else {
            let t = x / m;
            ((2.*n - m)*t + (2.*m - 3.*n))*t*t + n
        }
    });
    op!("gain", (x,k), (f32,f32), {
        let side = if x < 0.5 { x } else { 1.-x };
        let half = (0.5*f64::from(2.*side).powf(f64::from(k))) as f32;
        if x < 0.5 { half } else { 1.-half }
    });
    op!("clamp", (v,a,b), (f64,f64,f64), bound(v,a,b));
    op!("clampFloat", (v,a,b), (f32,f32,f32), bound(v,a,b));
    op!("clamp_01", x, f32, bound(x,0.,1.));
    op!("clampDouble_01", x, f64, bound(x,0.,1.));
    op!("lerp", (a,b,t), (f32,f32,f32), a + (b-a)*t);
    op!("lerpAngle", (a,b,t), (f32,f32,f32), wrap_range(a + t*nearest_angle(a,b),-PI,PI));
    op!("c_lerp", (a,b,t), (f32,f32,f32), {
        let weight = (1. - f64::from(t*PI).cos()) as f32 / 2.;
        a*(1.-weight) + b*weight
    });
    op!("lerpFunc_EaseOutQuad", x, f32, x*x);
    op!("lerpFunc_EaseInQuad", x, f32, quadratic_in(x));
    op!("lerpFunc_EaseOutInQuad", x, f32,
        if x < 0.5 { 2.*(x*x) } else { 0.5 + quadratic_in(2.*x - 1.)/2. });
    op!("tryParseDouble", (s,fallback), (Option<String>,f64), parse_float(s).unwrap_or(fallback));
    op!("tryParseFloat", (s,fallback), (Option<String>,f32),
        s.and_then(|v| crate::server::strings::floating(&v,true)).map(|v| v as f32).unwrap_or(fallback));
    op!("canParseFloat", s, Option<String>,
        s.and_then(|v| crate::server::strings::floating(&v,true)).is_some());
    op!("tryParseInt", (s,fallback), (Option<String>,i32),
        s.and_then(|v| crate::server::strings::integer(crate::server::strings::trimmed(&v))).unwrap_or(fallback));
    op!("sqrt", x, f32, x.sqrt());
    op!("pow", (a,b), (f32,f32), f64::from(a).powf(f64::from(b)) as f32);
    op!("squared", x, f32, x*x);
    op!("degToRad", x, f32, deg*x);
    op!("radToDeg", x, f32, rad*x);
    op!("getClosestAngle", (a,b), (f32,f32), nearest_angle(a,b));
    op!("getClosestAngleDegrees", (a,b), (f32,f32), rad*nearest_angle(a*deg,b*deg));
    op!("sign", x, f32, sign(x));
    op!("fastfloor", x, f64, fast_floor(x));
    op!("coorddivision", (v,d), (i32,i32), fast_floor((v as f32 / d as f32) as f64));
    op!("coordmodulo", (v,d), (i32,i32), {
        let q = fast_floor((v as f32 / d as f32) as f64);
        v.wrapping_sub(q.wrapping_mul(d))
    });
    op!("coordmodulof", (v,d), (f32,i32),
        v - fast_floor((v/d as f32) as f64).wrapping_mul(d) as f32);
    op!("floor", x, f64, f64::from(fast_floor(x)));
    op!("ceil", x, f32, (if x >= 0. { x+0.9999999 } else { x-1e-7 }) as i32 as f32);
    op!("frac", x, f32, fraction(x));
    op!("wrap", (v,a,b), (f32,f32,Option<f32>), match b {
        Some(b) => wrap_range(v,a,b),
        None => wrap(v,a),
    });
    for (name, maximum) in [("max",true),("min",false)] {
        api.raw_set(name, lua.create_function(move |_, args: mlua::Variadic<f64>| {
            if !(2..=5).contains(&args.len()) { return Err(bad()); }
            Ok(args.iter().copied().rev().reduce(|right,left| {
                if (left > right) == maximum { left } else { right }
            }).ok_or_else(bad)?)
        })?)?;
    }
    op!("abs", x, f64, if x == f64::from(i32::MIN) { x } else { x.abs() });
    op!("equal", (a,b,e), (f32,f32,Option<f32>), (b-a).abs() < e.unwrap_or(1e-7));
    op!("step", (v,target,delta), (f32,f32,f32), {
        if v > target { (v+delta).max(target) } else if v < target { (v+delta).min(target) } else { v }
    });
    op!("angleBetween", (ax,ay,bx,by), (f32,f32,f32,f32), {
        let (a,b) = (length(ax,ay),length(bx,by));
        if a == 0. || b == 0. { 0. } else { signed_angle(ax/a,bx/b,ay/a,by/b) }
    });
    op!("angleBetweenNormalized", (ax,bx,ay,by), (f32,f32,f32,f32), signed_angle(ax,bx,ay,by));
    op!("acosf", x, f32, f64::from(x).acos() as f32);
    op!("getLength", (x,y), (f32,f32), length(x,y));
    op!("getLengthSq", (x,y), (f32,f32), x*x+y*y);
    op!("isBetween", (v,a,b), (f32,f32,f32), v >= a && v < b);
    op!("smallestEncompassingPowerOfTwo", x, i32,
        if x <= 1 { 1 } else { 1_i32.wrapping_shl(32 - (x-1).leading_zeros()) });
    op!("nextPowerOfTwo", x, i32, match x {
        0 => 1, i32::MIN => i32::MIN, x if x < 0 => 0,
        x => 1_i32.wrapping_shl(32 - (x-1).leading_zeros()),
    });
    op!("roundFloatPos", (v,scale), (f32,i32), scaled_round(v,scale,true));
    op!("roundFloat", (v,scale), (f32,i32), scaled_round(v,scale,false));
    op!("roundToNearest", x, f32, nearest(x));
    op!("roundToInt", x, f32, (nearest(x) + 1e-4) as i32);
    op!("roundToIntPlus05", x, f32, floor_float(x)+0.5);
    op!("roundFromEdges", x, f32, {
        let whole = floor_float(x);
        let remainder = x - whole;
        if remainder < 0.2 { whole+0.2 } else if remainder > 0.8 { whole+1.-0.2 } else { x }
    });
    op!("isLeft", (a,b,c,d,x,y), (f32,f32,f32,f32,f32,f32), (c-a)*(y-b)-(x-a)*(d-b));
    op!("lineSegmentsIntersect", points, (f32,f32,f32,f32,f32,f32,f32,f32), crossed(points));
    lua.globals().raw_set("PZMath",api)
}
