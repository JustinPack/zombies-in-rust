import re, collections
src = open('crates/zrn_server/src/server/lua.rs', encoding='utf-8').read()
pat = re.compile(r'Access::new\(\|([^|]*)\|\s*->\s*mlua::Result<([^>]+)>\s*\{([^}]*)\}\)')
c = collections.Counter()
for m in pat.finditer(src):
    params, ret, body = m.group(1), m.group(2).strip(), m.group(3).strip()
    # normalize
    pn = re.sub(r'v: &mut \w+', 'v', params)
    bn = re.sub(r'"[^"]*"', 'STR', body)
    bn = re.sub(r'\b[A-Za-z_]\w*\b', lambda x: x.group(0) if x.group(0) in ('v','handle','value','Ok','None','Some','true','false','mlua','Result','read_handle','write_handle','read_prim','write_prim','read_handle_ref','read_handle_ref_mut','read_bool_ref','read_f32_ref','read_i32_ref','write_bool_ref','write_f32_ref','write_i32_ref','Dispatch','Local','Overridden','as','refs','get','is_some','len','0','1','STR') else 'X', bn)
    c[(pn, ret, bn)] += 1
for (p, r, b), n in c.most_common(60):
    print(n, '|', p, '|', r, '|', b)
