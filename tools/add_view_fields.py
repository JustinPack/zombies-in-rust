p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()

# 1. add last_f64/last_i64 fields
old = "        last_f32: f32,\n        last_i32: i32,\n"
new = "        last_f32: f32,\n        last_i32: i32,\n        last_f64: f64,\n        last_i64: i64,\n"
assert old in s
s = s.replace(old, new, 1)

# 2. add ref methods after read_i32_ref
anchor = """        fn read_i32_ref(&mut self, key: &str, handle: usize) -> mlua::Result<&i32> {
            let table = self.table_clone(handle);
            let value: Option<i32> = table.raw_get(key)?;
            self.last_i32 = value.unwrap_or_default();
            Ok(&self.last_i32)
        }
"""
add = anchor + """        fn read_f64_ref(&mut self, key: &str, handle: usize) -> mlua::Result<&f64> {
            let table = self.table_clone(handle);
            let value: Option<f64> = table.raw_get(key)?;
            self.last_f64 = value.unwrap_or_default();
            Ok(&self.last_f64)
        }
        fn read_i64_ref(&mut self, key: &str, handle: usize) -> mlua::Result<&i64> {
            let table = self.table_clone(handle);
            let value: Option<i64> = table.raw_get(key)?;
            self.last_i64 = value.unwrap_or_default();
            Ok(&self.last_i64)
        }
        fn write_f64_ref(&mut self, key: &str, handle: usize) -> mlua::Result<&mut f64> {
            let table = self.table_clone(handle);
            let value: Option<f64> = table.raw_get(key)?;
            self.last_f64 = value.unwrap_or_default();
            Ok(&mut self.last_f64)
        }
        fn write_i64_ref(&mut self, key: &str, handle: usize) -> mlua::Result<&mut i64> {
            let table = self.table_clone(handle);
            let value: Option<i64> = table.raw_get(key)?;
            self.last_i64 = value.unwrap_or_default();
            Ok(&mut self.last_i64)
        }
"""
assert anchor in s
s = s.replace(anchor, add, 1)

# 3. add f_array_ref after f_array_mut
anchor2 = """        fn f_array_mut(&mut self, handle: usize) -> mlua::Result<&mut [f32]> {
            self.ensure_f_array(handle)?;
            Ok(self.f_arrays.get_mut(&handle).map(|v| v.as_mut_slice()).unwrap_or(&mut []))
        }
"""
add2 = anchor2 + """        fn f_array_ref(&mut self, handle: usize) -> mlua::Result<&[f32]> {
            self.ensure_f_array(handle)?;
            Ok(self.f_arrays.get(&handle).map(|v| v.as_slice()).unwrap_or(&[]))
        }
"""
assert anchor2 in s
s = s.replace(anchor2, add2, 1)

# 4. add d_array_ref after d_array_mut
anchor3 = """        fn d_array_mut(&mut self, handle: usize) -> mlua::Result<&mut [f64]> {
            self.ensure_d_array(handle)?;
            Ok(self.d_arrays.get_mut(&handle).map(|v| v.as_mut_slice()).unwrap_or(&mut []))
        }
"""
add3 = anchor3 + """        fn d_array_ref(&mut self, handle: usize) -> mlua::Result<&[f64]> {
            self.ensure_d_array(handle)?;
            Ok(self.d_arrays.get(&handle).map(|v| v.as_slice()).unwrap_or(&[]))
        }
"""
assert anchor3 in s
s = s.replace(anchor3, add3, 1)

# 5. update all initializers: last_i32: 0, -> add last_f64/last_i64
old_init = "last_f32: 0.0, last_i32: 0,"
new_init = "last_f32: 0.0, last_i32: 0, last_f64: 0.0, last_i64: 0,"
n = s.count(old_init)
s = s.replace(old_init, new_init)
print('struct/methods added; initializers updated:', n)
open(p, 'w', encoding='utf-8').write(s)
