"""Build the files of a release into dist/. Python 3.10+, standard library only.

Run after `cargo build --release` and `python tools/prepare.py`:

    python tools/release.py

It writes:
  dist/TarkovsSecretary.exe                 the program (update part "app")
  dist/core.zip                             assets/data, icons, maps, sat (update part "core")
  dist/photos.zip                           assets/photos (update part "photos")
  dist/TarkovsSecretary-<version>-win-x64.zip   everything, for a first installation
  dist/latest.json                          the description the program reads from the release branch

Archives are reproducible: the same content always gives the same file and hash, so a part that
did not change is not downloaded again by the updater.
"""
from pathlib import Path
import hashlib
import json
import re
import shutil
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / 'assets'
DIST = ROOT / 'dist'
REPO = 'SunChessss/tarkovs-secretary'
PARTS = {'core': ['data', 'icons', 'maps', 'sat'], 'photos': ['photos']}
PACKED = {'.jpg', '.jpeg', '.png', '.webp'}
EPOCH = (1980, 1, 1, 0, 0, 0)


def sha256(path):
    digest = hashlib.sha256()
    with path.open('rb') as f:
        for block in iter(lambda: f.read(1 << 20), b''):
            digest.update(block)
    return digest.hexdigest()


def add(archive, file, name):
    info = zipfile.ZipInfo(name, EPOCH)
    info.external_attr = 0o644 << 16
    info.compress_type = zipfile.ZIP_STORED if file.suffix.lower() in PACKED else zipfile.ZIP_DEFLATED
    archive.writestr(info, file.read_bytes(), compresslevel=9)


def files(folder):
    return sorted(p for p in folder.rglob('*') if p.is_file() and p.name != 'installed.json')


def main():
    version = re.search(r'^version = "([\d.]+)"', (ROOT / 'native/Cargo.toml').read_text(encoding='utf-8'), re.M).group(1)
    exe = ROOT / 'native/target/release/TarkovsSecretary.exe'
    for folder in sum(PARTS.values(), []):
        if not (ASSETS / folder).is_dir():
            sys.exit(f'Missing assets/{folder}. Photos come from the archive of the previous release.')
    if not exe.is_file():
        sys.exit('Build the program first: cargo build --release')
    shutil.rmtree(DIST, ignore_errors=True)
    DIST.mkdir()
    shutil.copy2(exe, DIST / exe.name)
    described = {'app': DIST / exe.name}
    for part, folders in PARTS.items():
        target = DIST / f'{part}.zip'
        with zipfile.ZipFile(target, 'w') as archive:
            for folder in folders:
                for file in files(ASSETS / folder):
                    add(archive, file, file.relative_to(ASSETS).as_posix())
        described[part] = target
    hashes = {part: sha256(path) for part, path in described.items()}
    installed = {'version': version, 'parts': {part: hashes[part] for part in PARTS}}
    top = 'TarkovsSecretary'
    full = DIST / f'TarkovsSecretary-{version}-win-x64.zip'
    with zipfile.ZipFile(full, 'w') as archive:
        add(archive, exe, f'{top}/{exe.name}')
        for name in ('LICENSE', 'NOTICE.md', 'README.md'):
            add(archive, ROOT / name, f'{top}/{name}')
        for folder in sum(PARTS.values(), []):
            for file in files(ASSETS / folder):
                add(archive, file, f'{top}/assets/{file.relative_to(ASSETS).as_posix()}')
        info = zipfile.ZipInfo(f'{top}/assets/installed.json', EPOCH)
        archive.writestr(info, json.dumps(installed))
    base = f'https://github.com/{REPO}/releases/download/v{version}/'
    notes = sys.argv[1] if len(sys.argv) > 1 else ''
    latest = {
        'version': version,
        'notes': notes,
        'files': {part: {'url': base + path.name, 'sha256': hashes[part], 'size': path.stat().st_size} for part, path in described.items()},
    }
    (DIST / 'latest.json').write_text(json.dumps(latest, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    lines = [f'{sha256(p)}  {p.name}' for p in sorted(DIST.iterdir()) if p.name != 'latest.json']
    (DIST / 'SHA256SUMS.txt').write_text('\n'.join(lines) + '\n', encoding='utf-8')
    for path in sorted(DIST.iterdir()):
        print(f'{path.stat().st_size / 1e6:8.1f} MB  {path.name}')


if __name__ == '__main__':
    main()
