import re, os

# 1. tables.rs line 118: remove trailing `?` after lua.set_hook(...)
p_tables = 'work/build/zomboid-rust-native/crates/zrn_server/src/server/inventory/loot/tables.rs'
tt = open(p_tables, encoding='utf-8').read()
# set_hook returns () in mlua, not Result
tt = re.sub(r'(\blua\.set_hook\([^)]*?\}\s*,\s*\n\s*\);)\?', r'\1;', tt, flags=re.S)
tt = tt.replace('        lua.set_hook(\n            HookTriggers::new().every_nth_instruction(10000),\n            move |_, _| {\n                if used.fetch_add(1, Ordering::Relaxed) >= 1000 {\n                    return Err(mlua::Error::runtime("distribution instruction budget"));\n                }\n                Ok(VmState::Continue)\n            },\n        )?;',
                '        lua.set_hook(\n            HookTriggers::new().every_nth_instruction(10000),\n            move |_, _| {\n                if used.fetch_add(1, Ordering::Relaxed) >= 1000 {\n                    return Err(mlua::Error::runtime("distribution instruction budget"));\n                }\n                Ok(VmState::Continue)\n            },\n        );')
open(p_tables, 'w', encoding='utf-8').write(tt)

# 2. script_factory.rs: map_err on migrated calls
p_sf = 'work/build/zomboid-rust-native/crates/zrn_server/src/server/lua/script_factory.rs'
sft = open(p_sf, encoding='utf-8').read()
sft = sft.replace(')?;\n        Ok(result)', ').map_err(|e| match e { zrn_native_methods::native_methods::Fault::Access(err) => err, other => mlua::Error::runtime(format!("{:?}", other)) })?;\n        Ok(result)')
open(p_sf, 'w', encoding='utf-8').write(sft)

print("tables.rs and script_factory.rs updated.")
