//! The free space of the volume a path is on (spec 021). A reading that fails
//! is unknown, and an unknown counts as too little.

use std::io;
use std::path::Path;

/// How free space is read; tests script it.
pub type SpaceProbe<'a> = &'a dyn Fn(&Path) -> io::Result<u64>;

/// The bytes this process may still write on the volume of `path`. A folder
/// not yet made is asked about through its nearest parent that exists.
pub fn available(path: &Path) -> io::Result<u64> {
    let mut at = path;
    loop {
        match fs4::available_space(at) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => match at.parent() {
                Some(parent) => at = parent,
                None => return Err(e),
            },
            answer => return answer,
        }
    }
}

/// Whether two existing folders are on one volume, where that can be told.
pub(crate) fn same_volume(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let device = |p: &Path| {
            p.ancestors()
                .find_map(|p| std::fs::metadata(p).ok())
                .map(|m| m.dev())
        };
        matches!((device(a), device(b)), (Some(a), Some(b)) if a == b)
    }
    #[cfg(not(unix))]
    {
        let _ = (a, b);
        false
    }
}
