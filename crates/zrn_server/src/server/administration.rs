//! Closed-enrollment maintenance. The same exclusive database claim and
//! pack binding as admission are mandatory, even for a roster listing.
use super::*;

pub struct AccountInfo {
    pub owner: u64,
    pub name: String,
    pub enabled: bool,
    pub character: Option<CharacterInfo>,
}
pub struct CharacterInfo {
    pub hours_survived: f64,
    pub health: f32,
}
impl Prepared {
    fn maintenance(&self, path: &Path) -> io::Result<(CheckpointStore, Vec<accounts::Account>)> {
        if !path.is_file() {
            return Err(io::Error::other("expected an existing enrollment database"));
        }
        let store = CheckpointStore::open(path)
            .map_err(|e| io::Error::other(format!("checkpoint: {e:?}")))?;
        store.claim_host().map_err(io::Error::other)?;
        let users = store.accounts(&self.identity()).map_err(io::Error::other)?;
        if users.is_empty() {
            return Err(io::Error::other("empty enrollment database"));
        }
        Ok((store, users))
    }
    pub fn backup(&self, path: &Path, target: &Path) -> io::Result<u64> {
        let (store, _) = self.maintenance(path)?;
        store.backup_to(target)
    }
    pub fn add_xp(
        &self,
        path: &Path,
        name: &str,
        skill: &str,
        amount: f32,
    ) -> io::Result<(f32, u8)> {
        if !survival::progression::SKILLS.contains(&skill)
            || !(-1_000_000.0..=1_000_000.).contains(&amount)
        {
            return Err(io::Error::other("invalid stock skill ID or XP amount"));
        }
        let (store, users) = self.maintenance(path)?;
        let owner = users
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| io::Error::other("unknown account"))?
            .owner;
        let (_, prior) = store
            .character(owner)
            .map_err(io::Error::other)?
            .ok_or_else(|| io::Error::other("no character for account"))?;
        let (next, points, level) = survival::progression::administer(&prior, skill, amount)?;
        if next != prior {
            store
                .update_characters([(owner, prior.as_slice(), next.as_slice())])
                .map_err(io::Error::other)?;
        }
        Ok((points, level))
    }
    pub fn accounts(&self, path: &Path) -> io::Result<Vec<AccountInfo>> {
        let (store, users) = self.maintenance(path)?;
        users
            .into_iter()
            .map(|a| {
                let character = store
                    .character(a.owner)
                    .map_err(io::Error::other)?
                    .map(|(_, image)| survival::character_info(&image))
                    .transpose()?;
                Ok(AccountInfo {
                    owner: a.owner.0,
                    name: a.name,
                    enabled: a.enabled,
                    character,
                })
            })
            .collect()
    }
    pub fn set_enabled(&self, path: &Path, account: &str, enabled: bool) -> io::Result<()> {
        accounts::manage(
            path,
            &self.identity(),
            account,
            accounts::Change::Enabled(enabled),
        )
    }
    pub fn replace_credential(
        &self,
        path: &Path,
        account: &str,
        credential: &[u8],
    ) -> io::Result<()> {
        accounts::manage(
            path,
            &self.identity(),
            account,
            accounts::Change::Credential(credential),
        )
    }
}
