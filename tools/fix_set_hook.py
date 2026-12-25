p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
old = "                },\n            )?;\n            let fresh = checkpoint.image().is_empty();"
new = "                },\n            );\n            let fresh = checkpoint.image().is_empty();"
print('count:', s.count(old))
s = s.replace(old, new)
open(p, 'w', encoding='utf-8').write(s)
