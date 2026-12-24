//! Where the harness may work: a folder under the temp directory or a `work`
//! folder, never `~/.musaic`; fresh copies of the catalog for each sample.

use std::path::{Path, PathBuf};

use crate::{Result, text};

/// Names a folder as one the harness made.
pub const MARKER: &str = ".musaic-store-bench";

/// `path` with its existing part resolved (links followed).
fn resolved(path: &Path) -> PathBuf {
    let mut existing = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut rest = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name().map(ToOwned::to_owned) else {
            break;
        };
        rest.push(name);
        if !existing.pop() {
            break;
        }
    }
    let mut out = std::fs::canonicalize(&existing).unwrap_or(existing);
    out.extend(rest.iter().rev());
    out
}

/// Refuses every place but a scratch folder, creating nothing.
pub fn check(dir: &Path) -> Result<PathBuf> {
    let real = resolved(dir);
    for var in ["HOME", "USERPROFILE"] {
        if let Some(home) = std::env::var_os(var) {
            let config = resolved(&Path::new(&home).join(".musaic"));
            if real.starts_with(&config) {
                return Err(format!(
                    "refused: {} is in the app's config folder",
                    dir.display()
                ));
            }
        }
    }
    if !musaic_api::verification::scratch_dir_ok(&real) {
        return Err(format!(
            "refused: {} is neither under the temp directory nor in a `work` folder",
            dir.display()
        ));
    }
    Ok(real)
}

/// The work folder for `prepare` and `build`: new, empty, or one the harness
/// made.
pub fn claim(dir: &Path) -> Result<PathBuf> {
    let dir = check(dir)?;
    if dir.exists() && !dir.join(MARKER).is_file() {
        let empty = std::fs::read_dir(&dir).map_err(text)?.next().is_none();
        if !empty {
            return Err(format!(
                "refused: {} is not empty and the harness did not make it",
                dir.display()
            ));
        }
    }
    std::fs::create_dir_all(&dir).map_err(text)?;
    std::fs::write(dir.join(MARKER), "").map_err(text)?;
    Ok(dir)
}

/// The work folder of an earlier `prepare`.
pub fn open(dir: &Path) -> Result<PathBuf> {
    let dir = check(dir)?;
    if !dir.join(MARKER).is_file() {
        return Err(format!("{} holds no prepared catalog", dir.display()));
    }
    Ok(dir)
}

/// A copy of one catalog file in a folder of its own, removed when dropped.
pub struct Copy {
    dir: tempfile::TempDir,
}

impl Copy {
    /// `master` must be whole in itself: no write-ahead log beside it.
    pub fn of(work: &Path, master: &Path) -> Result<Self> {
        let mut wal = master.as_os_str().to_owned();
        wal.push("-wal");
        if std::fs::metadata(&wal).is_ok_and(|m| m.len() > 0) {
            return Err(format!(
                "{} has a write-ahead log: the copy would be partial",
                master.display()
            ));
        }
        let copies = work.join("copies");
        std::fs::create_dir_all(&copies).map_err(text)?;
        let dir = tempfile::tempdir_in(&copies).map_err(text)?;
        let to = dir
            .path()
            .join(master.file_name().ok_or("the catalog has no name")?);
        std::fs::copy(master, &to).map_err(text)?;
        // Otherwise the first commit measured would pay for writing the copy.
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&to)
            .map_err(text)?;
        file.sync_all().map_err(text)?;
        // And a warm sample finds the copy in the cache.
        std::io::copy(
            &mut std::fs::File::open(&to).map_err(text)?,
            &mut std::io::sink(),
        )
        .map_err(text)?;
        Ok(Self { dir })
    }

    pub fn dir(&self) -> &Path {
        self.dir.path()
    }
}

/// Whether a file's cached pages can be dropped here.
pub const CAN_EVICT: bool = cfg!(target_os = "linux");

/// Drop the cached pages of `file` and of its write-ahead log (Linux).
pub fn evict(file: &Path) -> Result<()> {
    let mut wal = file.as_os_str().to_owned();
    wal.push("-wal");
    for path in [file.to_path_buf(), PathBuf::from(wal)] {
        if !path.is_file() {
            continue;
        }
        std::fs::File::open(&path)
            .and_then(|f| f.sync_all())
            .map_err(text)?;
        let mut input = std::ffi::OsString::from("if=");
        input.push(&path);
        let done = std::process::Command::new("dd")
            .arg(input)
            .args(["iflag=nocache", "count=0", "status=none"])
            .status()
            .map_err(text)?;
        if !done.success() {
            return Err(format!("could not drop the cache of {}", path.display()));
        }
    }
    Ok(())
}
