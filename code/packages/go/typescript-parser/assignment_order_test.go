package typescriptparser

import (
	"testing"

	gt "github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools"
	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
	typescriptlexer "github.com/adhithyan15/coding-adventures/code/packages/go/typescript-lexer"
)

// ─────────────────────────────────────────────────────────────────────────────
// assignment_expression ordering (#22207)
//
// The grammar parser is an ordered-choice packrat PEG: an alternation commits
// to the FIRST alternative that matches and never revisits that choice when a
// later token fails. ts1.0, ts2.0, ts3.0, ts5.0 and ts5.8 listed
// conditional_expression first, so in `x = 5;` the conditional matched `x`,
// the alternation was done, and the statement then failed at `=`. The
// conditional also matches a prefix of `(a) => a` and `x as T`, so arrows,
// `as` and `satisfies` were unreachable in ts3.0–ts5.8 (ts4.0 included).
//
// The grammars now list the assignment form first and the conditional last.
// Which versions have which form:
//
//	form                          versions
//	----------------------------  ---------------
//	x = 5;  a.b = c;  ...         all six
//	x ??= y;                      ts5.0, ts5.8
//	(a) => a                      ts2.0 and later
//	async arrow, as, satisfies    ts3.0 and later
//
// The negative control moves the conditional back to the front of each
// embedded grammar and checks that `x = 5;` fails again.
// ─────────────────────────────────────────────────────────────────────────────

var orderVersions = []string{"ts1.0", "ts2.0", "ts3.0", "ts4.0", "ts5.0", "ts5.8"}

// assignmentNodes returns every assignment_expression built by the
// assignment form, i.e. whose first child is the left_hand_side_expression.
func assignmentNodes(ast *parser.ASTNode) []*parser.ASTNode {
	var found []*parser.ASTNode
	for _, node := range findNodes(ast, "assignment_expression") {
		if len(node.Children) == 0 {
			continue
		}
		if first, ok := node.Children[0].(*parser.ASTNode); ok && first.RuleName == "left_hand_side_expression" {
			found = append(found, node)
		}
	}
	return found
}

func mustParse(t *testing.T, source, version string) *parser.ASTNode {
	t.Helper()
	ast, err := ParseTypescript(source, version)
	if err != nil {
		t.Fatalf("%s: %q: %v", version, source, err)
	}
	return ast
}

func TestAssignmentsParseUnderEveryVersion(t *testing.T) {
	cases := []struct {
		source   string
		versions []string
	}{
		{"x = 5;", orderVersions},
		{"a.b = c;", orderVersions},
		{"a[i] += 1;", orderVersions},
		{"x = y = z;", orderVersions},
		{"x ??= y;", []string{"ts5.0", "ts5.8"}},
	}
	for _, tc := range cases {
		for _, version := range tc.versions {
			nodes := assignmentNodes(mustParse(t, tc.source, version))
			if len(nodes) == 0 {
				t.Errorf("%s: %q did not parse as an assignment", version, tc.source)
				continue
			}
			op, ok := nodes[0].Children[1].(*parser.ASTNode)
			if !ok || op.RuleName != "assignment_operator" {
				t.Errorf("%s: %q: second child is not assignment_operator", version, tc.source)
			}
		}
	}
}

func TestChainedAssignmentNestsRight(t *testing.T) {
	for _, version := range orderVersions {
		nodes := assignmentNodes(mustParse(t, "x = y = z;", version))
		if len(nodes) != 2 || nodes[0].Children[2] != interface{}(nodes[1]) {
			t.Errorf("%s: `y = z` is not the right operand of `x = ...`", version)
		}
	}
}

func TestOtherAssignmentAlternativesStillParse(t *testing.T) {
	ts3Plus := []string{"ts3.0", "ts4.0", "ts5.0", "ts5.8"}
	cases := []struct {
		source, rule string
		versions     []string
	}{
		{"a ? b : c;", "conditional_expression", orderVersions},
		{"(a) => a;", "arrow_function", orderVersions[1:]},
		{"a => a;", "arrow_function", orderVersions[1:]},
		{"x = (a) => a;", "arrow_function", orderVersions[1:]},
		{"async (a) => a;", "async_arrow_function", ts3Plus},
		{"function* g() { yield x; }", "yield_expression", ts3Plus},
		{"x as T;", "ts_as_expression", ts3Plus},
		{"x satisfies T;", "ts_satisfies_expression", ts3Plus},
		{"x = y as T;", "ts_as_expression", ts3Plus},
	}
	for _, tc := range cases {
		for _, version := range tc.versions {
			if len(findNodes(mustParse(t, tc.source, version), tc.rule)) == 0 {
				t.Errorf("%s: %q has no %s node", version, tc.source, tc.rule)
			}
		}
	}
	// A conditional is not mistaken for an assignment.
	for _, version := range orderVersions {
		if n := assignmentNodes(mustParse(t, "a ? b : c;", version)); len(n) != 0 {
			t.Errorf("%s: `a ? b : c;` parsed as an assignment", version)
		}
	}
}

// conditionalFirst copies grammar with conditional_expression moved back to
// the front of assignment_expression, the order ts5.8 had before #22207.
func conditionalFirst(t *testing.T, grammar *gt.ParserGrammar) *gt.ParserGrammar {
	t.Helper()
	rules := make([]gt.GrammarRule, len(grammar.Rules))
	copy(rules, grammar.Rules)
	for i, rule := range rules {
		if rule.Name != "assignment_expression" {
			continue
		}
		alt, ok := rule.Body.(gt.Alternation)
		if !ok {
			t.Fatalf("assignment_expression is %T, not an Alternation", rule.Body)
		}
		var conditional gt.GrammarElement
		var others []gt.GrammarElement
		for _, choice := range alt.Choices {
			if ref, ok := choice.(gt.RuleReference); ok && ref.Name == "conditional_expression" {
				conditional = choice
			} else {
				others = append(others, choice)
			}
		}
		if conditional == nil {
			t.Fatal("assignment_expression has no conditional_expression alternative")
		}
		rules[i].Body = gt.Alternation{Choices: append([]gt.GrammarElement{conditional}, others...)}
	}
	return &gt.ParserGrammar{Version: grammar.Version, Rules: rules}
}

func TestNegativeControlConditionalFirstFailsAssignment(t *testing.T) {
	for _, version := range orderVersions {
		legacy := conditionalFirst(t, VersionedParserGrammars[version])
		parse := func(source string) (*parser.ASTNode, error) {
			tokens, err := typescriptlexer.TokenizeTypescript(source, version)
			if err != nil {
				t.Fatalf("%s: tokenize %q: %v", version, source, err)
			}
			return parser.NewGrammarParser(tokens, legacy).Parse()
		}
		if _, err := parse("x = 5;"); err == nil {
			t.Errorf("%s: conditional-first grammar parsed `x = 5;`", version)
		}
		// The rebuilt grammar is otherwise intact.
		if _, err := parse("a ? b : c;"); err != nil {
			t.Errorf("%s: conditional-first grammar failed `a ? b : c;`: %v", version, err)
		}
	}
}
