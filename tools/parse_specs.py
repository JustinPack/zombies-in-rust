import re, json

NM_PATH = 'crates/zrn_native_methods/src/native_methods.rs'
nm = open(NM_PATH, encoding='utf-8').read()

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

fns = {}
for m in re.finditer(r'pub fn (migrated_\w+)', nm):
    name = m.group(1)
    i = nm.find('(', m.end())
    j = close_paren(nm, i)
    params = split_top(nm[i+1:j])
    specs = []
    for p in params:
        if 'FnMut' in p:
            cm = re.search(r'FnMut\((.*)\)\s*->\s*Result<(.+),\s*E>', p)
            if cm:
                args, ret = cm.group(1).strip(), cm.group(2).strip()
                host = ('Host' in p) or ('Vm' in p) or ('Durable' in p) or ('Wire' in p) or ('Access<' in p)
                specs.append({'closure': True, 'host': host, 'args': args, 'ret': ret})
            else:
                specs.append({'closure': True, 'host': None, 'args': None, 'ret': None, 'raw': p})
        else:
            ty = p.split(':', 1)[1].strip() if ':' in p else p
            specs.append({'closure': False, 'type': ty})
    fns[name] = specs

for m in re.finditer(r'pub use self::(migrated_\w+) as (migrated_\w+);', nm):
    src_name, dst_name = m.group(1), m.group(2)
    if src_name in fns:
        fns[dst_name] = fns[src_name]

json.dump(fns, open('logs/migrated_specs.json', 'w'))
print('parsed', len(fns), 'fns')
for n in ['migrated_f59cec6346e6f216a5b6', 'migrated_cf241a491c1edca9b7ad', 'migrated_c7cb97504358099aa35c', 'migrated_db130aca5d1655051efe']:
    print(n, json.dumps(fns.get(n))[:600])
