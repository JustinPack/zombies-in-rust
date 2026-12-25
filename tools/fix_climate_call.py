p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
old = """        crate::native_methods::migrated_db130aca5d1655051efe(&mut info, ClimateRef::Manager, strength, front,
            |_, _| Ok(Some(ClimateRef::Info)),
            |s, h| prepare_climate_info(s, Some(h)),
            |s, h, x| if h == ClimateRef::Info { s.raw_set("isStopWeather", x.0) } else { Err(bad()) },
            |s, h, x| if h == ClimateRef::Info { s.raw_set("isTrigger", x.0) } else { Err(bad()) },
            |s, h, x| if h == ClimateRef::Info { s.raw_set("isGenerate", x.0) } else { Err(bad()) },
            |s, h, x| if h == ClimateRef::Info { s.raw_set("triggerDuration", x.0) } else { Err(bad()) },
            |s, h, x| if h == ClimateRef::Info { s.raw_set("triggerStorm", x.0) } else { Err(bad()) },
            |s, h, x| if h == ClimateRef::Info { s.raw_set("triggerTropical", x.0) } else { Err(bad()) },
            |s, h, x| if h == ClimateRef::Info { s.raw_set("triggerBlizzard", x.0) } else { Err(bad()) },
            |s, h, x| if h == ClimateRef::Info { s.raw_set("generateStrength", x.0) } else { Err(bad()) },
            |s, h, x| if h == ClimateRef::Info { s.raw_set("generateFront", x.0) } else { Err(bad()) },
            |s, h, x| if h == ClimateRef::Info { s.raw_set("isGenerate", x.0) } else { Err(bad()) },
            |_, (v,)| Ok(v.clamp(0.0, 1.0)),
            |s, h, x| if h == ClimateRef::Info { s.raw_set("generateStrength", x.0) } else { Err(bad()) },
            |s, h, x| if h == ClimateRef::Info { s.raw_set("generateFront", x.0) } else { Err(bad()) },
            |s, h| if h == ClimateRef::Info { s.raw_get::<i32>("generateFront") } else { Err(bad()) },
            |_| Ok(Some(ClimateRef::ClientOnly)),
            |s, h, (auth, id, ignore)| route_projected_weather(s, Some(h), auth, id, ignore),
        ).map_err(|fault| <mlua::Error as crate::native_methods::ProjectionError>::from_access(fault))"""
new = """        crate::native_methods::migrated_db130aca5d1655051efe(&mut info, ClimateRef::Manager, strength, front,
            |s, h| Ok(Some(ClimateRef::Info)),
            |s, h| prepare_climate_info(s, h),
            |s, h, x| if h == Some(ClimateRef::Info) { s.raw_set("isGenerate", x) } else { Err(bad()) },
            |_, v| Ok(v.clamp(0.0, 1.0)),
            |s, h, x| if h == Some(ClimateRef::Info) { s.raw_set("generateStrength", x) } else { Err(bad()) },
            |s, h, x| if h == Some(ClimateRef::Info) { s.raw_set("generateFront", x) } else { Err(bad()) },
            |s, h| if h == Some(ClimateRef::Info) { s.raw_get::<i32>("generateFront") } else { Err(bad()) },
            |_| Ok(Some(ClimateRef::ClientOnly)),
            |s, h, auth, id, ignore| route_projected_weather(s, h, auth, id, ignore),
        )?"""
assert old in s, 'old not found'
s = s.replace(old, new, 1)
open(p, 'w', encoding='utf-8').write(s)
print('climate call fixed')
