"""Collect license texts from the downloaded, locked Rust crates for the local package."""
from pathlib import Path
import json
import shutil
import tomllib
import urllib.request
import os
import argparse

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument('--linux-output', type=Path)
linux = parser.parse_args().linux_output
destination = linux or root / 'docs/licenses'
destination.mkdir(parents=True, exist_ok=True)
packages = tomllib.loads((root / 'Cargo.lock').read_text())['package']
homes = [Path(os.environ.get('CARGO_HOME', Path.home() / '.cargo'))]
if not linux:
    packages += tomllib.loads((root / 'client/Cargo.lock').read_text())['package']
    homes.insert(0, root / '.tools/cargo')
registries = [registry for home in homes for registry in (home / 'registry/src').glob('*')]
inventory = []
index = destination / 'rust-dependencies.json'
# A clean Windows build does not download all target-specific dependencies.
# Preserve an existing notice only for the exact locked package and version.
previous = {
    (p['name'], p['version']): p for p in json.loads(index.read_text(encoding='utf-8'))
} if index.is_file() else {}
seen = set()
for package in packages:
    name, version = package['name'], package['version']
    if (name, version) in seen:
        continue
    seen.add((name, version))
    if not package.get('source', '').startswith('registry+'):
        continue
    source = next((reg / f'{name}-{version}' for reg in registries if (reg / f'{name}-{version}').is_dir()), None)
    if source is None:
        if (name, version) in previous and (destination / 'rust' / f'{name}-{version}').is_dir():
            inventory.append(previous[name, version])
        continue
    info = tomllib.loads((source / 'Cargo.toml').read_text())['package']
    inventory.append({key: info.get(key) for key in ['name', 'version', 'license', 'repository']})
    for path in source.iterdir():
        if path.is_file() and path.name.upper().startswith(('LICENSE', 'COPYING', 'NOTICE', 'COPYRIGHT')):
            target = destination / 'rust' / f'{name}-{version}' / path.name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, target)
index.write_text(json.dumps(inventory, indent=2), encoding='utf-8')
if linux:
    print(f'Collected notices for {len(inventory)} Rust packages.')
    raise SystemExit(0)
for filename in ['Copyright', 'LICENSE.GPL', 'LICENSE.LGPL']:
    target = destination / ('mpv-' + filename + '.txt')
    if not target.exists():
        urllib.request.urlretrieve('https://raw.githubusercontent.com/mpv-player/mpv/bcde6b93cc/' + filename, target)
print(f'Collected notices for {len(inventory)} Rust packages and mpv.')
