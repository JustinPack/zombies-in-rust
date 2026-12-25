p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
i = s.find('last_f32')
print(i, repr(s[i-20:i+80]))
j = s.find('fn read_i32_ref')
print(j, repr(s[j-20:j+200]))
