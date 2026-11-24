"""HERDR REA: real filesystem assertions against the exact embedded backend.

Run in one Python process so restricted Windows builders need no child-process
permission. Linux-only assertions remain skipped on Windows, never inferred.
Fixtures remain under .tools for inspection.
"""
from pathlib import Path
import os
import sys
import unittest
import uuid

ROOT = Path(__file__).resolve().parent.parent
source = (ROOT / 'defaults/mods/files/linux.js').read_text(encoding='utf8')
script = source.split('export const LINUX_SCRIPT = String.raw`\n', 1)[1].rsplit('`;', 1)[0]
backend = {}
exec(compile(script.split('\ntry:\n', 1)[0], 'linux-files-backend', 'exec'), backend)
operation = backend['operation']

class LinuxFileTests(unittest.TestCase):
    def setUp(self):
        self.folder = ROOT / '.tools/test-tmp/m06' / ('files-' + uuid.uuid4().hex)
        self.root = self.folder / 'workspace'
        self.root.mkdir(parents=True)

    def op(self, op, path, **extra):
        return operation(dict(op=op, root=str(self.root), path=str(path), **extra))

    def test_literal_unicode_and_metacharacters_and_no_overwrite(self):
        p = self.root / "日本語 ' $() & file.txt"
        self.op('new-file', p)
        p.write_text('original ✓', encoding='utf8')
        with self.assertRaises(FileExistsError):
            self.op('new-file', p)
        self.assertEqual(p.read_text(encoding='utf8'), 'original ✓')
        self.op('new-folder', self.root / 'folder')
        with self.assertRaises(FileExistsError):
            self.op('new-folder', self.root / 'folder')

    def test_traversal_prefix_and_workspace_root_refused(self):
        for path in (str(self.root) + '/../escape', self.folder / 'workspace-other', self.root):
            with self.assertRaises(ValueError):
                self.op('new-file', path)
        for op in ('delete', 'rename', 'duplicate'):
            with self.assertRaises(ValueError):
                self.op(op, self.root, to=str(self.root / 'renamed'))
        self.assertFalse((self.folder / 'escape').exists())

    def test_independent_duplicates_and_directory_children(self):
        p = self.root / 'hello.txt'
        p.write_bytes(b'one')
        copy = Path(self.op('duplicate', p)['path'])
        copy2 = Path(self.op('duplicate', p)['path'])
        self.assertNotEqual(copy, copy2)
        copy.write_bytes(b'two')
        self.assertEqual(p.read_bytes(), b'one')
        tree = self.root / 'tree'
        tree.mkdir()
        (tree / 'child').write_bytes(b'child')
        copied_tree = Path(self.op('duplicate', tree)['path'])
        self.assertEqual((copied_tree / 'child').read_bytes(), b'child')
        self.assertEqual(self.op('info', p)['size'], 3)

    @unittest.skipUnless(sys.platform == 'linux', 'Requires native Linux symlinks')
    def test_symlink_parent_escape_refused_and_copy_preserves_link(self):
        outside = self.folder / 'outside'
        outside.mkdir()
        link = self.root / 'link'
        link.symlink_to(outside)
        with self.assertRaises(ValueError):
            self.op('new-file', link / 'escape')
        self.assertFalse((outside / 'escape').exists())
        copy = Path(self.op('duplicate', link)['path'])
        self.assertTrue(copy.is_symlink())

    @unittest.skipUnless(sys.platform == 'linux', 'Requires Linux renameat2')
    def test_rename_never_overwrites_and_success_removes_only_source_name(self):
        a, b, c = (self.root / name for name in ('a', 'b', 'c'))
        a.write_bytes(b'A')
        b.write_bytes(b'B')
        with self.assertRaises(FileExistsError):
            self.op('rename', a, to=str(b))
        self.assertEqual(a.read_bytes(), b'A')
        self.assertEqual(b.read_bytes(), b'B')
        self.op('rename', a, to=str(c))
        self.assertFalse(a.exists())
        self.assertEqual(c.read_bytes(), b'A')

    @unittest.skipUnless(sys.platform == 'linux', 'Requires Linux rename semantics')
    def test_rename_without_noreplace_support_falls_back_and_still_refuses(self):
        # ntfs-3g (FUSE) answers EINVAL to every RENAME_NOREPLACE; measured on Ubuntu 24.04.
        import ctypes, errno, types
        class NoReplaceUnsupported:
            def __init__(self, *args, **kwargs):
                self.renameat2 = lambda *args: -1
        fake = types.SimpleNamespace(CDLL=NoReplaceUnsupported, c_int=ctypes.c_int,
                                     c_char_p=ctypes.c_char_p, c_uint=ctypes.c_uint,
                                     get_errno=lambda: errno.EINVAL)
        real = backend['ctypes']
        backend['ctypes'] = fake
        try:
            a, b, c = (self.root / name for name in ('a', 'b', 'c'))
            a.write_bytes(b'A')
            b.write_bytes(b'B')
            with self.assertRaises(FileExistsError):
                self.op('rename', a, to=str(b))
            self.assertEqual(b.read_bytes(), b'B')
            self.op('move', a, to=str(c))
            self.assertFalse(a.exists())
            self.assertEqual(c.read_bytes(), b'A')
        finally:
            backend['ctypes'] = real

    @unittest.skipUnless(sys.platform == 'linux', 'Runs the embedded script as the app does')
    def test_cli_reports_readable_errors(self):
        import json, subprocess
        def run(**request):
            request.setdefault('root', str(self.root))
            return subprocess.run([sys.executable, '-I', '-c', script, json.dumps(request)],
                                  capture_output=True, text=True, timeout=30)
        p = self.root / 'exists.txt'
        r = run(op='new-file', path=str(p))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(json.loads(r.stdout)['path'], str(p))
        r = run(op='new-file', path=str(p))
        self.assertEqual((r.returncode, r.stderr.strip()), (3, 'exists.txt already exists'))
        locked = self.root / 'locked'
        locked.mkdir()
        locked.chmod(0o500)
        try:
            if os.access(locked, os.W_OK):
                self.skipTest('running as root: permission bits are not enforced')
            r = run(op='new-file', path=str(locked / 'x'))
            self.assertEqual((r.returncode, r.stderr.strip()), (3, 'Permission denied: x'))
        finally:
            locked.chmod(0o700)
        r = run(op='rename', path=str(self.root / 'missing'), to=str(self.root / 'other'))
        self.assertEqual((r.returncode, r.stderr.strip()), (3, 'it no longer exists'))

@unittest.skipUnless(sys.platform == 'linux', 'Runs the remote POSIX sh backend locally')
class RemoteShellBackendTests(unittest.TestCase):
    """The REMOTE script from ops.js, run by sh exactly as herdr-core's exec runs it."""
    remote = (ROOT / 'defaults/mods/files/ops.js').read_text(encoding='utf8') \
        .split('export const REMOTE = String.raw`\n', 1)[1].split('`.replaceAll', 1)[0] \
        .replace('\\${', '${')

    def setUp(self):
        self.folder = ROOT / '.tools/test-tmp/m06' / ('remote-' + uuid.uuid4().hex)
        self.root = self.folder / 'workspace'
        self.root.mkdir(parents=True)
        self.env = dict(os.environ, XDG_DATA_HOME=str(self.folder / 'xdg-data'))

    def sh(self, op, path, to=''):
        import subprocess
        return subprocess.run(['sh', '-c', self.remote, 'sh', op, str(self.root), str(path), str(to), str(path)],
                              capture_output=True, text=True, timeout=30, env=self.env)

    def test_symlinked_folder_cannot_carry_operations_outside(self):
        outside = self.folder / 'outside'
        outside.mkdir()
        (outside / 'victim').write_text('keep')
        (self.root / 'link').symlink_to(outside)
        for op, path, to in (('new-file', 'link/escape', ''), ('new-folder', 'link/escape', ''),
                             ('delete', 'link/victim', ''), ('rename', 'link/victim', 'stolen'),
                             ('move', 'safe', 'link/planted')):
            if op == 'move':
                (self.root / 'safe').write_text('s')
            r = self.sh(op, self.root / path, self.root / to if to else '')
            self.assertEqual(r.returncode, 3, (op, r.stdout, r.stderr))
            self.assertIn('linked folder outside', r.stderr)
        self.assertEqual(sorted(p.name for p in outside.iterdir()), ['victim'])
        self.assertEqual((outside / 'victim').read_text(), 'keep')
        self.assertTrue((self.root / 'safe').exists())

    def test_ordinary_operations_metacharacters_and_no_overwrite(self):
        name = self.root / "x $(touch PWNED) 'q' & ; `id`.txt"
        self.assertEqual(self.sh('new-file', name).returncode, 0)
        self.assertEqual(self.sh('new-file', name).returncode, 3)
        (self.root / 'b').write_text('B')
        r = self.sh('rename', name, self.root / 'b')
        self.assertEqual(r.returncode, 3)
        self.assertEqual((self.root / 'b').read_text(), 'B')
        r = self.sh('duplicate', self.root / 'b')
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(r.stdout.strip(), str(self.root / 'b copy'))
        (self.root / 'link-to-b').symlink_to('b')
        r = self.sh('duplicate', self.root / 'link-to-b')
        self.assertTrue((self.root / 'link-to-b copy').is_symlink())
        r = self.sh('delete', self.root / 'b copy')
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue((self.folder / 'xdg-data/Trash/files/b copy').exists())
        self.assertFalse((self.root / 'PWNED').exists())
        self.assertFalse(any(p.name == 'PWNED' for p in self.folder.rglob('PWNED')))

if __name__ == '__main__':
    unittest.main()
