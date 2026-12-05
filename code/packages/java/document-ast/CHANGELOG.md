# Changelog

## [Unreleased]

### Changed
- Migrate test suite from JUnit 5 to `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`) emitting TAP v14 offline with no external test repositories.

## 0.1.0 — 2026-04-04

### Added
- Sealed interface hierarchy: Node, BlockNode, InlineNode
- 13 block node types: Document, Heading, Paragraph, CodeBlock, Blockquote, List, ListItem, TaskItem, ThematicBreak, RawBlock, Table, TableRow, TableCell
- 11 inline node types: Text, Emphasis, Strong, Strikethrough, CodeSpan, Link, Image, Autolink, RawInline, HardBreak, SoftBreak
- TableAlignment enum
- Full test suite with type tests and structural tests
