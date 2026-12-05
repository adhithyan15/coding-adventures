package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"path"
	"sort"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf8"

	grammartools "github.com/adhithyan15/coding-adventures/code/packages/go/grammar-tools"
	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

// The native bootstrap intentionally understands a small, closed BUILD
// profile. The source strings below are ordinary .tokens/.grammar inputs to
// the shared grammar pipeline; Kiln owns no tokenizer or parser.
const nativeTokens = `
mode: indentation
WORD = /[A-Za-z0-9_./*?=-]+/
STRING = /"([^"\\]|\\.)*"/
COLON = ":"
LPAREN = "("
RPAREN = ")"
DOLLAR = "$"
skip:
  WS = /[ \t]+/
  COMMENT = /#[^\n]*/
`

const nativeGrammar = `
document = marker NEWLINE target EOF ;
marker = WORD WORD ;
target = WORD COLON NEWLINE [ INDENT { member } DEDENT ] ;
member = field | phase ;
field = WORD COLON value NEWLINE ;
value = atom | LPAREN [ atom { atom } ] RPAREN ;
phase = WORD COLON NEWLINE [ INDENT { step } DEDENT ] ;
step = atom { atom } NEWLINE ;
atom = WORD | STRING | DOLLAR ;
`

const maxNativeBuildBytes = 1 << 20

// NativePlan is an unresolved description, not an execution or cache plan.
type NativePlan struct {
	Schema  int               `json:"schema"`
	Status  string            `json:"status"`
	Package string            `json:"package"`
	Target  string            `json:"target"`
	Inputs  []string          `json:"inputs"`
	Outputs []string          `json:"outputs"`
	Tools   []string          `json:"tools"`
	Phases  []NativePlanPhase `json:"phases"`
}

type NativePlanPhase struct {
	Name      string           `json:"name"`
	DependsOn []string         `json:"depends_on"`
	Inputs    []string         `json:"inputs"`
	Outputs   []string         `json:"outputs"`
	Steps     []NativePlanStep `json:"steps"`
}

type NativePlanStep struct {
	Kind string   `json:"kind"`
	Name string   `json:"name"`
	Argv []string `json:"argv"`
}

func runNativePlan(args []string, stdout, stderr io.Writer) int {
	flags := flag.NewFlagSet("plan", flag.ContinueOnError)
	flags.SetOutput(stderr)
	root := flags.String("root", "", "source root directory")
	pkg := flags.String("package", "", "package path relative to root")
	if err := flags.Parse(args); err != nil || flags.NArg() != 0 || *root == "" || *pkg == "" {
		fmt.Fprintln(stderr, "usage: kiln plan --root DIR --package REL")
		return 2
	}
	planner := nativePlanner{source: source.NewFolder(*root)}
	plan, err := planner.Plan(*pkg)
	if err != nil {
		fmt.Fprintf(stderr, "kiln plan: %v\n", err)
		return 1
	}
	enc := json.NewEncoder(stdout)
	enc.SetEscapeHTML(false)
	if err := enc.Encode(plan); err != nil {
		fmt.Fprintf(stderr, "kiln plan: write JSON: %v\n", err)
		return 1
	}
	return 0
}

type nativePlanner struct{ source source.Source }

func (p nativePlanner) Plan(pkg string) (NativePlan, error) {
	if pkg != "." {
		if err := validateNativePath(pkg); err != nil {
			return NativePlan{}, fmt.Errorf("package path %q: %w", pkg, err)
		}
	}
	buildPath := path.Join(pkg, "BUILD")
	packageFiles, err := p.source.Files(pkg, nil)
	if err != nil {
		return NativePlan{}, fmt.Errorf("list package files: %w", err)
	}
	for _, file := range packageFiles {
		rel := packageRelative(pkg, file)
		if !strings.Contains(rel, "/") && (rel == "BUILD_windows" || strings.HasPrefix(rel, "BUILD_")) {
			return NativePlan{}, fmt.Errorf("platform BUILD overlay %q is not supported", rel)
		}
	}
	file, err := p.source.Open(buildPath)
	if err != nil {
		return NativePlan{}, fmt.Errorf("open %q: %w", buildPath, err)
	}
	data, readErr := io.ReadAll(io.LimitReader(file, maxNativeBuildBytes+1))
	closeErr := file.Close()
	if readErr != nil {
		return NativePlan{}, fmt.Errorf("read %q: %w", buildPath, readErr)
	}
	if closeErr != nil {
		return NativePlan{}, fmt.Errorf("close %q: %w", buildPath, closeErr)
	}
	if len(data) > maxNativeBuildBytes {
		return NativePlan{}, fmt.Errorf("%q exceeds the %d-byte planning limit", buildPath, maxNativeBuildBytes)
	}
	text, err := normalizeNativeText(data)
	if err != nil {
		return NativePlan{}, fmt.Errorf("%q: %w", buildPath, err)
	}
	if !hasNativeMarker(text) {
		return NativePlan{}, errors.New("BUILD is not marked `kiln 1`; legacy BUILD files are not planned by this command")
	}
	ast, err := parseNativeBuild(text)
	if err != nil {
		return NativePlan{}, fmt.Errorf("%q: %w", buildPath, err)
	}
	return p.expand(pkg, ast)
}

func normalizeNativeText(data []byte) (string, error) {
	if !utf8.Valid(data) {
		return "", errors.New("BUILD must be UTF-8")
	}
	if bytes.HasPrefix(data, []byte{0xef, 0xbb, 0xbf}) {
		return "", errors.New("UTF-8 BOM is not allowed")
	}
	if bytes.IndexByte(data, 0) >= 0 {
		return "", errors.New("NUL byte is not allowed")
	}
	if bytes.Contains(data, []byte{'\r'}) {
		for i := 0; i < len(data); i++ {
			if data[i] == '\r' && (i+1 == len(data) || data[i+1] != '\n') {
				return "", errors.New("lone CR is not allowed")
			}
		}
		data = bytes.ReplaceAll(data, []byte("\r\n"), []byte("\n"))
	}
	for _, line := range bytes.Split(data, []byte("\n")) {
		if len(line) > 0 && line[0] == '\t' {
			return "", errors.New("tabs are not allowed for indentation")
		}
		prefix := line[:len(line)-len(bytes.TrimLeft(line, " \t"))]
		if bytes.IndexByte(prefix, '\t') >= 0 {
			return "", errors.New("tabs are not allowed for indentation")
		}
	}
	unit := 0
	for _, line := range bytes.Split(data, []byte("\n")) {
		trimmed := bytes.TrimSpace(line)
		if len(trimmed) == 0 || trimmed[0] == '#' {
			continue
		}
		indent := len(line) - len(bytes.TrimLeft(line, " "))
		if indent == 0 {
			continue
		}
		if unit == 0 {
			unit = indent
		} else if indent%unit != 0 {
			return "", errors.New("indentation width is inconsistent")
		}
	}
	return string(data), nil
}

func hasNativeMarker(text string) bool {
	for _, line := range strings.Split(text, "\n") {
		trimmed := strings.TrimSpace(line)
		if trimmed == "" || strings.HasPrefix(trimmed, "#") {
			continue
		}
		return line == "kiln 1"
	}
	return false
}

func parseNativeBuild(text string) (*parser.ASTNode, error) {
	tg, err := grammartools.ParseTokenGrammar(nativeTokens)
	if err != nil {
		return nil, fmt.Errorf("internal token grammar: %w", err)
	}
	pg, err := grammartools.ParseParserGrammar(nativeGrammar)
	if err != nil {
		return nil, fmt.Errorf("internal parser grammar: %w", err)
	}
	compiled, err := lexer.Compile(tg)
	if err != nil {
		return nil, fmt.Errorf("internal token grammar: %w", err)
	}
	tokens, err := compiled.Tokenize(text)
	if err != nil {
		return nil, fmt.Errorf("invalid token: %w", err)
	}
	if len(tokens) > 65536 {
		return nil, errors.New("BUILD exceeds the 65536-token planning limit")
	}
	ast, err := parser.NewGrammarParserWithOptions(tokens, pg, parser.Options{MaxDepth: 1024, MaxTokens: 65536, MaxMemoSlots: 1 << 20}).Parse()
	if err != nil {
		return nil, fmt.Errorf("unsupported or malformed BUILD syntax: %w", err)
	}
	return ast, nil
}

func (p nativePlanner) expand(pkg string, ast *parser.ASTNode) (NativePlan, error) {
	doc := ast
	if doc.RuleName != "document" {
		doc = childRule(ast, "document")
	}
	all := tokensUnder(doc)
	if len(all) < 3 || all[0].Value != "kiln" || all[1].Value != "1" {
		return NativePlan{}, errors.New("expected `kiln 1` marker")
	}
	targetNode := childRule(doc, "target")
	children := directRules(targetNode)
	if targetNode == nil {
		return NativePlan{}, errors.New("target is missing")
	}
	targetName := firstToken(targetNode).Value
	if !validIdentifier(targetName) {
		return NativePlan{}, fmt.Errorf("invalid target name %q", targetName)
	}
	fields := map[string][]string{}
	phases := map[string][]NativePlanStep{}
	seenPhase := map[string]bool{}
	for _, member := range children {
		child := member
		if member.RuleName == "member" {
			wrapped := directRules(member)
			if len(wrapped) != 1 {
				return NativePlan{}, errors.New("malformed target member")
			}
			child = wrapped[0]
		}
		switch child.RuleName {
		case "field":
			values := tokensUnder(child)
			if len(values) < 2 || values[1].TypeName != "COLON" {
				return NativePlan{}, errors.New("malformed field")
			}
			name := values[0].Value
			if name != "inputs" && name != "test-inputs" && name != "tools" && name != "outputs" {
				return NativePlan{}, fmt.Errorf("unsupported field %q", name)
			}
			if _, exists := fields[name]; exists {
				return NativePlan{}, fmt.Errorf("duplicate field %q", name)
			}
			decoded, err := decodeNativeValues(values[2:])
			if err != nil {
				return NativePlan{}, fmt.Errorf("field %s: %w", name, err)
			}
			fields[name] = decoded
		case "phase":
			name := firstToken(child).Value
			if name != "build" && name != "test" {
				return NativePlan{}, fmt.Errorf("unsupported phase %q", name)
			}
			if seenPhase[name] {
				return NativePlan{}, fmt.Errorf("duplicate phase %q", name)
			}
			seenPhase[name] = true
			var steps []NativePlanStep
			for _, stepNode := range directRules(child) {
				if stepNode.RuleName != "step" {
					continue
				}
				step, err := decodeNativeStep(tokensUnder(stepNode))
				if err != nil {
					return NativePlan{}, fmt.Errorf("%s phase: %w", name, err)
				}
				steps = append(steps, step)
			}
			phases[name] = steps
		default:
			return NativePlan{}, errors.New("invalid target member")
		}
	}
	tools := uniqueSorted(fields["tools"])
	for _, tool := range tools {
		valid := validIdentifier(tool)
		if strings.HasPrefix(tool, "//") {
			valid = validateNativePath(strings.TrimPrefix(tool, "//")) == nil
		}
		if !valid {
			return NativePlan{}, fmt.Errorf("invalid tool name %q", tool)
		}
		if tool == "copy" || tool == "mkdir" || tool == "remove" || tool == "write" {
			return NativePlan{}, fmt.Errorf("builtin name %q cannot be declared as a tool", tool)
		}
	}
	for _, output := range fields["outputs"] {
		if err := validateNativePath(output); err != nil {
			return NativePlan{}, fmt.Errorf("output path: %w", err)
		}
	}
	inputs, err := p.resolveFiles(pkg, fields["inputs"], !hasField(fields, "inputs"))
	if err != nil {
		return NativePlan{}, fmt.Errorf("inputs: %w", err)
	}
	testInputs, err := p.resolveFiles(pkg, fields["test-inputs"], false)
	if err != nil {
		return NativePlan{}, fmt.Errorf("test-inputs: %w", err)
	}
	for _, steps := range phases {
		for _, step := range steps {
			if step.Kind == "tool" && !contains(tools, step.Name) {
				return NativePlan{}, fmt.Errorf("tool %q is used but not declared in tools", step.Name)
			}
		}
	}
	if hasField(fields, "test-inputs") && !seenPhase["test"] {
		return NativePlan{}, errors.New("test-inputs requires a test phase")
	}
	buildSteps := phases["build"]
	outputs := uniqueSorted(fields["outputs"])
	plan := NativePlan{Schema: 1, Status: "unresolved-structural", Package: pkg, Target: targetName, Inputs: inputs, Outputs: outputs, Tools: tools}
	plan.Phases = append(plan.Phases, NativePlanPhase{Name: "build", DependsOn: []string{}, Inputs: inputs, Outputs: outputs, Steps: nonNilSteps(buildSteps)})
	if seenPhase["test"] {
		testPhaseInputs := uniqueSorted(append(append([]string{}, inputs...), testInputs...))
		plan.Phases = append(plan.Phases, NativePlanPhase{Name: "test", DependsOn: []string{targetName + ":build"}, Inputs: testPhaseInputs, Outputs: []string{}, Steps: nonNilSteps(phases["test"])})
	}
	return plan, nil
}

func (p nativePlanner) resolveFiles(pkg string, patterns []string, defaults bool) ([]string, error) {
	var selected, all []string
	var err error
	if defaults {
		selected, err = p.source.Files(pkg, nil)
	} else if len(patterns) == 0 {
		selected = []string{}
	} else {
		selected, err = p.source.Files(pkg, patterns)
	}
	if err != nil {
		return nil, err
	}
	all, err = p.source.Files(pkg, nil)
	if err != nil {
		return nil, err
	}
	nested := map[string]bool{}
	for _, file := range all {
		rel := packageRelative(pkg, file)
		if path.Base(rel) != "BUILD" || !strings.Contains(rel, "/") {
			continue
		}
		nested[path.Dir(rel)] = true
	}
	out := make([]string, 0, len(selected))
	for _, file := range selected {
		rel := packageRelative(pkg, file)
		if pkg != "." && rel == file {
			return nil, fmt.Errorf("source returned path outside package: %q", file)
		}
		if strings.HasPrefix(rel, ".build/") || rel == ".build" {
			continue
		}
		if !nativeNestedPackageContains(rel, nested) {
			out = append(out, rel)
		}
	}
	// Special entries are not part of Source.Files and never affect overlays or
	// nested-package discovery. Consult them only at the final input-selector
	// boundary, after the same exclusions that define N1's returned inputs.
	if admission, ok := p.source.(interface {
		SpecialFiles(string, []string) ([]string, error)
	}); ok && (defaults || len(patterns) > 0) {
		special, err := admission.SpecialFiles(pkg, patterns)
		if err != nil {
			return nil, err
		}
		for _, file := range special {
			rel := packageRelative(pkg, file)
			if pkg != "." && rel == file {
				return nil, fmt.Errorf("source returned path outside package: %q", file)
			}
			if strings.HasPrefix(rel, ".build/") || rel == ".build" {
				continue
			}
			if !nativeNestedPackageContains(rel, nested) {
				return nil, fmt.Errorf("selected input %q is a special file", rel)
			}
		}
	}
	sort.Strings(out)
	return dedupe(out), nil
}

// A boundary excludes its exact path and every slash-delimited descendant.
// Those are precisely the candidate and its ancestors, so map lookups replace
// a scan of every nested package. Wide sibling trees cannot multiply the work
// for one candidate: each unsuccessful lookup removes one path component.
// Slice the existing spelling rather than cleaning it, preserving N1's exact
// prefix semantics for regular and special candidates alike.
func nativeNestedPackageContains(rel string, nested map[string]bool) bool {
	for {
		if _, found := nested[rel]; found {
			return true
		}
		slash := strings.LastIndexByte(rel, '/')
		if slash < 0 {
			return false
		}
		rel = rel[:slash]
	}
}

func decodeNativeValues(toks []lexer.Token) ([]string, error) {
	if len(toks) > 0 && toks[len(toks)-1].TypeName == "NEWLINE" {
		toks = toks[:len(toks)-1]
	}
	if len(toks) == 0 {
		return nil, errors.New("missing field value")
	}
	if toks[0].TypeName == "LPAREN" {
		if toks[len(toks)-1].TypeName != "RPAREN" {
			return nil, errors.New("malformed list")
		}
		toks = toks[1 : len(toks)-1]
	} else if len(toks) != 1 {
		return nil, errors.New("field takes one value or a parenthesized list")
	}
	values := make([]string, 0, len(toks))
	for _, tok := range toks {
		value, err := decodeNativeAtom(tok)
		if err != nil {
			return nil, err
		}
		values = append(values, value)
	}
	return values, nil
}

func decodeNativeStep(toks []lexer.Token) (NativePlanStep, error) {
	if len(toks) == 0 {
		return NativePlanStep{}, errors.New("empty step")
	}
	args := make([]string, 0, len(toks))
	for _, tok := range toks {
		if tok.TypeName == "NEWLINE" {
			continue
		}
		v, err := decodeNativeAtom(tok)
		if err != nil {
			return NativePlanStep{}, err
		}
		args = append(args, v)
	}
	name := args[0]
	switch name {
	case "copy", "mkdir", "remove", "write":
		want := map[string]int{"copy": 3, "mkdir": 2, "remove": 2, "write": 3}[name]
		if len(args) != want {
			return NativePlanStep{}, fmt.Errorf("builtin %q takes %d operands", name, want-1)
		}
		if name == "write" && len(toks) > 0 && toks[len(toks)-2].TypeName != "STRING" {
			return NativePlanStep{}, errors.New("write text operand must be quoted")
		}
		pathOperands := args[1:]
		if name == "write" {
			pathOperands = args[1:2]
		}
		for _, operand := range pathOperands {
			if err := validateNativePath(operand); err != nil {
				return NativePlanStep{}, fmt.Errorf("builtin %s path: %w", name, err)
			}
		}
		return NativePlanStep{Kind: "builtin", Name: name, Argv: args[1:]}, nil
	default:
		if strings.ContainsAny(name, "$|&;<>`)") {
			return NativePlanStep{}, errors.New("shell syntax is not supported")
		}
		return NativePlanStep{Kind: "tool", Name: name, Argv: args[1:]}, nil
	}
}

func decodeNativeAtom(tok lexer.Token) (string, error) {
	switch tok.TypeName {
	case "WORD":
		if strings.Contains(tok.Value, "$") {
			return "", errors.New("interpolation is unsupported")
		}
		return tok.Value, nil
	case "STRING":
		quoted := tok.Value
		if !strings.HasPrefix(quoted, "\"") {
			quoted = "\"" + quoted + "\""
		}
		value, err := strconv.Unquote(quoted)
		if err != nil {
			return "", fmt.Errorf("invalid quoted literal %q: %w", tok.Value, err)
		}
		if strings.Contains(value, "$") {
			return "", errors.New("interpolation is unsupported")
		}
		return value, nil
	case "DOLLAR":
		return "", errors.New("interpolation is unsupported")
	default:
		return "", fmt.Errorf("unsupported token %q", tok.Value)
	}
}

func validateNativePath(value string) error {
	if value == "" || !utf8.ValidString(value) || strings.ContainsAny(value, `\:`) || strings.HasPrefix(value, "/") || strings.HasPrefix(value, "//") {
		return fmt.Errorf("path %q must be package-relative and portable", value)
	}
	for _, r := range value {
		if unicode.IsControl(r) {
			return fmt.Errorf("path %q contains a control character", value)
		}
	}
	for _, part := range strings.Split(value, "/") {
		if part == ".." || part == "." || part == "" {
			return fmt.Errorf("path %q escapes the package or is not normalized", value)
		}
		if windowsDeviceSegment(part) {
			return fmt.Errorf("path %q contains a reserved Windows device name", value)
		}
		if strings.ContainsAny(part, `<>"|?*`) || strings.HasSuffix(part, ".") || strings.HasSuffix(part, " ") {
			return fmt.Errorf("path %q is not a portable filename", value)
		}
	}
	if len(value) >= 2 && ((value[0] >= 'A' && value[0] <= 'Z') || (value[0] >= 'a' && value[0] <= 'z')) && value[1] == ':' {
		return fmt.Errorf("Windows drive path %q is not allowed", value)
	}
	return nil
}

func packageRelative(pkg, file string) string {
	if pkg == "." || pkg == "" {
		return file
	}
	return strings.TrimPrefix(file, pkg+"/")
}

func windowsDeviceSegment(segment string) bool {
	base := segment
	if i := strings.IndexByte(base, '.'); i >= 0 {
		base = base[:i]
	}
	base = strings.ToUpper(strings.TrimRight(base, " "))
	switch base {
	case "CON", "PRN", "AUX", "NUL":
		return true
	}
	return len(base) == 4 && (strings.HasPrefix(base, "COM") || strings.HasPrefix(base, "LPT")) && base[3] >= '1' && base[3] <= '9'
}

func directRules(node *parser.ASTNode) []*parser.ASTNode {
	var out []*parser.ASTNode
	for _, child := range node.Children {
		if n, ok := child.(*parser.ASTNode); ok {
			out = append(out, n)
		}
	}
	return out
}
func childRule(node *parser.ASTNode, name string) *parser.ASTNode {
	for _, n := range directRules(node) {
		if n.RuleName == name {
			return n
		}
	}
	return nil
}
func tokensUnder(node *parser.ASTNode) []lexer.Token {
	if node == nil {
		return nil
	}
	var out []lexer.Token
	var walk func(*parser.ASTNode)
	walk = func(n *parser.ASTNode) {
		for _, c := range n.Children {
			switch v := c.(type) {
			case lexer.Token:
				out = append(out, v)
			case *parser.ASTNode:
				walk(v)
			}
		}
	}
	walk(node)
	return out
}
func firstToken(node *parser.ASTNode) lexer.Token {
	toks := tokensUnder(node)
	if len(toks) > 0 {
		return toks[0]
	}
	return lexer.Token{}
}
func validIdentifier(s string) bool {
	if s == "" || !((s[0] >= 'A' && s[0] <= 'Z') || (s[0] >= 'a' && s[0] <= 'z') || s[0] == '_') {
		return false
	}
	for i := 1; i < len(s); i++ {
		b := s[i]
		if !((b >= 'A' && b <= 'Z') || (b >= 'a' && b <= 'z') || (b >= '0' && b <= '9') || b == '_' || b == '-') {
			return false
		}
	}
	return true
}
func hasField(fields map[string][]string, name string) bool { _, ok := fields[name]; return ok }
func contains(items []string, value string) bool {
	i := sort.SearchStrings(items, value)
	return i < len(items) && items[i] == value
}
func uniqueSorted(in []string) []string {
	out := append(make([]string, 0, len(in)), in...)
	sort.Strings(out)
	return dedupe(out)
}
func nonNilSteps(in []NativePlanStep) []NativePlanStep {
	return append(make([]NativePlanStep, 0, len(in)), in...)
}
func dedupe(in []string) []string {
	if len(in) < 2 {
		return in
	}
	out := in[:1]
	for _, s := range in[1:] {
		if s != out[len(out)-1] {
			out = append(out, s)
		}
	}
	return out
}
