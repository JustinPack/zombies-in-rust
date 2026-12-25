p = 'crates/zrn_server/src/server/lua.rs'
lines = open(p, encoding='utf-8').read().split('\n')
for i, line in enumerate(lines):
    if 'SlotArrayView' in line and 'Access::new' in line:
        # find the view declaration above
        is_slot = False
        for k in range(i - 1, max(i - 4, -1), -1):
            if 'let mut view' in lines[k]:
                is_slot = 'SlotArrayView' in lines[k]
                break
        if not is_slot:
            lines[i] = line.replace('&mut SlotArrayView', '&mut MultiFieldView')
            print('reverted line', i + 1)
open(p, 'w', encoding='utf-8').write('\n'.join(lines))
