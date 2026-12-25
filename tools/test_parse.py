import sys
sys.path.insert(0, 'tools')
import fix_lua_closures as f
arg = 'crate::native_methods::Access::new(|v: &mut MultiFieldView, handle|-> mlua::Result<&Option<usize>> { v.read_handle_ref("material", handle) })'
prefix = 'crate::native_methods::Access::new(|'
print('starts:', arg.startswith(prefix), 'ends:', arg.endswith(')'))
p = arg.find('|', len(prefix))
print('p:', p, repr(arg[len(prefix):p]))
rest = arg[p+1:].strip()
print('rest:', repr(rest))
marker = '-> mlua::Result<'
mi = rest.find(marker)
print('mi:', mi)
