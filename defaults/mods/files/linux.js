// HERDR REA M06: fixed local Linux backend. Python 3 is an explicit package
// dependency; requests are JSON data in one argv element, never shell source.
// The desktop's GIO trash is used, with no permanent-delete fallback.
export const LINUX_SCRIPT = String.raw`
import ctypes, errno, json, os, shutil, stat, subprocess, sys
from pathlib import Path

def operation(a):
    op = a['op']
    root = Path(a['root'])
    if not root.is_absolute() or '..' in root.parts:
        raise ValueError('The workspace root must be an absolute path without ..')
    physical_root = root.resolve(strict=True)
    if not physical_root.is_dir():
        raise ValueError('The workspace root is not a directory')

    def inside(value):
        p = Path(value)
        if not p.is_absolute() or '..' in p.parts:
            raise ValueError('Refused: path must be absolute without ..')
        p.relative_to(root)  # lexical containment; separate from resolved parent
        if p == root:
            raise ValueError('Refused: the workspace folder itself')
        p.parent.resolve(strict=True).relative_to(physical_root)
        return p

    p = inside(a['path'])
    result = {'path': str(p)}
    if op == 'new-file':
        # Exclusive create also refuses dangling symlinks.
        with p.open('xb'):
            pass
    elif op == 'new-folder':
        p.mkdir()
    elif op in ('rename', 'move'):
        to = inside(a['to'])
        # Linux RENAME_NOREPLACE: a concurrent destination is never overwritten.
        libc = ctypes.CDLL(None, use_errno=True)
        rename = libc.renameat2
        rename.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint]
        rename.restype = ctypes.c_int
        if rename(-100, os.fsencode(p), -100, os.fsencode(to), 1):
            code = ctypes.get_errno()
            # Some filesystems (ntfs-3g/FUSE, older NFS/CIFS) have no RENAME_NOREPLACE and
            # answer EINVAL for every rename. Fall back to refuse-if-present then rename:
            # still never overwrites what is there now, but a destination created by another
            # process in the gap between the check and the rename is not detected.
            if code not in (errno.EINVAL, errno.ENOSYS, errno.EOPNOTSUPP):
                raise OSError(code, os.strerror(code), str(to))
            if os.path.lexists(to):
                raise FileExistsError(errno.EEXIST, os.strerror(errno.EEXIST), str(to))
            os.rename(p, to)
        result['path'] = str(to)
    elif op == 'duplicate':
        info = p.lstat()
        is_dir = stat.S_ISDIR(info.st_mode)
        base, ext = (p.name, '') if is_dir else (p.stem, p.suffix)
        n = 1
        while True:
            suffix = ' copy' if n == 1 else ' copy ' + str(n)
            to = inside(str(p.with_name(base + suffix + ext)))
            if not os.path.lexists(to):
                break
            n += 1
        if stat.S_ISLNK(info.st_mode):
            to.symlink_to(os.readlink(p))
        elif is_dir:
            shutil.copytree(p, to, symlinks=True)  # never traverse symlink children
        elif stat.S_ISREG(info.st_mode):
            with p.open('rb') as src, to.open('xb') as dst:
                shutil.copyfileobj(src, dst)
            shutil.copystat(p, to)
        else:
            raise ValueError('Only regular files, folders and symlinks can be duplicated')
        result['path'] = str(to)
    elif op == 'delete':
        subprocess.run(['gio', 'trash', '--', str(p)], check=True, capture_output=True, timeout=30)
        result['trashed'] = True
    elif op == 'reveal':
        # Reveal the containing folder, without opening/executing the file.
        subprocess.run(['xdg-open', str(p.parent)], check=True, capture_output=True, timeout=10)
    elif op == 'info':
        info = p.lstat()
        result.update(size=info.st_size if stat.S_ISREG(info.st_mode) else None,
                      modified=info.st_mtime, readonly=not os.access(p, os.W_OK),
                      hidden=p.name.startswith('.'), link='symlink' if p.is_symlink() else None)
    else:
        raise ValueError('Unknown file operation')
    return result

try:
    print(json.dumps(operation(json.loads(sys.argv[1])), ensure_ascii=True))
except Exception as e:
    # No traceback or process environment; the panel receives one concise error.
    if isinstance(e, subprocess.CalledProcessError):
        detail = (e.stderr or b'').decode(errors='replace') if isinstance(e.stderr, bytes) else e.stderr
        message = (detail or 'Desktop operation failed').strip()
    elif isinstance(e, FileNotFoundError) and e.filename in ('gio', 'xdg-open'):
        message = e.filename + ' is not installed (packages libglib2.0-bin / xdg-utils)'
    elif isinstance(e, OSError) and e.errno is not None:
        name = os.path.basename(str(e.filename or '')) or 'it'
        message = {
            errno.EEXIST: name + ' already exists',
            errno.ENOTEMPTY: name + ' already exists',
            errno.ENOENT: 'it no longer exists',
            errno.EACCES: 'Permission denied: ' + name,
            errno.EPERM: 'Not permitted: ' + name,
            errno.EROFS: 'This folder is read-only',
            errno.EXDEV: 'Moving between different drives is not supported here',
        }.get(e.errno, e.strerror or str(e))
    else:
        message = str(e)
    print(message, file=sys.stderr)
    sys.exit(3)
`;
