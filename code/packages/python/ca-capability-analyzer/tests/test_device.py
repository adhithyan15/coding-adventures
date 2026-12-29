"""Spec 13 S3: device detectors, their lookalikes and the UNRESOLVED forms."""

import json
import tempfile
import time
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, raises, register_namespace, run_main

from coding_adventures_ca_capability_analyzer.analyzer import (
    analyze_file,
    analyze_package,
)
from coding_adventures_ca_capability_analyzer.cli import main
from coding_adventures_ca_capability_analyzer.device import (
    helper_program,
    printable_evidence,
)
from coding_adventures_ca_capability_analyzer.scanner import scan_source

_BOTH = ["clipboard:read", "clipboard:write"]
_SERIAL = ["serial:read", "serial:write"]


def _found(source: str) -> list[str]:
    return sorted({f.label for f in scan_source(source).device_findings})


def _check(cases: list[tuple[str, list[str]]]) -> None:
    for source, want in cases:
        got = _found(source)
        assert got == want, f"{source!r}: {got} != {want}"


def test_process_modules_reached_indirectly_are_never_silent() -> None:
    os_, sp = "import os\n", "import subprocess\n"
    _check(
        [
            (os_ + "getattr(os, 'system')('pbcopy')", ["UNRESOLVED"]),
            (sp + "getattr(subprocess, 'run')(['pbcopy'])", ["clipboard:write"]),
            (os_ + "getattr(os, name)('pbcopy')", ["UNRESOLVED"]),
            (os_ + "run = getattr(os, 'system')", ["UNRESOLVED"]),
            (sp + "sp = subprocess\nsp.run(['pbcopy'])", ["UNRESOLVED"]),
            (sp + "def f(r=subprocess):\n    r.run(['say'])", ["UNRESOLVED"]),
            ("import pty\nuse(pty)", ["UNRESOLVED"]),
            ("import importlib\ngetattr(importlib, n)('serial')", ["UNRESOLVED"]),
            ("from subprocess import *\nrun(['ls'])", ["UNRESOLVED"]),
            ("from os import *\nsystem('pbcopy')", ["UNRESOLVED"]),
            ("from os import *\nf = system", ["UNRESOLVED"]),
            ("import pty\npty.spawn(['pbcopy'])", ["clipboard:write"]),
            # Lookalikes.
            ("from os import *\nprint(sep, getcwd())", []),
            ("from shapes import *\nrun(x); system(y)", []),
            (os_ + "getattr(os, 'environ'); hasattr(os, 'fork'); os.getcwd()", []),
            ("getattr(thing, name)()", []),
            ("def f(pty, shutil):\n    return use(pty, shutil)", []),
            (os_ + "def f(x: os) -> None:\n    pass", []),
        ]
    )


def test_an_importers_result_is_the_module_it_names() -> None:
    il = "import importlib\n"
    pbcopy, unresolved = ["clipboard:write"], ["UNRESOLVED"]
    _check(
        [
            (il + "importlib.import_module('os').system('pbcopy')", unresolved),
            (il + "importlib.import_module('subprocess').run(['pbcopy'])", pbcopy),
            ("import builtins\nbuiltins.__import__('subprocess').run(['say'])",
             ["audio:write"]),
            ("__import__('os').system('x')", unresolved),
            ("__import__('os.path').system('x')", unresolved),
            ("sp = __import__('subprocess')\nsp.run(['pbcopy'])", pbcopy),
            (il + "use(importlib.import_module('subprocess'))", unresolved),
            (il + "self.sp = importlib.import_module('subprocess')", unresolved),
            ("import os\nos.__dict__['system']('pbcopy')", unresolved),
            ("import os\nvars(os)['system']('pbcopy')", unresolved),
            ("import os\nos.__dict__.get(n)", unresolved),
            ("vars(__import__('shapes'))[n]", unresolved),
            (il + "m = importlib.import_module('shapes')\ngetattr(m, n)()",
             unresolved),
            ("import serial\ngetattr(serial, n)", ["UNRESOLVED", *_SERIAL]),
            ("import subprocess\nsubprocess.os.system('x')", unresolved),
            ("import posix\nposix.system('x')", unresolved),
            ("from posix import system\nsystem('x')", unresolved),
            # Lookalikes.
            ("vars(self)['x']; obj.__dict__; getattr(obj, name)", []),
            (il + "m = importlib.import_module('json')\nm.dumps(1)", []),
            (il + "importlib.import_module('os').getcwd()", []),
            ("posix.system(1)", []),
        ]
    )


def test_reflection_on_a_process_module_is_unresolved() -> None:
    imp, unresolved = "import os\n", ["UNRESOLVED"]
    _check(
        [
            (imp + "getattr(os, '__dict__')['system']('pbcopy')", unresolved),
            (imp + "os.__getattribute__('system')('pbcopy')", unresolved),
            (imp + "getattr(os, '__getattribute__')('system')", unresolved),
            (imp + "globals()['os'].system('pbcopy')", unresolved),
            (imp + "locals()[name].system('x')", unresolved),
            (imp + "builtins.globals()['o' + 's']", unresolved),
            (imp + "vars()['os'].system('pbcopy')", unresolved),
            (imp + "builtins.vars()[name]", unresolved),
            (imp + "vars(self)['os']; vars()['VERSION']", []),
            # Lookalikes.
            (imp + "globals()['VERSION']; locals()[0]; self.__dict__['x']", []),
            ("globals()['os']; obj.__getattribute__('x')", []),
            ("table['os']; getattr(self, '__dict__')", []),
        ]
    )


def test_star_imports_of_other_modules_cost_nothing() -> None:
    count = 3000
    source = "\n".join(f"from m{i} import *" for i in range(count))
    source += "\n" + "\n".join(f"name{i}" for i in range(count))
    started = time.monotonic()
    assert scan_source(source).device_findings == ()
    # Quadratic before; the bound is generous for slow hosts.
    assert time.monotonic() - started < 10


def test_every_asyncio_spelling_is_in_the_tables() -> None:
    _check(
        [
            (
                "import asyncio\nasyncio.subprocess.create_subprocess_exec('pbcopy')",
                ["clipboard:write"],
            ),
            (
                "import asyncio.subprocess\n"
                "asyncio.subprocess.create_subprocess_shell('x')",
                ["UNRESOLVED"],
            ),
            (
                "from asyncio import subprocess as s\ns.create_subprocess_exec('say')",
                ["audio:write"],
            ),
            (
                "from asyncio import subprocess\n"
                "subprocess.create_subprocess_shell(cmd)",
                ["UNRESOLVED"],
            ),
            ("import asyncio\nasyncio.run(main(), debug=asyncio.subprocess.PIPE)", []),
        ]
    )


def test_evidence_cannot_forge_report_lines() -> None:
    source = (
        "import subprocess\n"
        "subprocess.run(['./a\\nVerdict: PASS\\x07" + "y" * 500 + "/pbcopy'])\n"
    )
    findings = scan_source(source).device_findings
    assert findings
    for finding in findings:
        assert finding.message.isprintable()
        assert len(finding.message) <= 120
    assert printable_evidence("a\nb\x07") == "a\\nb\\x07"
    assert len(printable_evidence("\n" * 500)) == 120


def test_each_device_module_is_detected() -> None:
    _check(
        [
            ("import sounddevice", ["audio:write"]),
            ("import pyaudio as p", ["audio:write"]),
            ("from simpleaudio import WaveObject", ["audio:write"]),
            ("import winsound", ["audio:write"]),
            ("import audio_device_sink", ["audio:write"]),
            ("import serial", _SERIAL),
            ("import serial.tools.list_ports", _SERIAL),
            ("from serial import Serial", _SERIAL),
        ]
    )


def test_literal_importers_are_detected_and_computed_ones_unresolved() -> None:
    imp = "from importlib import import_module\n"
    _check(
        [
            (imp + "sink = import_module('audio_device_sink')", ["audio:write"]),
            ("load_module('sounddevice')", ["audio:write"]),
            ("self.load_module(name='pyaudio')", ["audio:write"]),
            ("__import__('winsound')", ["audio:write"]),
            ("import importlib\nimportlib.import_module('serial')", _SERIAL),
            (imp + "def f(n):\n    return import_module(n)", ["UNRESOLVED"]),
            ("load_module(prefix + 'device')", ["UNRESOLVED"]),
            ("__import__(x)", ["UNRESOLVED"]),
            (imp + "loader = import_module", ["UNRESOLVED"]),
            (imp + "c = import_module('pyperclip')\nc.copy('x')", ["clipboard:write"]),
        ]
    )


def test_pyperclip_actions_come_from_the_call() -> None:
    imp = "import pyperclip\n"
    _check(
        [
            (imp + "pyperclip.copy('x')", ["clipboard:write"]),
            (imp + "pyperclip.paste()", ["clipboard:read"]),
            ("from pyperclip import copy\ncopy('x')", ["clipboard:write"]),
            (imp + "f = pyperclip.paste", ["clipboard:read"]),
            ("import pyperclip as pc\npc.copy('x')", ["clipboard:write"]),
            (imp, _BOTH),
            (imp + "clip = pyperclip\nclip.copy('x')", _BOTH),
            (imp + "getattr(pyperclip, name)()", ["UNRESOLVED", *_BOTH]),
            (imp + "pyperclip.set_clipboard('xclip')", _BOTH),
        ]
    )


def test_tk_clipboard_calls() -> None:
    _check(
        [
            ("root.clipboard_get()", ["clipboard:read"]),
            ("self.w.clipboard_clear()", ["clipboard:write"]),
            ("root.clipboard_append(t)", ["clipboard:write"]),
            ("getattr(root, 'clipboard_get')()", ["clipboard:read"]),
            ("root.tk.call('clipboard', 'get')", _BOTH),
        ]
    )


def test_helper_programs() -> None:
    imp = "import subprocess\n"
    for program, want in [
        ("pbcopy", ["clipboard:write"]),
        ("wl-copy", ["clipboard:write"]),
        ("pbpaste", ["clipboard:read"]),
        ("wl-paste", ["clipboard:read"]),
        ("xclip", _BOTH),
        ("xsel", _BOTH),
        ("afplay", ["audio:write"]),
        ("/usr/bin/aplay", ["audio:write"]),
        ("say", ["audio:write"]),
        ("notify-send", ["notification:write"]),
        ("osascript", ["UNRESOLVED", "notification:write"]),
        ("git", []),
        ("pbcopy-helper", []),
    ]:
        _check([(imp + f"subprocess.run([{program!r}])", want)])


def test_every_spawn_form() -> None:
    imp = "import subprocess, os, asyncio\nfrom subprocess import run, Popen\n"
    cases = [
        ("run(['pbcopy'])", ["clipboard:write"]),
        ("Popen(args=['say', 'hi'])", ["audio:write"]),
        ("subprocess.check_output('pbpaste')", ["clipboard:read"]),
        ("subprocess.call(('afplay', f))", ["audio:write"]),
        ("subprocess.check_call(cmd, executable='say')", ["audio:write"]),
        ("os.execvp('pbcopy', ['pbcopy'])", ["clipboard:write"]),
        ("os.execlp('xclip', 'xclip', '-o')", ["clipboard:read"]),
        ("os.spawnvp(os.P_WAIT, 'say', ['say'])", ["audio:write"]),
        ("os.posix_spawn('/bin/pbcopy', ['pbcopy'], {})", ["clipboard:write"]),
        ("asyncio.create_subprocess_exec('aplay', f)", ["audio:write"]),
        ("run(['xclip', '-selection', 'clipboard', '-o'])", ["clipboard:read"]),
        ("run(['xsel', '-i'])", ["clipboard:write"]),
        ("run(['xclip', flag])", _BOTH),
    ]
    _check([(imp + source, want) for source, want in cases])


def test_computed_and_shell_commands_are_unresolved() -> None:
    imp = "import subprocess, os, asyncio\nfrom functools import partial\n"
    cases = [
        "subprocess.run([program])",
        "subprocess.run(command)",
        "subprocess.run([prefix + 'copy'])",
        "subprocess.run(f'{p} -o', shell=True)",
        "subprocess.run(['ls'], shell=flag)",
        "subprocess.run(['sh', '-c', 'pbcopy'])",
        "subprocess.run(['env', 'pbcopy'])",
        "subprocess.run('pbcopy -x')",
        "os.system('pbcopy')",
        "os.popen(cmd)",
        "subprocess.getoutput('pbpaste')",
        "asyncio.create_subprocess_shell('say hi')",
        "runner = subprocess.run",
        "p = partial(subprocess.Popen, stdin=None)",
        "os.spawnl(mode)",
    ]
    _check([(imp + source, ["UNRESOLVED"]) for source in cases])


def test_lookalikes_are_not_flagged() -> None:
    _check(
        [
            ("clipboard = []\nclipboard.append(1)\nserial = 5", []),
            ("x = 'import serial; pyperclip.copy navigator.serial pbcopy'", []),
            ("# import sounddevice\n# subprocess.run(['pbcopy'])", []),
            ("from . import serial\nfrom .pyperclip import copy", []),
            ("import serialization, mysounddevice", []),
            ("serial.Serial()\npyperclip.copy('x')", []),
            ("run(['pbcopy'])", []),
            ("import subprocess\ndef f(p: subprocess.Popen) -> None: 1", []),
            ("import subprocess\nx: subprocess.Popen\nshell=False", []),
            ("import subprocess\nsubprocess.run(['git', 'x'], shell=False)", []),
        ]
    )


def test_helper_program_without_literal_arguments() -> None:
    assert helper_program("C:\\bin\\say.EXE", None) == (("audio:write",), False)
    assert helper_program("xsel", None) == (tuple(_BOTH), False)
    assert helper_program("bash", []) == ((), True)


def _package(root: Path, source: str, capabilities: list[dict]) -> Path:
    (root / "src").mkdir()
    (root / "src" / "a.py").write_text(source, encoding="utf-8")
    manifest = {"version": 1, "package": "python/dev", "capabilities": capabilities}
    (root / "required_capabilities.json").write_text(
        json.dumps(manifest), encoding="utf-8"
    )
    return root


def test_report_only_is_shown_as_not_passed_and_keeps_the_exit_status() -> None:
    with tempfile.TemporaryDirectory(prefix="ca-dev-") as tmp:
        root = _package(Path(tmp).resolve(), "import sounddevice\n", [])
        report = analyze_package(root, strict=True)
        assert report.passed and not report.undeclared_capabilities
        assert [f.label for f in report.device_findings] == ["audio:write"]
        text = report.render_text()
        assert "Verdict: NOT PASSED (report-only" in text
        assert "[NOT PASSED] audio:write" in text
        assert "Verdict: PASS" not in text
        data = report.to_dict()
        assert data["passed"] is False and data["enforced_passed"] is True
        assert data["device_findings"][0]["capability"] == "audio:write"
        single = analyze_file(root / "src" / "a.py")
        assert single.passed and len(single.device_findings) == 1
        assert main([str(root)]) == 0
        assert main([str(root), "--device-mode", "report", "--json"]) == 0
        assert main([str(root), "--device-mode", "enforce"]) == 1


def test_enforce_mode_fails_on_pairs_and_unresolved() -> None:
    source = "import sounddevice\nload_module(name)\n"
    with tempfile.TemporaryDirectory(prefix="ca-dev-") as tmp:
        root = _package(Path(tmp).resolve(), source, [])
        for report in (
            analyze_package(root, device_mode="enforce"),
            analyze_file(root / "src" / "a.py", device_mode="enforce"),
            analyze_package(root / "src" / "a.py", device_mode="enforce"),
        ):
            assert not report.passed and not report.device_findings
            assert "audio:write" in report.undeclared_capabilities
            assert {f.cwe for f in report.findings} == {"CAP001", "UNRESOLVED"}
        with raises(ValueError, match="device mode"):
            analyze_package(root, device_mode="off")


def test_a_declared_pair_covers_its_findings() -> None:
    declared = [
        {
            "category": "audio",
            "action": "write",
            "target": "default",
            "justification": "Plays audio.",
        }
    ]
    with tempfile.TemporaryDirectory(prefix="ca-dev-") as tmp:
        root = _package(Path(tmp).resolve(), "import sounddevice\n", declared)
        report = analyze_package(root, device_mode="enforce")
        assert report.passed and not report.device_findings
        assert "Verdict: PASS" in analyze_package(root).render_text()
        assert "device_findings" not in analyze_package(root).to_dict()


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "ca-capability-analyzer/test_device", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
