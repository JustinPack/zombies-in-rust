"""Fixes for nesting/fields/identity/progression errors. Idempotent."""
import sys, pathlib
root = pathlib.Path(sys.argv[1]) / 'crates/zrn_server/src/server'
edits = [
 ('inventory/loot/nesting.rs',
  'self.defs.has_volumes(self.id) {\n                    spawn.issue=Some(self.defs.draw_volume(self.id,',
  'self.defs.has_volumes(item.registry) {\n                    spawn.issue=Some(self.defs.draw_volume(item.registry,'),
 ('inventory/storage/fields.rs',
  '                    p.notify(prior.frame(who.online(), id, parent, &state));\n                    return Ok(false);',
  '                    self.live[i].notify(prior.frame(who.online(), id, parent, &state));\n                    return Ok(false);'),
 ('lua/character/identity.rs',
  'let selected=value.as_ref().map(|_| 1u8);\nlet wanted=',
  'let mut selected=value.as_ref().map(|_| 1u8);\nlet wanted='),
 ('survival/progression.rs',
  'practice.awards == [0; 3]', 'practice.awards == [0; 5]'),
]
for rel, old, new in edits:
    p = root / rel; t = p.read_text(encoding='utf-8')
    if new in t: print('already', rel); continue
    n = t.count(old); assert n == 1, (rel, n)
    p.write_text(t.replace(old, new), encoding='utf-8'); print('fixed', rel)
