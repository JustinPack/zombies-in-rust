import re, collections, sys
t = open('logs/build1.log', encoding='utf-8', errors='replace').read()
blocks = re.split(r'(?m)^(?=error\[)', t)
pairs = collections.Counter()
for b in blocks:
    if 'E0631' not in b:
        continue
    e = re.search(r'expected closure signature `([^`]+)`', b)
    f = re.search(r'found closure signature `([^`]+)`', b)
    if e and f:
        pairs[(e.group(1), f.group(1))] += 1
for (a, b), n in pairs.most_common(50):
    print(n, '|EXP|', a, '|FOUND|', b)
