import re, json

specs = json.load(open('logs/migrated_specs.json'))
src = open('crates/zrn_server/src/server/lua.rs', encoding='utf-8').read()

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

# collect .bak field names per migrated call, per closure index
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

# find current Dispatch closures with Local(())
count = 0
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
    for ai, (arg, spec) in enumerate(zip(args, sp)):
        if not spec.get('closure'):
            continue
        ret = spec.get('ret', '')
        if 'Dispatch<' in ret and 'Local(())' in arg:
            # needs field?
            if ret not in ('Dispatch<(), ()>', 'Dispatch<()>'):
                print(name, ai, ret, '|', arg[:120])
                count += 1
print('total:', count)
