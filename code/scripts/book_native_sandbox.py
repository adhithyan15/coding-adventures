#!/usr/bin/env python3
"""Stage public Books inputs and confine their native interpreters on Linux.

TeX's filename policy is useful, but xdvipdfmx and image decoders are separate
interpreters. None receives the checkout: their filesystem is constructed from
explicit public copies. Only this host-side program can export two named build
artifacts afterwards. The caller owns the temporary stage and removes it.
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
from collections.abc import Iterator
from contextlib import ExitStack, contextmanager
from pathlib import Path, PurePosixPath
from typing import BinaryIO

SYSTEM_PATH = "/usr/bin:/bin"
PUBLIC_SUFFIXES = {
    ".tex",
    ".svg",
    ".png",
    ".jpg",
    ".jpeg",
    ".eps",
    ".pdf",
    ".ttf",
    ".otf",
}
SYSTEM_ROOTS = (
    "/usr",
    "/bin",
    "/lib",
    "/lib64",
    "/etc/ld.so.cache",
    "/etc/fonts",
    "/etc/paperspecs",
    "/etc/papersize",
    "/etc/texmf",
    "/var/lib/texmf",
    "/var/cache/fontconfig",
    "/etc/ImageMagick-6",
    "/etc/ImageMagick-7",
)


@contextmanager
def regular_file(path: Path) -> Iterator[BinaryIO]:
    """Reject links in every component, then open a regular no-follow fd.

    The driver assumes no concurrent hostile checkout editor. The native child
    cannot race these checks: it has not started and never sees the host tree.
    """
    path = path.absolute()
    for component in (path, *path.parents):
        if component.is_symlink():
            raise ValueError(f"symlink is not a public input/output: {component}")
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    try:
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            raise ValueError(f"not a regular file: {path}")
    except BaseException:
        os.close(fd)
        raise
    with os.fdopen(fd, "rb") as stream:
        yield stream


def regular_bytes(path: Path) -> bytes:
    """Read a public staging input; native outputs use bounded streaming below."""
    with regular_file(path) as stream:
        return stream.read()


def public_path(relative: Path) -> bool:
    return (
        not relative.is_absolute()
        and all(
            part not in {".", ".."} and not part.startswith(".")
            for part in relative.parts
        )
        and relative.suffix.lower() in PUBLIC_SUFFIXES
        and relative.name != "book.pdf"
    )


def copy_inputs(source: Path, destination: Path, inventory: set[Path] | None) -> None:
    # Scan the tree even when a link would be omitted by the inventory: silently
    # omitting one makes a malformed public tree look reviewed and complete.
    if source.is_symlink():
        raise ValueError(f"symlink input root: {source}")
    if not source.exists():
        return
    for parent, directories, files in os.walk(source, followlinks=False):
        for name in directories + files:
            item = Path(parent) / name
            if item.is_symlink():
                raise ValueError(f"symlink input: {item}")
        for name in files:
            item = Path(parent) / name
            relative = item.relative_to(source)
            if public_path(relative) and (inventory is None or item in inventory):
                data = regular_bytes(item)
                target = destination / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(data)


def tracked_inputs(repo: Path, books: Path) -> set[Path]:
    relative = books.relative_to(repo)
    result = subprocess.run(
        ["git", "-C", str(repo), "ls-files", "-z", "--", str(relative)],
        check=True,
        capture_output=True,
    )
    return {repo / os.fsdecode(name) for name in result.stdout.split(b"\0") if name}


def validate_track(track: str) -> None:
    if re.fullmatch(r"[a-z][a-z0-9-]*", track) is None:
        raise ValueError(f"invalid track: {track}")


def prepare(
    stage: Path,
    repo: Path,
    books: Path,
    track: str,
    generated: Path | None,
    fixture: bool = False,
) -> None:
    validate_track(track)
    # Each book gets its own stage, including its trusted rc. A child cannot
    # edit another book's inputs or the host-side helper/configuration.
    stage.mkdir(mode=0o700, parents=True, exist_ok=False)
    inventory = None if fixture else tracked_inputs(repo, books)
    book = stage / "work" / track / "book"
    book.mkdir(parents=True)
    copy_inputs(books / track / "book", book, inventory)
    for shared in ("_fonts", "_shared"):
        destination = stage / "work" / shared
        destination.mkdir()
        copy_inputs(books / shared, destination, inventory)
    if generated is not None:
        for required in ("book.tex", "chapter-modalities.tex"):
            regular_bytes(generated / required)
        # The materializer emits TeX only. Its outputs must never smuggle an
        # executable rc or replace fonts/images in the public input inventory.
        for item in generated.rglob("*"):
            if item.is_symlink():
                raise ValueError(f"symlink generated input: {item}")
            if item.is_file() and item.suffix == ".tex":
                relative = item.relative_to(generated)
                if not public_path(relative):
                    raise ValueError(f"invalid generated input: {item}")
                target = book / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(regular_bytes(item))
    if not (book / "book.tex").is_file():
        raise ValueError("missing staged book.tex")
    (stage / "trusted").mkdir()
    (stage / "trusted/latexmk-safe.rc").write_bytes(
        regular_bytes(repo / "code/scripts/latexmk-safe.rc")
    )


def sandbox_command(stage: Path, track: str, command: list[str]) -> list[str]:
    validate_track(track)
    bubblewrap = shutil.which("bwrap", path=SYSTEM_PATH)
    if bubblewrap is None:
        raise RuntimeError(
            "native Books isolation requires bubblewrap; no host fallback"
        )
    # Make the native command PID 1. When it exits, Linux kills the namespace's
    # remaining children. Bubblewrap's optional intermediate reaper otherwise
    # leaves an adopted zombie per figure on minimal hosts whose init never
    # reaps it; a book can contain hundreds of figures.
    argv = [
        bubblewrap,
        "--unshare-all",
        "--unshare-user",
        "--disable-userns",
        "--cap-drop",
        "ALL",
        "--die-with-parent",
        "--new-session",
        "--as-pid-1",
    ]
    for root in SYSTEM_ROOTS:
        if Path(root).exists():
            argv.extend(["--ro-bind", root, root])
    argv.extend(
        [
            "--proc",
            "/proc",
            "--dev",
            "/dev",
            "--tmpfs",
            "/tmp",
            "--dir",
            "/tmp/home",
            "--dir",
            "/work",
            "--dir",
            f"/work/{track}",
            "--bind",
            str(stage / "work" / track / "book"),
            f"/work/{track}/book",
        ]
    )
    for shared in ("_fonts", "_shared"):
        argv.extend(["--ro-bind", str(stage / "work" / shared), f"/work/{shared}"])
    argv.extend(["--ro-bind", str(stage / "trusted"), "/trusted", "--clearenv"])
    environment = {
        "PATH": SYSTEM_PATH,
        "LC_ALL": "C.UTF-8",
        "HOME": "/tmp/home",
        "XDG_CACHE_HOME": "/tmp/home/cache",
        "XDG_CONFIG_HOME": "/tmp/home/config",
        "XDG_RUNTIME_DIR": "/tmp/home",
        "TEXMFVAR": "/tmp/home/texmf-var",
        "TEXMFCONFIG": "/tmp/home/texmf-config",
        "shell_escape": "f",
        "openin_any": "p",
        "openout_any": "p",
        "TEXINPUTS": f"/work/{track}/book:/work/_shared:",
    }
    for name, value in environment.items():
        argv.extend(["--setenv", name, value])
    return argv + ["--chdir", f"/work/{track}/book", "--", *command]


def run_native(stage: Path, track: str, command: list[str], timeout: int = 900) -> None:
    # Clear the launcher's environment too: clearing only the child's variables
    # would leave LD_PRELOAD and similar knobs effective inside Bubblewrap itself.
    try:
        subprocess.run(
            sandbox_command(stage, track, command),
            check=True,
            timeout=timeout,
            env={"PATH": SYSTEM_PATH, "LC_ALL": "C.UTF-8"},
            # Filesystem mounts do not close inherited descriptors. Native
            # PDF readers can read fd 0 through /proc even with no host path.
            stdin=subprocess.DEVNULL,
        )
    except subprocess.CalledProcessError as error:
        raise RuntimeError(
            f"isolated {Path(command[0]).name} exited {error.returncode}; no host fallback"
        ) from None


def figure_command(converter: str, relative: str) -> list[str]:
    path = PurePosixPath(relative)
    if (
        path.is_absolute()
        or ".." in path.parts
        or path.suffix != ".svg"
        or not path.parts
    ):
        raise ValueError(f"invalid private figure path: {relative}")
    source = "./" + str(path)
    target = str(PurePosixPath(source).with_suffix(".pdf"))
    target = "./" + target
    if converter == "rsvg":
        return ["/usr/bin/rsvg-convert", "--format=pdf", f"--output={target}", source]
    if converter == "inkscape":
        return [
            "/usr/bin/inkscape",
            source,
            "--export-type=pdf",
            f"--export-filename={target}",
        ]
    if converter == "magick":
        return ["/usr/bin/magick", f"svg:{source}", f"pdf:{target}"]
    raise ValueError(f"unknown converter: {converter}")


def export_outputs(stage: Path, track: str, destination: Path, repo: Path) -> None:
    validate_track(track)
    # Validate both descriptors and destinations before copying or publishing
    # anything. Holding descriptors does not retain native-controlled contents
    # in Python memory; a long course needs no arbitrary PDF/page-size cap.
    with ExitStack() as stack:
        outputs: list[tuple[BinaryIO, Path]] = []
        for name in ("book.pdf", "book.log"):
            source = stack.enter_context(
                regular_file(stage / "work" / track / "book" / name)
            )
            prefix = source.read(5 if name.endswith(".pdf") else 1)
            if not prefix or (name.endswith(".pdf") and prefix != b"%PDF-"):
                raise ValueError(f"invalid native artifact: {name}")
            source.seek(0)
            target = destination / name
            for component in (target, *target.parents):
                if component.is_symlink():
                    raise ValueError(f"symlink export destination: {component}")
            if target.exists() and not target.is_file():
                raise ValueError(f"non-regular export destination: {target}")
            if target.is_relative_to(repo):
                tracked = subprocess.run(
                    [
                        "git",
                        "-C",
                        str(repo),
                        "ls-files",
                        "--error-unmatch",
                        "--",
                        str(target.relative_to(repo)),
                    ],
                    capture_output=True,
                    check=False,
                )
                if tracked.returncode == 0:
                    raise ValueError(
                        f"refusing to overwrite tracked artifact: {target}"
                    )
                if tracked.returncode != 1:
                    raise RuntimeError(
                        "could not verify export destination against Git inventory"
                    )
            outputs.append((source, target))
        temporary_outputs: list[tuple[str, Path]] = []
        try:
            for source, target in outputs:
                fd, temporary = tempfile.mkstemp(
                    prefix=".books-export-", dir=destination
                )
                temporary_outputs.append((temporary, target))
                with os.fdopen(fd, "wb") as stream:
                    shutil.copyfileobj(source, stream, length=1024 * 1024)
            # A failed second copy leaves both original outputs untouched.
            for temporary, target in temporary_outputs:
                os.replace(temporary, target)
        finally:
            for temporary, _ in temporary_outputs:
                if os.path.exists(temporary):
                    os.unlink(temporary)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("prepare", "compile", "figure", "export"))
    parser.add_argument("--stage", required=True, type=Path)
    parser.add_argument("--track", required=True)
    parser.add_argument("--repo", type=Path)
    parser.add_argument("--books", type=Path)
    parser.add_argument("--generated", type=Path)
    parser.add_argument("--fixture", action="store_true")
    parser.add_argument("--destination", type=Path)
    parser.add_argument("--converter")
    parser.add_argument("--figure")
    args = parser.parse_args()
    if args.action == "prepare":
        if args.repo is None or args.books is None:
            parser.error("prepare requires --repo and --books")
        prepare(
            args.stage, args.repo, args.books, args.track, args.generated, args.fixture
        )
    elif args.action == "compile":
        run_native(
            args.stage,
            args.track,
            [
                "/usr/bin/latexmk",
                "-norc",
                "-r",
                "/trusted/latexmk-safe.rc",
                "-xelatex",
                "-interaction=nonstopmode",
                "-halt-on-error",
                "book.tex",
            ],
        )
    elif args.action == "figure":
        if args.converter is None or args.figure is None:
            parser.error("figure requires --converter and --figure")
        run_native(
            args.stage,
            args.track,
            figure_command(args.converter, args.figure),
            timeout=120,
        )
    else:
        if args.destination is None or args.repo is None:
            parser.error("export requires --destination and --repo")
        export_outputs(args.stage, args.track, args.destination, args.repo)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
        print(f"native Books isolation failed: {error}", file=sys.stderr)
        sys.exit(1)
