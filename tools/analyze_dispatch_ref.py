import re
from collections import Counter
p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
pat = re.compile(r'Access::new\(\|v: &mut MultiFieldView, handle(?:, (?:value|_))?\| \{ Ok\(crate::native_methods::Dispatch::Local\(v\.(\w+)\("([^"]+)", handle\)\?\)\) \}\)')
c = Counter()
for m in pat.finditer(s):
    c[m.group(1)] += 1
for k, v in c.most_common():
    print(k, v)
print('total', sum(c.values()))
