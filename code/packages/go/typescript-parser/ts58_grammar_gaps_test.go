package typescriptparser

import (
	"fmt"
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
//
// Slice B1 added five more forms:
//
//	rule                      source that did not parse
//	------------------------  ---------------------------------------
//	call / member_expression  f<T>(x), new Set<string>()
//	type_member               { a: string; b: number }, { a, b }
//	union / intersection      type X = | A | B
//	property_name, member     { default: 1 }, x.new, { new: number }
//	array_type                (typeof X)[number], T["k"], T[K][]
//
// `a < b > (c)` is read as tsc reads it, a call with type argument `b`;
// `a < b > c` and `a < b && c > (d)` stay comparisons.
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

// childRules returns the rule names of node's direct child nodes, in order.
func childRules(node *parser.ASTNode) []string {
	var rules []string
	for _, child := range node.Children {
		if sub, ok := child.(*parser.ASTNode); ok {
			rules = append(rules, sub.RuleName)
		}
	}
	return rules
}

func hasRule(rules []string, want string) bool {
	for _, rule := range rules {
		if rule == want {
			return true
		}
	}
	return false
}

// ── New forms, slice B1 ─────────────────────────────────────────────────────

func TestTs58TypeArgumentsOnNew(t *testing.T) {
	found := false
	for _, node := range findNodes(parseTs58(t, "new Set<string>();"), "member_expression") {
		if first, ok := tokenValue(node.Children[0]); ok && first == "new" && hasRule(childRules(node), "type_arguments") {
			found = true
		}
	}
	if !found {
		t.Error("no `new` member_expression with type_arguments")
	}
	ast := parseTs58(t, "new Map<number, number>();")
	if n := len(findNodes(ast, "type_arguments")); n != 1 {
		t.Errorf("got %d type_arguments, want 1", n)
	}
	if got := allTokens(ast, "type_argument_list"); got != "," {
		t.Errorf("type_argument_list tokens = %q, want \",\"", got)
	}
}

func TestTs58TypeArgumentsOnCall(t *testing.T) {
	calls := findNodes(parseTs58(t, "f<T>(x);"), "call_expression")
	if len(calls) != 1 {
		t.Fatalf("got %d call_expressions, want 1", len(calls))
	}
	rules := childRules(calls[0])
	if len(rules) < 2 || rules[len(rules)-2] != "type_arguments" || rules[len(rules)-1] != "arguments" {
		t.Errorf("call_expression children = %v, want ... type_arguments arguments", rules)
	}
}

func TestTs58AmbiguousCallReadsAsTscDoes(t *testing.T) {
	ast := parseTs58(t, "a < b > (c);")
	calls := findNodes(ast, "call_expression")
	if len(calls) != 1 || !hasRule(childRules(calls[0]), "type_arguments") {
		t.Errorf("a < b > (c) should be one call with type arguments; got %d calls", len(calls))
	}
	if someTokensEqual(ast, "relational_expression", "< >") {
		t.Error("a < b > (c) was read as comparisons")
	}
}

func TestTs58TypeMemberSeparators(t *testing.T) {
	cases := map[string]string{
		"let t: { a: string; b: number };": "; | ",
		"let u: { a: string, b: number };": ", | ",
	}
	for source, want := range cases {
		if got := allTokens(parseTs58(t, source), "type_member"); got != want {
			t.Errorf("%q: type_member tokens = %q, want %q", source, got, want)
		}
	}
}

func TestTs58LeadingUnionAndIntersectionOperator(t *testing.T) {
	if !someTokensEqual(parseTs58(t, "type X = | A | B;"), "union_type", "| |") {
		t.Error("no union_type with a leading `|`")
	}
	if !someTokensEqual(parseTs58(t, "type Y = & A & B;"), "intersection_type", "& &") {
		t.Error("no intersection_type with a leading `&`")
	}
}

func TestTs58ReservedWordPropertyNames(t *testing.T) {
	cases := []struct{ source, want string }{
		{"let o = { default: false, new: 1 };", "default | new"},
		{"x.default; y.new;", "default | new"},
		{"interface I { default: string; delete(): void }", "default | delete"},
		{"let t: { new: number };", "new"},
	}
	for _, tc := range cases {
		if got := allTokens(parseTs58(t, tc.source), "reserved_word"); got != tc.want {
			t.Errorf("%q: reserved_word tokens = %q, want %q", tc.source, got, tc.want)
		}
	}
	if n := len(findNodes(parseTs58(t, "let t: { new: number };"), "construct_signature")); n != 0 {
		t.Errorf("{ new: number } built %d construct_signatures, want 0", n)
	}
}

func TestTs58IndexedAccessTypes(t *testing.T) {
	var indexed []*parser.ASTNode
	for _, node := range findNodes(parseTs58(t, "type A = (typeof X)[number];"), "array_type") {
		if hasRule(childRules(node), "type_expression") {
			indexed = append(indexed, node)
		}
	}
	if len(indexed) != 1 || tokensOf(indexed[0]) != "[ ]" {
		t.Errorf("want one indexed access array_type `[ ]`, got %d", len(indexed))
	}
	if n := len(findNodes(parseTs58(t, `type B = T["k"];`), "literal_type")); n != 1 {
		t.Errorf("T[\"k\"]: got %d literal_types, want 1", n)
	}
	if !someTokensEqual(parseTs58(t, "type C = T[K][];"), "array_type", "[ ] [ ]") {
		t.Error("T[K][]: no array_type with `[ ] [ ]`")
	}
}

func TestTs58MappedTypeMemberSeparator(t *testing.T) {
	ast := parseTs58(t, "type M = { [K in T]: X; };")
	mapped := findNodes(ast, "mapped_type")
	if len(mapped) != 1 || !strings.HasSuffix(tokensOf(mapped[0]), "; }") {
		t.Errorf("want one mapped_type ending `; }`, got %d", len(mapped))
	}
	if n := len(findNodes(ast, "object_type")); n != 0 {
		t.Errorf("got %d object_types, want 0", n)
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

func TestTs58ComparisonsThatAreNotCalls(t *testing.T) {
	ast := parseTs58(t, "a < b > c;")
	if len(findNodes(ast, "type_arguments")) != 0 || len(findNodes(ast, "call_expression")) != 0 {
		t.Error("a < b > c was read as a call")
	}
	if !someTokensEqual(ast, "relational_expression", "< >") {
		t.Error("a < b > c: no relational_expression `< >`")
	}
	if n := len(findNodes(parseTs58(t, "a < b && c > (d);"), "type_arguments")); n != 0 {
		t.Errorf("a < b && c > (d): got %d type_arguments, want 0", n)
	}
}

func TestTs58NestedGenericCalls(t *testing.T) {
	if n := len(findNodes(parseTs58(t, "f<Array<number> >(x);"), "type_arguments")); n != 2 {
		t.Errorf("f<Array<number> >(x): got %d type_arguments, want 2", n)
	}
	ast := parseTs58(t, "f<Map<string, Set<Array<T> > > >(x);")
	if n := len(findNodes(ast, "type_arguments")); n != 4 {
		t.Errorf("four nested generics: got %d type_arguments, want 4", n)
	}
	if n := len(findNodes(ast, "call_expression")); n != 1 {
		t.Errorf("four nested generics: got %d call_expression, want 1", n)
	}
}

// Flat lists of comparisons parse at any practical length. Each `a < b`
// could start a type argument list, and without the grammar's fast-fail
// check each later one nested inside the one before. This engine's nesting
// limit (10,000 levels) then failed at about 1,110 items, so 2,000 is
// tested as well as 50 and 200. n items must give n comparisons and no
// type arguments; a chain of n names joined by `<` must give one
// comparison with n - 1 operators.
func TestTs58FlatComparisonLists(t *testing.T) {
	for _, n := range []int{50, 200, 2000} {
		pairs := make([]string, n)
		items := make([]string, n)
		names := make([]string, n)
		for k := range pairs {
			pairs[k] = "a < b"
			items[k] = fmt.Sprintf("i < %d", k)
			names[k] = "a"
		}
		for _, source := range []string{
			"f(" + strings.Join(pairs, ", ") + ");",
			"x = [" + strings.Join(items, ", ") + "];",
		} {
			ast := parseTs58(t, source)
			if len(findNodes(ast, "type_arguments")) != 0 {
				t.Errorf("%d items: a comparison was read as type arguments", n)
			}
			count := 0
			for _, node := range findNodes(ast, "relational_expression") {
				if tokensOf(node) == "<" {
					count++
				}
			}
			if count != n {
				t.Errorf("%d items: got %d comparisons", n, count)
			}
		}
		ast := parseTs58(t, "x = "+strings.Join(names, " < ")+";")
		if len(findNodes(ast, "type_arguments")) != 0 {
			t.Errorf("chain of %d: a comparison was read as type arguments", n)
		}
		if !someTokensEqual(ast, "relational_expression", strings.TrimSpace(strings.Repeat("< ", n-1))) {
			t.Errorf("chain of %d: no relational_expression with %d `<`", n, n-1)
		}
	}
}

// TestTs58ShiftClosers checks that `>>` and `>>>` never close a type
// argument list in a call. The grammar's type argument scan reads every `>`
// through `type_scan_close = !RIGHT_SHIFT !UNSIGNED_RIGHT_SHIFT
// GREATER_THAN`, so that the Rust port, which splits a `>>` in place when it
// asks for `>`, never splits one inside the scan (each split swept its memo
// table, so a long list of `a < b >> c` went quadratic and nested
// `f<a<b>>(` exponential). This engine never splits, so the lookaheads
// change nothing here, and these trees must stay as they were.
func TestTs58ShiftClosers(t *testing.T) {
	countTokens := func(ast *parser.ASTNode, ruleName, want string) int {
		count := 0
		for _, node := range findNodes(ast, ruleName) {
			if tokensOf(node) == want {
				count++
			}
		}
		return count
	}
	for _, source := range []string{"f<A<B>>(x);", "f<A<B<C>>>(x);", "new A<B<C>>(x);"} {
		ast := parseTs58(t, source)
		if len(findNodes(ast, "type_arguments")) != 0 || len(findNodes(ast, "arguments")) != 0 {
			t.Errorf("%q: `>>` closed a type argument list", source)
		}
	}
	ast := parseTs58(t, "f<A<B> >(x);")
	if got := len(findNodes(ast, "type_arguments")); got != 2 {
		t.Errorf("f<A<B> >(x): got %d type_arguments, want 2", got)
	}
	const n = 200
	for _, op := range []string{">>", ">>>"} {
		for _, item := range []string{"a < b " + op + " c", "a < (b " + op + " c)"} {
			items := make([]string, n)
			for k := range items {
				items[k] = item
			}
			for _, source := range []string{
				"f(" + strings.Join(items, ", ") + ");",
				"x = [" + strings.Join(items, ", ") + "];",
			} {
				ast := parseTs58(t, source)
				if len(findNodes(ast, "type_arguments")) != 0 {
					t.Errorf("%d x %q: a comparison was read as type arguments", n, item)
				}
				if got := countTokens(ast, "relational_expression", "<"); got != n {
					t.Errorf("%d x %q: got %d comparisons", n, item, got)
				}
				if got := countTokens(ast, "shift_expression", op); got != n {
					t.Errorf("%d x %q: got %d shifts", n, item, got)
				}
			}
		}
	}
	source := strings.Repeat("f<a<b>>(", 12) + "x" + strings.Repeat(")", 12) + ";"
	ast = parseTs58(t, source)
	if len(findNodes(ast, "type_arguments")) != 0 {
		t.Errorf("nested f<a<b>>(: a comparison was read as type arguments")
	}
	if got := countTokens(ast, "shift_expression", ">>"); got != 12 {
		t.Errorf("nested f<a<b>>(: got %d shifts, want 12", got)
	}
	if got := countTokens(ast, "relational_expression", "< <"); got != 12 {
		t.Errorf("nested f<a<b>>(: got %d `< <` comparisons, want 12", got)
	}
}

func TestTs58MappedTypeWithoutSeparator(t *testing.T) {
	ast := parseTs58(t, "type M = { [K in T]: X };")
	if len(findNodes(ast, "mapped_type")) != 1 || len(findNodes(ast, "object_type")) != 0 {
		t.Error("{ [K in T]: X } should be one mapped_type and no object_type")
	}
}

func TestTs58QuotedPropertyNameStaysAString(t *testing.T) {
	ast := parseTs58(t, `x = { "default": 1 };`)
	if n := len(findNodes(ast, "reserved_word")); n != 0 {
		t.Errorf("got %d reserved_words, want 0", n)
	}
	names := findNodes(ast, "property_name")
	if len(names) != 1 {
		t.Fatalf("got %d property_names, want 1", len(names))
	}
	if got := reflect.ValueOf(names[0].Children[0]).FieldByName("TypeName").String(); got != "STRING" {
		t.Errorf("property_name token type = %q, want STRING", got)
	}
}

func TestTs58StillRejects(t *testing.T) {
	for _, source := range []string{"let t: { a: string b: number };", `x."new";`} {
		if _, err := ParseTypescript(source, "ts5.8"); err == nil {
			t.Errorf("%q should not parse", source)
		}
	}
}
