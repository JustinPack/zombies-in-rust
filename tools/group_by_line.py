import re, collections, sys
t = open(sys.argv[1] if len(sys.argv) > 1 else 'logs/build1.log', encoding='utf-8', errors='replace').read()
blocks = re.split(r'(?m)^(?=error\[)', t)
locs = collections.Counter()
codes = collections.defaultdict(collections.Counter)
for b in blocks:
    m = re.match(r'error\[(E\d+)\]', b)
    if not m:
        continue
    loc = re.search(r'--> crates\\zrn_server\\src\\server\\lua\.rs:(\d+):', b)
    if loc:
        line = int(loc.group(1))
        locs[line] += 1
        codes[line][m.group(1)] += 1
print('distinct call lines:', len(locs))
for l in sorted(locs):
    print(l, locs[l], dict(codes[l]))
