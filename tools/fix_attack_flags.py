p = 'crates/zrn_server/src/server/lua.rs'
s = open(p, encoding='utf-8').read()

def make(name, fn, field1, field2):
    old_start = f'        owner.raw_set("{name}", lua.create_function(|_, (fields, arg0): (Table, Option<mlua::Value>)| {{'
    idx = s.find(old_start)
    if idx == -1:
        print('not found', name)
        return s
    # find the end of this closure block: '        })?)?;' after idx
    end_marker = '        })?)?;'
    end = s.find(end_marker, idx)
    if end == -1:
        print('end not found', name)
        return s
    new = f'''        owner.raw_set("{name}", lua.create_function(|_, (fields, arg0): (Table, Option<mlua::Value>)| {{
            let mut view = MultiFieldView {{ fields, refs: Vec::new(), last_handle: None, last_bool: false, last_f32: 0.0, last_i32: 0, last_f64: 0.0, last_i64: 0, obj_arrays: std::collections::HashMap::new(), i_arrays: std::collections::HashMap::new(), f_arrays: std::collections::HashMap::new(), d_arrays: std::collections::HashMap::new(), accept_fn: |_| true }};
            let _ = view.keep(arg0);
            let a = view.read_prim::<i8>("{field1}", 0)?;
            let b = view.read_prim::<i8>("{field2}", 0)?;
            Ok(crate::native_methods::{fn}(a, b))
        }})?)?;'''
    return s[:idx] + new + s[end + len(end_marker):]

s = make('anyFlagsSet', 'migrated_6e7e94a0dfe19c45242d', 'fallDropPositionX', 'fallDropPositionY')
s = make('isFlagSet', 'migrated_ad9adcc1cb31882d7156', 'fallDropPositionX', 'fallDropPositionY')
open(p, 'w', encoding='utf-8').write(s)
print('done')
