#!/usr/bin/env python3
"""HERDR REA M06: package existing, verified Linux builds; never install or publish.

Run on Linux after build-linux.sh and a release build of the connector
(cargo build --locked --release --manifest-path connector/Cargo.toml). Requires a separately
reviewed core executable SHA-256, not an inferred checksum or a downloaded latest version.
Outputs unsigned portable tar.gz + genuine dpkg-deb package + manifest and checksums.
M08: the connector (0755) sits beside the app, in the install folder and at the tar.gz root.
M09 (S4, design M5): the OpTermix names. Package `optermix` in /opt/optermix with
/usr/bin/optermix and /usr/bin/optermix-connector, `.desktop` and icons under the app id
`optermix`. It conflicts with, replaces and provides the 0.8.0 package, so one install replaces
it, and keeps the 0.8.0 program paths as links for one release (0.8.0 autostart entries and
scripts name them). Still no maintainer scripts. The tar.gz has no links: it is extracted
somewhere new, and the app and connector move the settings themselves (M1, M3).
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import struct
import subprocess
import tarfile
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parent.parent
APP_ID = "optermix"  # src/rea.rs APP_ID: program, .desktop id, icon name, StartupWMClass; not herdr-app
CONNECTOR_ID = "optermix-connector"  # src/rea.rs CONNECTOR: found beside the app's executable
PRODUCT = "OpTermix"
PACKAGE = "optermix"
INSTALL_DIR = "/opt/optermix"
# The 0.8.0 names (src/rea.rs LEGACY_*). The deb replaces the 0.8.0 package and keeps its program
# paths as links to the new programs for one release (design M5).
LEGACY_PRODUCT = "Herdr REA"  # name-check: keep (0.8.0 name, upgrade notes and the S5 switch)
LEGACY_PACKAGE = "herdr-rea"  # name-check: keep (0.8.0 deb package: Conflicts/Replaces/Provides)
LEGACY_INSTALL_DIR = "/opt/herdr-rea"  # name-check: keep (0.8.0 install folder: compat links)
LEGACY_APP_ID = "herdr-rea"  # name-check: keep (0.8.0 program name: compat links)
LEGACY_CONNECTOR_ID = "herdr-rea-connector"  # name-check: keep (0.8.0 connector name: compat links)
# Link -> target, only in the deb. 0.8.0 systemd units and autostart files run
# /opt/herdr-rea/herdr-rea-connector (or /usr/bin/...); the connector resolves /proc/self/exe, so
# through a link it still finds /opt/optermix/core/hc, migrates the home and rewrites the entry.
# The two core links (S4 review): a 0.8.0 connector daemon still running across the upgrade
# resolved the 0.8.0 core path (LEGACY_INSTALL_DIR/core/hc) at its start and runs `<that path>
# connect` again on every reconnect, and a 0.8.0 window still open has that core folder first on
# PATH. File links, not a directory link: without maintainer scripts dpkg cannot turn the 0.8.0
# core folder into a link.
COMPAT_LINKS = {
    f"{LEGACY_INSTALL_DIR}/{LEGACY_APP_ID}": f"{INSTALL_DIR}/{APP_ID}",
    f"{LEGACY_INSTALL_DIR}/{LEGACY_CONNECTOR_ID}": f"{INSTALL_DIR}/{CONNECTOR_ID}",
    f"{LEGACY_INSTALL_DIR}/core/hc": f"{INSTALL_DIR}/core/hc",
    f"{LEGACY_INSTALL_DIR}/core/herdr-core": f"{INSTALL_DIR}/core/herdr-core",
    f"/usr/bin/{LEGACY_APP_ID}": f"{INSTALL_DIR}/{APP_ID}",
    f"/usr/bin/{LEGACY_CONNECTOR_ID}": f"{INSTALL_DIR}/{CONNECTOR_ID}",
}
# The `--version` suffixes accepted: S5 switches the shown name to OpTermix (src/rea.rs
# shown_product); until then the build still says the 0.8.0 name. S5 drops the second entry.
VERSION_PRODUCTS = (PRODUCT, LEGACY_PRODUCT)
# Brand icons (design/brand/README.md): hicolor sizes, 16-48 px drawn from the small variant.
BRAND = "design/brand"
ICON_SIZES = (16, 24, 32, 48, 64, 128, 256, 512)
STAGED_ICON_SIZE = 256
HOMEPAGE = "https://github.com/iampmpksamy/OpTermix"  # the repository after the M8 rename
CORE_VERSION = "0.1.22"
# Measured on Ubuntu 24.04 (M06): ELF NEEDED entries plus the libraries the running app
# dlopen()s under X11 and Wayland (/proc/<pid>/maps). fontconfig/freetype/wayland-cursor/egl
# were never loaded, so they are not declared. GLIBC_2.39 is the newest symbol version used.
DEPENDENCIES = ", ".join([
    "libc6 (>= 2.39)", "libgcc-s1", "libxcb1", "libxkbcommon0", "libxkbcommon-x11-0",
    "libwayland-client0", "libvulkan1", "python3", "libglib2.0-bin", "xdg-utils",
])
# GPU Vulkan drivers (software llvmpipe included) and EGL, which the renderer probes.
RECOMMENDS = "mesa-vulkan-drivers, libegl1"

def sha256(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()

def linux_binary(path):
    """Refuse PE, scripts, archives, wrong architectures and non-executable ELF."""
    with Path(path).open('rb') as stream:
        header = stream.read(64)
    if (len(header) != 64 or header[:6] != b'\x7fELF\x02\x01'
            or struct.unpack_from('<H', header, 16)[0] not in (2, 3)
            or struct.unpack_from('<H', header, 18)[0] != 62):
        raise ValueError(f'{path}: expected an x86-64 little-endian ELF executable')

def desktop_entry():
    return f'''[Desktop Entry]
Type=Application
Name={PRODUCT}
Comment=Persistent terminals and coding agents
Exec={INSTALL_DIR}/{APP_ID}
Icon={APP_ID}
Terminal=false
Categories=Development;TerminalEmulator;
StartupWMClass={APP_ID}
'''

def brand_icons():
    """{size: png path} of the brand icon set, each checked to be a PNG of its size."""
    icons = {}
    for size in ICON_SIZES:
        path = ROOT / BRAND / 'icons' / f'optermix-icon-{size}.png'
        data = path.read_bytes()
        if data[:8] != b'\x89PNG\r\n\x1a\n' or struct.unpack_from('>II', data, 16) != (size, size):
            raise ValueError(f'{path.relative_to(ROOT)}: expected a {size}x{size} PNG')
        icons[size] = path
    svg = ROOT / BRAND / 'optermix-icon.svg'
    text = svg.read_text()
    if '<svg' not in text or re.search(r'<script|javascript:|href="(?:https?:)?//', text, re.I):
        raise ValueError(f'{svg.relative_to(ROOT)}: expected a plain SVG icon')
    icons['scalable'] = svg
    return icons

def confined(path):
    path = Path(path).resolve()
    path.relative_to(ROOT)
    return path

def git(*args):
    return subprocess.check_output(['git', *args], cwd=ROOT, text=True).strip()

def connector_version(connector, scratch):
    """`optermix-connector version --json` with a scratch app home (it reads and writes nothing
    there for `version`): {"connector_version", "protocol", ...}."""
    env = {'PATH': '/usr/bin:/bin', 'HERDR_APP_HOME': str(scratch), 'HOME': str(scratch)}
    text = subprocess.check_output([str(connector), 'version', '--json'], text=True, timeout=10, env=env)
    # Empty output, a last line that is not JSON, or JSON that is not an object: all a refusal.
    lines = text.strip().splitlines()
    value = json.loads(lines[-1]) if lines else None
    if not isinstance(value, dict) or value.get('ok') is not True or not isinstance(value.get('connector_version'), str):
        raise ValueError(f'{CONNECTOR_ID} version --json did not answer')
    return value

def package(app, core_dir, expected_core_hash, output, connector=f'connector/target/release/{CONNECTOR_ID}'):
    if platform.system() != 'Linux' or platform.machine() not in ('x86_64', 'amd64'):
        raise ValueError('Packaging requires native Linux x86-64; no Windows binary substitution')
    app, core_dir, output, connector = confined(app), confined(core_dir), confined(output), confined(connector)
    if not re.fullmatch('[0-9a-fA-F]{64}', expected_core_hash):
        raise ValueError('Supply the independently reviewed core executable SHA-256')
    core = core_dir / 'herdr-core'
    for binary in (app, core, connector):
        linux_binary(binary)
    if sha256(core) != expected_core_hash.lower():
        raise ValueError('Core checksum mismatch')
    for notice in ('LICENSE', 'THIRD-PARTY-NOTICES'):
        if not (core_dir / notice).is_file() or not (core_dir / notice).stat().st_size:
            raise ValueError(f'Core {notice} required')
    version = tomllib.loads((ROOT / 'Cargo.toml').read_text())['package']['version']
    if not re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+(?:[+~-][A-Za-z0-9.]+)?', version):
        raise ValueError('Unsafe or unsupported package version')
    # These are local build inputs whose provenance/checksum was reviewed above,
    # never reference binaries or arbitrary downloaded programs.
    core_version = subprocess.check_output([str(core), '--version'], text=True, timeout=10).strip()
    if not re.match(r'^(?:hc|herdr-core) ' + re.escape(CORE_VERSION) + r'(?:\s|$)', core_version):
        raise ValueError('Bundled core must report the pinned 0.1.22 version')
    app_version = subprocess.check_output([str(app), '--version'], text=True, timeout=10).strip()
    if app_version not in (f'herdr-app {version} ({p})' for p in VERSION_PRODUCTS):
        raise ValueError('Application version/identity does not match the source manifest')
    icons = brand_icons()
    connector_declared = tomllib.loads((ROOT / 'connector/Cargo.toml').read_text())['package']['version']
    name = f'{PRODUCT}-{version}-linux-x86_64'  # same family as OpTermix-<v>-x64.msi
    outputs = [output / (name + '.tar.gz'), output / f'{PACKAGE}_{version}_amd64.deb',
               output / (name + '.manifest.json'), output / 'SHA256SUMS.txt']
    if any(p.exists() for p in outputs):
        raise ValueError('Output already exists; choose a new output directory (never overwrite releases)')
    if not shutil.which('dpkg-deb'):
        raise ValueError('dpkg-deb required for a genuine Debian package')
    output.mkdir(parents=True, exist_ok=True)
    scratch = ROOT / '.tools' / 'linux-package'
    scratch.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='stage-', dir=scratch) as temporary:
        work = Path(temporary)
        probe_home = work / 'connector-probe-home'
        probe_home.mkdir()
        connector_probe = connector_version(connector, probe_home)
        if connector_probe['connector_version'] != connector_declared:
            raise ValueError('Connector version does not match connector/Cargo.toml')
        stage = work / name
        stage.mkdir()
        shutil.copy2(app, stage / APP_ID)
        (stage / APP_ID).chmod(0o755)
        # Beside the app (src/rea.rs connector_path), so `core/hc` is beside it too.
        shutil.copy2(connector, stage / CONNECTOR_ID)
        (stage / CONNECTOR_ID).chmod(0o755)
        (stage / 'core').mkdir()
        for executable in ('herdr-core', 'hc'):
            shutil.copy2(core, stage / 'core' / executable)
            (stage / 'core' / executable).chmod(0o755)
        for notice in ('LICENSE', 'THIRD-PARTY-NOTICES', 'NOTICE-REA.md'):
            shutil.copy2(ROOT / notice, stage / notice)
        shutil.copytree(ROOT / 'licenses', stage / 'licenses')
        for notice in ('LICENSE', 'THIRD-PARTY-NOTICES'):
            shutil.copy2(core_dir / notice, stage / 'core' / notice)
        shutil.copy2(icons[STAGED_ICON_SIZE], stage / f'{APP_ID}.png')
        (stage / f'{APP_ID}.desktop').write_text(desktop_entry())
        (stage / 'INSTALL.txt').write_text(
            f'{PRODUCT} {version}. Unsigned development package. Portable: extract and run ./{APP_ID}.\n'
            'Debian: install the companion .deb using your package manager.\n'
            f'Uninstall: apt remove {PACKAGE}; user settings and core sessions are retained.\n'
            'Uninstall never terminates programs. Explicitly close terminals when desired.\n'
            f'Remote access (optional): {CONNECTOR_ID}, beside {APP_ID}, links this computer to\n'
            f'an {PRODUCT} Hub only after you pair it (Settings > Ecosystem). Nothing is installed to\n'
            'start it: "Keep remote access after sign-in" writes a per-user entry. Before removing\n'
            f'the package, turn that off (Settings > Ecosystem, or {CONNECTOR_ID} autostart disable).\n'
            f'Upgrading from {LEGACY_PRODUCT} 0.8.0: the .deb replaces the {LEGACY_PACKAGE} package.\n'
            f'On first start the settings move from ~/.config/{LEGACY_APP_ID} to ~/.config/{APP_ID}, and\n'
            'the connector keeps its pairing and its keys and rewrites its sign-in entry.\n')
        manifest = {
            'product': PRODUCT, 'version': version, 'target': 'x86_64-unknown-linux-gnu',
            'app_id': APP_ID, 'deb': {'package': PACKAGE, 'conflicts_replaces_provides': LEGACY_PACKAGE,
                                      'install_dir': INSTALL_DIR, 'compat_links': COMPAT_LINKS},
            'source_commit': git('rev-parse', 'HEAD'),
            'source_dirty': bool(git('status', '--porcelain')),
            'ghostty_gitlink': git('ls-tree', 'HEAD', 'vendor/ghostty').split()[2],
            'cargo_lock_sha256': sha256(ROOT / 'Cargo.lock'),
            'core_version_declared': CORE_VERSION, 'core_sha256': sha256(core),
            'version_probes': {'app': app_version, 'core': core_version},
            'connector': {
                'file': CONNECTOR_ID, 'version': connector_probe['connector_version'],
                'protocol': connector_probe.get('protocol'), 'sha256': sha256(connector),
                'cargo_lock_sha256': sha256(ROOT / 'connector/Cargo.lock'),
                'same_version_as_app': connector_probe['connector_version'] == version,
            },
            'core_trust': 'caller supplied separately reviewed executable checksum',
            'signed': False, 'runtime_acceptance': 'NOT_RUN',
            'files': {str(p.relative_to(stage)): sha256(p) for p in sorted(stage.rglob('*')) if p.is_file()},
        }
        manifest_text = json.dumps(manifest, indent=2) + '\n'
        (stage / 'build-manifest.json').write_text(manifest_text)
        deb = work / 'deb'
        install = deb / INSTALL_DIR.lstrip('/')
        shutil.copytree(stage, install)
        desktop = deb / f'usr/share/applications/{APP_ID}.desktop'
        desktop.parent.mkdir(parents=True)
        desktop.write_text(desktop_entry())
        for size, source in icons.items():
            folder = 'scalable' if size == 'scalable' else f'{size}x{size}'
            icon = deb / f'usr/share/icons/hicolor/{folder}/apps/{APP_ID}{source.suffix}'
            icon.parent.mkdir(parents=True)
            shutil.copy2(source, icon)
            icon.chmod(0o644)
        (deb / 'usr/bin').mkdir(parents=True)
        (deb / f'usr/bin/{APP_ID}').symlink_to(f'{INSTALL_DIR}/{APP_ID}')
        # For the terminal-only connector commands (access set, status); the program resolves
        # /proc/self/exe, so it still finds /opt/optermix/core/hc.
        (deb / f'usr/bin/{CONNECTOR_ID}').symlink_to(f'{INSTALL_DIR}/{CONNECTOR_ID}')
        for link, target in COMPAT_LINKS.items():
            path = deb / link.lstrip('/')
            path.parent.mkdir(parents=True, exist_ok=True)
            path.symlink_to(target)
        installed_kib = (sum(f.lstat().st_size for f in deb.rglob('*') if f.is_file() or f.is_symlink()) + 1023) // 1024
        control = deb / 'DEBIAN'
        control.mkdir()
        (control / 'control').write_text(
            f'Package: {PACKAGE}\nVersion: {version}\nArchitecture: amd64\n'
            f'Maintainer: {PRODUCT} project\nDepends: {DEPENDENCIES}\n'
            f'Recommends: {RECOMMENDS}\n'
            # Design M5: `apt install ./optermix_<v>_amd64.deb` removes the 0.8.0 package in the
            # same transaction; Replaces lets this package own the compat links.
            f'Conflicts: {LEGACY_PACKAGE}\nReplaces: {LEGACY_PACKAGE}\nProvides: {LEGACY_PACKAGE}\n'
            f'Installed-Size: {installed_kib}\n'
            f'Homepage: {HOMEPAGE}\n'
            'Section: devel\nPriority: optional\n'
            f'Description: {PRODUCT}: native persistent terminal and coding-agent workspace\n'
            ' Independent Apache-2.0 derivative of herdr-app, not an official Herdr release.\n'
            f' Includes {CONNECTOR_ID} (optional remote access through an {PRODUCT} Hub,\n'
            ' off until this computer is paired; no service or autostart is installed).\n'
            f' Formerly {LEGACY_PRODUCT}: replaces the {LEGACY_PACKAGE} package and keeps\n'
            f' /usr/bin/{LEGACY_APP_ID}, /usr/bin/{LEGACY_CONNECTOR_ID} and the {LEGACY_INSTALL_DIR}\n'
            ' programs and core as links for one release.\n')
        # These packages have no maintainer scripts, daemons, autostart or service changes. The
        # connector's opt-in autostart is a per-user file the connector itself writes.
        subprocess.run(['dpkg-deb', '--root-owner-group', '--build', str(deb), str(outputs[1])], check=True)
        with tarfile.open(outputs[0], 'w:gz') as archive:
            archive.add(stage, arcname=name)
        outputs[2].write_text(manifest_text)
    outputs[3].write_text(''.join(f'{sha256(p)}  {p.name}\n' for p in outputs[:3]))
    return outputs

if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--app', default='target/linux/x86_64-unknown-linux-gnu/release/herdr-app')
    parser.add_argument('--core-dir', required=True)
    parser.add_argument('--core-sha256', required=True)
    parser.add_argument('--output', default='dist/linux')
    parser.add_argument('--connector', default=f'connector/target/release/{CONNECTOR_ID}')
    args = parser.parse_args()
    try:
        for result in package(args.app, args.core_dir, args.core_sha256, args.output, args.connector):
            print(result.relative_to(ROOT))
    except (ValueError, OSError, subprocess.SubprocessError) as e:
        parser.exit(1, f'BLOCKED: {e}\n')
