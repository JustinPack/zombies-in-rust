import re, sys, collections
path = sys.argv[1] if len(sys.argv) > 1 else 'logs/build1.log'
t = open(path, encoding='utf-8', errors='replace').read()
# split into blocks starting with error[
blocks = re.split(r'(?m)^(?=error\[)', t)
errs = []
for b in blocks:
    m = re.match(r'error\[(E\d+)\]: (.*)', b)
    if not m:
        continue
    code, msg = m.group(1), m.group(2).strip()
    loc = re.search(r'--> ([^\n]+)', b)
    errs.append((code, msg, loc.group(1).strip() if loc else '', b))
print('total errors:', len(errs))
c = collections.Counter(e[0] for e in errs)
for k, v in c.most_common():
    print(f'  {v:4d} {k}')
# group by file
files = collections.Counter(e[2].split(':')[0] for e in errs)
print('by file:')
for k, v in files.most_common():
    print(f'  {v:4d} {k}')
if len(sys.argv) > 2 and sys.argv[2] == 'detail':
    for code, msg, loc, b in errs:
        print('=' * 70)
        print(loc, code, msg)
        print(b[:1500])
