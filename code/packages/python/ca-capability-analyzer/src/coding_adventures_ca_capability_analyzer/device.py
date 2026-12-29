"""Device capability detection (Spec 13, "Device categories"; slice S3).

``scanner.py`` answers "what OS authority does this code use?".  This module
answers a second question: "does it reach a *device*?" -- a speaker, the
clipboard or a serial port.

Device findings start **report-only**: they are printed as *not passed*, but do
not change the exit status until slice S5.  Keeping them in a separate pass,
with a separate result list, means the enforced rules cannot be disturbed.

::

    import sounddevice            -> audio:write
    pyperclip.copy(text)          -> clipboard:write
    subprocess.run(["pbcopy"])    -> clipboard:write
    subprocess.run([program])     -> UNRESOLVED   (never a clean pass)

The pass is a pure function of a parsed tree: it reads no files and imports
nothing it analyses.  It walks with ``ast.walk``, which does not recurse, and
runs only after ``scanner.py`` has enforced its node limit.
"""

from __future__ import annotations

import ast
from collections.abc import Iterable, Mapping
from types import MappingProxyType

from coding_adventures_ca_capability_analyzer.types import DeviceFinding

AUDIO: tuple[str, ...] = ("audio:write",)
CLIPBOARD_BOTH: tuple[str, ...] = ("clipboard:read", "clipboard:write")
SERIAL: tuple[str, ...] = ("serial:read", "serial:write")

# The Spec 13 module list, by top-level package name.
DEVICE_MODULES: Mapping[str, tuple[str, ...]] = MappingProxyType(
    {
        "audio_device_sink": AUDIO,
        "sounddevice": AUDIO,
        "pyaudio": AUDIO,
        "simpleaudio": AUDIO,
        "winsound": AUDIO,
        "pyperclip": CLIPBOARD_BOTH,
        "serial": SERIAL,
    }
)

# pyperclip's module functions establish the action on their own.
_PYPERCLIP_ACTIONS: Mapping[str, str] = MappingProxyType(
    {
        "copy": "clipboard:write",
        "paste": "clipboard:read",
        "waitForPaste": "clipboard:read",
        "waitForNewPaste": "clipboard:read",
    }
)

# Tk clipboard calls, matched on any receiver (the widget is often passed in
# from a module this file never imports).
_TK_METHODS: Mapping[str, str] = MappingProxyType(
    {
        "clipboard_get": "clipboard:read",
        "clipboard_append": "clipboard:write",
        "clipboard_clear": "clipboard:write",
    }
)

# Calls that load a module by name, including an injected ``load_module``.
_IMPORTERS = frozenset({"import_module", "load_module", "_load_module", "__import__"})

# Functions that start a process, mapped to the index of the program argument.
_SPAWN_FUNCTIONS: Mapping[str, int] = MappingProxyType(
    {
        "subprocess.run": 0,
        "subprocess.Popen": 0,
        "subprocess.call": 0,
        "subprocess.check_call": 0,
        "subprocess.check_output": 0,
        "asyncio.create_subprocess_exec": 0,
        "asyncio.subprocess.create_subprocess_exec": 0,
        "pty.spawn": 0,
        "os.posix_spawn": 0,
        "os.posix_spawnp": 0,
        **{f"os.exec{kind}": 0 for kind in ("l", "le", "lp", "lpe", "v", "ve")},
        **{f"os.exec{kind}": 0 for kind in ("vp", "vpe")},
        **{f"os.spawn{kind}": 1 for kind in ("l", "le", "lp", "lpe", "v", "ve")},
        **{f"os.spawn{kind}": 1 for kind in ("vp", "vpe")},
    }
)

# Functions whose argument is always a shell string.
_SHELL_FUNCTIONS = frozenset(
    {
        "os.system",
        "os.popen",
        "os.startfile",
        "subprocess.getoutput",
        "subprocess.getstatusoutput",
        "asyncio.create_subprocess_shell",
        "asyncio.subprocess.create_subprocess_shell",
    }
)

# Modules that can start a process or load a module. Handed on as a value, or
# asked for a computed attribute, one could be used for anything.
_PROCESS_MODULES = frozenset(
    {"os", "subprocess", "asyncio", "asyncio.subprocess", "importlib", "pty"}
    | {"shutil"}
)
_LOADERS = frozenset({"importlib.import_module", "__import__"})
_GETATTR = frozenset({"getattr", "builtins.getattr"})
_PROBES = frozenset({"hasattr", "builtins.hasattr"}) | _GETATTR

_MAX_EVIDENCE = 120

# Attributes that hand out any member of the object they are read from.
_REFLECTION = frozenset({"__dict__", "__getattribute__"})
_SCOPES = frozenset({"globals", "locals", "builtins.globals", "builtins.locals"})
# With no argument, ``vars()`` is ``locals()``.
_VARS = frozenset({"vars", "builtins.vars"})


def _canonical(name: str) -> str:
    """``subprocess.os`` and the ``posix`` / ``nt`` modules are ``os``."""
    if name == "subprocess.os" or name.startswith("subprocess.os."):
        name = name[len("subprocess.") :]
    head, dot, rest = name.partition(".")
    return f"os{dot}{rest}" if head in ("posix", "nt") else name


def printable_evidence(text: str) -> str:
    """One printable line of at most 120 characters.

    Messages quote literals from the analysed source, which must not be able to
    forge a line of the report.  Only a bounded prefix is examined.
    """
    out = "".join(
        char if char.isprintable() else char.encode("unicode_escape").decode()
        for char in text[: _MAX_EVIDENCE + 1]
    )
    if len(out) <= _MAX_EVIDENCE and len(text) <= _MAX_EVIDENCE + 1:
        return out
    return out[: _MAX_EVIDENCE - 3] + "..."

# Programs whose work is described by their arguments, which are not parsed.
# ``env`` launches a program named in its arguments (a conservative choice).
_SHELLS = frozenset(
    {"sh", "bash", "dash", "zsh", "ksh", "fish", "csh", "tcsh"}
    | {"cmd", "powershell", "pwsh", "env", "busybox"}
)


def helper_program(
    path: str, args: Iterable[str] | None
) -> tuple[tuple[str, ...], bool]:
    """The pairs a literal program name reaches, and whether it is opaque.

    Path-qualified names are matched by basename.  ``args`` holds the literal
    arguments, or None when any of them is computed.
    """
    name = path.replace("\\", "/").rsplit("/", 1)[-1].lower().removesuffix(".exe")
    if name in ("pbcopy", "wl-copy"):
        return ("clipboard:write",), False
    if name in ("pbpaste", "wl-paste"):
        return ("clipboard:read",), False
    if name in ("xclip", "xsel"):
        # The arguments choose; only explicit literal flags narrow the answer.
        flags = set(args) if args is not None else set()
        out = bool(flags & {"-o", "-out", "--output"})
        inp = bool(flags & {"-i", "-in", "--input"})
        if out and not inp:
            return ("clipboard:read",), False
        if inp and not out:
            return ("clipboard:write",), False
        return CLIPBOARD_BOTH, False
    if name in ("afplay", "aplay", "say"):
        return AUDIO, False
    if name == "notify-send":
        return ("notification:write",), False
    if name == "osascript":
        # A script can do far more than show a notification.
        return ("notification:write",), True
    return (), name in _SHELLS


def _literal(node: ast.AST | None) -> str | None:
    if isinstance(node, ast.Constant) and isinstance(node.value, str):
        return node.value
    return None


def _keyword(call: ast.Call, name: str) -> ast.expr | None:
    return next((kw.value for kw in call.keywords if kw.arg == name), None)


class _DeviceScan:
    def __init__(self, tree: ast.AST, filename: str) -> None:
        self.filename = filename
        self.nodes = list(ast.walk(tree))
        self.findings: list[DeviceFinding] = []
        self._seen: set[tuple[int, int, str | None]] = set()
        self.names: dict[str, str] = {}
        # Modules imported with ``*``: their names appear bare.
        self.stars: set[str] = set()
        # Call nodes that are themselves called: ``getattr(os, "system")(..)``.
        self.called: set[int] = set()
        # Names bound to whatever an importer returned.
        self.loaded: set[str] = set()
        # Importer calls whose result is bound, dropped or reached into.
        self.kept: set[int] = set()
        # pyperclip: the actions established, and where it was first imported.
        self.pyperclip_site: ast.AST | None = None
        self.pyperclip_actions: dict[str, ast.AST] = {}
        self.pyperclip_unknown = False
        self.has_pyperclip = False

    def add(self, node: ast.AST, capability: str | None, message: str) -> None:
        line = getattr(node, "lineno", 1)
        col = getattr(node, "col_offset", 0)
        if (line, col, capability) in self._seen:
            return
        self._seen.add((line, col, capability))
        self.findings.append(
            DeviceFinding(
                self.filename, line, col, capability, printable_evidence(message)
            )
        )

    def resolve(self, node: ast.AST) -> str | None:
        """``a.b.c`` with its head replaced by what it was imported as.

        ``getattr(a, "b")`` with a literal name reads as ``a.b``, and
        ``import_module("a")`` as ``a``.
        """
        parts: list[str] = []
        while True:
            if isinstance(node, ast.Attribute):
                parts.append(node.attr)
                node = node.value
                continue
            if (
                isinstance(node, ast.Call)
                and isinstance(node.func, ast.Name)
                and self.names.get(node.func.id, node.func.id) in _GETATTR
                and len(node.args) >= 2
                and (name := _literal(node.args[1])) is not None
            ):
                parts.append(name)
                node = node.args[0]
                continue
            break
        module = self.imported_module(node)
        if module is not None:
            parts.append(module)
        elif not isinstance(node, ast.Name):
            return None
        elif node.id not in self.names:
            parts.append(node.id)
            return ".".join(reversed(parts))
        else:
            parts.append(self.names[node.id])
        # Only what is known to be a module has another spelling.
        return _canonical(".".join(reversed(parts)))

    def imported_module(self, node: ast.AST) -> str | None:
        """The module a call to an importer returns, when its name is literal."""
        if not isinstance(node, ast.Call):
            return None
        func = node.func
        if isinstance(func, ast.Name):
            importer = self.names.get(func.id, func.id).rsplit(".", 1)[-1]
        else:
            importer = func.attr if isinstance(func, ast.Attribute) else ""
        if importer not in _IMPORTERS:
            return None
        name = _literal(node.args[0] if node.args else _keyword(node, "name"))
        # ``__import__("a.b")`` returns ``a`` unless a ``fromlist`` is given.
        plain = len(node.args) < 4 and _keyword(node, "fromlist") is None
        if name is not None and importer == "__import__" and plain:
            return name.split(".", 1)[0]
        return name

    def sensitive(self, node: ast.AST) -> str | None:
        """What to call ``node`` if looking inside it could reach a device."""
        resolved = self.resolve(node) or ""
        if resolved in _PROCESS_MODULES or resolved.split(".", 1)[0] in DEVICE_MODULES:
            return resolved
        if self.imported_module(node) is not None:
            return resolved
        if isinstance(node, ast.Name) and node.id in self.loaded:
            return resolved
        return None

    def module(self, name: str, node: ast.AST) -> None:
        """A module named by an import statement or a literal importer call."""
        top = name.split(".", 1)[0]
        if top == "pyperclip":
            self.pyperclip_site = self.pyperclip_site or node
            return
        for capability in DEVICE_MODULES.get(top, ()):
            self.add(node, capability, f"device module '{name}'")

    def collect_imports(self) -> None:
        for node in self.nodes:
            if isinstance(node, ast.Import):
                for alias in node.names:
                    # ``import a.b`` binds ``a``; ``import a.b as c`` binds a.b.
                    bound = alias.asname or alias.name.split(".", 1)[0]
                    self.names[bound] = alias.name if alias.asname else bound
                    self.module(alias.name, node)
            elif isinstance(node, ast.ImportFrom) and node.level == 0 and node.module:
                for alias in node.names:
                    if alias.name == "*":
                        # Other modules bind nothing this pass looks for, and
                        # keeping them would make every bare name cost more.
                        star = _canonical(node.module)
                        if star in _PROCESS_MODULES or star in DEVICE_MODULES:
                            self.stars.add(star)
                        continue
                    full = f"{node.module}.{alias.name}"
                    self.names[alias.asname or alias.name] = full
                self.module(node.module, node)
        # ``sink = import_module("x")`` binds ``sink`` to the module.
        for node in self.nodes:
            if isinstance(node, ast.Assign) and isinstance(node.value, ast.Call):
                name = self.imported_module(node.value)
                for target in node.targets:
                    if name and isinstance(target, ast.Name):
                        self.names[target.id] = name
                        self.loaded.add(target.id)
                if all(isinstance(t, ast.Name) for t in node.targets):
                    self.kept.add(id(node.value))
        # A bare ``pyperclip.copy`` means nothing unless the module was bound.
        self.has_pyperclip = any(
            name.split(".", 1)[0] == "pyperclip" for name in self.names.values()
        )

    def run(self) -> list[DeviceFinding]:
        self.collect_imports()
        # Names in annotations name a shape, not a use; names in call position
        # are handled by ``call``; the value of an attribute is handled whole.
        skipped: set[int] = set()
        for node in self.nodes:
            annotations: list[ast.AST] = []
            if isinstance(node, (ast.arg, ast.AnnAssign)) and node.annotation:
                annotations.append(node.annotation)
            elif (
                isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef))
                and node.returns
            ):
                annotations.append(node.returns)
            for annotation in annotations:
                skipped.update(id(child) for child in ast.walk(annotation))
            if isinstance(node, (ast.Expr, ast.Attribute)):
                self.kept.add(id(node.value))
            if isinstance(node, ast.Call):
                skipped.add(id(node.func))
                self.called.add(id(node.func))
                if node.args and self.resolve(node.func) in _PROBES:
                    skipped.add(id(node.args[0]))
                    self.kept.add(id(node.args[0]))
            elif isinstance(node, ast.Attribute):
                skipped.add(id(node.value))
        for node in self.nodes:
            if isinstance(node, ast.Attribute) and node.attr in _REFLECTION:
                self.namespace(node, node.value)
            elif isinstance(node, ast.Subscript):
                self.scope_lookup(node)
            if isinstance(node, ast.Call):
                self.call(node)
            elif (
                isinstance(node, (ast.Name, ast.Attribute))
                and isinstance(node.ctx, ast.Load)
                and id(node) not in skipped
            ):
                self.reference(node)
        self.finish_pyperclip()
        return sorted(
            self.findings,
            key=lambda f: (f.line, f.col, f.capability or "", f.message),
        )

    def reference(self, node: ast.AST) -> None:
        """A value used without being called: it may escape anywhere."""
        resolved = self.resolve(node) or ""
        head = node
        while isinstance(head, ast.Attribute):
            head = head.value
        # Only an imported name is the module; a local called ``pty`` is not.
        imported = isinstance(head, ast.Name) and head.id in self.names
        if self.runs(resolved) or (imported and resolved in _PROCESS_MODULES):
            self.add(node, None, f"'{resolved}' is passed around as a value")
        elif self.starred(node):
            self.add(node, None, "a name from a star import is passed around")
        elif self.has_pyperclip and resolved.split(".", 1)[0] == "pyperclip":
            self.pyperclip_use(node, resolved)

    def runs(self, resolved: str) -> bool:
        """Is this a function that starts a process or loads a module?"""
        return (
            resolved in _SPAWN_FUNCTIONS
            or resolved in _SHELL_FUNCTIONS
            or resolved in _LOADERS
        )

    def starred(self, node: ast.AST) -> bool:
        """A bare name that a star import of a process module may have bound."""
        return (
            isinstance(node, ast.Name)
            and node.id not in self.names
            and any(self.runs(f"{module}.{node.id}") for module in self.stars)
        )

    def namespace(self, node: ast.AST, module: ast.AST) -> None:
        """``m.__dict__`` or ``vars(m)``: any member can be taken from it."""
        name = self.sensitive(module)
        if name is not None:
            self.add(node, None, f"the namespace of '{name}' is read")

    def scope_lookup(self, node: ast.Subscript) -> None:
        """``globals()["os"]``: an imported module taken by its name."""
        table = node.value
        if not isinstance(table, ast.Call):
            return
        func = self.resolve(table.func) or ""
        if func not in _SCOPES and not (func in _VARS and not table.args):
            return
        key = _literal(node.slice)
        computed = not isinstance(node.slice, ast.Constant)
        named = key in self.names and self.sensitive(ast.Name(id=key)) is not None
        if computed or named:
            self.add(node, None, "a module is looked up in globals() or locals()")

    def getattr_call(self, node: ast.Call) -> None:
        """``getattr`` on a sensitive module, computed or handed on."""
        if _literal(node.args[1]) in _REFLECTION:
            self.namespace(node, node.args[0])
        if _literal(node.args[1]) is None:
            base = self.sensitive(node.args[0])
            if base is not None:
                self.add(node, None, f"getattr on '{base}' with a computed name")
        elif id(node) not in self.called and self.runs(self.resolve(node) or ""):
            self.add(node, None, "a process function is passed around as a value")

    def pyperclip_use(self, node: ast.AST, resolved: str) -> None:
        action = _PYPERCLIP_ACTIONS.get(resolved.removeprefix("pyperclip."))
        if action:
            self.pyperclip_actions.setdefault(action, node)
        else:
            self.pyperclip_unknown = True

    def finish_pyperclip(self) -> None:
        """Both actions unless every use of the module established its own."""
        site = self.pyperclip_site
        for action, node in self.pyperclip_actions.items():
            self.add(node, action, "pyperclip call")
        if site is not None and (
            self.pyperclip_unknown or not self.pyperclip_actions
        ):
            for capability in CLIPBOARD_BOTH:
                self.add(site, capability, "device module 'pyperclip'")

    def call(self, node: ast.Call) -> None:
        callee = self.resolve(node.func) or ""
        attr = node.func.attr if isinstance(node.func, ast.Attribute) else None
        # The callee's own name, however it was spelt.
        if callee in _GETATTR and len(node.args) >= 2:
            self.getattr_call(node)
            attr = _literal(node.args[1]) or attr
        if callee in ("vars", "builtins.vars") and node.args:
            self.namespace(node, node.args[0])
        loose = self.imported_module(node) is not None and id(node) not in self.kept
        if loose and self.resolve(node) in _PROCESS_MODULES:
            self.add(node, None, "a process module is passed around as a value")
        if self.starred(node.func):
            self.add(node, None, "a call to a name from a star import")
        if attr in _TK_METHODS:
            self.add(node, _TK_METHODS[attr], f"Tk clipboard call '{attr}'")
        if attr == "call" and node.args and _literal(node.args[0]) == "clipboard":
            for capability in CLIPBOARD_BOTH:
                self.add(node, capability, "Tcl clipboard command")
        if self.has_pyperclip and callee.startswith("pyperclip."):
            self.pyperclip_use(node, callee)

        last = attr or callee.rsplit(".", 1)[-1]
        if last in _IMPORTERS:
            first = node.args[0] if node.args else _keyword(node, "name")
            name = _literal(first)
            if name is not None:
                self.module(name, node)
            elif first is not None:
                self.add(node, None, f"'{last}' with a computed module name")
        if callee in _SHELL_FUNCTIONS:
            self.add(node, None, f"'{callee}' runs a shell string")
        elif callee in _SPAWN_FUNCTIONS:
            self.spawn(node, callee)

    def spawn(self, node: ast.Call, callee: str) -> None:
        index = _SPAWN_FUNCTIONS[callee]
        shell = _keyword(node, "shell")
        if shell is not None and not (
            isinstance(shell, ast.Constant) and not shell.value
        ):
            self.add(node, None, f"'{callee}' with shell= runs a shell string")
            return
        command = node.args[index] if len(node.args) > index else None
        command = command or _keyword(node, "args")
        rest: list[ast.expr] = list(node.args[index + 1 :])
        if isinstance(command, (ast.List, ast.Tuple)) and command.elts:
            command, rest = command.elts[0], list(command.elts[1:])
        elif rest and isinstance(rest[0], (ast.List, ast.Tuple)):
            rest = list(rest[0].elts)
        program = _literal(_keyword(node, "executable") or command)
        if program is None:
            self.add(node, None, f"'{callee}' with a program chosen at run time")
            return
        literals = [_literal(arg) for arg in rest]
        args = None if None in literals else [a for a in literals if a is not None]
        pairs, opaque = helper_program(program, args)
        for capability in pairs:
            self.add(node, capability, f"helper program '{program}'")
        # A string holding spaces is a command line on some hosts.
        line_like = isinstance(command, ast.Constant) and " " in program
        if opaque or (line_like and not pairs):
            self.add(node, None, f"'{program}' runs a script or a command line")


def scan_device(tree: ast.AST, filename: str) -> tuple[DeviceFinding, ...]:
    """Every device finding in one parsed module."""
    return tuple(_DeviceScan(tree, filename).run())
