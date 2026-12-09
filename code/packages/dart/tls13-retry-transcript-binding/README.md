# coding_adventures_tls13_retry_transcript_binding

A Dart port of the `tls13-retry-transcript-binding` Rust crate:
exact-message TLS 1.3 HelloRetryRequest transcript composition.

The transcript is built only from the four decoded messages
retained by a retry-selection proof — first ClientHello,
HelloRetryRequest rewrite, second ClientHello, final
ServerHello — under a caller-owned byte policy. It accepts
no detached bytes and grants no handshake authority.

```dart
import 'package:coding_adventures_tls13_retry_transcript_binding/tls13_retry_transcript_binding.dart';

final bound = bindRetryTranscript(selection, policy);
final snapshot = bound.transcript.snapshot();
```

Policy and hash failures throw the dependency
`TranscriptError`.
