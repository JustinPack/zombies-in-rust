import re, sys, collections

t = open('logs/build1.log', encoding='utf-8', errors='replace').read()
src = open('crates/zrn_server/src/server/lua.rs', encoding='utf-8').read().splitlines()
blocks = re.split(r'(?m)^(?=error\[)', t)
seen = {}
for b in blocks:
    m = re.match(r'error\[(E\d+)\]: (.*)', b)
    if not m:
        continue
    code = m.group(1)
    loc = re.search(r'--> crates\\zrn_server\\src\\server\\lua\.rs:(\d+):(\d+)', b)
    if not loc:
        continue
    line = int(loc.group(1))
    key = code
    seen.setdefault(key, []).append((line, b))

for code in sorted(seen):
    items = seen[code]
    print('#' * 70)
    print(code, 'count', len(items))
    # print first 2 full blocks with source line
    for line, b in items[:2]:
        print('-' * 50)
        print('SRC', line, ':', src[line-1][:400] if line-1 < len(src) else '')
        print(b[:1200])
