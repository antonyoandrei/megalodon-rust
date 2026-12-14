use super::*;
use crate::updates::{self, CHECKSUMS, TAG_PREFIX};
use std::sync::atomic::AtomicBool;

fn portable_dir(dir: &Path) -> PathBuf {
    fs::create_dir_all(dir.join("docs")).unwrap();
    fs::write(dir.join("docs/copyright"), b"keep").unwrap();
    fs::write(dir.join("megalodon.png"), b"icon").unwrap();
    let exe = dir.join("megalodon");
    fs::write(&exe, b"old").unwrap();
    fs::set_permissions(&exe, Permissions::from_mode(0o755)).unwrap();
    exe
}

fn archive(dir: &Path, contents: &[&[u8]], symlink: bool) -> File {
    let path = dir.join("fixture.tar.gz");
    let file = File::create(&path).unwrap();
    let gz = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
    let mut tar = tar::Builder::new(gz);
    for bytes in contents {
        let mut header = tar::Header::new_gnu();
        if symlink {
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_link_name("megalodon.png").unwrap();
        }
        header.set_size(bytes.len() as u64);
        header.set_mode(0o755);
        tar.append_data(&mut header, "Megalodon-1.0.0-linux-x64/megalodon", *bytes)
            .unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap();
    File::open(path).unwrap()
}

#[test]
fn portable_update_is_atomic_and_only_replaces_the_expected_executable() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let exe = portable_dir(dir);
    let mut elf = [0; 128];
    elf[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    elf[18] = 62;
    for (files, symlink, version) in [
        (vec![elf.as_slice()], false, "2.0.0"),
        (vec![b"bad".as_slice()], false, "1.0.0"),
        (vec![elf.as_slice()], true, "1.0.0"),
        (vec![elf.as_slice(), elf.as_slice()], false, "1.0.0"),
    ] {
        assert!(replace_portable(archive(dir, &files, symlink), version, &exe).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"old");
    }
    let truncated = archive(dir, &[&elf], false);
    let len = truncated.metadata().unwrap().len();
    File::options()
        .write(true)
        .open(dir.join("fixture.tar.gz"))
        .unwrap()
        .set_len(len - 4)
        .unwrap();
    assert!(replace_portable(truncated, "1.0.0", &exe).is_err());
    assert_eq!(fs::read(&exe).unwrap(), b"old");

    let running = File::open(&exe).unwrap();
    replace_portable(archive(dir, &[&elf], false), "1.0.0", &exe).unwrap();
    assert_eq!(running.metadata().unwrap().len(), 3);
    assert_eq!(fs::read(&exe).unwrap(), elf);
    assert_eq!(exe.metadata().unwrap().mode() & 0o777, 0o755);
    assert_eq!(fs::read(dir.join("docs/copyright")).unwrap(), b"keep");
    assert_eq!(fs::read(dir.join("megalodon.png")).unwrap(), b"icon");
    fs::remove_file(dir.join("megalodon.png")).unwrap();
    assert!(!portable_target(&exe));
}

// Run dpkg with --no-act only. Compare the updated portable executable with
// the one extracted to a private directory by the system's package reader.
fn verify_pair(deb: Prepared, tar: Prepared, version: &str) {
    let sandbox = tempfile::tempdir().unwrap();
    let snapshot = deb.verified_file().unwrap();
    assert!(deb_path(&snapshot, "0.0.0").is_err());
    let path = deb_path(&snapshot, version).unwrap();
    assert!(
        Command::new("/usr/bin/dpkg")
            .args([
                "--no-act",
                "--log=/dev/null",
                "--refuse-downgrade",
                "--install"
            ])
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let unpack = sandbox.path().join("unpacked");
    assert!(
        Command::new("/usr/bin/dpkg-deb")
            .arg("--extract")
            .arg(path)
            .arg(&unpack)
            .status()
            .unwrap()
            .success()
    );
    let exe = portable_dir(sandbox.path());
    replace_portable(tar.verified_file().unwrap(), version, &exe).unwrap();
    assert_eq!(
        fs::read(exe).unwrap(),
        fs::read(unpack.join("usr/bin/megalodon")).unwrap()
    );
}

#[test]
#[ignore = "Run on Linux right after packaging, without installing anything"]
fn packaged_linux_upgrades() {
    let dir = PathBuf::from(std::env::var_os("MEGALODON_TEST_LINUX_PACKAGES").unwrap());
    let checksums = fs::read_to_string(dir.join(CHECKSUMS)).unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let staged = |package: Package| {
        let name = format!("Megalodon-{version}{}", package.suffix());
        Prepared {
            path: dir.join(&name),
            hash: updates::checksum_for(&checksums, &name).unwrap(),
        }
    };
    verify_pair(staged(Package::Debian), staged(Package::Portable), version);
}

#[test]
#[ignore = "Live Linux Releases and downloads, no system installation"]
fn published_linux_upgrades() {
    let dir = tempfile::tempdir().unwrap();
    let fetch = |package| {
        let release = updates::check_since(package, CHANNEL, (0, 0, 0), 0, None)
            .unwrap()
            .unwrap();
        assert!(release.tag.starts_with(TAG_PREFIX));
        assert!(release.automatic(CHANNEL));
        let staged =
            updates::download(&release, dir.path(), &AtomicBool::new(false), |_, _| {}).unwrap();
        (release, staged)
    };
    let (release, deb) = fetch(Package::Debian);
    let (portable, tar) = fetch(Package::Portable);
    assert_eq!(release.tag, portable.tag);
    eprintln!("Verified {} · {}", release.tag, release.version);
    verify_pair(deb, tar, &release.version);
}
