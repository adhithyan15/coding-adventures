"""Owned synthetic tests for the installed artifact replay boundary."""

from __future__ import annotations

import hashlib
import json
import os
from contextlib import contextmanager

import pytest
from sensor_gap_comparison import ArtifactReplayResult

from sensor_gap_bench.cli import _open_member, _write_stdout, main, run

_ARTIFACT_LIMIT = 32 * 1024


class _Reader:
    def __init__(self, data: bytes) -> None:
        self.data = data
        self.offset = 0
        self.requests: list[int] = []

    def read(self, size: int) -> bytes:
        self.requests.append(size)
        stop = min(len(self.data), self.offset + size)
        result = self.data[self.offset : stop]
        self.offset = stop
        return result


def _result() -> ArtifactReplayResult:
    return ArtifactReplayResult(
        (
            ("owned-synthetic-development-0", 48, 0),
            ("owned-synthetic-development-0", 48, 1),
            ("owned-synthetic-development-0", 48, 2),
        ),
        (0.25, 0.5, 0.75),
        (19.75, 20.0, 20.25),
    )


def _call(
    argv: tuple[str, ...],
    payload: bytes,
    *,
    artifact_runner=None,
    synthetic_runner=lambda: {"command": "synthetic"},
):
    opened: list[str] = []
    reader = _Reader(payload)
    output: list[bytes] = []
    errors: list[str] = []

    @contextmanager
    def open_member(path: str):
        opened.append(path)
        yield reader

    kwargs = {}
    if artifact_runner is not None:
        kwargs["artifact_runner"] = artifact_runner
    status = run(
        argv,
        open_member=open_member,
        write_json=output.append,
        write_error=errors.append,
        synthetic_runner=synthetic_runner,
        **kwargs,
    )
    return status, opened, reader, output, errors


def test_artifact_replay_command_emits_stable_owned_result():
    payload = b"owned synthetic bounded artifact"
    digest = hashlib.sha256(payload).hexdigest()
    calls = []

    def replay(data: bytes, *, expected_sha256: str) -> ArtifactReplayResult:
        calls.append((data, expected_sha256))
        return _result()

    status, opened, reader, output, errors = _call(
        ("artifact", "replay", "--file", "owned-artifact.json", "--sha256", digest),
        payload,
        artifact_runner=replay,
    )

    expected = {
        "command": "artifact-replay",
        "schema_version": 1,
        "keys": [
            ["owned-synthetic-development-0", 48, 0],
            ["owned-synthetic-development-0", 48, 1],
            ["owned-synthetic-development-0", 48, 2],
        ],
        "residuals_c": [0.25, 0.5, 0.75],
        "temperatures_c": [19.75, 20.0, 20.25],
    }
    assert status == 0 and errors == []
    assert opened == ["owned-artifact.json"]
    assert calls == [(payload, digest)]
    assert reader.offset == len(payload)
    assert output == [
        (json.dumps(expected, sort_keys=True, separators=(",", ":")) + "\n").encode()
    ]


def test_bad_digest_syntax_is_rejected_before_file_open():
    for digest in ("a" * 63, "A" * 64, "g" * 64):
        status, opened, _, output, errors = _call(
            ("artifact", "replay", "--file", "not-opened", "--sha256", digest),
            b"owned synthetic artifact",
            artifact_runner=lambda *_args, **_kwargs: _result(),
        )
        assert status == 2 and opened == [] and output == []
        assert errors == [
            "sensor-gap-bench: expected artifact replay --file FILE --sha256 DIGEST\n"
        ]


def test_artifact_exact_limit_calls_runner_but_one_over_does_not():
    accepted = b"x" * _ARTIFACT_LIMIT
    digest = hashlib.sha256(accepted).hexdigest()
    calls = []

    def replay(data: bytes, *, expected_sha256: str) -> ArtifactReplayResult:
        calls.append((len(data), expected_sha256))
        return _result()

    status, _, reader, output, errors = _call(
        ("artifact", "replay", "--file", "owned-exact.json", "--sha256", digest),
        accepted,
        artifact_runner=replay,
    )
    assert status == 0 and errors == [] and len(output) == 1
    assert calls == [(_ARTIFACT_LIMIT, digest)]
    assert reader.requests[-1] == 1

    oversized = accepted + b"x"
    calls.clear()
    status, opened, reader, output, errors = _call(
        (
            "artifact",
            "replay",
            "--file",
            "owned-over.json",
            "--sha256",
            hashlib.sha256(oversized).hexdigest(),
        ),
        oversized,
        artifact_runner=replay,
    )
    assert status == 1 and opened == ["owned-over.json"]
    assert reader.offset == _ARTIFACT_LIMIT + 1 and calls == [] and output == []
    assert errors == ["sensor-gap-bench: unable to read artifact\n"]


def test_library_digest_and_schema_errors_emit_no_success_report():
    payload = b"{}"
    status, _, _, output, errors = _call(
        (
            "artifact",
            "replay",
            "--file",
            "owned-wrong-digest.json",
            "--sha256",
            "0" * 64,
        ),
        payload,
    )
    assert status == 1 and output == []
    assert errors == ["sensor-gap-bench: artifact replay failed\n"]


def test_replay_report_rejects_unstable_keys_before_success_write():
    payload = b"owned synthetic artifact"
    digest = hashlib.sha256(payload).hexdigest()
    result = _result()
    reversed_result = ArtifactReplayResult(
        tuple(reversed(result.keys)),
        result.residuals_c,
        result.temperatures_c,
    )
    status, _, _, output, errors = _call(
        ("artifact", "replay", "--file", "owned-artifact.json", "--sha256", digest),
        payload,
        artifact_runner=lambda *_args, **_kwargs: reversed_result,
    )
    assert status == 1 and output == []
    assert errors == ["sensor-gap-bench: artifact replay failed\n"]

    digest = hashlib.sha256(payload).hexdigest()
    status, _, _, output, errors = _call(
        (
            "artifact",
            "replay",
            "--file",
            "owned-malformed.json",
            "--sha256",
            digest,
        ),
        payload,
    )
    assert status == 1 and output == []
    assert errors == ["sensor-gap-bench: artifact replay failed\n"]


def test_existing_synthetic_route_still_uses_its_original_boundaries():
    status, opened, _, output, errors = _call(("synthetic",), b"")
    assert status == 0 and opened == [] and errors == []
    assert json.loads(output[0]) == {"command": "synthetic"}


@pytest.mark.parametrize(
    "result",
    [
        object(),
        ArtifactReplayResult((), (), ()),
        ArtifactReplayResult((("owned-id", 48),) * 3, (0.0,) * 3, (20.0,) * 3),
        ArtifactReplayResult(
            (("owned-id", 48, 0), ("owned-id", 48, 1), ("owned-id", 48, 2)),
            (0.0, float("inf"), 0.0),
            (20.0, 20.0, 20.0),
        ),
    ],
)
def test_invalid_replay_result_never_emits_success(result):
    payload = b"owned synthetic artifact"
    digest = hashlib.sha256(payload).hexdigest()
    status, _, _, output, errors = _call(
        ("artifact", "replay", "--file", "owned-artifact.json", "--sha256", digest),
        payload,
        artifact_runner=lambda *_args, **_kwargs: result,
    )
    assert status == 1 and output == []
    assert errors == ["sensor-gap-bench: artifact replay failed\n"]


def test_invalid_artifact_reader_result_never_calls_replay():
    calls = []

    class InvalidReader:
        def read(self, size: int):
            return "not bytes"

    @contextmanager
    def open_member(_path: str):
        yield InvalidReader()

    output = []
    errors = []
    status = run(
        ("artifact", "replay", "--file", "owned-invalid-reader", "--sha256", "a" * 64),
        open_member=open_member,
        write_json=output.append,
        write_error=errors.append,
        artifact_runner=lambda *_args, **_kwargs: calls.append("replay"),
    )
    assert status == 1 and output == [] and calls == []
    assert errors == ["sensor-gap-bench: unable to read artifact\n"]


def test_main_binds_artifact_route_to_one_regular_file(tmp_path, capsys):
    payload = b"owned malformed artifact"
    path = tmp_path / "owned-artifact.json"
    path.write_bytes(payload)
    digest = hashlib.sha256(payload).hexdigest()
    assert main(["artifact", "replay", "--file", str(path), "--sha256", digest]) == 1
    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == "sensor-gap-bench: artifact replay failed\n"

    assert (
        main(["artifact", "replay", "--file", str(tmp_path), "--sha256", digest]) == 1
    )
    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == "sensor-gap-bench: unable to read artifact\n"


def test_selected_reader_and_stdout_writer_are_bounded_adapters(tmp_path, monkeypatch):
    path = tmp_path / "owned.bin"
    path.write_bytes(b"owned bytes")
    with _open_member(str(path)) as reader:
        assert reader.read(64) == b"owned bytes"
    with pytest.raises(OSError), _open_member(str(tmp_path)):
        pass
    if hasattr(os, "mkfifo"):
        fifo = tmp_path / "owned-pipe"
        os.mkfifo(fifo)
        with pytest.raises(OSError, match="regular file"), _open_member(str(fifo)):
            pass

    class Output:
        def __init__(self, accepted: int | None = None) -> None:
            self.accepted = accepted
            self.writes: list[bytes] = []
            self.flushed = False

        def write(self, data: bytes) -> int:
            self.writes.append(data)
            return len(data) if self.accepted is None else self.accepted

        def flush(self) -> None:
            self.flushed = True

    output = Output()
    monkeypatch.setattr(
        "sensor_gap_bench.cli.sys.stdout",
        type("Stdout", (), {"buffer": output})(),
    )
    _write_stdout(b"owned report\n")
    assert output.writes == [b"owned report\n"] and output.flushed
    partial = Output(1)
    monkeypatch.setattr(
        "sensor_gap_bench.cli.sys.stdout",
        type("Stdout", (), {"buffer": partial})(),
    )
    with pytest.raises(OSError, match="partial report"):
        _write_stdout(b"long report")
