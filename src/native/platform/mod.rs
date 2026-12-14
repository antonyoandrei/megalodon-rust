//! Desktop integration. Keep OS APIs out of the media and view layers.
use std::{
    fs::{self, File, OpenOptions},
    path::Path,
};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::*;

#[cfg(target_os = "linux")]
mod vault;
#[cfg(target_os = "linux")]
pub(crate) use vault::protect;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(crate) use linux::*;

pub fn instance_lock(dir: &Path) -> Result<Option<File>, String> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|_| "No se puede abrir la configuración local.")?;
    }
    #[cfg(windows)]
    fs::create_dir_all(dir).map_err(|_| "No se puede abrir la configuración local.")?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("native.lock"))
        .map_err(|_| "No se puede abrir el bloqueo de la aplicación.")?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(_) => Err("No se puede comprobar si Megalodon ya está abierto.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusive_lease_releases_on_drop() {
        let path = std::env::temp_dir().join(format!("megalodon-lease-{}", std::process::id()));
        let lease = instance_lock(&path).unwrap().unwrap();
        assert!(instance_lock(&path).unwrap().is_none());
        drop(lease);
        assert!(instance_lock(&path).unwrap().is_some());
        let _ = fs::remove_file(path.join("native.lock"));
        let _ = fs::remove_dir(path);
    }
}
