import re

p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()

helpers = '''
    fn dispatch_read_handle_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<Dispatch<&'a Option<usize>, Option<usize>>> {
        move |v, handle| Ok(crate::native_methods::Dispatch::Local(v.read_handle_ref(key, handle)?))
    }
    fn dispatch_read_bool_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<Dispatch<&'a bool, bool>> {
        move |v, handle| Ok(crate::native_methods::Dispatch::Local(v.read_bool_ref(key, handle)?))
    }
    fn dispatch_read_f32_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<Dispatch<&'a f32, f32>> {
        move |v, handle| Ok(crate::native_methods::Dispatch::Local(v.read_f32_ref(key, handle)?))
    }
    fn dispatch_read_handle_ref_mut_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize, Option<usize>) -> mlua::Result<Dispatch<&'a mut Option<usize>, ()>> {
        move |v, handle, _value| Ok(crate::native_methods::Dispatch::Local(v.read_handle_ref_mut(key, handle)?))
    }
    fn dispatch_write_bool_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize, bool) -> mlua::Result<Dispatch<&'a mut bool, ()>> {
        move |v, handle, _value| Ok(crate::native_methods::Dispatch::Local(v.write_bool_ref(key, handle)?))
    }
    fn dispatch_write_i64_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize, i64) -> mlua::Result<Dispatch<&'a mut i64, ()>> {
        move |v, handle, _value| Ok(crate::native_methods::Dispatch::Local(v.write_i64_ref(key, handle)?))
    }
'''

marker = "    fn array_mut_and_accept_closure() -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<(&'a mut [Option<usize>], &'a dyn Fn(usize) -> bool)> {\n        |v, handle| v.array_mut_and_accept(handle)\n    }\n"
idx = s.find(marker)
assert idx != -1
s = s[:idx + len(marker)] + helpers + s[idx + len(marker):]

two_param = ['read_handle_ref', 'read_bool_ref', 'read_f32_ref']
three_param = ['read_handle_ref_mut', 'write_bool_ref', 'write_i64_ref']

n = 0
for m in two_param:
    pat = re.compile(r'Access::new\(\|v: &mut MultiFieldView, handle\| \{ Ok\(crate::native_methods::Dispatch::Local\(v\.' + m + r'\("([^"]+)", handle\)\?\)\) \}\)')
    s, k = pat.subn(lambda mm, m=m: f'Access::new(dispatch_{m}_closure("{mm.group(1)}"))', s)
    n += k
for m in three_param:
    pat = re.compile(r'Access::new\(\|v: &mut MultiFieldView, handle, value\| \{ Ok\(crate::native_methods::Dispatch::Local\(v\.' + m + r'\("([^"]+)", handle\)\?\)\) \}\)')
    s, k = pat.subn(lambda mm, m=m: f'Access::new(dispatch_{m}_closure("{mm.group(1)}"))', s)
    n += k

open(p, 'w', encoding='utf-8').write(s)
print('replaced:', n)
