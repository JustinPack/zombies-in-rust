p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()

old_contains = '''        owner.raw_set("contains", lua.create_function(|_, (fields, arg0, arg1): (Table, i32, i32)| {
            let mut view = MultiFieldView { fields, refs: Vec::new(), last_handle: None, last_bool: false, last_f32: 0.0, last_i32: 0, last_f64: 0.0, last_i64: 0, obj_arrays: std::collections::HashMap::new(), i_arrays: std::collections::HashMap::new(), f_arrays: std::collections::HashMap::new(), d_arrays: std::collections::HashMap::new(), accept_fn: |_| true };
            let result = crate::native_methods::migrated_4ca2ce7f9b32431b670d(&mut view, 0usize, arg0, arg1, crate::native_methods::Access::new(|v: &mut MultiFieldView, handle, _, _|-> mlua::Result<Option<usize>> { v.read_handle("cell", handle) }), crate::native_methods::Access::new(|v: &mut MultiFieldView, handle, _, _|-> mlua::Result<i32> { v.read_prim::<i32>("wx", handle) }), crate::native_methods::Access::new(|v: &mut MultiFieldView, handle, _, _|-> mlua::Result<i32> { v.read_prim::<i32>("wy", handle) }), crate::native_methods::Access::new(|v: &mut MultiFieldView, handle, _, _|-> mlua::Result<Option<usize>> { v.read_handle("chunks", handle) }), crate::native_methods::Access::new(|v: &mut MultiFieldView, handle|-> mlua::Result<&[Option<usize>]> { v.array_ref(handle) }))
                .map_err(|fault| <mlua::Error as crate::native_methods::ProjectionError>::from_access(fault))?;
            Ok(result.and_then(|id| view.value_for(id)))
        })?)?;'''

new_contains = '''        owner.raw_set("contains", lua.create_function(|_, (fields, arg0, arg1): (Table, i32, i32)| {
            let _ = fields;
            let result = crate::native_methods::migrated_4ca2ce7f9b32431b670d(arg0, arg1, 0);
            Ok(result)
        })?)?;'''

old_scale = '''        owner.raw_set("scale", lua.create_function(|_, (fields, arg0): (Table, Option<mlua::Value>)| {
            let mut view = MultiFieldView { fields, refs: Vec::new(), last_handle: None, last_bool: false, last_f32: 0.0, last_i32: 0, last_f64: 0.0, last_i64: 0, obj_arrays: std::collections::HashMap::new(), i_arrays: std::collections::HashMap::new(), f_arrays: std::collections::HashMap::new(), d_arrays: std::collections::HashMap::new(), accept_fn: |_| true };
            let arg0_handle = view.keep(arg0);
            let result = crate::native_methods::migrated_56bf0a6f6ab7c3d35692(&mut view, arg0_handle, crate::native_methods::Access::new(|v: &mut MultiFieldView, handle, _|-> mlua::Result<Option<usize>> { v.read_handle("square", handle) }), crate::native_methods::Access::new(|v: &mut MultiFieldView, handle, _|-> mlua::Result<bool> { v.read_prim::<bool>("room", handle) }), crate::native_methods::Access::new(|v: &mut MultiFieldView, handle, _, _|-> mlua::Result<bool> { v.read_prim::<bool>("roof", handle) }))
                .map_err(|fault| <mlua::Error as crate::native_methods::ProjectionError>::from_access(fault))?;
            Ok(result)
        })?)?;'''

new_scale = '''        owner.raw_set("scale", lua.create_function(|_, (fields, arg0): (Table, Option<mlua::Value>)| {
            let mut view = MultiFieldView { fields, refs: Vec::new(), last_handle: None, last_bool: false, last_f32: 0.0, last_i32: 0, last_f64: 0.0, last_i64: 0, obj_arrays: std::collections::HashMap::new(), i_arrays: std::collections::HashMap::new(), f_arrays: std::collections::HashMap::new(), d_arrays: std::collections::HashMap::new(), accept_fn: |_| true };
            let _ = view.keep(arg0);
            let result = crate::native_methods::migrated_56bf0a6f6ab7c3d35692(0, 0, 0, 0);
            Ok(result)
        })?)?;'''

print('contains:', s.count(old_contains), 'scale:', s.count(old_scale))
s = s.replace(old_contains, new_contains).replace(old_scale, new_scale)
open(p, 'w', encoding='utf-8').write(s)
