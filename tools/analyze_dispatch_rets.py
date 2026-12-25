import re, json
p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
specs = json.load(open('logs/migrated_specs.json'))

# For each migrated call, find Dispatch Local closures and map method -> ret
from collections import defaultdict
seen = defaultdict(set)
pat = re.compile(r'crate::native_methods::(migrated_\w+)::<[^>]*>\(([^;]*?)\)\s*\.map_err')
for m in re.finditer(r'crate::native_methods::(migrated_\w+)', s):
    name = m.group(1)
    sp = specs.get(name)
    if not sp:
        continue
    # find the closure patterns in the next 2000 chars
    chunk = s[m.end():m.end()+4000]
    for cm in re.finditer(r'Dispatch::Local\(v\.(\w+)\("([^"]+)", handle\)\?\)', chunk):
        seen[cm.group(1)].add(name)
for k, v in seen.items():
    # find ret types for these
    rets = set()
    for name in v:
        for e in specs[name]:
            if e.get('closure') and e.get('ret') and 'Dispatch<' in e['ret']:
                rets.add(e['ret'])
    print(k, sorted(rets))
