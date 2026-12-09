"""Content-addressed local inventory of a campaign evidence directory.

The index is kept outside the indexed directory. It records file bytes and
relative directory names, including empty directories. This detects changes
between indexing and verification; it does not prove when or by whom evidence
was produced, nor prevent concurrent mutation of the directory.
"""

import hashlib
import os
from pathlib import Path
import stat


def _hash_file(path):
    flags = os.O_RDONLY | getattr(os, 'O_NOFOLLOW', 0)
    fd = os.open(path, flags)
    with os.fdopen(fd, 'rb') as stream:
        if not stat.S_ISREG(os.fstat(stream.fileno()).st_mode):
            raise ValueError(f'Not a regular file: {path}')
        digest = hashlib.sha256()
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            digest.update(block)
        return digest.hexdigest()


def create_index(directory):
    """Return a JSON-serializable SHA-256 index; reject symlinks and special files."""
    root = Path(directory)
    if root.is_symlink() or not root.is_dir():
        raise ValueError('archive root must be a real directory, not a symlink')
    files, directories = {}, []
    for current, names, filenames in os.walk(root, followlinks=False, onerror=lambda error: (_ for _ in ()).throw(error)):
        current = Path(current)
        names.sort()
        filenames.sort()
        for name in names:
            path = current / name
            if path.is_symlink() or not path.is_dir():
                raise ValueError(f'Symlink or invalid directory: {path}')
            directories.append(path.relative_to(root).as_posix())
        for name in filenames:
            path = current / name
            mode = path.lstat().st_mode
            if not stat.S_ISREG(mode):
                raise ValueError(f'Symlink or non-regular file: {path}')
            files[path.relative_to(root).as_posix()] = _hash_file(path)
    return {'schema': 1, 'algorithm': 'sha256', 'directories': sorted(directories),
            'files': dict(sorted(files.items()))}


def verify_index(directory, index):
    """Verify exact tree membership and file hashes, returning True on success.

    Raise ValueError on malformed indexes, missing or extra entries, and changed
    bytes. Filesystem errors also fail verification. The index must be stored
    outside the evidence directory to avoid self-referential hashing.
    """
    if (not isinstance(index, dict) or set(index) != {'schema', 'algorithm', 'directories', 'files'}
            or type(index.get('schema')) is not int or index['schema'] != 1
            or index.get('algorithm') != 'sha256' or not isinstance(index.get('files'), dict)
            or not isinstance(index.get('directories'), list)):
        raise ValueError('invalid archive index')
    directories, files = index['directories'], index['files']
    def valid_path(value):
        return (isinstance(value, str) and bool(value) and '\\' not in value and
                not value.startswith('/') and all(part not in ('', '.', '..') for part in value.split('/')))
    if (any(not valid_path(path) for path in directories) or len(directories) != len(set(directories))
            or any(not valid_path(path) or not isinstance(digest, str) or len(digest) != 64
                   or any(c not in '0123456789abcdef' for c in digest) for path, digest in files.items())
            or set(directories) & set(files)):
        raise ValueError('invalid archive index entries')
    actual = create_index(directory)
    expected_dirs, actual_dirs = set(directories), set(actual['directories'])
    expected_files, actual_files = set(files), set(actual['files'])
    missing = sorted((expected_dirs - actual_dirs) | (expected_files - actual_files))
    extra = sorted((actual_dirs - expected_dirs) | (actual_files - expected_files))
    changed = sorted(path for path in expected_files & actual_files if files[path] != actual['files'][path])
    if missing or extra or changed:
        raise ValueError(f'archive mismatch: missing={missing}, extra={extra}, changed={changed}')
    return True
