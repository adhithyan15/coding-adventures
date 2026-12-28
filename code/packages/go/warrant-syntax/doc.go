// Package warrantsyntax is an independent reading of Warrant source, written
// in Go (VER04z).
//
// # Why a second reader
//
// Warrant is the repository's specification language. Until now, only one
// program read a `.warrant` file completely: the Rust crate
// `rust/warrant-grammar`. If that one reader has a bug, nothing notices,
// because there is nothing to disagree with it.
//
// This package is a second reader. It is written from the specifications,
// VER04a (source admission) and VER04b (significant layout), not by
// translating Rust's output. Both readers then answer the same frozen
// questions, the `warrant-layout-v1` fixtures. Where they agree, two
// independent readings back the answer. Where they disagree, one of them, or
// the specification, is wrong, and someone has to find out which.
//
// # The two stages in this package
//
//		bytes ──Admit──▶ SourceDocument ──CaptureLayout──▶ []LayoutToken
//		        (VER04a)                  (VER04b)
//
//	 1. Admit checks that the bytes can be Warrant source at all: bounded in
//	    size, valid UTF-8, no byte-order mark, no NUL, and no lone carriage
//	    return. It then folds each CRLF into one LF. It keeps a small table so
//	    that any position in the folded text maps back to the exact original
//	    byte, line and column.
//	 2. CaptureLayout turns the folded text into tokens. Warrant uses
//	    indentation for structure, like Python, so this stage also produces
//	    the invisible INDENT, DEDENT and NEWLINE tokens that a parser needs.
//
// Neither stage parses a document. Whether the tokens form a valid Warrant
// file is the next slice's job (VER04z §2, G2).
//
// # No authority
//
// Nothing here touches the host. Functions take bytes and return values, so
// the package can be fuzzed, run in any sandbox, and used by Kiln without
// granting it anything (CLAUDE.md items 16 to 18).
package warrantsyntax
