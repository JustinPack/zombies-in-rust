p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()

old_impl = """            impl SlotArrayView {
                fn f_array_mut(&mut self, handle: usize) -> mlua::Result<&mut [f32]> {
                    Ok(self.arrays.get_mut(handle).map(|v| v.as_mut_slice()).unwrap_or(&mut []))
                }
            }"""
new_impl = """            impl SlotArrayView {
                fn f_array_mut(&mut self, handle: usize) -> mlua::Result<&mut [f32]> {
                    Ok(self.arrays.get_mut(handle).map(|v| v.as_mut_slice()).unwrap_or(&mut []))
                }
                fn closure() -> impl for<'a> FnMut(&'a mut SlotArrayView, usize) -> mlua::Result<&'a mut [f32]> {
                    |v, handle| v.f_array_mut(handle)
                }
            }"""
print('impls:', s.count(old_impl))
s = s.replace(old_impl, new_impl)

old_closure = "crate::native_methods::Access::new(|v: &mut SlotArrayView, handle| { v.f_array_mut(handle) })"
new_closure = "crate::native_methods::Access::new(SlotArrayView::closure())"
print('closures:', s.count(old_closure))
s = s.replace(old_closure, new_closure)
open(p, 'w', encoding='utf-8').write(s)
