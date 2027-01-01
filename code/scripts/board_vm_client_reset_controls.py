"""Retain independently built source-bound RESET client negative controls."""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
import types
from collections.abc import Callable, Mapping
from datetime import UTC, datetime
from pathlib import Path

SCRIPT_PATH = Path(__file__).resolve()
REPOSITORY_ROOT = next(
    (parent for parent in SCRIPT_PATH.parents if (parent / ".git").exists()),
    None,
)
if REPOSITORY_ROOT is None:
    raise RuntimeError("cannot locate repository root from RESET control script")
CODE_ROOT = REPOSITORY_ROOT / "code"
RUST_SOURCE = CODE_ROOT / "packages/rust"
TOOLS_CANDIDATES = [
    parent / ".coding-adventures-tools"
    for parent in REPOSITORY_ROOT.parents
    if (parent / ".coding-adventures-tools").is_dir()
]
TOOLS_ROOT = TOOLS_CANDIDATES[-1] if TOOLS_CANDIDATES else REPOSITORY_ROOT.parent / ".coding-adventures-tools"
RECEIPT_ROOT = Path(
    os.environ.get(
        "BOARD_VM_CLIENT_RESET_RECEIPT_DIR",
        str(TOOLS_ROOT / "receipts/board-vm-client-reset-controls"),
    )
)
RESPONSE_EXCHANGE_FIXTURE = "code/fixtures/board-vm/protocol/v1/response-exchanges.tsv"
EXTERNAL_COMPILE_INPUTS = (RESPONSE_EXCHANGE_FIXTURE,)
CONTROLLER_READSET = (
    "code/scripts/board_vm_client_reset_controls.py",
    "code/scripts/board_vm_client_reset_metadata.py",
)
METADATA_MODULE_PATH = CONTROLLER_READSET[1]
# Lock the selected Cargo package identities and their real workspace
# directories. The IR and protocol evidence tests add three local crates.
LOCAL_CLOSURE = {
    "board-vm-client": ("0.1.0", "board-vm-client"),
    "board-vm-device": ("0.1.0", "board-vm-device"),
    "board-vm-host": ("0.1.0", "board-vm-host"),
    "board-vm-ir": ("0.1.0", "board-vm-ir"),
    "board-vm-link-faults": ("0.1.0", "board-vm-link-faults"),
    "board-vm-loopback": ("0.1.0", "board-vm-loopback"),
    "board-vm-protocol": ("0.1.0", "board-vm-protocol"),
    "board-vm-runtime": ("0.1.0", "board-vm-runtime"),
    "coding_adventures_sha256": ("0.1.0", "sha256"),
    "coding_adventures_test_bootstrap": ("0.5.2", "test-bootstrap"),
    "coding_adventures_zeroize": ("0.1.1", "zeroize"),
}
TESTS = (
    "reset_vm_emits_the_literal_empty_request_and_accepts_only_empty_ack",
    "reset_vm_rejects_nonempty_ack_and_uses_next_request_id_after_refusal",
    "reset_vm_keeps_wrong_envelopes_as_typed_refusals",
    "reset_vm_returns_correlated_cleanup_error_and_can_retry",
    "reset_vm_cleans_up_device_runtime_even_when_a_close_fails",
    "reset_vm_surfaces_an_abandoned_socket_and_a_retry_succeeds",
)
MUTANTS = (
    {
        "name": "nonempty_ack_acceptance",
        "test": "reset_vm_rejects_nonempty_ack_and_uses_next_request_id_after_refusal",
        "assertion": "a nonempty RESET_VM ACK must be refused",
        "left": "left: Ok(())",
        "right": "right: Err(Protocol(PayloadLengthMismatch))",
        "anchor": b"        let payload =\n            self.exchange_checked(written.request_id, written.len, MessageType::RESET_VM)?;\n        if !payload.is_empty() {\n            return Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch));",
        "replacement": b"        let payload =\n            self.exchange_checked(written.request_id, written.len, MessageType::RESET_VM)?;\n        if payload.is_empty() {\n            return Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch));",
    },
    {
        "name": "correlated_error_success",
        "test": "reset_vm_returns_correlated_cleanup_error_and_can_retry",
        "assertion": "a correlated cleanup ERROR must remain a board error",
        "left": "left: Ok(())",
        "right": 'right: Err(Board(BoardError { code: 7, request_id: 1, program_id: 42, bytecode_offset: 4294967295, message: "close failed" }))',
        "anchor": b"return Err(ClientError::Board(error.into()));",
        "replacement": b"return Ok(&[]);",
    },
)
TOOL_PATHS: dict[str, dict[str, str]] = {}
TOOLCHAIN_SYSROOT = Path()
CONTROLLED_PATH_COMPONENTS: list[str] = []
PLATFORM_SETTINGS: dict[str, str] = {}
run_command = None
GIT_EXECUTABLE: str | None = None
GIT_TOOL_METADATA: dict[str, str] = {}
SUPERVISOR_SHA256 = ""
METADATA_MODULE = None
SOURCE_COMMIT = ""


# Where rustc's MSVC discovery looks, pinned to the stock Windows layout.
#
#   variable            required value (case-insensitive)
#   ------------------  ---------------------------------
#   ProgramFiles        <SystemDrive>\Program Files
#   ProgramFiles(x86)   <SystemDrive>\Program Files (x86)
#   ProgramW6432        <SystemDrive>\Program Files
#   ProgramData         <SystemDrive>\ProgramData
#
# Pinning (rather than "any existing directory") matters because discovery
# *executes* %ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe
# and derives LIB from the trees these name. An exact drive-rooted path also
# rules out UNC shares (\\host\share), traversal and relative values.
WINDOWS_MSVC_DISCOVERY_DEFAULTS = {
    "ProgramFiles": "Program Files",
    "ProgramFiles(x86)": "Program Files (x86)",
    "ProgramW6432": "Program Files",
    "ProgramData": "ProgramData",
}
WINDOWS_MSVC_DISCOVERY_KEYS = (*WINDOWS_MSVC_DISCOVERY_DEFAULTS, "SystemDrive")


def is_unredirected_directory(value: str) -> bool:
    """True when ``value`` is a directory reached without a junction or symlink.

    ``isdir`` alone follows reparse points, and ``C:\\ProgramData`` is
    world-creatable by default, so we also require the fully resolved path to
    be the same path (ignoring case, as Windows does).
    """
    return os.path.isdir(value) and os.path.realpath(value).casefold() == value.casefold()


def windows_msvc_discovery_settings(
    environ: Mapping[str, str],
    system_root: str,
    is_directory: Callable[[str], bool] = is_unredirected_directory,
) -> dict[str, str]:
    """Return the minimal Windows variables rustc needs to locate the MSVC SDK.

    rustc links with rust-lld, but lld-link still needs LIB to name the MSVC and
    Windows SDK import-library directories (kernel32.lib, ws2_32.lib, ...). On a
    machine whose shell ran vcvars, LIB is already set and is forwarded as-is,
    so this returns nothing. On a plain GitHub Windows runner LIB is unset and
    rustc derives it itself through the cc/find-msvc-tools search: the Visual
    Studio setup COM configuration (under ProgramData), vswhere.exe under
    ProgramFiles(x86), and the SDK registry keys. That search silently fails
    when the child environment lacks those location variables, which surfaced
    as "could not open 'kernel32.lib'".

    Pass ``os.environ`` itself, not ``dict(os.environ)``: on Windows its keys
    are stored upper-cased and only its own lookups are case-insensitive, so a
    plain dict copy would miss "ProgramFiles" and forward nothing.

    SystemDrive must be a bare drive such as ``C:`` and must be the drive of
    the already-validated SystemRoot: SystemDrive comes from the same
    environment as the variables it pins, so trusting it alone would let
    ``SystemDrive=D:`` plus ``ProgramFiles(x86)=D:\\Program Files (x86)`` move
    discovery to another drive. Without it nothing can be pinned, so nothing
    is forwarded. Every location variable that is present
    must equal its stock path on that drive and be a directory reached without
    a junction or symlink, otherwise the run is refused rather than the value
    silently dropped. Only names, never values, reach the receipts.

    Residual risk, accepted: subdirectories of ProgramData (the Visual Studio
    setup configuration under Microsoft\\VisualStudio) can be written by
    ordinary users on a shared machine. CI runners are single-tenant.
    """
    if environ.get("LIB"):
        return {}
    drive = environ.get("SystemDrive")
    if not drive:
        return {}
    if not re.fullmatch(r"[A-Za-z]:", drive):
        raise RuntimeError("Windows SystemDrive is not a drive specifier")
    if system_root[:2].casefold() != drive.casefold() or system_root[2:3] not in ("\\", "/"):
        raise RuntimeError("Windows SystemDrive is not the drive of SystemRoot")
    settings = {"SystemDrive": drive}
    for key, leaf in WINDOWS_MSVC_DISCOVERY_DEFAULTS.items():
        value = environ.get(key)
        if not value:
            continue
        if value.casefold() != f"{drive}\\{leaf}".casefold():
            raise RuntimeError(f"Windows {key} is not the stock {leaf} location on the system drive")
        if not is_directory(value):
            raise RuntimeError(f"Windows {key} is not a directory")
        settings[key] = value
    return settings


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def git_command(args: list[str], timeout: int = 30) -> bytes:
    global GIT_EXECUTABLE, GIT_TOOL_METADATA
    if GIT_EXECUTABLE is None:
        located = shutil.which("git")
        if located is None:
            raise RuntimeError("Git is required to bind RESET evidence sources to committed files")
        GIT_EXECUTABLE = str(Path(located).resolve())
        GIT_TOOL_METADATA = {"path": GIT_EXECUTABLE, "sha256": sha256(Path(GIT_EXECUTABLE).read_bytes())}
    git_path = Path(GIT_EXECUTABLE)
    env_path = [str(git_path.parent)]
    env_path.extend(path for path in ("/usr/bin", "/bin", "/usr/sbin", "/sbin") if Path(path).is_dir())
    environment = {
        "PATH": os.pathsep.join(dict.fromkeys(env_path)),
        "HOME": str(REPOSITORY_ROOT),
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_GLOBAL": os.devnull,
    }
    if os.name == "nt":
        system_root = os.environ.get("SystemRoot") or os.environ.get("WINDIR")
        if not system_root or not Path(system_root).is_absolute() or not Path(system_root).is_dir():
            raise RuntimeError("Windows Git bootstrap lacks a validated SystemRoot")
        environment["SystemRoot"] = system_root
        environment["WINDIR"] = system_root
        environment["PATH"] += os.pathsep + os.pathsep.join(str(Path(system_root) / name) for name in ("System32",))
    try:
        result = subprocess.run(
            [GIT_EXECUTABLE, *args], cwd=REPOSITORY_ROOT, capture_output=True, check=True, timeout=timeout, env=environment
        )
    except (OSError, subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
        raise RuntimeError("required committed-source Git query failed") from error
    return result.stdout


def verified_module_from_source(committed: bytes, current: bytes, source_path: Path, *, module_name: str = "warrant_negctl_verified", required_callable: str = "run_command") -> tuple[types.ModuleType, str]:
    digest = sha256(committed)
    if sha256(current) != digest:
        raise RuntimeError("RESET control supervisor differs from its committed Git blob")
    name = module_name
    module = types.ModuleType(name)
    module.__file__ = str(source_path)
    registered = name in sys.modules
    previous = sys.modules.get(name)
    sys.modules[name] = module
    try:
        # Dataclass annotations need this module while the verified bytes execute.
        exec(compile(committed, str(source_path), "exec"), module.__dict__)  # noqa: S102
    finally:
        if registered:
            sys.modules[name] = previous
        else:
            sys.modules.pop(name, None)
    if not callable(getattr(module, required_callable, None)):
        if module_name == "warrant_negctl_verified" and required_callable == "run_command":
            raise TypeError("verified RESET control supervisor does not expose run_command")
        raise TypeError(f"verified RESET source does not expose {required_callable}")
    return module, digest


def load_verified_supervisor() -> tuple[object, str]:
    """Import the process supervisor only after matching it to the committed HEAD blob."""
    global SOURCE_COMMIT
    if not SOURCE_COMMIT:
        SOURCE_COMMIT = git_command(["rev-parse", "HEAD"]).decode("ascii").strip()
    relative = "code/scripts/warrant_negctl.py"
    committed = git_command(["show", f"{SOURCE_COMMIT}:{relative}"])
    supervisor_path = REPOSITORY_ROOT / relative
    current = supervisor_path.read_bytes()
    module, digest = verified_module_from_source(committed, current, supervisor_path)
    return module.run_command, digest


def load_verified_metadata_module():
    """Load the pure metadata helper only after pinned-blob and worktree checks."""
    global SOURCE_COMMIT, METADATA_MODULE
    if not SOURCE_COMMIT:
        SOURCE_COMMIT = git_command(["rev-parse", "HEAD"]).decode("ascii").strip()
    committed = git_command(["show", f"{SOURCE_COMMIT}:{METADATA_MODULE_PATH}"])
    current_path = REPOSITORY_ROOT / METADATA_MODULE_PATH
    current = current_path.read_bytes()
    module, _digest = verified_module_from_source(
        committed, current, current_path,
        module_name="board_vm_client_reset_metadata_verified",
        required_callable="build_projection",
    )
    for required in ("file_identity", "validate_file_identity", "validate_projection", "projection_sha256"):
        if not callable(getattr(module, required, None)):
            raise TypeError(f"verified RESET metadata module does not expose {required}")
    METADATA_MODULE = module
    return module


def committed_file_identity(relative: str) -> dict:
    """Bind the pure identity record to the pinned Git tree mode and blob."""
    if not SOURCE_COMMIT:
        raise RuntimeError("RESET source commit was not pinned before identity verification")
    entries = git_command(["ls-tree", "-z", SOURCE_COMMIT, "--", relative]).split(b"\0")
    entries = [entry for entry in entries if entry]
    if len(entries) != 1:
        raise RuntimeError(f"expected one committed file identity: {relative}")
    metadata, separator, path = entries[0].partition(b"\t")
    fields = metadata.split()
    if not separator or path.decode("utf-8", errors="strict") != relative or len(fields) != 3 or fields[1] != b"blob":
        raise RuntimeError(f"committed source identity is malformed: {relative}")
    mode, oid = fields[0].decode("ascii"), fields[2].decode("ascii")
    content = committed_file_bytes(relative)
    record = load_verified_metadata_module().file_identity(relative, mode, content)
    record = load_verified_metadata_module().validate_file_identity(
        record, expected_path=relative, expected_mode=mode, content=content
    )
    if record["git_blob_oid"] != oid:
        raise RuntimeError(f"Git blob identity differs from committed tree: {relative}")
    return record


def committed_file_bytes(relative: str) -> bytes:
    if not SOURCE_COMMIT:
        raise RuntimeError("RESET source commit was not pinned before source verification")
    committed = git_command(["show", f"{SOURCE_COMMIT}:{relative}"])
    current_path = REPOSITORY_ROOT / relative
    if current_path.read_bytes() != committed:
        raise RuntimeError(f"selected source file differs from its committed Git blob: {relative}")
    return committed


def committed_package_files(package_name: str) -> list[dict[str, str]]:
    relative_root = f"code/packages/rust/{package_name}"
    if not SOURCE_COMMIT:
        raise RuntimeError("RESET source commit was not pinned before package enumeration")
    tree = git_command(["ls-tree", "-rz", SOURCE_COMMIT, "--", relative_root])
    files: list[dict[str, str]] = []
    for entry in tree.split(b"\0"):
        if not entry:
            continue
        metadata, separator, path = entry.partition(b"\t")
        fields = metadata.split()
        if not separator or len(fields) != 3 or fields[1] != b"blob" or fields[0] not in {b"100644", b"100755"}:
            raise RuntimeError(f"selected package contains a non-regular Git tree entry: {package_name}")
        files.append({
            "path": path.decode("utf-8", errors="strict"),
            "mode": fields[0].decode("ascii"),
            "git_blob_oid": fields[2].decode("ascii"),
        })
    files.sort(key=lambda item: item["path"])
    if not files or not any(item["path"] == relative_root + "/Cargo.toml" for item in files):
        raise RuntimeError(f"committed selected package files are missing: {package_name}")
    try:
        git_command(["diff", "--quiet", SOURCE_COMMIT, "--", relative_root])
    except RuntimeError:
        raise RuntimeError(f"selected source package differs from its committed HEAD tree: {package_name}")
    return files


def copy_committed_package(package_name: str, destination: Path) -> list[dict[str, str]]:
    relative_root = f"code/packages/rust/{package_name}"
    prefix = relative_root + "/"
    copied: list[dict[str, str]] = []
    for committed_file in committed_package_files(package_name):
        relative = committed_file["path"]
        if not relative.startswith(prefix):
            raise RuntimeError("Git returned a selected package path outside its package root")
        package_relative = Path(relative[len(prefix):])
        target = destination / package_relative
        target.parent.mkdir(parents=True, exist_ok=True)
        committed_bytes = git_command(["cat-file", "blob", committed_file["git_blob_oid"]])
        source_path = f"{relative_root}/{package_relative.as_posix()}"
        identity = load_verified_metadata_module().file_identity(source_path, committed_file["mode"], committed_bytes)
        if identity["git_blob_oid"] != committed_file["git_blob_oid"]:
            raise RuntimeError(f"copied package blob identity differs from Git tree: {source_path}")
        target.write_bytes(committed_bytes)
        target.chmod(0o755 if committed_file["mode"] == "100755" else 0o644)
        copied.append({
            "path": package_relative.as_posix(),
            "mode": committed_file["mode"],
            "git_blob_oid": identity["git_blob_oid"],
            "sha256": identity["sha256"],
        })
    actual = sorted(path.relative_to(destination).as_posix() for path in destination.rglob("*") if path.is_file())
    expected = sorted(item["path"] for item in copied)
    if actual != expected:
        raise RuntimeError(f"copied package membership differs from committed Git files: {package_name}")
    return copied


def tree_digest(root: Path) -> str:
    digest = hashlib.sha256()
    for path in sorted(p for p in root.rglob("*") if p.is_file()):
        relative = path.relative_to(root).as_posix().encode("utf-8")
        data = path.read_bytes()
        digest.update(len(relative).to_bytes(8, "big"))
        digest.update(relative)
        digest.update(len(data).to_bytes(8, "big"))
        digest.update(data)
    return digest.hexdigest()


def effective_environment(receipt: Path, environment: dict[str, str] | None = None) -> dict[str, object]:
    """Record only validated settings from the explicit controlled child environment."""
    env = {} if environment is None else environment
    expected = {"PATH", "RUSTC", "CARGO_NET_OFFLINE", "CARGO_HOME", "HOME", "TMPDIR"}
    expected |= {"CARGO_TARGET_DIR"} if "CARGO_TARGET_DIR" in env else set()
    expected |= {"TEMP", "TMP", "USERPROFILE", "WINDIR"} if os.name == "nt" else set()
    expected |= set(PLATFORM_SETTINGS)
    if set(env) != expected:
        raise RuntimeError("RESET child environment differs from the explicit allowlist")
    if env["CARGO_NET_OFFLINE"] != "true":
        raise RuntimeError("RESET control commands require CARGO_NET_OFFLINE=true")
    if env["RUSTC"] != TOOL_PATHS["rustc"]["path"]:
        raise RuntimeError("RESET child RUSTC differs from the resolved installed toolchain")
    if env["PATH"].split(os.pathsep) != CONTROLLED_PATH_COMPONENTS:
        raise RuntimeError("RESET child PATH differs from the constructed tool/linker path")
    result: dict[str, object] = {
        "CARGO_NET_OFFLINE": "true",
        "RUSTC": env["RUSTC"],
        "PATH_components": CONTROLLED_PATH_COMPONENTS,
        "platform_settings": sorted(PLATFORM_SETTINGS),
    }
    for key in ("CARGO_HOME", "CARGO_TARGET_DIR", "HOME", "TMPDIR"):
        target = env.get(key)
        if target is None:
            continue
        target_path = Path(target).resolve()
        try:
            relative = target_path.relative_to(receipt.resolve())
        except ValueError as error:
            raise RuntimeError(f"RESET control {key} must be under the retained receipt") from error
        result[key] = relative.as_posix()
    if os.name == "nt":
        for key in ("TEMP", "TMP", "USERPROFILE"):
            target_path = Path(env[key]).resolve()
            try:
                result[key] = target_path.relative_to(receipt.resolve()).as_posix()
            except ValueError as error:
                raise RuntimeError(f"RESET control {key} must be under the retained receipt") from error
    for key in PLATFORM_SETTINGS:
        value = env[key]
        # Platform path lists are intentionally not retained verbatim. Their
        # names and path counts document use without serializing SDK values.
        result.setdefault("platform_path_counts", {})[key] = len(value.split(os.pathsep)) if value else 0
    return result


def sanitize_legacy_command_record(record: dict, receipt: Path) -> dict:
    """Drop old ambient environment snapshots without echoing their values."""
    sanitized = dict(record)
    old_environment = sanitized.pop("environment", {})
    sanitized.pop("environment_sha256", None)
    safe_settings = {"CARGO_NET_OFFLINE": "true"} if old_environment.get("CARGO_NET_OFFLINE") == "true" else {}
    sanitized["effective_environment"] = safe_settings
    sanitized["qualification_status"] = "SUPERSEDED_BY_PRIVACY_REMEDIATION"
    sanitized.pop("environment_capture", None)
    return sanitized


def tool_paths_metadata() -> dict[str, dict[str, str]]:
    global TOOLCHAIN_SYSROOT, CONTROLLED_PATH_COMPONENTS, PLATFORM_SETTINGS
    rustc_shim = shutil.which("rustc")
    if rustc_shim is None:
        raise RuntimeError("required Rust tool is unavailable: rustc")
    if not Path(rustc_shim).is_absolute():
        raise RuntimeError("Rust toolchain shim resolution did not return an absolute path")
    discovery_path = list(dict.fromkeys([
        str(Path(rustc_shim).absolute().parent),
        *[path for path in ("/usr/bin", "/bin", "/usr/sbin", "/sbin") if Path(path).is_dir()],
    ]))
    discovery_environment = {"PATH": os.pathsep.join(discovery_path)}
    if os.name == "nt":
        system_root = os.environ.get("SystemRoot") or os.environ.get("WINDIR")
        if not system_root or not Path(system_root).is_absolute() or not Path(system_root).is_dir():
            raise RuntimeError("Windows toolchain bootstrap lacks a validated SystemRoot")
        discovery_environment["SystemRoot"] = system_root
        discovery_environment["WINDIR"] = system_root
    for key in ("HOME", "USERPROFILE", "RUSTUP_HOME"):
        value = os.environ.get(key)
        if value:
            if not Path(value).is_absolute() or not Path(value).is_dir():
                raise RuntimeError(f"configured Rust tool bootstrap directory is unavailable: {key}")
            discovery_environment[key] = value
    try:
        resolved = subprocess.run(
            [rustc_shim, "--print", "sysroot"], capture_output=True, text=True,
            check=True, cwd=RUST_SOURCE, env=discovery_environment, timeout=30,
        )
    except (OSError, subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
        raise RuntimeError("could not resolve the installed Rust toolchain sysroot") from error
    raw_sysroot = Path(resolved.stdout.strip())
    if not raw_sysroot.is_absolute():
        raise RuntimeError("installed rustc returned a nonabsolute sysroot path")
    sysroot = raw_sysroot.resolve()
    tool_bin = sysroot / "bin"
    suffix = ".exe" if os.name == "nt" else ""
    cargo = tool_bin / f"cargo{suffix}"
    rustc = tool_bin / f"rustc{suffix}"
    if not sysroot.is_absolute() or not cargo.is_file() or not rustc.is_file():
        raise RuntimeError("installed Rust sysroot does not contain absolute executable Cargo and rustc paths")
    try:
        version = subprocess.run(
            [str(rustc), "-vV"], capture_output=True, text=True,
            check=True, cwd=RUST_SOURCE, env=discovery_environment, timeout=30,
        )
    except (OSError, subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
        raise RuntimeError("could not identify the installed Rust toolchain host") from error
    host_match = re.search(r"(?m)^host: ([A-Za-z0-9_+.-]+)$", version.stdout)
    if host_match is None:
        raise RuntimeError("installed rustc -vV output lacks a valid host triple")
    host = host_match.group(1)
    if os.name == "nt":
        linker = sysroot / "lib" / "rustlib" / host / "bin" / "rust-lld.exe"
        if not linker.is_file():
            linker = tool_bin / "rust-lld.exe"
        if not linker.is_file():
            raise RuntimeError("installed Rust sysroot lacks its host-specific rust-lld executable")
        linker_kind = "rust-lld"
    else:
        linker_name = "cc"
        found_linker = shutil.which(linker_name)
        if found_linker is None:
            raise RuntimeError("the host C linker required by rustc is unavailable")
        linker = Path(found_linker).resolve()
        linker_kind = linker_name

    components = [str(tool_bin.resolve()), str(linker.parent.resolve())]
    platform_settings: dict[str, str] = {}
    if os.name == "nt":
        system_root = os.environ.get("SystemRoot") or os.environ.get("WINDIR")
        if not system_root or not Path(system_root).is_absolute() or not Path(system_root).is_dir():
            raise RuntimeError("Windows command environment lacks a validated SystemRoot")
        system_paths = [Path(system_root), Path(system_root) / "System32"]
        components.extend(str(path.resolve()) for path in system_paths if path.is_dir())
        for key in ("LIB", "INCLUDE", "LIBPATH"):
            value = os.environ.get(key)
            if value:
                parts = value.split(os.pathsep)
                if not all(part and Path(part).is_absolute() and Path(part).is_dir() for part in parts):
                    raise RuntimeError(f"Windows {key} contains a non-directory path")
                platform_settings[key] = value
        platform_settings.update(windows_msvc_discovery_settings(os.environ, str(Path(system_root).resolve())))
        platform_settings["SystemRoot"] = str(Path(system_root).resolve())
    else:
        components.extend(path for path in ("/usr/bin", "/bin", "/usr/sbin", "/sbin") if Path(path).is_dir())
        if sys.platform == "darwin":
            for key in ("SDKROOT", "DEVELOPER_DIR"):
                value = os.environ.get(key)
                if value:
                    if not Path(value).is_absolute() or not Path(value).is_dir():
                        raise RuntimeError(f"macOS {key} is not a directory")
                    platform_settings[key] = value
    CONTROLLED_PATH_COMPONENTS = list(dict.fromkeys(components))
    TOOLCHAIN_SYSROOT = sysroot
    PLATFORM_SETTINGS = platform_settings
    result: dict[str, dict[str, str]] = {}
    for name, path in (("cargo", cargo), ("rustc", rustc), ("linker", linker)):
        result[name] = {"path": str(path), "sha256": sha256(path.read_bytes())}
    result["sysroot"] = {"path": str(sysroot), "host": host}
    result["linker"]["kind"] = linker_kind
    return result


def save_result(receipt: Path, name: str, argv: list[str], result: tuple[int, str, str, str | None, bool], child_environment: dict[str, str]) -> dict:
    status, stdout, stderr, launch_error, timed_out = result
    command_dir = receipt / "commands" / name
    command_dir.mkdir(mode=0o700, parents=True, exist_ok=True)
    command_dir.chmod(0o700)
    stdout_bytes = stdout.encode("utf-8", errors="replace")
    stderr_bytes = stderr.encode("utf-8", errors="replace")
    (command_dir / "stdout.bin").write_bytes(stdout_bytes)
    (command_dir / "stderr.bin").write_bytes(stderr_bytes)
    record = {
        "argv": argv,
        "cwd": str(Path.cwd().resolve()),
        "effective_environment": effective_environment(receipt, child_environment),
        "environment_capture": "strict controlled child environment; ambient PATH/RUSTFLAGS/wrappers/loaders omitted; Cargo paths are receipt-relative",
        "tool_paths": TOOL_PATHS,
        "status": status,
        "timed_out": timed_out,
        "launch_error": launch_error,
        "stdout_sha256": sha256(stdout_bytes),
        "stderr_sha256": sha256(stderr_bytes),
    }
    (command_dir / "command.json").write_text(json.dumps(record, indent=2, sort_keys=True) + "\n")
    return record


def controlled_child_environment(receipt: Path, target_dir: str | None = None) -> tuple[Path, dict[str, str]]:
    command_cwd = receipt / "command-cwd"
    cargo_home = receipt / "cargo-home"
    home = receipt / "home"
    temp_dir = receipt / "tmp"
    for directory in (command_cwd, cargo_home, home, temp_dir):
        directory.mkdir(mode=0o700, parents=True, exist_ok=True)
        directory.chmod(0o700)
    child_environment = {
        "PATH": os.pathsep.join(CONTROLLED_PATH_COMPONENTS),
        "RUSTC": TOOL_PATHS["rustc"]["path"],
        "CARGO_NET_OFFLINE": "true",
        "CARGO_HOME": str(cargo_home),
        "HOME": str(home),
        "TMPDIR": str(temp_dir),
    }
    if os.name == "nt":
        child_environment["TEMP"] = str(temp_dir)
        child_environment["TMP"] = str(temp_dir)
        child_environment["USERPROFILE"] = str(home)
        if "SystemRoot" not in PLATFORM_SETTINGS:
            raise RuntimeError("Windows command environment lacks a validated SystemRoot")
        child_environment["WINDIR"] = PLATFORM_SETTINGS["SystemRoot"]
    if target_dir is not None:
        child_environment["CARGO_TARGET_DIR"] = target_dir
    child_environment.update(PLATFORM_SETTINGS)
    effective_environment(receipt, child_environment)
    return command_cwd, child_environment


def execute(receipt: Path, name: str, argv: list[str], env_updates: dict[str, str] | None = None, timeout: int = 240) -> tuple[dict, str, str]:
    if not callable(run_command):
        raise TypeError("verified RESET process supervisor has not been loaded")
    updates = env_updates or {}
    if set(updates) - {"CARGO_NET_OFFLINE", "CARGO_TARGET_DIR"}:
        raise RuntimeError("RESET control command requested an unapproved environment setting")
    if updates.get("CARGO_NET_OFFLINE", "true") != "true":
        raise RuntimeError("RESET control commands require CARGO_NET_OFFLINE=true")
    target = updates.get("CARGO_TARGET_DIR")
    command_cwd, child_environment = controlled_child_environment(receipt, target)
    previous_environment = os.environ.copy()
    previous_cwd = Path.cwd()
    try:
        os.chdir(command_cwd)
        os.environ.clear()
        os.environ.update(child_environment)
        result = run_command(argv, timeout=timeout)
        record = save_result(receipt, name, argv, result, child_environment)
        return record, result[1], result[2]
    finally:
        os.chdir(previous_cwd)
        os.environ.clear()
        os.environ.update(previous_environment)


def package_closure(metadata: dict) -> tuple[list[tuple[str, str]], list[tuple[str, str, str | None]]]:
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    roots = [
        package_id
        for package_id, package in packages.items()
        if package["name"] == "board-vm-client" and package.get("source") is None
    ]
    if len(roots) != 1:
        raise RuntimeError(f"expected one workspace board-vm-client root, found {roots}")
    seen: set[str] = set()
    pending = roots[:]
    while pending:
        package_id = pending.pop()
        if package_id in seen:
            continue
        seen.add(package_id)
        node = nodes.get(package_id)
        if node is None:
            raise RuntimeError(f"resolved dependency node absent for {package_id}")
        pending.extend(dependency["pkg"] for dependency in node["deps"])
    local = sorted(
        (packages[package_id]["name"], packages[package_id]["version"])
        for package_id in seen
        if packages[package_id].get("source") is None
    )
    resolved = sorted(
        (packages[package_id]["name"], packages[package_id]["version"], packages[package_id].get("source"))
        for package_id in seen
    )
    return local, resolved


def _dependency_tables(package_doc: dict) -> list[tuple[str, str | None, dict]]:
    tables: list[tuple[str, str | None, dict]] = []
    for kind, key in (("normal", "dependencies"), ("dev", "dev-dependencies"), ("build", "build-dependencies")):
        for alias, spec in package_doc.get(key, {}).items():
            tables.append((kind, None, {alias: spec}))
    for target, target_tables in package_doc.get("target", {}).items():
        for kind, key in (("normal", "dependencies"), ("dev", "dev-dependencies"), ("build", "build-dependencies")):
            for alias, spec in target_tables.get(key, {}).items():
                tables.append((kind, target, {alias: spec}))
    return tables


# Cargo features a selected crate may declare. The gate builds with none of
# them: the closure walk below admits no `default` key and no dependency edge
# that names a feature, and `isolated_metadata` checks that Cargo resolved none.
# Each listed feature must be a bare switch (`[]`), so that declaring it cannot
# pull in a dependency or turn on another crate's feature. Both of these change
# only how `board-vm-runtime` is compiled for a particular chip.
ALLOWED_DECLARED_FEATURES: dict[str, tuple[str, ...]] = {
    "board-vm-runtime": ("hot-path-in-ram", "meter-in-memory"),
}


def declared_unselected_features(
    package_name: str,
    package_doc: dict,
    allowed: dict[str, tuple[str, ...]] = ALLOWED_DECLARED_FEATURES,
) -> list[str]:
    """Return the feature names a selected manifest declares, or refuse it.

    | manifest declares                    | result  |
    |--------------------------------------|---------|
    | no features                          | []      |
    | a listed name with value `[]`        | [name]  |
    | a name not listed for this package   | refused |
    | a listed name with a non-empty value | refused |
    | `default`, whatever its value        | refused |
    """
    declared = package_doc.get("features", {})
    if not isinstance(declared, dict):
        raise TypeError("selected RESET manifest features must be a table")
    for name, value in declared.items():
        if name == "default":
            raise RuntimeError(f"bounded RESET gate refuses default features in {package_name}")
        if name not in allowed.get(package_name, ()):
            raise RuntimeError(f"bounded RESET gate refuses the unlisted feature {package_name}/{name}")
        if value != []:
            raise RuntimeError(f"bounded RESET gate refuses a non-empty feature {package_name}/{name}")
    return sorted(declared)


def declared_unselected_feature_receipt() -> dict[str, list[str]]:
    """Name what each selected crate declares and the gate leaves unselected."""
    receipt = {}
    for name, (_, directory) in sorted(LOCAL_CLOSURE.items()):
        manifest = committed_file_bytes(f"code/packages/rust/{directory}/Cargo.toml")
        declared = declared_unselected_features(name, tomllib.loads(manifest.decode("utf-8")))
        if declared:
            receipt[name] = declared
    return receipt


def selected_manifest_projection(
    allowed_features: dict[str, tuple[str, ...]] = ALLOWED_DECLARED_FEATURES,
) -> tuple[str, list[tuple[str, str]], list[tuple[str, str, str | None]], list[dict], dict[str, list[str]], dict]:
    """Derive the RESET client's bounded local dependency graph from real manifests and Cargo.lock."""
    metadata = load_verified_metadata_module()
    workspace_manifest_path = "code/packages/rust/Cargo.toml"
    lock_path = "code/packages/rust/Cargo.lock"
    cargo_config_path = "code/packages/rust/.cargo/config.toml"
    workspace_identity = committed_file_identity(workspace_manifest_path)
    lock_identity = committed_file_identity(lock_path)
    cargo_config_identity = committed_file_identity(cargo_config_path)
    workspace_manifest_bytes = committed_file_bytes(workspace_manifest_path)
    lock_bytes = committed_file_bytes(lock_path)
    committed_file_bytes(cargo_config_path)
    workspace_doc = tomllib.loads(workspace_manifest_bytes.decode("utf-8"))
    resolver = workspace_doc["workspace"].get("resolver")
    if resolver not in {"1", "2", "3"}:
        raise RuntimeError("canonical Rust workspace resolver is missing or unsupported")
    lock_doc = tomllib.loads(lock_bytes.decode("utf-8"))
    lock_entries: dict[tuple[str, str, str | None], dict] = {}
    for package in lock_doc.get("package", []):
        identity = (package["name"], package["version"], package.get("source"))
        if identity in lock_entries:
            raise RuntimeError("canonical Cargo.lock contains a duplicate package identity")
        lock_entries[identity] = package

    root_manifest = RUST_SOURCE / "board-vm-client/Cargo.toml"
    root_manifest_path = "code/packages/rust/board-vm-client/Cargo.toml"
    committed_file_identity(root_manifest_path)
    root_bytes = committed_file_bytes(root_manifest_path)
    root_doc = tomllib.loads(root_bytes.decode("utf-8"))
    if root_doc["package"]["name"] != "board-vm-client":
        raise RuntimeError("selected RESET package manifest has an unexpected package identity")
    pending = [root_manifest]
    visited: dict[str, tuple[Path, dict, bytes]] = {}
    visited_identities: dict[str, dict] = {}
    edges: list[dict] = []
    while pending:
        manifest = pending.pop()
        relative_manifest = manifest.relative_to(REPOSITORY_ROOT).as_posix()
        manifest_identity = committed_file_identity(relative_manifest)
        manifest_bytes = committed_file_bytes(relative_manifest)
        package_doc = tomllib.loads(manifest_bytes.decode("utf-8"))
        package_name = package_doc["package"]["name"]
        package_version = package_doc["package"]["version"]
        if package_name in visited:
            previous_manifest, previous_doc, _ = visited[package_name]
            if previous_manifest.resolve() != manifest.resolve() or previous_doc["package"]["version"] != package_version:
                raise RuntimeError("selected path graph has an ambiguous package identity")
            continue
        visited[package_name] = (manifest, package_doc, manifest_bytes)
        visited_identities[package_name] = manifest_identity
        declared_unselected_features(package_name, package_doc, allowed_features)
        for kind, target, table in _dependency_tables(package_doc):
            alias, spec = next(iter(table.items()))
            if isinstance(spec, str):
                raise TypeError("bounded RESET gate requires path dependency specifications to be tables")
            if spec.get("workspace"):
                raise RuntimeError("bounded RESET gate does not admit workspace-inherited dependency declarations")
            relative_path = spec.get("path")
            if not relative_path:
                raise RuntimeError("bounded RESET gate encountered a dependency without a local path")
            dependency_manifest = (manifest.parent / relative_path / "Cargo.toml").resolve()
            try:
                dependency_manifest.relative_to(RUST_SOURCE.resolve())
            except ValueError as error:
                raise RuntimeError("selected path dependency escaped the canonical Rust package tree") from error
            if not dependency_manifest.is_file():
                raise RuntimeError("selected path dependency manifest is missing")
            dependency_relative = dependency_manifest.relative_to(REPOSITORY_ROOT).as_posix()
            committed_file_identity(dependency_relative)
            dependency_bytes = committed_file_bytes(dependency_relative)
            dependency_doc = tomllib.loads(dependency_bytes.decode("utf-8"))
            dependency_name = dependency_doc["package"]["name"]
            dependency_version = dependency_doc["package"]["version"]
            if not isinstance(dependency_version, str) or not dependency_version:
                raise TypeError("path dependency package version must be a nonempty string")
            if spec.get("package", alias) != dependency_name:
                raise RuntimeError("path dependency package rename disagrees with its target manifest")
            features = sorted(spec.get("features", []))
            default_features = spec.get("default-features", True)
            optional = spec.get("optional", False)
            if features or not default_features or optional:
                raise RuntimeError("bounded RESET projection does not admit optional or explicitly featured dependencies")
            edges.append({
                "from": package_name,
                "to": dependency_name,
                "kind": kind,
                "target": target,
                "alias": alias,
                "version_requirement": spec.get("version", "*"),
                "features": features,
                "default_features": default_features,
                "optional": optional,
            })
            pending.append(dependency_manifest)

    local = sorted((name, doc["package"]["version"]) for name, (_, doc, _) in visited.items())
    expected_local = sorted((name, version) for name, (version, _) in LOCAL_CLOSURE.items())
    if local != expected_local:
        raise RuntimeError(f"canonical RESET local closure changed: {local}; expected {expected_local}")
    for name, (_, directory) in LOCAL_CLOSURE.items():
        if visited[name][0] != (RUST_SOURCE / directory / "Cargo.toml").resolve():
            raise RuntimeError(f"canonical RESET manifest path changed for {name}")
    resolved = sorted((name, version, None) for name, version in local)
    for name, version in local:
        identity = (name, version, None)
        lock_entry = lock_entries.get(identity)
        if lock_entry is None:
            raise RuntimeError("canonical Cargo.lock is missing a selected local package")
        manifest_targets = sorted(edge["to"] for edge in edges if edge["from"] == name)
        lock_targets = sorted(dependency.split()[0] for dependency in lock_entry.get("dependencies", []))
        if manifest_targets != lock_targets:
            raise RuntimeError(f"canonical lock edges differ from manifests for {name}")
    expected_features = {name: [] for name, _ in local}
    package_rows = [
        {
            "name": name,
            "version": version,
            "manifest_sha256": visited_identities[name]["sha256"],
            "features": expected_features[name],
        }
        for name, version in local
    ]
    ordered_edges = sorted(edges, key=lambda edge: (edge["from"], edge["to"], edge["kind"], edge["target"] or ""))
    projection = metadata.build_projection(
        root_package=root_doc["package"]["name"],
        root_version=root_doc["package"]["version"],
        resolver=resolver,
        workspace_manifest_sha256=workspace_identity["sha256"],
        lockfile_sha256=lock_identity["sha256"],
        cargo_config_path=cargo_config_path,
        cargo_config_sha256=cargo_config_identity["sha256"],
        packages=package_rows,
        edges=ordered_edges,
        expected_packages=expected_local,
        expected_manifest_sha256={name: visited_identities[name]["sha256"] for name, _version in expected_local},
        expected_cargo_config_path=cargo_config_path,
    )
    return resolver, local, resolved, projection["edges"], expected_features, projection


def record_selected_projection_receipt(receipt_data: dict, projection: dict) -> None:
    """Append the stable canonical projection fields to the existing receipt."""
    receipt_data["canonical_selected_projection"] = projection
    receipt_data["canonical_selected_projection_sha256"] = load_verified_metadata_module().projection_sha256(projection)


def validate_cargo_config_context(cwd: Path, manifest_dir: Path, approved_config: Path, cargo_home: Path, home: Path) -> list[str]:
    """Reject any Cargo config source except the explicitly hashed workspace file."""
    approved = approved_config.resolve()
    discovered: set[Path] = set()
    for start in (cwd.resolve(), manifest_dir.resolve()):
        for directory in (start, *start.parents):
            for relative in (Path(".cargo/config"), Path(".cargo/config.toml")):
                candidate = directory / relative
                if candidate.is_file():
                    resolved = candidate.resolve()
                    if resolved != approved:
                        raise RuntimeError("unapproved Cargo ancestor configuration is present")
                    discovered.add(resolved)
    for directory in (cargo_home.resolve(), home.resolve() / ".cargo"):
        for name in ("config", "config.toml"):
            candidate = directory / name
            if candidate.exists():
                raise RuntimeError("unapproved Cargo home configuration is present")
    if discovered != {approved}:
        raise RuntimeError("approved Cargo config is not discoverable from the selected workspace")
    return [str(path) for path in sorted(discovered)]


def filtered_lockfile(lock_bytes: bytes, resolved_graph: list[tuple[str, str, str | None]]) -> bytes:
    text = lock_bytes.decode("utf-8")
    markers = list(re.finditer(r"(?m)^\[\[package\]\]\s*$", text))
    if not markers:
        raise RuntimeError("canonical Cargo.lock has no package records")
    keep = set(resolved_graph)
    selected: list[str] = []
    for index, marker in enumerate(markers):
        end = markers[index + 1].start() if index + 1 < len(markers) else len(text)
        block = text[marker.start():end].strip() + "\n"
        parsed = tomllib.loads(block)["package"][0]
        identity = (parsed["name"], parsed["version"], parsed.get("source"))
        if identity in keep:
            selected.append(block)
    found = set()
    for block in selected:
        parsed = tomllib.loads(block)["package"][0]
        found.add((parsed["name"], parsed["version"], parsed.get("source")))
    if found != keep:
        raise RuntimeError(f"filtered lock graph differs: found {sorted(found)}, expected {sorted(keep)}")
    header = text[:markers[0].start()].strip()
    return (header + "\n\n" + "\n".join(selected)).encode("utf-8")


def write_reduced_workspace(root: Path, source_variant: str, canonical_resolver: str, canonical_resolved: list[tuple[str, str, str | None]], expected_local: list[tuple[str, str]], expected_edges: list[dict], expected_features: dict[str, list[str]], mutant: dict | None) -> dict:
    rust = root / "code/packages/rust"
    rust.mkdir(parents=True)
    copied_packages = []
    for package_name, version in expected_local:
        directory = LOCAL_CLOSURE[package_name][1]
        destination = rust / directory
        files = copy_committed_package(directory, destination)
        copied_packages.append({
            "name": package_name,
            "version": version,
            "committed_files": files,
            "manifest_membership_sha256": sha256(json.dumps([item["path"] for item in files], sort_keys=True).encode()),
            "source_tree_sha256": tree_digest(destination),
        })
    retained_external_inputs = []
    for relative in EXTERNAL_COMPILE_INPUTS:
        content = committed_file_bytes(relative)
        destination = root / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(content)
        git_blob = hashlib.sha1(b"blob " + str(len(content)).encode("ascii") + b"\0" + content).hexdigest()
        retained_external_inputs.append({
            "path": relative,
            "git_blob_oid": git_blob,
            "sha256": sha256(content),
            "bytes": len(content),
        })
    canonical_lock_bytes = committed_file_bytes("code/packages/rust/Cargo.lock")
    reduced_lock = filtered_lockfile(canonical_lock_bytes, canonical_resolved)
    (rust / "Cargo.lock").write_bytes(reduced_lock)
    config_destination = rust / ".cargo/config.toml"
    config_destination.parent.mkdir(parents=True, exist_ok=True)
    config_bytes = committed_file_bytes("code/packages/rust/.cargo/config.toml")
    (config_destination).write_bytes(config_bytes)
    members = sorted(LOCAL_CLOSURE[name][1] for name, _ in expected_local)
    canonical_manifest_bytes = committed_file_bytes("code/packages/rust/Cargo.toml")
    workspace_manifest = canonical_manifest_bytes.decode("utf-8")
    member_blocks = list(re.finditer(r"(?ms)^members\s*=\s*\[.*?^\]", workspace_manifest))
    if len(member_blocks) != 1:
        raise RuntimeError(f"expected one canonical workspace members list; found {len(member_blocks)}")
    reduced_members = (
        "members = [\n"
        + "".join(f"    {json.dumps(name)},\n" for name in members)
        + "]"
    )
    match = member_blocks[0]
    workspace_manifest = workspace_manifest[:match.start()] + reduced_members + workspace_manifest[match.end():]
    (rust / "Cargo.toml").write_text(workspace_manifest)
    if mutant is not None:
        subject = rust / "board-vm-client/src/lib.rs"
        source = subject.read_bytes()
        count = source.count(mutant["anchor"])
        if count != 1:
            raise RuntimeError(f"{source_variant}: mutation anchor count {count}, expected 1")
        subject.write_bytes(source.replace(mutant["anchor"], mutant["replacement"], 1))
    for package in copied_packages:
        package_root = rust / LOCAL_CLOSURE[package["name"]][1]
        package["retained_files"] = [
            {"path": item["path"], "sha256": sha256((package_root / item["path"]).read_bytes())}
            for item in package["committed_files"]
        ]
    return {
        "source_variant": source_variant,
        "rust_root": str(rust),
        "resolver": canonical_resolver,
        "members": members,
        "canonical_resolved_graph": canonical_resolved,
        "canonical_manifest_edges": expected_edges,
        "canonical_package_features": expected_features,
        "canonical_workspace_manifest_sha256": sha256(canonical_manifest_bytes),
        "package_source_trees": copied_packages,
        "retained_external_inputs": retained_external_inputs,
        "canonical_cargo_lock_sha256": sha256(canonical_lock_bytes),
        "canonical_cargo_config_sha256": sha256(committed_file_bytes("code/packages/rust/.cargo/config.toml")),
        "copied_cargo_config_sha256": sha256(config_destination.read_bytes()),
        "cargo_config_path": str(config_destination),
        "reduced_locked_graph_sha256": sha256(reduced_lock),
        "workspace_manifest_sha256": sha256((rust / "Cargo.toml").read_bytes()),
        "workspace_tree_sha256": tree_digest(root / "code"),
        "subject_sha256": sha256((rust / "board-vm-client/src/lib.rs").read_bytes()),
    }


def validate_variant_source_delta(baseline: dict, variant: dict, mutant: dict) -> None:
    if variant["source_variant"] != mutant["name"]:
        raise RuntimeError("mutant label does not match its retained source variant")
    if baseline.get("retained_external_inputs") != variant.get("retained_external_inputs"):
        raise RuntimeError(f"{variant['source_variant']}: external compile input retention changed")
    baseline_packages = {item["name"]: item for item in baseline["package_source_trees"]}
    variant_packages = {item["name"]: item for item in variant["package_source_trees"]}
    if set(baseline_packages) != set(variant_packages):
        raise RuntimeError(f"{variant['source_variant']}: selected source package membership changed")
    changed_paths = []
    for package_name, baseline_package in baseline_packages.items():
        variant_package = variant_packages[package_name]
        expected_membership = [item["path"] for item in baseline_package["committed_files"]]
        if expected_membership != [item["path"] for item in variant_package["committed_files"]]:
            raise RuntimeError(f"{variant['source_variant']}: committed file membership changed for {package_name}")
        baseline_hashes = {item["path"]: item["sha256"] for item in baseline_package["retained_files"]}
        variant_hashes = {item["path"]: item["sha256"] for item in variant_package["retained_files"]}
        if set(baseline_hashes) != set(variant_hashes):
            raise RuntimeError(f"{variant['source_variant']}: retained source file membership changed for {package_name}")
        for path, digest in baseline_hashes.items():
            if variant_hashes[path] != digest:
                changed_paths.append((package_name, path))
    expected_change = ("board-vm-client", "src/lib.rs")
    if changed_paths != [expected_change]:
        raise RuntimeError(f"{variant['source_variant']}: changed source files {changed_paths}; expected only {expected_change}")
    subject_hashes = {item["path"]: item["sha256"] for item in variant_packages["board-vm-client"]["retained_files"]}
    if variant["subject_sha256"] != subject_hashes["src/lib.rs"]:
        raise RuntimeError(f"{variant['source_variant']}: mutated subject hash does not match the retained file manifest")
    baseline_subject = Path(baseline["rust_root"]) / "board-vm-client/src/lib.rs"
    variant_subject = Path(variant["rust_root"]) / "board-vm-client/src/lib.rs"
    baseline_bytes = baseline_subject.read_bytes()
    if baseline_bytes.count(mutant["anchor"]) != 1:
        raise RuntimeError(f"{variant['source_variant']}: baseline mutation anchor is not unique")
    expected_bytes = baseline_bytes.replace(mutant["anchor"], mutant["replacement"], 1)
    if variant_subject.read_bytes() != expected_bytes:
        raise RuntimeError(f"{variant['source_variant']}: retained subject does not equal the one admitted source mutation")


def isolated_metadata(receipt: Path, variant: dict, expected_local: list[tuple[str, str]], expected_resolved: list[tuple[str, str, str | None]], expected_edges: list[dict], expected_features: dict[str, list[str]]) -> None:
    manifest = Path(variant["rust_root"]) / "Cargo.toml"
    config = Path(variant["cargo_config_path"])
    if sha256(config.read_bytes()) != variant["canonical_cargo_config_sha256"]:
        raise RuntimeError("copied Cargo config differs from the canonical selected config")
    config_scan = validate_cargo_config_context(
        receipt / "command-cwd", manifest.parent, config, receipt / "cargo-home", receipt / "home"
    )
    host = TOOL_PATHS["sysroot"]["host"]
    argv = [TOOL_PATHS["cargo"]["path"], "--config", str(config), "metadata", "--locked", "--offline", "--filter-platform", host, "--manifest-path", str(manifest), "--format-version", "1"]
    record, stdout, stderr = execute(receipt, variant["source_variant"] + "-metadata", argv, {"CARGO_NET_OFFLINE": "true"})
    if record["status"] != 0:
        raise RuntimeError(f"isolated locked metadata failed for {variant['source_variant']}: {stderr[-4000:]}")
    metadata = json.loads(stdout)
    actual_local, actual_resolved = package_closure(metadata)
    if actual_local != expected_local or actual_resolved != expected_resolved:
        raise RuntimeError(
            f"isolated dependency closure differs for {variant['source_variant']}: "
            f"local={actual_local}, graph={actual_resolved}; expected {expected_local}, {expected_resolved}"
        )
    package_by_id = {package["id"]: package for package in metadata["packages"]}
    subject_packages = [
        package for package in metadata["packages"]
        if package["name"] == "board-vm-client" and package["version"] == "0.1.0" and package.get("source") is None
    ]
    if len(subject_packages) != 1:
        raise RuntimeError("isolated metadata lacks one selected board-vm-client package ID")
    variant["subject_package_id"] = subject_packages[0]["id"]
    expected_source = str((Path(variant["rust_root"]) / "board-vm-client/src/lib.rs").resolve())
    subject_targets = [target for target in subject_packages[0].get("targets", []) if target.get("name") == "board_vm_client"]
    if len(subject_targets) != 1:
        raise RuntimeError("isolated metadata lacks one board-vm-client library target")
    subject_target = subject_targets[0]
    variant["subject_test_target"] = {
        "src_path": subject_target.get("src_path"),
        "kind": subject_target.get("kind"),
        "crate_types": subject_target.get("crate_types"),
        "test": subject_target.get("test"),
    }
    if (
        subject_target.get("src_path") != expected_source
        or subject_target.get("kind") != ["lib"]
        or subject_target.get("crate_types") != ["lib"]
        or not subject_target.get("test")
    ):
        raise RuntimeError("isolated metadata target differs from the selected test library source")
    node_by_id = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    actual_edges = []
    resolved_edges = []
    actual_features = {}
    for name, version in expected_local:
        package_ids = [
            package_id for package_id, package in package_by_id.items()
            if package["name"] == name and package["version"] == version and package.get("source") is None
        ]
        if len(package_ids) != 1:
            raise RuntimeError(f"isolated metadata package identity is ambiguous for {name}")
        package_id = package_ids[0]
        node = node_by_id[package_id]
        actual_features[name] = sorted(node.get("features", []))
        for dependency in node["deps"]:
            resolved_edges.append({"from": name, "to": package_by_id[dependency["pkg"]]["name"]})
        package = package_by_id[package_id]
        for dependency in package.get("dependencies", []):
            actual_edges.append({
                "from": name,
                "to": dependency["name"],
                "kind": dependency["kind"] or "normal",
                "target": dependency["target"],
                "alias": dependency["rename"] or dependency["name"],
                "version_requirement": dependency["req"],
                "features": sorted(dependency["features"]),
                "default_features": dependency["uses_default_features"],
                "optional": dependency["optional"],
            })
    edge_key = lambda edge: (edge["from"], edge["to"], edge["kind"], edge["target"] or "", edge["alias"])
    expected_sorted = sorted(expected_edges, key=edge_key)
    actual_sorted = sorted(actual_edges, key=edge_key)
    if actual_sorted != expected_sorted:
        raise RuntimeError("isolated metadata dependency declarations differ from the canonical manifests")
    expected_active_edges = sorted((edge["from"], edge["to"]) for edge in expected_edges)
    actual_active_edges = sorted((edge["from"], edge["to"]) for edge in resolved_edges)
    if actual_active_edges != expected_active_edges:
        raise RuntimeError("isolated Cargo resolved edges differ from the selected manifest graph")
    if actual_features != expected_features:
        raise RuntimeError(f"isolated metadata feature selection differs: {actual_features} != {expected_features}")
    variant["isolated_local_closure"] = actual_local
    variant["isolated_resolved_graph"] = actual_resolved
    variant["isolated_metadata_edges"] = actual_edges
    variant["isolated_resolved_edges"] = resolved_edges
    variant["isolated_metadata_features"] = actual_features
    variant["locked_metadata_sha256"] = record["stdout_sha256"]
    variant["cargo_config_discovery"] = config_scan


def rust_test_outcomes(output: str) -> dict[str, str]:
    matches = re.findall(r"^test (tests::[A-Za-z0-9_]+) \.\.\. (ok|FAILED|ignored)$", output, re.MULTILINE)
    outcomes: dict[str, str] = {}
    for test, outcome in matches:
        if test in outcomes:
            raise RuntimeError(f"duplicate libtest outcome for {test}")
        outcomes[test] = outcome
    return outcomes


def compile_binary(receipt: Path, variant: dict, target: Path) -> tuple[Path, dict]:
    if target.exists() and any(target.iterdir()):
        raise RuntimeError(f"target was not initially empty: {target}")
    target.mkdir(parents=True, exist_ok=True)
    manifest = Path(variant["rust_root"]) / "Cargo.toml"
    config = Path(variant["cargo_config_path"])
    if sha256(config.read_bytes()) != variant["canonical_cargo_config_sha256"]:
        raise RuntimeError("copied Cargo config changed after metadata verification")
    variant["cargo_config_discovery_before_compile"] = validate_cargo_config_context(
        receipt / "command-cwd", manifest.parent, config, receipt / "cargo-home", receipt / "home"
    )
    argv = [
        TOOL_PATHS["cargo"]["path"], "--config", variant["cargo_config_path"], "test", "--locked", "--offline", "--target", TOOL_PATHS["sysroot"]["host"], "--manifest-path", str(manifest),
        "--target-dir", str(target), "-p", "board-vm-client", "--lib", "--no-run", "--message-format=json",
    ]
    record, stdout, stderr = execute(
        receipt,
        variant["source_variant"] + "-compile",
        argv,
        {"CARGO_NET_OFFLINE": "true", "CARGO_TARGET_DIR": str(target)},
    )
    if record["status"] != 0 or record["timed_out"] or record["launch_error"]:
        raise RuntimeError(f"isolated locked compile failed for {variant['source_variant']}: {stderr[-10000:]}\n{stdout[-4000:]}")
    artifact_paths = []
    for line in stdout.splitlines():
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if message.get("reason") == "compiler-artifact" and message.get("package_id") == variant["subject_package_id"]:
            target_data = message.get("target", {})
            profile = message.get("profile", {})
            if target_data.get("name") == "board_vm_client":
                if (
                    target_data.get("src_path") != variant["subject_test_target"]["src_path"]
                    or target_data.get("kind") != variant["subject_test_target"]["kind"]
                    or target_data.get("crate_types") != variant["subject_test_target"]["crate_types"]
                    or target_data.get("test") != variant["subject_test_target"]["test"]
                    or not profile.get("test")
                    or not message.get("executable")
                ):
                    raise RuntimeError("Cargo artifact did not match the selected test library target")
                artifact_paths.append(Path(message["executable"]))
    if len(artifact_paths) != 1 or not artifact_paths[0].is_file():
        raise RuntimeError(f"expected one Rust test executable, found {artifact_paths}")
    binary = artifact_paths[0]
    try:
        binary.resolve().relative_to((target / TOOL_PATHS["sysroot"]["host"]).resolve())
    except ValueError as error:
        raise RuntimeError("Cargo test executable escaped its initially empty host target directory") from error
    variant["source_sha256_preexec"] = sha256((Path(variant["rust_root"]) / "board-vm-client/src/lib.rs").read_bytes())
    variant["binary_path"] = str(binary)
    variant["binary_sha256_preexec"] = sha256(binary.read_bytes())
    variant["target_dir"] = str(target)
    variant["target_initially_empty"] = True
    variant["compile_status"] = record["status"]
    return binary, record


def execute_binary(receipt: Path, variant: dict, binary: Path, mutant: dict | None) -> bool:
    args = ["--nocapture"]
    label = variant["source_variant"] + "-baseline-tests"
    if mutant is not None:
        args = ["--exact", f"tests::{mutant['test']}", "--nocapture"]
        label = variant["source_variant"] + "-mutant-test"
    argv = [str(binary), *args]
    record, stdout, stderr = execute(
        receipt,
        label,
        argv,
        {"CARGO_NET_OFFLINE": "true", "CARGO_TARGET_DIR": variant["target_dir"]},
        timeout=90,
    )
    output = stdout + "\n" + stderr
    outcomes = rust_test_outcomes(output)
    if mutant is None:
        expected = {f"tests::{name}": "ok" for name in TESTS}
        good = (
            record["status"] == 0
            and not record["timed_out"]
            and not record["launch_error"]
            and all(outcomes.get(test) == outcome for test, outcome in expected.items())
            and "test result: ok." in output
        )
    else:
        selected = f"tests::{mutant['test']}"
        good = (
            record["status"] == 101
            and not record["timed_out"]
            and not record["launch_error"]
            and outcomes == {selected: "FAILED"}
            and mutant["assertion"] in output
            and mutant["left"] in output
            and mutant["right"] in output
        )
    variant["execution"] = {
        "command_record": str(receipt / "commands" / label / "command.json"),
        "outcomes": outcomes,
        "expected_assertion": mutant["assertion"] if mutant else None,
        "typed_expected_observed_present": good if mutant else None,
        "qualified": good,
    }
    return good


def main() -> int:
    global TOOL_PATHS, run_command, SUPERVISOR_SHA256, SOURCE_COMMIT
    SOURCE_COMMIT = git_command(["rev-parse", "HEAD"]).decode("ascii").strip()
    run_command, SUPERVISOR_SHA256 = load_verified_supervisor()
    for source_path in CONTROLLER_READSET:
        committed_file_bytes(source_path)
    load_verified_metadata_module()
    TOOL_PATHS = tool_paths_metadata()
    source_revision = SOURCE_COMMIT
    invocation_cwd = Path.cwd().resolve()
    timestamp = datetime.now(UTC).strftime("%Y%m%dT%H%M%SZ")
    receipt = RECEIPT_ROOT / f"{timestamp}-{os.getpid()}"
    receipt.mkdir(mode=0o700, parents=True, exist_ok=False)
    receipt.chmod(0o700)
    (receipt / "cargo-home").mkdir(mode=0o700)
    (receipt / "sources").mkdir()
    (receipt / "targets").mkdir()
    receipt_data: dict = {
        "format": "board-vm-client-reset-controls-v4",
        "started_utc": timestamp,
        "controller_sha256": sha256(Path(__file__).read_bytes()),
        "supervisor_sha256": SUPERVISOR_SHA256,
        "source_revision": source_revision,
        "git_tool": GIT_TOOL_METADATA,
        "tool_paths": TOOL_PATHS,
        "build_context_policy": {
            "cwd": "receipt-owned command-cwd, outside each source workspace",
            "cargo_config": "canonical code/packages/rust/.cargo/config.toml copied, SHA256-bound, and passed with --config",
            "environment": "explicit allowlist only; excludes inherited flags, wrappers, loader injection, secrets, and PATH",
            "path_components": CONTROLLED_PATH_COMPONENTS,
            "platform_settings": sorted(PLATFORM_SETTINGS),
        },
        "invocation_cwd": str(invocation_cwd),
        "receipt_directory": str(receipt),
        "qualification": False,
        "variants": [],
    }
    (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
    try:
        receipt_data["tool_versions"] = {}
        for tool_name, tool_args in (("cargo", ["--version"]), ("rustc", ["-Vv"])):
            version_record, version_stdout, _version_stderr = execute(
                receipt,
                tool_name + "-version",
                [TOOL_PATHS[tool_name]["path"], *tool_args],
                {"CARGO_NET_OFFLINE": "true"},
            )
            if version_record["status"] != 0:
                raise RuntimeError(f"could not record {tool_name} version")
            receipt_data["tool_versions"][tool_name] = version_stdout.strip()
        resolver, expected_local, expected_resolved, expected_edges, expected_features, projection = selected_manifest_projection()
        (receipt / "canonical-Cargo.lock").write_bytes(committed_file_bytes("code/packages/rust/Cargo.lock"))
        (receipt / "canonical-Cargo.toml").write_bytes(committed_file_bytes("code/packages/rust/Cargo.toml"))
        record_selected_projection_receipt(receipt_data, projection)
        receipt_data["declared_unselected_features"] = declared_unselected_feature_receipt()
        receipt_data["canonical_resolver"] = resolver
        receipt_data["expected_local_closure"] = expected_local
        receipt_data["expected_resolved_graph"] = expected_resolved
        variants: list[tuple[dict, dict | None]] = []
        variants.append((write_reduced_workspace(receipt / "sources/baseline", "baseline", resolver, expected_resolved, expected_local, expected_edges, expected_features, None), None))
        for mutant in MUTANTS:
            variants.append((write_reduced_workspace(receipt / f"sources/{mutant['name']}", mutant["name"], resolver, expected_resolved, expected_local, expected_edges, expected_features, mutant), mutant))
        baseline_source = variants[0][0]
        for variant, mutant in variants[1:]:
            validate_variant_source_delta(baseline_source, variant, mutant)
        overall = True
        for variant, mutant in variants:
            receipt_data["variants"].append(variant)
            (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
            isolated_metadata(receipt, variant, expected_local, expected_resolved, expected_edges, expected_features)
            target = receipt / "targets" / variant["source_variant"]
            binary, _compile_record = compile_binary(receipt, variant, target)
            # Compilation must not rewrite source; the copied lockfile and source hashes are retained.
            retained_workspace = Path(variant["rust_root"]).parents[1]
            if tree_digest(retained_workspace) != variant["workspace_tree_sha256"]:
                raise RuntimeError(f"retained source workspace changed during compilation: {variant['source_variant']}")
            source_hash_after_compile = sha256((Path(variant["rust_root"]) / "board-vm-client/src/lib.rs").read_bytes())
            if source_hash_after_compile != variant["subject_sha256"]:
                raise RuntimeError(f"source changed during isolated compilation: {variant['source_variant']}")
            passed = execute_binary(receipt, variant, binary, mutant)
            variant["qualified"] = passed
            overall = overall and passed
            (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
        receipt_data["qualification"] = overall
        receipt_data["finished_utc"] = datetime.now(UTC).isoformat()
        (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
        print(f"receipt: {receipt}")
        print(f"qualification: {'PASS' if overall else 'FAIL'}")
        for variant in receipt_data["variants"]:
            print(
                f"{variant['source_variant']}: source={variant.get('source_sha256_preexec', variant['subject_sha256'])} "
                f"binary={variant.get('binary_sha256_preexec', 'not-built')} "
                f"target_initially_empty={variant.get('target_initially_empty', False)} "
                f"qualified={variant.get('qualified', False)}"
            )
        return 0 if overall else 1
    # Any operational failure must leave a durable failure receipt for review.
    except Exception as error:  # noqa: BLE001
        receipt_data["error"] = repr(error)
        receipt_data["finished_utc"] = datetime.now(UTC).isoformat()
        (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
        print(f"receipt: {receipt}", file=sys.stderr)
        print(f"reset controls failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
