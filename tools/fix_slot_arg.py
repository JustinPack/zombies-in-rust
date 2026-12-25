p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
old = '(&mut (), arg1, arg2, arg3, crate::native_methods::Access::new(|_, _| Ok::<f32, mlua::Error>(slot)))'
new = '(&mut (), slot, arg1, arg2, arg3, crate::native_methods::Access::new(|_, _| Ok::<f32, mlua::Error>(slot)))'
print('count:', s.count(old))
s = s.replace(old, new)
open(p, 'w', encoding='utf-8').write(s)
