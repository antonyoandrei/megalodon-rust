"""Build the native Linux release with distro libmpv, rclone and desktop portals."""
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / 'dist'
VERSION = tomllib.loads((ROOT / 'Cargo.toml').read_text())['package']['version']
BASE = f'Megalodon-{VERSION}-linux-x64'
if sys.platform != 'linux' or platform.machine() != 'x86_64':
    raise SystemExit('Se necesita un entorno Linux x86_64.')
os.chdir(ROOT)
os.environ['MEGALODON_PUBLIC_BUILD'] = '1'
subprocess.run(['cargo', 'build', '--locked', '--release', '--features', 'desktop',
                '--bin', 'megalodon-desktop'], check=True)
meta = json.loads(subprocess.check_output(
    ['cargo', 'metadata', '--locked', '--no-deps', '--format-version', '1']))
binary = Path(meta['target_directory']) / 'release/megalodon-desktop'
if not binary.is_file() or 'not found' in subprocess.check_output(['ldd', binary], text=True):
    raise SystemExit('Faltan dependencias del ejecutable.')
DIST.mkdir(exist_ok=True)
deb = DIST / f'{BASE}.deb'
portable = DIST / f'{BASE}.tar.gz'

with tempfile.TemporaryDirectory(prefix='megalodon-linux-') as tmp:
    root = Path(tmp) / 'package'
    doc = root / 'usr/share/doc/megalodon'
    app = root / 'usr/bin/megalodon'
    icon = root / 'usr/share/icons/hicolor/512x512/apps/megalodon.png'
    desktop = root / 'usr/share/applications/megalodon.desktop'
    for folder in (doc, app.parent, icon.parent, desktop.parent, root / 'DEBIAN'):
        folder.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(binary, app)
    app.chmod(0o755)
    shutil.copyfile(ROOT / 'static/brand/mark.png', icon)
    shutil.copyfile(ROOT / 'LICENSE', doc / 'copyright')
    shutil.copyfile(ROOT / 'docs/LINUX.md', doc / 'LEEME.md')
    subprocess.run([sys.executable, 'scripts/licenses.py', '--linux-output', doc / 'licenses'], check=True)
    desktop.write_text("""[Desktop Entry]
Type=Application
Name=Megalodon
Comment=Browse your library and play videos
Comment[es]=Explora tu biblioteca y reproduce vídeos
Exec=megalodon --open %f
TryExec=megalodon
Icon=megalodon
Terminal=false
Categories=AudioVideo;Player;Video;
MimeType=video/mp4;video/x-matroska;video/webm;video/x-msvideo;video/quicktime;
StartupWMClass=megalodon
""")
    if shutil.which('desktop-file-validate'):
        subprocess.run(['desktop-file-validate', desktop], check=True)
    installed_size = sum((p.stat().st_size + 1023) // 1024 for p in root.rglob('*') if p.is_file())
    (root / 'DEBIAN/control').write_text(f"""Package: megalodon
Version: {VERSION}
Architecture: amd64
Section: video
Priority: optional
Maintainer: Megalodon <antonyoandrei@users.noreply.github.com>
Homepage: https://github.com/antonyoandrei/megalodon-rust
Installed-Size: {installed_size}
Depends: libc6 (>= 2.39), libgcc-s1, libssl3t64, libdbus-1-3, libmpv2, libegl1, libgl1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-egl1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxrandr2, xdg-desktop-portal, rclone, ca-certificates, pkexec
Recommends: gnome-keyring | org.freedesktop.secrets, xdg-desktop-portal-gtk | xdg-desktop-portal-kde | xdg-desktop-portal-gnome, fonts-dejavu-core, xdg-utils
Description: Native media player and library
 Play local video and connect to Google Drive, WebDAV or Jellyfin.
""")
    subprocess.run(['dpkg-deb', '--root-owner-group', '--build', root, deb], check=True)
    with tarfile.open(portable, 'w:gz', compresslevel=5) as archive:
        archive.add(app, f'{BASE}/megalodon')
        archive.add(doc, f'{BASE}/docs')
        archive.add(icon, f'{BASE}/megalodon.png')

with (DIST / 'SHA256SUMS-linux.txt').open('w', encoding='ascii') as hashes:
    for asset in (deb, portable):
        with asset.open('rb') as stream:
            checksum = hashlib.file_digest(stream, 'sha256').hexdigest()
        print(checksum, asset.name, sep='  ', file=hashes)
        print(f'{asset.name}  {asset.stat().st_size / 1024**2:.1f} MiB')
