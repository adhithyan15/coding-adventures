#!/usr/bin/env python3
"""Export a Visual Studio developer environment for later GitHub Actions steps.

The Windows runner already contains Visual Studio and ``vswhere.exe``. This
script asks ``vswhere`` for the current C++ toolchain, calls ``vcvarsall.bat``,
and writes only the variables changed by that batch file to ``GITHUB_ENV``.
It replaces the unmaintained ``ilammy/msvc-dev-cmd`` JavaScript action, whose
Node 20 runtime is retired on current GitHub-hosted runners. A later setup step
can add another compiler directory to ``GITHUB_PATH``; ``--promote-vs-clang-cl``
revalidates the selected Visual Studio compiler against the active MSVC STL and
re-adds that directory without rerunning ``vcvarsall``.

Two more modes shape and check the PATH the Windows build steps run with
(``code/specs/CI-windows-mixed-toolchain-path.md``):

``--normalize-windows-path`` / ``--print-posix-path``
    Put the MSVC and Visual Studio LLVM directories first, drop Ruby's MSYS2
    devkit, and deduplicate. Nothing else is promoted: a directory moved to the
    front of PATH changes which compiler *every* later build runs, and which
    DLLs that compiler's helper programs load. MB09 promoted Strawberry Perl
    and opam's Cygwin as well; from then on ``gcc`` meant Ruby's UCRT64
    compiler, which exited 1 with an empty stderr, and 42 packages failed.

``--verify-c-toolchain``
    A setup self-check. It proves, on the exact build PATH, that ``gcc`` is the
    expected MinGW-w64 compiler, that it compiles, links and runs a C program,
    and that ``go test -race`` (which builds ``runtime/cgo`` with it) works. On
    failure it prints the evidence a person needs: every ``gcc.exe`` on PATH in
    order, ``gcc -v``, ``go env CC``, the failing command's output and the PATH.
"""

from __future__ import annotations

import argparse
import locale
import ntpath
import os
import re
import shlex
import shutil
import subprocess  # nosec B404 -- fixed local runner tools only
import sys
import tempfile
from collections.abc import Callable, Iterable, Mapping, Sequence
from pathlib import Path, PureWindowsPath

PATH_LIKE_VARIABLES = frozenset({"PATH", "INCLUDE", "LIB", "LIBPATH"})
ENVIRONMENT_NAME = re.compile(r"^[A-Za-z_][A-Za-z0-9_()]*$")
CLANG_VERSION_RE = re.compile(r"clang version (\d+)\.(\d+)(?:\.(\d+))?")
STL_CLANG_MIN_RE = re.compile(r"expected Clang (\d+) or newer")
VS_LLVM_VARS = {
    "x64": ("llvmX64",),
    "arm64": ("llvmArm64",),
    "x86": ("llvmX86", "llvmX64"),
}


def parse_environment(lines: Iterable[str]) -> dict[str, str]:
    """Parse ``cmd.exe set`` output, ignoring drive aliases and fluff."""

    environment: dict[str, str] = {}
    for raw_line in lines:
        line = raw_line.rstrip("\r\n")
        if "=" not in line:
            continue
        name, value = line.split("=", 1)
        if name.startswith("=") or not ENVIRONMENT_NAME.fullmatch(name):
            continue
        environment[name] = value
    return environment


def deduplicate_path_like(value: str) -> str:
    """Preserve path precedence while removing case-insensitive duplicates."""

    result: list[str] = []
    seen: set[str] = set()
    for entry in value.split(";"):
        if not entry:
            continue
        trimmed = entry.rstrip("\\/")
        key = (trimmed if len(trimmed) > 2 else entry).casefold()
        if key in seen:
            continue
        seen.add(key)
        result.append(entry)
    return ";".join(result)


def _never_excluded(_entry: str) -> bool:
    return False


def normalize_windows_path(
    value: str,
    *,
    priority_dirs: Iterable[str] = (),
    exclude: Callable[[str], bool] = _never_excluded,
) -> str:
    """Place verified toolchain directories first, drop excluded entries, dedupe.

    ``exclude`` removes an entry wherever it appears, including among the
    priority directories, so a caller cannot promote what it also excludes.
    The relative order of every other entry is kept: the only reordering this
    function does is the short, verified ``priority_dirs`` prefix.
    """

    prefix = [entry for entry in priority_dirs if entry and not exclude(entry)]
    existing = [entry for entry in value.split(";") if entry and not exclude(entry)]
    return deduplicate_path_like(";".join([*prefix, *existing]))


def changed_environment(
    before: Mapping[str, str], after: Mapping[str, str]
) -> dict[str, str]:
    """Return the variables vcvars added or changed, with stable key order."""

    before_casefolded = {name.casefold(): value for name, value in before.items()}
    changes: dict[str, str] = {}
    for name in sorted(after, key=str.casefold):
        value = after[name]
        if name.upper() in PATH_LIKE_VARIABLES:
            value = deduplicate_path_like(value)
        if before_casefolded.get(name.casefold()) != value:
            changes[name] = value
    return changes


def append_github_environment(path: Path, changes: Mapping[str, str]) -> None:
    """Append changes using the GitHub environment-file protocol."""

    with path.open("a", encoding="utf-8", newline="\n") as output:
        for index, (name, value) in enumerate(changes.items()):
            if "\n" not in value and "\r" not in value:
                output.write(f"{name}={value}\n")
                continue
            delimiter = f"MSVC_ENV_{index}"
            while delimiter in value:
                delimiter += "_X"
            output.write(f"{name}<<{delimiter}\n{value}\n{delimiter}\n")


def append_github_path(path: Path, directory: str) -> None:
    """Prepend one verified directory for later GitHub Actions steps."""

    if not directory or "\n" in directory or "\r" in directory:
        raise ValueError("GITHUB_PATH entries must be non-empty single lines")
    with path.open("a", encoding="utf-8", newline="\n") as output:
        output.write(f"{directory}\n")


def find_vcvarsall(program_files_x86: Path) -> Path:
    """Resolve the latest installed VS C++ environment through vswhere."""

    vswhere = (
        program_files_x86 / "Microsoft Visual Studio" / "Installer" / "vswhere.exe"
    )
    if not vswhere.is_file():
        raise RuntimeError(f"vswhere.exe was not found at {vswhere}")

    result = subprocess.run(  # nosec B603 -- resolved fixed executable
        [
            str(vswhere),
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ],
        check=True,
        capture_output=True,
        text=True,
        encoding=locale.getpreferredencoding(False),
        errors="replace",
    )
    installations = [
        line.strip() for line in result.stdout.splitlines() if line.strip()
    ]
    if len(installations) != 1:
        raise RuntimeError(
            f"vswhere returned {len(installations)} Visual Studio installations"
        )

    vcvarsall = Path(installations[0]) / "VC" / "Auxiliary" / "Build" / "vcvarsall.bat"
    if not vcvarsall.is_file():
        raise RuntimeError(f"vcvarsall.bat was not found at {vcvarsall}")
    return vcvarsall


def developer_command_script(vcvarsall: Path, architecture: str) -> str:
    """Build a temporary batch wrapper without ``cmd /c`` quote ambiguity."""

    return (
        "@echo off\r\n"
        f'call "{vcvarsall}" {architecture}\r\n'
        "if errorlevel 1 exit /b %errorlevel%\r\n"
        "set\r\n"
    )


def capture_developer_environment(
    vcvarsall: Path, architecture: str, *, comspec: Path
) -> dict[str, str]:
    """Call vcvarsall and return the complete resulting command environment."""

    # Put the quoted vcvarsall invocation in a batch file instead of embedding
    # it in the argument after ``cmd /c``. Python's Windows argv serialization
    # and cmd.exe's first-quote rule otherwise disagree about the quotes around
    # Visual Studio's space-containing path. CALL is required here so control
    # returns to the wrapper and the resulting environment can be printed.
    with tempfile.NamedTemporaryFile(
        mode="w",
        suffix=".cmd",
        prefix="setup-msvc-",
        encoding="utf-8",
        newline="",
        delete=False,
    ) as wrapper:
        wrapper.write(developer_command_script(vcvarsall, architecture))
        wrapper_path = Path(wrapper.name)

    try:
        result = subprocess.run(  # nosec B603 -- fixed cmd.exe and reviewed batch path
            [str(comspec), "/d", "/c", wrapper_path.name],
            cwd=wrapper_path.parent,
            check=False,
            capture_output=True,
            text=True,
            encoding=locale.getpreferredencoding(False),
            errors="replace",
        )
    finally:
        wrapper_path.unlink(missing_ok=True)
    if result.returncode != 0:
        detail = result.stderr.strip() or result.stdout.strip() or "no command output"
        raise RuntimeError(
            f"vcvarsall failed with exit code {result.returncode}: {detail[-2000:]}"
        )
    return parse_environment(result.stdout.splitlines())


def parse_clang_version(output: str) -> tuple[int, int, int] | None:
    """Extract a ``(major, minor, patch)`` tuple from ``clang-cl --version``."""

    match = CLANG_VERSION_RE.search(output)
    if not match:
        return None
    major, minor, patch = match.groups()
    return (int(major), int(minor), int(patch) if patch is not None else 0)


def probe_clang_cl_version(executable: Path) -> tuple[int, int, int] | None:
    """Run ``clang-cl --version`` on an existing candidate executable."""

    result = subprocess.run(  # nosec B603 -- resolved local clang-cl executable
        [str(executable), "--version"],
        check=False,
        capture_output=True,
        text=True,
        encoding=locale.getpreferredencoding(False),
        errors="replace",
    )
    if result.returncode != 0:
        return None
    return parse_clang_version(result.stdout or result.stderr)


def _find_env_key(environment: Mapping[str, str], target: str) -> str | None:
    target_cf = target.casefold()
    for key in environment:
        if key.casefold() == target_cf:
            return key
    return None


def _default_has_clang_cl(directory: str) -> bool:
    return (Path(directory) / "clang-cl.exe").is_file()


def _default_probe_dir_clang_cl(directory: str) -> tuple[int, int, int] | None:
    return probe_clang_cl_version(Path(directory) / "clang-cl.exe")


def prefer_newest_clang_cl(
    environment: Mapping[str, str],
    architecture: str,
    *,
    has_clang_cl: Callable[[str], bool] = _default_has_clang_cl,
    probe_version: Callable[[str], tuple[int, int, int] | None] = _default_probe_dir_clang_cl,
) -> tuple[
    dict[str, str],
    list[tuple[str, tuple[int, int, int] | None]],
    tuple[str, tuple[int, int, int]] | None,
]:
    """Promote the newest ``clang-cl.exe`` directory ahead of older ones on PATH.

    GitHub Windows runners can ship a standalone ``C:\\Program Files\\LLVM\\bin``
    earlier on PATH than Visual Studio's newer bundled LLVM toolchain
    (``VC\\Tools\\Llvm\\x64\\bin``), causing MSVC STL ``STL1000`` version-mismatch
    errors when compiling C++ with ``clang-cl``. Promoting the newest available
    ``clang-cl`` directory ahead of the first ``clang-cl`` entry preserves MSVC
    ``cl.exe`` / ``link.exe`` precedence at the front of PATH while selecting the
    most recent compatible Clang driver.
    """

    updated = dict(environment)
    path_key = _find_env_key(updated, "PATH")
    if not path_key or not updated[path_key]:
        return updated, [], None

    entries = [e for e in updated[path_key].split(";") if e]
    search_dirs: list[str] = list(entries)
    seen = {e.casefold() for e in search_dirs}

    for var_name in VS_LLVM_VARS.get(architecture, ()):
        actual_key = _find_env_key(updated, var_name)
        if actual_key and updated[actual_key]:
            candidate = updated[actual_key]
            if candidate.casefold() not in seen:
                seen.add(candidate.casefold())
                search_dirs.append(candidate)

    candidates: list[tuple[str, tuple[int, int, int] | None]] = []
    first_clang_path_index: int | None = None
    for directory in search_dirs:
        if not has_clang_cl(directory):
            continue
        version = probe_version(directory)
        candidates.append((directory, version))
        if first_clang_path_index is None:
            dir_cf = directory.casefold()
            for idx, entry in enumerate(entries):
                if entry.casefold() == dir_cf:
                    first_clang_path_index = idx
                    break

    versioned = [(d, v) for d, v in candidates if v is not None]
    if not versioned:
        return updated, candidates, None

    best_dir, best_ver = versioned[0]
    for directory, version in versioned[1:]:
        if version > best_ver:
            best_dir, best_ver = directory, version

    first_dir = candidates[0][0]
    if best_dir.casefold() != first_dir.casefold():
        insert_at = first_clang_path_index if first_clang_path_index is not None else len(entries)
        new_entries = entries[:insert_at] + [best_dir] + entries[insert_at:]
        updated[path_key] = deduplicate_path_like(";".join(new_entries))

    return updated, candidates, (best_dir, best_ver)


def msvc_stl_min_clang_major(environment: Mapping[str, str]) -> int | None:
    """Read the minimum Clang major version required by MSVC's ``yvals_core.h``."""

    include_key = _find_env_key(environment, "INCLUDE")
    if not include_key or not environment[include_key]:
        return None
    for directory in environment[include_key].split(";"):
        if not directory:
            continue
        header = Path(directory) / "yvals_core.h"
        if not header.is_file():
            continue
        try:
            text = header.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        match = STL_CLANG_MIN_RE.search(text)
        if match:
            return int(match.group(1))
    return None


def select_compatible_vs_clang_cl(
    environment: Mapping[str, str],
    architecture: str,
    *,
    has_clang_cl: Callable[[str], bool] = _default_has_clang_cl,
    probe_version: Callable[[str], tuple[int, int, int] | None] = _default_probe_dir_clang_cl,
) -> tuple[str, tuple[int, int, int], int]:
    """Resolve the vcvars-selected Clang and prove it meets the active MSVC STL."""

    for var_name in VS_LLVM_VARS.get(architecture, ()):
        actual_key = _find_env_key(environment, var_name)
        directory = environment.get(actual_key, "") if actual_key else ""
        if not directory:
            continue
        if not has_clang_cl(directory):
            raise RuntimeError(f"Visual Studio LLVM path has no clang-cl.exe: {directory}")
        version = probe_version(directory)
        if version is None:
            raise RuntimeError(f"could not read clang-cl version from {directory}")
        minimum = msvc_stl_min_clang_major(environment)
        if minimum is None:
            raise RuntimeError("could not determine the MSVC STL minimum Clang version")
        if version[0] < minimum:
            raise RuntimeError(
                f"Visual Studio clang-cl {version[0]} is older than MSVC STL minimum {minimum}"
            )
        return directory, version, minimum
    raise RuntimeError(f"vcvarsall did not provide a Visual Studio LLVM path for {architecture}")


def require_msvc_tools(environment: Mapping[str, str]) -> tuple[Path, Path]:
    """Prove that the captured PATH resolves the compiler and MSVC linker."""

    path = environment.get("Path") or environment.get("PATH")
    if not path:
        raise RuntimeError("vcvarsall did not produce PATH")
    compiler = shutil.which("cl.exe", path=path)
    linker = shutil.which("link.exe", path=path)
    if compiler is None or linker is None:
        raise RuntimeError("vcvarsall PATH does not resolve cl.exe and link.exe")
    return Path(compiler), Path(linker)


def selected_clang_cl_executable(
    selected: tuple[str, tuple[int, int, int]] | None,
) -> str | None:
    """Return the absolute executable selected by the PATH promotion policy."""

    if selected is None:
        return None
    directory, _version = selected
    return str((Path(directory) / "clang-cl.exe").resolve())


def _default_is_msvc_dir(directory: str) -> bool:
    return (Path(directory) / "cl.exe").is_file() and (
        Path(directory) / "link.exe"
    ).is_file()


# Subsystem directories of an MSYS2 tree. RubyInstaller's devkit lives at
# ``<ruby prefix>\msys64`` (ruby/setup-ruby junctions it there), and
# setup-ruby adds ``msys64\ucrt64\bin`` and ``msys64\usr\bin`` to PATH.
#
#     <prefix>\bin\ruby.exe            the Ruby that owns the devkit
#     <prefix>\msys64\ucrt64\bin        gcc.exe, cc.exe, ld.exe, MinGW DLLs
#     <prefix>\msys64\usr\bin           sh.exe, bash.exe, perl.exe, link.exe
#
# Ruby builds native gems with that devkit by prepending it to its own
# process PATH (RubyInstaller's ``enable_msys_apps``), so nothing outside Ruby
# needs it on PATH, and everything outside Ruby is better off without it.
MSYS2_SUBSYSTEM_DIRS = frozenset(
    {"usr", "ucrt64", "mingw64", "mingw32", "clang64", "clangarm64"}
)


def msys2_tree_owner(entry: str) -> str | None:
    r"""Return ``<prefix>`` when ``entry`` is ``<prefix>\msys64\<subsystem>\bin``.

    Pure string work on Windows path syntax (forward or back slashes, any
    case), so it behaves the same when tested on Linux.

    >>> msys2_tree_owner(r"C:\Ruby\x64\msys64\ucrt64\bin\\")
    'C:\\Ruby\\x64'
    >>> msys2_tree_owner(r"C:\msys64\usr\bin") is None   # no owner directory
    True
    """

    trimmed = entry.rstrip("\\/")
    if not trimmed:
        return None
    bin_dir = PureWindowsPath(trimmed)
    subsystem = bin_dir.parent
    msys_root = subsystem.parent
    owner = msys_root.parent
    if (
        bin_dir.name.casefold() != "bin"
        or subsystem.name.casefold() not in MSYS2_SUBSYSTEM_DIRS
        or msys_root.name.casefold() != "msys64"
        or owner == msys_root
        or not owner.name
    ):
        return None
    return str(owner)


def _default_is_ruby_prefix(prefix: str) -> bool:
    return (Path(prefix) / "bin" / "ruby.exe").is_file()


def is_ruby_devkit_dir(
    entry: str,
    *,
    is_ruby_prefix: Callable[[str], bool] = _default_is_ruby_prefix,
) -> bool:
    r"""True for a ``bin`` directory of the MSYS2 devkit that a Ruby owns.

    The owner must hold ``bin\ruby.exe``; a standalone MSYS2 (``C:\msys64``),
    Git for Windows or GHCup's MSYS2 is never matched.
    """

    owner = msys2_tree_owner(entry)
    return owner is not None and is_ruby_prefix(owner)


def msvc_tools_bin(
    environment: Mapping[str, str],
    architecture: str,
    *,
    is_msvc_dir: Callable[[str], bool] = _default_is_msvc_dir,
) -> str | None:
    """Locate the MSVC native compiler/linker bin directory if configured."""

    vc_tools_key = _find_env_key(environment, "VCToolsInstallDir")
    if vc_tools_key and environment[vc_tools_key]:
        # PureWindowsPath: the same string Path gives on Windows, on any host.
        candidate = str(
            PureWindowsPath(environment[vc_tools_key]) / "bin" / "HostX64" / architecture
        )
        if is_msvc_dir(candidate):
            return candidate
    return None


def vs_clang_bin(
    environment: Mapping[str, str],
    architecture: str,
    *,
    has_clang_cl: Callable[[str], bool] = _default_has_clang_cl,
) -> str | None:
    """Locate the vcvars-selected Visual Studio LLVM bin directory if present."""

    for var_name in VS_LLVM_VARS.get(architecture, ()):
        actual_key = _find_env_key(environment, var_name)
        directory = environment.get(actual_key, "") if actual_key else ""
        if directory and has_clang_cl(directory):
            return directory
    return None


def collect_priority_dirs(
    environment: Mapping[str, str],
    architecture: str,
    *,
    is_msvc_dir: Callable[[str], bool] = _default_is_msvc_dir,
    has_clang_cl: Callable[[str], bool] = _default_has_clang_cl,
) -> list[str]:
    """Order MSVC > VS clang-cl at the front of Windows PATH, and nothing else.

    Only these two directories are promoted. Neither holds a ``gcc``, a POSIX
    shell or MinGW runtime DLLs, so promoting them cannot change which C
    compiler a cgo, Python or Rust build finds. Strawberry Perl and opam's
    Cygwin were once promoted here too (MB09); each is now selected by the
    recipes that need it (see ``code/specs/CI-windows-mixed-toolchain-path.md``).
    """

    dirs: list[str] = []
    for candidate in (
        msvc_tools_bin(environment, architecture, is_msvc_dir=is_msvc_dir),
        vs_clang_bin(environment, architecture, has_clang_cl=has_clang_cl),
    ):
        if candidate:
            dirs.append(candidate)
    return dirs


def build_path(
    environment: Mapping[str, str],
    architecture: str,
    *,
    is_msvc_dir: Callable[[str], bool] = _default_is_msvc_dir,
    has_clang_cl: Callable[[str], bool] = _default_has_clang_cl,
    is_ruby_prefix: Callable[[str], bool] = _default_is_ruby_prefix,
) -> tuple[str, list[str], list[str]]:
    """Compute the Windows build PATH from ``environment``.

    Returns ``(normalized, priority_dirs, removed)``: the PATH value, the
    directories placed first, and the Ruby devkit entries that were dropped
    (in their original spelling, for the step log).
    """

    path_key = _find_env_key(environment, "PATH")
    current = environment.get(path_key, "") if path_key else ""
    priority = collect_priority_dirs(
        environment, architecture, is_msvc_dir=is_msvc_dir, has_clang_cl=has_clang_cl
    )

    def exclude(entry: str) -> bool:
        return is_ruby_devkit_dir(entry, is_ruby_prefix=is_ruby_prefix)

    removed = [entry for entry in current.split(";") if entry and exclude(entry)]
    normalized = normalize_windows_path(
        current, priority_dirs=priority, exclude=exclude
    )
    return normalized, priority, removed


def format_posix_path_export(
    windows_path: str,
    *,
    to_posix_path_list: Callable[[str], str] | None = None,
) -> str:
    """Convert a normalized Windows PATH into a shell ``export PATH=...`` line."""

    if to_posix_path_list is None:
        cygpath = shutil.which("cygpath") or "cygpath"
        result = subprocess.run(  # nosec B603 -- fixed cygpath path converter
            [cygpath, "-p", "-u", windows_path],
            check=True,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        posix_path = result.stdout.rstrip("\r\n")
    else:
        posix_path = to_posix_path_list(windows_path)
    return f"export PATH={shlex.quote(posix_path)}"


# ── Windows C toolchain self-check ───────────────────────────────────────────
#
# The check runs as its own setup step, on the same PATH the build steps use,
# before any package builds. It exists because the failure it guards against
# is silent: when MB09's PATH made Ruby's UCRT64 gcc the build compiler, that
# gcc exited 1 with an empty stderr, so each of 42 packages failed with a
# message that named neither gcc nor PATH. Here the same breakage fails one
# step, names the check that failed, and prints the evidence.
#
#     check                          catches
#     ─────────────────────────────  ───────────────────────────────────────
#     first gcc.exe on PATH          a promoted or re-added toolchain dir
#     compile + link + run probe.c   a gcc that starts but cannot build
#     go env CC reads back           a Go config that ignores the pin
#     go test -race on a tiny module runtime/cgo and the race runtime build

#: The runner image's MinGW-w64, the compiler pull-request jobs already use
#: for cgo (``code/scripts/build-conduit-capi-windows-gnu.ps1`` prefers it too).
EXPECTED_WINDOWS_GCC = r"C:\mingw64\bin\gcc.exe"

C_PROBE_OUTPUT = "windows-c-toolchain-probe-ok"
C_PROBE_SOURCE = (
    "#include <stdio.h>\n"
    "\n"
    "int main(void) {\n"
    f'    puts("{C_PROBE_OUTPUT}");\n'
    "    return 0;\n"
    "}\n"
)

# A two-goroutine counter: small, but `go test -race` must still build
# runtime/cgo and the race runtime with the configured C compiler, link a
# race-enabled test binary and run it.
GO_RACE_MODULE = {
    "go.mod": "module windowstoolchainprobe\n\ngo 1.21\n",
    "counter.go": (
        "package windowstoolchainprobe\n"
        "\n"
        'import "sync"\n'
        "\n"
        "// Count increments a mutex-guarded counter from two goroutines.\n"
        "func Count(perWorker int) int {\n"
        "\tvar mu sync.Mutex\n"
        "\tvar wg sync.WaitGroup\n"
        "\ttotal := 0\n"
        "\tfor worker := 0; worker < 2; worker++ {\n"
        "\t\twg.Add(1)\n"
        "\t\tgo func() {\n"
        "\t\t\tdefer wg.Done()\n"
        "\t\t\tfor i := 0; i < perWorker; i++ {\n"
        "\t\t\t\tmu.Lock()\n"
        "\t\t\t\ttotal++\n"
        "\t\t\t\tmu.Unlock()\n"
        "\t\t\t}\n"
        "\t\t}()\n"
        "\t}\n"
        "\twg.Wait()\n"
        "\treturn total\n"
        "}\n"
    ),
    "counter_test.go": (
        "package windowstoolchainprobe\n"
        "\n"
        'import "testing"\n'
        "\n"
        "func TestCount(t *testing.T) {\n"
        "\tif got := Count(1000); got != 2000 {\n"
        '\t\tt.Fatalf("Count(1000) = %d, want 2000", got)\n'
        "\t}\n"
        "}\n"
    ),
}

#: ``run(argv, cwd, env)`` -> completed process with text stdout/stderr. An
#: implementation must report a missing executable or a timeout as a failed
#: process, not raise, so every failure reaches the diagnostics.
Runner = Callable[
    [Sequence[str], Path | None, Mapping[str, str] | None],
    subprocess.CompletedProcess[str],
]


class ToolchainCheckError(RuntimeError):
    """One failed self-check, with the command result that shows why."""

    def __init__(
        self,
        check: str,
        detail: str = "",
        result: subprocess.CompletedProcess[str] | None = None,
    ) -> None:
        super().__init__(check)
        self.check = check
        self.detail = detail
        self.result = result


def path_entries(path: str) -> list[str]:
    """Split a Windows PATH value, dropping empty entries."""

    return [entry for entry in path.split(";") if entry]


def executable_candidates(
    name: str, path: str, *, is_file: Callable[[str], bool]
) -> list[str]:
    """Every ``<dir>\\<name>.exe`` on ``path``, in PATH order (``where name``)."""

    found: list[str] = []
    for directory in path_entries(path):
        candidate = ntpath.join(directory, f"{name}.exe")
        if is_file(candidate):
            found.append(candidate)
    return found


def same_windows_path(left: str, right: str) -> bool:
    """Compare two Windows paths the way the file system does."""

    return ntpath.normcase(ntpath.normpath(left)) == ntpath.normcase(
        ntpath.normpath(right)
    )


def _output_text(result: subprocess.CompletedProcess[str]) -> str:
    return (result.stdout or "").strip()


def verify_c_toolchain(
    *,
    path: str,
    expected_gcc: str,
    workdir: Path,
    run: Runner,
    is_file: Callable[[str], bool],
    pin_go_cc: bool,
    base_env: Mapping[str, str],
    log: Callable[[str], None] = print,
) -> str:
    """Prove the build PATH's C compiler works for C and for cgo.

    Returns the verified compiler path; raises :class:`ToolchainCheckError`
    naming the first check that failed.
    """

    candidates = executable_candidates("gcc", path, is_file=is_file)
    if not candidates:
        raise ToolchainCheckError("no gcc.exe is on the build PATH")
    gcc = candidates[0]
    if not same_windows_path(gcc, expected_gcc):
        raise ToolchainCheckError(
            f"the first gcc.exe on the build PATH is {gcc}, expected {expected_gcc}",
            "A directory ahead of the expected compiler shadows it; see the "
            "PATH below and code/specs/CI-windows-mixed-toolchain-path.md.",
        )
    log(f"gcc on the build PATH: {gcc}")

    workdir.mkdir(parents=True, exist_ok=True)
    source = workdir / "probe.c"
    program = workdir / "probe.exe"
    source.write_text(C_PROBE_SOURCE, encoding="utf-8", newline="\n")
    compiled = run([gcc, "-O2", "-o", str(program), str(source)], workdir, None)
    if compiled.returncode != 0:
        raise ToolchainCheckError(
            "gcc could not compile and link a C probe", result=compiled
        )
    ran = run([str(program)], workdir, None)
    if ran.returncode != 0 or _output_text(ran) != C_PROBE_OUTPUT:
        raise ToolchainCheckError(
            "the compiled C probe did not run and print its marker",
            f"expected stdout {C_PROBE_OUTPUT!r}",
            ran,
        )
    log("compiled, linked and ran a C probe")

    if pin_go_cc:
        pinned = run(["go", "env", "-w", f"CC={gcc}"], workdir, None)
        if pinned.returncode != 0:
            raise ToolchainCheckError("go env -w CC failed", result=pinned)
    go_cc = run(["go", "env", "CC"], workdir, None)
    configured = _output_text(go_cc)
    if ntpath.isabs(configured):
        configured_path = configured
    else:
        # A bare name, as Go's default ``gcc`` is, resolves through PATH.
        bare = configured[:-4] if configured.casefold().endswith(".exe") else configured
        found = executable_candidates(bare, path, is_file=is_file) if bare else []
        configured_path = found[0] if found else ""
    if go_cc.returncode != 0 or not same_windows_path(configured_path or "?", gcc):
        raise ToolchainCheckError(
            f"go env CC is {configured!r}, which does not resolve to {gcc}",
            result=go_cc,
        )
    log(f"go env CC: {configured}")

    module = workdir / "race"
    module.mkdir(exist_ok=True)
    for name, text in GO_RACE_MODULE.items():
        (module / name).write_text(text, encoding="utf-8", newline="\n")
    race_env = dict(base_env)
    race_env["CGO_ENABLED"] = "1"
    raced = run(["go", "test", "-race", "-count=1", "."], module, race_env)
    if raced.returncode != 0:
        raise ToolchainCheckError(
            "go test -race could not build and run a race-enabled test",
            "This builds runtime/cgo and the race runtime with go env CC.",
            raced,
        )
    log("go test -race built and passed a race-enabled test")
    return gcc


def _describe_result(result: subprocess.CompletedProcess[str]) -> list[str]:
    args = result.args if isinstance(result.args, (list, tuple)) else [result.args]
    lines = [f"$ {subprocess.list2cmdline([str(arg) for arg in args])}"]
    lines.append(f"exit code: {result.returncode}")
    for label, text in (("stdout", result.stdout), ("stderr", result.stderr)):
        text = (text or "").rstrip()
        lines.append(f"{label}: (empty)" if not text else f"{label}:")
        if text:
            lines.extend(f"  {line}" for line in text.splitlines())
    return lines


def toolchain_diagnostics(
    error: ToolchainCheckError,
    *,
    path: str,
    run: Runner,
    is_file: Callable[[str], bool],
) -> list[str]:
    """The lines a person needs to see why the self-check failed."""

    lines = [f"::error title=Windows C toolchain self-check::{error.check}"]
    if error.detail:
        lines.append(error.detail)
    if error.result is not None:
        lines.append("--- failing command ---")
        lines.extend(_describe_result(error.result))

    candidates = executable_candidates("gcc", path, is_file=is_file)
    lines.append("--- where gcc (every gcc.exe on PATH, in order) ---")
    lines.extend(candidates or ["(none)"])
    # The same question asked of Windows itself, in case PATHEXT or an
    # App Execution Alias finds something the scan above does not.
    lines.extend(_describe_result(run(["where.exe", "gcc"], None, None)))

    lines.append("--- gcc -v ---")
    gcc = candidates[0] if candidates else "gcc"
    lines.extend(_describe_result(run([gcc, "-v"], None, None)))
    lines.append("--- go env CC CGO_ENABLED ---")
    lines.extend(_describe_result(run(["go", "env", "CC", "CGO_ENABLED"], None, None)))

    entries = path_entries(path)
    lines.append(f"--- PATH ({len(entries)} entries, in order) ---")
    lines.extend(f"{index:3d} {entry}" for index, entry in enumerate(entries))
    return lines


def run_captured(
    argv: Sequence[str],
    cwd: Path | None,
    env: Mapping[str, str] | None,
    *,
    timeout: float = 900,
) -> subprocess.CompletedProcess[str]:
    """Run a fixed local tool and capture its text output, never raising."""

    try:
        return subprocess.run(  # nosec B603 -- fixed probe commands, no shell
            list(argv),
            cwd=cwd,
            env=None if env is None else dict(env),
            check=False,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
        )
    except OSError as error:
        return subprocess.CompletedProcess(
            list(argv), 127, "", f"could not start: {error}"
        )
    except subprocess.TimeoutExpired as error:
        stdout = error.stdout if isinstance(error.stdout, str) else ""
        return subprocess.CompletedProcess(
            list(argv), 124, stdout, f"timed out after {timeout:.0f} s"
        )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--arch", default="x64", choices=("x64", "x86", "arm64"))
    parser.add_argument(
        "--promote-vs-clang-cl",
        action="store_true",
        help="re-add the vcvars-selected MSVC and compatible clang-cl directories to GITHUB_PATH without rerunning vcvarsall",
    )
    parser.add_argument(
        "--normalize-windows-path",
        action="store_true",
        help="deduplicate PATH, put MSVC > VS clang-cl first and drop Ruby's MSYS2 devkit, in GITHUB_ENV",
    )
    parser.add_argument(
        "--print-posix-path",
        action="store_true",
        help="print an `export PATH=...` command with normalized Windows PATH converted via cygpath",
    )
    parser.add_argument(
        "--verify-c-toolchain",
        action="store_true",
        help="self-check the current PATH's gcc: expected path, C probe, go env CC, go test -race",
    )
    parser.add_argument(
        "--expect-gcc",
        default=EXPECTED_WINDOWS_GCC,
        help=f"absolute gcc.exe that must come first on PATH (default {EXPECTED_WINDOWS_GCC})",
    )
    parser.add_argument(
        "--pin-go-cc",
        action="store_true",
        help="with --verify-c-toolchain: run `go env -w CC=<verified gcc>` before the Go check",
    )
    args = parser.parse_args()

    if os.name != "nt":
        raise RuntimeError("MSVC developer setup must run on Windows")
    if args.promote_vs_clang_cl:
        github_path = os.environ.get("GITHUB_PATH")
        if not github_path:
            raise RuntimeError("GITHUB_PATH must be set to promote clang-cl")
        msvc_bin = msvc_tools_bin(os.environ, args.arch)
        directory, version, minimum = select_compatible_vs_clang_cl(
            os.environ, args.arch
        )
        if msvc_bin:
            append_github_path(Path(github_path), msvc_bin)
        append_github_path(Path(github_path), directory)
        print(
            f"Re-promoted Visual Studio clang-cl {'.'.join(map(str, version))} "
            f"from {directory}; MSVC STL minimum is {minimum}"
        )
        return 0
    if args.normalize_windows_path:
        github_env = os.environ.get("GITHUB_ENV")
        if not github_env:
            raise RuntimeError("GITHUB_ENV must be set to normalize Windows PATH")
        path_key = _find_env_key(os.environ, "PATH")
        current_path = os.environ.get(path_key, "") if path_key else ""
        normalized, priority_dirs, removed = build_path(os.environ, args.arch)
        append_github_environment(Path(github_env), {"PATH": normalized})
        print(
            f"Normalized Windows PATH from {len(current_path)} to {len(normalized)} "
            f"chars ({len(priority_dirs)} priority dir(s))"
        )
        for directory in priority_dirs:
            print(f"  first: {directory}")
        for directory in removed:
            print(f"  removed Ruby MSYS2 devkit: {directory}")
        return 0
    if args.print_posix_path:
        normalized, _priority_dirs, removed = build_path(os.environ, args.arch)
        # stdout is eval'd by the build step; the log line goes to stderr.
        for directory in removed:
            print(f"removed Ruby MSYS2 devkit from PATH: {directory}", file=sys.stderr)
        print(format_posix_path_export(normalized))
        return 0
    if args.verify_c_toolchain:
        path_key = _find_env_key(os.environ, "PATH")
        current_path = os.environ.get(path_key, "") if path_key else ""
        with tempfile.TemporaryDirectory(prefix="c-toolchain-probe-") as scratch:
            try:
                gcc = verify_c_toolchain(
                    path=current_path,
                    expected_gcc=args.expect_gcc,
                    workdir=Path(scratch),
                    run=run_captured,
                    is_file=os.path.isfile,
                    pin_go_cc=args.pin_go_cc,
                    base_env=os.environ,
                )
            except ToolchainCheckError as error:
                for line in toolchain_diagnostics(
                    error, path=current_path, run=run_captured, is_file=os.path.isfile
                ):
                    print(line)
                return 1
        print(f"Windows C toolchain self-check passed with {gcc}")
        return 0

    program_files = os.environ.get("ProgramFiles(x86)")
    comspec = os.environ.get("ComSpec")
    github_env = os.environ.get("GITHUB_ENV")
    if not program_files or not comspec or not github_env:
        raise RuntimeError(
            "ProgramFiles(x86), ComSpec, and GITHUB_ENV must be set on the runner"
        )

    before = dict(os.environ)
    vcvarsall = find_vcvarsall(Path(program_files))
    after = capture_developer_environment(vcvarsall, args.arch, comspec=Path(comspec))
    after, clang_candidates, selected_clang = prefer_newest_clang_cl(after, args.arch)
    clang_override = selected_clang_cl_executable(selected_clang)
    if clang_override is not None:
        after["ISO_CLANG_CL"] = clang_override
    stl_min_clang = msvc_stl_min_clang_major(after)
    compiler, linker = require_msvc_tools(after)
    changes = changed_environment(before, after)
    append_github_environment(Path(github_env), changes)

    print(f"Configured MSVC with {vcvarsall}")
    print(f"Compiler: {compiler}")
    print(f"Linker: {linker}")
    for directory, version in clang_candidates:
        ver_str = ".".join(map(str, version)) if version is not None else "unknown"
        print(f"clang-cl candidate: {directory} ({ver_str})")
    if selected_clang is not None:
        sel_dir, sel_ver = selected_clang
        print(f"Selected clang-cl: {sel_dir} ({'.'.join(map(str, sel_ver))})")
        if stl_min_clang is not None and sel_ver[0] < stl_min_clang:
            print(
                f"WARNING: Selected clang-cl {sel_ver[0]} is older than MSVC STL "
                f"minimum Clang {stl_min_clang}"
            )
    if stl_min_clang is not None:
        print(f"MSVC STL minimum Clang major: {stl_min_clang}")
    print(f"Exported {len(changes)} changed environment variables")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
