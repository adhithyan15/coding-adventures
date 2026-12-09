# coding_adventures_form_urlencoded (Dart)

Bounded allocation-free `application/x-www-form-urlencoded`
serialization: ordered borrowed UTF-8 name/value pairs are
validated under explicit ceilings, then serialized into
caller-owned storage. The Dart lane of the Rust
`form-urlencoded` crate.

```dart
final form = validateFormUrlencoded(
  [const FormUrlEncodedField('grant_type', 'authorization_code')],
  FormUrlEncodedLimits(16, 1024, 4096),
);
final output = Uint8List(form.encodedLength);
final encoded = encodeFormUrlencoded(form, output);
```

## API

- [validateFormUrlencoded] — validate an ordered field
  sequence and calculate its exact encoded size (count,
  then per field name, value, and running output checks).
- [encodeFormUrlencoded] — serialize validated evidence
  into caller-owned storage, returning a view of the
  written prefix; short buffers throw and stay unchanged.
- [FormUrlEncodedField] — one borrowed name/value pair
  (rendering redacts both components).
- [FormUrlEncodedLimits] — the validated ceilings
  (`maximumFields`, `maximumComponentBytes`,
  `maximumOutputBytes`); zero is valid.
- [FormUrlEncoded] — the validated evidence (`fields`,
  `encodedLength`).
- [FormUrlEncodedError] (6 categories) — thrown on
  failure, mirroring the reference's `Result`.
- [maxFormUrlencodedFields]/
  [maxFormUrlencodedComponentBytes]/
  [maxFormUrlencodedOutputBytes] — the package ceilings
  (64 fields, 16 KiB per component, 64 KiB of output).

Porting notes: error renderings carry the reference's
`Display` text (Dart has a single rendering channel; the
reference `{:?}` variant spellings are transcribed in the
differential driver instead); the reference `checked_add`
chain is plain addition with a proof comment (the running
total stays below 2^23); the borrowed field slice becomes
a pinned unmodifiable copy; negative limit inputs are
unrepresentable as the reference `usize` parameters, so
they join the invalid-limits channel; lone surrogates in
Dart strings follow `utf8.encode` substitution (U+FFFD),
a Dart-only domain the reference `&str` inputs cannot
express.
