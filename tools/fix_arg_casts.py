import re, json

p = 'crates/zrn_server/src/server/lua.rs'
lines = open(p, encoding='utf-8').read().split('\n')
specs = json.load(open('logs/migrated_specs.json'))

def split_args(s):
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

edits = 0
for idx, line in enumerate(lines):
    m = re.search(r'crate::native_methods::(migrated_\w+)::<', line)
    if not m:
        continue
    name = m.group(1)
    if name not in specs:
        continue
    # find lua.create_function line above
    decl = None
    for k in range(idx - 1, max(idx - 8, -1), -1):
        if 'lua.create_function' in lines[k]:
            decl = lines[k]
            break
    if decl is None:
        continue
    dm = re.search(r'\)\s*:\s*\(([^)]*)\)\s*\|', decl)
    if not dm:
        continue
    decl_types = [t.strip() for t in dm.group(1).split(',')]
    # decl_types[0] is Table/fields, then arg0...
    # spec non-closure types: skip first two (&mut S, H)
    non_closure = [s['type'] for s in specs[name] if not s['closure']]
    arg_types = non_closure[2:]  # actual args
    # parse call args
    paren = line.find('(', line.find('::<'))
    # find matching close paren
    d = 0
    j = paren
    while j < len(line):
        if line[j] in '(<':
            d += 1
        elif line[j] in ')>':
            d -= 1
            if d == 0:
                break
        j += 1
    inner = line[paren+1:j]
    args = split_args(inner)
    # args[0] = &mut view, args[1] = 0usize, args[2:] = arg0...
    new_args = list(args)
    changed = False
    for ai in range(2, len(args)):
        tok = args[ai]
        if not re.fullmatch(r'arg\d+', tok):
            continue
        argidx = int(tok[3:])
        if argidx + 1 >= len(decl_types):
            continue
        decl_ty = decl_types[argidx + 1]
        spec_ty = arg_types[ai - 2] if ai - 2 < len(arg_types) else None
        if spec_ty and decl_ty != spec_ty and re.fullmatch(r'[ifu]\d+', spec_ty):
            new_args[ai] = f'{tok} as {spec_ty}'
            changed = True
    if changed:
        lines[idx] = line[:paren+1] + ', '.join(new_args) + line[j:]
        edits += 1

open(p, 'w', encoding='utf-8').write('\n'.join(lines))
print('edits:', edits)
