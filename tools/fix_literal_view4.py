p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
old = "crate::native_methods::migrated_f11ad2f1a73d12d72661::<usize, LiteralValueView, mlua::Error>(&mut view, None, |v, text| { v.text = Some(text.to_string()); Ok(Some(0usize)) })"
new = "crate::native_methods::migrated_f11ad2f1a73d12d72661::<usize, LiteralValueView, mlua::Error>(&mut view, None, crate::native_methods::Access::new(|v: &mut LiteralValueView, text: &'static str| -> mlua::Result<Option<usize>> { v.text = Some(text.to_string()); Ok(Some(0usize)) }))"
print('count:', s.count(old))
s = s.replace(old, new)
open(p, 'w', encoding='utf-8').write(s)
