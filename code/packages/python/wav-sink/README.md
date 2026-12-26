# wav-sink

`wav-sink` owns the optional file/container sink in `MUS01`.

WAV is not the sound itself. It is a simple container around PCM samples and
metadata, useful because normal audio tools can open it:

```text
PCMBuffer -> RIFF/WAVE bytes -> optional file path
```

## Example

```python
from pcm_audio import PCMBuffer, PCMFormat
from wav_sink import to_wav_bytes

pcm = PCMBuffer((0, 32767, -32768), PCMFormat(sample_rate_hz=8.0))
wav_bytes = to_wav_bytes(pcm)

print(wav_bytes[:4])  # b"RIFF"
```

## Injected ports

The defaults use the real filesystem and the standard-library serializer. A
caller may pass its own `fs` (any `WavFileSystem`) to `validate_wav_path`,
`write_wav` and `read_wav`, or `encode` to `to_wav_bytes`. `max_wav_bytes` can
only lower the built-in `MAX_WAV_BYTES` ceiling.

## Development

```bash
bash BUILD
```
