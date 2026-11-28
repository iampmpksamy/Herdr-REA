#!/usr/bin/env python3
"""HERDR REA M06: package existing, verified Linux builds; never install or publish.

Run on Linux after build-linux.sh and a release build of the connector
(cargo build --locked --release --manifest-path connector/Cargo.toml). Requires a separately
reviewed core executable SHA-256, not an inferred checksum or a downloaded latest version.
Outputs unsigned portable tar.gz + genuine dpkg-deb package + manifest and checksums.
M08: herdr-rea-connector (0755) sits beside the app, in /opt/herdr-rea and at the tar.gz root.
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
APP_ID = "herdr-rea"  # matches src/rea.rs; intentionally separate from herdr-app
CONNECTOR_ID = "herdr-rea-connector"  # src/rea.rs CONNECTOR: found beside the app's executable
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
    return '''[Desktop Entry]
Type=Application
Name=Herdr REA
Comment=Persistent terminals and coding agents
Exec=/opt/herdr-rea/herdr-rea
Icon=herdr-rea
Terminal=false
Categories=Development;TerminalEmulator;
StartupWMClass=herdr-rea
'''

def confined(path):
    path = Path(path).resolve()
    path.relative_to(ROOT)
    return path

def git(*args):
    return subprocess.check_output(['git', *args], cwd=ROOT, text=True).strip()

def connector_version(connector, scratch):
    """`herdr-rea-connector version --json` with a scratch app home (it reads and writes nothing
    there for `version`): {"connector_version", "protocol", ...}."""
    env = {'PATH': '/usr/bin:/bin', 'HERDR_APP_HOME': str(scratch), 'HOME': str(scratch)}
    text = subprocess.check_output([str(connector), 'version', '--json'], text=True, timeout=10, env=env)
    # Empty output, a last line that is not JSON, or JSON that is not an object: all a refusal.
    lines = text.strip().splitlines()
    value = json.loads(lines[-1]) if lines else None
    if not isinstance(value, dict) or value.get('ok') is not True or not isinstance(value.get('connector_version'), str):
        raise ValueError('herdr-rea-connector version --json did not answer')
    return value

def package(app, core_dir, expected_core_hash, output, connector='connector/target/release/herdr-rea-connector'):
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
    if app_version != f'herdr-app {version} (Herdr REA)':
        raise ValueError('Application version/identity does not match the source manifest')
    connector_declared = tomllib.loads((ROOT / 'connector/Cargo.toml').read_text())['package']['version']
    name = f'HerdrREA-{version}-linux-x86_64'  # same family as HerdrREA-<v>-x64.msi
    outputs = [output / (name + suffix) for suffix in ('.tar.gz', '.deb', '.manifest.json')] + [output / 'SHA256SUMS.txt']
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
        shutil.copy2(ROOT / 'assets/icons/herdr-rea.png', stage / 'herdr-rea.png')
        (stage / 'herdr-rea.desktop').write_text(desktop_entry())
        (stage / 'INSTALL.txt').write_text(
            'Unsigned development package. Portable: extract and run ./herdr-rea.\n'
            'Debian: install the companion .deb using your package manager.\n'
            'Uninstall: apt remove herdr-rea; user settings and core sessions are retained.\n'
            'Uninstall never terminates programs. Explicitly close terminals when desired.\n'
            'Remote access (optional): herdr-rea-connector, beside herdr-rea, links this computer to\n'
            'a Herdr REA Hub only after you pair it (Settings > Ecosystem). Nothing is installed to\n'
            'start it: "Keep remote access after sign-in" writes a per-user entry. Before removing\n'
            'the package, turn that off (Settings > Ecosystem, or herdr-rea-connector autostart disable).\n')
        manifest = {
            'product': 'Herdr REA', 'version': version, 'target': 'x86_64-unknown-linux-gnu',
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
        install = deb / 'opt/herdr-rea'
        shutil.copytree(stage, install)
        desktop = deb / 'usr/share/applications/herdr-rea.desktop'
        desktop.parent.mkdir(parents=True)
        desktop.write_text(desktop_entry())
        # Read the actual PNG's dimensions rather than assuming the Windows icon size.
        png = (stage / 'herdr-rea.png').read_bytes()
        if png[:8] != b'\x89PNG\r\n\x1a\n':
            raise ValueError('Herdr REA PNG icon required')
        width, height = struct.unpack_from('>II', png, 16)
        icon = deb / f'usr/share/icons/hicolor/{width}x{height}/apps/herdr-rea.png'
        icon.parent.mkdir(parents=True)
        shutil.copy2(stage / 'herdr-rea.png', icon)
        link = deb / 'usr/bin/herdr-rea'
        link.parent.mkdir(parents=True)
        link.symlink_to('/opt/herdr-rea/herdr-rea')
        # For the terminal-only connector commands (access set, status); the program resolves
        # /proc/self/exe, so it still finds /opt/herdr-rea/core/hc.
        (deb / f'usr/bin/{CONNECTOR_ID}').symlink_to(f'/opt/herdr-rea/{CONNECTOR_ID}')
        installed_kib = (sum(f.lstat().st_size for f in deb.rglob('*') if f.is_file() or f.is_symlink()) + 1023) // 1024
        control = deb / 'DEBIAN'
        control.mkdir()
        (control / 'control').write_text(
            f'Package: herdr-rea\nVersion: {version}\nArchitecture: amd64\n'
            f'Maintainer: Herdr REA project\nDepends: {DEPENDENCIES}\n'
            f'Recommends: {RECOMMENDS}\n'
            f'Installed-Size: {installed_kib}\n'
            'Homepage: https://github.com/iampmpksamy/Herdr-REA\n'
            'Section: devel\nPriority: optional\n'
            'Description: Native persistent terminal and coding-agent workspace\n'
            ' Independent Apache-2.0 derivative, not an official Herdr release.\n'
            ' Includes herdr-rea-connector (optional remote access through a Herdr REA Hub,\n'
            ' off until this computer is paired; no service or autostart is installed).\n')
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
    parser.add_argument('--connector', default='connector/target/release/herdr-rea-connector')
    args = parser.parse_args()
    try:
        for result in package(args.app, args.core_dir, args.core_sha256, args.output, args.connector):
            print(result.relative_to(ROOT))
    except (ValueError, OSError, subprocess.SubprocessError) as e:
        parser.exit(1, f'BLOCKED: {e}\n')
