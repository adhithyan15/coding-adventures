"""No-follow, same-directory atomic I/O for the fixed Mach experiment files."""

from __future__ import annotations

import os
import secrets
import stat
from pathlib import Path

_NOFOLLOW = getattr(os, "O_NOFOLLOW", None)
_DIRECTORY = getattr(os, "O_DIRECTORY", None)
_DIRECTORY_FLAGS = os.O_RDONLY | (_DIRECTORY or 0) | (_NOFOLLOW or 0)
_READ_FLAGS = os.O_RDONLY | os.O_NONBLOCK | (_NOFOLLOW or 0)
_WRITE_FLAGS = os.O_WRONLY | os.O_CREAT | os.O_EXCL | (_NOFOLLOW or 0)


def anchor_directory(root: Path, output_dir: Path) -> tuple[Path, Path]:
    """Choose a trusted existing root and a fixed relative output directory."""
    root = Path(root)
    output_dir = Path(output_dir)
    if output_dir.is_relative_to(root):
        relative = output_dir.relative_to(root)
    else:
        root = output_dir.parent
        relative = Path(output_dir.name)
    if relative == Path(".") or not relative.parts:
        raise ValueError("Mach output directory must be below its root")
    _parts(relative)
    return root, relative


def _parts(relative: str | Path) -> tuple[str, ...]:
    raw = str(relative)
    if "\\" in raw or ":" in raw:
        raise ValueError("Mach output path has a platform-specific separator")
    path = Path(relative)
    if (
        path.is_absolute()
        or not path.parts
        or any(part in ("", ".", "..") for part in path.parts)
    ):
        raise ValueError("Mach output path must be a confined relative path")
    return path.parts


def _open_parent(root: Path, relative: str | Path, *, create: bool) -> tuple[int, str]:
    if _NOFOLLOW is None or _DIRECTORY is None:
        raise ValueError("Mach output I/O needs no-follow directory support")
    parts = _parts(relative)
    try:
        parent_fd = os.open(root, _DIRECTORY_FLAGS)
    except OSError as error:
        raise ValueError(
            f"cannot safely open Mach output root {root}: {error}"
        ) from error
    try:
        for part in parts[:-1]:
            try:
                next_fd = os.open(part, _DIRECTORY_FLAGS, dir_fd=parent_fd)
            except FileNotFoundError:
                if not create:
                    raise
                try:
                    os.mkdir(part, 0o755, dir_fd=parent_fd)
                except FileExistsError:
                    pass
                next_fd = os.open(part, _DIRECTORY_FLAGS, dir_fd=parent_fd)
            except OSError as error:
                raise ValueError(
                    f"unsafe Mach output directory component {part}: {error}"
                ) from error
            os.close(parent_fd)
            parent_fd = next_fd
        return parent_fd, parts[-1]
    except BaseException:
        os.close(parent_fd)
        raise


def read_beneath(root: Path, relative: str | Path) -> bytes:
    """Read one regular file without following any fixed-path symlink."""
    parent_fd, leaf = _open_parent(root, relative, create=False)
    try:
        try:
            fd = os.open(leaf, _READ_FLAGS, dir_fd=parent_fd)
        except OSError as error:
            raise ValueError(
                f"cannot safely read Mach output {relative}: {error}"
            ) from error
        try:
            if not stat.S_ISREG(os.fstat(fd).st_mode):
                raise ValueError(f"Mach output is not a regular file: {relative}")
            with os.fdopen(fd, "rb") as stream:
                fd = -1
                return stream.read()
        finally:
            if fd >= 0:
                os.close(fd)
    finally:
        os.close(parent_fd)


def atomic_write_beneath(root: Path, relative: str | Path, data: bytes) -> None:
    """Replace one confined regular file atomically without following links."""
    parent_fd, leaf = _open_parent(root, relative, create=True)
    temporary = f".{leaf}.tmp-{secrets.token_hex(12)}"
    fd = -1
    temporary_created = False
    try:
        try:
            existing = os.stat(leaf, dir_fd=parent_fd, follow_symlinks=False)
        except FileNotFoundError:
            pass
        else:
            if not stat.S_ISREG(existing.st_mode):
                raise ValueError(
                    f"Mach output target is not a regular file: {relative}"
                )
        try:
            fd = os.open(temporary, _WRITE_FLAGS, 0o644, dir_fd=parent_fd)
            temporary_created = True
            with os.fdopen(fd, "wb") as stream:
                fd = -1
                stream.write(data)
                stream.flush()
                os.fsync(stream.fileno())
            os.replace(
                temporary,
                leaf,
                src_dir_fd=parent_fd,
                dst_dir_fd=parent_fd,
            )
            temporary_created = False
        finally:
            if fd >= 0:
                os.close(fd)
            if temporary_created:
                try:
                    os.unlink(temporary, dir_fd=parent_fd)
                except FileNotFoundError:
                    pass
    finally:
        os.close(parent_fd)
