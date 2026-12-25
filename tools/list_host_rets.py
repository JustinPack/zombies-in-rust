import json, collections
s = json.load(open('logs/migrated_specs.json'))
c = collections.Counter()
for name, specs in s.items():
    for sp in specs:
        if sp.get('closure') and sp.get('host') and sp.get('ret'):
            r = sp['ret'].replace("&'a ", '&').replace('Option<H>', 'Option<usize>')
            c[r] += 1
for r, n in c.most_common(80):
    print(n, '|', r)
