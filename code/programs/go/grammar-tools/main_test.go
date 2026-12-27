package main

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// grammarsDir returns the path to the repo's code/grammars directory.
func grammarsDir(t *testing.T) string {
	t.Helper()
	root := findRoot()
	return filepath.Join(root, "code", "grammars")
}

// grammarFile returns the path to a file in code/grammars, skipping the test
// if the file does not exist (it may not be present in all CI environments).
func grammarFile(t *testing.T, name string) string {
	t.Helper()
	path := filepath.Join(grammarsDir(t), name)
	if _, err := os.Stat(path); os.IsNotExist(err) {
		t.Skipf("grammar file not found: %s", path)
	}
	return path
}

// ----------------------------------------------------------------------------
// validateCommand
// ----------------------------------------------------------------------------

func TestValidateCommandSucceedsOnJSON(t *testing.T) {
	tokens := grammarFile(t, "json/json.tokens")
	grammar := grammarFile(t, "json/json.grammar")
	if code := validateCommand(tokens, grammar); code != 0 {
		t.Errorf("expected exit 0, got %d", code)
	}
}

func TestValidateCommandSucceedsOnLisp(t *testing.T) {
	tokens := grammarFile(t, "lisp/lisp.tokens")
	grammar := grammarFile(t, "lisp/lisp.grammar")
	if code := validateCommand(tokens, grammar); code != 0 {
		t.Errorf("expected exit 0, got %d", code)
	}
}

func TestValidateCommandMissingTokens(t *testing.T) {
	if code := validateCommand("/nonexistent/x.tokens", "any.grammar"); code != 1 {
		t.Errorf("expected exit 1, got %d", code)
	}
}

func TestValidateCommandMissingGrammar(t *testing.T) {
	tokens := grammarFile(t, "json/json.tokens")
	if code := validateCommand(tokens, "/nonexistent/x.grammar"); code != 1 {
		t.Errorf("expected exit 1, got %d", code)
	}
}

// ----------------------------------------------------------------------------
// validateTokensOnly
// ----------------------------------------------------------------------------

func TestValidateTokensOnlySucceeds(t *testing.T) {
	tokens := grammarFile(t, "json/json.tokens")
	if code := validateTokensOnly(tokens); code != 0 {
		t.Errorf("expected exit 0, got %d", code)
	}
}

func TestValidateTokensOnlyMissingFile(t *testing.T) {
	if code := validateTokensOnly("/nonexistent/x.tokens"); code != 1 {
		t.Errorf("expected exit 1, got %d", code)
	}
}

// ----------------------------------------------------------------------------
// validateGrammarOnly
// ----------------------------------------------------------------------------

func TestValidateGrammarOnlySucceeds(t *testing.T) {
	grammar := grammarFile(t, "json/json.grammar")
	if code := validateGrammarOnly(grammar); code != 0 {
		t.Errorf("expected exit 0, got %d", code)
	}
}

func TestValidateGrammarOnlyMissingFile(t *testing.T) {
	if code := validateGrammarOnly("/nonexistent/x.grammar"); code != 1 {
		t.Errorf("expected exit 1, got %d", code)
	}
}

// ----------------------------------------------------------------------------
// dispatch
// ----------------------------------------------------------------------------

func TestDispatchUnknownCommandReturns2(t *testing.T) {
	if code := dispatch("unknown", []string{}, "", "generated", false); code != 2 {
		t.Errorf("expected exit 2, got %d", code)
	}
}

func TestDispatchValidateWrongCountReturns2(t *testing.T) {
	if code := dispatch("validate", []string{"only-one.tokens"}, "", "generated", false); code != 2 {
		t.Errorf("expected exit 2, got %d", code)
	}
}

func TestDispatchValidateTokensNoFilesReturns2(t *testing.T) {
	if code := dispatch("validate-tokens", []string{}, "", "generated", false); code != 2 {
		t.Errorf("expected exit 2, got %d", code)
	}
}

func TestDispatchValidateGrammarNoFilesReturns2(t *testing.T) {
	if code := dispatch("validate-grammar", []string{}, "", "generated", false); code != 2 {
		t.Errorf("expected exit 2, got %d", code)
	}
}

func TestDispatchValidateDispatches(t *testing.T) {
	tokens := grammarFile(t, "json/json.tokens")
	grammar := grammarFile(t, "json/json.grammar")
	if code := dispatch("validate", []string{tokens, grammar}, "", "generated", false); code != 0 {
		t.Errorf("expected exit 0, got %d", code)
	}
}

// ----------------------------------------------------------------------------
// compileTokensCommand
// ----------------------------------------------------------------------------

func TestCompileTokensCommandSucceeds(t *testing.T) {
	tokens := grammarFile(t, "json/json.tokens")
	if code := compileTokensCommand(tokens, "", "generated", false); code != 0 {
		t.Errorf("expected exit 0, got %d", code)
	}
}

func TestCompileTokensCommandMissingFile(t *testing.T) {
	if code := compileTokensCommand("/nonexistent/x.tokens", "", "generated", false); code != 1 {
		t.Errorf("expected exit 1, got %d", code)
	}
}

func TestCompileTokensCommandWritesFile(t *testing.T) {
	tokens := grammarFile(t, "json/json.tokens")
	out := filepath.Join(t.TempDir(), "json_tokens.go")
	if code := compileTokensCommand(tokens, out, "generated", false); code != 0 {
		t.Errorf("expected exit 0, got %d", code)
	}
	data, err := os.ReadFile(out)
	if err != nil {
		t.Fatalf("output file not written: %v", err)
	}
	content := string(data)
	if !strings.Contains(content, "TokenGrammarData") {
		t.Error("expected 'TokenGrammarData' in generated code")
	}
	if !strings.Contains(content, "DO NOT EDIT") {
		t.Error("expected 'DO NOT EDIT' header in generated code")
	}
}

// ----------------------------------------------------------------------------
// compileGrammarCommand
// ----------------------------------------------------------------------------

func TestCompileGrammarCommandSucceeds(t *testing.T) {
	grammar := grammarFile(t, "json/json.grammar")
	if code := compileGrammarCommand(grammar, "", "generated", false); code != 0 {
		t.Errorf("expected exit 0, got %d", code)
	}
}

func TestCompileGrammarCommandMissingFile(t *testing.T) {
	if code := compileGrammarCommand("/nonexistent/x.grammar", "", "generated", false); code != 1 {
		t.Errorf("expected exit 1, got %d", code)
	}
}

func TestCompileGrammarCommandWritesFile(t *testing.T) {
	grammar := grammarFile(t, "json/json.grammar")
	out := filepath.Join(t.TempDir(), "json_parser.go")
	if code := compileGrammarCommand(grammar, out, "generated", false); code != 0 {
		t.Errorf("expected exit 0, got %d", code)
	}
	data, err := os.ReadFile(out)
	if err != nil {
		t.Fatalf("output file not written: %v", err)
	}
	content := string(data)
	if !strings.Contains(content, "ParserGrammarData") {
		t.Error("expected 'ParserGrammarData' in generated code")
	}
	if !strings.Contains(content, "DO NOT EDIT") {
		t.Error("expected 'DO NOT EDIT' header in generated code")
	}
}

// ----------------------------------------------------------------------------
// dispatch — compile commands
// ----------------------------------------------------------------------------

func TestDispatchCompileTokensNoFilesReturns2(t *testing.T) {
	if code := dispatch("compile-tokens", []string{}, "", "generated", false); code != 2 {
		t.Errorf("expected exit 2, got %d", code)
	}
}

func TestDispatchCompileGrammarNoFilesReturns2(t *testing.T) {
	if code := dispatch("compile-grammar", []string{}, "", "generated", false); code != 2 {
		t.Errorf("expected exit 2, got %d", code)
	}
}

func TestDispatchCompileTokensDispatches(t *testing.T) {
	tokens := grammarFile(t, "json/json.tokens")
	if code := dispatch("compile-tokens", []string{tokens}, "", "generated", false); code != 0 {
		t.Errorf("expected exit 0, got %d", code)
	}
}

func TestDispatchCompileGrammarDispatches(t *testing.T) {
	grammar := grammarFile(t, "json/json.grammar")
	if code := dispatch("compile-grammar", []string{grammar}, "", "generated", false); code != 0 {
		t.Errorf("expected exit 0, got %d", code)
	}
}

// ----------------------------------------------------------------------------
// compileGrammarTwigCommand and F12 relex sections
// ----------------------------------------------------------------------------

// writeTwigInputs writes a tiny .grammar and .tokens pair to a temp dir.
func writeTwigInputs(t *testing.T, grammar string) (string, string) {
	t.Helper()
	dir := t.TempDir()
	g := filepath.Join(dir, "tiny.grammar")
	tk := filepath.Join(dir, "tiny.tokens")
	if err := os.WriteFile(g, []byte(grammar), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(tk, []byte("NAME = /[a-z]+/\nSLASH = \"/\"\nREGEX = /\\/[a-z]+\\//\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	return g, tk
}

func TestCompileGrammarTwigWithoutRelexStillWorks(t *testing.T) {
	g, tk := writeTwigInputs(t, "program = NAME { SLASH NAME } ;\n")
	out := filepath.Join(t.TempDir(), "cst-parser.tw")
	if code := compileGrammarTwigCommand(g, tk, out, false); code != 0 {
		t.Fatalf("expected exit 0, got %d", code)
	}
	if b, err := os.ReadFile(out); err != nil || !strings.Contains(string(b), "compiler/cst-parser") {
		t.Fatalf("no Twig parser written: %v", err)
	}
}

func TestCompileGrammarTwigRefusesARelexSection(t *testing.T) {
	g, tk := writeTwigInputs(t, "relex:\n  REGEX from SLASH in mode regex\n\nprogram = NAME { SLASH NAME } [ REGEX ] ;\n")
	out := filepath.Join(t.TempDir(), "cst-parser.tw")
	for _, force := range []bool{false, true} {
		if code := compileGrammarTwigCommand(g, tk, out, force); code != 1 {
			t.Fatalf("force=%v: expected exit 1, got %d", force, code)
		}
	}
	if _, err := os.Stat(out); !os.IsNotExist(err) {
		t.Fatalf("a Twig parser was written for a grammar with a relex: section")
	}
}

func TestCompileGrammarTwigRefusesAnEmptyRelexSection(t *testing.T) {
	g, tk := writeTwigInputs(t, "relex:\n\nprogram = NAME ;\n")
	if code := compileGrammarTwigCommand(g, tk, "", false); code != 1 {
		t.Fatalf("expected exit 1, got %d", code)
	}
}
