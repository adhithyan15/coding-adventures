/// Public entry point: parses GFM Markdown into a DocumentNode.
library;

import 'package:coding_adventures_document_ast/document_ast.dart';

import 'block_parser.dart';
import 'inline_parser.dart';

export 'block_parser.dart'
    show FinalBlock, LinkRefMap, LinkReference, parseBlocks;
export 'entities.dart' show decodeEntities, decodeEntity, lookupNamedEntity;
export 'inline_parser.dart' show parseInline, resolveDocument;
export 'scanner.dart'
    show
        Scanner,
        isAsciiPunctuation,
        isAsciiWhitespace,
        isDigit,
        isUnicodePunctuation,
        isUnicodeWhitespace,
        normalizeLinkLabel,
        normalizeUrl;

/// Library version, mirroring the reference crate.
const String version = '0.1.0';

/// Parses a GitHub Flavored Markdown string into a [DocumentNode] AST:
/// phase 1 builds block structure, phase 2 fills in inline content.
DocumentNode parse(String markdown) {
  final parsed = parseBlocks(markdown);
  return resolveDocument(parsed.$1, parsed.$2);
}
