import json
s = json.load(open('logs/migrated_specs.json'))
seen = set()
for n, sp in s.items():
    for e in sp:
        r = e.get('ret') or ''
        if e.get('closure') and 'Dispatch<' in r:
            seen.add(r)
for r in sorted(seen):
    print(r)
