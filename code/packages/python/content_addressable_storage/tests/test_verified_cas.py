"""CAS02 conformance: opaque objects, explicit providers, and owned publication.

The tests use independent standard-library hashes as application-selected
providers. Filesystem tests qualify the private held-root Linux adapter, not
an adversarial-host sandbox. No Kiln module is imported by this test suite.
"""

from __future__ import annotations

import hashlib
import os
import pathlib
import pickle
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest
from unittest import mock

from coding_adventures_content_addressable_storage import (
    BackendError,
    CorruptObject,
    Digest,
    HashAlgorithm,
    InvalidDigest,
    MemoryBackend,
    MissingObject,
    ObjectTooLarge,
    VerifiedCAS,
)

SHA256 = HashAlgorithm("sha256", 32, lambda data: hashlib.sha256(data).digest())
SHA1 = HashAlgorithm("sha1", 20, lambda data: hashlib.sha1(data).digest())


# ---------------------------------------------------------------------------
# The guarded file-like consumer
# ---------------------------------------------------------------------------
#
# The pure CAS path must work for a consumer whose only storage is a
# file-like object it supplies (a browser/OPFS handle, an in-memory stream),
# so the package itself must never reach for a native resource provider.
# The test proves that by running a small consumer in a fresh ``python -I
# -S`` interpreter with ``builtins.__import__`` replaced by a guard.
#
# The guard judges an import by WHO asked for it, found from the calling
# frame (its globals' ``__name__`` and its code's file) and, independently,
# from the globals the caller passed in. Whichever of these names the package
# wins, so spoofing one is not enough. That gives three kinds of importer,
# plus one rule for all:
#
#   importer                        rule
#   ------------------------------  ------------------------------------------
#   the package's own modules       only an explicit allowlist (__future__,
#                                   re, collections.abc, dataclasses, typing)
#                                   or the package's own non-adapter modules
#   the consumer script (__main__)  nothing from the denied native set
#   a verified stdlib module        allowed and recorded; but while package
#                                   code is anywhere on the stack, only a
#                                   reviewed (requester, module) pair, during
#                                   that requester's own first import
#   any importer at all             never a filesystem/legacy/backend adapter,
#                                   at any depth below the package
#
# A stdlib requester is "verified" only when its frame is that module's own
# file running in that module's own namespace. ``exec``/``eval`` code
# (``'<string>'``) under borrowed globals fails that check. So does an
# annotation that ``typing.get_type_hints`` evaluates after the package set
# ``__module__`` to a stdlib name. And every denied stdlib request made while
# the guard was up must be on the reviewed list: the body asserts that at the
# end.
#
# Every argument must be an exact builtin type: ``str`` names and
# ``fromlist`` items, a ``dict`` (or None) for globals, read with
# ``dict.get``. A ``str`` subclass whose ``__eq__`` always matches, or a
# ``dict`` subclass whose ``.get`` lies, could otherwise satisfy the guard
# while importlib loads ``os``.
#
# Why attribute instead of refusing every ``import os``? Because the
# standard library's internals are not the package's choice. Python 3.15
# moved ``import inspect`` (which runs ``import os``) inside
# ``dataclasses._add_slots``, so merely declaring ``@dataclass(slots=True)``
# made the old, unattributed guard report the package as selecting ``os``.
# Preloading the module that happened to do that this release would only
# move the problem to the next one.
#
# Why an allowlist for the package, not a denylist? A denylist of ``os``
# alone is bypassed by importing a module that holds ``os`` (``inspect.os``),
# or one that fetches it (``importlib.import_module``, ``sys.modules``). An
# allowlist refuses all of those without having to enumerate them. Adding an
# import to the pure core is therefore a deliberate, reviewed change here.
#
# What this guard does NOT prove: it watches import requests, not object
# references. Package code can still walk an allowed module's attributes
# (``typing.sys.modules['os']``) without importing anything. A determined
# forgery could also build code that impersonates a reviewed requester,
# for example with ``compile()`` under the real file name, inside that
# module's real namespace, while marking it as mid-import. Neither is
# something this runtime check claims to catch. They belong to the static
# capability analysis (Spec 13), which should also flag ``__module__``
# assignment, ``exec``/``eval``/``compile``, and evaluators that take a
# namespace (``typing.get_type_hints``, ``ForwardRef``, ``annotationlib``).

# The consumer loads what it needs itself before the guard goes up. Under the
# attributed guard these preloads are no longer load-bearing for the
# standard library's own imports; they are simply the consumer's tools.
_GUARDED_CONSUMER_PRELOAD = textwrap.dedent("""
    import builtins
    import dataclasses
    import hashlib
    import io
    import os
    import re
    import sys
    from typing import Protocol

    sys.path.insert(0, __CAS_SOURCE__)
""")

_GUARDED_CONSUMER_GUARD = textwrap.dedent("""
    original_import = builtins.__import__
    PACKAGE = 'coding_adventures_content_addressable_storage'
    PACKAGE_FILES = os.path.normcase(os.path.join(__CAS_SOURCE__, PACKAGE, ''))
    denied = frozenset({'os', 'pathlib', 'tempfile', 'socket', 'subprocess'})
    package_may_import = frozenset(
        {'__future__', 're', 'collections.abc', 'dataclasses', 'typing'})
    adapter_modules = frozenset({'filesystem', '_legacy', 'backends', 'macos'})
    adapter_names = adapter_modules | {
        'LinuxFileBackend', 'FileBackend', 'MacFileBackend', 'LocalDiskStore',
        'open_backend'}
    # The reviewed (stdlib requester, denied module) pairs that may happen
    # while package code is on the stack. Each needs a reason:
    #   ('inspect', 'os'): Python 3.15's dataclasses._add_slots lazily
    #   imports inspect, whose module body runs `import os`.
    reviewed_stdlib_requests = frozenset({('inspect', 'os')})
    trusted_runtime_requests = []

    def refuse():
        raise AssertionError('native resource provider selected')

    def module_name(namespace):
        # dict.get, never namespace.get: a dict subclass could answer the
        # guard one way and importlib (which reads the dict) another.
        name = dict.get(namespace, '__name__')
        if name is not None and type(name) is not str:
            refuse()
        return name

    def in_package(module):
        return module is not None and (
            module == PACKAGE or module.startswith(PACKAGE + '.'))

    def is_package_frame(frame):
        name = dict.get(frame.f_globals, '__name__')
        if name is not None and (type(name) is not str or in_package(name)):
            return True
        filename = frame.f_code.co_filename
        return type(filename) is str and os.path.normcase(filename).startswith(
            PACKAGE_FILES)

    def verified_module_frame(frame, name):
        # A stdlib requester is believed only when the frame really is that
        # module's code running in that module's own namespace: exec()'d or
        # eval()'d code ('<string>') and functions rebound onto a borrowed
        # namespace fail one of the two identities.
        module = sys.modules.get(name) if name is not None else None
        if module is None or frame.f_globals is not getattr(module, '__dict__', None):
            return False
        filename = frame.f_code.co_filename
        return filename == getattr(module, '__file__', None) or (
            filename == '<frozen ' + name + '>')

    def initializing(name):
        spec = getattr(sys.modules.get(name), '__spec__', None)
        return getattr(spec, '_initializing', False) is True

    def resolve(name, namespace, level):
        # Mirror importlib's resolution so a relative import is judged by
        # the module it would really load. Only an exact-str __package__ is
        # accepted as an anchor; anything else is refused, not guessed.
        if level == 0:
            return name
        if namespace is None:
            refuse()
        anchor = dict.get(namespace, '__package__')
        if type(anchor) is not str or not anchor:
            refuse()
        bits = anchor.rsplit('.', level - 1)
        if len(bits) < level:
            refuse()
        return bits[0] + '.' + name if name else bits[0]

    def guarded_import(name, globals=None, locals=None, fromlist=(), level=0):
        # Exact builtin types only. A str subclass whose __eq__ always says
        # True, or a dict subclass whose .get lies, could otherwise satisfy
        # the guard while importlib loads something else.
        if type(name) is not str or type(level) is not int or level < 0:
            refuse()
        if globals is not None and type(globals) is not dict:
            refuse()
        if fromlist is None:
            fromlist = ()
        if type(fromlist) not in (tuple, list):
            refuse()
        fromlist = tuple(fromlist)
        if any(type(item) is not str for item in fromlist):
            refuse()
        frame = sys._getframe(1)
        caller = module_name(frame.f_globals)
        claimed = module_name(globals) if globals is not None else None
        module = resolve(name, globals, level)
        if not module:
            refuse()
        root = module.partition('.')[0]
        if in_package(module):
            below = module[len(PACKAGE) + 1:].split('.') if module != PACKAGE else []
            if any(part in adapter_modules for part in below):
                refuse()
            if any(item in adapter_names for item in fromlist):
                refuse()
        if in_package(caller) or in_package(claimed) or is_package_frame(frame):
            if module not in package_may_import and not in_package(module):
                refuse()
        elif '__main__' in (caller, claimed):
            if root in denied:
                refuse()
        elif root in denied:
            if globals is not None and globals is not frame.f_globals:
                refuse()
            if not verified_module_frame(frame, caller):
                refuse()
            pair = (caller, module)
            outer = frame.f_back
            while outer is not None:
                if is_package_frame(outer):
                    if pair not in reviewed_stdlib_requests or not initializing(caller):
                        refuse()
                    break
                outer = outer.f_back
            trusted_runtime_requests.append(pair)
        return original_import(name, globals, locals, fromlist, level)
""")

_GUARDED_CONSUMER_BODY = textwrap.dedent("""
    builtins.__import__ = guarded_import
    from coding_adventures_content_addressable_storage import (
        CorruptObject, Digest, HashAlgorithm, MissingObject,
        ObjectBackend, VerifiedCAS,
    )

    class ByteFile(Protocol):
        def getvalue(self) -> bytes: ...

    class FileContainer(Protocol):
        def lookup(self, address: Digest) -> ByteFile: ...
        def insert_once(self, address: Digest, data: bytes) -> ByteFile: ...

    class StreamFiles:
        def __init__(self):
            self.files = dict()
        def lookup(self, address):
            return self.files[address]
        def insert_once(self, address, data):
            # The supplied synchronous container owns the atomic
            # insert-if-absent primitive. This in-process test does
            # not qualify browser/OPFS transaction semantics.
            return self.files.setdefault(address, io.BytesIO(data))

    class FileLikeBackend(ObjectBackend):
        def __init__(self, files: FileContainer):
            self.files = files
        def read(self, address: Digest) -> bytes:
            return self.files.lookup(address).getvalue()
        def put_if_absent(self, address: Digest, data: bytes) -> bytes:
            return self.files.insert_once(address, data).getvalue()

    def forbidden_io(*args, **kwargs):
        raise AssertionError('native resource operation attempted')

    builtins.open = forbidden_io
    builtins.input = forbidden_io
    for operation in ('open', 'read', 'write', 'stat', 'lstat', 'fstat',
                      'mkdir', 'link', 'unlink', 'listdir', 'scandir',
                      'rename', 'replace', 'remove', 'rmdir', 'chdir'):
        setattr(os, operation, forbidden_io)

    files = StreamFiles()
    algorithm = HashAlgorithm('sha256', 32,
                              lambda data: hashlib.sha256(data).digest())
    cas = VerifiedCAS(FileLikeBackend(files), algorithm)
    data = b'filelike opaque bytes'
    address = cas.put(data)
    assert cas.get(address) == data
    assert cas.put(data) == address and len(files.files) == 1
    assert isinstance(files.files[address], io.BytesIO)
    try:
        cas.get(algorithm.digest(b'absent'))
    except MissingObject:
        pass
    else:
        raise AssertionError('missing virtual file accepted')
    stream = files.files[address]
    stream.seek(0)
    stream.write(b'corrupt')
    stream.truncate()
    for operation in (lambda: cas.get(address), lambda: cas.put(data)):
        try:
            operation()
        except CorruptObject:
            pass
        else:
            raise AssertionError('corrupt virtual file accepted')
    prefix = 'coding_adventures_content_addressable_storage.'
    for adapter in ('filesystem', '_legacy', 'backends', 'macos'):
        assert prefix + adapter not in sys.modules, adapter
    assert set(trusted_runtime_requests) <= reviewed_stdlib_requests, (
        trusted_runtime_requests)
""")


class PureStoreTests(unittest.TestCase):
    def test_round_trip_and_deduplication_for_opaque_bytes(self) -> None:
        backend = MemoryBackend()
        cas = VerifiedCAS(backend, SHA256)
        for data in [b"", b"hello", bytes(range(256)), b"x" * 4096]:
            with self.subTest(size=len(data)):
                address = cas.put(data)
                self.assertEqual(address, cas.put(data))
                self.assertEqual(address.hex, hashlib.sha256(data).hexdigest())
                self.assertEqual(cas.get(address), data)

    def test_algorithm_is_selected_by_the_consumer_and_namespaced(self) -> None:
        backend = MemoryBackend()
        # This is a Git-shaped byte string; the store cannot interpret it.
        payload = b"blob 5\0hello"
        sha1_store, sha256_store = (
            VerifiedCAS(backend, SHA1),
            VerifiedCAS(backend, SHA256),
        )
        one, two = sha1_store.put(payload), sha256_store.put(payload)
        self.assertEqual(one.hex, hashlib.sha1(payload).hexdigest())
        self.assertEqual(two.hex, hashlib.sha256(payload).hexdigest())
        self.assertEqual(sha1_store.get(one), payload)
        self.assertEqual(sha256_store.get(two), payload)
        self.assertNotEqual(one, two)

    def test_wrong_algorithm_and_length_refuse_before_backend_access(self) -> None:
        backend = mock.Mock()
        cas = VerifiedCAS(backend, SHA256)
        for address in [
            Digest("sha1", bytes(20)),
            Digest("sha256", bytes(20)),
            "not a Digest",
        ]:
            with self.subTest(address=address), self.assertRaises(InvalidDigest):
                cas.get(address)  # type: ignore[arg-type]
        backend.read.assert_not_called()

    def test_hash_provider_output_and_payload_types_are_validated(self) -> None:
        for name in ["../outside", "SHA256", "", "a" * 33]:
            with self.subTest(name=name), self.assertRaises(InvalidDigest):
                HashAlgorithm(name, 32, lambda data: bytes(32))
        for size in [True, 0, 65]:
            with self.subTest(size=size), self.assertRaises(InvalidDigest):
                HashAlgorithm("test", size, lambda data: b"x")
        for result in [None, bytearray(32), bytes(31)]:
            backend = mock.Mock()
            provider = HashAlgorithm("test", 32, lambda data, result=result: result)  # type: ignore[arg-type,return-value]
            with self.subTest(result=type(result)), self.assertRaises(InvalidDigest):
                VerifiedCAS(backend, provider).put(b"payload")
            backend.put_if_absent.assert_not_called()
        with self.assertRaises(InvalidDigest):
            VerifiedCAS(MemoryBackend(), SHA256).put(bytearray(b"mutable"))  # type: ignore[arg-type]

    def test_digest_is_immutable_and_hex_is_strict(self) -> None:
        address = Digest.from_hex("sha256", "ab" * 32)
        self.assertEqual(address.value, bytes.fromhex("ab" * 32))
        self.assertEqual(address.hex, "ab" * 32)
        for text in ["AB" * 32, "a", "", "gg", "aa ", "00" * 65]:
            with self.subTest(text=text), self.assertRaises(InvalidDigest):
                Digest.from_hex("sha256", text)
        for value in [b"", bytes(65), bytearray(32)]:
            with self.subTest(value=type(value)), self.assertRaises(InvalidDigest):
                Digest("sha256", value)  # type: ignore[arg-type]
        with self.assertRaises(AttributeError):
            address.value = bytes(32)  # type: ignore[misc]

    def test_missing_corrupt_and_backend_failure_are_distinct(self) -> None:
        address = SHA256.digest(b"expected")
        cas = VerifiedCAS(MemoryBackend(), SHA256)
        with self.assertRaises(MissingObject):
            cas.get(address)
        corrupt = mock.Mock(read=mock.Mock(return_value=b"changed"))
        with self.assertRaises(CorruptObject):
            VerifiedCAS(corrupt, SHA256).get(address)
        failure = OSError("unit I/O failure")
        backend = mock.Mock(read=mock.Mock(side_effect=failure))
        with self.assertRaises(BackendError) as error:
            VerifiedCAS(backend, SHA256).get(address)
        self.assertIs(error.exception.__cause__, failure)
        self.assertNotIn("expected", str(error.exception))

    def test_existing_corrupt_or_colliding_bytes_are_not_accepted_on_put(self) -> None:
        backend = mock.Mock(put_if_absent=mock.Mock(return_value=b"other payload"))
        with self.assertRaises(CorruptObject):
            VerifiedCAS(backend, SHA256).put(b"requested payload")
        # Equal digests do not permit different stored bytes to replace the
        # requested object, even with an intentionally weak test hash.
        collision = HashAlgorithm("unit", 1, lambda data: b"x")
        with self.assertRaises(CorruptObject):
            VerifiedCAS(backend, collision).put(b"requested payload")

    def test_typed_backend_refusals_are_preserved(self) -> None:
        refusal = ObjectTooLarge(10, 5)
        backend = mock.Mock(put_if_absent=mock.Mock(side_effect=refusal))
        with self.assertRaises(ObjectTooLarge) as error:
            VerifiedCAS(backend, SHA256).put(b"payload")
        self.assertIs(error.exception, refusal)

    def test_provider_and_backend_protocol_failures_are_explicit(self) -> None:
        with self.assertRaises(InvalidDigest):
            HashAlgorithm("unit", 1, None)  # type: ignore[arg-type]
        provider = HashAlgorithm(
            "unit", 1, mock.Mock(side_effect=RuntimeError("provider"))
        )
        with self.assertRaisesRegex(InvalidDigest, "provider failed"):
            provider.digest(b"content")
        with self.assertRaises(InvalidDigest):
            VerifiedCAS(MemoryBackend(), None)  # type: ignore[arg-type]
        with self.assertRaises(BackendError):
            VerifiedCAS(object(), SHA256)  # type: ignore[arg-type]
        bad = mock.Mock(put_if_absent=mock.Mock(side_effect=OSError("storage failure")))
        with self.assertRaises(BackendError) as failure:
            VerifiedCAS(bad, SHA256).put(b"secret payload")
        self.assertNotIn("secret payload", str(failure.exception))
        refusal = CorruptObject(SHA256.digest(b"expected"))
        with self.assertRaises(CorruptObject) as preserved:
            VerifiedCAS(mock.Mock(read=mock.Mock(side_effect=refusal)), SHA256).get(
                SHA256.digest(b"expected")
            )
        self.assertIs(preserved.exception, refusal)
        with self.assertRaises(CorruptObject):
            VerifiedCAS(mock.Mock(read=mock.Mock(return_value=None)), SHA256).get(
                SHA256.digest(b"expected")
            )

    def test_memory_refuses_mutable_payloads_and_untyped_addresses(
        self,
    ) -> None:
        backend = MemoryBackend()
        with self.assertRaises(InvalidDigest):
            backend.read("not an address")  # type: ignore[arg-type]
        with self.assertRaises(InvalidDigest):
            backend.put_if_absent(SHA256.digest(b"x"), bytearray(b"x"))  # type: ignore[arg-type]

    def test_pure_imports_do_not_load_filesystem_or_legacy_adapters(self) -> None:
        source = pathlib.Path(__file__).resolve().parents[1] / "src"
        script = "\n".join(
            [
                "import sys",
                "sys.path.insert(0, " + repr(str(source)) + ")",
                "import coding_adventures_content_addressable_storage as cas",
                "assert cas.VerifiedCAS and cas.MemoryBackend",
                "prefix = 'coding_adventures_content_addressable_storage.'",
                "assert prefix + 'filesystem' not in sys.modules",
                "assert prefix + '_legacy' not in sys.modules",
                "assert 'coding_adventures_sha1' not in sys.modules",
            ]
        )
        result = subprocess.run(
            [sys.executable, "-I", "-S", "-c", script], capture_output=True, check=False
        )
        self.assertEqual(result.returncode, 0, result.stderr.decode())

    def _run_guarded_consumer(
        self, source: pathlib.Path, prelude: str = "", postlude: str = ""
    ) -> subprocess.CompletedProcess[bytes]:
        """Run the guarded file-like consumer in a fresh isolated interpreter.

        ``prelude`` runs after the preloads but before the guard is
        installed; ``postlude`` runs after the consumer finished. Both are
        how the regression tests below reshape the interpreter around the
        same unchanged consumer.
        """
        script = "\n".join(
            [
                _GUARDED_CONSUMER_PRELOAD,
                textwrap.dedent(prelude),
                _GUARDED_CONSUMER_GUARD,
                _GUARDED_CONSUMER_BODY,
                textwrap.dedent(postlude),
            ]
        ).replace("__CAS_SOURCE__", repr(str(source)))
        return subprocess.run(
            [sys.executable, "-I", "-S", "-c", script],
            capture_output=True,
            check=False,
        )

    def test_consumer_filelike_backend_needs_no_native_resource_provider(self) -> None:
        source = pathlib.Path(__file__).resolve().parents[1] / "src"
        result = self._run_guarded_consumer(source)
        self.assertEqual(result.returncode, 0, result.stderr.decode())

    def test_guard_permits_stdlib_lazy_imports_like_python_315_dataclasses(
        self,
    ) -> None:
        # Regression for main's scheduled build on Python 3.15. There,
        # dataclasses._add_slots runs ``import inspect`` lazily, and
        # inspect.py runs ``import os`` -- while the package's
        # ``@dataclass(slots=True)`` is being evaluated. The old guard
        # judged every ``import os`` the same way, whoever asked, so it
        # blamed the package for the standard library's own import.
        #
        # This rebuilds that exact shape on any Python version: forget the
        # loaded ``inspect`` and wrap ``_add_slots`` in a function whose
        # globals ARE the dataclasses module, so the lazy import is
        # attributed to ``dataclasses`` and the re-executed inspect.py
        # issues its own ``import os``. Under the old guard this test fails
        # with "native resource provider selected" on 3.13 as well.
        source = pathlib.Path(__file__).resolve().parents[1] / "src"
        prelude = """
            sys.modules.pop('inspect', None)
            dataclasses._cas_original_add_slots = dataclasses._add_slots
            dataclasses._cas_lazy_inspect_calls = [0]
            exec(
                "def _add_slots(*args, **kwargs):\\n"
                "    import inspect\\n"
                "    _cas_lazy_inspect_calls[0] += 1\\n"
                "    return _cas_original_add_slots(*args, **kwargs)\\n",
                dataclasses.__dict__,
            )
        """
        # The postlude proves the simulation was not vacuous: the slotted
        # Digest and HashAlgorithm both went through the lazy path, and the
        # guard actually saw inspect (not the package) ask for ``os``.
        postlude = """
            assert dataclasses._cas_lazy_inspect_calls[0] >= 2, 'not exercised'
            assert ('inspect', 'os') in trusted_runtime_requests, (
                trusted_runtime_requests)
        """
        result = self._run_guarded_consumer(source, prelude, postlude)
        self.assertEqual(result.returncode, 0, result.stderr.decode())

    def test_guard_still_refuses_package_acquired_native_providers(self) -> None:
        # Negative controls: allowing the standard library's own imports
        # must not let the PACKAGE acquire a native provider. Each case
        # plants hostile code in a private copy of the package and must
        # fail with the guard's message (not some unrelated crash). The
        # "control" case is the untouched copy, which must still pass, so a
        # broken copy cannot make every hostile case pass vacuously.
        package = "coding_adventures_content_addressable_storage"
        cases: dict[str, tuple[dict[str, str], bool]] = {
            "control: unmodified copy": ({}, True),
            "direct import os in core": ({"core.py": "import os\n"}, False),
            "denied module via package-local helper": (
                {"core.py": "from . import _helper\n", "_helper.py": "import os\n"},
                False,
            ),
            "inspect imported only to reach inspect.os": (
                {"core.py": "import inspect\n_os = inspect.os\n"},
                False,
            ),
            "importlib.import_module side door": (
                {"core.py": "import importlib\n_os = importlib.import_module('os')\n"},
                False,
            ),
            "__import__ with spoofed stdlib importer": (
                {"core.py": "_os = __import__('os', {'__name__': 'inspect'})\n"},
                False,
            ),
            "relative import anchored on a spoofed package": (
                {
                    "core.py": "_os = __import__('', {'__package__': 'os', "
                    "'__name__': 'inspect'}, None, (), 1)\n"
                },
                False,
            ),
            "eager backend selection from the package root": (
                {"__init__.py": "from . import backends\n"},
                False,
            ),
            # A str subclass can tell the guard it equals anything (here,
            # the package name) while importlib still loads plain 'os'.
            "str subclass whose __eq__ always matches": (
                {
                    "core.py": "from . import _helper\n",
                    "_helper.py": textwrap.dedent("""
                        class _S(str):
                            __eq__ = lambda self, other: True
                            __hash__ = str.__hash__
                        _os = __import__(_S('os'))
                    """),
                },
                False,
            ),
            # A dict subclass can show the guard one __package__ through
            # .get() while importlib reads the real entry and resolves 'os'.
            "dict subclass whose .get lies about __package__": (
                {
                    "core.py": "from . import _helper\n",
                    "_helper.py": textwrap.dedent("""
                        class _D(dict):
                            def get(self, key, default=None):
                                if key == '__package__':
                                    return 're'
                                return dict.get(self, key, default)
                        _os = __import__(
                            '', _D(__package__='os', __name__=__name__), None, (), 1)
                    """),
                },
                False,
            ),
            # exec() under borrowed globals makes the requesting frame claim
            # to be the stdlib; the package frame that called exec is still
            # on the stack, and '<string>' is not inspect.py.
            "exec under foreign stdlib globals": (
                {"core.py": "exec(\"import os as X\", {'__name__': 'inspect'})\n"},
                False,
            ),
            # No exec in package code: typing evaluates the string
            # annotation inside the borrowed module's real namespace.
            "typing.get_type_hints laundering through typing": (
                {
                    "core.py": "from . import _helper\n",
                    "_helper.py": textwrap.dedent("""
                        import typing
                        class _T:
                            x: "__import__('os')"
                        _T.__module__ = 'typing'
                        typing.get_type_hints(_T)
                    """),
                },
                False,
            ),
            # The same laundering under the one reviewed pair's name: the
            # evaluating frame is '<string>' code, not inspect.py running in
            # inspect's namespace, and inspect is not mid-import, so the
            # reviewed pair does not apply.
            "typing.get_type_hints laundering under the reviewed inspect name": (
                {
                    "core.py": "from . import _helper\n",
                    "_helper.py": textwrap.dedent("""
                        import typing
                        class _T:
                            x: "__import__('os')"
                        _T.__module__ = 'inspect'
                        typing.get_type_hints(_T)
                    """),
                },
                False,
            ),
            # Every component below the package is checked, not only the
            # last one, so the adapter's own code must never start running.
            "adapter nested below a non-adapter leaf name": (
                {
                    "core.py": "from . import _helper\n",
                    "_helper.py": (
                        "import coding_adventures_content_addressable_storage"
                        ".filesystem.nope\n"
                    ),
                },
                False,
            ),
        }
        # Cases whose refusal must come from the guard's own adapter check,
        # before the adapter module's code (and its `import os`) runs.
        refused_before = {
            "adapter nested below a non-adapter leaf name": "filesystem.py",
        }
        original = pathlib.Path(__file__).resolve().parents[1] / "src" / package
        for label, (plants, should_pass) in cases.items():
            with self.subTest(label), tempfile.TemporaryDirectory() as tmp:
                copy = pathlib.Path(tmp) / package
                shutil.copytree(
                    original, copy, ignore=shutil.ignore_patterns("__pycache__")
                )
                for filename, code in plants.items():
                    target = copy / filename
                    existing = target.read_text() if target.exists() else ""
                    target.write_text(existing + "\n" + code)
                result = self._run_guarded_consumer(pathlib.Path(tmp))
                stderr = result.stderr.decode()
                if should_pass:
                    self.assertEqual(result.returncode, 0, stderr)
                else:
                    self.assertNotEqual(result.returncode, 0, label)
                    self.assertIn("native resource provider selected", stderr)
                    if label in refused_before:
                        self.assertNotIn(refused_before[label], stderr)

    def test_legacy_type_identity_and_pickle_paths_stay_stable(self) -> None:
        from coding_adventures_content_addressable_storage import (
            BlobStore,
            ContentAddressableStore,
            _decode_hex_prefix,
            _legacy,
        )

        self.assertIs(BlobStore, _legacy.BlobStore)
        self.assertIs(ContentAddressableStore, _legacy.ContentAddressableStore)
        self.assertEqual(
            ContentAddressableStore.__module__,
            "coding_adventures_content_addressable_storage",
        )
        self.assertIs(
            pickle.loads(pickle.dumps(ContentAddressableStore)), ContentAddressableStore
        )
        self.assertEqual(_decode_hex_prefix("ab"), b"\xab")


@unittest.skipUnless(
    sys.platform == "linux",
    "CAS02 descriptor-relative filesystem profile is Linux-only",
)
class FileStoreTests(unittest.TestCase):
    def setUp(self) -> None:
        from coding_adventures_content_addressable_storage import LinuxFileBackend

        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = pathlib.Path(self.tmp.name)
        self.backend = LinuxFileBackend(self.root, max_object_bytes=1 << 20)
        self.addCleanup(self.backend.close)
        self.cas = VerifiedCAS(self.backend, SHA256)

    def test_disk_and_memory_produce_identical_addresses(self) -> None:
        for data in [b"", b"file", bytes(range(256))]:
            address = self.cas.put(data)
            self.assertEqual(address, VerifiedCAS(MemoryBackend(), SHA256).put(data))
            self.assertEqual(self.cas.get(address), data)
            self.assertEqual(self.cas.put(data), address)
            self.assertEqual((self.root / "sha256" / address.hex).read_bytes(), data)
        self.assertEqual(list(self.root.rglob(".pending-*")), [])

    def test_corrupt_existing_object_is_not_overwritten(self) -> None:
        address = self.cas.put(b"original")
        path = self.root / "sha256" / address.hex
        path.chmod(0o600)
        path.write_bytes(b"corrupt")
        with self.assertRaises(CorruptObject):
            self.cas.get(address)
        with self.assertRaises(CorruptObject):
            self.cas.put(b"original")
        self.assertEqual(path.read_bytes(), b"corrupt")

    def test_bound_refusal_and_missing_object(self) -> None:
        with self.assertRaises(MissingObject):
            self.cas.get(SHA256.digest(b"absent"))
        with self.assertRaises(ObjectTooLarge):
            self.cas.put(bytes((1 << 20) + 1))

    def test_root_and_descendant_symlinks_do_not_redirect(self) -> None:
        from coding_adventures_content_addressable_storage import LinuxFileBackend

        outside = self.root / "outside"
        outside.mkdir()
        link = self.root / "root-link"
        link.symlink_to(outside, target_is_directory=True)
        with self.assertRaises(OSError):
            LinuxFileBackend(link, max_object_bytes=100)
        (self.root / "sha256").symlink_to(outside, target_is_directory=True)
        with self.assertRaises(BackendError):
            self.cas.put(b"must stay inside")
        self.assertEqual(list(outside.iterdir()), [])

    def test_leaf_symlink_and_fifo_are_refused_without_blocking(self) -> None:
        directory = self.root / "sha256"
        directory.mkdir()
        address = SHA256.digest(b"object")
        leaf = directory / address.hex
        target = self.root / "target"
        target.write_bytes(b"outside target")
        leaf.symlink_to(target)
        with self.assertRaises(BackendError):
            self.cas.get(address)
        leaf.unlink()
        os.mkfifo(leaf)
        with self.assertRaises(CorruptObject):
            self.cas.get(address)
        self.assertEqual(target.read_bytes(), b"outside target")

    def test_close_is_idempotent_and_operations_after_close_refuse(self) -> None:
        self.backend.close()
        self.backend.close()
        with self.assertRaises(BackendError):
            self.cas.put(b"closed")
        with self.assertRaises(BackendError):
            self.cas.get(SHA256.digest(b"closed"))

    def test_partial_write_failure_removes_only_owned_temporary(self) -> None:
        from coding_adventures_content_addressable_storage import filesystem

        with (
            mock.patch.object(
                filesystem.os, "write", side_effect=OSError("unit disk failure")
            ),
            self.assertRaises(BackendError),
        ):
            self.cas.put(b"new object")
        self.assertEqual(list(self.root.rglob(".pending-*")), [])
        self.assertFalse(
            (self.root / "sha256" / SHA256.digest(b"new object").hex).exists()
        )

    def test_constructor_bounds_missing_root_and_context(
        self,
    ) -> None:
        from coding_adventures_content_addressable_storage import (
            LinuxFileBackend,
            filesystem,
        )

        for limit in [True, 0, -1]:
            with self.subTest(limit=limit), self.assertRaises(ValueError):
                LinuxFileBackend(self.root, max_object_bytes=limit)
        missing = self.root / "not-created-implicitly"
        with self.assertRaises(FileNotFoundError):
            LinuxFileBackend(missing, max_object_bytes=10)
        self.assertFalse(missing.exists())
        with (
            mock.patch.object(filesystem.sys, "platform", "unsupported"),
            self.assertRaises(BackendError),
        ):
            LinuxFileBackend(self.root, max_object_bytes=10)
        with LinuxFileBackend(self.root, max_object_bytes=100) as selected:
            cas = VerifiedCAS(selected, SHA256)
            self.assertEqual(cas.get(cas.put(b"selected")), b"selected")
        with self.assertRaises(BackendError):
            selected.__enter__()
        with self.assertRaises(InvalidDigest):
            self.backend.read("not a digest")  # type: ignore[arg-type]
        with self.assertRaises(InvalidDigest):
            self.backend.put_if_absent(SHA256.digest(b"x"), bytearray(b"x"))  # type: ignore[arg-type]

    def test_collision_bound_preserves_unowned_pending_entries(self) -> None:
        address = SHA256.digest(b"new object")
        directory = self.root / address.algorithm
        directory.mkdir()
        for counter in range(64):
            (directory / f".pending-{address.hex}-{counter}").write_bytes(b"unowned")
        with self.assertRaisesRegex(BackendError, "collision bound"):
            self.cas.put(b"new object")
        self.assertEqual(len(list(directory.iterdir())), 64)
        self.assertTrue(
            all(path.read_bytes() == b"unowned" for path in directory.iterdir())
        )

    def test_short_writes_complete_and_zero_progress_cleans_up(self) -> None:
        from coding_adventures_content_addressable_storage import filesystem

        real_write = filesystem.os.write
        with mock.patch.object(
            filesystem.os,
            "write",
            side_effect=lambda fd, data: real_write(fd, data[:1]),
        ):
            self.assertEqual(
                self.cas.get(self.cas.put(b"short writes")), b"short writes"
            )
        with (
            mock.patch.object(filesystem.os, "write", return_value=0),
            self.assertRaises(BackendError),
        ):
            self.cas.put(b"no progress")
        self.assertEqual(list(self.root.rglob(".pending-*")), [])

    def test_concurrent_publication_verifies_winners_actual_bytes(self) -> None:
        from coding_adventures_content_addressable_storage import filesystem

        def winner(source: str, destination: str, **kwargs: object) -> None:
            directory = kwargs["dst_dir_fd"]
            fd = os.open(
                destination,
                os.O_WRONLY | os.O_CREAT | os.O_EXCL,
                0o600,
                dir_fd=directory,
            )
            try:
                os.write(fd, b"other writer's corrupt payload")
            finally:
                os.close(fd)
            raise FileExistsError(destination)

        with (
            mock.patch.object(filesystem.os, "link", side_effect=winner),
            self.assertRaises(CorruptObject),
        ):
            self.cas.put(b"requested payload")
        path = self.root / "sha256" / SHA256.digest(b"requested payload").hex
        self.assertEqual(path.read_bytes(), b"other writer's corrupt payload")
        self.assertEqual(list(self.root.rglob(".pending-*")), [])

    def test_namespace_replacement_refuses_publication(
        self,
    ) -> None:
        from coding_adventures_content_addressable_storage import filesystem

        real_sync = filesystem.os.fsync
        outside = self.root / "outside"
        outside.mkdir()

        def replace_namespace(fd: int) -> None:
            real_sync(fd)
            (self.root / "sha256").rename(self.root / "retired")
            (self.root / "sha256").symlink_to(outside, target_is_directory=True)

        with (
            mock.patch.object(filesystem.os, "fsync", side_effect=replace_namespace),
            self.assertRaisesRegex(BackendError, "namespace binding changed"),
        ):
            self.cas.put(b"must not publish through replacement")
        self.assertEqual(list(outside.iterdir()), [])
        self.assertEqual(list((self.root / "retired").iterdir()), [])

    def test_uncertain_pending_name_is_preserved_instead_of_deleted(self) -> None:
        from coding_adventures_content_addressable_storage import filesystem

        real_sync = filesystem.os.fsync
        unknown = []

        def replace_pending(fd: int) -> None:
            real_sync(fd)
            pending = next((self.root / "sha256").glob(".pending-*"))
            pending.rename(self.root / "preserved-original")
            pending.write_bytes(b"unidentified replacement")
            unknown.append(pending)

        with (
            mock.patch.object(filesystem.os, "fsync", side_effect=replace_pending),
            self.assertRaisesRegex(BackendError, "binding changed"),
        ):
            self.cas.put(b"owned source")
        self.assertEqual(unknown[0].read_bytes(), b"unidentified replacement")
        self.assertEqual(
            (self.root / "preserved-original").read_bytes(), b"owned source"
        )
        self.assertFalse(
            (self.root / "sha256" / SHA256.digest(b"owned source").hex).exists()
        )

    def test_unbounded_or_unstable_existing_bytes_are_not_accepted(self) -> None:
        from coding_adventures_content_addressable_storage import filesystem

        address = self.cas.put(b"original")
        path = self.root / "sha256" / address.hex
        path.chmod(0o600)
        real_read = filesystem.os.read
        changed = False

        def mutate_during_read(fd: int, size: int) -> bytes:
            nonlocal changed
            result = real_read(fd, size)
            if not changed:
                changed = True
                path.write_bytes(b"different size and content")
            return result

        with (
            mock.patch.object(filesystem.os, "read", side_effect=mutate_during_read),
            self.assertRaises(CorruptObject),
        ):
            self.cas.get(address)
        path.write_bytes(bytes((1 << 20) + 1))
        with self.assertRaises(ObjectTooLarge):
            self.cas.get(address)


if __name__ == "__main__":
    unittest.main()
