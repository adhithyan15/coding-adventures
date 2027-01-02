"""Application-side executor for a pinned, offline ADJ CLI."""

import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory
from time import monotonic


def bounded_cli(executable, program, max_output_bytes, *, timeout=10):
    """Read at most the budget plus one byte, and discard native stderr."""
    with TemporaryDirectory() as directory:
        path = Path(directory) / "evidence.adj"
        path.write_text(program, encoding="utf-8")
        command = [executable, str(path)]
        with (
            ThreadPoolExecutor(max_workers=1) as reader,
            subprocess.Popen(
                command,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                stdin=subprocess.DEVNULL,
            ) as process,
        ):
            deadline = monotonic() + timeout
            try:
                # A single bounded read shuts down noisy children promptly instead
                # of buffering their output. EOF is also proof the stream ended.
                result = reader.submit(process.stdout.read, max_output_bytes + 1)
                output = result.result(timeout=max(0.0, deadline - monotonic()))
                if len(output) > max_output_bytes:
                    raise ValueError("Native stdout exceeds its byte budget")
                code = process.wait(timeout=max(0.0, deadline - monotonic()))
                if code:
                    raise subprocess.CalledProcessError(code, command)
                return output
            finally:
                if process.poll() is None:
                    process.kill()
