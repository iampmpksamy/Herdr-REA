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
        self.assertIn('Name=OpTermix\n', desktop)
        self.assertIn('Exec=/opt/optermix/optermix\n', desktop)
        self.assertIn('Icon=optermix\n', desktop)
        self.assertIn('StartupWMClass=optermix\n', desktop)
        self.assertIn('python3', package.DEPENDENCIES)
        self.assertIn('libglib2.0-bin', package.DEPENDENCIES)
        self.assertNotIn('herdr-app', desktop)
        self.assertNotIn(package.LEGACY_APP_ID, desktop)

    def test_names_follow_the_identity_module(self):
        # HERDR REA M09 (S4): src/rea.rs holds the names; the package uses the same ones.
        rea = (package.ROOT / 'src/rea.rs').read_text()
        self.assertEqual((package.APP_ID, package.CONNECTOR_ID, package.PRODUCT), ('optermix', 'optermix-connector', 'OpTermix'))
        self.assertIn('pub const APP_ID: &str = "optermix";', rea)
        self.assertIn('pub const PRODUCT: &str = "OpTermix";', rea)
        self.assertIn('pub const CONNECTOR_NAME: &str = "optermix-connector";', rea)
        self.assertIn(f'pub const LEGACY_APP_ID: &str = "{package.LEGACY_APP_ID}";', rea)
        self.assertIn(f'pub const LEGACY_CONNECTOR_NAME: &str = "{package.LEGACY_CONNECTOR_ID}";', rea)

    def test_connector_ships_beside_the_app_under_the_desktop_name(self):
        # src/rea.rs looks for this name next to its own executable (M08 R1/R2; M09 S4).
        self.assertEqual(package.CONNECTOR_ID, 'optermix-connector')
        self.assertIn('else { CONNECTOR_NAME }', (package.ROOT / 'src/rea.rs').read_text())

    def test_compat_links_point_from_the_080_paths_to_the_new_programs(self):
        # Design M5: one release of links, every one into /opt/optermix, none in the tar.gz.
        self.assertEqual(package.COMPAT_LINKS, {
            '/opt/herdr-rea/herdr-rea': '/opt/optermix/optermix',  # name-check: keep (0.8.0 compat link, design M5)
            '/opt/herdr-rea/herdr-rea-connector': '/opt/optermix/optermix-connector',  # name-check: keep (0.8.0 compat link, design M5)
            '/opt/herdr-rea/core/hc': '/opt/optermix/core/hc',  # name-check: keep (0.8.0 core path, S4 review)
            '/opt/herdr-rea/core/herdr-core': '/opt/optermix/core/herdr-core',  # name-check: keep (0.8.0 core path, S4 review)
            '/usr/bin/herdr-rea': '/opt/optermix/optermix',  # name-check: keep (0.8.0 compat link, design M5)
            '/usr/bin/herdr-rea-connector': '/opt/optermix/optermix-connector',  # name-check: keep (0.8.0 compat link, design M5)
        })
        self.assertEqual(package.LEGACY_PACKAGE, 'herdr-rea')  # name-check: keep (0.8.0 package, design M5)

    def test_brand_icons_are_png_of_their_size_and_a_plain_svg(self):
        icons = package.brand_icons()
        self.assertEqual(sorted(k for k in icons if k != 'scalable'), list(package.ICON_SIZES))
        self.assertEqual(icons['scalable'].suffix, '.svg')
        self.assertIn(package.STAGED_ICON_SIZE, icons)

    def test_version_probe_accepts_only_the_new_product_name(self):
        # M09 S5: the build says OpTermix; a 0.8.0-named build is refused.
        self.assertEqual(package.VERSION_PRODUCTS, ('OpTermix',))
        self.assertNotIn(package.LEGACY_PRODUCT, package.VERSION_PRODUCTS)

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
            for name, body in (('text', 'echo optermix-connector 0.8.0'), ('empty', 'true'), ('number', 'echo 5'),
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
