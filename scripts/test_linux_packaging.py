"""HERDR REA: packaging refusal checks; fixtures are never product artifacts."""
import importlib.util
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location('rea_linux_package', Path(__file__).with_name('package-linux.py'))
package = importlib.util.module_from_spec(spec)
spec.loader.exec_module(package)

class LinuxPackagingTests(unittest.TestCase):
    def test_non_elf_and_wrong_architecture_refused(self):
        scratch = package.ROOT / '.tools/test-tmp/m06'
        scratch.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='package-fixture-', dir=scratch) as tmp:
            p = Path(tmp) / 'fixture'
            for data in (b'MZ' + b'\0' * 100, b'#!/bin/sh\n', b'\x7fELF' + b'\0' * 60):
                p.write_bytes(data)
                with self.assertRaisesRegex(ValueError, 'ELF executable'):
                    package.linux_binary(p)

    def test_output_must_stay_inside_project(self):
        with self.assertRaises(ValueError):
            package.confined(package.ROOT.parent / 'escape')

    def test_independent_identity_and_runtime_dependencies(self):
        desktop = package.desktop_entry()
        self.assertIn('Exec=/opt/herdr-rea/herdr-rea\n', desktop)
        self.assertIn('StartupWMClass=herdr-rea\n', desktop)
        self.assertIn('python3', package.DEPENDENCIES)
        self.assertIn('libglib2.0-bin', package.DEPENDENCIES)
        self.assertNotIn('herdr-app', desktop)

    def test_connector_ships_beside_the_app_under_the_desktop_name(self):
        # src/rea.rs looks for this name next to its own executable (M08 R1/R2).
        self.assertEqual(package.CONNECTOR_ID, 'herdr-rea-connector')
        self.assertIn('"herdr-rea-connector"', (package.ROOT / 'src/rea.rs').read_text())

    def test_connector_version_probe_needs_its_json_answer(self):
        scratch = package.ROOT / '.tools/test-tmp/m06'
        scratch.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='connector-fixture-', dir=scratch) as tmp:
            folder = Path(tmp)
            good = folder / 'good'
            good.write_text('#!/bin/sh\nprintf \'{"ok":true,"connector_version":"0.8.0","protocol":"rea-connector.v1"}\\n\'\n')
            good.chmod(0o755)
            self.assertEqual(package.connector_version(good, folder)['connector_version'], '0.8.0')
            # Plain text, no output at all, JSON that is not an object, an object without ok:
            # each is the BLOCKED refusal (ValueError), never a traceback.
            for name, body in (('text', 'echo herdr-rea-connector 0.8.0'), ('empty', 'true'), ('number', 'echo 5'),
                               ('array', 'echo \'[1]\''), ('noversion', 'echo \'{"ok":true}\'')):
                bad = folder / name
                bad.write_text('#!/bin/sh\n' + body + '\n')
                bad.chmod(0o755)
                with self.subTest(name), self.assertRaises(ValueError):
                    package.connector_version(bad, folder)

    def test_packaging_on_windows_is_blocked_before_any_output(self):
        if package.platform.system() == 'Linux':
            self.skipTest('Windows-specific refusal; native packaging must be integration-tested')
        with self.assertRaisesRegex(ValueError, 'native Linux'):
            package.package('missing', 'missing', '0' * 64, 'dist/should-not-exist')

if __name__ == '__main__':
    unittest.main()
