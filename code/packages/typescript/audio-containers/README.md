# @coding-adventures/audio-containers

Pure, deterministic, zero-dependency, zero-CVE TypeScript audio container codecs and metadata parsers/encoders (`AUD06`).

## Features

- **Bounded Numeric Hygiene & Warrant v1 Contract (`error.ts`, `warrant_ops.ts`)**: Fail-closed `ContainerError` taxonomy (`INVALID_PARAMETER`, `INVALID_MAGIC`, `UNSUPPORTED_FORMAT`, `TRUNCATED_INPUT`, `MALFORMED_CHUNK`, `DUPLICATE_CHUNK`, `ARITHMETIC_OVERFLOW`, `LIMIT_EXCEEDED`, `OUT_OF_BOUNDS`, `CRC_MISMATCH`, `INVALID_TEXT`, `PCM_ERROR`), hardened `WorkBudget` (`WeakSet`-verified, zeroed on exhaustion, no rollback), prototype-pollution and TOCTOU guards (`assertPlainRecord`, `readOwnProp`, `copyDenseArray`, `isRealUint8Array`, `isRealFloat64Array`), and all 8 exact `bigint` (`U64`) Warrant v1 operations.
- **WAV / RF64 / BWF (`wav_rf64.ts`)**: `RIFF` and 64-bit `RF64` (`ds64`), PCM `16`/`24`/`32`-bit + IEEE float `32`/`64`-bit + `WAVE_FORMAT_EXTENSIBLE` (`0xFFFE`), EBU Tech 3285 `bext`, `cue ` + `LIST/adtl` (`labl`/`note`), and `LIST/INFO` tags stored in `Map<string, string>`, with cumulative `MAX_CHUNKS` / `MAX_LABELS` enforcement across `LIST/adtl`.
- **AIFF / AIFC (`aiff.ts`)**: `FORM` + `AIFF`/`AIFC` (`COMM`, `SSND`, `MARK`, `NAME`, `AUTH`, PCM `8`/`16`/`24`/`32`-bit, `NONE`/`sowt`/`fl32`/`fl64`), with overflow-proof `BigInt` 80-bit IEEE 754 extended-precision float codecs (`decodeExtended80`, `encodeExtended80`).
- **Sun/NeXT AU / `.snd` (`au.ts`)**: Big-endian `.snd` (`PCM_S8`, `PCM_S16`, `PCM_S24`, `PCM_S32`, `IEEE_F32`, `IEEE_F64`, ITU-T G.711 mu-law and A-law, `0xFFFF_FFFF` unknown-size resolution, NUL-trimmed UTF-8 annotations).
- **Lossless FLAC Subset (`flac.ts`)**: Pure-TypeScript `BitReader`/`BitWriter`, `CONSTANT`/`VERBATIM`/`FIXED`/`LPC` subframes, `RICE`/`RICE2` partitions, `LEFT_SIDE`/`RIGHT_SIDE`/`MID_SIDE` stereo decorrelation, CRC-8 (`0x07`), CRC-16 (`0x8005`), and pure-TypeScript MD5 verification/emission.
- **Audacity Label Track `.txt` (`labels.ts`)**: Zero-regex incremental parser and formatter (`parseAudacityLabels`, `parseAudacityLabelsBytes`, `formatAudacityLabels`) enforcing `0.0 <= startSec <= endSec`, `WorkBudget`, `MAX_LABELS`, and `MAX_TEXT_BYTES`.

## Usage

```ts
import {
  AudioSamples,
  RiffVariant,
  WavFile,
  WavSampleFormat,
  encodeFlac,
  encodeWavRf64,
  parseFlac,
  parseWavRf64,
} from "@coding-adventures/audio-containers";

const samples = AudioSamples.intPcm(16, [[100, -100, 200, -200]]);
const wav = new WavFile({
  variant: RiffVariant.RIFF,
  sampleFormat: WavSampleFormat.PCM16,
  sampleRateHz: 48_000,
  samples,
});

const wavBytes = encodeWavRf64(wav);
const decodedWav = parseWavRf64(wavBytes);

const flacBytes = encodeFlac(48_000, samples);
const decodedFlac = parseFlac(flacBytes);
```
