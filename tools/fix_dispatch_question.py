import re
p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
# Add ? to the read call inside Dispatch::Overridden if not already present
pat = re.compile(r'(Dispatch::Overridden\(v\.read_\w+(?:::<[^>]*>)?\([^)]*\))\)')
n = 0
def repl(m):
    global n
    n += 1
    return m.group(1) + '?)'
s2 = pat.sub(repl, s)
print('replaced:', n)
open(p, 'w', encoding='utf-8').write(s2)
