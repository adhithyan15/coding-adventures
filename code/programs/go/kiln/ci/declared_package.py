#!/usr/bin/env python3
"""KILN07: immutable change facts -> a disposable native Kiln package.

The separate change_shards core accepts bytes and returns values; it owns no
filesystem or process authority. This selected Go adapter binds those operations
to a trusted developer checkout. Native action isolation remains Kiln's job.
"""

import argparse
import fnmatch
import hashlib
import importlib
import importlib.machinery
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tarfile
import tempfile
import types

PACKAGE = "go/bitset"
PACKAGE_PATH = "code/packages/go/bitset"
SDK_SHA256 = "031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a"
GO_TOOLS = ["asm", "compile", "cover", "link", "vet"]
RECIPE = {
    "inputs": ["*.go", "go.mod", "required_capabilities.json"],
    "outputs": ["bitset.test"],
    "tools": ["pilot-go", "go", *GO_TOOLS],
    "build": [["pilot-go", "build"]],
    "test": [["pilot-go", "test"]],
}
MAX_FILE = 16 << 20
CAS_PACKAGE_NAME = "coding_adventures_content_addressable_storage"
CAS_SOURCE_ROOT = (Path(__file__).resolve().parents[5]
                   / "code/packages/python/content_addressable_storage/src")


# The selected domain adapter binds the generic reducer to this pilot only.
from change_shards import (  # noqa: E402
    canonical, changes_for, compact, decode, digest, file_fact, identity as identity,
    flat_name, validate_recipe, verify_files,
)
import change_shards as core  # noqa: E402


def shard_bytes(changes, note):
    return core.shard_bytes(changes, note, PACKAGE)


def replay(shards, allow_forks=False):
    return core.replay(shards, PACKAGE, allow_forks)


def render_build(recipe, names):
    return core.render_build(recipe, names, "bitset")


# Host bindings: these commands prepare a trusted developer checkout. They do
# not replace Kiln's frozen-input checks or claim hostile-host confinement.
def regular_bytes(path, limit=MAX_FILE, require_mode=None, *, dir_fd=None):
    fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW | os.O_CLOEXEC, dir_fd=dir_fd)
    with os.fdopen(fd, "rb") as stream:
        before = os.fstat(stream.fileno())
        if (not stat.S_ISREG(before.st_mode) or before.st_size > limit
                or (require_mode is not None and (before.st_mode & 0o7111 or not before.st_mode & stat.S_IRUSR))):
            raise ValueError("input must be a bounded regular file with its declared mode")
        data = stream.read(limit + 1)
        after = os.fstat(stream.fileno())
        def stable(st):
            return st.st_dev, st.st_ino, st.st_mode, st.st_size, st.st_mtime_ns, st.st_ctime_ns
        if (stable(before) != stable(after) or len(data) != before.st_size or len(data) > limit):
            raise ValueError("input changed during capture")
        return data


def capture(package, patterns):
    files = {}
    with os.scandir(package) as entries:
        for entry in entries:
            if any(fnmatch.fnmatchcase(entry.name, pattern) for pattern in patterns):
                flat_name(entry.name)
                files[entry.name] = regular_bytes(Path(package) / entry.name, require_mode=0o644)
    if len(files) > 256 or sum(map(len, files.values())) > 16 << 20:
        raise ValueError("package capture limit exceeded")
    return dict(sorted(files.items()))


def load_history(package):
    directory = package / "CHANGELOG.d"
    if not directory.exists():
        return {}
    if directory.is_symlink() or not directory.is_dir():
        raise ValueError("history is not a real directory")
    shards = {}
    for entry in directory.iterdir():
        if entry.name.startswith("kiln-"):
            if len(shards) >= 4096:
                raise ValueError("too many history entries")
            shards[entry.name] = regular_bytes(entry, 1 << 20)
    return shards


def go_environment(sdk, scratch):
    # Complete, explicit Go selection state. No caller GOFLAGS/GOEXPERIMENT,
    # workspace, user GOENV, automatic SDK download or shared build cache.
    return {
        "PATH": str(sdk / "bin"), "GOROOT": str(sdk), "GOOS": "linux", "GOARCH": "amd64",
        "GOAMD64": "v1", "CGO_ENABLED": "0", "GOWORK": "off", "GOENV": "off",
        "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOSUMDB": "off",
        "GOCACHE": str(scratch / "cache"), "GOPATH": str(scratch / "gopath"),
        "GOTELEMETRY": "off", "TMPDIR": str(scratch), "HOME": str(scratch), "LANG": "C", "LC_ALL": "C",
    }


def run_checked(argv, cwd, env, timeout=600):
    result = subprocess.run(argv, cwd=cwd, env=env, capture_output=True, timeout=timeout, check=False)
    if result.returncode:
        raise ValueError(f"preparation command failed ({result.returncode}): "
                         + result.stderr.decode("utf-8", errors="replace")[-4000:])
    return result.stdout


def json_stream(data):
    decoder, text, index = json.JSONDecoder(), data.decode(), 0
    while index < len(text):
        if text[index].isspace():
            index += 1
            continue
        value, index = decoder.raw_decode(text, index)
        yield value


def sdk_closure(sdk, frozen_package, scratch):
    data = run_checked([str(sdk / "bin/go"), "list", "-cover", "-deps", "-test", "-json", "./..."],
                       frozen_package, go_environment(sdk, scratch))
    names = {"VERSION", "go.env"}
    assembly = []
    for package in json_stream(data):
        if not package.get("Standard"):
            module = "github.com/adhithyan15/coding-adventures/code/packages/go/bitset"
            imported = package["ImportPath"].split(" [", 1)[0]
            if imported not in {module, module + ".test", module + "_test"}:
                raise ValueError("undeclared nonstandard dependency")
            continue
        directory = Path(package["Dir"]).relative_to(sdk)
        for field in ("GoFiles", "CgoFiles", "SFiles", "HFiles", "EmbedFiles", "SysoFiles"):
            for name in package.get(field, []):
                names.add((directory / name).as_posix())
                if field in {"SFiles", "HFiles"}:
                    assembly.append((directory / name, directory))
    names.update("pkg/include/" + path.name for path in (sdk / "pkg/include").iterdir())
    # Go's package file lists do not include every assembler #include: runtime
    # assembly includes runtime/cgo headers even with CGO_ENABLED=0. Follow
    # literal includes and declare their bytes too. go_asm.h is produced by
    # the compiler from already-declared source in private scratch.
    visited = set()
    while assembly:
        current, directory = assembly.pop()
        if current in visited:
            continue
        visited.add(current)
        data = regular_bytes(sdk / current)
        for header in re.findall(rb'^\s*#\s*include\s+"([^"\r\n]+)"', data, re.M):
            name = header.decode("utf-8")
            if name == "go_asm.h":
                continue
            candidates = [current.parent / name, directory / name, Path("pkg/include") / name]
            for candidate in candidates:
                full = sdk / candidate
                if full.is_file():
                    relative = full.resolve(strict=True).relative_to(sdk).as_posix()
                    names.add(relative)
                    assembly.append((Path(relative), directory))
                    break
            else:
                raise ValueError(f"unresolved SDK assembler include: {name}")
    return sorted(names)


def safe_sdk(archive, destination):
    # The exact archive is upstream authority for toolchain bytes, including
    # its source tree. Never trust a same-version host installation instead.
    if digest(regular_bytes(archive, 128 << 20)) != SDK_SHA256:
        raise ValueError("SDK archive digest mismatch")
    with tarfile.open(archive) as bundle:
        for member in bundle.getmembers():
            parts = member.name.split("/")
            if (parts[0] != "go" or ".." in parts or member.name.startswith("/")
                    or not (member.isfile() or member.isdir())):
                raise ValueError("unsupported SDK archive member")
        bundle.extractall(destination, filter="data")
    return destination / "go"


def _cas_directory(path):
    """Refuse static source aliases before the import machinery can run code."""
    try:
        if path.absolute() != path.resolve(strict=True) or not stat.S_ISDIR(path.lstat().st_mode):
            raise ValueError("selected CAS source directory is not a real unaliased directory")
    except OSError as error:
        raise ValueError("selected CAS source directory is unavailable") from error
    return path.absolute()


def _cas_source_file(origin, package_root):
    if not isinstance(origin, str):
        raise ValueError("selected CAS source has no ordinary source-file origin")
    path = Path(origin)
    try:
        path.relative_to(package_root)
        if (path.absolute() != path.resolve(strict=True) or path.suffix != ".py"
                or not stat.S_ISREG(path.lstat().st_mode)):
            raise ValueError("selected CAS source is not an owned regular Python file")
    except (OSError, ValueError) as error:
        raise ValueError("selected CAS source is outside the owned regular source package") from error
    return path


def _cas_spec(spec, name, package_root):
    if (spec is None or spec.name != name or spec.loader is None
            or not callable(getattr(spec.loader, "exec_module", None))):
        raise ValueError("selected CAS source has no supported source-module spec")
    origin = _cas_source_file(spec.origin, package_root)
    locations = spec.submodule_search_locations
    if locations is not None:
        if (origin.name != "__init__.py" or not isinstance(locations, (list, tuple))
                or list(locations) != [str(origin.parent)]):
            raise ValueError("selected CAS source has unexpected package search paths")
    return origin


def _cached_cas_sources(package_root):
    """Inspect cached metadata without invoking module-level __getattr__."""
    paths = {}
    for name, module in list(sys.modules.items()):
        if not isinstance(name, str) or not (name == CAS_PACKAGE_NAME or name.startswith(CAS_PACKAGE_NAME + ".")):
            continue
        # Cached lazy/proxy modules can execute deferred code merely when their
        # metadata is inspected. Refuse those objects without touching them.
        if type(module) is not types.ModuleType:
            raise ValueError("selected CAS source namespace has an unexpected cached entry")
        fields = vars(module)
        origin = _cas_spec(fields.get("__spec__"), name, package_root)
        if fields.get("__file__") != str(origin):
            raise ValueError("selected CAS source cache has inconsistent origins")
        locations = fields["__spec__"].submodule_search_locations
        if locations is not None and fields.get("__path__") != list(locations):
            raise ValueError("selected CAS source cache has unexpected package search paths")
        paths[name] = origin
    return paths


def cas_implementation():
    """Bind the PUBLIC brick before importing any package code.

    The component may reorganize its private modules without changing Kiln.
    A cooperative ordinary Python import runtime is assumed; this is not a
    sandbox for malicious meta_path hooks or concurrent runtime mutation.
    """
    source_root = _cas_directory(CAS_SOURCE_ROOT)
    package_root = _cas_directory(source_root / CAS_PACKAGE_NAME)
    entry = _cas_source_file(str(package_root / "__init__.py"), package_root)
    _cached_cas_sources(package_root)
    source = str(source_root)
    sys.path[:] = [source] + [value for value in sys.path if value != source]
    # PathFinder with an explicit top-level search path does not import a
    # foreign parent merely to discover its spec, unlike a dotted find_spec.
    spec = importlib.machinery.PathFinder.find_spec(CAS_PACKAGE_NAME, [source])
    if _cas_spec(spec, CAS_PACKAGE_NAME, package_root) != entry or spec.submodule_search_locations is None:
        raise ValueError("selected CAS source package entry point does not match its binding")
    try:
        from coding_adventures_content_addressable_storage import (
            BackendError, CorruptObject, FileBackend, HashAlgorithm, InvalidDigest,
            MissingObject, ObjectTooLarge, VerifiedCAS,
        )
    except ImportError as error:
        raise ValueError("selected CAS source does not provide the required public API") from error
    paths = _cached_cas_sources(package_root)
    for public in (HashAlgorithm, VerifiedCAS, FileBackend, InvalidDigest, MissingObject,
                   CorruptObject, BackendError, ObjectTooLarge):
        if getattr(public, "__module__", None) not in paths:
            raise ValueError("selected CAS source public API is defined outside the owned component")
    return sys.modules[CAS_PACKAGE_NAME], paths


def component_source_paths(package, capabilities):
    """Expand the component-owned source boundary, not a central file roster.

    All Python source is conservative input, including the unselected legacy
    facade. New helpers are discovered automatically. Symbolic source roots or
    subtrees are refused rather than silently omitted from the snapshot.
    """
    if package.is_symlink() or not package.is_dir():
        raise ValueError("CAS component source root must be a real directory")
    paths = {"required_capabilities.json": capabilities}

    def failed_walk(error):
        raise error

    for directory, children, filenames in os.walk(package, followlinks=False, onerror=failed_walk):
        current = Path(directory)
        for child in children:
            if (current / child).is_symlink():
                raise ValueError("CAS component source subtree must not be a symlink")
        for filename in filenames:
            if filename.endswith(".py"):
                path = current / filename
                relative = path.relative_to(package).as_posix()
                paths[f"src/{CAS_PACKAGE_NAME}/{relative}"] = path
                if len(paths) > 4096:
                    raise ValueError("CAS component source inventory limit exceeded")
    return dict(sorted(paths.items()))


def ci_source_paths(directory=None):
    """Discover the owned adapter/helper closure without another file roster."""
    directory = Path(__file__).resolve().parent if directory is None else directory
    if directory.absolute() != directory.resolve(strict=True) or not directory.is_dir():
        raise ValueError("CI source root must be a real unaliased directory")
    paths = {}

    def failed_walk(error):
        raise error

    for current, children, filenames in os.walk(directory, followlinks=False, onerror=failed_walk):
        current = Path(current)
        if any((current / child).is_symlink() for child in children):
            raise ValueError("CI source subtree must not be a symlink")
        for filename in filenames:
            if filename.endswith(".py"):
                path = current / filename
                paths[path.relative_to(directory).as_posix()] = path
                if len(paths) > 4096:
                    raise ValueError("CI source inventory limit exceeded")
    return dict(sorted(paths.items()))


def output_implementation():
    """Bind CAS before the pure consumer imports its public value types."""
    cas_implementation()
    directory = Path(__file__).resolve().parent
    expected = directory / "output_results.py"
    name = "output_results"
    cached = sys.modules.get(name)
    if name in sys.modules:
        if type(cached) is not types.ModuleType:
            raise ValueError("selected output consumer has an unexpected cached entry")
        fields = vars(cached)
        if (_cas_spec(fields.get("__spec__"), name, directory) != expected
                or fields.get("__file__") != str(expected)):
            raise ValueError("selected output consumer cache has a foreign origin")
    source = str(directory)
    sys.path[:] = [source] + [value for value in sys.path if value != source]
    spec = importlib.machinery.PathFinder.find_spec(name, [source])
    if _cas_spec(spec, name, directory) != expected or spec.submodule_search_locations is not None:
        raise ValueError("selected output consumer has a foreign origin")
    return importlib.import_module(name)


def cas_source_paths():
    cas_implementation()  # Refuse ambient API-module collisions separately.
    return component_source_paths(CAS_SOURCE_ROOT / CAS_PACKAGE_NAME,
                                  CAS_SOURCE_ROOT.parent / "required_capabilities.json")


def store_component_sources(root, sources):
    """Address source bytes and one portable path-to-digest component index."""
    objects = {name: store_object(root, data) for name, data in sorted(sources.items())}
    return store_object(root, canonical({
        "schema": "kiln-component-source/1", "component": "python/content_addressable_storage",
        "source_patterns": [f"src/{CAS_PACKAGE_NAME}/**/*.py", "required_capabilities.json"],
        "objects": objects,
    }))


def store_ci_sources(root, sources):
    objects = {name: store_object(root, data) for name, data in sorted(sources.items())}
    return store_object(root, canonical({
        "schema": "kiln-component-source/1", "component": "go/kiln/ci",
        "source_patterns": ["**/*.py"], "objects": objects,
    }))


def store_object(root, data):
    """Select SHA-256 and the reusable CAS backend; own no storage mechanics."""
    library, _ = cas_implementation()
    root.mkdir(mode=0o700, parents=True, exist_ok=True)
    algorithm = library.HashAlgorithm("sha256", 32, lambda payload: hashlib.sha256(payload).digest())
    try:
        # A scope per one-shot insert closes the root FD on every return. The
        # generic brick owns verification and no-replace publication.
        with library.FileBackend(root, max_object_bytes=128 << 20) as backend:
            return library.VerifiedCAS(backend, algorithm).put(data).hex
    except library.CorruptObject as error:
        raise ValueError(f"corrupt content-addressed object: {error}") from error
    except (library.InvalidDigest, library.MissingObject, library.BackendError,
            library.ObjectTooLarge) as error:
        raise ValueError(f"CAS object operation failed: {error}") from error


def prepare(repo, destination, archive, state, files, kiln):
    recipe = state["values"].get("@recipe")
    validate_recipe(recipe)
    for field in ("outputs", "tools", "build", "test"):
        if recipe[field] != RECIPE[field]:
            raise ValueError("unsupported Go pilot profile")
    verify_files(state, files)
    driver_source = repo / "code/programs/go/kiln/testdata/declared-package-tool/main.go"
    stage_paths = {"adapter": Path(__file__), "reducer": Path(core.__file__),
                   "driver": driver_source, "executor": kiln}
    stage_bytes = {name: regular_bytes(path, 64 << 20) for name, path in stage_paths.items()}
    component_paths = cas_source_paths()
    component_bytes = {name: regular_bytes(path) for name, path in component_paths.items()}
    ci_paths = ci_source_paths()
    ci_bytes = {name: regular_bytes(path) for name, path in ci_paths.items()}
    # mkdir without exist_ok avoids overwriting a prior run or unrelated work.
    destination.mkdir(mode=0o700)
    source_root = destination / "source"
    source_root.mkdir()
    package = source_root / "bitset"
    package.mkdir()
    for name, data in files.items():
        (package / name).write_bytes(data)
        (package / name).chmod(0o644)
    with tempfile.TemporaryDirectory(prefix="kiln-sdk-") as tmp:
        temp = Path(tmp)
        sdk = safe_sdk(archive, temp)
        env = go_environment(sdk, temp)
        names = sdk_closure(sdk, package, temp)
        sdk_facts = {}
        for name in names:
            data = regular_bytes(sdk / name)
            out = package / "sdk" / name
            out.parent.mkdir(parents=True, exist_ok=True)
            out.write_bytes(data)
            out.chmod(0o644)
            sdk_facts["sdk/" + name] = file_fact(data)
        tool_dir = destination / "tools"
        tool_dir.mkdir()
        tools = {"go": sdk / "bin/go"}
        tools.update({name: sdk / "pkg/tool/linux_amd64" / name for name in GO_TOOLS})
        run_checked([str(sdk / "bin/go"), "build", "-trimpath", "-o", str(tool_dir / "pilot-go"),
                     str(driver_source)], repo, env)
        tools["pilot-go"] = tool_dir / "pilot-go"
        pins = {}
        for name, source in tools.items():
            data = regular_bytes(source, 64 << 20)
            out = tool_dir / name
            if source != out:
                out.write_bytes(data)
            out.chmod(0o500)
            pins[name] = {"sha256": digest(data), "path": str(out)}
        manifest = {
            "schema": "kiln-declared-package/1", "package": PACKAGE,
            "history": state, "inputs": {name: file_fact(data) for name, data in files.items()},
            "sdk_archive_sha256": SDK_SHA256, "sdk_inputs": sdk_facts, "tools": pins,
            "driver_source_sha256": digest(stage_bytes["driver"]),
            "outputs": recipe["outputs"],
        }
    build = render_build(recipe, list(files) + list(sdk_facts))
    (package / "BUILD").write_text(build, encoding="utf-8")
    (package / "BUILD").chmod(0o644)
    manifest["generated_build_sha256"] = digest(build.encode())
    cas = destination / "cas"
    inputs = dict(manifest["inputs"], **manifest["sdk_inputs"])
    for name, fact in inputs.items():
        if store_object(cas, regular_bytes(package / name)) != fact["sha256"]:
            raise ValueError("staged source no longer matches its CAS identity")
    for pin in manifest["tools"].values():
        if store_object(cas, regular_bytes(pin["path"], 64 << 20)) != pin["sha256"]:
            raise ValueError("staged tool no longer matches its CAS identity")
    for name, path in stage_paths.items():
        if regular_bytes(path, 64 << 20) != stage_bytes[name]:
            raise ValueError("stage implementation changed during preparation")
    if cas_source_paths() != component_paths:
        raise ValueError("CAS component source inventory changed during preparation")
    for name, path in component_paths.items():
        if regular_bytes(path) != component_bytes[name]:
            raise ValueError("CAS component source changed during preparation")
    if ci_source_paths() != ci_paths:
        raise ValueError("CI source inventory changed during preparation")
    for name, path in ci_paths.items():
        if regular_bytes(path) != ci_bytes[name]:
            raise ValueError("CI source changed during preparation")
    stages = {name: store_object(cas, data) for name, data in stage_bytes.items()}
    stages["cas"] = store_component_sources(cas, component_bytes)
    stages["ci"] = store_ci_sources(cas, ci_bytes)
    manifest["cas_component_sha256"] = stages["cas"]
    manifest["ci_component_sha256"] = stages["ci"]
    manifest["executor_sha256"] = stages["executor"]
    graph = core.action_graph(recipe, inputs, {name: pin["sha256"] for name, pin in pins.items()},
                              "linux/amd64", stages)
    for phase in ("build", "test"):
        store_object(cas, canonical(graph[phase]))
    manifest["graph_sha256"] = store_object(cas, canonical(graph))
    (destination / "graph.json").write_bytes(canonical(graph) + b"\n")
    (destination / "manifest.json").write_bytes(canonical(manifest) + b"\n")
    (destination / "snapshot.json").write_bytes(compact(state))
    return manifest


def real_directory(path):
    """Bind an explicit stable-host directory, never an implicit filesystem."""
    if path.absolute() != path.resolve(strict=True):
        raise ValueError("transport directory must not contain source aliases")
    return os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)


class ExportedOutputs:
    """The selected native ordinal transport, not a portable filesystem API.

    The native writer and this reader own separate held-root scopes. This host
    adapter assumes the trusted cooperative host specified by KILN07/KILN08;
    it is not confinement against a hostile host changing ancestors at will.
    """

    def __init__(self, directory, outputs):
        self.fd = real_directory(directory)
        self.names = {row["path"]: (f"{index:06d}.blob", row["size"])
                      for index, row in enumerate(outputs)}
        try:
            expected = {ordinal for ordinal, _ in self.names.values()}
            actual = set()
            with os.scandir(self.fd) as entries:
                for entry in entries:
                    if len(actual) >= len(expected) or not entry.is_file(follow_symlinks=False):
                        raise ValueError("native export has extra or nonregular entries")
                    actual.add(entry.name)
            if actual != expected:
                raise ValueError("native export ordinal set does not match the receipt")
        except BaseException:
            self.close()
            raise

    def __enter__(self):
        return self

    def close(self):
        if self.fd is not None:
            fd, self.fd = self.fd, None
            os.close(fd)

    def __exit__(self, *_):
        self.close()

    def read(self, logical_name, max_bytes):
        if self.fd is None:
            raise ValueError("native export source is closed")
        ordinal, size = self.names[logical_name]
        if type(max_bytes) is not int or not 0 <= size <= max_bytes:
            raise ValueError("native export exceeds the explicit byte bound")
        before = os.stat(ordinal, dir_fd=self.fd, follow_symlinks=False)
        if not stat.S_ISREG(before.st_mode) or before.st_size != size:
            raise ValueError("native export type or size does not match the receipt")
        return regular_bytes(ordinal, max_bytes, dir_fd=self.fd)


def publish_products(destination, data):
    """A completed private file becomes visible at one no-replace commit.

    Postcommit auxiliary cleanup cannot undo that decision or report the valid
    result as an aborted transaction. This is not an fsync/crash guarantee.
    """
    root = real_directory(destination)
    pending, owned, committed = ".products.pending", None, False
    try:
        fd = os.open(pending, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC,
                     0o600, dir_fd=root)
        try:
            owned = os.fstat(fd)
            if os.write(fd, data) != len(data):
                raise OSError("short products-file write")
        finally:
            os.close(fd)
        os.link(pending, "products.json", src_dir_fd=root, dst_dir_fd=root, follow_symlinks=False)
        committed = True
    finally:
        if owned is not None:
            try:
                current = os.stat(pending, dir_fd=root, follow_symlinks=False)
                if (current.st_dev, current.st_ino) == (owned.st_dev, owned.st_ino):
                    os.unlink(pending, dir_fd=root)
            except OSError:
                pass  # Only auxiliary owned state; never remove a replacement.
        try:
            os.close(root)
        except OSError:
            if not committed:
                raise


def store_products(destination, manifest, native, raw_receipt):
    """Assemble selected adapters; portable ingestion receives only ports."""
    library, _ = cas_implementation()
    results = output_implementation()
    algorithm = library.HashAlgorithm("sha256", 32, lambda payload: hashlib.sha256(payload).digest())
    root = destination / "cas"
    root.mkdir(mode=0o700, exist_ok=True)
    expected = [results.ExpectedOutput(row["path"], row["size"],
                                      library.Digest.from_hex("sha256", row["sha256"]))
                for row in native["outputs"]]
    with library.FileBackend(root, max_object_bytes=128 << 20) as backend:
        cas = library.VerifiedCAS(backend, algorithm)
        with ExportedOutputs(destination / "exports", native["outputs"]) as source:
            results.store_outputs(expected, source, cas, algorithm,
                                  results.OutputLimits(256, 256, 16 << 20, 64 << 20))
        products = canonical({
            "schema": "kiln-pilot-products/2", "graph": manifest["graph_sha256"],
            "native_receipt_sha256": digest(raw_receipt),
            "outputs": native["outputs"], "output_blobs_available": True,
        })
        address = cas.put(products)
        if cas.get(address) != products:
            raise ValueError("product record readback did not match its bytes")
    # All fallible provider close operations precede the file commit point.
    publish_products(destination, products)


def execute(kiln, destination, manifest):
    if digest(regular_bytes(kiln, 64 << 20)) != manifest["executor_sha256"]:
        raise ValueError("Kiln executor changed after preparation")
    exports = destination / "exports"
    exports.mkdir(mode=0o700)
    argv = [str(kiln), "build", "--check", "--root", str(destination / "source"),
            "--package", "bitset", "--export-dir", str(exports)]
    for name, pin in sorted(manifest["tools"].items()):
        argv.extend(["--tool", f"{name}={pin['sha256']}@{pin['path']}"])
    timed_out = False
    try:
        result = subprocess.run(argv, capture_output=True, timeout=900, check=False)
    except subprocess.TimeoutExpired as error:
        # The execution journal records an ATTEMPT, not only completed runs.
        # Preserve partial streams; never label a timeout as a cacheable pass.
        timed_out = True
        result = subprocess.CompletedProcess(argv, 124, error.stdout or b"", error.stderr or b"")
    (destination / "kiln.stdout").write_bytes(result.stdout)
    (destination / "kiln.stderr").write_bytes(result.stderr)
    receipt = {"schema": "kiln-pilot-execution/1", "argv": argv, "exit_code": result.returncode,
               "timed_out": timed_out,
               "manifest_sha256": digest(canonical(manifest) + b"\n"),
               "stdout_sha256": digest(result.stdout), "stderr_sha256": digest(result.stderr)}
    (destination / "execution.json").write_bytes(canonical(receipt) + b"\n")
    if result.returncode:
        raise ValueError("native Kiln build failed; retained kiln.stderr: "
                         + result.stderr.decode("utf-8", errors="replace")[-2000:])
    if len(result.stdout) > 256 << 10:
        raise ValueError("native receipt exceeds its byte limit")
    native = decode(result.stdout)
    core.exact(native, ("schema", "package", "target", "build_steps", "test_steps", "tools", "outputs"))
    if (native["schema"] != "kiln.native-run.v1" or native["package"] != "bitset"
            or native["target"] != "bitset" or type(native["build_steps"]) is not int
            or native["build_steps"] != 1 or type(native["test_steps"]) is not int
            or native["test_steps"] != 1 or not isinstance(native["outputs"], list)
            or len(native["outputs"]) > 256 or not isinstance(native["tools"], list)):
        raise ValueError("invalid native receipt identity or phase counts")
    # This selected Go profile has only ASCII identifiers, so Go's compact v1
    # encoding has the same literal form here. Keep its exact ordered schema.
    if (tuple(native) != ("schema", "package", "target", "build_steps", "test_steps", "tools", "outputs")
            or result.stdout != json.dumps(native, separators=(",", ":"), ensure_ascii=False).encode() + b"\n"):
        raise ValueError("native receipt is not one complete canonical v1 line")
    output_names = []
    for output in native["outputs"]:
        core.exact(output, ("path", "size", "sha256"))
        if (tuple(output) != ("path", "size", "sha256") or not isinstance(output["path"], str)
                or not isinstance(output["sha256"], str) or not core.HEX.fullmatch(output["sha256"])
                or type(output["size"]) is not int or not 0 < output["size"] <= 16 << 20):
            raise ValueError("invalid native output digest or size")
        output_names.append(output["path"])
    if output_names != sorted(manifest["outputs"]):
        raise ValueError("native receipt did not contain the declared outputs")
    tool_facts = {}
    for tool in native["tools"]:
        core.exact(tool, ("name", "sha256"))
        if (tuple(tool) != ("name", "sha256") or not isinstance(tool["name"], str)
                or tool["name"] in tool_facts):
            raise ValueError("invalid or duplicate native receipt tool")
        tool_facts[tool["name"]] = tool["sha256"]
    if (list(tool_facts) != sorted(tool_facts)
            or tool_facts != {name: pin["sha256"] for name, pin in manifest["tools"].items()}):
        raise ValueError("native receipt tool identities do not match the plan")
    store_products(destination, manifest, native, result.stdout)
    return native


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["record", "plan", "compact", "build"])
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--note")
    parser.add_argument("--resolve", action="store_true")
    parser.add_argument("--recipe", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--sdk-archive", type=Path)
    parser.add_argument("--kiln", type=Path)
    args = parser.parse_args(argv)
    try:
        if args.command != "record" and (args.recipe or args.resolve or args.note):
            raise ValueError("recipe, resolution and note options belong only to record")
        repo = args.repo.resolve(strict=True)
        package = repo / PACKAGE_PATH
        history = load_history(package)
        state = replay(history, allow_forks=args.command == "record" and args.resolve)
        recipe = decode(regular_bytes(args.recipe)) if args.recipe else state["values"].get("@recipe")
        if recipe is None:
            if args.command != "record":
                raise ValueError("no recorded @recipe; record a change shard before generation")
            if state["heads"]:
                raise ValueError("resolve the recipe explicitly using record --recipe")
            recipe = RECIPE
        validate_recipe(recipe)
        files = capture(package, recipe["inputs"])
        if args.command == "record":
            if not args.note:
                raise ValueError("record requires --note")
            changes = changes_for(state, files, recipe)
            if not changes:
                print("No build facts changed; no new shard.")
                return 0
            data = shard_bytes(changes, args.note)
            name = f"kiln-{digest(data)}.json"
            # Recording must not publish a state that its own reader rejects
            # (history limits, oversized joins or a malformed chosen recipe).
            replay(history | {name: data})
            directory = package / "CHANGELOG.d"
            directory.mkdir(exist_ok=True)
            path = directory / name
            with path.open("xb") as stream:
                stream.write(data)
            path.chmod(0o644)
            print(path)
            return 0
        verify_files(state, files)
        if args.command == "compact":
            sys.stdout.buffer.write(compact(state))
        elif args.command == "plan":
            sys.stdout.write(render_build(recipe, files))
        else:
            if not args.output or not args.sdk_archive or not args.kiln:
                raise ValueError("build requires --output, --sdk-archive and --kiln")
            output = args.output.resolve()
            if output == repo or repo in output.parents:
                raise ValueError("generated output must be outside the checkout")
            kiln = args.kiln.resolve(strict=True)
            manifest = prepare(repo, output, args.sdk_archive.resolve(strict=True), state, files, kiln)
            native = execute(kiln, output, manifest)
            print(json.dumps(native, sort_keys=True))
        return 0
    except (OSError, ValueError, TypeError, KeyError, subprocess.SubprocessError, tarfile.TarError) as error:
        print(f"kiln package pilot: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
