package typescriptparser

import (
	"reflect"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
)

// ─────────────────────────────────────────────────────────────────────────────
// ts5.8 grammar gaps (#21879)
//
// The grammar parser is an ordered-choice packrat PEG: an alternation commits
// to the FIRST alternative that matches and never comes back when a later
// token fails. Contextual words such as `keyof`, `readonly`, `infer`, `type`
// and `as` lex as NAME, so a rule that accepts a bare NAME matches a prefix of
// the form that starts with the word. ts5.8.grammar had six gaps of that kind
// or of plain omission; the ts5.8 block of grammar_data.go is regenerated
// from the fixed grammar:
//
//	rule                  source that did not parse
//	--------------------  ------------------------------------
//	primary_type          keyof T, readonly T[], infer U
//	conditional_type      T extends U ? X : Y
//	import/export spec.   { type X }, { type X as Y }
//	typed_parameter_list  f(a, b,)
//	call_expression       super(1)
//	ts_as_expression      x as const, x as unknown as T
//
// The second half checks the forms the new ordering must keep: `{ type }` and
// `{ type as t }` still import a binding NAMED `type`, a rest parameter still
// follows a comma, and generic array types and unions still parse.
// ─────────────────────────────────────────────────────────────────────────────

func parseTs58(t *testing.T, source string) *parser.ASTNode {
	t.Helper()
	return mustParse(t, source, "ts5.8")
}

// tokenValue returns a token child's text. Tokens are lexer.Token values; the
// field is read by reflection so this test, like tokenTypes, does not need to
// import the lexer package (an indirect dependency of this module).
func tokenValue(child interface{}) (string, bool) {
	if _, isNode := child.(*parser.ASTNode); isNode {
		return "", false
	}
	field := reflect.ValueOf(child).FieldByName("Value")
	if !field.IsValid() {
		return "", false
	}
	return field.String(), true
}

// tokensOf joins the values of node's direct token children with spaces.
func tokensOf(node *parser.ASTNode) string {
	var values []string
	for _, child := range node.Children {
		if value, ok := tokenValue(child); ok {
			values = append(values, value)
		}
	}
	return strings.Join(values, " ")
}

// allTokens is tokensOf for every ruleName node, joined by " | ".
func allTokens(ast *parser.ASTNode, ruleName string) string {
	var parts []string
	for _, node := range findNodes(ast, ruleName) {
		parts = append(parts, tokensOf(node))
	}
	return strings.Join(parts, " | ")
}

// someStartsWith reports whether some ruleName node's first child is the
// token first.
func someStartsWith(ast *parser.ASTNode, ruleName, first string) bool {
	for _, node := range findNodes(ast, ruleName) {
		if len(node.Children) == 0 {
			continue
		}
		if value, ok := tokenValue(node.Children[0]); ok && value == first {
			return true
		}
	}
	return false
}

// someTokensEqual reports whether some ruleName node's direct tokens are want.
func someTokensEqual(ast *parser.ASTNode, ruleName, want string) bool {
	for _, node := range findNodes(ast, ruleName) {
		if tokensOf(node) == want {
			return true
		}
	}
	return false
}

// ── New forms ───────────────────────────────────────────────────────────────

func TestTs58TypeOperators(t *testing.T) {
	if !someStartsWith(parseTs58(t, "let k: keyof T;"), "primary_type", "keyof") {
		t.Error("no primary_type starting with keyof")
	}
	if !someStartsWith(parseTs58(t, "let m: readonly number[];"), "primary_type", "readonly") {
		t.Error("no primary_type starting with readonly")
	}
}

func TestTs58ConditionalTypeWithInfer(t *testing.T) {
	ast := parseTs58(t, "type A<T> = T extends Array<infer U> ? U : never;")
	if !someTokensEqual(ast, "conditional_type", "extends ? :") {
		t.Errorf("no extends-form conditional_type; got %q", allTokens(ast, "conditional_type"))
	}
	if !someTokensEqual(ast, "primary_type", "infer U") {
		t.Error("no `infer U` primary_type")
	}
}

func TestTs58TypeOnlySpecifiers(t *testing.T) {
	cases := []struct {
		source, rule, want string
	}{
		{`import { type X, y } from "z";`, "import_specifier", "type X | y"},
		{`import { type X as Y } from "z";`, "import_specifier", "type X as Y"},
		{"export { type X, y };", "export_specifier", "type X | y"},
	}
	for _, tc := range cases {
		if got := allTokens(parseTs58(t, tc.source), tc.rule); got != tc.want {
			t.Errorf("%q: %s tokens = %q, want %q", tc.source, tc.rule, got, tc.want)
		}
	}
}

func TestTs58TrailingCommaInTypedParameters(t *testing.T) {
	lists := findNodes(parseTs58(t, "function f(a: number, b: string,) {}"), "typed_parameter_list")
	if len(lists) != 1 {
		t.Fatalf("got %d typed_parameter_lists, want 1", len(lists))
	}
	if n := len(findNodes(lists[0], "typed_parameter")); n != 2 {
		t.Errorf("got %d typed_parameters, want 2", n)
	}
	last, _ := tokenValue(lists[0].Children[len(lists[0].Children)-1])
	if last != "," {
		t.Errorf("last child = %q, want the trailing comma", last)
	}
}

func TestTs58SuperCall(t *testing.T) {
	ast := parseTs58(t, "class A extends B { constructor() { super(1); } }")
	if !someStartsWith(ast, "call_expression", "super") {
		t.Error("no call_expression starting with super")
	}
}

func TestTs58AsConstAndChain(t *testing.T) {
	if got := allTokens(parseTs58(t, "const a = [1, 2] as const;"), "ts_as_expression"); got != "as const" {
		t.Errorf("as const: tokens = %q", got)
	}
	nodes := findNodes(parseTs58(t, "const a = b as unknown as C;"), "ts_as_expression")
	if len(nodes) != 1 {
		t.Fatalf("got %d ts_as_expressions, want 1", len(nodes))
	}
	if got := tokensOf(nodes[0]); got != "as as" {
		t.Errorf("as chain: tokens = %q", got)
	}
	types := 0
	for _, child := range nodes[0].Children {
		if node, ok := child.(*parser.ASTNode); ok && node.RuleName == "type_expression" {
			types++
		}
	}
	if types != 2 {
		t.Errorf("as chain: %d type_expressions, want 2", types)
	}
}

// ── Kept forms ──────────────────────────────────────────────────────────────

func TestTs58BindingNamedTypeStillImports(t *testing.T) {
	cases := map[string]string{
		`import { type } from "z";`:      "type",
		`import { type as t } from "z";`: "type as t",
	}
	for source, want := range cases {
		if got := allTokens(parseTs58(t, source), "import_specifier"); got != want {
			t.Errorf("%q: import_specifier tokens = %q, want %q", source, got, want)
		}
	}
}

func TestTs58RestParameterAfterComma(t *testing.T) {
	if n := len(findNodes(parseTs58(t, "function f(a, ...r) {}"), "rest_typed_parameter")); n != 1 {
		t.Errorf("got %d rest_typed_parameters, want 1", n)
	}
}

func TestTs58GenericArrayAndUnionTypes(t *testing.T) {
	ast := parseTs58(t, "let z: Foo<Bar>[];")
	var names []string
	for _, ref := range findNodes(ast, "type_reference") {
		name, _ := tokenValue(ref.Children[0])
		names = append(names, name)
	}
	if got := strings.Join(names, " "); got != "Foo Bar" {
		t.Errorf("type_reference names = %q, want \"Foo Bar\"", got)
	}
	if n := len(findNodes(ast, "type_arguments")); n != 1 {
		t.Errorf("got %d type_arguments, want 1", n)
	}
	if !someTokensEqual(parseTs58(t, "let u: A | B | C;"), "union_type", "| |") {
		t.Error("no union_type with two `|`")
	}
}
