import re, json, sys

nm = open('crates/zrn_native_methods/src/native_methods.rs', encoding='utf-8').read()

def close_paren(t, i):
    # i is index of '('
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
    while i < len(s):
        c = s[i]
        if c == '"':
            j = i + 1
            while s[j] != '"':
                j += 2 if s[j] == '\\' else 1
            cur.append(s[i:j+1]); i = j + 1; continue
        if c in '([{<':
            d += 1
        elif c in ')]}>':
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
    # only keep closure params (contain FnMut)
    specs = []
    for p in params:
        if 'FnMut' in p:
            # extract the closure signature
            cm = re.search(r'FnMut\((.*)\)\s*->\s*Result<(.+),\s*E>', p)
            if cm:
                specs.append((cm.group(1).strip(), cm.group(2).strip()))
            else:
                specs.append((None, None))
        else:
            specs.append(None)
    fns[name] = specs

# print summary of closure spec shapes
import collections
shapes = collections.Counter()
for name, specs in fns.items():
    for s in specs:
        if s is None:
            continue
        args, ret = s
        if args is None:
            shapes[('NONE', str(ret))] += 1
            continue
        # normalize H
        a = re.sub(r'\bH\b', 'H', args)
        shapes[(a, ret)] += 1
print('total migrated fns:', len(fns))
for (a, r), n in shapes.most_common(40):
    print(n, '|', a, '|', r)
