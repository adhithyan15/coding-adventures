# formatdoc

Dart lane of the Rust `format-doc` crate: Wadler-style document
algebra (`Doc` builders, `layoutDoc`, `renderText`).

```dart
import 'package:coding_adventures_formatdoc/formatdoc.dart';

final doc = group(concat([
  text('foo('),
  indent(concat([softline(), text('bar,'), line(), text('baz')]), 1),
  softline(),
  text(')'),
]));
renderText(layoutDoc(doc, LayoutOptions(printWidth: 8)));
// 'foo(\n  bar,\n  baz\n)'
```

Notes:

- Identifiers are camelCase (`layoutDoc`, `printWidth`); behaviour
  mirrors the crate exactly.
- Widths count Unicode scalar values (`runes.length`), matching the
  crate's `chars().count()` — astral text measures 1 cell per scalar.
- `layoutDoc` throws a `RangeError` when `printWidth` is 0 (the
  crate panics; both untyped). Negative sizes throw too.
- Resource note: group fitting rescans flat content (quadratic on
  adversarial group counts) and huge widths allocate accordingly —
  this mirrors the crate; cap untrusted input size.
- `Doc` has no `==`, like the crate (match on the variants). The
  layout types implement `==`/hashCode.
