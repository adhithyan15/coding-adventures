package starlarkparser

// A string literal is never a keyword or punctuation, however it is spelled
// (issue #24128).

import (
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
)

// ownTokens counts the tokens that are direct children of a rule node and are
// strings: a string consumed as a keyword shows up outside "atom".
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
