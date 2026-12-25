p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
old = "|v: &mut MultiFieldView, handle, (a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p, q, r, s, t, u, v, w, x, y, z)| -> mlua::Result<()> { Ok(()) }"
new = "|v: &mut MultiFieldView, handle, (_, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _)| -> mlua::Result<()> { Ok(()) }"
print('count:', s.count(old))
s = s.replace(old, new)
open(p, 'w', encoding='utf-8').write(s)
