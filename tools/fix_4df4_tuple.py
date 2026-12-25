p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
old = "|v: &mut MultiFieldView, handle, (a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p, q, r, s, t)| -> mlua::Result<()> { Ok(()) }"
names = ['a','b','c','d','e','f','g','h','i','j','k','l','m','n','o','p','q','r','s','t','u','v','w','x','y','z']
new = "|v: &mut MultiFieldView, handle, (" + ', '.join(names) + ")| -> mlua::Result<()> { Ok(()) }"
print('count:', s.count(old))
s = s.replace(old, new)
open(p, 'w', encoding='utf-8').write(s)
