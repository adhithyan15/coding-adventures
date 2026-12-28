# Reading known spans from a warm object

A [Multics-inspired question](./1965-01-multics.md) about a modern
reader. After verifying an immutable object, should we load all its
bytes again to show a batch of passages? Compare three existing
interfaces. The same process opens and closes the file once per batch
and returns identical copied bytes in request order. Mapping setup
and teardown count. Generating the workload, checking results and
initial whole-file validation happen outside the timer.

## Reproduce on Linux

Run with Python 3.9 or later. The temporary file holds 8 MiB of
synthetic data. Its initial validation warms the file cache. Requests
are 64 bytes each, distributed across the file at a fixed seed.
Each strategy gets one untimed check followed by 60 timed batches,
rotating who goes first. Times are medians in microseconds.

```python
import mmap
import os
import platform
import random
import statistics
import tempfile
import time
from pathlib import Path


def batch(path, starts, mode):
    with path.open("rb", buffering=0) as stream:
        if mode == "whole":
            data = stream.read()
            return [data[i:i + 64] for i in starts]
        if mode == "pread":
            fd = stream.fileno()
            return [os.pread(fd, 64, i) for i in starts]
        with mmap.mmap(stream.fileno(), 0, access=mmap.ACCESS_READ) as view:
            return [view[i:i + 64] for i in starts]


print(platform.python_version(), platform.system(), platform.machine(), mmap.PAGESIZE)
rng = random.Random(1965)
source = rng.randbytes(8 * 1024 * 1024)
offsets = [rng.randrange(len(source) - 63) for _ in range(4096)]
modes = ["whole", "pread", "map"]
with tempfile.TemporaryDirectory() as directory:
    path = Path(directory) / "object"
    path.write_bytes(source)
    if path.read_bytes() != source:
        raise ValueError("fixture mismatch")
    for count in (1, 32, 4096):
        starts = offsets[:count]
        expected = [source[i:i + 64] for i in starts]
        samples = {mode: [] for mode in modes}
        for trial in range(-1, 60):
            first = trial % len(modes)
            for mode in modes[first:] + modes[:first]:
                start = time.perf_counter_ns()
                result = batch(path, starts, mode)
                elapsed = time.perf_counter_ns() - start
                if result != expected:
                    raise ValueError((count, mode, trial))
                if trial >= 0:
                    samples[mode].append(elapsed)
                del result
        print(count, *(round(statistics.median(samples[m]) / 1000, 1) for m in modes))
```

## One local run

CPython 3.12.14 on Linux x86-64, 4,096-byte pages, overlay filesystem.
All 549 batches, including warmups, matched the expected bytes.

| Spans | Whole file (µs) | Positional reads (µs) | Read-only mapping (µs) |
|------:|----------------:|----------------------:|-----------------------:|
| 1 | 822.6 | 14.3 | 24.6 |
| 32 | 793.4 | 26.5 | 108.0 |
| 4,096 | 1,166.3 | 1,872.1 | 597.2 |

Mapping won at 4,096 requests. At 32, positional reads took roughly a
quarter of the mapping time. One possible explanation is the trade
between the cost of establishing a mapping and the cost of repeated
system calls. This run measured elapsed time, so it cannot attribute
the difference to either mechanism.

The useful next comparison is a reader that coalesces adjacent ranges.
Measure it on real span distributions, with cold as well as warm data,
before choosing a policy. The three sample sizes give no reliable
switching threshold. The experiment measures one process and says
nothing about cross-process memory savings. It also excludes the cost
of verifying a new object. A verifier that must consume every byte has
a different workload.
