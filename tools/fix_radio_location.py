p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
old = """        crate::native_methods::migrated_4f7f7484ac0a57be014f(&mut (), |_| Ok(role.client), |_| Ok(role.server),
            |_| Err(invalid_script_role()), |_, _| Err(invalid_script_role()), |_, _| Err(invalid_script_role()))"""
new = """        crate::native_methods::migrated_4f7f7484ac0a57be014f::<usize, (), mlua::Error>(&mut (), |_| Ok(role.client), |_| Ok(role.server),
            |_| Err(invalid_script_role()), |_, _| Err(invalid_script_role()), |_, _| Err(invalid_script_role()))"""
print('count:', s.count(old))
s = s.replace(old, new)
open(p, 'w', encoding='utf-8').write(s)
