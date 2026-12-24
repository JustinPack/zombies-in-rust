//! Offline-only PZSTART1 writer for the fixed v251 server starter.
//! Use the dictionary and clock from the authenticated world. There is no
//! player save, client packet, enrollment or Java bootstrap input.
use super::*;
use crate::prepared_terrain::PREPARED_SPAWN;
use crate::server::preparation::publish_new;
use crate::server::{inventory::Definitions, stock::Assets, survival};

pub(super) const KIT: [&str; 3] = ["Tshirt_PoloTINT", "Trousers_Denim", "Shoes_Black"];
const VOICE: i32 = 0;
const PARTS: i32 = 17;
const COLOR: [f32; 3] = [1.; 3];

fn floats(out: &mut Vec<u8>, values: impl IntoIterator<Item = f32>) {
    for n in values {
        out.extend(n.to_be_bytes());
    }
}

fn block(out: &mut Vec<u8>, data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
}

fn descriptor_prefix(center: [f32; 3]) -> Vec<u8> {
    let mut head = vec![1, 1]; // serialized moving object, Player
    floats(&mut head, [0., 0.]); // offsets
    floats(&mut head, center);
    head.extend(2i32.to_be_bytes()); // facing west
    head.extend([0, 1]); // no mod table, has descriptor
    head.extend(10000i32.to_be_bytes()); // personalized with the owner ID
    head
}

fn descriptor_tail(out: &mut Vec<u8>, female: bool) {
    put_text(out, if female { "Kate" } else { "Male" });
    out.extend(i32::from(female).to_be_bytes());
    put_text(out, "base:unemployed");
    out.extend(0u32.to_be_bytes()); // extras
    out.extend(0u32.to_be_bytes()); // boosts set during character creation
    put_text(out, if female { "VoiceFemale" } else { "VoiceMale" });
    out.extend(0f32.to_be_bytes());
    out.extend(VOICE.to_be_bytes());
    // HumanVisual permits unset style and texture choices. Each clean
    // surface includes the back in addition to the 17 injury locations.
    out.extend([0, 255, 255, 255]);
    for _ in 0..3 {
        out.push(18);
        out.extend([0; 18]);
    }
    out.push(0); // body visuals
    put_text(out, ""); // unattached hair
    out.push(0); // no secondary colors
}

fn wardrobe(out: &mut Vec<u8>, ids: [u16; 3], hour: f32) {
    put_text(out, "none");
    out.push(1);
    out.extend((KIT.len() as u16).to_be_bytes());
    for (slot, name) in KIT.into_iter().enumerate() {
        let mut item = ids[slot].to_be_bytes().to_vec();
        item.push(255);
        item.extend((slot as i32 + 1).to_be_bytes());
        item.push(0x48); // visual and extended header
        item.push(0); // no overrides on the script visual
        put_text(&mut item, &format!("Base.{name}"));
        put_text(&mut item, "");
        put_text(&mut item, name);
        item.extend([0; 6]); // blood, dirt, holes and three patch arrays
        item.extend(0x0200_0000u32.to_be_bytes()); // initialized
        if hour == 0. {
            item.push(0);
        } else {
            item.push(16); // last wetness update
            item.extend(hour.to_be_bytes());
        }
        out.extend(1u32.to_be_bytes()); // singleton compressed group
        block(out, &item);
    }
    out.push(0); // never looted
    out.extend(50i32.to_be_bytes());
}

fn health(out: &mut Vec<u8>) {
    let mut stats = [0f32; 24];
    for i in [3, 10, 15] {
        stats[i] = 1.; // endurance, morale, sanity
    }
    stats[18] = 37.;
    floats(out, stats);
    for _ in 0..PARTS {
        out.extend([0; 8]); // no injuries, dressing or infection
        out.extend(100f32.to_be_bytes());
        out.push(0);
        floats(out, [0.; 7]); // injury timers, treatment and pain
        out.extend([0, 1, 0]); // glass, dressing XP, stitched
        out.extend(0f32.to_be_bytes());
        out.extend([1, 1]); // stitch and splint XP
        out.extend(0f32.to_be_bytes()); // fracture
        out.extend([0, 0]); // no splint or embedded object
        out.extend(0f32.to_be_bytes());
        out.push(0);
        out.extend(0f32.to_be_bytes());
        put_text(out, ""); // splint type
        put_text(out, ""); // bandage type
        floats(out, [0.; 6]); // repeated cut timer, wetness, stiffness and poultices
    }
    out.extend(0f32.to_be_bytes());
    out.push(0);
    out.extend(0f32.to_be_bytes());
    out.extend((-1i32).to_be_bytes()); // symptom timer
    out.push(0);
    floats(out, [0., 0., 0., -1., -1., 0.]);
    out.push(1); // initialized thermoregulator
    floats(out, [37., 1.5, 1.5, 1.5, 0., 0., 0., 0., 0.]);
    out.extend(PARTS.to_be_bytes());
    for index in 0..PARTS {
        out.extend(index.to_be_bytes());
        floats(out, [37., 33., 0., 0., 0., 0., 0., 0., 0.]);
    }
}

fn character(out: &mut Vec<u8>) {
    out.push(0); // awake
    out.extend((-1f32).to_be_bytes());
    health(out);
    // Empty trait table, global XP state, XP, level and multiplier maps.
    // The admission path prices the requested build and seeds passive skills.
    out.extend(0u32.to_be_bytes());
    out.extend(0f32.to_be_bytes());
    for _ in 0..5 {
        out.extend(0i32.to_be_bytes());
    }
    out.extend((-1i32).to_be_bytes());
    out.extend((-1i32).to_be_bytes());
    out.push(0); // on fire
    floats(out, [0.; 8]); // medication
    out.extend(0i32.to_be_bytes()); // reading progress
    out.extend(0f32.to_be_bytes());
    out.extend(0i32.to_be_bytes()); // recipes
    out.extend(0i32.to_be_bytes()); // last hour slept
    floats(out, [0.; 3]); // smoke and growth
    out.extend([0; 15]); // no privileges or active movement flags
    out.extend(0i32.to_be_bytes()); // completed literature
    out.extend(0i32.to_be_bytes()); // print media
    out.extend(0i64.to_be_bytes()); // last animal interaction
    out.extend(0i32.to_be_bytes()); // no selected cheats
}

fn player(out: &mut Vec<u8>) {
    out.extend(0f64.to_be_bytes());
    out.extend(0i32.to_be_bytes()); // zombie kills
    out.extend(worn_table(7));
    out.extend((-1i16).to_be_bytes());
    out.extend((-1i16).to_be_bytes());
    out.extend(0i32.to_be_bytes()); // survivor kills
    floats(out, [800., 0., 0., 0., 80.]);
    out.push(0); // chat mute
    put_text(out, "");
    floats(out, COLOR);
    put_text(out, "");
    out.extend([1, 0, 1, 0, 0]); // tag, faction, auto drink, flags, vehicle
    out.extend(0i32.to_be_bytes()); // mechanics
    for _ in 0..5 {
        out.extend(0i32.to_be_bytes()); // fitness collections
    }
    out.extend(0i16.to_be_bytes()); // read books
    out.extend(0i16.to_be_bytes()); // media lines
    out.push(VOICE as u8);
    out.extend(0i32.to_be_bytes()); // crafting history
}

fn announcement(center: [f32; 3]) -> [Vec<u8>; 4] {
    // The online ID, position, username, descriptor, role and progress
    // are substituted by the live connection writer.
    let mut prefix = 0i32.to_be_bytes().to_vec();
    floats(&mut prefix, center);
    let mut safety = vec![1, 1];
    floats(&mut safety, [0., 0.]);
    let mut tag = vec![0];
    put_text(&mut tag, "");
    floats(&mut tag, COLOR);
    tag.extend(0f64.to_be_bytes());
    tag.extend(0i32.to_be_bytes());
    let mut tail = Vec::new();
    floats(&mut tail, COLOR);
    tail.extend([1, 0, 1]);
    for _ in 0..4 {
        tail.extend(0i32.to_be_bytes()); // attachments and three initial remote levels
    }
    [prefix, safety, tag, tail]
}

pub(in crate::server) fn assemble(assets: &Assets, fingerprint: &[u8; 32]) -> io::Result<Vec<u8>> {
    let [x, y, z] = assets.spawn_tile();
    if (x, y, z) != PREPARED_SPAWN {
        return Err(io::Error::other(
            "starter requires the fixed prepared spawn",
        ));
    }
    let center = [x as f32 + 0.5, y as f32 + 0.5, z as f32];
    let hour = assets.clock_rules()?.initial_hour();
    let ids = Definitions::starter_registry(assets.dictionary(), KIT).ok_or_else(|| {
        io::Error::other("missing or ambiguous starter wardrobe in world dictionary")
    })?;
    let mut pack = b"PZSTART1".to_vec();
    pack.extend_from_slice(fingerprint);
    let head = descriptor_prefix(center);
    for female in [false, true] {
        let mut tail = Vec::new();
        descriptor_tail(&mut tail, female);
        wardrobe(&mut tail, ids, hour);
        character(&mut tail);
        player(&mut tail);
        block(&mut pack, &head);
        block(&mut pack, &tail);
        if !female {
            for field in announcement(center) {
                block(&mut pack, &field);
            }
        }
        // Reuse the production ownership, hydration and outfit readers
        // before making this representation available for enrollment.
        let mut body = head.clone();
        put_text(&mut body, "Pat");
        put_text(&mut body, "Lee");
        body.extend(tail);
        survival::character_info(&body)?;
        Garments::from_kit(&body).ok_or_else(bad)?;
    }
    let sum = digest(&SHA256, &pack);
    pack.extend_from_slice(sum.as_ref());
    Starter::decode(&pack, fingerprint)?.verify_inventory()?;
    Ok(pack)
}

/// Create a fresh private stock-starter.data from a pinned PZDATA06 directory.
/// Publish the finished file with a no-replace link on the same filesystem.
pub fn prepare_starter(dir: &Path, fingerprint: [u8; 32], target: &Path) -> io::Result<[u8; 32]> {
    let assets = Assets::load(dir, &fingerprint)?;
    let pack = assemble(&assets, &fingerprint)?;
    publish_new(target, &pack)
}
