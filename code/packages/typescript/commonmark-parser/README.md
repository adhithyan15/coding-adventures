# @coding-adventures/commonmark-parser

CommonMark 0.31.2 compliant Markdown parser that produces a typed Document AST (`DocumentNode`) from Markdown source text.

## Usage

```typescript
import { parse } from "@coding-adventures/commonmark-parser";
import { toHtml } from "@coding-adventures/document-ast-to-html";

const ast = parse("# Hello\n\nWorld\n");
const html = toHtml(ast);
```

## Architecture

1. **Block parser** (`block-parser.ts`) — parses headings, paragraphs, code blocks, lists, blockquotes, thematic breaks, HTML blocks, and link reference definitions.
2. **Inline parser** (`inline-parser.ts`) — resolves emphasis, strong emphasis, links, images, code spans, autolinks, inline HTML, and hard/soft breaks.
3. **Scanner & entities** (`scanner.ts`, `entities.ts`) — cursor-based scanner with tab expansion and HTML5 named/numeric entity decoding.

## Development

```sh
npm ci
npm run build
npm test
```
