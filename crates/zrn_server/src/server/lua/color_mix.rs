//! D65 conversion for colored fluid instances. Keep conversion and blending
//! in native code so the VM and item operations can use the same arithmetic.
use super::{Lua, ChunkMode};

type Triple = [f32; 3];
fn to_xyz(rgb: Triple) -> Triple {
    let [r, g, b] = rgb.map(|v| {
        let linear = if v <= 0.04045 {
            v / 12.92
        } else {
            ((f64::from(v) + 0.055) / 1.055).powf(2.4) as f32
        };
        linear * 100.
    });
    [
        r * 0.412453 + g * 0.35758 + b * 0.180423,
        r * 0.212671 + g * 0.71516 + b * 0.072169,
        r * 0.019334 + g * 0.119193 + b * 0.950227,
    ]
}

fn to_lab([x, y, z]: Triple) -> Triple {
    let [x, y, z] = [x / 95.047, y / 100., z / 108.883].map(|v| {
        if v > 0.008856 {
            f64::from(v).powf(1. / 3.) as f32
        } else {
            v * 7.787 + 0.13793103
        }
    });
    [116. * y - 16., 500. * (x - y), 200. * (y - z)]
}

fn to_lch([l, a, b]: Triple) -> Triple {
    let angle = f64::from(b).atan2(f64::from(a)) as f32;
    let degrees = f64::from(angle).to_degrees() as f32;
    [l, (a * a + b * b).sqrt(), if degrees < 0. { degrees + 360. } else { degrees }]
}

fn from_lch([l, c, h]: Triple) -> Triple {
    let (sin, cos) = f64::from(h).to_radians().sin_cos();
    [l, c * cos as f32, c * sin as f32]
}

fn from_lab([l, a, b]: Triple) -> Triple {
    let center = (l + 16.) / 116.;
    let [x, y, z] = [center + a / 500., center, center - b / 200.].map(|v| {
        if v > 0.20689656 { v * v * v } else { 0.12841856 * (v - 0.13793103) }
    });
    [x * 95.047, y * 100., z * 108.883]
}

fn from_xyz(xyz: Triple) -> Triple {
    let [x, y, z] = xyz.map(|v| v / 100.);
    [
        x * 3.240479 - y * 1.53715 - z * 0.498535,
        -x * 0.969256 + y * 1.875992 + z * 0.041556,
        x * 0.055648 - y * 0.204043 + z * 1.057311,
    ].map(|linear| {
        let v = if linear > 0.0031308 {
            1.055 * f64::from(linear).powf(f64::from(0.41666666_f32)) as f32 - 0.055
        } else {
            linear * 12.92
        };
        (v * 255.).clamp(0., 255.) / 255.
    })
}

fn blend(first: Triple, second: Triple, ratio: f32) -> Triple {
    let gray = |[r, g, b]: Triple| r == g && r == b;
    if gray(first) || gray(second) {
        return std::array::from_fn(|i| first[i] + (second[i] - first[i]) * ratio);
    }
    let mut a = to_lch(to_lab(to_xyz(first)));
    let mut b = to_lch(to_lab(to_xyz(second)));
    if b[2] - a[2] > 180. {
        a[2] += 360.;
    } else if a[2] - b[2] > 180. {
        b[2] += 360.;
    }
    let mut mixed = std::array::from_fn(|i| b[i] * ratio + a[i] * (1. - ratio));
    if mixed[2] > 360. {
        mixed[2] -= 360.;
    }
    from_xyz(from_lab(from_lch(mixed)))
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    let convert = lua.create_function(|_, (inverse, a, b, c): (bool, f32, f32, f32)| {
        let [u, v, w] = if inverse { from_xyz([a, b, c]) } else { to_xyz([a, b, c]) };
        Ok((u, v, w))
    })?;
    let mix = lua.create_function(|_, (a, b, c, x, y, z, ratio): (f32, f32, f32, f32, f32, f32, f32)| {
        let [r, g, b] = blend([a, b, c], [x, y, z], ratio);
        Ok((r, g, b))
    })?;
    lua.load(r#"
local convert,mix=...
ColorMixer={}
function ColorMixer.LerpLCH(a,b,t,dest)
    if a.r==a.g and a.g==a.b or b.r==b.g and b.g==b.b then
        a:interp(b,t,dest)
    else
        dest:set(mix(a.r,a.g,a.b,b.r,b.g,b.b,t))
    end
    return dest
end
function ColorMixer.ColorToXYZ(color,out)
    out[1],out[2],out[3]=convert(false,color.r,color.g,color.b)
end
function ColorMixer.XYZToRGB(x,y,z,out)
    return out:set(convert(true,x,y,z))
end
"#).set_mode(ChunkMode::Text).call::<()>((convert, mix))
}
