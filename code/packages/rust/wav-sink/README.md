# wav-sink

Hardened WAV file sink and reader on top of the `pcm-audio` RIFF/WAVE codec (MUS01 Stage 8).

Moves `PcmAudio` buffers to and from RIFF/WAVE through injected capabilities.

## The library takes capabilities

`write_wav` needs a `WavByteSink` (one method, `write_bytes`) and `read_wav` a
`WavByteSource` (one method, `read_bytes`). The crate root never opens a file.

Programs, and only programs, get file-backed ones from `wav_sink::host`. Each
grants one file in one direction:

```rust,no_run
use wav_sink::host::{WavFileSink, WavFileSource};
use wav_sink::{read_wav, write_wav};

fn copy(audio: &pcm_audio::PcmAudio) -> Result<(), wav_sink::WavSinkError> {
    write_wav(&mut WavFileSink::new("tone.wav", None)?, audio)?;
    let _again = read_wav(&mut WavFileSource::new("tone.wav", None)?)?;
    Ok(())
}
```

## Security & Verification Guarantees

- **Safety**: `#![forbid(unsafe_code)]`, zero external dependencies (pure `std`).
- **Required capabilities**: Explicitly scoped `fs:read` and `fs:write` in `required_capabilities.json`.
- **CWE-22 (Path Traversal & Symlink Defense)**, in `wav_sink::host`:
  - Rejects empty paths and NUL bytes.
  - Rejects any `..` path components.
  - Requires `.wav` or `.wave` extension (case-insensitive).
  - Enforces `base_dir` containment when provided.
  - Refuses symbolic links it finds on the target and ancestors via
    `symlink_metadata`, and opens with `O_NOFOLLOW | O_NONBLOCK` where known.
  - **Remaining gap:** the check and the open are separate steps. A parent
    directory swapped for a link in between is followed on every platform
    (`std` has no `openat`). A link swapped in as the final component is
    refused on Linux/Android (x86, x86_64, arm, aarch64, riscv, powerpc,
    loongarch64, s390x), macOS, iOS, FreeBSD and OpenBSD, and followed
    elsewhere, Windows included. The same applies to the FIFO protection.
  - Re-verifies regular file on open.
- **CWE-400 (Resource Exhaustion)**:
  - Reads bounded up front by `MAX_WAV_BYTES = 64 MiB`.
  - Sources are asked for at most `MAX_WAV_BYTES + 1` bytes and their answer is checked.
- **Verification Warrant**: `wav-sink.warrant` and `code/specs/wav-sink.warrant`.
