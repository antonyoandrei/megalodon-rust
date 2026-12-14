//! Release metadata is embedded by CI. No hard-coded owner or unrelated update feed.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub const INTERVAL: Duration = Duration::from_secs(15 * 60);
pub const CHANNEL: &str = match option_env!("MEGALODON_UPDATE_REPO") {
    Some(value) => value,
    None => "",
};
pub const BUILD: Option<&str> = option_env!("MEGALODON_BUILD_COMMIT");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Manual,
    Notify,
    OnExit,
}

impl Mode {
    pub fn from_preferences(check: bool, install: bool) -> Self {
        match (check, install) {
            (false, _) => Self::Manual,
            (true, false) => Self::Notify,
            (true, true) => Self::OnExit,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::Notify => "Avisar",
            Self::OnExit => "Instalar al cerrar",
        }
    }
}

#[derive(Clone)]
pub struct Release {
    pub name: String,
    pub version: String,
    pub url: String,
    pub checksum_url: String,
    pub filename: String,
    pub tag: String,
    pub repository: String,
    pub digest: Option<String>,
}
impl Release {
    pub fn automatic(&self, channel: &str) -> bool {
        !channel.is_empty()
            && self.repository.eq_ignore_ascii_case(channel)
            && self.digest.is_some()
            && self
                .tag
                .strip_prefix("build-")
                .is_some_and(|s| is_hex(s, 40))
    }
}

fn is_hex(value: &str, count: usize) -> bool {
    value.len() == count && value.bytes().all(|b| b.is_ascii_hexdigit())
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}
#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    name: Option<String>,
    draft: bool,
    published_at: Option<String>,
    assets: Vec<Asset>,
}
pub fn repository(input: &str) -> Result<String, String> {
    let input = input.trim();
    let pieces: Vec<_> = input.split('/').collect();
    if pieces.len() != 2
        || pieces.iter().any(|s| {
            s.is_empty()
                || *s == "."
                || *s == ".."
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        })
    {
        return Err("Indica un repositorio como usuario/megalodon.".into());
    }
    Ok(input.into())
}
fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent(concat!("Megalodon/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(180))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 || !trusted_download(attempt.url()) {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|_| "No se pudo preparar la actualización.".into())
}
fn trusted_download(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "api.github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
            )
        )
}
fn asset_url(url: &str, repo: &str, tag: &str, name: &str) -> bool {
    !tag.is_empty()
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
        && !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
        && reqwest::Url::parse(url).is_ok_and(|u| {
            trusted_download(&u)
                && u.host_str() == Some("github.com")
                && u.path() == format!("/{repo}/releases/download/{tag}/{name}")
                && u.query().is_none()
                && u.fragment().is_none()
        })
}
fn version(v: &str) -> Option<(u64, u64, u64)> {
    let mut p = v.trim_start_matches('v').split('.');
    let version = (
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
    );
    p.next().is_none().then_some(version)
}
pub fn check(repo: &str) -> Result<Option<Release>, String> {
    let build = env!("MEGALODON_BUILD_TIMESTAMP")
        .parse::<i64>()
        .unwrap_or(i64::MAX);
    check_since(
        repo,
        version(env!("CARGO_PKG_VERSION")).unwrap(),
        build,
        BUILD,
    )
}

fn check_since(
    repo: &str,
    current: (u64, u64, u64),
    build: i64,
    commit: Option<&str>,
) -> Result<Option<Release>, String> {
    let repo = repository(repo)?;
    let response = client()?
        .get(format!(
            "https://api.github.com/repos/{repo}/releases?per_page=20"
        ))
        .timeout(Duration::from_secs(15))
        .send()
        .map_err(|_| "No se pudo comprobar si hay actualizaciones.")?;
    let response = response
        .error_for_status()
        .map_err(|_| "No se encuentran versiones públicas en este repositorio.")?;
    let mut bytes = vec![];
    response
        .take(2_000_001)
        .read_to_end(&mut bytes)
        .map_err(|_| "No se pudieron leer las versiones.")?;
    if bytes.len() > 2_000_000 {
        return Err("La respuesta de versiones es demasiado grande.".into());
    }
    let releases: Vec<GithubRelease> =
        serde_json::from_slice(&bytes).map_err(|_| "Respuesta de versiones no válida.")?;
    Ok(select_release(releases, &repo, current, build, commit))
}

fn select_release(
    releases: Vec<GithubRelease>,
    repo: &str,
    current: (u64, u64, u64),
    build: i64,
    commit: Option<&str>,
) -> Option<Release> {
    let timestamp = |release: &GithubRelease| {
        release
            .published_at
            .as_deref()
            .and_then(|date| {
                time::OffsetDateTime::parse(date, &time::format_description::well_known::Rfc3339)
                    .ok()
            })
            .map(|d| d.unix_timestamp())
    };
    // A CI build may have been compiled on a machine with a different clock.
    // Compare publication times if the installed revision is still listed.
    let local_tag = commit.map(|id| format!("build-{id}"));
    let baseline = releases
        .iter()
        .find(|r| !r.draft && Some(&r.tag_name) == local_tag.as_ref())
        .and_then(timestamp)
        .unwrap_or(build);
    let mut best = None;
    let mut best_order = (current, baseline);
    for release in releases.into_iter().filter(|r| !r.draft) {
        let Some(installer) = release.assets.iter().find(|a| {
            a.name.starts_with("Megalodon-") && a.name.ends_with("-windows-x64-setup.exe")
        }) else {
            continue;
        };
        let Some(checksum) = release.assets.iter().find(|a| a.name == "SHA256SUMS.txt") else {
            continue;
        };
        let ver = installer
            .name
            .trim_start_matches("Megalodon-")
            .trim_end_matches("-windows-x64-setup.exe");
        let Some(next) = version(ver) else { continue };
        let Some(published) = timestamp(&release) else {
            continue;
        };
        let same_commit = Some(&release.tag_name) == local_tag.as_ref();
        if same_commit || (next, published) <= best_order {
            continue;
        }
        if !asset_url(
            &installer.browser_download_url,
            repo,
            &release.tag_name,
            &installer.name,
        ) || !asset_url(
            &checksum.browser_download_url,
            repo,
            &release.tag_name,
            &checksum.name,
        ) {
            continue;
        }
        let digest = installer
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|s| is_hex(s, 64))
            .map(str::to_ascii_lowercase);
        if installer.digest.is_some() && digest.is_none() {
            continue;
        }
        best_order = (next, published);
        best = Some(Release {
            name: release.name.unwrap_or_else(|| format!("Megalodon {ver}")),
            version: ver.into(),
            url: installer.browser_download_url.clone(),
            checksum_url: checksum.browser_download_url.clone(),
            filename: installer.name.clone(),
            tag: release.tag_name,
            repository: repo.to_owned(),
            digest,
        });
    }
    best
}

pub struct Prepared {
    pub path: PathBuf,
    pub hash: String,
}
impl Prepared {
    // Keep an exclusive writer/delete lock between the final hash and CreateProcess.
    pub fn verified_file(&self) -> Result<std::fs::File, String> {
        use std::os::windows::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&self.path)
            .map_err(|_| "No se puede abrir el paquete. Descárgalo de nuevo.")?;
        let mut sha = Sha256::new();
        let len = file.metadata().map_err(|_| "Paquete no disponible.")?.len();
        if len == 0
            || len > 600_000_000
            || std::io::copy(&mut file, &mut sha).is_err()
            || format!("{:x}", sha.finalize()) != self.hash
        {
            return Err("El paquete ha cambiado. Vuelve a descargarlo.".into());
        }
        Ok(file)
    }
}
pub fn download(
    release: &Release,
    dir: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> Result<Prepared, String> {
    let repo = repository(&release.repository)?;
    if !asset_url(&release.url, &repo, &release.tag, &release.filename)
        || !asset_url(&release.checksum_url, &repo, &release.tag, "SHA256SUMS.txt")
    {
        return Err("La actualización no pertenece al repositorio configurado.".into());
    }
    std::fs::create_dir_all(dir).map_err(|_| "No se puede guardar la actualización.")?;
    // On exit a network worker can be terminated mid-write. Only reclaim
    // old partial files created by this downloader, never a current transfer.
    if let Ok(files) = std::fs::read_dir(dir) {
        for entry in files.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if name
                .strip_prefix("Megalodon-update.")
                .and_then(|v| v.strip_suffix(".download"))
                .and_then(|v| v.split_once('-'))
                .is_some_and(|(pid, time)| {
                    pid.parse::<u32>().is_ok() && time.parse::<u128>().is_ok()
                })
                && entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age > Duration::from_secs(3600))
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    let client = client()?;
    let response = client
        .get(&release.checksum_url)
        .send()
        .map_err(|_| "No se pudo descargar la comprobación del paquete.")?
        .error_for_status()
        .map_err(|_| "No se encuentra la comprobación del paquete.")?;
    let mut checksums = String::new();
    response
        .take(32_769)
        .read_to_string(&mut checksums)
        .map_err(|_| "Comprobación no válida.")?;
    if checksums.len() > 32_768 {
        return Err("La lista de sumas supera el tamaño permitido.".into());
    }
    let expected = checksum_for(&checksums, &release.filename)
        .ok_or("Falta la suma SHA-256 de este instalador.")?;
    if release
        .digest
        .as_ref()
        .is_some_and(|digest| digest != &expected)
    {
        return Err("El instalador y la suma publicada no coinciden.".into());
    }
    let target = dir.join("Megalodon-update.exe");
    let prepared = Prepared {
        path: target.clone(),
        hash: expected.clone(),
    };
    if prepared.verified_file().is_ok() {
        return Ok(prepared);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("Descarga cancelada.".into());
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = target.with_extension(format!("{}-{nonce}.download", std::process::id()));
    let result = (|| {
        let mut response = client
            .get(&release.url)
            .send()
            .map_err(|_| "No se pudo descargar la actualización.")?
            .error_for_status()
            .map_err(|_| "El paquete no está disponible.")?;
        let total = response.content_length().unwrap_or(0);
        if total > 600_000_000 {
            return Err("El paquete supera el tamaño permitido.".into());
        }
        let mut file = std::fs::File::create(&temporary)
            .map_err(|_| "No se pudo guardar la actualización.")?;
        copy_verified(
            &mut response,
            &mut file,
            &expected,
            total,
            cancel,
            &mut progress,
        )?;
        file.sync_all()
            .map_err(|_| "No se pudo guardar la actualización.")?;
        drop(file);
        if cancel.load(Ordering::Relaxed) {
            return Err("Descarga cancelada.".into());
        }
        std::fs::rename(&temporary, &target).map_err(|_| "No se pudo preparar el instalador.")?;
        Ok(prepared)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temporary);
    }
    result
}
fn copy_verified(
    reader: &mut impl Read,
    writer: &mut impl Write,
    expected: &str,
    total: u64,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(u64, u64),
) -> Result<(), String> {
    let mut hash = Sha256::new();
    let mut read = 0u64;
    let mut buffer = [0u8; 65536];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Descarga cancelada.".into());
        }
        let count = reader
            .read(&mut buffer)
            .map_err(|_| "La descarga se interrumpió. Puedes volver a intentarlo.")?;
        if count == 0 {
            break;
        }
        read += count as u64;
        if read > 600_000_000 {
            return Err("Paquete demasiado grande.".into());
        }
        hash.update(&buffer[..count]);
        writer
            .write_all(&buffer[..count])
            .map_err(|_| "No se pudo guardar la actualización.")?;
        progress(read, total);
    }
    if read == 0 || (total > 0 && read != total) || format!("{:x}", hash.finalize()) != expected {
        return Err(
            "El paquete descargado no supera la comprobación de integridad. Vuelve a descargarlo."
                .into(),
        );
    }
    Ok(())
}
fn checksum_for(text: &str, filename: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        (file == filename && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}
#[derive(Default)]
pub struct State {
    pub checking: bool,
    pub checked: bool,
    pub release: Option<Release>,
    pub downloading: bool,
    pub progress: (u64, u64),
    pub ready: Option<Prepared>,
    pub error: Option<String>,
    pub dismissed: bool,
    pub request: u64,
    pub cancel: Arc<AtomicBool>,
    pub last_check: Option<Instant>,
    pub repo_input: Option<String>,
    pub installing: bool,
    pub installed: bool,
}

impl State {
    pub fn new() -> Self {
        let installed = !cfg!(feature = "dev-preview")
            && std::env::current_exe().ok().is_some_and(|exe| {
                std::env::var_os("LOCALAPPDATA").is_some_and(|local| {
                    let expected = PathBuf::from(local).join("Programs/Megalodon");
                    expected.join("installation.json").is_file()
                        && exe.canonicalize().ok().is_some_and(|path| {
                            Some(path) == expected.join("Megalodon.exe").canonicalize().ok()
                        })
                })
            });
        Self {
            installed,
            ..Self::default()
        }
    }
    pub fn reset(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        *self = Self {
            installed: self.installed,
            request: self.request.wrapping_add(1),
            ..Self::default()
        };
    }
    pub fn due(&self, mode: Mode, watching: bool) -> bool {
        mode != Mode::Manual
            && !watching
            && !self.checking
            && !self.downloading
            && !self.installing
            && self.ready.is_none()
            && self.last_check.is_none_or(|t| t.elapsed() >= INTERVAL)
    }
    pub fn can_install_on_exit(&self, mode: Mode, channel: &str) -> bool {
        mode == Mode::OnExit
            && self.installed
            && !self.installing
            && self.ready.is_some()
            && self.release.as_ref().is_some_and(|r| r.automatic(channel))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn snapshot(sha: char, date: &str, version: &str) -> GithubRelease {
        let tag = format!("build-{}", sha.to_string().repeat(40));
        let asset = |name: &str| Asset {
            name: name.into(),
            browser_download_url: format!(
                "https://github.com/me/app/releases/download/{tag}/{name}"
            ),
            digest: Some(format!("sha256:{}", "a".repeat(64))),
        };
        GithubRelease {
            draft: false,
            name: None,
            published_at: Some(date.into()),
            assets: vec![
                asset(&format!("Megalodon-{version}-windows-x64-setup.exe")),
                asset("SHA256SUMS.txt"),
            ],
            tag_name: tag,
        }
    }

    #[test]
    fn newest_published_build_wins_even_without_a_version_bump() {
        let mut bad = snapshot('c', "2026-03-01T10:00:00Z", "0.3.7");
        bad.assets[0].browser_download_url.push_str("?override=1");
        let releases = vec![
            snapshot('a', "2026-01-01T10:00:00Z", "0.3.6"),
            snapshot('b', "2026-02-01T10:00:00Z", "0.3.6"),
            bad,
            snapshot('d', "2026-01-15T10:00:00Z", "0.3.6"),
            snapshot('e', "2026-05-01T10:00:00Z", "0.3.5"),
        ];
        let r = select_release(
            releases,
            "me/app",
            (0, 3, 6),
            i64::MAX,
            Some(&"d".repeat(40)),
        )
        .unwrap();
        assert_eq!(r.tag, format!("build-{}", "b".repeat(40)));
        assert!(r.automatic("me/app"));
        assert!(!r.automatic("other/app"));
        assert!(
            select_release(
                vec![
                    snapshot('a', "2026-01-01T10:00:00Z", "0.3.6"),
                    snapshot('d', "2026-01-15T10:00:00Z", "0.3.6")
                ],
                "me/app",
                (0, 3, 6),
                0,
                Some(&"d".repeat(40))
            )
            .is_none()
        );
        assert!(
            select_release(
                vec![snapshot('a', "2026-01-01T10:00:00Z", "0.3.6")],
                "me/app",
                (0, 3, 6),
                i64::MAX,
                None
            )
            .is_none()
        );
    }

    #[test]
    fn opt_in_is_required_and_leaving_auto_disarms_the_installer() {
        let mut state = State {
            installed: true,
            ..Default::default()
        };
        assert_eq!(Mode::from_preferences(true, false), Mode::Notify);
        assert!(!state.due(Mode::Manual, false));
        assert!(!state.due(Mode::OnExit, true));
        assert!(state.due(Mode::OnExit, false));
        state.last_check = Some(Instant::now());
        assert!(!state.due(Mode::OnExit, false));
        state.release = select_release(
            vec![snapshot('a', "2026-01-01T10:00:00Z", "0.3.6")],
            "me/app",
            (0, 3, 6),
            0,
            None,
        );
        state.ready = Some(Prepared {
            path: "ignored".into(),
            hash: String::new(),
        });
        assert!(!state.can_install_on_exit(Mode::Notify, "me/app"));
        assert!(state.can_install_on_exit(Mode::OnExit, "me/app"));
        assert!(!state.can_install_on_exit(Mode::OnExit, "other/app"));
        let cancel = state.cancel.clone();
        let old_request = state.request;
        state.reset();
        assert!(cancel.load(Ordering::Relaxed));
        assert_ne!(state.request, old_request);
        assert!(!state.can_install_on_exit(Mode::OnExit, "me/app"));
    }

    #[test]
    fn staged_file_is_verified_again_before_installation() {
        let path =
            std::env::temp_dir().join(format!("megalodon-update-{}.test", std::process::id()));
        std::fs::write(&path, b"verified").unwrap();
        let staged = Prepared {
            path,
            hash: format!("{:x}", Sha256::digest(b"verified")),
        };
        let handle = staged.verified_file().unwrap();
        assert!(std::fs::write(&staged.path, b"replaced").is_err());
        drop(handle);
        std::fs::write(&staged.path, b"replaced").unwrap();
        assert!(staged.verified_file().is_err());
        std::fs::remove_file(staged.path).unwrap();
    }

    #[test]
    #[ignore = "Live public Releases and installer download, no installation"]
    fn published_package_from_an_older_build() {
        let release = check_since(CHANNEL, (0, 0, 0), 0, None).unwrap().unwrap();
        assert!(release.automatic(CHANNEL));
        let dir =
            std::env::temp_dir().join(format!("megalodon-updater-test-{}", std::process::id()));
        let ready = download(&release, &dir, &AtomicBool::new(false), |_, _| {}).unwrap();
        let mut package = ready.verified_file().unwrap();
        use std::io::{Seek, SeekFrom};
        package.seek(SeekFrom::End(-16)).unwrap();
        let mut footer = [0; 16];
        package.read_exact(&mut footer).unwrap();
        assert_eq!(&footer, b"MEGALODON-RUST01");
        drop(package);
        std::fs::remove_file(ready.path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn download_rejects_truncation_tampering_and_failed_writes() {
        let package = b"test-package-for-integrity";
        let expected = format!("{:x}", Sha256::digest(package));
        assert!(
            copy_verified(
                &mut &package[..],
                &mut vec![],
                &expected,
                package.len() as u64,
                &AtomicBool::new(false),
                &mut |_, _| {}
            )
            .is_ok()
        );
        assert!(
            copy_verified(
                &mut &package[..10],
                &mut vec![],
                &expected,
                package.len() as u64,
                &AtomicBool::new(false),
                &mut |_, _| {}
            )
            .is_err()
        );
        assert!(
            copy_verified(
                &mut &b"tampered-package"[..],
                &mut vec![],
                &expected,
                0,
                &AtomicBool::new(false),
                &mut |_, _| {}
            )
            .is_err()
        );
        assert!(
            copy_verified(
                &mut &package[..],
                &mut [0u8; 2].as_mut_slice(),
                &expected,
                0,
                &AtomicBool::new(false),
                &mut |_, _| {}
            )
            .is_err()
        );
    }
    #[test]
    fn updater_rejects_other_hosts_and_path_injection() {
        assert!(repository("owner/repo").is_ok());
        assert!(repository("../x").is_err());
        assert!(repository("https://host/repo").is_err());
        assert!(asset_url(
            "https://github.com/owner/repo/releases/download/v1/Megalodon.exe",
            "owner/repo",
            "v1",
            "Megalodon.exe"
        ));
        assert!(!asset_url(
            "https://github.com.evil/owner/repo/releases/download/v1/Megalodon.exe",
            "owner/repo",
            "v1",
            "Megalodon.exe"
        ));
        assert!(!trusted_download(
            &reqwest::Url::parse("http://github.com/x").unwrap()
        ));
        assert!(
            checksum_for(
                &format!("{}  different.exe", "a".repeat(64)),
                "Megalodon.exe"
            )
            .is_none()
        );
        assert_eq!(
            checksum_for(
                &format!("{}  Megalodon.exe", "A".repeat(64)),
                "Megalodon.exe"
            ),
            Some("a".repeat(64))
        );
        assert!(version("0.10.0") > version("0.3.9"));
    }
}
