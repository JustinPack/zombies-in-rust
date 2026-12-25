p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()
old_struct = "            struct SlotArrayView { arrays: Vec<Vec<f32>> }\n"
new_struct = "            struct SlotArrayView { arrays: Vec<Vec<f32>> }\n            impl SlotArrayView {\n                fn f_array_mut(&mut self, handle: usize) -> mlua::Result<&mut [f32]> {\n                    Ok(self.arrays.get_mut(handle).map(|v| v.as_mut_slice()).unwrap_or(&mut []))\n                }\n            }\n"
n = s.count(old_struct)
s = s.replace(old_struct, new_struct)
# change closure param type in SlotArrayView calls
old_closure = "Access::new(|v: &mut MultiFieldView, handle| -> mlua::Result<&mut [f32]> { v.f_array_mut(handle) })"
new_closure = "Access::new(|v: &mut SlotArrayView, handle| -> mlua::Result<&mut [f32]> { v.f_array_mut(handle) })"
m = s.count(old_closure)
s = s.replace(old_closure, new_closure)
print('structs:', n, 'closures:', m)
open(p, 'w', encoding='utf-8').write(s)
