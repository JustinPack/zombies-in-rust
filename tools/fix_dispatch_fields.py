import re, json

specs = json.load(open('logs/migrated_specs.json'))
p = 'crates/zrn_server/src/server/lua.rs'
src = open(p, encoding='utf-8').read()

def close_paren(t, i):
    d = 0
    j = i
    while j < len(t):
        c = t[j]
        if c == '"':
            j += 1
            while t[j] != '"':
                j += 2 if t[j] == '\\' else 1
        elif c in '([{':
            d += 1
        elif c in ')]}':
            d -= 1
            if d == 0:
                return j
        j += 1
    return -1

def split_top(s):
    out = []
    d = 0
    cur = []
    i = 0
    n = len(s)
    while i < n:
        c = s[i]
        if c == '"':
            j = i + 1
            while s[j] != '"':
                j += 2 if s[j] == '\\' else 1
            cur.append(s[i:j+1]); i = j + 1; continue
        if c == '-' and i + 1 < n and s[i+1] == '>':
            cur.append('->'); i += 2; continue
        if c in '([{':
            d += 1
        elif c in ')]}':
            d -= 1
        elif c == '<':
            d += 1
        elif c == '>':
            d -= 1
        if c == ',' and d == 0:
            out.append(''.join(cur).strip()); cur = []
        else:
            cur.append(c)
        i += 1
    if ''.join(cur).strip():
        out.append(''.join(cur).strip())
    return out

def find_call_open(t, name_end):
    i = name_end
    while i < len(t) and t[i] in ' \n\r\t':
        i += 1
    if t.startswith('::<', i):
        d = 0
        j = i + 2
        while j < len(t):
            c = t[j]
            if c == '<':
                d += 1
            elif c == '>':
                d -= 1
                if d == 0:
                    j += 1
                    break
            j += 1
        i = j
        while i < len(t) and t[i] in ' \n\r\t':
            i += 1
    if i < len(t) and t[i] == '(':
        return i
    return -1

# Build .bak field map: name -> list of (per-occurrence) list of fields per closure arg
bak = open('crates/zrn_server/src/server/lua.rs.bak', encoding='utf-8').read()
bak_fields = {}
for m in re.finditer(r'crate::native_methods::(migrated_\w+)', bak):
    name = m.group(1)
    i = find_call_open(bak, m.end())
    if i == -1:
        continue
    j = close_paren(bak, i)
    args = split_top(bak[i+1:j])
    fields = []
    for a in args:
        fm = re.search(r'v\.\w+(?:::<[^>]*>)?\(\s*"([^"]+)"', a)
        fields.append(fm.group(1) if fm else None)
    bak_fields.setdefault(name, []).append(fields)

# occurrence counters
occ = {}
edits = []
for m in re.finditer(r'crate::native_methods::(migrated_\w+)', src):
    name = m.group(1)
    sp = specs.get(name)
    if sp is None:
        continue
    i = find_call_open(src, m.end())
    if i == -1:
        continue
    j = close_paren(src, i)
    args = split_top(src[i+1:j])
    if len(args) != len(sp):
        continue
    o = occ.get(name, 0)
    occ[name] = o + 1
    bakf = bak_fields.get(name, [])
    bf = bakf[o] if o < len(bakf) else []
    pos = i + 1
    for ai, (arg, spec) in enumerate(zip(args, sp)):
        st = src.find(arg, pos)
        if st == -1:
            continue
        pos = st + len(arg)
        if not spec.get('closure'):
            continue
        ret = spec.get('ret', '')
        if 'Dispatch<' not in ret or 'Local(())' not in arg:
            continue
        # extract the first generic type inside Dispatch<...>
        dm = re.search(r'Dispatch<(.+),\s*[^,>]+>$', ret)
        if not dm:
            continue
        first = dm.group(1).strip()
        if not first.startswith('&'):
            continue
        field = bf[ai] if ai < len(bf) else None
        if not field:
            continue
        # extract handle param name from closure params
        pm = re.search(r'Access::new\(\|([^|]*)\|', arg)
        if not pm:
            continue
        params = [x.strip() for x in pm.group(1).split(',')]
        handle = 'handle'
        if len(params) >= 2:
            handle = params[1].split(':')[0].strip()
        norm = first.replace("&'a ", '&').replace("&'a mut ", '&mut ')
        if norm == '&mut Option<usize>':
            body = f'Ok(crate::native_methods::Dispatch::Local(v.read_handle_ref_mut("{field}", {handle})?))'
        elif norm == '&Option<usize>':
            body = f'Ok(crate::native_methods::Dispatch::Local(v.read_handle_ref("{field}", {handle})?))'
        elif norm == '&mut bool':
            body = f'Ok(crate::native_methods::Dispatch::Local(v.write_bool_ref("{field}", {handle})?))'
        elif norm == '&bool':
            body = f'Ok(crate::native_methods::Dispatch::Local(v.read_bool_ref("{field}", {handle})?))'
        elif norm == '&mut i32':
            body = f'Ok(crate::native_methods::Dispatch::Local(v.write_i32_ref("{field}", {handle})?))'
        elif norm == '&i32':
            body = f'Ok(crate::native_methods::Dispatch::Local(v.read_i32_ref("{field}", {handle})?))'
        elif norm == '&mut f32':
            body = f'Ok(crate::native_methods::Dispatch::Local(v.write_f32_ref("{field}", {handle})?))'
        elif norm == '&f32':
            body = f'Ok(crate::native_methods::Dispatch::Local(v.read_f32_ref("{field}", {handle})?))'
        elif norm == '&mut i64':
            body = f'Ok(crate::native_methods::Dispatch::Local(v.write_i64_ref("{field}", {handle})?))'
        elif norm == '&i64':
            body = f'Ok(crate::native_methods::Dispatch::Local(v.read_i64_ref("{field}", {handle})?))'
        elif norm == '&f64':
            body = f'Ok(crate::native_methods::Dispatch::Local(v.read_f64_ref("{field}", {handle})?))'
        elif norm == '&mut f64':
            body = f'Ok(crate::native_methods::Dispatch::Local(v.write_f64_ref("{field}", {handle})?))'
        else:
            print('unhandled', name, ai, norm)
            continue
        new_arg = re.sub(r'\{ Ok\(crate::native_methods::Dispatch::Local\(\(\)\)\) \}', '{ ' + body + ' }', arg)
        if new_arg != arg:
            edits.append((st, st + len(arg), new_arg))

for st, en, new in sorted(edits, reverse=True):
    src = src[:st] + new + src[en:]
open(p, 'w', encoding='utf-8').write(src)
print('edits:', len(edits))
