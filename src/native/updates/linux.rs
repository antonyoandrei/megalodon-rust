//! Apply a verified Linux release after eframe has shut down.
//! No privileged app process, shell command, or persistent updater.
use super::{CHANNEL, MAX_PACKAGE, Package, Prepared, Release};
#[cfg(test)]
mod tests;
use flate2::read::GzDecoder;
use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};
use std::{
    fs::{self, File, Permissions},
    io::{Read, Seek, Write},
    os::{
        fd::AsRawFd,
        unix::{
            fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
            process::CommandExt,
        },
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const MAX_BINARY: u64 = 256 * 1024 * 1024;
const INVALID: &str = "El paquete de Linux no es válido. Descárgalo de nuevo.";
const UNAVAILABLE: &str =
    "No se puede actualizar esta instalación. Descarga el paquete desde GitHub.";
const PORTABLE_ERROR: &str =
    "No se pudo sustituir el ejecutable. Comprueba los permisos y el espacio disponible.";

pub fn can_install(package: Package) -> bool {
    if !cfg!(target_arch = "x86_64") {
        return false;
    }
    match package {
        Package::Debian => {
            Path::new("/usr/bin/pkexec").is_file()
                && Path::new("/usr/bin/dpkg").is_file()
                && Path::new("/usr/bin/dpkg-deb").is_file()
                && Path::new("/var/lib/dpkg/info/megalodon.list").is_file()
        }
        Package::Portable => std::env::current_exe().is_ok_and(|exe| portable_target(&exe)),
    }
}

fn portable_target(exe: &Path) -> bool {
    let Some(dir) = exe.parent() else {
        return false;
    };
    exe.file_name().is_some_and(|s| s == "megalodon")
        && dir.join("megalodon.png").is_file()
        && dir.join("docs/copyright").is_file()
        && exe
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.uid() == rustix::process::geteuid().as_raw())
        && rustix::fs::access(
            dir,
            rustix::fs::Access::WRITE_OK | rustix::fs::Access::EXEC_OK,
        )
        .is_ok()
}

// Linux paths can be replaced while a file is open. Copy and hash the same
// bytes, then seal the anonymous file before giving it to tar or dpkg.
pub(super) fn verified_snapshot(package: &Prepared) -> Result<File, String> {
    let source = File::options()
        .read(true)
        .custom_flags(
            rustix::fs::OFlags::NOFOLLOW.bits() as i32 | rustix::fs::OFlags::NONBLOCK.bits() as i32,
        )
        .open(&package.path)
        .map_err(|_| INVALID)?;
    let meta = source.metadata().map_err(|_| INVALID)?;
    if !meta.is_file() || !(1..=MAX_PACKAGE).contains(&meta.len()) {
        return Err(INVALID.into());
    }
    let mut snapshot = File::from(
        memfd_create(
            "Megalodon-update",
            MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING,
        )
        .map_err(|_| "No se pudo preparar la actualización en memoria.")?,
    );
    super::copy_verified(
        &mut source.take(meta.len() + 1),
        &mut snapshot,
        &package.hash,
        meta.len(),
        &std::sync::atomic::AtomicBool::new(false),
        &mut |_, _| {},
    )?;
    fcntl_add_seals(
        &snapshot,
        SealFlags::WRITE | SealFlags::GROW | SealFlags::SHRINK | SealFlags::SEAL,
    )
    .map_err(|_| INVALID)?;
    snapshot.rewind().map_err(|_| INVALID)?;
    Ok(snapshot)
}

const DEFERRED: &str = "update-deferred.json";

pub(super) fn deferred_tag() -> Option<String> {
    let path = crate::data::data_dir().join(DEFERRED);
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

pub struct Install {
    pub release: Release,
    pub package: Prepared,
    pub restart: bool,
}

impl Install {
    fn apply(&self, exe: &Path) -> Result<(), String> {
        let release = &self.release;
        if !release.automatic(CHANNEL)
            || release.digest.as_ref() != Some(&self.package.hash)
            || release.package != Package::current()
            || !can_install(release.package)
        {
            return Err(UNAVAILABLE.into());
        }
        let snapshot = self.package.verified_file()?;
        match release.package {
            Package::Debian => install_deb(&snapshot, &release.version)?,
            Package::Portable => replace_portable(snapshot, &release.version, exe)?,
        }
        let _ = fs::remove_file(&self.package.path);
        Ok(())
    }

    pub fn finish(self, lease: File) {
        // Keep the single-instance lock through installation and release it
        // before any explicit restart. Never re-open on an ordinary close.
        let exe = std::env::current_exe().map_err(|_| UNAVAILABLE.to_owned());
        let result = exe
            .as_deref()
            .map_err(Clone::clone)
            .and_then(|path| self.apply(path));
        if let Err(reason) = result {
            // A cancelled or failed authorization must not prompt again on every exit.
            let _ = crate::data::save_json(DEFERRED, &self.release.tag);
            let _ = crate::data::save_json("update-failed.json", &reason);
        } else {
            let _ = fs::remove_file(crate::data::data_dir().join(DEFERRED));
        }
        if self.restart
            && let Ok(path) = exe
        {
            drop(lease);
            let _ = Command::new(path).exec();
            let _ = crate::data::save_json(
                "update-failed.json",
                &"Abre Megalodon manualmente para continuar.",
            );
        }
    }
}

fn deb_path(snapshot: &File, version: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(format!(
        "/proc/{}/fd/{}",
        std::process::id(),
        snapshot.as_raw_fd()
    ));
    let output = Command::new("/usr/bin/dpkg-deb")
        .arg("--field")
        .arg(&path)
        .args(["Package", "Version", "Architecture"])
        .env("LC_ALL", "C")
        .output()
        .map_err(|_| UNAVAILABLE)?;
    if !output.status.success()
        || output.stdout
            != format!("Package: megalodon\nVersion: {version}\nArchitecture: amd64\n").as_bytes()
    {
        return Err(INVALID.into());
    }
    Ok(path)
}

fn install_deb(snapshot: &File, version: &str) -> Result<(), String> {
    // Only the system package manager gets privileges, through the desktop's
    // normal authorization dialog. The parent keeps the sealed descriptor open.
    let path = deb_path(snapshot, version)?;
    let status = Command::new("/usr/bin/pkexec")
        .args([
            "--disable-internal-agent",
            "/usr/bin/dpkg",
            "--refuse-downgrade",
            "--install",
        ])
        .arg(path)
        .current_dir("/")
        .stdin(Stdio::null())
        .status()
        .map_err(|_| UNAVAILABLE)?;
    match status.code() {
        Some(0) => Ok(()),
        Some(126) => Err("Has cancelado la autorización. Puedes volver a intentarlo en Ajustes.".into()),
        Some(127) => Err("Linux necesita autorización para instalar el paquete. Comprueba el agente de polkit.".into()),
        _ => Err("El gestor de paquetes no pudo instalar la actualización. Prueba de nuevo cuando termine cualquier otra instalación.".into()),
    }
}

fn replace_portable(snapshot: File, version: &str, exe: &Path) -> Result<(), String> {
    if !portable_target(exe) {
        return Err(UNAVAILABLE.into());
    }
    let dir = exe.parent().ok_or(UNAVAILABLE)?;
    let expected = PathBuf::from(format!("Megalodon-{version}-linux-x64/megalodon"));
    // Never unpack a tree over a user's directory. Copy just the exact regular
    // executable into a new sibling so a failed update leaves the original intact.
    let mut archive =
        tar::Archive::new(GzDecoder::new(snapshot).take(MAX_BINARY + 32 * 1024 * 1024));
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| PORTABLE_ERROR)?;
    let mut found = false;
    for entry in archive.entries().map_err(|_| INVALID)? {
        let mut entry = entry.map_err(|_| INVALID)?;
        if entry.path().map_err(|_| INVALID)?.as_ref() != expected {
            continue;
        }
        if found
            || !entry.header().entry_type().is_file()
            || !(64..=MAX_BINARY).contains(&entry.size())
        {
            return Err(INVALID.into());
        }
        let mut header = [0; 64];
        entry.read_exact(&mut header).map_err(|_| INVALID)?;
        if !header.starts_with(b"\x7fELF\x02\x01\x01") || header[18..20] != [62, 0] {
            return Err(INVALID.into());
        }
        tmp.write_all(&header).map_err(|_| PORTABLE_ERROR)?;
        let copied = std::io::copy(&mut entry, &mut tmp).map_err(|_| PORTABLE_ERROR)?;
        if copied + 64 != entry.size() {
            return Err(INVALID.into());
        }
        found = true;
    }
    // Read through the gzip trailer, including its CRC, before committing.
    let mut stream = archive.into_inner();
    std::io::copy(&mut stream, &mut std::io::sink()).map_err(|_| INVALID)?;
    if !found || stream.limit() == 0 {
        return Err(INVALID.into());
    }
    let mode = exe
        .metadata()
        .map_err(|_| PORTABLE_ERROR)?
        .permissions()
        .mode()
        & 0o755;
    tmp.as_file()
        .set_permissions(Permissions::from_mode(mode))
        .map_err(|_| PORTABLE_ERROR)?;
    tmp.as_file().sync_all().map_err(|_| PORTABLE_ERROR)?;
    tmp.persist(exe).map_err(|_| PORTABLE_ERROR)?;
    let _ = File::open(dir).and_then(|d| d.sync_all());
    Ok(())
}
