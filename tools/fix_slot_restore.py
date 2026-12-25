p = 'crates/zrn_server/src/server/lua.rs'
lines = open(p, encoding='utf-8').read().split('\n')
for i, line in enumerate(lines):
    if 'Access::new(|v: &mut MultiFieldView, handle| -> mlua::Result<&mut [f32]> { v.f_array_mut(handle) })' in line:
        # check if this belongs to a SlotArrayView migrated call (previous line has SlotArrayView)
        prev = lines[i - 1] if i > 0 else ''
        if 'SlotArrayView' in prev:
            lines[i] = line.replace('&mut MultiFieldView', '&mut SlotArrayView')
            print('fixed line', i + 1)
open(p, 'w', encoding='utf-8').write('\n'.join(lines))
