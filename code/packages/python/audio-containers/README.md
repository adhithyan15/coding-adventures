# coding-adventures-audio-containers

Pure Python parity port of `AUD06` (`audio-containers`): deterministic, zero-capability, zero-regex (`CWE-1333`) audio container codecs and metadata parsers/encoders.

## Features

- **WAV / RF64 / BWF (`wav_rf64`)**: `RIFF` and 64-bit `RF64` (`ds64`), PCM `16`/`24`/`32`-bit, IEEE float `32`/`64`-bit, `WAVE_FORMAT_EXTENSIBLE` (`0xFFFE`), EBU `bext` Broadcast Wave metadata, `cue ` + `LIST/adtl` (`labl`/`note`), and `LIST/INFO` tags.
- **AIFF / AIFC (`aiff`)**: `FORM` + `AIFF`/`AIFC` (`NONE`, `sowt`, `fl32`, `fl64`), `COMM`, `SSND`, `MARK`, `NAME`, `AUTH`, and overflow-proof 80-bit IEEE 754 extended-precision float sample-rate codecs (`decode_extended_80`, `encode_extended_80`).
- **Sun/NeXT AU / SND (`au`)**: `.snd` big-endian parser/encoder supporting `PCM_S8`/`S16`/`S24`/`S32`, `IEEE_F32`/`F64`, ITU-T G.711 mu-law and A-law, `0xFFFF_FFFF` unknown-size resolution, and clean annotations.
- **Lossless FLAC Subset (`flac`)**: Pure-Python `BitReader`/`BitWriter`, CRC-8 (`0x07`) and CRC-16 (`0x8005`) frame checks, `STREAMINFO` MD5 verification, `CONSTANT`/`VERBATIM`/`FIXED` (`0..4`)/`LPC` (`1..32`) subframes, `RICE`/`RICE2` partitions, and `LEFT_SIDE`/`RIGHT_SIDE`/`MID_SIDE` stereo decorrelation.
- **Audacity Label Track (`.txt`) (`labels`)**: Zero-regex tab-separated `start_sec\tend_sec\tlabel` parser and formatter (`<= MAX_LABELS`).
- **Zero-CVE & Warrant Contract (`error`, `warrant_ops`)**: Hardened `WorkBudget`, checked `u64` bounds, zero recursion, zero regex, and exact-domain Warrant validators.

## Usage

```python
from audio_containers import (
    AudioSamples,
    RiffVariant,
    WavFile,
    WavSampleFormat,
    encode_flac,
    encode_wav_rf64,
    parse_flac,
    parse_wav_rf64,
)

samples = AudioSamples.int_pcm(16, [[0, 1000, -1000, 32767], [100, -200, 300, -400]])
wav = WavFile(
    variant=RiffVariant.RIFF,
    sample_format=WavSampleFormat.PCM16,
    sample_rate_hz=48_000,
    samples=samples,
)
raw = encode_wav_rf64(wav)
parsed = parse_wav_rf64(raw)
flac_bytes = encode_flac(48_000, parsed.samples)
assert parse_flac(flac_bytes).samples == samples
```
