# coding_adventures_xml_parser (Dart)

Namespace-aware XML parser driven by the compiled `xml.grammar`
grammar. The Dart lane of the Rust `xml-parser` crate — one language
definition (`code/grammars/xml/xml.grammar`) powers every
implementation. Milestone M1 of the OOXML effort: the AST is designed
to be consumed by an OPC package reader.

```dart
import 'package:coding_adventures_xml_parser/xml_parser.dart';

final doc = parseXml('<note lang="en"><to>Alice</to></note>');
print(doc.root.localName);
// note
```

## API

- `parseXml(source)` parses into a namespace-aware [XmlDocument].
- `tryParseXml(source)` is the nullable twin: `null` instead of
  throwing, with idiomatic Dart nullability. The reference exposes
  no twin beyond `parse_xml` itself; this exists for lane API
  consistency.
- `createXmlParser(source)` returns the underlying `GrammarParser`
  for callers that want the raw generic tree.
- Failures throw [XmlParseError] (message plus optional 1-based
  line/column): malformed XML, unbound prefixes, bad entities.
- The AST vocabulary ([XmlDocument], [XmlElement], [XmlAttribute],
  [XmlNode]) and namespace helpers ([NamespaceStack],
  [splitQname], [decodeEntities], [xmlNamespace],
  [xmlnsNamespace]) mirror the reference's public modules.

## Deliberate divergences from the reference

- Errors propagate as the thrown structured `XmlParseError`
  instead of a `Result`: Dart lanes throw (the lexer/parser
  precedent) rather than modelling `Result`.
- The `XmlNode` union keeps the reference's shape (including the
  element wrapper) with Dart-idiomatic variant names
  (`ElementNode`, `TextNode`, `CDataNode`, `CommentNode`,
  `ProcessingInstructionNode`).
- The builder lives public-in-src (barrel-hidden) so its helpers
  pin with direct unit tests; the reference keeps them private.
- The lexer's known whitespace limitation is inherited verbatim: a
  space immediately following an entity reference is consumed by
  the lexer, so `<p>a &amp; b</p>` yields `"a &b"`. The parser
  faithfully decodes whatever tokens it is handed.
- Like the reference, only the five predefined entities are
  understood (no DTD) — exactly the subset OOXML uses.
