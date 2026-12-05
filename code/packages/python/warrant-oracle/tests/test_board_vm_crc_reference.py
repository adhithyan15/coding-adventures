"""Independent CRC reference check and bounded v2 corpus mutation controls."""

from __future__ import annotations

import binascii
import shutil
import sys
import tempfile
from pathlib import Path, PureWindowsPath

from coding_adventures_warrant_oracle.corpus_v1 import build_program
from coding_adventures_warrant_oracle.errors import OracleError
from coding_adventures_warrant_oracle.lower import lower_document
from coding_adventures_warrant_oracle.parser import parse_source
from coding_adventures_warrant_oracle.suites import SuitePlan
from coding_adventures_warrant_oracle.verify_v2 import verify_v2

ROOT = Path(__file__).resolve().parents[5]
sys.path.insert(0, str(ROOT / "code/scripts"))
from warrant_negctl import run_command  # noqa: E402

SPEC_REL = Path("code/specs/board-vm-crc.warrant")
FIXTURE_REL = Path("code/specs/fixtures/board-vm-crc-warrant-v2")
PROFILE_REL = FIXTURE_REL / "corpus.profile"
CARGO_CONFIG_REL = Path("code/packages/rust/.cargo/config.toml")
SPEC = ROOT / SPEC_REL
FIXTURE = ROOT / FIXTURE_REL
PROFILE = ROOT / PROFILE_REL
SUITE_ID = "warrant/board_vm_crc/exhaustive/crc16_singleton"
EXPECTED_RHS = ["model_call", "crc16_reference", [["var", "a"]]]
EXPECTED_SUBJECT = ["subject_op", "crc16", [["var", "a"]]]
GENERATOR_TIMEOUT_SECS = 600


def reference_mismatches(warrant: Path) -> list[tuple[int, int, int]]:
    """Compare the actual admitted claim RHS with Python's independent CRC oracle."""
    document = lower_document(parse_source(warrant.read_bytes()))
    if len(document.suites) != 1:
        raise AssertionError(f"expected one suite, got {len(document.suites)}")
    suite = document.suites[0]
    if suite.id != SUITE_ID or suite.kind != "reference":
        raise AssertionError(f"unexpected CRC suite identity/kind: {suite.id!r}, {suite.kind!r}")
    if len(suite.binders) != 1 or suite.binders[0][0] != "a" or str(suite.binders[0][1]) != "Bytes<1>":
        raise AssertionError(f"expected exactly binder a: Bytes<1>, got {suite.binders!r}")
    if suite.subject != EXPECTED_SUBJECT or suite.expected != EXPECTED_RHS:
        raise AssertionError(f"claim subject/RHS changed: {suite.subject!r} / {suite.expected!r}")

    plan = SuitePlan(document, build_program(document), suite)
    seen: set[bytes] = set()
    mismatches: list[tuple[int, int, int]] = []
    for _, environment in plan.iter_admitted():
        value = environment["a"]
        if not isinstance(value, bytes) or len(value) != 1 or value in seen:
            raise AssertionError(f"domain was not a unique one-byte value: {value!r}")
        seen.add(value)
        expected = plan.expected(environment)
        independent = binascii.crc_hqx(value, 0xFFFF)
        if expected != independent:
            mismatches.append((value[0], expected, independent))
    expected_domain = {bytes([n]) for n in range(256)}
    if seen != expected_domain:
        raise AssertionError(f"suite enumerated {len(seen)} values, not the complete Bytes<1> domain")
    return mismatches


def assert_reference_rejects(name: str, source: str, expected_message: str) -> None:
    with tempfile.TemporaryDirectory(prefix=f"board-vm-crc-{name}-") as temp:
        warrant = Path(temp) / f"{name}.warrant"
        warrant.write_text(source, encoding="utf-8")
        try:
            reference_mismatches(warrant)
        except (AssertionError, OracleError) as error:
            if expected_message not in str(error):
                raise AssertionError(f"{name} failed for the wrong reason: {error}") from error
        else:
            raise AssertionError(f"CRC reference checker accepted {name}")


def run_shape_controls() -> None:
    original = SPEC.read_text(encoding="utf-8")
    claim = "  claim crc16_singleton:\n    forall a: Bytes<1>. crc16(a) == crc16_reference(a)\n"
    if original.count(claim) != 1:
        raise AssertionError("expected the committed claim exactly once")
    assert_reference_rejects("missing-claim", original.replace(claim, ""), "expected one suite")
    assert_reference_rejects("wrong-suite-id", original.replace("claim crc16_singleton:", "claim crc16_other:"), "unexpected CRC suite")
    assert_reference_rejects(
        "wrong-suite-kind",
        original.replace("crc16(a) == crc16_reference(a)", "crc16_reference(a) == crc16_reference(a)"),
        "unexpected CRC suite",
    )
    wrong_binder = original.replace(
        "model crc16_reference(a: Bytes<1>) -> U16 = crc_four_bits(crc_four_bits(bit_xor(65535u16, shl(widen<U16>(from_be<U8>(a)), 8))))",
        "model crc16_reference(a: Bytes<2>) -> U16 = 0u16",
    ).replace("forall a: Bytes<1>.", "forall a: Bytes<2>.")
    assert_reference_rejects("wrong-binder-domain", wrong_binder, "expected exactly binder a: Bytes<1>")
    assert_reference_rejects(
        "wrong-reference-expression",
        original.replace("crc16(a) == crc16_reference(a)", "crc16(a) == crc16_reference(a) + 1u16"),
        "claim subject/RHS changed",
    )
    assert_reference_rejects(
        "incomplete-byte-domain",
        original.replace("forall a: Bytes<1>.", 'forall a: Bytes<1> | a != b"00".'),
        "not the complete Bytes<1> domain",
    )


def generator_command() -> list[str]:
    """Build the cargo argv with the repository Rust workspace config explicit."""
    config = ROOT / CARGO_CONFIG_REL
    if not config.is_file():
        raise AssertionError(f"canonical Rust Cargo config is missing: {config}")
    return [
        "cargo", "--config", str(config), "run", "-q", "--release",
        "--manifest-path", str(ROOT / "code/packages/rust/Cargo.toml"),
        "-p", "coding_adventures_warrant_corpus_gen", "--bin", "warrant-corpus-gen", "--",
        "--warrant", SPEC_REL.as_posix(), "--profile", PROFILE_REL.as_posix(), "--out", FIXTURE_REL.as_posix(),
    ]


def run_cargo_config_controls() -> None:
    config = ROOT / CARGO_CONFIG_REL
    content = config.read_text(encoding="utf-8")
    if '[target.x86_64-pc-windows-msvc]' not in content or 'linker = "rust-lld"' not in content:
        raise AssertionError("canonical Rust Cargo config no longer pins rust-lld for Windows MSVC")
    command = generator_command()
    try:
        index = command.index("--config")
    except ValueError as error:
        raise AssertionError("bounded Cargo command omitted the explicit workspace --config") from error
    if index != 1 or command[index + 1] != str(config):
        raise AssertionError(f"Cargo config argv is not the canonical absolute path: {command!r}")
    if command[3] != "run" or command[4] != "-q":
        raise AssertionError(f"Cargo options were not placed before the run subcommand: {command!r}")


def run_controls() -> None:
    original = SPEC.read_text(encoding="utf-8")
    old_polynomial = "4129u16"
    new_polynomial = "4128u16"
    if original.count(old_polynomial) != 1:
        raise AssertionError("expected exactly one CRC polynomial literal to mutate")

    with tempfile.TemporaryDirectory(prefix="board-vm-crc-controls-") as temp:
        mirror = Path(temp)
        spec = mirror / SPEC_REL
        fixture = mirror / FIXTURE_REL
        profile = mirror / PROFILE_REL
        spec.parent.mkdir(parents=True)
        fixture.parent.mkdir(parents=True)
        spec.write_text(original.replace(old_polynomial, new_polynomial), encoding="utf-8")
        shutil.copytree(FIXTURE, fixture)
        shutil.copy2(PROFILE, profile)

        # Keep the canonical relative spec path so this specifically exercises its source hash.
        stale_report, _ = verify_v2(fixture, spec, profile, repo_root=mirror)
        stale = {(item["code"], item["where"]) for item in stale_report.mismatches}
        if ("header", "spec_sha256") not in stale:
            raise AssertionError(f"stale source did not fail its hash binding: {stale_report.mismatches!r}")

        damaged = mirror / "damaged-fixture"
        shutil.copytree(FIXTURE, damaged)
        chunk = damaged / "chunks" / "crc16_singleton.txt"
        content = bytearray(chunk.read_bytes())
        content[0] = ord("1") if content[0] != ord("1") else ord("2")
        chunk.write_bytes(content)
        chunk_report, _ = verify_v2(damaged, SPEC, PROFILE, repo_root=ROOT)
        if not any(item["code"] == "files" and item["where"] == "chunks/crc16_singleton.txt" for item in chunk_report.mismatches):
            raise AssertionError(f"corrupted chunk was not rejected: {chunk_report.mismatches!r}")

        # Regenerate from a self-consistent but wrong model. Hash and v2 checks should pass;
        # the separate CRC oracle must still find the semantic error.
        # The Rust CLI uses canonical repository-relative identities on every host.
        # Path.__str__ would emit backslashes on Windows, which the Warrant reader rejects.
        cli_paths = (SPEC_REL.as_posix(), PROFILE_REL.as_posix(), FIXTURE_REL.as_posix())
        windows_cli_paths = tuple(
            PureWindowsPath(*path.parts).as_posix() for path in (SPEC_REL, PROFILE_REL, FIXTURE_REL)
        )
        canonical_paths = (
            "code/specs/board-vm-crc.warrant",
            "code/specs/fixtures/board-vm-crc-warrant-v2/corpus.profile",
            "code/specs/fixtures/board-vm-crc-warrant-v2",
        )
        if cli_paths != canonical_paths or windows_cli_paths != canonical_paths:
            raise AssertionError(f"generator CLI paths are not canonical POSIX identities: {cli_paths!r}")
        command = generator_command()
        if command[-6:] != [
            "--warrant", cli_paths[0], "--profile", cli_paths[1], "--out", cli_paths[2],
        ]:
            raise AssertionError(f"generator paths changed from canonical repository identities: {command!r}")
        # `run_command` owns the process group/tree and captures output to temp files. Its
        # wrapper has no cwd parameter, so this constant Python shim changes cwd and
        # launches cargo with an argument vector, without involving a shell.
        launcher = [
            sys.executable,
            "-c",
            "import subprocess,sys; sys.exit(subprocess.call(sys.argv[2:], cwd=sys.argv[1]))",
            str(mirror),
            *command,
        ]
        code, stdout, stderr, launch_error, timed_out = run_command(
            launcher, timeout=GENERATOR_TIMEOUT_SECS
        )
        if launch_error is not None or timed_out or code != 0:
            raise AssertionError(
                f"bounded generator failed (code={code}, launch={launch_error}, timed_out={timed_out})\n"
                f"stdout:\n{stdout}\nstderr:\n{stderr}"
            )
        regenerated_report, _ = verify_v2(fixture, spec, profile, repo_root=mirror)
        if not regenerated_report.ok:
            raise AssertionError(f"regenerated wrong-model corpus failed v2 self-consistency: {regenerated_report.mismatches!r}")
        mismatches = reference_mismatches(spec)
        if len(mismatches) != 255 or mismatches[0][0] != 0:
            raise AssertionError(f"independent CRC control expected 255 mismatches starting at 00; got {mismatches[:3]!r}")


def run_supervisor_controls() -> None:
    code, _, _, launch_error, timed_out = run_command(
        [sys.executable, "-c", "import time; time.sleep(10)"], timeout=1
    )
    if launch_error is not None or not timed_out or code == 0:
        raise AssertionError(
            f"supervisor did not time out and reap a benign sleeper: "
            f"code={code}, launch={launch_error}, timed_out={timed_out}"
        )

    code, _, _, launch_error, timed_out = run_command(
        ["board-vm-crc-command-that-does-not-exist"], timeout=1
    )
    if launch_error is None or timed_out or code != -1:
        raise AssertionError(
            f"supervisor did not refuse a missing executable: "
            f"code={code}, launch={launch_error}, timed_out={timed_out}"
        )


def main() -> int:
    mismatches = reference_mismatches(SPEC)
    if mismatches:
        raise AssertionError(f"CRC-16/CCITT-FALSE disagrees with the Warrant reference: {mismatches[:5]!r}")
    report, _ = verify_v2(FIXTURE, SPEC, PROFILE, repo_root=ROOT)
    if not report.ok:
        raise AssertionError(f"committed v2 corpus failed independent verification: {report.mismatches!r}")
    run_shape_controls()
    run_supervisor_controls()
    run_cargo_config_controls()
    run_controls()
    print("board-vm-crc: PASS, 256/256 Bytes<1> claim RHS values match binascii.crc_hqx; missing, malformed, wrong-suite, wrong-RHS, and incomplete-domain claims rejected")
    print("board-vm-crc controls: PASS, supervisor timeout/refusal; stale source hash; damaged chunk; regenerated wrong model passes v2 but fails 255/256 CRC comparisons")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
