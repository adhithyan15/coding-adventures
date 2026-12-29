# coding-adventures-ca-capability-analyzer

Pure Python static capability analyzer and weakness detector based on the Python Abstract Syntax Tree (`ast`). Conforms to VER00, VER08, and VER15 verified shipping standards. Zero third-party runtime dependencies.

## Manifest loading fails closed

One entry outside the closed Spec 13 taxonomy rejects the whole manifest: an
unknown category or action, an invalid pair such as `audio:read`, a device or
`web-storage:` target outside its grammar, or an unrecognised string. The
legacy string shorthands (for example `fs:read`, `net:client`, `net:socket`,
`process:spawn`, `dynamic:eval`, `regex:re`) and `category:action[:target]`
strings are still accepted. A `web-storage:` declaration never covers a file
access.

## Features

- **Capability Extraction**: Statically discovers OS capability requirements by mapping Python imports and function calls:
  - `fs:read` / `fs:write`: `open`, `io.open`, `pathlib.Path` read/write/open operations.
  - `net:client`: `socket.connect`, `urllib.request`, `http.client`.
  - `net:server`: `socket.bind`, `socket.listen`, `socketserver`, `http.server`.
  - `process:exec`: `subprocess` functions, `os.system`, `os.popen`, `os.spawn*`, `os.exec*`.
  - `ffi:unsafe`: `ctypes` foreign function calls and library loading.
  - `dynamic:eval`: `eval`, `exec`, `compile`, `pickle.loads`, `pickle.load`.
  - `regex:re`: `re` module usage and regex compilation.
- **Fail-Closed Manifest Enforcement**: Compares extracted capabilities against `required_capabilities.json`. Unmanifested capabilities trigger a failure (`CAP001`). Packages without a manifest default to pure computation (zero OS capabilities allowed).
- **Static CWE Detectors**:
  - **CWE-1333**: ReDoS prevention — flags `re` module usage / regex compilation.
  - **CWE-674**: Uncontrolled recursion — detects direct recursion in AST call graphs.
  - **CWE-78**: OS Command Injection — flags dangerous process execution sinks (`os.system`, `subprocess.*`).
  - **CWE-94**: Code Injection — flags dynamic code evaluation sinks (`eval`, `exec`, `compile`, `pickle.loads`).
  - **CWE-22**: Path Traversal — detects directory traversal sequences (`..`) and unvalidated file open calls.
- **CWE-400 Hardening**: Strict directory and AST bounds (`MAX_FILES = 10,000`, `MAX_FILE_BYTES = 10 MiB`, `MAX_AST_NODES = 500,000`), with null-byte and path traversal rejection.
- **CLI and Library APIs**: Programmatic API (`scan_source`, `analyze_package`) and CLI entry point (`ca-capability-analyzer`).

## Device findings (report-only)

The analyzer also looks for code that reaches a device (Spec 13, "Device
categories"). Until slice S5 these findings are printed as `NOT PASSED` and the
exit status is unchanged; `--device-mode enforce` makes them fail.

| Evidence | Pairs |
|---|---|
| `audio_device_sink`, `sounddevice`, `pyaudio`, `simpleaudio`, `winsound`; `afplay`, `aplay`, `say` | `audio:write` |
| `pyperclip`, Tk clipboard calls, `xclip`, `xsel`, `pbcopy`, `pbpaste`, `wl-copy`, `wl-paste` | `clipboard:read` / `clipboard:write`, narrowed where the call or flag says which |
| `serial` (pyserial) | `serial:read`, `serial:write` |
| `notify-send`, `osascript` (also UNRESOLVED) | `notification:write` |

A computed program or module name, a shell string, `env`, and a spawn function
passed around as a value are **UNRESOLVED**: never a clean pass, and no
declaration covers them.
So are a process module (`os`, `subprocess`, `asyncio`, `importlib`, `pty`,
`shutil`) used as a bare value or given a computed `getattr` name, and names
taken from a star import of one. A literal
`import_module` or `__import__` call reads as the module it names, `posix` and
`subprocess.os` read as `os`, and `__dict__`, `vars()` or a computed `getattr`
on a process, device or loaded module is UNRESOLVED. Evidence is escaped and capped at 120
characters.

Limits: programs started through APIs other than `subprocess`, `os`, `asyncio` and
`pty.spawn`, `sys.modules[...]`,
helper names behind wrappers such as `sudo`, and dependencies that reach devices
themselves are not seen.
