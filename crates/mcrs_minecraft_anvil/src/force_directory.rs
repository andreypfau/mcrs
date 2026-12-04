use std::io;
use std::path::Path;

#[cfg(unix)]
pub fn force_directory(directory: &Path) -> io::Result<()> {
    std::fs::File::open(directory)?.sync_all()
}

#[cfg(not(unix))]
pub fn force_directory(_: &Path) -> io::Result<()> {
    Ok(())
}
