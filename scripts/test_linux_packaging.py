"""HERDR REA: packaging refusal checks; fixtures are never product artifacts."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
import uuid

spec = importlib.util.spec_from_file_location('rea_linux_package', Path(__file__).with_name('package-linux.py'))
package = importlib.util.module_from_spec(spec)
spec.loader.exec_module(package)

class LinuxPackagingTests(unittest.TestCase):
    def test_non_elf_and_wrong_architecture_refused(self):
        scratch = package.ROOT / '.tools/test-tmp/m06'
        scratch.mkdir(parents=True, exist_ok=True)
        folder = scratch / ('package-fixture-' + uuid.uuid4().hex)
        folder.mkdir()
        p = folder / 'fixture'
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

    def test_packaging_on_windows_is_blocked_before_any_output(self):
        if package.platform.system() == 'Linux':
            self.skipTest('Windows-specific refusal; native packaging must be integration-tested')
        with self.assertRaisesRegex(ValueError, 'native Linux'):
            package.package('missing', 'missing', '0' * 64, 'dist/should-not-exist')

if __name__ == '__main__':
    unittest.main()
