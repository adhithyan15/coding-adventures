# wav-sink

`wav-sink` owns the optional file/container sink in `MUS01`.

WAV is not the sound itself. It is a simple container around PCM samples and
metadata, useful because normal audio tools can open it:

```text
PCMBuffer -> RIFF/WAVE bytes -> injected sink
```

## Example

```python
from pcm_audio import PCMBuffer, PCMFormat
from wav_sink import to_wav_bytes

pcm = PCMBuffer((0, 32767, -32768), PCMFormat(sample_rate_hz=8.0))
wav_bytes = to_wav_bytes(pcm)

print(wav_bytes[:4])  # b"RIFF"
```

## The library takes capabilities

`wav_sink` never opens a file. `write_wav` needs a `WavByteSink` (one method,
`write_bytes`) and `read_wav` a `WavByteSource` (one method, `read_bytes`).
Both are required; there is no filesystem default.

```python
from wav_sink import read_wav, write_wav

class MemoryWav:
    data = b""

    def write_bytes(self, data: bytes) -> None:
        self.data = data

    def read_bytes(self, limit: int) -> bytes:
        return self.data[:limit]

store = MemoryWav()
write_wav(store, pcm)
assert read_wav(store).samples == pcm.samples
```

`max_wav_bytes` can only lower the built-in `MAX_WAV_BYTES` ceiling.

## Real files: `wav_sink.host`

Symbolic links are refused. Where Python has `dir_fd` (Linux, macOS, the BSDs)
every component is opened relative to its parent with `O_NOFOLLOW`, so a swap
after the check is refused too. **On Windows that gap remains:** the path is
checked and then opened by name.

Only programs should import this module. Each call grants access to exactly one
file and in one direction, after the path checks (extension, `..`, symlinks,
junctions, reserved names, optional `base_dir` containment).

```python
from wav_sink import read_wav, write_wav
from wav_sink.host import wav_file_sink, wav_file_source

write_wav(wav_file_sink("tone.wav"), pcm)
again = read_wav(wav_file_source("tone.wav"))
```

## Development

```bash
bash BUILD
```
