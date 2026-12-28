"""Filesystem and argument adapter for the NN59 pure lifecycle."""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import stat
import sys
from pathlib import Path

from .lifecycle import (
    DEFAULT_VM_OPERATIONS,
    MAX_BUNDLE,
    MAX_CHECKPOINT,
    MAX_INPUT,
    ContractError,
    RunInputs,
    TrainingRun,
    VmOperations,
    infer,
)

REPO_ROOT = Path(__file__).resolve().parents[6]
DATASET_PATH = REPO_ROOT / "code/datasets/scalar-threshold-v1/rows.jsonl"
CONFIG_PATH = REPO_ROOT / "code/programs/python/scalar-affine-vm-experiment/run-config.json"
GRAPH_PATH = REPO_ROOT / "code/programs/python/scalar-affine-vm-experiment/graph.json"
_DIR_FD_OPERATIONS = {
    "open": os.open,
    "stat": os.stat,
    "link": os.link,
    "unlink": os.unlink,
    "mkdir": os.mkdir,
}


def _require_directory_relative_operations(*required: str) -> None:
    """Reject hosts without pinned no-follow directory operations before I/O.

    Keep the original function objects for capability detection. Tests and
    callers may wrap an operation to inject a fault after this check; a wrapped
    operation must not make a supported host look unsupported.
    """
    directory_flag = getattr(os, "O_DIRECTORY", None)
    nofollow_flag = getattr(os, "O_NOFOLLOW", None)
    supported = getattr(os, "supports_dir_fd", ())
    if (
        not isinstance(directory_flag, int)
        or not isinstance(nofollow_flag, int)
        or any(name not in _DIR_FD_OPERATIONS for name in required)
        or any(_DIR_FD_OPERATIONS[name] not in supported for name in required)
    ):
        raise ContractError("unsupported pinned directory-relative filesystem operations")


def _require_atomic_publisher() -> None:
    _require_directory_relative_operations("open", "stat", "link", "unlink", "mkdir")


def _open_directory(path: Path) -> int:
    """Pin every ancestor; never follow a symlink while walking the scope.

    Directory-relative operations survive parent renames. They do not exclude
    another process with the same authority: output directories are invocation
    controlled 0700 namespaces, not a claim of OS confinement.
    """
    _require_directory_relative_operations("open")
    path = path.absolute()
    descriptor = os.open(path.anchor, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        for component in path.parts[1:]:
            if component in {".", ".."}:
                raise ContractError("directory traversal is outside selected scope")
            child = os.open(component, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=descriptor)
            previous, descriptor = descriptor, child
            os.close(previous)
        return descriptor
    except BaseException:
        os.close(descriptor)
        raise


def _read_at(directory_fd: int, name: str, limit: int) -> bytes:
    _require_directory_relative_operations("open", "stat")
    if not name or "/" in name or "\\" in name or name in {".", ".."}:
        raise ContractError("artifact name is not one exact path component")
    before = os.stat(name, dir_fd=directory_fd, follow_symlinks=False)
    if not stat.S_ISREG(before.st_mode):
        raise ContractError("input must be a regular file, not a symlink or special file")
    if before.st_size > limit:
        raise ContractError(f"input exceeds {limit} byte limit")
    fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW, dir_fd=directory_fd)
    try:
        opened = os.fstat(fd)
        if not stat.S_ISREG(opened.st_mode) or (before.st_dev, before.st_ino) != (opened.st_dev, opened.st_ino):
            raise ContractError("input entry changed during bounded open")
        with os.fdopen(fd, "rb", closefd=False) as stream:
            data = stream.read(limit + 1)
    finally:
        os.close(fd)
    if len(data) > limit or len(data) != before.st_size:
        raise ContractError("input changed or exceeded its size bound while reading")
    return data


class _ReadScope:
    """One read-only binding to exact filenames, with no widening/list method.

    The native descriptor stays inside this application adapter. Pure lifecycle
    functions receive only the resulting bytes. Generation/independent analyzer
    support for this bridge remains an explicit gap in the capability manifest.
    """

    def __init__(self, root: Path, names: dict[str, int]) -> None:
        self._limits = dict(names)
        self._fd = _open_directory(root)

    def read(self, name: str) -> bytes:
        if name not in self._limits:
            raise ContractError("read target is outside this exact binding")
        return _read_at(self._fd, name, self._limits[name])

    def close(self) -> None:
        os.close(self._fd)


def _read_bounded(path: Path, limit: int) -> bytes:
    scope = _ReadScope(path.parent, {path.name: limit})
    try:
        return scope.read(path.name)
    finally:
        scope.close()


def _write_all(fd: int, data: bytes) -> None:
    offset = 0
    while offset < len(data):
        written = os.write(fd, data[offset:])
        if type(written) is not int or written <= 0:
            raise OSError("short write made no progress")
        offset += written


def _write_exclusive_at(directory_fd: int, name: str, data: bytes) -> None:
    if name not in {
        "dataset.jsonl",
        "run-config.json",
        "graph.json",
        "resume-checkpoint.json",
        "instruction-trace.json",
        "vm-state.json",
        "inventory.json",
        "inference-input.json",
        "inference-output.json",
    }:
        raise ContractError("output name is outside the NN59 payload allowlist")
    fd = os.open(
        name,
        os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW,
        0o600,
        dir_fd=directory_fd,
    )
    try:
        _write_all(fd, data)
    finally:
        os.close(fd)


def _stage_name(data: bytes) -> str:
    return f".nn59-private-stage-{hashlib.sha256(data).hexdigest()[:16]}.tmp"


def _same_owned_stage(directory_fd: int, name: str, device: int, inode: int) -> bool | None:
    try:
        current = os.stat(name, dir_fd=directory_fd, follow_symlinks=False)
    except FileNotFoundError:
        return None
    except OSError:
        return False
    return stat.S_ISREG(current.st_mode) and (current.st_dev, current.st_ino) == (device, inode)


def _release_owned_alias(directory_fd: int, name: str, device: int, inode: int) -> str | None:
    ownership = _same_owned_stage(directory_fd, name, device, inode)
    if ownership is None:
        return None
    if ownership is False:
        return "private stage ownership is uncertain; retained without touching a foreign entry"
    try:
        os.unlink(name, dir_fd=directory_fd)
    except OSError as exc:
        return f"private stage alias cleanup deferred: {type(exc).__name__}"
    return None


class _OwnedStage:
    """Private owner token, retaining identity across stream close.

    Exclusive creation mints this token. Release always names the private alias,
    even after linking it to the accepted inode. Python privacy is an adapter
    discipline; it is not an unforgeable type or kernel enforcement.
    """

    def __init__(self, directory_fd: int, destination: str, data: bytes) -> None:
        if destination not in {"run_receipt.json", "inference-output.json"}:
            raise ContractError("owned stage destination is outside publication allowlist")
        self._destination, self._payload = destination, data
        self._directory_fd, self._name = directory_fd, _stage_name(data)
        self._published = self._released = False
        self._fd = os.open(self._name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=directory_fd)
        try:
            identity = os.fstat(self._fd)
            self._device, self._inode = identity.st_dev, identity.st_ino
            if not stat.S_ISREG(identity.st_mode):
                raise ContractError("publisher stage is not a regular file")
        except BaseException as exc:
            try:
                os.close(self._fd)
            except OSError:
                pass
            self._fd = -1
            raise ContractError("private stage identity unavailable; possible orphan retained") from exc

    def _confirm(self) -> None:
        if _same_owned_stage(self._directory_fd, self._name, self._device, self._inode) is not True:
            raise ContractError("private stage ownership is uncertain; possible orphan retained")

    def publish(self) -> str | None:
        destination, data = self._destination, self._payload
        if self._published or self._released:
            raise ContractError("owned stage token is already consumed")
        try:
            _write_all(self._fd, data)
            closing, self._fd = self._fd, -1
            os.close(closing)
            self._confirm()
            if _read_at(self._directory_fd, self._name, len(data)) != data:
                raise ContractError("publisher stage readback differs from intended bytes")
            self._confirm()
            os.link(self._name, destination, src_dir_fd=self._directory_fd, dst_dir_fd=self._directory_fd, follow_symlinks=False)
            self._published = True
        except BaseException:
            if self._fd >= 0:
                closing, self._fd = self._fd, -1
                try:
                    os.close(closing)
                except OSError:
                    pass
            cleanup = self.release_alias()
            if cleanup:
                raise ContractError(f"publication failed before commit; {cleanup}") from None
            raise
        # Successful no-replace link is the commit point. No content operation
        # and no accepted-target unlink occurs from here onward.
        return self.release_alias()

    def release_alias(self) -> str | None:
        if self._released:
            return None
        self._released = True
        return _release_owned_alias(self._directory_fd, self._name, self._device, self._inode)


def _atomic_create_at(directory_fd: int, destination: str, data: bytes) -> str | None:
    if destination not in {"run_receipt.json", "inference-output.json"}:
        raise ContractError("atomic output name is outside the NN59 publication allowlist")
    if type(data) is not bytes or len(data) > (32768 if destination == "run_receipt.json" else 4096):
        raise ContractError("atomic output exceeds its byte limit")
    return _OwnedStage(directory_fd, destination, data).publish()


class _RunDirectory:
    """Private pinned destination, kept open across VM execution."""

    def __init__(self, path: Path, descriptor: int) -> None:
        self.path, self.descriptor = path, descriptor

    def close(self, *, committed: bool = False) -> None:
        descriptor, self.descriptor = self.descriptor, -1
        try:
            os.close(descriptor)
        except OSError:
            if committed:
                _report("NN59 committed; directory handle close diagnostic")
            else:
                raise


def _report(message: str, *, success: bool = False) -> None:
    """A broken output stream cannot roll back an accepted artifact."""
    try:
        print(message, file=sys.stdout if success else sys.stderr, flush=True)
    except (OSError, ValueError):
        pass


def _create_run_directory(run_root: Path, run_id: str) -> _RunDirectory:
    if re.fullmatch(r"[a-z0-9][a-z0-9-]{0,31}", run_id) is None:
        raise ContractError("invalid run ID")
    parent = _open_directory(run_root)
    descriptor = -1
    try:
        os.mkdir(run_id, mode=0o700, dir_fd=parent)
        descriptor = os.open(run_id, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=parent)
    finally:
        try:
            os.close(parent)
        except OSError:
            if descriptor >= 0:
                os.close(descriptor)
            raise
    return _RunDirectory(run_root / run_id, descriptor)


def _write_run(run_root: Path, run_id: str, files: dict[str, bytes], *, prepared_directory: _RunDirectory | None = None) -> Path:
    limits = dict.fromkeys(
        ("dataset.jsonl", "run-config.json", "graph.json", "vm-state.json", "inventory.json", "inference-input.json", "inference-output.json"), 4096
    )
    limits.update({"resume-checkpoint.json": 32768, "run_receipt.json": 32768, "instruction-trace.json": 8192})
    checkpoint_names = set(limits) - {"run_receipt.json", "inference-input.json", "inference-output.json"}
    if set(files) not in (checkpoint_names, set(limits)):
        raise ContractError("output must contain exactly the complete or checkpoint payload set")
    if any(name not in limits or type(data) is not bytes or len(data) > limits[name] for name, data in files.items()):
        raise ContractError("output file is outside exact names or byte limits")
    if sum(map(len, files.values())) > 102400:
        raise ContractError("complete run output exceeds 102400-byte limit")
    if re.fullmatch(r"[a-z0-9][a-z0-9-]{0,31}", run_id) is None:
        raise ContractError("invalid run ID")
    destination = prepared_directory or _create_run_directory(run_root, run_id)
    if destination.path != run_root / run_id:
        raise ContractError("prepared output directory does not match selected run ID")
    committed = False
    try:
        receipt = files.get("run_receipt.json")
        payloads = {name: data for name, data in files.items() if name != "run_receipt.json"}
        for name, data in payloads.items():
            _write_exclusive_at(destination.descriptor, name, data)
        for name, data in payloads.items():
            if _read_at(destination.descriptor, name, max(len(data), 1)) != data:
                raise ContractError(f"output readback mismatch for {name}")
        if receipt is not None:
            diagnostic = _atomic_create_at(destination.descriptor, "run_receipt.json", receipt)
            committed = True
            if diagnostic is not None:
                _report(f"NN59 committed; {diagnostic}")
    finally:
        destination.close(committed=committed)
    return destination.path


class _InputFileArgument(argparse.Action):
    """Keep each logical input bound once; argparse defaults remain None.

    Retain raw strings until selection is complete: Path("") would become the
    current directory and lose the distinction between absent and empty input.
    """

    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(namespace, self.dest) is not None:
            raise argparse.ArgumentError(self, "may be supplied only once")
        setattr(namespace, self.dest, values)


def _training_paths(args: argparse.Namespace) -> tuple[Path, Path, Path]:
    """Choose three exact files without granting their siblings or listing.

    Validate the whole selection before acquiring any input authority. Existing
    checkout callers retain their exact constants when no selectors are present.
    """
    selected = (args.dataset_file, args.config_file, args.graph_file)
    present = tuple(value is not None for value in selected)
    if any(present) and not all(present):
        raise ContractError("dataset, config and graph file selectors must be supplied together")
    if not any(present):
        return DATASET_PATH, CONFIG_PATH, GRAPH_PATH
    if any(value == "" for value in selected):
        raise ContractError("selected input paths must not be empty")
    return Path(selected[0]), Path(selected[1]), Path(selected[2])


def _train(args: argparse.Namespace, vm_operations: VmOperations = DEFAULT_VM_OPERATIONS) -> None:
    dataset_path, config_path, graph_path = _training_paths(args)
    _require_atomic_publisher()
    dataset = _read_bounded(dataset_path, MAX_INPUT)
    config = _read_bounded(config_path, MAX_INPUT)
    graph = _read_bounded(graph_path, MAX_INPUT)
    context = args.context_json.encode("utf-8")
    checkpoint = None
    if args.mode == "resume":
        if re.fullmatch(r"[a-z0-9][a-z0-9-]{0,31}", args.source_run_id) is None:
            raise ContractError("invalid source run ID")
        checkpoint_path = args.run_root / args.source_run_id / "resume-checkpoint.json"
        checkpoint = _read_bounded(checkpoint_path, MAX_CHECKPOINT)
    run = TrainingRun(
        inputs=RunInputs(
            dataset_raw=dataset,
            config_raw=config,
            graph_raw=graph,
            context_raw=context,
        ),
        checkpoint_raw=checkpoint,
        vm_operations=vm_operations,
    )
    destination = _create_run_directory(args.run_root, run.context["run_id"])
    if args.mode == "train":
        stop_at = args.checkpoint_at if args.checkpoint_at is not None else 400
    else:
        stop_at = 400
    try:
        files = run.run(stop_at=stop_at)
    except BaseException:
        destination.close()
        raise
    try:
        output_path = _write_run(args.run_root, run.context["run_id"], files, prepared_directory=destination)
    finally:
        if destination.descriptor >= 0:
            destination.close()
    destination = output_path
    _report(f"NN59 {args.mode} output: {destination}", success=True)


def _infer(args: argparse.Namespace, vm_operations: VmOperations = DEFAULT_VM_OPERATIONS) -> None:
    _require_atomic_publisher()
    bundle_root: Path = args.bundle_root
    scope = _ReadScope(bundle_root, dict.fromkeys(("graph.json", "vm-state.json", "inventory.json"), MAX_INPUT))
    try:
        bundle = {name: scope.read(name) for name in ("graph.json", "vm-state.json", "inventory.json")}
    finally:
        scope.close()
    if sum(map(len, bundle.values())) > MAX_BUNDLE:
        raise ContractError("bundle exceeds aggregate byte limit")
    input_raw = _read_bounded(args.input_file, MAX_INPUT)
    output_parent = _open_directory(args.output_root.parent)
    output_directory_fd = -1
    try:
        os.mkdir(args.output_root.name, mode=0o700, dir_fd=output_parent)
        output_directory_fd = os.open(args.output_root.name, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=output_parent)
    finally:
        try:
            os.close(output_parent)
        except OSError:
            if output_directory_fd >= 0:
                os.close(output_directory_fd)
            raise
    try:
        output = infer(bundle, input_raw, args.expected_inventory_sha256, vm_operations=vm_operations)
    except BaseException:
        os.close(output_directory_fd)
        raise
    committed = False
    try:
        diagnostic = _atomic_create_at(output_directory_fd, "inference-output.json", output)
        committed = True
        if diagnostic is not None:
            _report(f"NN59 committed; {diagnostic}")
    finally:
        try:
            os.close(output_directory_fd)
        except OSError as exc:
            if committed:
                _report(f"NN59 committed; output directory handle close diagnostic: {type(exc).__name__}")
            else:
                raise
    _report(f"NN59 infer output: {args.output_root / 'inference-output.json'}", success=True)


def main(argv: list[str] | None = None, *, vm_operations: VmOperations = DEFAULT_VM_OPERATIONS) -> int:
    parser = argparse.ArgumentParser(prog="scalar-affine-vm-experiment")
    subparsers = parser.add_subparsers(dest="mode", required=True)
    train = subparsers.add_parser("train")
    train.add_argument("--run-root", type=Path, required=True)
    train.add_argument("--context-json", required=True)
    train.add_argument("--checkpoint-at", type=int)
    resume = subparsers.add_parser("resume")
    resume.add_argument("--run-root", type=Path, required=True)
    resume.add_argument("--source-run-id", required=True)
    resume.add_argument("--context-json", required=True)
    for training_parser in (train, resume):
        for flag in ("--dataset-file", "--config-file", "--graph-file"):
            training_parser.add_argument(flag, action=_InputFileArgument)
    inference = subparsers.add_parser("infer")
    inference.add_argument("--bundle-root", type=Path, required=True)
    inference.add_argument("--input-file", type=Path, required=True)
    inference.add_argument("--output-root", type=Path, required=True)
    inference.add_argument("--expected-inventory-sha256", required=True)
    args = parser.parse_args(argv)
    try:
        if args.mode in {"train", "resume"}:
            if args.mode == "train" and args.checkpoint_at is not None and not 1 <= args.checkpoint_at < 400:
                raise ContractError("checkpoint cursor must be in [1, 399]")
            _train(args, vm_operations)
        else:
            if re.fullmatch(r"[0-9a-f]{64}", args.expected_inventory_sha256) is None:
                raise ContractError("invalid expected inventory digest")
            _infer(args, vm_operations)
    except (ContractError, OSError, ValueError) as exc:
        parser.exit(1, f"NN59 error: {exc}\n")
    return 0
