//! Offline, point-in-time SQLite copies. Never copy a live database file
//! or overwrite an existing enrollment, WAL, or rollback journal.
use super::CheckpointStore;
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::OpenFlags;
use std::{fs, io, path::Path};

fn consistent(db: &rusqlite::Connection) -> io::Result<()> {
    let check = || -> rusqlite::Result<bool> {
        let status: String = db.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
        let mut refs = db.prepare("PRAGMA foreign_key_check")?;
        Ok(status == "ok" && refs.query([])?.next()?.is_none())
    };
    if !check().map_err(io::Error::other)? {
        return Err(io::Error::other("inconsistent SQLite checkpoint"));
    }
    Ok(())
}
fn unused(path: &Path) -> io::Result<()> {
    for suffix in ["", "-journal", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        match fs::symlink_metadata(name) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "destination or SQLite sidecar already exists",
                ));
            }
        }
    }
    Ok(())
}
impl CheckpointStore {
    pub fn backup_to(&self, target: &Path) -> io::Result<u64> {
        let file = target
            .file_name()
            .ok_or_else(|| io::Error::other("invalid backup destination"))?;
        let parent = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let target = parent.join(file);
        unused(&target)?;
        consistent(&self.conn)?;
        let mut salt = [0u8; 16];
        SystemRandom::new()
            .fill(&mut salt)
            .map_err(|_| io::Error::other("backup filename entropy unavailable"))?;
        let staging = parent.join(format!(".stock-{:032x}.partial", u128::from_be_bytes(salt)));
        let name = staging
            .to_str()
            .ok_or_else(|| io::Error::other("invalid backup path encoding"))?;
        unused(&staging)?;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        drop(options.open(&staging)?);
        let result = (|| {
            self.conn
                .execute("VACUUM main INTO ?1", [name])
                .map_err(io::Error::other)?;
            let copy =
                rusqlite::Connection::open_with_flags(&staging, OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .map_err(io::Error::other)?;
            consistent(&copy)?;
            drop(copy);
            let output = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&staging)?;
            output.sync_all()?;
            let size = output.metadata()?.len();
            drop(output);
            unused(&target)?;
            // A hard link publishes the completed file without rename's
            // replace-if-present semantics. Both names are in one directory.
            fs::hard_link(&staging, &target)?;
            Ok(size)
        })();
        if let Err(e) = fs::remove_file(&staging) {
            eprintln!(
                "private backup staging cleanup failed at {}: {e}",
                staging.display()
            );
        }
        result
    }
}
