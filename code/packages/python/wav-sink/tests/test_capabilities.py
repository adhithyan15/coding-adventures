"""The library's capabilities, exercised with in-memory fakes.

Nothing in this module except the two host-adapter cases at the bottom touches
a filesystem: the fakes below *are* the sink and the source.
"""

from __future__ import annotations

import ast
import os
import tempfile
from pathlib import Path
from typing import BinaryIO

from _harness import raises
from pcm_audio import PCMBuffer, PCMFormat

from wav_sink import read_wav, to_wav_bytes, write_wav
from wav_sink.host import HostWavFileSystem, wav_file_sink, wav_file_source


class _MemorySink:
    def __init__(self, error: Exception | None = None) -> None:
        self.writes: list[bytes] = []
        self._error = error

    def write_bytes(self, data: bytes) -> None:
        if self._error is not None:
            raise self._error
        self.writes.append(data)


class _MemorySource:
    def __init__(self, data: object) -> None:
        self.limits: list[int] = []
        self._data = data

    def read_bytes(self, limit: int) -> bytes:
        self.limits.append(limit)
        return self._data  # type: ignore[return-value]


def _pcm() -> PCMBuffer:
    return PCMBuffer((0, 1, -1), PCMFormat(sample_rate_hz=8.0))


def test_write_wav_sends_the_container_to_the_sink_once() -> None:
    sink = _MemorySink()
    assert write_wav(sink, _pcm()) == 50
    assert sink.writes == [to_wav_bytes(_pcm())]


def test_a_rejected_buffer_never_reaches_the_sink() -> None:
    sink = _MemorySink()
    with raises(ValueError, match="max_wav_bytes"):
        write_wav(sink, _pcm(), max_wav_bytes=45)
    assert sink.writes == []


def test_a_sink_fault_propagates() -> None:
    with raises(OSError, match="disk full"):
        write_wav(_MemorySink(OSError("disk full")), _pcm())


def test_read_wav_asks_for_one_byte_past_the_limit() -> None:
    source = _MemorySource(bytearray(to_wav_bytes(_pcm())))
    assert read_wav(source, max_wav_bytes=50).samples == (0, 1, -1)
    assert source.limits == [51]


def test_cwe20_read_wav_checks_what_the_source_returns() -> None:
    with raises(TypeError, match="read_bytes must return"):
        read_wav(_MemorySource("RIFF"))
    with raises(ValueError, match="exceed max_wav_bytes"):
        read_wav(_MemorySource(b"x" * 51), max_wav_bytes=50)
    with raises(ValueError, match="smaller than RIFF header"):
        read_wav(_MemorySource(b"RIFF"))


def test_cwe732_each_host_grant_has_one_operation() -> None:
    with tempfile.TemporaryDirectory() as tmp_dir:
        target = Path(tmp_dir).resolve() / "one.wav"
        sink = wav_file_sink(target)
        assert not hasattr(sink, "read_bytes")
        write_wav(sink, _pcm())
        source = wav_file_source(target)
        assert not hasattr(source, "write_bytes")
        with raises(ValueError, match="positive int"):
            source.read_bytes(0)


def test_cwe22_a_relative_grant_does_not_follow_a_later_chdir() -> None:
    with tempfile.TemporaryDirectory() as tmp_dir:
        first = Path(tmp_dir).resolve() / "first"
        second = Path(tmp_dir).resolve() / "second"
        first.mkdir()
        second.mkdir()
        original = os.getcwd()
        try:
            os.chdir(first)
            sink = wav_file_sink("out.wav")
            os.chdir(second)
            write_wav(sink, _pcm())
        finally:
            os.chdir(original)
        assert (first / "out.wav").is_file()
        assert not (second / "out.wav").exists()


def test_error_messages_bound_what_they_echo() -> None:
    for bad, shown in ((1.5, "1.5"), ("x" * 65, "<str len=65>")):
        with raises(ValueError, match=shown):
            read_wav(_MemorySource(b""), max_wav_bytes=bad)  # type: ignore[arg-type]


def test_cwe22_a_real_symlink_is_refused() -> None:
    with tempfile.TemporaryDirectory() as tmp_dir:
        root = Path(tmp_dir).resolve()
        link = root / "link.wav"
        try:
            link.symlink_to(root / "target.wav")
        except OSError:
            return  # Windows without the symlink privilege
        with raises(ValueError, match="symlink"):
            wav_file_sink(link)


class _BlindToLinks(HostWavFileSystem):
    """Answers the link check as it would *before* an attacker's swap."""

    def is_link(self, path: Path) -> bool:
        return False


def test_cwe367_a_parent_swapped_for_a_link_is_not_followed() -> None:
    if os.open not in os.supports_dir_fd:
        return  # no openat on this platform
    with tempfile.TemporaryDirectory() as tmp_dir:
        root = Path(tmp_dir).resolve()
        outside = root / "outside"
        outside.mkdir()
        (outside / "secret.wav").write_bytes(to_wav_bytes(_pcm()))
        (root / "swapped").symlink_to(outside, target_is_directory=True)
        blind = _BlindToLinks()
        with raises(OSError):
            write_wav(wav_file_sink(root / "swapped" / "new.wav", fs=blind), _pcm())
        assert not (outside / "new.wav").exists()
        with raises(OSError):
            read_wav(wav_file_source(root / "swapped" / "secret.wav", fs=blind))
        # The last component is refused the same way.
        (root / "leaf.wav").symlink_to(outside / "secret.wav")
        with raises(OSError):
            read_wav(wav_file_source(root / "leaf.wav", fs=blind))


class _SwapsInAFifo(HostWavFileSystem):
    """Replaces the target with a FIFO between the path check and the open."""

    def __init__(self, *, with_reader: bool = False) -> None:
        super().__init__()
        self._with_reader = with_reader
        self.readers: list[int] = []

    def open(self, path: Path, flags: int, mode: int = 0o777) -> int:
        path.unlink(missing_ok=True)
        os.mkfifo(path)
        if self._with_reader:
            self.readers.append(os.open(path, os.O_RDONLY | os.O_NONBLOCK))
        return super().open(path, flags, mode)


def test_cwe367_a_fifo_swapped_in_after_the_check_never_hangs() -> None:
    if not hasattr(os, "mkfifo"):
        return  # no FIFOs on this platform
    with tempfile.TemporaryDirectory() as tmp_dir:
        target = Path(tmp_dir).resolve() / "a.wav"
        # Nobody reading: the non-blocking open itself fails.
        with raises(OSError):
            write_wav(wav_file_sink(target, fs=_SwapsInAFifo()), _pcm())
        target.unlink()
        # Somebody reading: the open succeeds and fstat refuses the FIFO.
        listening = _SwapsInAFifo(with_reader=True)
        try:
            with raises(ValueError, match="not a regular file"):
                write_wav(wav_file_sink(target, fs=listening), _pcm())
        finally:
            for reader in listening.readers:
                os.close(reader)
        target.unlink()
        target.write_bytes(to_wav_bytes(_pcm()))
        with raises(ValueError, match="not a regular file"):
            read_wav(wav_file_source(target, fs=_SwapsInAFifo()))


class _RecordsBlocking(HostWavFileSystem):
    def __init__(self) -> None:
        super().__init__()
        self.blocking: list[bool] = []

    def fdopen(self, fd: int, mode: str) -> BinaryIO:
        self.blocking.append(os.get_blocking(fd))
        return super().fdopen(fd, mode)


def test_regular_files_are_back_in_blocking_mode_before_any_io() -> None:
    if not hasattr(os, "O_NONBLOCK"):
        return
    with tempfile.TemporaryDirectory() as tmp_dir:
        target = Path(tmp_dir).resolve() / "a.wav"
        fs = _RecordsBlocking()
        write_wav(wav_file_sink(target, fs=fs), _pcm())
        read_wav(wav_file_source(target, fs=fs))
        assert fs.blocking == [True, True]


def test_the_library_module_has_no_host_imports() -> None:
    """Negative control for the boundary: only ``host.py`` may reach the OS."""
    source = Path(__file__).resolve().parents[1] / "src" / "wav_sink"
    banned = {"os", "pathlib", "stat", "io.open", "shutil", "socket", "host"}
    for name in ("wav_sink.py", "__init__.py"):
        tree = ast.parse((source / name).read_text(encoding="utf-8"))
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                assert not {alias.name for alias in node.names} & banned
            elif isinstance(node, ast.ImportFrom):
                assert node.module not in banned
            elif isinstance(node, ast.Name):
                assert node.id != "open"
