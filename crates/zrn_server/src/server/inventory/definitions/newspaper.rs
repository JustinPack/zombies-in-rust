//! Compile only the signed English issue titles. The persistent value is a
//! compact issue number. No journal entry or packet can supply Lua fields.
use super::*;

pub(super) const PIN: &str = "af528f241a7fdd34239bc1fd8bca2930e65df1c602a97766b1accf762f6b3c30";
const FLAGS: u32 = 0x0200_2009; // initialized, wet cooldown, translated name, ModData

#[derive(Clone, Copy)]
pub(in crate::server::inventory) struct Edition {
    pub(in crate::server::inventory) name: &'static str,
    first: u8,
    days: &'static [u8],
}
impl Edition {
    const KNOX: Self = Self {
        name: "KnoxKnews",
        first: 1,
        days: &[1, 2, 3, 4, 5, 6],
    };
    const HERALD: Self = Self {
        name: "KentuckyHerald",
        first: 7,
        days: &[6, 13, 14, 15, 16],
    };
    const SUN: Self = Self {
        name: "LouisvilleSunTimes",
        first: 12,
        days: &[6, 13, 14, 15, 16],
    };
    const DISPATCH: Self = Self {
        name: "NationalDispatch",
        first: 17,
        days: &[6, 7, 12, 13, 14, 15],
    };
    // Use a separate journal range for fixed publications. Only the
    // original 16 regional choices depend on the persisted source square.
    pub(in crate::server::inventory) const FIXED_BASE: u8 = 16;
    pub(in crate::server::inventory) fn fixed(name: &str) -> Option<Self> {
        match name {
            "Newspaper_Dispatch_New" => Some(Self::DISPATCH),
            "Newspaper_Herald_New" => Some(Self::HERALD),
            "Newspaper_Knews_New" => Some(Self::KNOX),
            "Newspaper_Times_New" => Some(Self::SUN),
            _ => None,
        }
    }

    pub(in crate::server::inventory) fn regional(region: &str) -> &'static [Self] {
        match region {
            "Louisville" => &[Self::SUN, Self::HERALD],
            "MarchRidge" => &[Self::SUN, Self::KNOX],
            "Muldraugh" => &[Self::HERALD],
            _ => &[Self::KNOX, Self::HERALD],
        }
    }
    pub(in crate::server::inventory) fn range(self) -> std::ops::Range<u8> {
        self.first..self.first + self.days.len() as u8
    }
}

pub(super) struct Issues(Vec<Issue>);
struct Issue {
    title: String,
    title_key: String,
    key: String,
    media_id: String,
    body: Vec<u8>,
    table_len: usize,
    latest: bool,
    edition: Edition,
}

impl Issues {
    pub(super) fn load(root: &Path) -> io::Result<Option<Self>> {
        let dir = root.join("stock-loot");
        let path = dir.join("Print_Media.json");
        if !path.try_exists()? {
            return Ok(None);
        }
        if !dir.join("map_zone.bin").try_exists()? {
            return Err(io::Error::other(
                "stock-loot print titles require map_zone.bin",
            ));
        }
        let mut data = String::new();
        std::fs::File::open(path)?
            .take(256 << 10)
            .read_to_string(&mut data)?;
        let digest = ring::digest::digest(&SHA256, data.as_bytes());
        if !digest
            .as_ref()
            .iter()
            .enumerate()
            .all(|(i, b)| u8::from_str_radix(&PIN[2 * i..2 * i + 2], 16) == Ok(*b))
        {
            return Err(io::Error::other("stock-loot: unexpected print titles"));
        }
        // The pinned file uses one unescaped string per English title.
        let mut issues = Vec::with_capacity(22);
        for edition in [
            Edition::KNOX,
            Edition::HERALD,
            Edition::SUN,
            Edition::DISPATCH,
        ] {
            for (number, day) in edition.range().zip(edition.days) {
                let key = format!("{}_July{day}", edition.name);
                let title = format!("Print_Media_{key}_title");
                let prefix = format!("\"{title}\": \"");
                let display = data
                    .lines()
                    .find_map(|s| {
                        s.trim()
                            .trim_end_matches(',')
                            .strip_prefix(&prefix)?
                            .strip_suffix('"')
                    })
                    .filter(|s| !s.is_empty() && s.len() <= 128 && !s.contains(['"', '\\']))
                    .ok_or_else(invalid)?;
                issues.push(Issue::encode(
                    edition,
                    &key,
                    &title,
                    display,
                    number + 1 == edition.range().end,
                ));
            }
        }
        Ok(Some(Self(issues)))
    }
}

pub(in crate::server::inventory) fn print_table(title: &str, media_id: &str, key: &str) -> Vec<u8> {
        fn string(out: &mut Vec<u8>, s: &str) {
            out.push(0);
            stock::utf(out, s.as_bytes());
        }
        let mut body = 2u32.to_be_bytes().to_vec();
        string(&mut body, "printMedia");
        body.push(2);
        body.extend(4u32.to_be_bytes());
        string(&mut body, "title");
        string(&mut body, title);
        string(&mut body, "info");
        string(&mut body, &format!("Print_Media_{key}_info"));
        string(&mut body, "id");
        string(&mut body, media_id);
        string(&mut body, "text");
        string(&mut body, &format!("Print_Text_{key}_info"));
        string(&mut body, "literatureTitle");
        string(&mut body, title);
        body
}

impl Issue {
    fn encode(edition: Edition, key: &str, title: &str, display: &str, latest: bool) -> Self {
        let media_id = edition.name.to_ascii_lowercase();
        let mut body = print_table(title, &media_id, key);
        let table_len = body.len();
        stock::utf(&mut body, display.as_bytes());
        body.extend(0f32.to_be_bytes());
        body.extend(0u16.to_be_bytes()); // unmarked literature without page count
        Self {
            title: display.to_owned(),
            title_key: title.to_owned(),
            key: key.to_owned(),
            media_id,
            body,
            table_len,
            latest,
            edition,
        }
    }
    fn valid_for(&self, d: &Definition) -> bool {
        if let Some(fixed) = Edition::fixed(&d.name) {
            return fixed.first == self.edition.first;
        }
        self.latest || d.name == "Newspaper_Recent"
    }
}

impl Definitions {
    pub(in crate::server::inventory) fn printable_paper(&self, d: &Definition) -> bool {
        self.issues.is_some()
            && d.loot.newspaper
            && d.family == "literature"
            && d.book.as_ref().and_then(|b| b.style.as_deref()) == Some("newspaper")
            && (Edition::fixed(&d.name).is_some()
                || matches!(d.name.as_str(), "Newspaper_Recent" | "Newspaper_New")
                    && d.tags.iter().any(|s| s == "base:regional"))
    }
    pub(in crate::server::inventory) fn initial_issue(
        &self, d: &Definition, rng: &mut loot::Random,
    ) -> io::Result<Option<u8>> {
        if !self.stock_loot || !self.printable_paper(d) {
            return Ok(None);
        }
        if let Some(fixed) = Edition::fixed(&d.name) {
            return loot::fixed_issue(fixed, rng).map(Some);
        }
        // Choose the publication uniformly before selecting
        // an issue, regardless of how many each one has.
        let editions = [Edition::HERALD, Edition::KNOX, Edition::SUN, Edition::DISPATCH];
        let edition = editions[rng.below(editions.len() as u32)? as usize];
        let range = edition.range();
        let random = range.start + rng.below(range.len() as u32)? as u8;
        let number = if d.tags.iter().any(|t| t == "base:newspaper_new") {
            range.end - 1
        } else {
            random
        };
        Ok(Some(Edition::FIXED_BASE + number))
    }
    pub(in crate::server::inventory) fn newspaper_data(
        &self,
        registry: u16,
        id: i32,
        condition: u8,
        issue: u8,
        site: bool,
    ) -> Option<Vec<u8>> {
        let d = self.entries.get(&registry)?;
        // Direct grants have no region. Loot from a site must
        // match the regional receipt unless its script is fixed.
        let issue = if !site || Edition::fixed(&d.name).is_some() {
            issue.checked_sub(Edition::FIXED_BASE)?
        } else if issue <= Edition::FIXED_BASE {
            issue
        } else {
            return None;
        };
        let image = self
            .issues
            .as_ref()?
            .0
            .get(usize::from(issue.checked_sub(1)?))?;
        if id <= 0 || condition != d.maximum || !self.printable_paper(d) || !image.valid_for(d) {
            return None;
        }
        let mut data = registry.to_be_bytes().to_vec();
        data.push(255);
        data.extend(id.to_be_bytes());
        data.push(0x40);
        data.extend(FLAGS.to_be_bytes());
        data.extend_from_slice(&image.body);
        Some(data)
    }
    pub(super) fn match_newspaper(
        &self,
        d: &Definition,
        header: u8,
        flags: u32,
        b: &mut &[u8],
    ) -> Option<(&str, (&str, &str, &str))> {
        let mutable = SAVED_WORLD_ROTATION | if self.stock_loot { 16384 } else { 0 };
        if header != 0x40 || flags & !mutable != FLAGS || !self.printable_paper(d) {
            return None;
        }
        let image = self
            .issues
            .as_ref()?
            .0
            .iter()
            .find(|image| {
                if !image.valid_for(d) {
                    return false;
                }
                // The world rotation follows the entire issued
                // table, translated name and wet timer. Only the
                // bookmark belongs to the Literature subclass.
                let Some(prefix) = image.body.strip_suffix(&[0, 0]) else {
                    return false;
                };
                let Some(tail) = b.strip_prefix(prefix) else {
                    return false;
                };
                let pages = if flags & SAVED_WORLD_ROTATION != 0 {
                    let Some((angles, pages)) = tail.split_at_checked(12) else {
                        return false;
                    };
                    if !valid_world_rotation(angles) {
                        return false;
                    }
                    pages
                } else {
                    tail
                };
                matches!(pages, [0, 0] | [0, 8, 255])
            })?;
        *b = &b[image.table_len..];
        Some((
            &image.title,
            (&image.title_key, &image.media_id, &image.key),
        ))
    }
}
// Subject-book receipts share the per-copy issue slot with periodicals.
// Plain issue numbers remain 1..38. A book receipt binds the registry id,
// title key and translated label, so a changed catalog cannot silently
// relabel an existing copy on a restore or replay.
const SUBJECT_BASE: i64 = 1 << 60;
pub(super) struct Volume {
    key: String,
    label: String,
    table_len: usize,
    body: Vec<u8>,
    receipt: i64,
}
impl Volume {
    fn new(registry: u16, key: String, label: String) -> Option<Self> {
        if key.len()>256 || label.is_empty() || label.len()>512 || label.chars().any(char::is_control) {
            return None;
        }
        let mut body=recipe_table(&key);
        let table_len=body.len();
        stock::utf(&mut body,label.as_bytes());
        body.extend(0f32.to_be_bytes());
        body.extend(0u16.to_be_bytes());
        let mut h=Context::new(&SHA256);
        h.update(b"stock-book-title-v1");
        h.update(&registry.to_be_bytes());
        h.update(&body);
        let code=i64::from_be_bytes(h.finish().as_ref()[..8].try_into().ok()?);
        Some(Self {key,label,table_len,body,receipt:SUBJECT_BASE | (code & (SUBJECT_BASE-1))})
    }
}
pub(in crate::server::inventory) fn book_receipt(n:i64)->bool {
    (SUBJECT_BASE..SUBJECT_BASE*4).contains(&n)
}
// A comic title is sampled before its issue. Flattening the two draws
// would make a long-running title more likely than a short series.
const COMIC_BASE: i64 = SUBJECT_BASE * 3;
pub(super) struct Comics {
    titles: Vec<(String, String, u16)>,
    pattern: String,
}
impl Comics {
    fn from_catalog(
        catalog: &crate::server::lua::TranslationCatalog, registry: u16,
        item: &str, retail: bool, records: &str,
    ) -> Option<Self> {
        let name = catalog.publication_text("ItemName", &format!("Base.{item}"))?;
        let template = catalog.publication_text("IG_UI", "IGUI_MagazineName")?
            .replace("%1$s", "%1").replace("%2$s", "%2").replace("%3$s", "%3");
        if !["%1", "%2", "%3"].iter().all(|m| template.contains(*m)) { return None; }
        let mut group = Self { titles: Vec::new(), pattern: template.replace("%1", name) };
        for row in records.lines().map(str::trim).filter(|line| !line.is_empty()) {
            let (_, source) = row.split_once('|')?;
            let (symbol, attrs) = source.split_once('|')?;
            let (limit, active) = attrs.split_once(',')?;
            let in_print = active.parse::<bool>().ok()?;
            if retail && !in_print { continue; }
            let issues = limit.parse::<u16>().ok()?;
            let key = format!("IGUI_ComicTitle_{symbol}");
            let title = if issues == 0 { catalog.subject_label(item, &key)? } else {
                catalog.publication_text("IG_UI", &key)?.to_owned()
            };
            let index = group.titles.len();
            group.titles.push((key, title, issues));
            // Require the longest key and issue number to fit. A failed
            // lookup excludes the whole shelf and keeps title odds intact.
            group.comic_copy(registry, index, issues.saturating_sub(1))?;
        }
        (!group.titles.is_empty()).then_some(group)
    }
    fn comic_copy(&self, registry: u16, index: usize, number: u16) -> Option<Volume> {
        let (key, title, issues) = self.titles.get(index)?;
        if index >= 1024 || *issues > 1024 || number >= (*issues).max(1) { return None; }
        let mut copy = if *issues == 0 {
            Volume::new(registry, key.clone(), title.clone())?
        } else {
            let width = issues.to_string().len();
            let display = format!("#{number:0width$}");
            let label = self.pattern.replace("%2", title).replace("%3", &display);
            Volume::new(registry, format!("{key}#{number}"), label)?
        };
        copy.receipt = COMIC_BASE | ((copy.receipt & 0xff_ffff_ffff) << 20)
            | ((index as i64) << 10) | i64::from(number);
        Some(copy)
    }
    fn draw_comic(&self, registry: u16, rng: &mut loot::Random) -> io::Result<i64> {
        let index = rng.below(self.titles.len() as u32)? as usize;
        let issues = self.titles[index].2;
        let number = if issues == 0 { 0 } else { rng.below(u32::from(issues))? as u16 };
        Ok(self.comic_copy(registry, index, number).ok_or_else(invalid)?.receipt)
    }
    fn restore_comic(&self, registry: u16, receipt: i64) -> Option<Volume> {
        self.comic_copy(registry, ((receipt >> 10) & 1023) as usize, (receipt & 1023) as u16)
            .filter(|v| v.receipt == receipt)
    }
    fn identify_comic(&self, registry: u16, mut b: &[u8]) -> Option<Volume> {
        b = b.strip_prefix(&[0, 0, 0, 1, 0])?;
        if stock::text(&mut b, 32)? != b"literatureTitle" { return None; }
        b = b.strip_prefix(&[0])?;
        let full = std::str::from_utf8(stock::text(&mut b, 256)?).ok()?;
        let (key, number) = match full.rsplit_once('#') {
            Some((title, n)) => (title, n.parse::<u16>().ok()?),
            None => (full, 0),
        };
        let index = self.titles.iter().position(|entry| entry.0 == key)?;
        self.comic_copy(registry, index, number).filter(|v| v.key == full)
    }
}

// Preserve repeated titles in declaration order. Distinct images sharing
// a receipt would make reconstruction ambiguous, so omit that entire pool.
fn shelf(copies: impl Iterator<Item = Option<Volume>>) -> Option<Vec<Volume>> {
    let mut choices = Vec::<Volume>::new();
    let mut by_receipt = std::collections::BTreeMap::<i64, usize>::new();
    for copy in copies {
        let copy = copy?;
        if let Some(i) = by_receipt.insert(copy.receipt, choices.len())
            && choices[i].body != copy.body
        { return None; }
        choices.push(copy);
    }
    (!choices.is_empty()).then_some(choices)
}
fn basic_titles(
    catalog: &crate::server::lua::TranslationCatalog, registry: u16,
    item: &str, records: &str, prefix: &str,
) -> Option<Vec<Volume>> {
    shelf(records.lines().map(str::trim).filter(|line| !line.is_empty()).map(|line| {
        let (_, symbol) = line.split_once('|')?;
        let key = format!("{prefix}{symbol}");
        Volume::new(registry, format!("{item}_{key}"), catalog.subject_label(item, &key)?)
    }))
}
impl Definitions {
    pub(in crate::server) fn bind_publications(&mut self,assets:&crate::server::Assets)->io::Result<()> {
        if !self.stock_loot { return Ok(()); }
        let Some(catalog)=assets.settings.translations.as_deref() else { return Ok(()); };
        if let Some(label) = catalog.publication_text("ItemName", "Base.CakeRaw").filter(|s| s.len() <= 96)
            && let Some(id) = self.registry("Base.CakePrep")
            && let Some(d) = self.entries.get_mut(&id)
            && d.food.is_some_and(|f| f.name_cake)
        {
            d.cake_title = Some(label.to_owned());
        }
        self.bind_periodicals(catalog,assets.sandbox())?;
        let (subjects,books)=crate::server::lua::subject_registry();
        let (catalogues, manuals, comics) = crate::server::lua::publication_registry();
        let names:HashMap<_,_>=subjects.lines().filter_map(|s| s.trim().split_once('|')).collect();
        let mut titles=Vec::new();
        for line in books.lines().map(str::trim).filter(|s|!s.is_empty()) {
            let mut cols=line.split('|');
            let _symbol=cols.next().ok_or_else(invalid)?;
            let key=format!("IGUI_BookTitle_{}",cols.next().ok_or_else(invalid)?);
            let mut attrs=cols.next().ok_or_else(invalid)?.split(',');
            let cover=attrs.next().ok_or_else(invalid)?;
            if !matches!(cover,"HARDCOVER"|"SOFTCOVER"|"BOTH") || cols.next().is_some() {
                return Err(invalid());
            }
            let tags=attrs.map(|tag| names.get(tag).copied()).collect::<Option<Vec<_>>>().ok_or_else(invalid)?;
            titles.push((key,cover,tags));
        }
        for (&id,d) in &self.entries {
            if d.family!="literature" || d.category != "Literature" && d.loot.publication != Some("onCreateSubjectBook")
                || d.hidden || d.fluid.is_some() || d.indexed.is_some() || d.simple
                || d.book.as_ref().is_none_or(|book| book.writable || book.pages!=-1
                    || !book.skill.is_empty() || book.recipes.is_some() || book.read!=0)
            { continue; }
            match (d.name.as_str(), d.loot.publication) {
                ("Catalog", Some("onCreateCatalogue")) | ("RPGmanual", Some("onCreateRpgManual")) => {
                    let (source, prefix) = if d.name == "Catalog" { (catalogues, "IGUI_") }
                        else { (manuals, "IGUI_RPG_") };
                    if let Some(choices) = basic_titles(catalog, id, &d.name, source, prefix) {
                        self.volumes.insert(id, choices);
                    }
                    continue;
                }
                ("ComicBook", Some("onCreateComicBook")) | ("ComicBook_Retail", Some("onCreateComicBookRetail")) => {
                    if let Some(group) = Comics::from_catalog(catalog, id, &d.name, d.name == "ComicBook_Retail", comics) {
                        self.comics.insert(id, group);
                    }
                    continue;
                }
                (_, Some("onCreateSubjectBook")) => (),
                _ => continue,
            }
            let Some(input)=d.loot.book_subjects.as_deref() else { continue; };
            let allowed:Vec<_>=input.split(';').filter_map(|s|s.trim().strip_prefix("base:")).collect();
            let hard=d.tags.iter().any(|s|matches!(s.as_str(),"base:hardcover"|"base:fancybook"|"base:hollowbook"));
            let soft=d.tags.iter().any(|s|s=="base:softcover");
            let requested=if hard==soft {"BOTH"} else if hard {"HARDCOVER"} else {"SOFTCOVER"};
            let copies = titles.iter().filter(|(_, cover, tags)| {
                (requested == "BOTH" || *cover == "BOTH" || *cover == requested)
                    && tags.iter().any(|s| allowed.contains(s))
            }).map(|(key, _, _)| Volume::new(id, key.clone(), catalog.subject_label(&d.name, key)?));
            if let Some(choices) = shelf(copies) { self.volumes.insert(id, choices); }
        }
        Ok(())
    }
    pub(in crate::server::inventory) fn has_volumes(&self,registry:u16)->bool {
        self.volumes.contains_key(&registry) || self.periodicals.contains_key(&registry)
            || self.comics.contains_key(&registry)
    }
    pub(in crate::server::inventory) fn draw_volume(&self,registry:u16,rng:&mut loot::Random)->io::Result<i64> {
        if let Some(group)=self.periodicals.get(&registry) {return group.draw(registry,rng);}
        if let Some(group) = self.comics.get(&registry) { return group.draw_comic(registry, rng); }
        let choices=self.volumes.get(&registry).ok_or_else(invalid)?;
        Ok(choices[rng.below(choices.len() as u32)? as usize].receipt)
    }
    pub(in crate::server::inventory) fn volume_data(&self,registry:u16,id:i32,condition:u8,receipt:i64)->Option<Vec<u8>> {
        if id<=0 || !self.stock_loot || condition!=self.entries.get(&registry)?.maximum { return None; }
        let issue;
        let image=if let Some(group)=self.periodicals.get(&registry) {
            issue=group.restore(registry,receipt)?;
            &issue
        } else if let Some(group) = self.comics.get(&registry) {
            issue = group.restore_comic(registry, receipt)?;
            &issue
        } else {
            self.volumes.get(&registry)?.iter().find(|v|v.receipt==receipt)?
        };
        let mut data=registry.to_be_bytes().to_vec();
        data.push(255);
        data.extend(id.to_be_bytes());
        data.push(0x40);
        data.extend(FLAGS.to_be_bytes());
        data.extend_from_slice(&image.body);
        Some(data)
    }
    pub(super) fn match_volume(&self,id:u16,header:u8,flags:u32,b:&mut &[u8])->Option<(String,String)> {
        if header!=0x40 || flags & !(16384|SAVED_WORLD_ROTATION)!=FLAGS { return None; }
        let matches=|v:&Volume| {
            let Some(prefix)=v.body.strip_suffix(&[0,0]) else { return false; };
            let Some(mut tail)=b.strip_prefix(prefix) else { return false; };
            if flags & SAVED_WORLD_ROTATION!=0 {
                let Some((angles,pages))=tail.split_at_checked(12) else { return false; };
                if !valid_world_rotation(angles) { return false; }
                tail=pages;
            }
            matches!(tail,[0,0]|[0,8,255])
        };
        let issue;
        let image=if let Some(group)=self.periodicals.get(&id) {
            issue=group.identify(id,b)?;
            if !matches(&issue) {return None;}
            &issue
        } else if let Some(group) = self.comics.get(&id) {
            issue = group.identify_comic(id, b)?;
            if !matches(&issue) { return None; }
            &issue
        } else {
            self.volumes.get(&id)?.iter().find(|v|matches(v))?
        };
        *b=&b[image.table_len..];
        Some((image.label.clone(),image.key.clone()))
    }
}
// Month and year are date-of-issue fields, independent of the world clock
// after a campaign starts. Reserve a separate range in the issue slot.
const MAGAZINE_BASE:i64=SUBJECT_BASE*2;
#[derive(Clone,Copy,PartialEq,Eq,Hash)]
struct DateResult {
    year:u16,
    month:u8,
}
impl DateResult {
    fn key(self,name:&str)->String {
        format!("{name}_{}_{}",self.month,self.year)
    }
    fn parse(key:&str)->Option<(&str,Self)> {
        let (key,year)=key.rsplit_once('_')?;
        let (name,month)=key.rsplit_once('_')?;
        Some((name,Self{year:year.parse().ok()?,month:month.parse().ok()?}))
    }
}
pub(super) struct Periodicals {
    titles:Vec<(String,String)>,
    months:Vec<String>,
    pattern:String,
    first:u16,
    start:u16,
    latest:bool,
}
impl Periodicals {
    fn allows(&self,date:DateResult)->bool {
        if self.latest {
            date.year==self.start && (1..=7).contains(&date.month)
        } else {
            (self.first..self.start).contains(&date.year)
                && (1..=if date.year==1993 {7} else {12}).contains(&date.month)
        }
    }
    fn issue(&self,registry:u16,index:usize,date:DateResult)->Option<Volume> {
        if !self.allows(date) || index>=4096 {return None;}
        let (key,name)=self.titles.get(index)?;
        let month=self.months.get(usize::from(date.month)-1)?;
        let label=self.pattern.replace("%1",name).replace("%2",month).replace("%3",&date.year.to_string());
        let mut result=Volume::new(registry,date.key(key),label)?;
        // Each admitted choice can be recreated without scanning every month
        // in the catalog. Keep a fingerprint of the exact serialized title.
        result.receipt=MAGAZINE_BASE | ((result.receipt & 0xffff_ffff)<<28)
            | ((index as i64)<<16) | (i64::from(date.year)<<4) | i64::from(date.month);
        Some(result)
    }
    fn draw(&self,registry:u16,rng:&mut loot::Random)->io::Result<i64> {
        let index=if self.first==1953 {0} else {rng.below(self.titles.len() as u32)? as usize};
        let mut date=DateResult{year:self.start,month:1+rng.below(7)? as u8};
        if !self.latest {
            date.year=self.first+rng.below(u32::from(self.start-self.first))? as u16;
            if date.year!=1993 {date.month=1+rng.below(12)? as u8;}
        }
        Ok(self.issue(registry,index,date).ok_or_else(invalid)?.receipt)
    }
    fn restore(&self,registry:u16,receipt:i64)->Option<Volume> {
        let index=((receipt>>16)&4095) as usize;
        let date=DateResult{year:((receipt>>4)&4095) as u16,month:(receipt&15) as u8};
        self.issue(registry,index,date).filter(|v|v.receipt==receipt)
    }
    fn identify(&self,registry:u16,mut b:&[u8])->Option<Volume> {
        b=b.strip_prefix(&[0,0,0,1,0])?;
        if stock::text(&mut b,32)?!=b"literatureTitle" {return None;}
        b=b.strip_prefix(&[0])?;
        let (name,date)=DateResult::parse(std::str::from_utf8(stock::text(&mut b,256)?).ok()?)?;
        let index=self.titles.iter().position(|(key,_)|key==name)?;
        self.issue(registry,index,date)
    }
}
impl Definitions {
    fn bind_periodicals(&mut self,catalog:&crate::server::lua::TranslationCatalog,sandbox:&[u8])->io::Result<()> {
        let fields=loot::sandbox_values(sandbox).ok_or_else(invalid)?;
        let start=match fields.get("StartYear") {
            None=>1993,
            Some(value)=>1992+std::str::from_utf8(value).ok().and_then(|s|s.parse::<u16>().ok())
                .filter(|n|(1..=100).contains(n)).ok_or_else(invalid)?,
        };
        let Some(pattern)=catalog.publication_text("IG_UI","IGUI_MagazineName") else {return Ok(());};
        let pattern=pattern.replace("%1$s","%1").replace("%2$s","%2").replace("%3$s","%3");
        if !["%1","%2","%3"].iter().all(|m|pattern.contains(*m)) {return Ok(());}
        let Some(months)=(1..=12).map(|n|catalog.publication_text("Sandbox",
            &format!("Sandbox_StartMonth_option{n}")).map(str::to_owned)).collect::<Option<Vec<_>>>() else {return Ok(());};
        let (subjects,magazines)=crate::server::lua::magazine_registry();
        let names:HashMap<_,_>=subjects.lines().filter_map(|s|s.trim().split_once('|')).collect();
        let mut entries=Vec::new();
        for line in magazines.lines().map(str::trim).filter(|s|!s.is_empty()) {
            let mut cols=line.split('|').skip(1);
            let key=format!("IGUI_MagazineTitle_{}",cols.next().ok_or_else(invalid)?);
            let tags=cols.next().ok_or_else(invalid)?.split(',').skip(1)
                .map(|tag|names.get(tag).copied()).collect::<Option<Vec<_>>>().ok_or_else(invalid)?;
            let display=catalog.publication_text("IG_UI",&key).map(str::to_owned);
            entries.push((key,display,tags));
        }
        for (&id,d) in &self.entries {
            if d.family!="literature" || d.hidden || d.fluid.is_some() || d.indexed.is_some() || d.simple
                || d.book.as_ref().is_none_or(|book|book.writable || book.pages!=-1 || !book.skill.is_empty()
                    || book.recipes.is_some() || book.read!=0)
            {continue;}
            let mut choices=Vec::new();
            let first=match d.loot.publication {
                Some("onCreateTVMagazine") => {
                    let Some(name)=catalog.publication_text("ItemName",&format!("Base.{}",d.name)) else {continue;};
                    choices.push(("TVMagazine".to_owned(),name.to_owned()));
                    1953
                }
                Some("onCreateSubjectMagazine") => {
                    let selected=d.loot.magazine_subjects.as_deref().unwrap_or("");
                    let mut ids:Vec<&(String,Option<String>,Vec<&str>)>=Vec::new();
                    if selected.is_empty() {
                        ids.extend(&entries);
                    } else {
                        // Each requested subject contributes its own list.
                        // Repeated entries represent independent draws.
                        for name in selected.split(';').filter_map(|s|s.trim().strip_prefix("base:")) {
                            ids.extend(entries.iter().filter(|(_,_,tags)|tags.iter().any(|v|v.eq_ignore_ascii_case(name))));
                        }
                    }
                    let Some(list)=ids.into_iter().map(|(k,v,_)|Some((k.clone(),v.clone()?)))
                        .collect::<Option<Vec<_>>>() else {continue;};
                    choices=list;
                    1970
                }
                _=>continue,
            };
            if choices.is_empty() || choices.len()>4096 {continue;}
            let latest=d.tags.iter().any(|t|t=="base:new");
            let group=Periodicals{titles:choices,months:months.clone(),pattern:pattern.clone(),first,start,latest};
            let longest=group.months.iter().map(String::len).max().unwrap_or(0);
            if group.titles.iter().any(|(key,name)|key.len()+8>256 || name.len()+longest+group.pattern.len()+4>512) {continue;}
            self.periodicals.insert(id,group);
        }
        Ok(())
    }
}
