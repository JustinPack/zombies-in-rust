//! Native offline preparation only. None of the compiler entry points opens
//! a listener, launches a script, reads an enrollment or replaces a pack.
pub(super) mod media;
mod options;
mod symbols;
pub(super) use symbols::map_name;
mod world;
pub use world::prepare_world;

use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

fn fail(detail: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, detail)
}

pub(super) fn sha256(bytes: &[u8]) -> [u8; 32] {
    digest(&SHA256, bytes).as_ref().try_into().unwrap()
}

pub(super) fn read_source(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > max as u64 {
        return Err(fail("expected a bounded private source file"));
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != metadata.len() {
        return Err(fail("private source changed size during preparation"));
    }
    Ok(bytes)
}

fn fresh_hex() -> io::Result<[u8; 32]> {
    let mut bytes = [0; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| fail("random source unavailable"))?;
    let digits = b"0123456789abcdef";
    Ok(std::array::from_fn(|i| {
        let byte = bytes[i / 2];
        digits[usize::from(if i % 2 == 0 { byte >> 4 } else { byte & 15 })]
    }))
}

/// Write privately and publish by linking a synced sibling to the final
/// filename. Never truncate an existing component or fall back to overwrite.
pub(super) fn publish_new(target: &Path, pack: &[u8]) -> io::Result<[u8; 32]> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let suffix = fresh_hex()?;
    let temporary =
        target.with_extension(format!("{}.part", std::str::from_utf8(&suffix).unwrap()));
    let mut file = options.open(&temporary)?;
    let publish = (|| -> io::Result<()> {
        file.write_all(pack)?;
        file.sync_all()?;
        drop(file);
        fs::hard_link(&temporary, target)
    })();
    let cleaned = fs::remove_file(&temporary);
    publish?;
    cleaned?;
    Ok(sha256(pack))
}
