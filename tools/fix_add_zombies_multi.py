import re

p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()

# Find closures with arg15 in the tuple param
pat = re.compile(
    r'owner\.raw_set\("addZombiesInOutfit", lua\.create_function\(\|_, \((fields(?:, arg\d+)+)\): \((Table(?:, [^)]+)+)\)\| \{'
)

def repl(m):
    names = [x.strip() for x in m.group(1).split(',')]
    types = [x.strip() for x in m.group(2).split(',')]
    assert len(names) == len(types), (len(names), len(types))
    lines = []
    lines.append('owner.raw_set("addZombiesInOutfit", lua.create_function(|lua, args: mlua::MultiValue| {')
    lines.append('            let mut args = args.into_iter();')
    for n, t in zip(names, types):
        lines.append(f'            let {n} = <{t} as mlua::FromLua>::from_lua(args.next().unwrap_or(mlua::Value::Nil), lua)?;')
    return '\n'.join(lines)

new_s, n = pat.subn(repl, s)
print('replaced:', n)
open(p, 'w', encoding='utf-8').write(new_s)
