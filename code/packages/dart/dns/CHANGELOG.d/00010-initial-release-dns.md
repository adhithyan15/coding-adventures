## 0.1.0

- Initial Dart lane of the dns-message crate: `DnsName` plus the
  header/flag/question/record/message types transcribed field-for-field
  (`lib/src/dns.dart`), `buildQuery` / `parseDnsMessage` /
  `serializeDnsMessage` with the same gates in the same order, and a
  9-variant `DnsError` vocabulary whose `toString` mirrors the Rust
  `Debug` text byte-for-byte (the source defines no `Display`).
