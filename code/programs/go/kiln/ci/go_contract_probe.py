"""KILN09's fixed experiment over byte values and four injected runner ports.

This module performs no host I/O. The compiler's full archive, rather than a
signature sketch or its short embedded linker fingerprint, is the contract we
compare. Equality licenses only the explicit baseline substitution in this one
experiment. Provider compilation, linking and execution always happen again.
"""

from dataclasses import dataclass
import hashlib
import json
from typing import Protocol

from compiler_contract import CompileContext, can_reuse

CASE_NAMES = ("baseline", "scalar_body", "inline_body", "generic_body",
              "exported_constant", "exported_layout")


@dataclass(frozen=True)
class SplitArtifacts:
    compiler: bytes
    linker: bytes


@dataclass(frozen=True)
class ExecutionResult:
    exit_code: int
    stdout: bytes
    stderr: bytes


class ProbeFailure(ValueError):
    """A failed obligation stops the experiment; its code contains no payload."""

    def __init__(self, code, case=None):
        self.code, self.case = code, case
        super().__init__(code + (f" [{case}]" if case else ""))


class LinkFailure(ProbeFailure):
    def __init__(self, result):
        self.result = result
        super().__init__("link_failure")


class FixtureRunner(Protocol):
    """An explicit fixture binding, never an ambient process service."""

    def compile_provider(self, source: bytes, context: CompileContext) -> SplitArtifacts: ...
    def compile_consumer(self, source: bytes, provider_compiler: bytes,
                         context: CompileContext) -> SplitArtifacts: ...
    def link(self, consumer_linker: bytes, provider_linker: bytes,
             runtime_archives: tuple, link_settings: tuple) -> bytes: ...
    def execute(self, executable: bytes) -> ExecutionResult: ...


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def fact(data):
    if type(data) is not bytes or not 0 < len(data) <= 64 << 20:
        raise ProbeFailure("invalid_artifact")
    return {"size": len(data), "sha256": digest(data)}


def fixture_text(value, limit, *, empty=False):
    # UTF-8 cannot be shorter than the codepoint count. Refuse large text
    # before encoding, then admit the bounded exact encoding and surrogates.
    if type(value) is not str or len(value) > limit or (not value and not empty):
        raise ProbeFailure("invalid_fixture_text")
    try:
        data = value.encode("utf-8")
    except UnicodeError as error:
        raise ProbeFailure("invalid_fixture_utf8") from error
    if len(data) > limit:
        raise ProbeFailure("invalid_fixture_text")
    return data


def admit_execution(value):
    if (type(value) is not ExecutionResult or type(value.exit_code) is not int
            or not -255 <= value.exit_code <= 255
            or type(value.stdout) is not bytes or type(value.stderr) is not bytes
            or len(value.stdout) > 1 << 20 or len(value.stderr) > 1 << 20):
        raise ProbeFailure("invalid_execution_witness")
    return value


def sources(fixture):
    """Materialize six independent, equal-length changes from one template."""
    if (type(fixture) is not dict or set(fixture) != {"schema", "note", "provider", "consumer", "cases"}
            or fixture["schema"] != "kiln-go-contract-fixture/1"
            or type(fixture["cases"]) is not list or len(fixture["cases"]) != 6):
        raise ProbeFailure("invalid_fixture")
    fixture_text(fixture["note"], 1024)
    provider, consumer = fixture["provider"], fixture["consumer"]
    fixture_text(provider, 64 << 10)
    fixture_text(consumer, 64 << 10)
    result = {}
    for index, case in enumerate(fixture["cases"]):
        if (type(case) is not dict or set(case) != {"name", "old", "new", "stderr"}
                or case["name"] != CASE_NAMES[index]
                or any(type(case[key]) is not str for key in ("old", "new", "stderr"))):
            raise ProbeFailure("invalid_fixture_case")
        old, new = case["old"], case["new"]
        old_bytes = fixture_text(old, 64 << 10, empty=True)
        new_bytes = fixture_text(new, 64 << 10, empty=True)
        fixture_text(case["stderr"], 1024)
        if index == 0:
            if old or new:
                raise ProbeFailure("invalid_baseline_edit")
            changed = provider
        else:
            if not old or provider.count(old) != 1 or len(old_bytes) != len(new_bytes):
                raise ProbeFailure("invalid_fixture_edit", case["name"])
            changed = provider.replace(old, new, 1)
        result[case["name"]] = changed.encode()
    return result


def context_fact(context):
    """A descriptive identity; can_reuse itself compares complete byte values."""
    return {
        "compiler": fact(context.compiler), "argv": context.argv,
        "package": context.package, "target": context.target,
        "environment": context.environment, "importcfg_sha256": digest(context.importcfg),
        "sources": {name: {"size": len(data), "sha256": digest(data)}
                    for name, data in context.sources},
        "archives": {name: fact(data) for name, data in context.archives},
    }


def run_probe(fixture, runner, provider_contexts, consumer_context, runtime_archives, link_settings):
    """Run only the six reviewed transitions; a recording fake is not evidence.

    Each runner port corresponds to exactly one command. Native discovery is
    command zero; this data-only trace numbers the subsequent fixed operations.
    The native adapter retains the actual argv/status/streams for each ordinal.
    """
    variants = sources(fixture)
    rows, trace = [], []
    baseline_provider = baseline_consumer = None

    def command(operation):
        trace.append(operation)
        return f"{len(trace):06d}"

    for case in fixture["cases"]:
        name = case["name"]
        provider_command = command("provider")
        provider = runner.compile_provider(variants[name], provider_contexts[name])
        if type(provider) is not SplitArtifacts:
            raise ProbeFailure("invalid_split_artifacts", name)
        provider_facts = (fact(provider.compiler), fact(provider.linker))
        compiler_equal = baseline_provider is None or provider.compiler == baseline_provider.compiler
        linker_equal = baseline_provider is None or provider.linker == baseline_provider.linker
        if name == "scalar_body" and (not compiler_equal or linker_equal):
            raise ProbeFailure("scalar_artifact_obligation", name)
        if name not in {"baseline", "scalar_body"} and (compiler_equal or linker_equal):
            raise ProbeFailure("negative_artifact_unchanged", name)

        stale = None
        if name == "inline_body":
            stale_command = command("link")
            try:
                runner.link(baseline_consumer.linker, provider.linker, runtime_archives, link_settings)
            except LinkFailure as error:
                result = admit_execution(error.result)
                if result.exit_code <= 0 or b"fingerprint mismatch" not in result.stderr:
                    raise ProbeFailure("stale_link_wrong_failure", name) from error
                stale = {"command": stale_command, "exit_code": result.exit_code,
                         "stdout_hex": result.stdout.hex(), "stderr_hex": result.stderr.hex()}
            else:
                raise ProbeFailure("stale_link_was_accepted", name)

        reuse = (baseline_provider is not None
                 and can_reuse(consumer_context, consumer_context,
                               baseline_provider.compiler, provider.compiler))
        if reuse != (name == "scalar_body"):
            raise ProbeFailure("unexpected_consumer_decision", name)
        consumer_command = None
        if reuse:
            consumer = baseline_consumer
        else:
            consumer_command = command("consumer")
            consumer = runner.compile_consumer(fixture["consumer"].encode(), provider.compiler, consumer_context)
        if type(consumer) is not SplitArtifacts:
            raise ProbeFailure("invalid_split_artifacts", name)
        consumer_facts = (fact(consumer.compiler), fact(consumer.linker))
        link_command = command("link")
        executable = runner.link(consumer.linker, provider.linker, runtime_archives, link_settings)
        executable_fact = fact(executable)
        execution_command = command("execute")
        execution = admit_execution(runner.execute(executable))
        if (execution.exit_code != 0 or execution.stdout != b""
                or execution.stderr != case["stderr"].encode()):
            raise ProbeFailure("runtime_obligation", name)
        rows.append({
            "name": name, "decision": "reuse" if reuse else "compile",
            "compiler_equal": compiler_equal, "linker_equal": linker_equal,
            "source_sha256": digest(variants[name]),
            "provider_compiler": provider_facts[0], "provider_linker": provider_facts[1],
            "consumer_compiler": consumer_facts[0], "consumer_linker": consumer_facts[1],
            "executable": executable_fact,
            "execution": {"exit_code": execution.exit_code, "stdout_hex": execution.stdout.hex(),
                          "stderr_hex": execution.stderr.hex()},
            "commands": {"provider": provider_command, "consumer": consumer_command,
                         "link": link_command, "execute": execution_command},
            "stale_link": stale,
        })
        if name == "baseline":
            baseline_provider, baseline_consumer = provider, consumer
    counts = {operation: trace.count(operation) for operation in ("provider", "consumer", "link", "execute")}
    if counts != {"provider": 6, "consumer": 5, "link": 7, "execute": 6}:
        raise ProbeFailure("trace_obligation")
    return {"schema": "kiln-go-contract-probe/1", "cases": rows, "counts": counts,
            "consumer_context": context_fact(consumer_context), "trace": trace}
