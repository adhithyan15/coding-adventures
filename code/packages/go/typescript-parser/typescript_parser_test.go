package typescriptparser

import (
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
)

// ─────────────────────────────────────────────────────────────────────────────
// Generic-grammar tests (version = "")
//
// These tests use the default grammar and confirm that the version-agnostic
// code path continues to work exactly as it did in v0.1.x.
// ─────────────────────────────────────────────────────────────────────────────

func TestParseTypescript(t *testing.T) {
	source := "let x = 1 + 2;"
	program, err := ParseTypescript(source, "")
	if err != nil {
		t.Fatalf("Failed to parse TypeScript code: %v", err)
	}

	if program.RuleName != "program" {
		t.Fatalf("Expected program rule at root, got %s", program.RuleName)
	}
}

// ─────────────────────────────────────────────────────────────────────────────
// Versioned-grammar tests
//
// Each test confirms that the file-routing logic reaches a real grammar file
// and that the parser produces a valid program node. We do not inspect deeper
// into the AST because the exact shape differs per version.
// ─────────────────────────────────────────────────────────────────────────────

// TestParseTypescriptVersion_ts10 verifies TypeScript 1.0 grammar loading.
// TypeScript 1.0 (April 2014): `var` was the primary declaration keyword.
func TestParseTypescriptVersion_ts10(t *testing.T) {
	program, err := ParseTypescript("var x = 1;", "ts1.0")
	if err != nil {
		t.Fatalf("Failed to parse with ts1.0: %v", err)
	}
	if program.RuleName != "program" {
		t.Fatalf("Expected program rule, got %s", program.RuleName)
	}
}

// TestParseTypescriptVersion_ts20 verifies TypeScript 2.0 grammar loading.
// TypeScript 2.0 (September 2016) introduced strict null checks.
func TestParseTypescriptVersion_ts20(t *testing.T) {
	program, err := ParseTypescript("var x = 1;", "ts2.0")
	if err != nil {
		t.Fatalf("Failed to parse with ts2.0: %v", err)
	}
	if program.RuleName != "program" {
		t.Fatalf("Expected program rule, got %s", program.RuleName)
	}
}

// TestParseTypescriptVersion_ts30 verifies TypeScript 3.0 grammar loading.
// TypeScript 3.0 (July 2018) added project references and the `unknown` type.
func TestParseTypescriptVersion_ts30(t *testing.T) {
	program, err := ParseTypescript("var x = 1;", "ts3.0")
	if err != nil {
		t.Fatalf("Failed to parse with ts3.0: %v", err)
	}
	if program.RuleName != "program" {
		t.Fatalf("Expected program rule, got %s", program.RuleName)
	}
}

// TestParseTypescriptVersion_ts40 verifies TypeScript 4.0 grammar loading.
// TypeScript 4.0 (August 2020) added variadic tuple types.
func TestParseTypescriptVersion_ts40(t *testing.T) {
	program, err := ParseTypescript("const x = 1;", "ts4.0")
	if err != nil {
		t.Fatalf("Failed to parse with ts4.0: %v", err)
	}
	if program.RuleName != "program" {
		t.Fatalf("Expected program rule, got %s", program.RuleName)
	}
}

// TestParseTypescriptVersion_ts50 verifies TypeScript 5.0 grammar loading.
// TypeScript 5.0 (March 2023) introduced the updated decorators specification.
func TestParseTypescriptVersion_ts50(t *testing.T) {
	program, err := ParseTypescript("const x = 1;", "ts5.0")
	if err != nil {
		t.Fatalf("Failed to parse with ts5.0: %v", err)
	}
	if program.RuleName != "program" {
		t.Fatalf("Expected program rule, got %s", program.RuleName)
	}
}

// TestParseTypescriptVersion_ts58 verifies TypeScript 5.8 grammar loading.
// TypeScript 5.8 (February 2025) is the latest stable release.
func TestParseTypescriptVersion_ts58(t *testing.T) {
	program, err := ParseTypescript("const x = 1;", "ts5.8")
	if err != nil {
		t.Fatalf("Failed to parse with ts5.8: %v", err)
	}
	if program.RuleName != "program" {
		t.Fatalf("Expected program rule, got %s", program.RuleName)
	}
}

// ─────────────────────────────────────────────────────────────────────────────
// ts5.8 template literals
//
// The ts5.8 lexer uses lexer modes to split a template literal at each
// `${ ... }` substitution:
//
//	source           tokens
//	---------------  ----------------------------------------------------
//	`plain`          TEMPLATE_NO_SUB
//	`a${b}c`         TEMPLATE_HEAD  b  TEMPLATE_TAIL
//	`a${b}c${d}e`    TEMPLATE_HEAD  b  TEMPLATE_MIDDLE  d  TEMPLATE_TAIL
//	`${a}${b}`       TEMPLATE_HEAD  a  TEMPLATE_MIDDLE  b  TEMPLATE_TAIL
//
// Every substitution is followed by MIDDLE or TAIL, so the grammar has to
// read one more expression before the closing TEMPLATE_TAIL:
//
//	template_literal = TEMPLATE_NO_SUB
//	                 | TEMPLATE_HEAD { expression TEMPLATE_MIDDLE }
//	                   expression TEMPLATE_TAIL ;
//
// The old rule (`TEMPLATE_HEAD { template_span } TEMPLATE_TAIL`, with
// `template_span = expression TEMPLATE_MIDDLE`) dropped that last expression,
// so every template with a substitution failed to parse.
// ─────────────────────────────────────────────────────────────────────────────

// findNodes returns every node in the tree whose rule is ruleName.
func findNodes(node *parser.ASTNode, ruleName string) []*parser.ASTNode {
	var found []*parser.ASTNode
	if node.RuleName == ruleName {
		found = append(found, node)
	}
	for _, child := range node.Children {
		if sub, ok := child.(*parser.ASTNode); ok {
			found = append(found, findNodes(sub, ruleName)...)
		}
	}
	return found
}

// tokenTypes lists the type names of every token under node, in source order.
// Tokens are matched by their EffectiveTypeName method, so this test does not
// need to import the lexer package.
func tokenTypes(node *parser.ASTNode) []string {
	var types []string
	for _, child := range node.Children {
		switch c := child.(type) {
		case *parser.ASTNode:
			types = append(types, tokenTypes(c)...)
		case interface{ EffectiveTypeName() string }:
			types = append(types, c.EffectiveTypeName())
		}
	}
	return types
}

// TestParseTypescriptTs58TemplateLiterals parses each template shape with the
// ts5.8 grammar and checks the single template_literal node it produces.
func TestParseTypescriptTs58TemplateLiterals(t *testing.T) {
	cases := []struct {
		name   string
		source string
		tokens []string
	}{
		{"one substitution", "let x = `a${b}c`;",
			[]string{"TEMPLATE_HEAD", "NAME", "TEMPLATE_TAIL"}},
		{"two substitutions", "let y = `a${b}c${d}e`;",
			[]string{"TEMPLATE_HEAD", "NAME", "TEMPLATE_MIDDLE", "NAME", "TEMPLATE_TAIL"}},
		{"no substitution", "let z = `plain`;",
			[]string{"TEMPLATE_NO_SUB"}},
		{"only substitutions", "let w = `${a}${b}`;",
			[]string{"TEMPLATE_HEAD", "NAME", "TEMPLATE_MIDDLE", "NAME", "TEMPLATE_TAIL"}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			program, err := ParseTypescript(tc.source, "ts5.8")
			if err != nil {
				t.Fatalf("ParseTypescript(%q, ts5.8): %v", tc.source, err)
			}
			if program.RuleName != "program" {
				t.Fatalf("Expected program rule, got %s", program.RuleName)
			}
			templates := findNodes(program, "template_literal")
			if len(templates) != 1 {
				t.Fatalf("Expected 1 template_literal node, got %d", len(templates))
			}
			if got := tokenTypes(templates[0]); !reflect.DeepEqual(got, tc.tokens) {
				t.Fatalf("template_literal tokens = %v, want %v", got, tc.tokens)
			}
		})
	}
}

// ─────────────────────────────────────────────────────────────────────────────
// Error-path tests
// ─────────────────────────────────────────────────────────────────────────────

// TestParseTypescriptUnknownVersion confirms that an unrecognised version
// string returns an error rather than silently routing to the wrong grammar.
func TestParseTypescriptUnknownVersion(t *testing.T) {
	_, err := ParseTypescript("let x = 1;", "ts99.0")
	if err == nil {
		t.Fatal("Expected error for unknown version, got nil")
	}
}
