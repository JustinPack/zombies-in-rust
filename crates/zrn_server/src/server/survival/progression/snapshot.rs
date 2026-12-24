//! Reuse the admission's XP tables. List iteration follows the committed
//! v251 record, including explicit zero levels. Extra keys stay in the
//! server profile without becoming new script perks.
use super::*;

pub(in crate::server) struct Descriptor<'a> {
    pub id: i32,
    pub first: &'a str,
    pub last: &'a str,
    pub torso: &'a str,
    pub profession: &'a str,
    pub female: bool,
    pub voice: &'a str,
    pub pitch: f32,
    pub voice_type: i32,
}

pub(in crate::server) struct SkillView<'a> {
    pub image: &'a [u8],
    pub descriptor: Option<Descriptor<'a>>,
    pub total: f32,
    pub level: i32,
    pub previous: i32,
    pub levels: Vec<(&'a str, u8)>,
    pub boosts: Vec<(&'static str, u8)>,
    pub points: Vec<(&'static str, f32)>,
    pub multipliers: Vec<(&'static str, f32, u8, u8)>,
}

fn saved_text<'a>(bytes: &mut &'a [u8]) -> Option<&'a str> {
    std::str::from_utf8(stock::text(bytes, 128)?).ok()
}

fn descriptor<'a>(body: &'a [u8], progress: &Progress) -> Option<Descriptor<'a>> {
    let (_, offset) = starter::Inactivity::prefix(body)?;
    let mut data = body.get(offset..)?;
    let id = stock::int(&mut data)? as i32;
    let first = saved_text(&mut data)?;
    let last = saved_text(&mut data)?;
    let torso = saved_text(&mut data)?;
    let female = match stock::int(&mut data)? {
        0 => false,
        1 => true,
        _ => return None,
    };
    // Extra descriptor fields and selectable professions are outside
    // this admission format. Do not scan an unknown tail for voice data.
    let profession = saved_text(&mut data)?;
    if profession != "base:unemployed" || stock::int(&mut data)? != 0 {
        return None;
    }
    let n = stock::int(&mut data)?;
    if !matches!(n, 0 | 2) {
        return None;
    }
    for _ in 0..n {
        let name = saved_text(&mut data)?;
        if stock::int(&mut data)? != u32::from(progress.training.perk(name)) {
            return None;
        }
    }
    Some(Descriptor {
        id,
        first,
        last,
        torso,
        profession,
        female,
        voice: saved_text(&mut data)?,
        pitch: float(&mut data)?,
        voice_type: stock::int(&mut data)? as i32,
    })
}

impl Progress {
    fn ordered_levels<'a>(&self, xp: &'a [u8]) -> Option<Vec<(&'a str, u8)>> {
        let mut data = xp.strip_prefix(self.header.as_slice())?;
        let points = stock::int(&mut data)? as usize;
        if points != self.points.len() {
            return None;
        }
        for _ in 0..points {
            saved_text(&mut data)?;
            float(&mut data)?;
        }
        let levels = stock::int(&mut data)? as usize;
        if levels != self.levels.len() {
            return None;
        }
        let mut out = Vec::with_capacity(levels);
        for _ in 0..levels {
            let key = saved_text(&mut data)?;
            let level = u8::try_from(stock::int(&mut data)?).ok()?;
            if self.levels.get(key) != Some(&level) {
                return None;
            }
            if SKILLS.contains(&key) {
                out.push((key, level));
            }
        }
        Some(out)
    }
}

impl Simulation {
    /// CharacterTraits.getKnownTraits iterates the persisted order. Membership
    /// alone cannot reconstruct that order after level and weight transitions.
    pub(in crate::server) fn hears_cues(&self,owner:OwnerId,link:Connection)->bool {
        self.lives.get(&owner).is_some_and(|life| {
            life.link==link && !life.layout.progress.has_trait("deaf")
        })
    }
    pub(in crate::server) fn admitted_traits(&self, owner: OwnerId) -> Option<Vec<String>> {
        let progress = &self.lives.get(&owner)?.layout.progress;
        let mut header = progress.header.as_slice();
        let count = stock::int(&mut header)?;
        if count > 256 {
            return None;
        }
        let mut names = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let key = saved_text(&mut header)?;
            let (space, path) = key.split_once(':').unwrap_or(("base", key));
            if space.eq_ignore_ascii_case("base") {
                let path = path.to_ascii_lowercase();
                if !progress.has_trait(&path) {
                    return None;
                }
                names.push(path);
            }
        }
        (header.len() == 12).then_some(names)
    }

    pub(in crate::server) fn skill_view<'a>(
        &self,
        owner: OwnerId,
        body: &'a [u8],
    ) -> Option<SkillView<'a>> {
        let layout = &self.lives.get(&owner)?.layout;
        let p = &layout.progress;
        let (total, level, previous) = p.globals()?;
        let mut view = SkillView {
            image: body.get(layout.xp.clone())?,
            descriptor: descriptor(body, p),
            total,
            level,
            previous,
            levels: p.ordered_levels(body.get(layout.xp.clone())?)?,
            boosts: Vec::new(),
            points: Vec::new(),
            multipliers: Vec::new(),
        };
        for &name in SKILLS {
            let boost = p.training.perk(name);
            if boost != 0 {
                view.boosts.push((name, boost));
            }
            if let Some(&xp) = p.points.get(name) {
                view.points.push((name, xp));
            }
            if let Some(&(value, lo, hi)) = p.boosts.get(name) {
                view.multipliers.push((name, value, lo, hi));
            }
        }
        Some(view)
    }
}
