p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()

prefix = 'crate::native_methods::Access::new(|'
out = []
i = 0
n = 0
while True:
    idx = s.find(prefix, i)
    if idx == -1:
        out.append(s[i:])
        break
    out.append(s[i:idx])
    pstart = idx + len(prefix)
    pend = s.find('|', pstart)
    if pend == -1:
        out.append(s[idx:])
        break
    marker = '-> mlua::Result<'
    mi = s.find(marker, pend)
    brace = s.find('{', pend)
    if mi == -1 or brace == -1 or mi > brace:
        out.append(s[idx:pend+1])
        i = pend + 1
        continue
    d = 0
    j = mi + len(marker) - 1
    while j < len(s):
        c = s[j]
        if c == '<':
            d += 1
        elif c == '>':
            if j > 0 and s[j-1] == '-':
                pass  # arrow, not a generic close
            else:
                d -= 1
                if d == 0:
                    break
        j += 1
    ret = s[mi + len(marker):j].strip()
    if '&' in ret or 'Dispatch<' in ret:
        out.append(s[idx:pend+1])
        n += 1
        i = j + 1
    else:
        out.append(s[idx:pend+1])
        i = pend + 1

s2 = ''.join(out)
open(p, 'w', encoding='utf-8').write(s2)
print('removed:', n)
