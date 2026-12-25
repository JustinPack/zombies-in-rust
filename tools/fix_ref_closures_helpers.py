import re

p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()

helpers = '''
    fn read_handle_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a Option<usize>> {
        move |v, handle| v.read_handle_ref(key, handle)
    }
    fn read_handle_ref_mut_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a mut Option<usize>> {
        move |v, handle| v.read_handle_ref_mut(key, handle)
    }
    fn read_bool_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a bool> {
        move |v, handle| v.read_bool_ref(key, handle)
    }
    fn read_i32_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a i32> {
        move |v, handle| v.read_i32_ref(key, handle)
    }
    fn read_f32_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a f32> {
        move |v, handle| v.read_f32_ref(key, handle)
    }
    fn read_f64_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a f64> {
        move |v, handle| v.read_f64_ref(key, handle)
    }
    fn read_i64_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a i64> {
        move |v, handle| v.read_i64_ref(key, handle)
    }
    fn write_bool_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a mut bool> {
        move |v, handle| v.write_bool_ref(key, handle)
    }
    fn write_i32_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a mut i32> {
        move |v, handle| v.write_i32_ref(key, handle)
    }
    fn write_f32_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a mut f32> {
        move |v, handle| v.write_f32_ref(key, handle)
    }
    fn write_f64_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a mut f64> {
        move |v, handle| v.write_f64_ref(key, handle)
    }
    fn write_i64_ref_closure(key: &'static str) -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a mut i64> {
        move |v, handle| v.write_i64_ref(key, handle)
    }
    fn array_ref_closure() -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a [Option<usize>]> {
        |v, handle| v.array_ref(handle)
    }
    fn i_array_ref_closure() -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a [i32]> {
        |v, handle| v.i_array_ref(handle)
    }
    fn i_array_mut_closure() -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a mut [i32]> {
        |v, handle| v.i_array_mut(handle)
    }
    fn f_array_ref_closure() -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a [f32]> {
        |v, handle| v.f_array_ref(handle)
    }
    fn f_array_mut_closure() -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a mut [f32]> {
        |v, handle| v.f_array_mut(handle)
    }
    fn d_array_ref_closure() -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a [f64]> {
        |v, handle| v.d_array_ref(handle)
    }
    fn d_array_mut_closure() -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<&'a mut [f64]> {
        |v, handle| v.d_array_mut(handle)
    }
    fn array_mut_and_accept_closure() -> impl for<'a> FnMut(&'a mut MultiFieldView, usize) -> mlua::Result<(&'a mut [Option<usize>], &'a dyn Fn(usize) -> bool)> {
        |v, handle| v.array_mut_and_accept(handle)
    }
'''

# insert helpers after the MultiFieldView impl closing brace
marker = "            Ok(self.d_arrays.get(&handle).map(|v| v.as_slice()).unwrap_or(&[]))\n        }\n    }\n"
idx = s.find(marker)
assert idx != -1
s = s[:idx + len(marker)] + helpers + s[idx + len(marker):]

# replace closures
field_methods = ['read_handle_ref', 'read_handle_ref_mut', 'read_bool_ref', 'read_i32_ref',
                 'read_f32_ref', 'read_f64_ref', 'read_i64_ref', 'write_bool_ref',
                 'write_i32_ref', 'write_f32_ref', 'write_f64_ref', 'write_i64_ref']
array_methods = ['array_ref', 'i_array_ref', 'i_array_mut', 'f_array_ref', 'f_array_mut',
                 'd_array_ref', 'd_array_mut', 'array_mut_and_accept']

n = 0
for m in field_methods:
    pat = re.compile(r'Access::new\(\|v: &mut MultiFieldView, handle\| \{ v\.' + m + r'\("([^"]+)", handle\) \}\)')
    s, k = pat.subn(lambda mm, m=m: f'Access::new({m}_closure("{mm.group(1)}"))', s)
    n += k
for m in array_methods:
    pat = re.compile(r'Access::new\(\|v: &mut MultiFieldView, handle\| \{ v\.' + m + r'\(handle\) \}\)')
    s, k = pat.subn(lambda mm, m=m: f'Access::new({m}_closure())', s)
    n += k

open(p, 'w', encoding='utf-8').write(s)
print('replaced:', n)
