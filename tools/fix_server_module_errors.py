import re, os

ROOT = 'work/build/zomboid-rust-native/crates/zrn_server/src/server/'

# 1. foraging.rs: ConnectionPlayer is in crate::server::network_frame
p_foraging = ROOT + 'lua/foraging.rs'
t = open(p_foraging, encoding='utf-8').read()
t = t.replace('use super::{ConnectionPlayer,Function,Host,Table,bad,stock};',
              'use super::{Function,Host,Table,bad,stock};\nuse crate::server::network_frame::ConnectionPlayer;')
open(p_foraging, 'w', encoding='utf-8').write(t)

# 2. safehouses.rs: imports Position, survival, standing
p_safe = ROOT + 'safehouses.rs'
t = open(p_safe, encoding='utf-8').read()
# Add missing imports near top
if 'use crate::world::Position;' not in t:
    t = 'use crate::world::Position;\nuse crate::server::survival;\nuse crate::server::world::standing;\n' + t
open(p_safe, 'w', encoding='utf-8').write(t)

# 3. inventory/hands.rs and inventory/transfer.rs: meals
p_hands = ROOT + 'inventory/hands.rs'
t = open(p_hands, encoding='utf-8').read()
if 'use crate::server::meals;' not in t:
    t = 'use crate::server::meals;\n' + t
open(p_hands, 'w', encoding='utf-8').write(t)

p_xfer = ROOT + 'inventory/transfer.rs'
t = open(p_xfer, encoding='utf-8').read()
if 'use crate::server::meals;' not in t:
    t = 'use crate::server::meals;\n' + t
open(p_xfer, 'w', encoding='utf-8').write(t)

# 4. inventory/loot/nesting.rs: registry variable scope
p_nest = ROOT + 'inventory/loot/nesting.rs'
t = open(p_nest, encoding='utf-8').read()
t = t.replace('self.defs.has_volumes(registry)', 'self.defs.has_volumes(entry.id)')
t = t.replace('self.defs.draw_volume(registry,', 'self.defs.draw_volume(entry.id,')
open(p_nest, 'w', encoding='utf-8').write(t)

# 5. server/mod.rs: free_login_slot from login_queue
p_mod = ROOT + 'mod.rs'
t = open(p_mod, encoding='utf-8').read()
t = t.replace('free_login_slot(', 'login_queue::free_login_slot(')
open(p_mod, 'w', encoding='utf-8').write(t)

# 6. Make towel_stats pub(crate) / pub(super)
p_floor = ROOT + 'inventory/storage/floor.rs'
if os.path.exists(p_floor):
    t = open(p_floor, encoding='utf-8').read()
    t = re.sub(r'\bfn towel_stats\b', 'pub(crate) fn towel_stats', t)
    open(p_floor, 'w', encoding='utf-8').write(t)

# 7. Make inventory_actor, account_id, active_for pub(crate)
for path in [
    ROOT + 'peer.rs',
    ROOT + 'world.rs',
    ROOT + 'trade.rs',
    ROOT + 'inventory.rs'
]:
    if os.path.exists(path):
        t = open(p := path, encoding='utf-8').read()
        t = re.sub(r'fn inventory_actor\b', 'pub(crate) fn inventory_actor', t)
        t = re.sub(r'fn account_id\b', 'pub(crate) fn account_id', t)
        t = re.sub(r'fn active_for\b', 'pub(crate) fn active_for', t)
        open(p, 'w', encoding='utf-8').write(t)

# 8. Check other files for inventory_actor / account_id / active_for definitions
for a, _, fs in os.walk(ROOT):
    for f in fs:
        if f.endswith('.rs'):
            p = os.path.join(a, f)
            t = open(p, encoding='utf-8').read()
            changed = False
            for fn_name in ['inventory_actor', 'account_id', 'active_for', 'towel_stats', 'free_login_slot']:
                if f"fn {fn_name}" in t and f"pub(crate) fn {fn_name}" not in t and f"pub fn {fn_name}" not in t:
                    t = re.sub(rf'\b(pub\(super\)\s+)?fn {fn_name}\b', f'pub(crate) fn {fn_name}', t)
                    changed = True
            # Recipient actor field
            if 'struct Recipient' in t:
                t = re.sub(r'\bactor:\s*', 'pub(crate) actor: ', t)
                changed = True
            if changed:
                open(p, 'w', encoding='utf-8').write(t)

print("Server module fixes applied successfully.")
