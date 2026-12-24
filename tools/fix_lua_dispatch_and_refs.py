import re, os

p_lua = 'work/build/zomboid-rust-native/crates/zrn_server/src/server/lua.rs'
t = open(p_lua, encoding='utf-8').read()

# 1. Add `use crate::native_methods::Dispatch;` at top if missing
if 'use crate::native_methods::Dispatch;' not in t:
    t = 'use crate::native_methods::Dispatch;\n' + t

# 2. Fix the value parameter where closures write a value
def fix_value_params(text):
    lines = text.split('\n')
    fixed_lines = []
    for l in lines:
        if ('v.write_handle(' in l or 'v.write_prim(' in l or 'v.write_str(' in l) and 'value' in l:
            l = re.sub(
                r'Access::new\(\|v:\s*&mut\s*MultiFieldView,\s*handle\|\s*->\s*mlua::Result<\(\)>\s*\{\s*v\.(write_\w+)\(([^,]+),\s*([^,]+),\s*value\)',
                r'Access::new(|v: &mut MultiFieldView, handle, (value,)| -> mlua::Result<()> { v.\1(\2, \3, value)',
                l
            )
            l = re.sub(
                r'Access::new\(\|v:\s*&mut\s*MultiFieldView\|\s*->\s*mlua::Result<\(\)>\s*\{\s*v\.(write_\w+)\(([^,]+),\s*0,\s*value\)',
                r'Access::new(|v: &mut MultiFieldView, (value,)| -> mlua::Result<()> { v.\1(\2, 0, value)',
                l
            )
        fixed_lines.append(l)
    return '\n'.join(fixed_lines)

t = fix_value_params(t)
open(p_lua, 'w', encoding='utf-8').write(t)

# 3. In attributes.rs and script_factory.rs, check Fault conversion to LuaError
p_sf = 'work/build/zomboid-rust-native/crates/zrn_server/src/server/lua/script_factory.rs'
if os.path.exists(p_sf):
    sft = open(p_sf, encoding='utf-8').read()
    print("script_factory.rs L500-535:")
    lines = sft.split('\n')
    for i in range(max(0, 500), min(len(lines), 535)):
        print(f"L{i+1}: {lines[i]}")

print("lua.rs Dispatch and value fixes applied.")
