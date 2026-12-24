import os, re

pasted_errors = """
crates\zrn_server\src\server\lua\foraging.rs:1:13: error[E0432]: unresolved import `super::ConnectionPlayer`: no `ConnectionPlayer` in `server::lua`
crates\zrn_server\src\server\safehouses.rs:324:23: error[E0425]: cannot find type `Position` in this scope: not found in this scope
crates\zrn_server\src\server\safehouses.rs:335:62: error[E0425]: cannot find type `Position` in this scope: not found in this scope
crates\zrn_server\src\server\safehouses.rs:363:13: error[E0433]: cannot find module or crate `survival` in this scope: use of unresolved module or unlinked crate `survival`
crates\zrn_server\src\server\safehouses.rs:373:35: error[E0425]: cannot find function `standing` in this scope: not found in this scope
crates\zrn_server\src\server\inventory\hands.rs:188:17: error[E0433]: cannot find module or crate `meals` in this scope: use of unresolved module or unlinked crate `meals`
crates\zrn_server\src\server\inventory\loot\nesting.rs:217:49: error[E0425]: cannot find value `registry` in this scope: not found in this scope
crates\zrn_server\src\server\inventory\loot\nesting.rs:218:60: error[E0425]: cannot find value `registry` in this scope: not found in this scope
crates\zrn_server\src\server\inventory\transfer.rs:946:83: error[E0433]: cannot find module or crate `meals` in this scope: use of unresolved module or unlinked crate `meals`
crates\zrn_server\src\server\lua\time.rs:12489:22: error[E0433]: cannot find module or crate `crc32fast` in this scope: use of unresolved module or unlinked crate `crc32fast`
crates\zrn_server\src\server\mod.rs:749:24: error[E0425]: cannot find function `free_login_slot` in this scope: not found in this scope
crates\zrn_server\src\server\inventory\storage\floor\expiry.rs:226:32: error[E0603]: function `towel_stats` is private: private function
crates\zrn_server\src\server\safehouses.rs:457:31: error[E0624]: method `inventory_actor` is private: private method
crates\zrn_server\src\server\userlog.rs:113:33: error[E0624]: method `account_id` is private: private method
crates\zrn_server\src\server\tickets.rs:198:45: error[E0624]: method `account_id` is private: private method
crates\zrn_server\src\server\fleet\lighting.rs:206:27: error[E0624]: method `active_for` is private: private method
crates\zrn_server\src\server\fleet\cargo_doors.rs:266:27: error[E0624]: method `active_for` is private: private method
crates\zrn_server\src\server\inventory\loot\tables.rs:118:9: error[E0277]: the `?` operator can only be applied to values that implement `Try`: the `?` operator cannot be applied to type `()`
crates\zrn_server\src\server\lua\character\identity.rs:42708:63: error[E0433]: cannot find module or crate `crc32fast` in this scope: use of unresolved module or unlinked crate `crc32fast`
crates\zrn_server\src\server\lua\script_factory.rs:509:14: error[E0282]: type annotations needed
crates\zrn_server\src\server\lua\foraging.rs:177:36: error[E0616]: field `actor` of struct `Recipient` is private: private field
crates\zrn_server\src\server\lua\street_data.rs:14:47: error[E0433]: cannot find module or crate `crc32fast` in this scope: use of unresolved module or unlinked crate `crc32fast`
crates\zrn_server\src\server\lua\attributes.rs:247:21: error[E0593]: closure is expected to take 2 arguments, but it takes 3 arguments: expected closure that takes 2 arguments
crates\zrn_server\src\server\lua.rs:1973:60: error[E0624]: method `inventory_actor` is private: private method
crates\zrn_server\src\server\lua.rs:11181:120: error[E0609]: no field `arrays` on type `&mut MultiFieldView`: unknown field
"""

print("Categories in pasted errors:")
# Let's inspect some of these files in the workspace
ROOT = 'work/build/zomboid-rust-native/'

# 1. crc32fast
print("1. crc32fast missing dependency")

# 2. foraging.rs line 1
foraging_p = ROOT + 'crates/zrn_server/src/server/lua/foraging.rs'
if os.path.exists(foraging_p):
    with open(foraging_p) as f:
        print("foraging.rs head:")
        for _ in range(10): print(f.readline(), end='')

# 3. safehouses.rs
safehouses_p = ROOT + 'crates/zrn_server/src/server/safehouses.rs'
if os.path.exists(safehouses_p):
    with open(safehouses_p) as f:
        lines = f.readlines()
        print(f"safehouses.rs line 320-340:")
        for l in lines[320:340]: print(l, end='')
