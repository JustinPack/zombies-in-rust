//! The authenticated public ServerOptions table travels in ConnectionDetails.
//! Preserve unknown pack values byte-for-byte; never publish an operator's
//! whole INI or accept options that relax enrollment or content validation.
use super::*;
use std::collections::HashSet;
use std::io::Read;

// Later rules have priority, including wildcards. These options
// control logging only. ClientCommandModules owns dispatch eligibility.
struct CommandRule {
    command: String,
    allow: bool,
}
impl CommandRule {
    fn matches_command(&self, name: &str) -> bool {
        self.command == "*" || self.command == name
    }
}
pub(super) struct CommandLog(std::collections::HashMap<String, Vec<CommandRule>>);
impl CommandLog {
    fn command_filters(text: &str) -> Self {
        let mut rules = Self(std::collections::HashMap::new());
        for part in text.split(';') {
            let allow = match part.as_bytes().first() {
                Some(b'+') => true,
                Some(b'-') => false,
                _ => continue,
            };
            let Some((module, command)) = part[1..].trim_end_matches('.').split_once('.') else {
                continue;
            };
            if command.contains('.') { continue; }
            rules.0.entry(module.to_owned()).or_default().push(CommandRule {
                command: command.to_owned(), allow,
            });
        }
        rules
    }
    pub(super) fn log_command(&self, module: &str, command: &str) -> bool {
        self.0.get(module)
            .and_then(|rules| rules.iter().rev().find(|r|r.matches_command(command)))
            .is_none_or(|r| r.allow)
    }
}
pub(super) struct Settings {
    public: Vec<(Vec<u8>, Vec<u8>)>,
    pub(super) command_log: CommandLog,
    pub(super) capacity: usize,
    pub(super) access: transport::Access,
    pub(super) name: String,
    pub(super) streams: u8,
    pub(super) faction: bool,
    pub(super) faction_days: u32,
    pub(super) faction_tag_players: u32,
    pub(super) player_safehouse: bool,
    pub(super) safehouse_loot: bool,
    pub(super) safehouse_respawn: bool,
    pub(super) remote_positions: u8,
    pub(super) safehouse_nonresidential: bool,
    pub(super) safehouse_days: u32,
    pub(super) safehouse_trespass: bool,
    pub(super) safehouse_disable_connected: bool,
    pub(super) safehouse_removal: u32,
    pub(super) war: bool,
    pub(super) war_delay: u32,
    pub(super) war_duration: u32,
    pub(super) war_points: u32,
    pub(super) login_queue: bool,
    pub(super) loading_timeout: u32,
    pub(super) global: bool,
    pub(super) announce_death: bool,
    pub(super) sleep_allowed: bool,
    pub(super) sleep_needed: bool,
    pub(super) script: Option<Source>,
    pub(super) translations: Option<Arc<super::lua::TranslationCatalog>>,
    pub(super) fleet: Option<Source>,
    pub(super) zombies: u16,
    pub(super) save_interval_ms: Option<u64>,
    pub(super) command_modules: HashSet<String>,
pub(super) global_object_commands: HashSet<String>,
}
pub(super) struct Source {
    pub digest: String,
    pub bytes: Vec<u8>,
}
impl Source {
    fn read(ini: &Path, spec: &str, max: usize) -> io::Result<Self> {
        let (digest, file) = spec.split_once(':').ok_or_else(invalid)?;
        if digest.len() != 64
            || !digest.bytes().all(|c| c.is_ascii_hexdigit())
            || file.is_empty()
            || file.contains(['/', '\\', ':'])
            || matches!(file, "." | "..")
        {
            return Err(invalid());
        }
        let mut bytes = Vec::new();
        std::fs::File::open(ini.with_file_name(file))?
            .take(max as u64 + 1)
            .read_to_end(&mut bytes)?;
        let hash = ring::digest::digest(&ring::digest::SHA256, &bytes);
        let expected = std::array::from_fn::<_, 32, _>(|i| {
            u8::from_str_radix(&digest[i * 2..i * 2 + 2], 16).unwrap()
        });
        if bytes.is_empty() || bytes.len() > max || hash.as_ref() != expected {
            return Err(io::Error::other("operator input size or SHA-256 mismatch"));
        }
        Ok(Self {
            digest: digest.to_ascii_lowercase(),
            bytes,
        })
    }
}
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid stock public server options",
    )
}
impl Settings {
    pub(super) fn from_public(mut input: &[u8]) -> Option<Self> {
        let count = stock::int(&mut input)?;
        if count > 4096 {
            return None;
        }
        let mut public = Vec::new();
        let mut names = HashSet::new();
        for _ in 0..count {
            let k = stock::text(&mut input, 256)?;
            let v = stock::text(&mut input, 32767)?;
            if k.is_empty() || !names.insert(k) {
                return None;
            }
            public.push((k.to_vec(), v.to_vec()));
        }
        if !input.is_empty() {
            return None;
        }
        let mut settings = Self {
            public,
            capacity: 32,
            access: transport::Access::default(),
            name: "Local Rust 42.22.2".into(),
            streams: 127,
            faction: true,
            faction_days: 0,
            faction_tag_players: 1,
            player_safehouse: false,
            safehouse_loot: true,
            safehouse_respawn: false,
            remote_positions: 1,
            safehouse_nonresidential: false,
            safehouse_days: 0,
            safehouse_trespass: true,
            safehouse_disable_connected: false,
            safehouse_removal: 144,
            war: false, war_delay: 600, war_duration: 3600, war_points: 3,
            login_queue: false, loading_timeout: 60,
            global: true,
            announce_death: false,
            sleep_allowed: false,
            sleep_needed: false,
            script: None,
            translations: None,
            fleet: None,
            zombies: 0,
            save_interval_ms: None,
            command_modules: HashSet::new(),
            command_log: CommandLog::command_filters(
                "-vehicle.*;+vehicle.damageWindow;+vehicle.fixPart;+vehicle.installPart;+vehicle.uninstallPart"),
        global_object_commands: HashSet::new(),
        };
        for key in [
            "ChatStreams",
            "GlobalChat",
            "AnnounceDeath",
            "SleepAllowed",
            "SleepNeeded",
            "Faction",
            "FactionDaySurvivedToCreate",
            "FactionPlayersRequiredForTag",
            "PlayerSafehouse",
            "SafehouseAllowLoot",
            "SafehouseAllowRespawn",
            "MapRemotePlayerVisibility",
            "SafehouseAllowNonResidential",
            "SafehouseDaySurvivedToClaim",
            "SafehouseAllowTrepass",
            "DisableSafehouseWhenOwnerConnected",
            "SafeHouseRemovalTime",
            "War", "WarStartDelay", "WarDuration", "WarSafehouseHitPoints",
            "LoginQueueEnabled", "LoginQueueConnectTimeout",
            "DoLuaChecksum",
            "Open",
        ] {
            if let Some((_, value)) = settings.public.iter().find(|(k, _)| k == key.as_bytes()) {
                let value = std::str::from_utf8(value).ok()?.to_owned();
                settings.apply(key, &value)?;
            }
        }
        // The offline serializer is single-slot. It does not set the
        // runtime admission limit. Native defaults follow ServerOptions.
        settings.apply("MaxPlayers", "32")?;
        settings.apply("PublicName", "Local Rust 42.22.2")?;
        Some(settings)
    }
    fn apply(&mut self, key: &str, value: &str) -> Option<()> {
        if value.chars().any(char::is_control) {
            return None;
        }
        match key {
            "MaxPlayers" => {
                let n = value.parse::<usize>().ok()?;
                if !(1..=CAPACITY).contains(&n) {
                    return None;
                }
                self.capacity = n;
            }
            "PublicName" if !value.is_empty() && value.len() <= 64 && !value.contains(';') => {
                self.name = value.to_owned()
            }
            "GlobalChat" => self.global = value.parse().ok()?,
            "AnnounceDeath" => self.announce_death = value.parse().ok()?,
            "SleepAllowed" => self.sleep_allowed = value.parse().ok()?,
            "SleepNeeded" => self.sleep_needed = value.parse().ok()?,
            "Faction" => self.faction = value.parse().ok()?,
            "FactionDaySurvivedToCreate" => self.faction_days =
                value.parse::<u32>().ok().filter(|n|*n<=i32::MAX as u32)?,
            "PlayerSafehouse" => self.player_safehouse = value.parse().ok()?,
            "SafehouseAllowLoot" => self.safehouse_loot = value.parse().ok()?,
            "SafehouseAllowRespawn" => self.safehouse_respawn = value.parse().ok()?,
            "MapRemotePlayerVisibility" => self.remote_positions=value.parse::<u8>().ok().filter(|x|(1..=4).contains(x))?,
            "SafehouseAllowNonResidential" => self.safehouse_nonresidential = value.parse().ok()?,
            "SafehouseDaySurvivedToClaim" => self.safehouse_days = value.parse::<u32>().ok().filter(|n|*n<=i32::MAX as u32)?,
            "SafehouseAllowTrepass" => self.safehouse_trespass=value.parse().ok()?,
            "DisableSafehouseWhenOwnerConnected" => self.safehouse_disable_connected=value.parse().ok()?,
            "SafeHouseRemovalTime" => self.safehouse_removal = value.parse::<u32>().ok().filter(|n|*n<=i32::MAX as u32)?,
            "War" => self.war=value.parse().ok()?,
            "LoginQueueEnabled" => self.login_queue=value.parse().ok()?,
            "LoginQueueConnectTimeout" => self.loading_timeout=value.parse::<u32>().ok().filter(|n|(20..=1200).contains(n))?,
            "WarStartDelay" => self.war_delay=value.parse::<u32>().ok().filter(|n|(60..=i32::MAX as u32).contains(n))?,
            "WarDuration" => self.war_duration=value.parse::<u32>().ok().filter(|n|(60..=i32::MAX as u32).contains(n))?,
            "WarSafehouseHitPoints" => self.war_points=value.parse::<u32>().ok().filter(|n|*n<=i32::MAX as u32)?,
            "FactionPlayersRequiredForTag" => self.faction_tag_players =
                value.parse::<u32>().ok().filter(|n|(1..=i32::MAX as u32).contains(n))?,
            "ChatStreams" if value.len() <= 128 => {
                self.streams = 0;
                for stream in crate::server::strings::unquote(&value, false).split(',') {
                    self.streams |= match stream {
                        "all" => 1,
                        "s" => 2,
                        "y" => 4,
                        "w" => 8,
                        "r" => 16,
                        "f" => 32,
                        "sh" => 64,
                        "a" | "" => 0,
                        _ => return None,
                    };
                }
            }
            "ServerWelcomeMessage" if value.len() <= 2048 => (),
            "Open" | "Public" if value == "false" => (),
            "DoLuaChecksum" | "PauseEmpty" if value == "true" => (),
            _ => return None,
        }
        if let Some((_, v)) = self.public.iter_mut().find(|(k, _)| k == key.as_bytes()) {
            *v = value.as_bytes().to_vec();
        } else if matches!(
            key,
            "ServerWelcomeMessage"
                | "Faction"
                | "FactionDaySurvivedToCreate"
                | "FactionPlayersRequiredForTag"
                | "PlayerSafehouse"
                | "SafehouseAllowLoot"
                | "SafehouseAllowRespawn"
                | "MapRemotePlayerVisibility"
                | "SafehouseAllowNonResidential"
                | "SafehouseDaySurvivedToClaim"
                | "SafehouseAllowTrepass"
                | "DisableSafehouseWhenOwnerConnected"
                | "SafeHouseRemovalTime"
                | "War" | "WarStartDelay" | "WarDuration" | "WarSafehouseHitPoints"
                | "LoginQueueEnabled" | "LoginQueueConnectTimeout"
                | "ChatStreams"
                | "GlobalChat"
                | "MaxPlayers"
                | "AnnounceDeath"
                | "SleepAllowed"
                | "SleepNeeded"
                | "PublicName"
        ) {
            self.public
                .push((key.as_bytes().to_vec(), value.as_bytes().to_vec()));
        }
        Some(())
    }
    pub(super) fn encode(&self, buf: &mut Vec<u8>) {
        self.encode_for_spawn(buf,None)
    }
    pub(super) fn encode_for_spawn(&self,buf:&mut Vec<u8>,spawn:Option<[i32;3]>) {
        buf.extend((self.public.len() as u32).to_be_bytes());
        for (key, value) in &self.public {
            stock::utf(buf, key);
            if key.as_slice()==b"SpawnPoint" && let Some([x,y,z])=spawn {
                stock::utf(buf,format!("{x},{y},{z}").as_bytes());
            } else {stock::utf(buf,value)}
        }
    }
}
impl Prepared {
    /// Load a closed-host INI overlay. Any unknown, duplicate or malformed
    /// option aborts the complete change before the listener is bound.
    pub fn configure(&mut self, path: &Path) -> io::Result<()> {
        let mut input = String::new();
        std::fs::File::open(path)?
            .take(65537)
            .read_to_string(&mut input)?;
        if input.len() > 65536 {
            return Err(invalid());
        }
        let mut next = self.assets.base_settings().ok_or_else(invalid)?;
        let mut bind = std::net::Ipv4Addr::LOCALHOST;
        let mut peers = Vec::new();
        let mut keys = HashSet::new();
        for (n, line) in input.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(['#', ';']) {
                continue;
            }
            let bad = || {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unsupported, duplicate or invalid option at line {}", n + 1),
                )
            };
            let (key, value) = line.split_once('=').ok_or_else(bad)?;
            if !keys.insert(key.trim()) {
                return Err(bad());
            }
            // Native-only inputs never enter the public options table.
            let value = value.trim();
            match key.trim() {
                "BindAddress" => bind = value.parse().map_err(|_| bad())?,
                "AllowedIPs" => {
                    for ip in value.split(',') {
                        if peers.len() >= CAPACITY {
                            return Err(bad());
                        }
                        peers.push(ip.trim().parse().map_err(|_| bad())?);
                    }
                }
                "SaveWorldEveryMinutes" => {
                    let n = value
                        .parse::<u32>()
                        .ok()
                        .filter(|&n| n <= i32::MAX as u32)
                        .ok_or_else(bad)?;
                    next.save_interval_ms = (n != 0).then_some(u64::from(n) * 60_000);
                }
                "ServerLua" => next.script = Some(Source::read(path, value, 512 * 1024)?),
                "TranslationCatalog" => {
                    let data=Source::read(path,value,16*1024*1024)?;
                    next.translations=Some(super::lua::TranslationCatalog::read(data.digest,&data.bytes)?);
                }
                "VehicleCatalog" => next.fleet = Some(Source::read(path, value, 8 * 1024 * 1024)?),
                "ZombiePopulation" => {
                    next.zombies = value.parse().ok().filter(|n| *n <= 128).ok_or_else(bad)?
                }
                "ClientCommandFilter" if value.len() <= 4096 => {
                    next.command_log = CommandLog::command_filters(value);
                }
                "ClientCommandModules" | "GlobalObjectCommandSystems" => {
                    let names = if key.trim() == "ClientCommandModules" {
                        &mut next.command_modules
                    } else {
                        &mut next.global_object_commands
                    };
                    for name in value.split(',').map(str::trim) {
                        if !(1..=48).contains(&name.len())
                            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                            || !names.insert(name.to_owned())
                            || names.len() > 64
                        {
                            return Err(bad());
                        }
                    }
                }
                _ => next.apply(key.trim(), value).ok_or_else(bad)?,
            }
        }
        if next.script.is_none() && !next.command_modules.is_empty() {
            return Err(io::Error::other("ClientCommandModules requires ServerLua"));
        }
        if next.script.is_none() && !next.global_object_commands.is_empty() {
            return Err(io::Error::other("GlobalObjectCommandSystems requires ServerLua"));
        }
        if next.script.is_none() && next.translations.is_some() {
            return Err(io::Error::other("TranslationCatalog requires ServerLua"));
        }
        next.access = transport::Access::new(bind, peers)?;
        Arc::get_mut(&mut self.assets)
            .ok_or_else(|| io::Error::other("cannot reconfigure shared prepared inputs"))?
            .settings = next;
        Ok(())
    }
}
