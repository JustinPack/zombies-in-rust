"""Fix calls that pass arguments to zero-argument stub functions in native_methods.rs,
and silence lint noise from generated code. Idempotent."""
import re, sys
ROOT = 'work/build/zomboid-rust-native/crates/zrn_native_methods/src/'
NMF = ROOT + 'native_methods.rs'
t = open(NMF, encoding='utf-8').read()

zero = set(re.findall(r'pub fn (migrated_\w+)\(\s*\)\s*->\s*\(\)', t))
for a, b in re.findall(r'use self::(migrated_\w+) as (migrated_\w+);', t):
    if a in zero: zero.add(b)
defs = {n: len(re.findall(rf'\bfn {n}\b', t)) for n in zero}
multi = [n for n, c in defs.items() if c > 1]

out, i, fixed = [], 0, []
pat = re.compile(r'\b(migrated_\w+)\(')
while True:
    m = pat.search(t, i)
    if not m: out.append(t[i:]); break
    name, s = m.group(1), m.end()
    # skip definitions
    if t[max(0, m.start()-3):m.start()] == 'fn ' or name not in zero:
        out.append(t[i:s]); i = s; continue
    d, j = 1, s
    while d:
        c = t[j]; d += c in '([{'; d -= c in ')]}'; j += 1
    args = t[s:j-1].strip()
    if not args:
        out.append(t[i:j]); i = j; continue
    line = t.count('\n', 0, m.start()) + 1
    fixed.append((line, name))
    out.append(t[i:m.start()] + f'{{ let _ = ({args},); {name}() }}')
    i = j
t2 = ''.join(out)
open(NMF, 'w', encoding='utf-8').write(t2)

lib = ROOT + 'lib.rs'
L = open(lib, encoding='utf-8').read()
attr = '#![allow(unused_parens, unused_variables)] // generated code in native_methods.rs\n'
if attr not in L:
    open(lib, 'w', encoding='utf-8').write(attr + L)

print('zero-arg stubs:', len(zero), '| names defined more than once:', multi)
print('calls fixed:', len(fixed))
for l, n in fixed: print(' line', l, n)
# verify: no zero-arg stub is called with arguments anymore
bad = [m.group(1) for m in re.finditer(r'\b(migrated_\w+)\(\s*[^)\s]', t2)
       if m.group(1) in zero and t2[max(0,m.start()-3):m.start()] != 'fn ']
print('remaining bad calls:', len(bad))
