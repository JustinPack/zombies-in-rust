p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
old = '|v: &mut LiteralValueView, text|'
new = "|v: &mut LiteralValueView, text: &'static str|"
print('count:', s.count(old))
s = s.replace(old, new)
open(p, 'w', encoding='utf-8').write(s)
