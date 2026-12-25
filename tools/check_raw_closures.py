import re, json

LUA_PATH = 'crates/zrn_server/src/server/lua.rs'
src = open(LUA_PATH, encoding='utf-8').read()
specs = json.load(open('logs/migrated_specs.json'))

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
    in_pipe = False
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
        elif c == '|' and d == 0:
            in_pipe = not in_pipe
        if c == ',' and d == 0 and not in_pipe:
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

# raw closure spec args: e.g. "&mut S, Option<H>", "&mut S, Option<H>, bool", "&mut S, &'static str"
# report calls where arg count matches and there is a raw closure whose param count differs from spec
def spec_arity(args):
    a = args.replace("&'a ", '&').replace('&mut ', '')
    parts = split_top(a)
    return len(parts)  # includes S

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
    if j == -1:
        continue
    args = split_top(src[i+1:j])
    if len(args) != len(sp):
        continue
    pos = i + 1
    for arg, spec in zip(args, sp):
        st = src.find(arg, pos)
        if st == -1:
            continue
        pos = st + len(arg)
        if not spec.get('closure'):
            continue
        if spec.get('host'):
            continue
        if arg.strip().startswith('crate::native_methods::Access::new('):
            continue
        # raw closure
        am = re.match(r'\|([^|]*)\|', arg.strip())
        if not am:
            continue
        params = [p.strip() for p in am.group(1).split(',') if p.strip()]
        exp = spec_arity(spec['args'])
        if len(params) != exp:
            count += 1
            line = src.count('\n', 0, st) + 1
            print('RAW', line, name, 'params', len(params), 'exp', exp, '|', spec['args'], '|', arg.strip()[:120])
print('raw arity mismatches:', count)
