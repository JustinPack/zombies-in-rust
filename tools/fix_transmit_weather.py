p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
old = "            |s, h, auth, id, ignore| route_projected_weather(s, h, auth, id, ignore),\n        )?\n    })?)?;\n    Ok(views)"
new = "            |s, h, auth, id, ignore| route_projected_weather(s, h, auth, id, ignore),\n        )?;\n        Ok(())\n    })?)?;\n    Ok(views)"
print('count:', s.count(old))
s = s.replace(old, new)
open(p, 'w', encoding='utf-8').write(s)
