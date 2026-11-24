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

if __name__ == '__main__':
    unittest.main()
