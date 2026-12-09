# coding_adventures_tls13_named_group_policy (Dart)

Data-driven TLS 1.3 named-group policy and immutable
parameters: wire identifiers bound to key-agreement routing
and exact lengths. Parses no key share and provides no TLS.
The Dart lane of the Rust `tls13-named-group-policy` crate.

```dart
final policy = NamedGroupPolicy([NamedGroup.x25519]);
final selected = policy.select(0x001d);
selected.validateKeyExchangeLength(32);
```

## API

- [NamedGroupPolicy] — the validated allowlist (`allows`,
  `select`).
- [NamedGroup] — the two reviewed groups (`fromWireId`,
  `wireId`, `parameters`).
- [NamedGroupParameters] — the bound descriptor.
- [SelectedNamedGroup] — the authorized selection
  (`parameters`, `validateKeyExchangeLength`,
  `validateSharedSecretLength`).
- [KeyAgreementAlgorithm] — the routing identifiers.
- [PolicyError] (6 payload-free variants) — thrown on
  failure, mirroring the reference's `Result`.
- [supportedNamedGroupCount] — the framing constant (2).

Porting notes: out-of-range wire integers join the
reference's unknown-identifier channel (the reference's
`u16` domain check covers every other value). Error
renderings carry the reference's `Display` text (Dart has
a single rendering channel); value renderings mirror the
reference's derived `Debug` byte-exactly. Parameters
equality compares the determining group only (all fields
are pure functions of it).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 6
  reference tests (descriptors, unknown identifiers,
  policy shape, authorization, length validation, stable
  redacted errors) and pins every error equality and
  rendering plus value equality and rendering.
- **Edge** (`test/edge_test.dart`): out-of-range wire
  identifiers, duplicate positions, full policies, both
  groups' lengths, negative lengths, and enum shapes.
- **Property** (`test/prop_test.dart`): 3 seeded properties
  over the in-lane `pbt` package (identifier decoding,
  definition model, end-to-end selection).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (asserts totality,
  determinism, and selection binding); 100% line coverage
  with all branches hit.
- **Differential**: twin Rust/Dart drivers over policy
  fixtures and seeded random corpora agree verdict-for-verdict
  (see the warehouse notes).
