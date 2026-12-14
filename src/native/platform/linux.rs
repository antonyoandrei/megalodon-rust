use std::{os::unix::fs::PermissionsExt, path::PathBuf};
fn home() -> PathBuf {
    std::env::home_dir()
        .filter(|p| p.is_absolute())
        .expect("Directorio de usuario no disponible")
}

pub fn data_dir() -> PathBuf {
    if cfg!(feature = "dev-preview") && !cfg!(test) {
        return data_root().join("dev-preview");
    }
    std::env::var_os("MEGALODON_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(data_root)
}

pub fn pick_folder() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Elige la carpeta de tu biblioteca")
        .pick_folder()
}

pub fn pick_image() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Elige una imagen")
        .add_filter("Imágenes", &["png", "jpg", "jpeg", "webp"])
        .pick_file()
}

pub fn rclone_executable() -> Option<PathBuf> {
    let paths = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&paths)
        .filter(|dir| dir.is_absolute())
        .map(|p| p.join("rclone"))
        .chain(RCLONE_PATHS.iter().map(PathBuf::from))
        .find(|p| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

pub fn prepare_rclone() -> Result<PathBuf, String> {
    rclone_executable()
        .ok_or_else(|| "Instala rclone para conectar Drive o WebDAV y vuelve a intentarlo.".into())
}

pub const EMPTY_CONFIG: &str = "/dev/null";
pub const FOLDER_HINT: &str = "/home/usuario/Vídeos";

/// Listen for atomic renames from the second instance. Watch before reading
/// so a request arriving while the first window starts cannot be missed.
pub async fn listen_for_activation(activate: impl Fn(Option<String>)) {
    use futures_util::StreamExt;
    use inotify::{Inotify, WatchMask};
    let dir = data_dir();
    let path = dir.join("activate.json");
    let watch = Inotify::init().and_then(|watch| {
        watch.watches().add(&dir, WatchMask::MOVED_TO)?;
        watch.into_event_stream([0; 4096])
    });
    let mut watch = watch.ok();
    loop {
        if let Ok(bytes) = std::fs::read(&path) {
            let _ = std::fs::remove_file(&path);
            if let Ok(request) = serde_json::from_slice(&bytes) {
                activate(request);
            }
        }
        let Some(fd) = &mut watch else {
            // Inotify quota exhausted. Only the worker polls, never the UI.
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            continue;
        };
        if !matches!(fd.next().await, Some(Ok(_))) {
            watch = None;
        }
    }
}

pub const MPV_ERROR: &str = "No se pudo cargar libmpv. Instala libmpv2 desde tu distribución.";
pub const FONTS: [&str; 4] = [
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
];

fn xdg_data(root: Option<PathBuf>, home: impl FnOnce() -> PathBuf) -> PathBuf {
    root.filter(|path| path.is_absolute())
        .unwrap_or_else(|| home().join(".local/share"))
}

fn data_root() -> PathBuf {
    xdg_data(std::env::var_os("XDG_DATA_HOME").map(PathBuf::from), home).join("megalodon")
}

pub fn mpv_candidates() -> Vec<PathBuf> {
    // Let the dynamic loader honor the distro's multiarch paths.
    vec!["libmpv.so.2".into()]
}

pub fn software_renderer(renderer: &str) -> bool {
    let name = renderer.to_ascii_lowercase();
    [
        "llvmpipe",
        "softpipe",
        "swrast",
        "software rasterizer",
        "swiftshader",
    ]
    .iter()
    .any(|driver| name.contains(driver))
}

const RCLONE_PATHS: &[&str] = &["/usr/bin/rclone", "/usr/local/bin/rclone"];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn software_fallback_does_not_replace_gpu_rendering() {
        assert!(software_renderer("llvmpipe (LLVM 20.1.2, 256 bits)"));
        assert!(!software_renderer("Mesa Intel(R) Graphics"));
        assert!(!software_renderer("NVIDIA GeForce RTX"));
        assert!(!software_renderer("AMD Radeon Graphics (radeonsi)"));
    }

    #[test]
    fn only_absolute_xdg_paths_override_the_default() {
        let home = || "/home/test".into();
        assert_eq!(
            xdg_data(None, home),
            PathBuf::from("/home/test/.local/share")
        );
        assert_eq!(
            xdg_data(Some("relative".into()), home),
            xdg_data(None, home)
        );
        assert_eq!(
            xdg_data(Some("/var/data".into()), home),
            PathBuf::from("/var/data")
        );
    }
}
