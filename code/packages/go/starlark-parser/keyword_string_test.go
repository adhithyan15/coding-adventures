package starlarkparser

// A string literal is never a keyword or punctuation, however it is spelled
// (issue #24128).

import (
	"errors"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
)

// strayStrings counts the string tokens a rule other than atom or load holds:
// a string consumed as a keyword shows up there.
func strayStrings(n *parser.ASTNode) int {
	count := 0
	for _, child := range n.Children {
		switch c := child.(type) {
		case lexer.Token:
			if c.TypeName == "STRING" && n.RuleName != "atom" && n.RuleName != "load_stmt" && n.RuleName != "load_arg" {
				count++
			}
		case *parser.ASTNode:
			count += strayStrings(c)
		}
	}
	return count
}

func hasRule(n *parser.ASTNode, rule string) bool {
	if n.RuleName == rule {
		return true
	}
	for _, child := range n.Children {
		if c, ok := child.(*parser.ASTNode); ok && hasRule(c, rule) {
			return true
		}
	}
	return false
}

func TestStringsAreNeverKeywords(t *testing.T) {
	words := []string{"not", "lambda", "return", "break", "continue", "pass", "if", "else", "for",
		"in", "and", "or", "def", "load", "True", "False", "None", "(", "[", "{", ".", ":", ",", "="}
	for _, w := range words {
		for _, source := range []string{
			"x = \"" + w + "\" + y\n",
			"\"" + w + "\"\n",
			"x = [\"" + w + "\", {\"" + w + "\": 1}]\n",
		} {
			tree, err := ParseStarlark(source)
			if err != nil {
				t.Errorf("%q: %v", source, err)
				continue
			}
			if strayStrings(tree) != 0 || hasRule(tree, "return_stmt") || hasRule(tree, "lambda_expr") ||
				hasRule(tree, "break_stmt") || hasRule(tree, "pass_stmt") || hasRule(tree, "continue_stmt") {
				t.Errorf("%q: a string was parsed as syntax", source)
			}
		}
		// Between two operands a string is not an operator.
		if _, err := ParseStarlark("x = a \"" + w + "\" b\n"); err == nil && w != "(" {
			t.Errorf("x = a %q b parsed", w)
		}
	}
}

func TestParseErrorsShowTheStringAsWritten(t *testing.T) {
	_, err := ParseStarlark("x = a \"b\"\n")
	if err == nil || strings.Contains(err.Error(), "x00") || !strings.Contains(err.Error(), `"b"`) {
		t.Errorf("error = %v", err)
	}
	p, err := CreateStarlarkParser("x = \"v\"\n")
	if err != nil {
		t.Fatal(err)
	}
	if _, err := p.Parse(); err != nil {
		t.Fatal(err)
	}
	tree, err := p.Parse() // a second call must see the same values
	if err != nil {
		t.Fatal(err)
	}
	var values []string
	var walk func(n *parser.ASTNode)
	walk = func(n *parser.ASTNode) {
		for _, child := range n.Children {
			switch c := child.(type) {
			case lexer.Token:
				if c.TypeName == "STRING" {
					values = append(values, c.Value)
				}
			case *parser.ASTNode:
				walk(c)
			}
		}
	}
	walk(tree)
	if len(values) != 1 || values[0] != "v" {
		t.Errorf("values = %q", values)
	}
}

func TestBadSourceIsAnErrorNotAPanic(t *testing.T) {
	for _, source := range []string{"class = 1\n", "x = \"\\q\"\n", "\tx = 1\n"} {
		var lexErr *LexError
		if _, err := ParseStarlark(source); !errors.As(err, &lexErr) || lexErr.Error() == "" {
			t.Errorf("%q: %v", source, err)
		}
	}
}
