# coding_adventures_dns (Dart)

Transport-agnostic DNS wire-format message codec.
The Dart lane of the Rust `dns-message` crate: structured questions
and answers serialize to wire bytes, and wire bytes parse back —
compression pointers, SRV records, and unknown record data included.
It opens no sockets and caches nothing.

```dart
import 'package:coding_adventures_dns/dns.dart';

final query = buildQuery(
    0x1234, DnsName.fromAscii('info.cern.ch'), DnsRecordType.a);
final bytes = serializeDnsMessage(query);
final parsed = parseDnsMessage(bytes);
print(parsed.ipv4Answers());
```

## API

- `DnsName.fromAscii(text)` parses dotted ASCII names (`.` is root);
  [DnsName.isRoot] and `toString` round-trip them.
- `buildQuery(id, name, qtype)` builds a recursive single-question
  query; `serializeDnsMessage` emits uncompressed wire bytes.
- `parseDnsMessage` reads all four sections, following compression
  pointers with loop and hop guards.
- [DnsMessage.isSuccess], `firstAnswerOfType`, `ipv4Answers`,
  `ipv6Answers`, `ptrAnswers`, and `serviceRecords` (answers plus
  additionals) read parsed responses.
- [DnsError] has 9 variants; `toString` mirrors the Rust `Debug`
  text, since the source defines no `Display`.
