import re
p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
pat = re.compile(r'Access::new\(\|v: &mut MultiFieldView, handle\| \{ v\.(\w+)(?:::<[^>]*>)?\(([^)]*)\) \}\)')
from collections import Counter
c = Counter()
for m in pat.finditer(s):
    c[m.group(1)] += 1
for k, v in c.most_common():
    print(k, v)
