//! Only the two per-world identities select these item flags. Never infer
//! the world's choice from an item image supplied by a peer.
use super::super::invalid;
use ring::digest::{Context, SHA256};
use std::{
    io::{self, Read},
    path::Path,
};

pub(in crate::server::inventory) struct WildSelection {
    berry: String,
    mushroom: String,
    digest: [u8; 32],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::server::inventory) enum Kind {
    Berry,
    Mushroom,
}

fn family(name: &str) -> Option<Kind> {
    match name {
        "BerryPoisonIvy" => Some(Kind::Berry),
        _ if matches!(
            name.strip_prefix("BerryGeneric").map(str::as_bytes),
            Some([b'1'..=b'5'])
        ) =>
        {
            Some(Kind::Berry)
        }
        _ if matches!(
            name.strip_prefix("MushroomGeneric").map(str::as_bytes),
            Some([b'1'..=b'7'])
        ) =>
        {
            Some(Kind::Mushroom)
        }
        _ => None,
    }
}
impl WildSelection {
    pub(in crate::server::inventory) fn check(
        &self,
        assets: &crate::server::Assets,
    ) -> io::Result<()> {
        if let Some((berry, mushroom)) = assets.wild_food()
            && berry.strip_prefix("Base.") == Some(self.berry.as_str())
            && mushroom.strip_prefix("Base.") == Some(self.mushroom.as_str())
        {
            return Ok(());
        }
        Err(io::Error::other("wild food identities differ from the world"))
    }
    pub(in crate::server::inventory) fn load(dir: &Path, foods: bool) -> io::Result<Option<Self>> {
        let path = dir.join("wild-food.txt");
        if !path.try_exists()? {
            return Ok(None);
        }
        let mut data = String::new();
        std::fs::File::open(path)?
            .take(257)
            .read_to_string(&mut data)?;
        let mut lines = data.lines();
        if data.len() > 256 || !foods || lines.next() != Some("PZ-WILD-251.1") {
            return Err(invalid());
        }
        let mut name = |kind| {
            lines
                .next()
                .and_then(|s| s.strip_prefix("Base."))
                .filter(|s| family(s) == Some(kind))
                .map(str::to_owned)
                .ok_or_else(invalid)
        };
        let berry = name(Kind::Berry)?;
        let mushroom = name(Kind::Mushroom)?;
        if lines.next().is_some() {
            return Err(invalid());
        }
        Ok(Some(Self {
            berry,
            mushroom,
            digest: ring::digest::digest(&SHA256, data.as_bytes())
                .as_ref()
                .try_into()
                .unwrap(),
        }))
    }
    pub(in crate::server::inventory) fn bind(&self, hash: &mut Context) {
        hash.update(b"stock-wild-food-v1");
        hash.update(&self.digest);
    }
    pub(in crate::server::inventory) fn names(&self) -> [&str; 2] {
        [&self.berry, &self.mushroom]
    }
    pub(in crate::server::inventory) fn select(&self, name: &str) -> Option<WildFood> {
        Some(WildFood {
            kind: family(name)?,
            selected: self.berry == name || self.mushroom == name,
        })
    }
}
#[derive(Clone, Copy)]
pub(in crate::server::inventory) struct WildFood {
    kind: Kind,
    selected: bool,
}
impl WildFood {
    pub(super) fn definition_type(self) -> &'static str {
        match self.kind {
            Kind::Berry => "Berry",
            Kind::Mushroom => "Mushroom",
        }
    }
}

impl super::Food {
    pub(in crate::server) fn wild_power(&self) -> u8 {
        match self.wild.filter(|v| v.selected).map(|v| v.kind) {
            Some(Kind::Berry) => 5,
            Some(Kind::Mushroom) => 10,
            None => 0,
        }
    }
    pub(in crate::server) fn detection_level(&self) -> i8 {
        match self.wild_power() {
            5 => 1,
            10 => 2,
            _ => -1,
        }
    }
    pub(in crate::server) fn herbalist_type(&self) -> Option<&'static str> {
        self.wild.map(WildFood::definition_type)
    }
}
