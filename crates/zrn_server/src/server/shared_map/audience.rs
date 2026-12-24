//! The server has the authenticated account directory. Resolve explicit
//! recipients there and filter before constructing each player's layer
//! table. Faction and safehouse membership are not inferred from names.
use super::*;

#[derive(Clone)]
pub(super) struct Audience {
    flags:u8,
    players:Vec<(OwnerId, String)>,
}

// Persistent lists bind each name to its original principal. The tag is
// deliberately distinct from raw client flags, including all legacy
// public controls which retain their original tag and representation.
const BOUND:u8=0x80;
const EVERYONE:u8=1;
const FACTION:u8=2;
const SAFEHOUSE:u8=4;
const NAMED:u8=8;

impl Audience {
    pub(super) fn read(
        b: &mut &[u8],
        accounts: &HashMap<OwnerId, Record>,
        saved: bool,
    ) -> Option<Self> {
        let (&flags, rest) = b.split_first()?;
        *b = rest;
        // Legacy public rows are 0x01. Other durable audiences
        // carry the binding bit, including legacy 0x88 lists.
        let flags=if saved && flags!=EVERYONE {
            if flags&BOUND==0 || flags==(BOUND|EVERYONE) {return None}
            flags & !BOUND
        } else {flags};
        if flags & !(EVERYONE|FACTION|SAFEHOUSE|NAMED)!=0 {return None}
        if flags&NAMED==0 {return Some(Self{flags,players:Vec::new()})}
        let (&count, rest) = b.split_first()?;
        if !(1..=127).contains(&count) {
            return None;
        }
        *b = rest;
        let mut players = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let name = preparation::map_name(b)?;
            let owner = if saved {
                let (raw, rest) = b.split_at_checked(8)?;
                *b = rest;
                let owner = OwnerId(u64::from_be_bytes(raw.try_into().ok()?));
                if &*accounts.get(&owner)?.account.name != name {
                    return None;
                }
                owner
            } else {
                let mut matches = accounts.iter().filter(|(_, r)| &*r.account.name == name);
                let (&owner, _) = matches.next()?;
                if matches.next().is_some() {
                    return None;
                }
                owner
            };
            if players.iter().any(|(id, _)| *id == owner) {
                return None;
            }
            players.push((owner, name.to_owned()));
        }
        Some(Self{flags,players})
    }
    pub(super) fn write(&self, out: &mut Vec<u8>, saved: bool) {
        out.push(if saved && self.flags!=EVERYONE {BOUND|self.flags} else {self.flags});
        if self.flags&NAMED==0 {return}
        out.push(self.players.len() as u8);
        for (owner,name) in &self.players {
            stock::utf(out,name.as_bytes());
            if saved {out.extend(owner.0.to_be_bytes());}
        }
    }
}
impl Entry {
    pub(super) fn visible(&self, owner: OwnerId, groups:&Groups) -> bool {
        let mask=self.audience.flags;
        let same=|members:&HashMap<OwnerId,u32>| {
            members.get(&self.owner).is_some_and(|a|members.get(&owner)==Some(a))
        };
        self.owner==owner || mask&EVERYONE!=0
            || mask&FACTION!=0 && same(&groups.factions)
            || mask&SAFEHOUSE!=0 && same(&groups.houses)
            || self.audience.players.iter().any(|(id,_)|*id==owner)
    }
}
