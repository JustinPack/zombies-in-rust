import re, collections
t = open('logs/build1.log', encoding='utf-8', errors='replace').read()
src = open('crates/zrn_server/src/server/lua.rs', encoding='utf-8').read().splitlines()
blocks = re.split(r'(?m)^(?=error\[)', t)
lines = []
for b in blocks:
    if 'E0593' not in b:
        continue
    loc = re.search(r'--> crates\\zrn_server\\src\\server\\lua\.rs:(\d+):', b)
    if loc:
        lines.append(int(loc.group(1)))
lines = sorted(set(lines))
print('E0593 distinct lines:', len(lines))
for l in lines:
    print('=' * 60)
    print(l, ':', src[l-1][:300])
