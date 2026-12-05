/// GFM Markdown parser. The Dart lane of `gfm-parser`: two-phase
/// block/inline parsing into a `document-ast` DocumentNode.
library;

export 'src/block_parser.dart'
    show
        FinalBlock,
        LinkRefMap,
        LinkReference,
        ListMarker,
        parseBlocks,
        parseListMarker;
export 'src/entities.dart' show decodeEntities, decodeEntity, lookupNamedEntity;
export 'src/gfm_parser.dart' show parse, version;
export 'src/inline_parser.dart' show parseInline, resolveDocument;
export 'src/scanner.dart'
    show
        Scanner,
        isAsciiPunctuation,
        isAsciiWhitespace,
        isDigit,
        isUnicodePunctuation,
        isUnicodeWhitespace,
        normalizeLinkLabel,
        normalizeUrl;
