from __future__ import annotations

import sys
import tempfile
import unittest
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path
from subprocess import CompletedProcess
from typing import Any
from unittest.mock import patch

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS_DIR))

import setup_msvc_dev_cmd as msvc  # noqa: E402


class EnvironmentParsingTests(unittest.TestCase):
    def test_parses_values_with_equals_and_ignores_cmd_fluff(self) -> None:
        self.assertEqual(
            {
                "INCLUDE": r"C:\SDK\include;C:\VC\include",
                "VSCMD_ARG_TGT_ARCH": "x64",
                "VALUE": "left=right",
            },
            msvc.parse_environment(
                [
                    "not an environment line",
                    r"=C:=C:\work",
                    r"INCLUDE=C:\SDK\include;C:\VC\include",
                    "VSCMD_ARG_TGT_ARCH=x64",
                    "VALUE=left=right",
                    "bad name=value",
                ]
            ),
        )

    def test_exports_only_changes_and_deduplicates_path_variables(self) -> None:
        changes = msvc.changed_environment(
            {"Path": r"C:\Windows;C:\Tools", "UNCHANGED": "same"},
            {
                "PATH": r"C:\VC\bin;C:\Windows;c:\vc\BIN;C:\Tools",
                "UNCHANGED": "same",
                "VCINSTALLDIR": r"C:\Visual Studio\VC",
            },
        )

        self.assertEqual(
            {
                "PATH": r"C:\VC\bin;C:\Windows;C:\Tools",
                "VCINSTALLDIR": r"C:\Visual Studio\VC",
            },
            changes,
        )

    def test_builds_batch_wrapper_that_returns_after_vcvarsall(self) -> None:
        self.assertEqual(
            "@echo off\r\n"
            'call "C:\\Program Files\\Microsoft Visual Studio\\18\\VC\\vcvarsall.bat" x64\r\n'
            "if errorlevel 1 exit /b %errorlevel%\r\n"
            "set\r\n",
            msvc.developer_command_script(
                Path(r"C:\Program Files\Microsoft Visual Studio\18\VC\vcvarsall.bat"),
                "x64",
            ),
        )

    @patch("setup_msvc_dev_cmd.subprocess.run")
    def test_invokes_temporary_wrapper_without_cmd_quote_ambiguity(self, run) -> None:
        wrapper_paths: list[Path] = []

        def execute(command, **kwargs):
            wrapper_path = Path(kwargs["cwd"]) / command[-1]
            wrapper_paths.append(wrapper_path)
            self.assertEqual(
                "@echo off\r\n"
                'call "C:\\Program Files\\Microsoft Visual Studio\\18\\VC\\vcvarsall.bat" x64\r\n'
                "if errorlevel 1 exit /b %errorlevel%\r\n"
                "set\r\n",
                wrapper_path.read_bytes().decode("utf-8"),
            )
            return CompletedProcess(
                args=command, returncode=0, stdout="Path=C:\\VC\\bin\r\n", stderr=""
            )

        run.side_effect = execute

        environment = msvc.capture_developer_environment(
            Path(r"C:\Program Files\Microsoft Visual Studio\18\VC\vcvarsall.bat"),
            "x64",
            comspec=Path(r"C:\Windows\System32\cmd.exe"),
        )

        self.assertEqual({"Path": r"C:\VC\bin"}, environment)
        command = run.call_args.args[0]
        self.assertEqual(
            [
                r"C:\Windows\System32\cmd.exe",
                "/d",
                "/c",
                wrapper_paths[0].name,
            ],
            command,
        )
        self.assertFalse(wrapper_paths[0].exists())


class GitHubEnvironmentFileTests(unittest.TestCase):
    def test_writes_single_and_multiline_values(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            destination = Path(directory) / "github-env"
            msvc.append_github_environment(
                destination,
                {"PATH": r"C:\VC\bin;C:\Windows", "MULTI": "one\ntwo"},
            )

            self.assertEqual(
                "PATH=C:\\VC\\bin;C:\\Windows\n"
                "MULTI<<MSVC_ENV_1\n"
                "one\n"
                "two\n"
                "MSVC_ENV_1\n",
                destination.read_text(encoding="utf-8"),
            )

    def test_appends_one_path_entry_for_later_steps(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            destination = Path(directory) / "github-path"
            msvc.append_github_path(destination, r"C:\VS\VC\Tools\Llvm\x64\bin")
            self.assertEqual(
                "C:\\VS\\VC\\Tools\\Llvm\\x64\\bin\n",
                destination.read_text(encoding="utf-8"),
            )

    def test_rejects_multiline_path_entries(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            destination = Path(directory) / "github-path"
            with self.assertRaises(ValueError):
                msvc.append_github_path(destination, "C:\\valid\n::warning::injected")
            self.assertFalse(destination.exists())


class ClangClSelectionTests(unittest.TestCase):
    def test_selected_executable_is_absolute_and_preserves_spaces(self) -> None:
        with tempfile.TemporaryDirectory(prefix="Visual Studio LLVM ") as directory:
            selected = msvc.selected_clang_cl_executable((directory, (22, 1, 3)))
            self.assertEqual(str((Path(directory) / "clang-cl.exe").resolve()), selected)
            with tempfile.TemporaryDirectory() as output_directory:
                destination = Path(output_directory) / "github-env"
                msvc.append_github_environment(destination, {"ISO_CLANG_CL": selected})
                self.assertEqual(f"ISO_CLANG_CL={selected}\n", destination.read_text())
        self.assertIsNone(msvc.selected_clang_cl_executable(None))

    def test_parses_clang_version_output(self) -> None:
        self.assertEqual(
            (22, 1, 0),
            msvc.parse_clang_version("clang version 22.1.0\nTarget: x86_64-pc-windows-msvc"),
        )
        self.assertEqual((21, 1, 0), msvc.parse_clang_version("clang version 21.1"))
        self.assertIsNone(msvc.parse_clang_version("no version here"))

    def test_promotes_newer_vs_clang_cl_ahead_of_older_standalone_llvm(self) -> None:
        env = {
            "Path": r"C:\VC\bin;C:\Program Files\LLVM\bin;C:\VS\VC\Tools\Llvm\x64\bin;C:\Windows",
            "llvmX64": r"C:\VS\VC\Tools\Llvm\x64\bin",
        }
        versions = {
            r"C:\Program Files\LLVM\bin": (21, 1, 8),
            r"C:\VS\VC\Tools\Llvm\x64\bin": (22, 1, 0),
        }
        updated, candidates, selected = msvc.prefer_newest_clang_cl(
            env,
            "x64",
            has_clang_cl=lambda d: d in versions,
            probe_version=lambda d: versions.get(d),
        )
        self.assertEqual(
            r"C:\VC\bin;C:\VS\VC\Tools\Llvm\x64\bin;C:\Program Files\LLVM\bin;C:\Windows",
            updated["Path"],
        )
        self.assertEqual(2, len(candidates))
        self.assertEqual((r"C:\VS\VC\Tools\Llvm\x64\bin", (22, 1, 0)), selected)

    def test_keeps_path_unchanged_when_first_clang_cl_is_already_newest(self) -> None:
        env = {
            "Path": r"C:\VC\bin;C:\Program Files\LLVM\bin;C:\VS\VC\Tools\Llvm\x64\bin",
        }
        versions = {
            r"C:\Program Files\LLVM\bin": (22, 1, 0),
            r"C:\VS\VC\Tools\Llvm\x64\bin": (21, 1, 8),
        }
        updated, _, selected = msvc.prefer_newest_clang_cl(
            env,
            "x64",
            has_clang_cl=lambda d: d in versions,
            probe_version=lambda d: versions.get(d),
        )
        self.assertEqual(env["Path"], updated["Path"])
        self.assertEqual((r"C:\Program Files\LLVM\bin", (22, 1, 0)), selected)

    def test_reads_msvc_stl_min_clang_major_from_yvals_core(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            header = Path(directory) / "yvals_core.h"
            header.write_text(
                "#error STL1000: Unexpected compiler version, expected Clang 22 or newer.\n",
                encoding="utf-8",
            )
            self.assertEqual(22, msvc.msvc_stl_min_clang_major({"INCLUDE": directory}))

    def test_selects_compatible_vcvars_clang_after_swift_path_contribution(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            header = Path(directory) / "yvals_core.h"
            header.write_text(
                "#error STL1000: Unexpected compiler version, expected Clang 22 or newer.\n",
                encoding="utf-8",
            )
            vs_clang = r"C:\VS\VC\Tools\Llvm\x64\bin"
            environment = {
                "PATH": r"C:\VS\VC\bin;C:\Swift\Toolchain\usr\bin",
                "llvmX64": vs_clang,
                "INCLUDE": directory,
            }
            selected = msvc.select_compatible_vs_clang_cl(
                environment,
                "x64",
                has_clang_cl=lambda value: value == vs_clang,
                probe_version=lambda value: (22, 1, 3) if value == vs_clang else None,
            )
            self.assertEqual((vs_clang, (22, 1, 3), 22), selected)

    def test_rejects_vcvars_clang_older_than_the_active_msvc_stl(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            header = Path(directory) / "yvals_core.h"
            header.write_text(
                "#error STL1000: Unexpected compiler version, expected Clang 22 or newer.\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(RuntimeError, "older than MSVC STL minimum"):
                msvc.select_compatible_vs_clang_cl(
                    {"llvmX64": r"C:\VS\LLVM", "INCLUDE": directory},
                    "x64",
                    has_clang_cl=lambda _: True,
                    probe_version=lambda _: (21, 1, 3),
                )


class WindowsPathNormalizationTests(unittest.TestCase):
    def test_deduplicates_case_insensitively_with_trailing_slashes(self) -> None:
        raw = "C:\\Tools;C:\\Tools\\;c:\\tools;C:\\Windows\\System32\\;C:\\"
        self.assertEqual(
            "C:\\Tools;C:\\Windows\\System32\\;C:\\",
            msvc.deduplicate_path_like(raw),
        )

    def test_promotes_only_msvc_and_vs_clang_even_with_perl_and_cygwin_installed(self) -> None:
        env = {
            "VCToolsInstallDir": r"C:\VS\VC\Tools\MSVC\14.52.37025\\",
            "llvmX64": r"C:\VS\VC\Tools\Llvm\x64\bin",
            "OPAMROOT": r"C:\.opam",
        }
        # Every directory "exists" with every tool: only the two MSVC-side
        # directories may still be promoted.
        priority = msvc.collect_priority_dirs(
            env, "x64", is_msvc_dir=lambda _: True, has_clang_cl=lambda _: True
        )
        self.assertEqual(
            [
                r"C:\VS\VC\Tools\MSVC\14.52.37025\bin\HostX64\x64",
                r"C:\VS\VC\Tools\Llvm\x64\bin",
            ],
            priority,
        )

    def test_promotes_nothing_without_msvc_or_vs_clang(self) -> None:
        priority = msvc.collect_priority_dirs(
            {"OPAMROOT": r"C:\.opam"},
            "x64",
            is_msvc_dir=lambda _: False,
            has_clang_cl=lambda _: False,
        )
        self.assertEqual([], priority)

    def test_excluded_entries_are_dropped_everywhere_and_order_is_kept(self) -> None:
        normalized = msvc.normalize_windows_path(
            r"C:\a;C:\drop;C:\b;C:\A\\;C:\c",
            priority_dirs=[r"C:\c", r"C:\drop"],
            exclude=lambda entry: entry == r"C:\drop",
        )
        self.assertEqual(r"C:\c;C:\a;C:\b", normalized)

    def test_formats_posix_path_export_with_shell_quoting(self) -> None:
        exported = msvc.format_posix_path_export(
            r"C:\Program Files\MSVC\bin;C:\Windows",
            to_posix_path_list=lambda p: "/c/Program Files/MSVC/bin:/c/Windows"
            if ";" in p
            else p,
        )
        self.assertEqual(
            "export PATH='/c/Program Files/MSVC/bin:/c/Windows'",
            exported,
        )


# ── A PATH recorded from a failing full build ────────────────────────────────
#
# The Windows build step's PATH from main's cross-OS full build of 2026-12-21
# (job 156677955272, after MB09's normalization), with the four directories
# MB09 promoted put back where the runner had them: MSVC, VS LLVM and opam's
# Cygwin come from GITHUB_PATH, Strawberry's perl\bin from the machine PATH.
# The tool sets per directory are those the job's own `Get-Command -All`
# diagnostics and the runner image report.

MSVC_BIN = (
    r"C:\Program Files\Microsoft Visual Studio\18\Enterprise\VC\Tools\MSVC"
    r"\14.52.37025\bin\HostX64\x64"
)
VS_LLVM_BIN = r"C:\Program Files\Microsoft Visual Studio\18\Enterprise\VC\Tools\Llvm\x64\bin"
RUBY_PREFIX = r"C:\hostedtoolcache\windows\Ruby\3.4.12\x64"
RUBY_USR_BIN = RUBY_PREFIX + r"\msys64\usr\bin"
RUBY_UCRT64_BIN = RUBY_PREFIX + r"\msys64\ucrt64\bin"
OPAM_CYGWIN_BIN = r"C:\.opam\.cygwin\root\bin"
STRAWBERRY_PERL_BIN = r"C:\Strawberry\perl\bin"
MINGW64_BIN = r"C:\mingw64\bin"

RECORDED_FULL_BUILD_PATH = [
    r"C:\Program Files\PowerShell\7",
    r"C:\Android\android-sdk\platform-tools",
    r"C:\Android\android-sdk\cmdline-tools\22.0\bin",
    r"C:\Program Files\dotnet",
    RUBY_USR_BIN,
    RUBY_UCRT64_BIN,
    RUBY_PREFIX + r"\bin",
    OPAM_CYGWIN_BIN,
    MSVC_BIN,
    VS_LLVM_BIN,
    r"C:\hostedtoolcache\windows\opam\2.5.2\x86_64",
    r"C:/ghcup/bin",
    r"C:\hostedtoolcache\windows\Java_Temurin-Hotspot_jdk\21.0.13-100000002.0\x64\bin",
    r"C:\Users\runneradmin\AppData\Local\Programs\Swift\Toolchains\6.4.2+Asserts\usr\bin",
    r"C:\hostedtoolcache\windows\Ruby\3.3.14\x64\bin",
    "C:\\Users\\runneradmin\\AppData\\Local\\Programs\\Swift\\Runtimes\\6.4.2\\usr\\bin\\",
    r"C:\Users\runneradmin/.pub-cache/bin",
    r"D:\a\_temp\.setup-beam\elixir\bin",
    r"D:\a\_temp\.setup-beam\otp\bin",
    r"C:\hostedtoolcache\windows\node\22.23.5\x64",
    r"D:\a\coding-adventures\coding-adventures\.lua\bin",
    r"C:\hostedtoolcache\windows\uv\0.13.7\x86_64",
    r"C:\hostedtoolcache\windows\Python\3.13.17\x64\Scripts",
    r"C:\hostedtoolcache\windows\Python\3.13.17\x64",
    r"C:\Users\runneradmin\go\bin",
    r"C:\hostedtoolcache\windows\go\1.26.1\x64\bin",
    r"C:\Program Files\Microsoft Visual Studio\18\Enterprise\MSBuild\Current\bin\Roslyn",
    r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\\x64",
    "C:\\Program Files\\Microsoft Visual Studio\\18\\Enterprise\\Common7\\IDE\\",
    r"C:\vcpkg",
    r"C:\hostedtoolcache\windows\stack\3.11.1\x64",
    r"C:\cabal\bin",
    r"C:\\ghcup\bin",
    MINGW64_BIN,
    r"C:\Program Files\R\R-4.6.2\bin\x64",
    r"C:\Program Files (x86)\GitHub CLI",
    r"C:\Program Files\Git\bin",
    r"C:\hostedtoolcache\windows\go\1.26.12\x64\bin",
    r"C:\Program Files\OpenSSL\bin",
    r"C:\ProgramData\Chocolatey\bin",
    r"C:\Windows\system32",
    r"C:\Windows",
    "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\",
    r"C:\Program Files\CMake\bin",
    r"C:\Strawberry\c\bin",
    r"C:\Strawberry\perl\site\bin",
    STRAWBERRY_PERL_BIN,
    r"C:\Program Files\LLVM\bin",
    "C:\\Program Files\\nodejs\\",
    r"C:\Program Files\Git\cmd",
    r"C:\Program Files\Git\ucrt64\bin",
    r"C:\Program Files\Git\usr\bin",
    r"C:\Users\runneradmin\.cargo\bin",
    r"C:\Users\runneradmin\AppData\Local\Microsoft\WindowsApps",
]

MINGW_RUNTIME_DLLS = frozenset(
    {"libgcc_s_seh-1.dll", "libstdc++-6.dll", "libwinpthread-1.dll"}
)

# Which files each directory holds (lower-case names). Directories not listed
# hold none of the tools the contract is about.
RECORDED_FILES: dict[str, frozenset[str]] = {
    MSVC_BIN: frozenset({"cl.exe", "link.exe"}),
    VS_LLVM_BIN: frozenset({"clang.exe", "clang-cl.exe"}),
    RUBY_USR_BIN: frozenset({"sh.exe", "bash.exe", "perl.exe", "link.exe"}),
    RUBY_UCRT64_BIN: frozenset({"gcc.exe", "cc.exe", "ld.exe"}) | MINGW_RUNTIME_DLLS,
    RUBY_PREFIX + r"\bin": frozenset({"ruby.exe"}),
    r"C:\hostedtoolcache\windows\Ruby\3.3.14\x64\bin": frozenset({"ruby.exe"}),
    OPAM_CYGWIN_BIN: frozenset(
        {"sh.exe", "bash.exe", "cygwin1.dll", "x86_64-w64-mingw32-gcc.exe"}
    ),
    r"C:\Users\runneradmin\AppData\Local\Programs\Swift\Toolchains\6.4.2+Asserts\usr\bin": frozenset(
        {"clang.exe"}
    ),
    MINGW64_BIN: frozenset({"gcc.exe", "ld.exe"}) | MINGW_RUNTIME_DLLS,
    r"C:\Program Files\Git\bin": frozenset({"sh.exe", "bash.exe"}),
    r"C:\Strawberry\c\bin": frozenset({"gcc.exe", "ld.exe"}) | MINGW_RUNTIME_DLLS,
    STRAWBERRY_PERL_BIN: frozenset({"perl.exe"}) | MINGW_RUNTIME_DLLS,
    r"C:\Program Files\LLVM\bin": frozenset({"clang.exe", "clang-cl.exe"}),
    r"C:\Program Files\Git\usr\bin": frozenset({"sh.exe", "bash.exe", "perl.exe"}),
}

RECORDED_ENVIRONMENT = {
    "VCToolsInstallDir": (
        "C:\\Program Files\\Microsoft Visual Studio\\18\\Enterprise\\VC\\Tools\\MSVC\\14.52.37025\\"
    ),
    "llvmX64": VS_LLVM_BIN,
    "OPAMROOT": r"C:\.opam",
    "Path": ";".join(RECORDED_FULL_BUILD_PATH),
}


def _canonical(directory: str) -> str:
    return directory.replace("/", "\\").rstrip("\\").casefold()


_CANONICAL_FILES = {_canonical(d): files for d, files in RECORDED_FILES.items()}


def recorded_files(directory: str) -> frozenset[str]:
    return _CANONICAL_FILES.get(_canonical(directory), frozenset())


def recorded_is_file(path: str) -> bool:
    directory, _, name = path.replace("/", "\\").rpartition("\\")
    return name.casefold() in recorded_files(directory)


def first_dir_with(entries: list[str], name: str) -> str | None:
    return next((e for e in entries if name in recorded_files(e)), None)


def assert_build_path_contract(path: str) -> None:
    """The CI-windows-mixed-toolchain-path contract, on a recorded file system.

    Raises ``AssertionError`` naming the first broken rule.
    """

    entries = [entry for entry in path.split(";") if entry]
    if entries[:2] != [MSVC_BIN, VS_LLVM_BIN]:
        raise AssertionError(f"MSVC and VS LLVM must come first, got {entries[:2]}")
    for tool, expected in (
        ("cl.exe", MSVC_BIN),
        ("link.exe", MSVC_BIN),
        ("clang-cl.exe", VS_LLVM_BIN),
        ("gcc.exe", MINGW64_BIN),
        ("perl.exe", STRAWBERRY_PERL_BIN),
        ("x86_64-w64-mingw32-gcc.exe", OPAM_CYGWIN_BIN),
    ):
        found = first_dir_with(entries, tool)
        if found != expected:
            raise AssertionError(f"first {tool} is {found}, expected {expected}")
    gcc_at = entries.index(MINGW64_BIN)
    shadowing = [e for e in entries[:gcc_at] if recorded_files(e) & MINGW_RUNTIME_DLLS]
    if shadowing:
        raise AssertionError(f"MinGW runtime DLLs ahead of {MINGW64_BIN}: {shadowing}")
    devkit = [e for e in entries if _canonical(e).startswith(_canonical(RUBY_PREFIX + r"\msys64"))]
    if devkit:
        raise AssertionError(f"Ruby's MSYS2 devkit is on the build PATH: {devkit}")


def recorded_is_ruby_prefix(prefix: str) -> bool:
    return "ruby.exe" in recorded_files(prefix + r"\bin")


class RecordedFullBuildPathTests(unittest.TestCase):
    def test_normalized_recorded_path_meets_the_contract(self) -> None:
        normalized, priority, removed = msvc.build_path(
            RECORDED_ENVIRONMENT,
            "x64",
            is_msvc_dir=lambda d: d == MSVC_BIN,
            has_clang_cl=lambda d: d == VS_LLVM_BIN,
            is_ruby_prefix=recorded_is_ruby_prefix,
        )
        self.assertEqual([MSVC_BIN, VS_LLVM_BIN], priority)
        self.assertEqual([RUBY_USR_BIN, RUBY_UCRT64_BIN], removed)
        assert_build_path_contract(normalized)
        # Everything else keeps its recorded relative order.
        kept = [e for e in RECORDED_FULL_BUILD_PATH if e not in (MSVC_BIN, VS_LLVM_BIN, *removed)]
        self.assertEqual([MSVC_BIN, VS_LLVM_BIN, *kept], normalized.split(";"))

    def test_negative_control_mb09_ordering_breaks_the_contract(self) -> None:
        # MB09's normalization: MSVC > VS LLVM > Strawberry Perl > opam Cygwin
        # promoted, Ruby's devkit kept. This is the PATH that failed 42 packages.
        mb09 = msvc.normalize_windows_path(
            ";".join(RECORDED_FULL_BUILD_PATH),
            priority_dirs=[MSVC_BIN, VS_LLVM_BIN, STRAWBERRY_PERL_BIN, OPAM_CYGWIN_BIN],
        )
        with self.assertRaisesRegex(AssertionError, r"first gcc\.exe is .*ucrt64"):
            assert_build_path_contract(mb09)

    def test_negative_control_promoting_strawberry_perl_alone_breaks_the_contract(self) -> None:
        # Even with the devkit gone, Strawberry's perl\bin ahead of the MinGW
        # gcc puts a second copy of the MinGW runtime DLLs in front of it.
        promoted = msvc.normalize_windows_path(
            ";".join(RECORDED_FULL_BUILD_PATH),
            priority_dirs=[MSVC_BIN, VS_LLVM_BIN, STRAWBERRY_PERL_BIN],
            exclude=lambda e: msvc.is_ruby_devkit_dir(e, is_ruby_prefix=recorded_is_ruby_prefix),
        )
        with self.assertRaisesRegex(AssertionError, r"MinGW runtime DLLs ahead"):
            assert_build_path_contract(promoted)

    def test_negative_control_keeping_the_devkit_breaks_the_contract(self) -> None:
        # Today's priority list without the devkit exclusion: Ruby's UCRT64
        # gcc still wins, which is what re-adding it in "Restore selected Ruby"
        # did before MB09 made it fail.
        kept = msvc.normalize_windows_path(
            ";".join(RECORDED_FULL_BUILD_PATH), priority_dirs=[MSVC_BIN, VS_LLVM_BIN]
        )
        with self.assertRaisesRegex(AssertionError, r"first gcc\.exe is .*ucrt64"):
            assert_build_path_contract(kept)


class RubyDevkitDetectionTests(unittest.TestCase):
    def test_finds_the_owner_of_msys2_subsystem_bins(self) -> None:
        for entry, owner in (
            (r"C:\Ruby34-x64\msys64\ucrt64\bin", r"C:\Ruby34-x64"),
            (r"c:\ruby\MSYS64\USR\BIN\\", r"c:\ruby"),
            (r"C:/hostedtoolcache/windows/Ruby/3.4.12/x64/msys64/mingw64/bin", r"C:\hostedtoolcache\windows\Ruby\3.4.12\x64"),
        ):
            with self.subTest(entry=entry):
                self.assertEqual(owner, msvc.msys2_tree_owner(entry))

    def test_ignores_paths_that_are_not_msys2_subsystem_bins(self) -> None:
        for entry in (
            r"C:\msys64\usr\bin",  # standalone MSYS2: no owner directory
            r"C:\Ruby\msys64\usr\lib",
            r"C:\Ruby\msys64\opt\bin",
            r"C:\Ruby\bin",
            r"C:\Program Files\Git\usr\bin",
            r"C:\Program Files\Git\ucrt64\bin",
            "",
        ):
            with self.subTest(entry=entry):
                self.assertIsNone(msvc.msys2_tree_owner(entry))

    def test_requires_ruby_exe_in_the_owner(self) -> None:
        ruby = {r"C:\Ruby"}
        self.assertTrue(
            msvc.is_ruby_devkit_dir(r"C:\Ruby\msys64\ucrt64\bin", is_ruby_prefix=ruby.__contains__)
        )
        # GHCup and other tools also ship <prefix>\msys64 trees.
        self.assertFalse(
            msvc.is_ruby_devkit_dir(r"C:\ghcup\msys64\usr\bin", is_ruby_prefix=ruby.__contains__)
        )


# ── C toolchain self-check ───────────────────────────────────────────────────

EXPECTED_GCC = r"C:\mingw64\bin\gcc.exe"
GOOD_PATH = (
    f"{MSVC_BIN};{VS_LLVM_BIN};{OPAM_CYGWIN_BIN};{MINGW64_BIN};"
    r"C:\Strawberry\c\bin"
)


class FakeToolchain:
    """Answers the self-check's commands like a runner would.

    Each knob breaks one thing, the way it broke (or could break) on CI.
    """

    def __init__(
        self,
        *,
        compile_rc: int = 0,
        compile_stderr: str = "",
        probe_stdout: str = msvc.C_PROBE_OUTPUT + "\r\n",
        go_cc: str | None = None,
        race_rc: int = 0,
        race_stderr: str = "",
    ) -> None:
        self.compile_rc = compile_rc
        self.compile_stderr = compile_stderr
        self.probe_stdout = probe_stdout
        self.go_cc = go_cc
        self.race_rc = race_rc
        self.race_stderr = race_stderr
        self.calls: list[tuple[list[str], Path | None, dict[str, str] | None]] = []
        self.pinned: str | None = None
        self.race_module: dict[str, str] = {}

    def __call__(
        self,
        command: Sequence[str],
        cwd: Path | None,
        env: Mapping[str, str] | None,
    ) -> CompletedProcess[str]:
        argv = [str(a) for a in command]
        self.calls.append((argv, cwd, None if env is None else dict(env)))
        if argv[0].casefold().endswith(("gcc.exe", "gcc")) and argv[1:] == ["-v"]:
            return CompletedProcess(argv, 0, "", "gcc version 14.2.0 (fake)\n")
        if argv[0].casefold().endswith("gcc.exe"):
            return CompletedProcess(argv, self.compile_rc, "", self.compile_stderr)
        if argv[0].endswith("probe.exe"):
            return CompletedProcess(argv, 0, self.probe_stdout, "")
        if argv == ["where.exe", "gcc"]:
            return CompletedProcess(argv, 0, "C:\\mingw64\\bin\\gcc.exe\r\n", "")
        if argv[:3] == ["go", "env", "-w"]:
            self.pinned = argv[3].partition("=")[2]
            return CompletedProcess(argv, 0, "", "")
        if argv[:3] == ["go", "env", "CC"]:
            value = self.go_cc if self.go_cc is not None else (self.pinned or "gcc")
            return CompletedProcess(argv, 0, value + "\n", "")
        if argv[:2] == ["go", "test"]:
            assert cwd is not None
            self.race_module = {p.name: p.read_text(encoding="utf-8") for p in cwd.iterdir()}
            return CompletedProcess(argv, self.race_rc, "", self.race_stderr)
        raise AssertionError(f"unexpected command {argv}")


def good_is_file(path: str) -> bool:
    return path.casefold() in {
        EXPECTED_GCC.casefold(),
        r"C:\Strawberry\c\bin\gcc.exe".casefold(),
    }


class CToolchainSelfCheckTests(unittest.TestCase):
    def verify(
        self,
        fake: FakeToolchain,
        *,
        path: str = GOOD_PATH,
        is_file: Callable[[str], bool] = good_is_file,
        pin: bool = True,
    ) -> str:
        with tempfile.TemporaryDirectory() as scratch:
            return msvc.verify_c_toolchain(
                path=path,
                expected_gcc=EXPECTED_GCC,
                workdir=Path(scratch),
                run=fake,
                is_file=is_file,
                pin_go_cc=pin,
                base_env={"PATH": path, "CGO_ENABLED": "0"},
                log=lambda _line: None,
            )

    def failure(
        self, fake: FakeToolchain, **kwargs: Any
    ) -> tuple[msvc.ToolchainCheckError, list[str]]:
        with self.assertRaises(msvc.ToolchainCheckError) as caught:
            self.verify(fake, **kwargs)
        path = kwargs.get("path", GOOD_PATH)
        lines = msvc.toolchain_diagnostics(
            caught.exception, path=path, run=fake, is_file=kwargs.get("is_file", good_is_file)
        )
        return caught.exception, lines

    def assert_full_diagnostics(self, lines: list[str], path: str = GOOD_PATH) -> None:
        text = "\n".join(lines)
        self.assertTrue(lines[0].startswith("::error title=Windows C toolchain self-check::"))
        self.assertIn("--- where gcc (every gcc.exe on PATH, in order) ---", text)
        self.assertIn("$ where.exe gcc", text)
        self.assertIn("--- gcc -v ---", text)
        self.assertIn("--- go env CC CGO_ENABLED ---", text)
        entries = [e for e in path.split(";") if e]
        self.assertIn(f"--- PATH ({len(entries)} entries, in order) ---", text)
        for index, entry in enumerate(entries):
            self.assertIn(f"{index:3d} {entry}", lines)

    def test_passes_pins_go_cc_and_runs_race_with_cgo(self) -> None:
        fake = FakeToolchain()
        self.assertEqual(EXPECTED_GCC, self.verify(fake))
        self.assertEqual(EXPECTED_GCC, fake.pinned)
        compile_argv = fake.calls[0][0]
        self.assertEqual(EXPECTED_GCC, compile_argv[0])
        self.assertTrue(compile_argv[-1].endswith("probe.c"))
        race_argv, race_cwd, race_env = fake.calls[-1]
        self.assertEqual(["go", "test", "-race", "-count=1", "."], race_argv)
        assert race_cwd is not None and race_env is not None
        self.assertEqual("race", race_cwd.name)
        # CGO_ENABLED=0 in the job environment must not turn the check off.
        self.assertEqual("1", race_env["CGO_ENABLED"])
        self.assertEqual(msvc.GO_RACE_MODULE, fake.race_module)

    def test_without_pin_go_cc_must_already_resolve_to_the_verified_gcc(self) -> None:
        fake = FakeToolchain()  # Go's default CC is the bare name "gcc"
        self.assertEqual(EXPECTED_GCC, self.verify(fake, pin=False))
        self.assertIsNone(fake.pinned)

    def test_fails_when_no_gcc_is_on_path(self) -> None:
        error, lines = self.failure(FakeToolchain(), is_file=lambda _p: False)
        self.assertEqual("no gcc.exe is on the build PATH", error.check)
        self.assert_full_diagnostics(lines)
        self.assertIn("(none)", lines)

    def test_fails_when_another_gcc_comes_first(self) -> None:
        # The #22497 PATH: Ruby's UCRT64 gcc ahead of the machine MinGW.
        path = f"{MSVC_BIN};{RUBY_UCRT64_BIN};{MINGW64_BIN}"
        error, lines = self.failure(
            FakeToolchain(), path=path, is_file=recorded_is_file
        )
        self.assertIn(RUBY_UCRT64_BIN + r"\gcc.exe", error.check)
        self.assertIn(EXPECTED_GCC, error.check)
        self.assert_full_diagnostics(lines, path)
        where = lines.index("--- where gcc (every gcc.exe on PATH, in order) ---")
        self.assertEqual(
            [RUBY_UCRT64_BIN + r"\gcc.exe", MINGW64_BIN + r"\gcc.exe"],
            lines[where + 1 : where + 3],
        )

    def test_fails_loudly_on_a_compile_that_exits_1_with_empty_stderr(self) -> None:
        # Exactly the #22497 symptom: gcc exits 1 and says nothing.
        error, lines = self.failure(FakeToolchain(compile_rc=1))
        self.assertEqual("gcc could not compile and link a C probe", error.check)
        self.assert_full_diagnostics(lines)
        self.assertIn("exit code: 1", lines)
        self.assertIn("stderr: (empty)", lines)
        self.assertIn("gcc version 14.2.0 (fake)", "\n".join(lines))

    def test_fails_when_the_probe_prints_the_wrong_thing(self) -> None:
        error, lines = self.failure(FakeToolchain(probe_stdout="garbage\n"))
        self.assertEqual("the compiled C probe did not run and print its marker", error.check)
        self.assert_full_diagnostics(lines)

    def test_fails_when_go_env_cc_does_not_read_back(self) -> None:
        error, lines = self.failure(FakeToolchain(go_cc=r"C:\Other\gcc.exe"))
        self.assertIn("go env CC", error.check)
        self.assert_full_diagnostics(lines)

    def test_fails_when_the_race_build_fails(self) -> None:
        error, lines = self.failure(
            FakeToolchain(race_rc=1, race_stderr="# runtime/cgo\ncgo.exe: exit status 2\n")
        )
        self.assertEqual("go test -race could not build and run a race-enabled test", error.check)
        self.assert_full_diagnostics(lines)
        self.assertIn("  cgo.exe: exit status 2", lines)

    def test_run_captured_reports_a_missing_program_as_a_failure(self) -> None:
        result = msvc.run_captured(["definitely-not-a-real-program-4b1d"], None, None)
        self.assertEqual(127, result.returncode)
        self.assertIn("could not start", result.stderr)

    def test_probe_sources_are_what_the_checks_expect(self) -> None:
        self.assertIn(f'puts("{msvc.C_PROBE_OUTPUT}");', msvc.C_PROBE_SOURCE)
        self.assertIn("func TestCount(t *testing.T)", msvc.GO_RACE_MODULE["counter_test.go"])
        self.assertIn("go 1.21", msvc.GO_RACE_MODULE["go.mod"])


class WindowsMixedToolchainWorkflowTests(unittest.TestCase):
    def test_swift_uses_github_path_and_windows_path_is_normalized_before_builds(self) -> None:
        repository = Path(__file__).resolve().parents[3]
        workflow = (repository / ".github/workflows/ci.yml").read_text(
            encoding="utf-8"
        )
        swift_marker = "      - name: Set up Swift (Windows)\n"
        self.assertIn(swift_marker, workflow)
        swift_step = workflow.split(swift_marker, 1)[1].split("\n      - name:", 1)[0]

        # Swift must write to GITHUB_PATH rather than freezing PATH in
        # GITHUB_ENV, or later GITHUB_PATH additions (OCaml Cygwin, Ruby,
        # .NET, Android) are overwritten in subsequent steps.
        self.assertIn("$env:GITHUB_PATH", swift_step)
        self.assertNotIn('"PATH=$env:Path"', swift_step)

        repromote_marker = (
            "      - name: Re-promote the compatible Visual Studio Clang after Swift setup\n"
        )
        normalize_marker = "      - name: Normalize Windows PATH before build steps\n"
        self.assertIn(repromote_marker, workflow)
        self.assertIn(normalize_marker, workflow)

        msvc_setup = workflow.index("- name: Set up MSVC (Lua + C/C++ + Venture + LANG)")
        swift_setup = workflow.index(swift_marker)
        repromote = workflow.index(repromote_marker)
        android_setup = workflow.index("- name: Set up Android SDK")
        normalize = workflow.index(normalize_marker)
        swift_build = workflow.index("- name: Build and test affected Swift packages on Windows")
        affected_build = workflow.index("- name: Build and test affected packages")
        full_build = workflow.index("- name: Full build on main merge")

        self.assertLess(msvc_setup, swift_setup)
        self.assertLess(swift_setup, repromote)
        self.assertLess(android_setup, normalize)
        self.assertLess(normalize, swift_build)
        self.assertLess(normalize, affected_build)
        self.assertLess(normalize, full_build)

        for marker in (
            "      - name: Build and test affected packages\n",
            "      - name: Full build on main merge\n",
        ):
            step = workflow.split(marker, 1)[1].split("\n      - name:", 1)[0]
            self.assertIn(
                'eval "$(python code/scripts/setup_msvc_dev_cmd.py --arch x64 --print-posix-path)"',
                step,
            )

    def test_restore_selected_ruby_adds_only_ruby_bin(self) -> None:
        workflow = _workflow()
        step = _step(workflow, "Restore selected Ruby to Windows PATH")
        self.assertIn("Join-Path $env:RUBY_PREFIX 'bin'", step)
        self.assertIn("Add-Content -Path $env:GITHUB_PATH -Value $rubyBin", step)
        self.assertEqual(1, step.count("Add-Content -Path $env:GITHUB_PATH"))
        # Comments may name the devkit; no command may mention its compiler
        # directory, and the one GITHUB_PATH write above is Ruby's bin. (The
        # coreutils link.exe rename below names msys64\usr\bin as a file.)
        commands = [line for line in step.splitlines() if not line.strip().startswith("#")]
        self.assertFalse([line for line in commands if "ucrt64" in line])
        self.assertFalse(
            [line for line in commands if "GITHUB_PATH" in line and "msys64" in line]
        )
        # setup-ruby's own GITHUB_PATH entry still reaches pwsh steps.
        self.assertIn("link.exe.msys-coreutils", step)

    def test_c_toolchain_self_check_runs_on_the_build_path_before_every_build(self) -> None:
        workflow = _workflow()
        name = "Verify the Windows C toolchain for cgo"
        step = _step(workflow, name)
        self.assertIn("if: runner.os == 'Windows'", step)
        self.assertIn("shell: bash", step)
        self.assertIn("set -euo pipefail", step)
        self.assertIn("setup_msvc_dev_cmd.py --arch x64 --print-posix-path", step)
        self.assertIn(
            "setup_msvc_dev_cmd.py --arch x64 --verify-c-toolchain "
            "--expect-gcc 'C:\\mingw64\\bin\\gcc.exe' --pin-go-cc",
            step,
        )
        self.assertNotIn("continue-on-error", step)
        self.assertNotIn("|| true", step)
        check = workflow.index(f"- name: {name}\n")
        self.assertLess(workflow.index("- name: Normalize Windows PATH before build steps\n"), check)
        self.assertLess(workflow.index("- name: Set up Go\n"), check)
        for build in (
            "- name: Build and test affected Swift packages on Windows\n",
            "- name: Build and test affected packages\n",
            "- name: Full build on main merge\n",
        ):
            self.assertLess(check, workflow.index(build))


def _workflow() -> str:
    repository = Path(__file__).resolve().parents[3]
    return (repository / ".github/workflows/ci.yml").read_text(encoding="utf-8")


def _step(workflow: str, name: str) -> str:
    marker = f"      - name: {name}\n"
    if workflow.count(marker) != 1:
        raise AssertionError(f"expected exactly one {name!r} step")
    return marker + workflow.split(marker, 1)[1].split("\n      - name:", 1)[0]


if __name__ == "__main__":
    unittest.main()
