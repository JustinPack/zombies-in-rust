import re, collections
t = open('logs/build1.log', encoding='utf-8', errors='replace').read()
src = open('crates/zrn_server/src/server/lua.rs', encoding='utf-8').read().splitlines()
blocks = re.split(r'(?m)^(?=error\[)', t)
lines = []
for b in blocks:
    if 'E0631' not in b:
        continue
    loc = re.search(r'--> crates\\zrn_server\\src\\server\\lua\.rs:(\d+):', b)
    if loc:
        lines.append(int(loc.group(1)))
print('E0631 lines:', len(lines))
# show the closure snippets with 1-tuple third param
for l in lines:
    s = src[l-1]
    # find all Access::new closures
    for m in re.finditer(r'Access::new\(\|([^|]*)\|', s):
        params = m.group(1)
        if ',' in params and params.count(',') >= 2:
            print(l, '|', params)
