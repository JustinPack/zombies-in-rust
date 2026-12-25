p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
repls = [
    ("crate::native_methods::migrated_b91ab78833488237aa45(arg0, arg1, crate::native_methods::Access::new(arg2))",
     "crate::native_methods::migrated_b91ab78833488237aa45(arg0, arg1, arg2)"),
    ("crate::native_methods::migrated_bc3c52e12925da566bdd(arg0, arg1, crate::native_methods::Access::new(arg2))",
     "crate::native_methods::migrated_bc3c52e12925da566bdd(arg0, arg1, arg2)"),
    ("crate::native_methods::migrated_1cb77d12640369066653(crate::native_methods::Access::new(arg0), crate::native_methods::Access::new(arg1))",
     "crate::native_methods::migrated_1cb77d12640369066653(arg0, arg1)"),
]
for old, new in repls:
    print(s.count(old), old[:60])
    s = s.replace(old, new)
open(p, 'w', encoding='utf-8').write(s)
