package main

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"go/ast"
	"go/constant"
	"go/parser"
	"go/token"
	"go/types"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
)

const (
	fixtureModulePath = "coverage.fixture.invalid"
	fixtureMarker     = ".coverage-fixture"
)

// FixtureOverlay is deliberately separate from BuildManifest. It can only be
// built from the prototype's dedicated scratch fixtures, never a repository
// package or a shipping source tree.
type FixtureOverlay struct {
	Root          string            `json:"root"`
	SourceSHA256  string            `json:"source_sha256"`
	LineIDs       []LineID          `json:"line_ids"`
	BranchIDs     []BranchID        `json:"branch_ids"`
	Overlay       map[string]string `json:"overlay"`
	Complete      bool              `json:"instrumentation_complete"`
	Measured      bool              `json:"measured"`
	DriverStatus  string            `json:"driver_status"`
	RejectReasons []string          `json:"reject_reasons,omitempty"`
}

// BuildFixtureOverlay requires an explicit canonical scratch fixture root,
// module identity, and exact source digest. It does not inspect arbitrary Go
// package paths and never accepts the Journal or another shipping package.

func BuildFixtureOverlay(prototypeRootPath, root string, rootFS RootedFixtureFS, expectedModule, expectedSourceSHA string) (FixtureOverlay, error) {
	if rootFS == nil {
		return FixtureOverlay{}, errors.New("rooted fixture capability is required")
	}
	canonicalRoot := rootFS.CanonicalRoot()
	absRoot, err := filepath.Abs(root)
	if err != nil || filepath.Clean(absRoot) != filepath.Clean(canonicalRoot) || !filepath.IsAbs(canonicalRoot) {
		return FixtureOverlay{}, errors.New("fixture package must be a direct child of the dedicated prototype fixtures root")
	}
	if !filepath.IsAbs(prototypeRootPath) || filepath.Clean(prototypeRootPath) != prototypeRootPath {
		return FixtureOverlay{}, errors.New("explicit canonical prototype root is required")
	}
	canonicalParent := filepath.Join(prototypeRootPath, "fixtures")
	if filepath.Dir(canonicalRoot) != canonicalParent {
		return FixtureOverlay{}, errors.New("fixture package is outside the dedicated prototype fixture root")
	}
	if expectedModule != fixtureModulePath+"/"+filepath.Base(canonicalRoot) {
		return FixtureOverlay{}, errors.New("fixture module identity is not allowlisted")
	}
	if len(expectedSourceSHA) != 64 {
		return FixtureOverlay{}, errors.New("expected fixture source SHA256 is required")
	}
	if _, err := hex.DecodeString(expectedSourceSHA); err != nil {
		return FixtureOverlay{}, errors.New("expected fixture source SHA256 is malformed")
	}
	inputs, err := ReadFixtureInputs(rootFS)
	if err != nil {
		return FixtureOverlay{}, err
	}
	marker := inputs[fixtureMarker]
	if strings.TrimSpace(string(marker)) != "phase2a-fixture-v1" {
		return FixtureOverlay{}, errors.New("fixture marker missing or invalid")
	}
	mod := inputs["go.mod"]
	moduleFields := strings.Fields(string(mod))
	if len(moduleFields) != 4 || moduleFields[0] != "module" || moduleFields[1] != expectedModule || moduleFields[2] != "go" || moduleFields[3] != "1.26" {
		return FixtureOverlay{}, errors.New("fixture go.mod module identity mismatch")
	}
	entries, err := rootFS.Names()
	if err != nil {
		return FixtureOverlay{}, err
	}
	allowed := map[string]bool{
		fixtureMarker: true, "go.mod": true, "fixture.go": true, "fixture_test.go": true,
		"coverage_hook.go": true, "coverage_hook_test.go": true,
	}
	for _, entry := range entries {
		if !allowed[entry] {
			return FixtureOverlay{}, fmt.Errorf("fixture entry %q is not allowlisted", entry)
		}
	}
	sourcePath := filepath.Join(canonicalRoot, "fixture.go")
	source, ok := inputs["fixture.go"]
	if !ok {
		return FixtureOverlay{}, errors.New("fixture.go is required")
	}
	actualSHA := DigestFixtureInputs(inputs)
	if actualSHA != expectedSourceSHA {
		return FixtureOverlay{}, fmt.Errorf("fixture source digest mismatch: want %s got %s", expectedSourceSHA, actualSHA)
	}

	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, sourcePath, source, parser.ParseComments|parser.AllErrors)
	if err != nil {
		return FixtureOverlay{}, fmt.Errorf("parse fixture: %w", err)
	}
	info := &types.Info{
		Types: make(map[ast.Expr]types.TypeAndValue), Defs: make(map[*ast.Ident]types.Object),
		Uses: make(map[*ast.Ident]types.Object), Selections: make(map[*ast.SelectorExpr]*types.Selection),
		Implicits: make(map[ast.Node]types.Object), Scopes: make(map[ast.Node]*types.Scope),
		Instances: make(map[*ast.Ident]types.Instance),
	}
	if len(file.Imports) != 0 {
		return FixtureOverlay{}, errors.New("fixture production imports are unsupported until an injected export importer is configured")
	}
	conf := types.Config{}
	if _, err := conf.Check(expectedModule, fset, []*ast.File{file}, info); err != nil {
		return FixtureOverlay{}, fmt.Errorf("type-check fixture: %w", err)
	}
	identifierPool, err := fixtureIdentifierPool(inputs, fset, file, sourcePath)
	if err != nil {
		return FixtureOverlay{}, err
	}
	if err := rejectHelperNameCollisions(inputs); err != nil {
		return FixtureOverlay{}, err
	}
	inv := AnalyzeParsedSource("fixture.go", source, fset, file, info)
	if inv.ParseError != "" || !inv.TypeAware {
		return FixtureOverlay{}, fmt.Errorf("fixture inventory is incomplete: parse=%q unmapped=%v", inv.ParseError, inv.UnmappedNodes)
	}
	if err := rejectUnsupportedFixture(file, inv.Branches, info); err != nil {
		return FixtureOverlay{}, err
	}
	if len(inv.UnmappedNodes) != 0 {
		return FixtureOverlay{}, fmt.Errorf("fixture inventory is incomplete: parse=%q unmapped=%v", inv.ParseError, inv.UnmappedNodes)
	}
	rewritten, err := instrumentFixtureSourceWithPool(source, fset, file, inv, info, identifierPool)
	if err != nil {
		return FixtureOverlay{}, err
	}
	finalInputs, err := ReadFixtureInputs(rootFS)
	if err != nil || DigestFixtureInputs(finalInputs) != actualSHA {
		return FixtureOverlay{}, errors.New("fixture inputs changed during instrumentation")
	}
	lineJSON, _ := json.Marshal(inv.Lines)
	branchJSON, _ := json.Marshal(inv.Branches)
	return FixtureOverlay{
		Root: canonicalRoot, SourceSHA256: actualSHA, LineIDs: inv.Lines, BranchIDs: inv.Branches,
		Overlay: map[string]string{
			sourcePath: rewritten,
			filepath.Join(canonicalRoot, "coverage_hook.go"):      fixtureRuntimeHook(len(inv.Lines), len(inv.Branches)),
			filepath.Join(canonicalRoot, "coverage_hook_test.go"): fixtureTestMainHook(actualSHA, string(lineJSON), string(branchJSON)),
		},
		Complete: true, Measured: false, DriverStatus: "fixture-only-unqualified",
	}, nil
}

func fixtureIdentifierPool(inputs map[string][]byte, fset *token.FileSet, sourceFile *ast.File, sourcePath string) (map[string]bool, error) {
	used := map[string]bool{}
	collect := func(file *ast.File) {
		ast.Inspect(file, func(node ast.Node) bool {
			if ident, ok := node.(*ast.Ident); ok {
				used[ident.Name] = true
			}
			return true
		})
	}
	collect(sourceFile)
	for _, name := range []string{"fixture_test.go", "coverage_hook.go", "coverage_hook_test.go"} {
		body, ok := inputs[name]
		if !ok {
			continue
		}
		parsed, err := parser.ParseFile(fset, filepath.Join(filepath.Dir(sourcePath), name), body, parser.ParseComments|parser.AllErrors)
		if err != nil {
			return nil, fmt.Errorf("parse fixture identifier source %s: %w", name, err)
		}
		collect(parsed)
	}
	generatedHelpers := []struct {
		name string
		body string
	}{
		{name: "generated-coverage-hook.go", body: fixtureRuntimeHook(0, 0)},
		{name: "generated-coverage-hook-test.go", body: fixtureTestMainHook(strings.Repeat("0", 64), "[]", "[]")},
	}
	for _, helper := range generatedHelpers {
		parsed, err := parser.ParseFile(fset, helper.name, helper.body, parser.ParseComments|parser.AllErrors)
		if err != nil {
			return nil, fmt.Errorf("parse generated helper identifier source %s: %w", helper.name, err)
		}
		collect(parsed)
	}
	return used, nil
}

func ReadFixtureInputs(rootFS RootedFixtureFS) (map[string][]byte, error) {
	if rootFS == nil {
		return nil, errors.New("rooted fixture capability is required")
	}
	inputNames := []string{fixtureMarker, "go.mod", "fixture.go", "fixture_test.go", "coverage_hook.go", "coverage_hook_test.go"}
	listed, err := rootFS.Names()
	if err != nil {
		return nil, err
	}
	present := make(map[string]bool, len(listed))
	for _, name := range listed {
		present[name] = true
	}
	inputs := make(map[string][]byte, len(inputNames))
	for _, name := range inputNames {
		if !present[name] {
			if name == "fixture_test.go" || name == "coverage_hook.go" || name == "coverage_hook_test.go" {
				continue
			}
			return nil, fmt.Errorf("required fixture input %s is missing", name)
		}
		reader, err := rootFS.OpenRegular(name)
		if err != nil {
			return nil, fmt.Errorf("open fixture input %s: %w", name, err)
		}
		data, err := ReadBoundedAndClose(reader, 4<<20)
		if err != nil {
			return nil, fmt.Errorf("read fixture input %s: %w", name, err)
		}
		inputs[name] = data
	}
	return inputs, nil
}

func DigestFixtureInputs(inputs map[string][]byte) string {
	inputNames := []string{fixtureMarker, "go.mod", "fixture.go", "fixture_test.go", "coverage_hook.go", "coverage_hook_test.go"}
	var digestInput []byte
	for _, name := range inputNames {
		data, present := inputs[name]
		if !present {
			digestInput = append(digestInput, []byte(name+"\x00<absent>\x00")...)
			continue
		}
		digestInput = append(digestInput, []byte(name+"\x00")...)
		digestInput = append(digestInput, data...)
		digestInput = append(digestInput, 0)
	}
	sum := sha256.Sum256(digestInput)
	return hex.EncodeToString(sum[:])
}

func rejectHelperNameCollisions(inputs map[string][]byte) error {
	for _, name := range []string{"fixture.go", "fixture_test.go"} {
		data, present := inputs[name]
		if !present {
			continue
		}
		var err error
		file, err := parser.ParseFile(token.NewFileSet(), name, data, parser.AllErrors)
		if err != nil {
			return err
		}
		if name == "fixture_test.go" || name == "coverage_hook_test.go" {
			for _, decl := range file.Decls {
				if fn, ok := decl.(*ast.FuncDecl); ok && fn.Name.Name == "TestMain" {
					return errors.New("fixture test sources already define TestMain")
				}
			}
		}
		var collision string
		ast.Inspect(file, func(n ast.Node) bool {
			if id, ok := n.(*ast.Ident); ok && isReservedFixtureName(id.Name) {
				collision = id.Name
				return false
			}
			return true
		})
		if collision != "" {
			return fmt.Errorf("fixture source uses reserved generated helper %s", collision)
		}
	}
	for _, name := range []string{"coverage_hook.go", "coverage_hook_test.go"} {
		data, present := inputs[name]
		if !present {
			continue
		}
		var err error
		file, err := parser.ParseFile(token.NewFileSet(), name, data, parser.AllErrors)
		if err != nil {
			return err
		}
		if len(file.Decls) != 0 {
			return fmt.Errorf("reserved overlay target %s must be declaration-free", name)
		}
	}
	return nil
}

func isReservedFixtureName(name string) bool {
	switch name {
	case "covLine", "covDecision", "covBranchHit", "fixtureSnapshot", "fixtureLineBits", "fixtureBranchBits", "fixtureChildStatus", "fixtureWriteStatus", "fixtureLoadLines", "fixtureLoadBranches", "fixtureExpectedSHA", "fixtureExpectedLines", "fixtureExpectedBranches", "fixtureSnapshotSink", "fixtureSnapshotStore", "fixtureInheritedStore", "fixtureWriteSnapshot", "fixtureLifecycleTestSink", "fixtureLifecycleTestStore", "fixtureStatusWriter", "fixtureLifecycleTestStatusWriter":
		return true
	default:
		return false
	}
}

func rejectUnsupportedFixture(file *ast.File, branches []BranchID, info *types.Info) error {
	for _, id := range branches {
		if id.Kind == "unsupported" || (strings.HasPrefix(id.Kind, "switch") && id.Kind != "switch-equality") || id.Kind == "for" {
			return fmt.Errorf("fixture branch %s/%s is outside the finite phase-2A supported subset", id.Kind, id.Edge)
		}
	}
	var switchErr error
	ast.Inspect(file, func(node ast.Node) bool {
		if switchErr != nil {
			return false
		}
		sw, ok := node.(*ast.SwitchStmt)
		if !ok {
			return true
		}
		if sw.Init != nil || sw.Tag == nil || info == nil {
			switchErr = errors.New("fixture supports only typed tagged switches without an initializer")
			return false
		}
		tagType := info.TypeOf(sw.Tag)
		named, ok := types.Unalias(tagType).(*types.Named)
		if !ok {
			switchErr = errors.New("fixture switch tag must have a named integer type")
			return false
		}
		basic, ok := named.Underlying().(*types.Basic)
		if !ok || basic.Info()&types.IsInteger == 0 {
			switchErr = errors.New("fixture switch tag must have a named integer type")
			return false
		}
		for _, rawClause := range sw.Body.List {
			clause, ok := rawClause.(*ast.CaseClause)
			if !ok {
				switchErr = errors.New("fixture switch contains an unsupported clause")
				return false
			}
			for _, expr := range clause.List {
				tv, found := info.Types[expr]
				if !found || tv.Type == nil {
					switchErr = errors.New("fixture switch case type is unavailable")
					return false
				}
				if types.Identical(types.Unalias(tv.Type), types.Unalias(tagType)) {
					continue
				}
				basicType, ok := tv.Type.(*types.Basic)
				if !ok || basicType.Info()&types.IsUntyped == 0 || tv.Value == nil || tv.Value.Kind() != constant.Int {
					switchErr = errors.New("fixture switch cases must match the named integer tag or be untyped integer constants")
					return false
				}
			}
			for _, stmt := range clause.Body {
				branch, ok := stmt.(*ast.BranchStmt)
				if ok && branch.Tok == token.FALLTHROUGH {
					switchErr = errors.New("fixture switch fallthrough is unsupported")
					return false
				}
			}
		}
		return true
	})
	if switchErr != nil {
		return switchErr
	}
	var rangeErr error
	ast.Inspect(file, func(node ast.Node) bool {
		if rangeErr != nil {
			return false
		}
		rangeStmt, ok := node.(*ast.RangeStmt)
		if !ok {
			return true
		}
		if rangeStmt.Tok != token.DEFINE {
			rangeErr = errors.New("fixture range supports only := slice bindings")
			return false
		}
		validTarget := func(expr ast.Expr) bool {
			ident, ok := expr.(*ast.Ident)
			return ok && ident.Name != ""
		}
		if !validTarget(rangeStmt.Key) || !validTarget(rangeStmt.Value) {
			rangeErr = errors.New("fixture range requires two plain identifier or blank targets")
			return false
		}
		if info == nil || info.TypeOf(rangeStmt.X) == nil {
			rangeErr = errors.New("fixture range expression type is unavailable")
			return false
		}
		rangeType := types.Unalias(info.TypeOf(rangeStmt.X))
		slice, ok := rangeType.(*types.Slice)
		if !ok {
			rangeErr = errors.New("fixture range supports only []byte or []Event")
			return false
		}
		elem := slice.Elem()
		byteElem := types.Identical(types.Unalias(elem), types.Typ[types.Byte])
		eventElem := fixtureLocalEventStruct(file, info, elem)
		if !byteElem && !eventElem {
			rangeErr = errors.New("fixture range supports only []byte or []Event")
			return false
		}
		return true
	})
	if rangeErr != nil {
		return rangeErr
	}
	for _, decl := range file.Decls {
		gen, ok := decl.(*ast.GenDecl)
		if !ok || gen.Tok != token.VAR {
			continue
		}
		for _, spec := range gen.Specs {
			value := spec.(*ast.ValueSpec)
			if len(value.Values) == 0 {
				return errors.New("package-scope zero-initialized vars are not supported by the fixture overlay")
			}
			return errors.New("package-scope runtime initializers are not supported by the fixture overlay")
		}
	}
	for _, name := range file.Scope.Objects {
		if fn, ok := name.Decl.(*ast.FuncDecl); ok && fn.Name.Name == "TestMain" {
			return errors.New("fixture already defines TestMain; the overlay will not replace it")
		}
	}
	return nil
}

type sourceEdit struct {
	start, end int
	text       string
}

func fixtureLocalEventStruct(file *ast.File, info *types.Info, elem types.Type) bool {
	named, ok := types.Unalias(elem).(*types.Named)
	if !ok || named.Obj().Name() != "Event" {
		return false
	}
	for _, decl := range file.Decls {
		gen, ok := decl.(*ast.GenDecl)
		if !ok || gen.Tok != token.TYPE {
			continue
		}
		for _, spec := range gen.Specs {
			typeSpec, ok := spec.(*ast.TypeSpec)
			if !ok || typeSpec.Name.Name != "Event" || info.Defs[typeSpec.Name] != named.Obj() {
				continue
			}
			_, isStruct := named.Underlying().(*types.Struct)
			return isStruct
		}
	}
	return false
}

func instrumentFixtureSource(source []byte, fset *token.FileSet, file *ast.File, inv FileInventory, typeInfos ...*types.Info) (string, error) {
	var info *types.Info
	if len(typeInfos) > 0 {
		info = typeInfos[0]
	}
	return instrumentFixtureSourceWithPool(source, fset, file, inv, info, nil)
}

func instrumentFixtureSourceWithPool(source []byte, fset *token.FileSet, file *ast.File, inv FileInventory, info *types.Info, extraIdentifierPool map[string]bool) (string, error) {
	identifierPool := map[string]bool{}
	ast.Inspect(file, func(node ast.Node) bool {
		if ident, ok := node.(*ast.Ident); ok {
			identifierPool[ident.Name] = true
		}
		return true
	})
	for name := range extraIdentifierPool {
		identifierPool[name] = true
	}
	lineIndex := map[int]int{}
	for i, id := range inv.Lines {
		lineIndex[id.Line] = i
	}
	branches := map[string][2]int{}
	emitted := map[int]bool{}
	branchSides := map[string][2]bool{}
	for i, id := range inv.Branches {
		if !supportedRawBranchID(id.Kind, id.Edge) {
			return "", fmt.Errorf("unsupported raw branch ID %s/%s", id.Kind, id.Edge)
		}
		key := branchKey(id.Start, id.Kind)
		pair, exists := branches[key]
		if !exists {
			pair = [2]int{-1, -1}
		}
		seen := branchSides[key]
		switch id.Edge {
		case "true", "true-body", "true-dispatch":
			if seen[0] {
				return "", fmt.Errorf("duplicate true branch ID at byte %d", id.Start)
			}
			pair[0], seen[0] = i, true
		case "false", "false-exhausted", "false-next-comparison-or-no-match":
			if seen[1] {
				return "", fmt.Errorf("duplicate false branch ID at byte %d", id.Start)
			}
			pair[1], seen[1] = i, true
		default:
			return "", fmt.Errorf("unknown branch edge %q at byte %d", id.Edge, id.Start)
		}
		branches[key], branchSides[key] = pair, seen
	}
	for key, seen := range branchSides {
		if !seen[0] || !seen[1] {
			return "", fmt.Errorf("branch ID pair missing for %s", key)
		}
	}
	var edits []sourceEdit
	seenLine := map[int]bool{}
	var walk func(ast.Node) error
	walk = func(node ast.Node) error {
		if node == nil {
			return nil
		}
		if stmt, ok := node.(ast.Stmt); ok {
			if role, supported := statementRole(stmt); supported {
				line := fset.Position(stmt.Pos()).Line
				if index, found := lineIndex[line]; found {
					edits = append(edits, sourceEdit{start: fset.Position(stmt.Pos()).Offset, end: fset.Position(stmt.Pos()).Offset, text: fmt.Sprintf("covLine(%d);", index)})
					seenLine[line] = true
				} else if role != "branch-break" && role != "branch-continue" {
					return fmt.Errorf("statement line %d has no executable line ID", line)
				}
			}
		}
		switch x := node.(type) {
		case *ast.IfStmt:
			newCond, err := rewriteDecisionExpr(source, x.Cond, "if", branches, emitted, fset)
			if err != nil {
				return err
			}
			lo, hi := fset.Position(x.Cond.Pos()).Offset, fset.Position(x.Cond.End()).Offset
			edits = append(edits, sourceEdit{lo, hi, newCond})
		case *ast.ForStmt:
			if x.Cond != nil {
				newCond, err := rewriteDecisionExpr(source, x.Cond, "for", branches, emitted, fset)
				if err != nil {
					return err
				}
				lo, hi := fset.Position(x.Cond.Pos()).Offset, fset.Position(x.Cond.End()).Offset
				edits = append(edits, sourceEdit{lo, hi, newCond})
			}
		case *ast.RangeStmt:
			start := fset.Position(x.For).Offset
			pair, ok := branches[branchKey(start, "range-guard")]
			if !ok || pair[0] < 0 || pair[1] < 0 {
				return fmt.Errorf("range branch IDs are incomplete at byte %d", start)
			}
			bodyOpen := fset.Position(x.Body.Lbrace).Offset + 1
			bodyEnd := fset.Position(x.End()).Offset
			edits = append(edits,
				sourceEdit{start: bodyOpen, end: bodyOpen, text: fmt.Sprintf("covBranchHit(%d);", pair[0])},
				sourceEdit{start: bodyEnd, end: bodyEnd, text: fmt.Sprintf(";covBranchHit(%d);", pair[1])},
			)
			emitted[pair[0]], emitted[pair[1]] = true, true
		case *ast.SwitchStmt:
			if err := rewriteTaggedSwitch(source, fset, x, branches, emitted, lineIndex, seenLine, info, identifierPool, &edits); err != nil {
				return err
			}
		case *ast.ReturnStmt:
			for _, result := range x.Results {
				newExpr, err := rewriteValueExpr(source, result, branches, emitted, fset)
				if err != nil {
					return err
				}
				if newExpr != string(source[fset.Position(result.Pos()).Offset:fset.Position(result.End()).Offset]) {
					edits = append(edits, sourceEdit{fset.Position(result.Pos()).Offset, fset.Position(result.End()).Offset, newExpr})
				}
			}
		}
		return nil
	}
	var walkErr error
	ast.Inspect(file, func(n ast.Node) bool {
		if walkErr != nil {
			return false
		}
		walkErr = walk(n)
		return walkErr == nil
	})
	if walkErr != nil {
		return "", walkErr
	}
	for _, id := range inv.Lines {
		if !seenLine[id.Line] {
			return "", fmt.Errorf("runtime line %d has no supported statement-entry probe", id.Line)
		}
	}
	for i, id := range inv.Branches {
		if !emitted[i] {
			return "", fmt.Errorf("branch ID %s/%s at byte %d has no emitted probe", id.Kind, id.Edge, id.Start)
		}
	}
	return applySourceEdits(source, edits)
}

func supportedRawBranchID(kind, edge string) bool {
	switch kind {
	case "if", "short-circuit-&&", "short-circuit-||":
		return edge == "true" || edge == "false"
	case "range-guard":
		return edge == "true-body" || edge == "false-exhausted"
	case "switch-equality":
		return edge == "true-dispatch" || edge == "false-next-comparison-or-no-match"
	default:
		return false
	}
}

func rewriteTaggedSwitch(source []byte, fset *token.FileSet, sw *ast.SwitchStmt, branches map[string][2]int, emitted map[int]bool, lineIndex map[int]int, seenLine map[int]bool, info *types.Info, identifiers map[string]bool, edits *[]sourceEdit) error {
	if sw.Init != nil || sw.Tag == nil || info == nil {
		return errors.New("fixture supports only typed tagged switches without an initializer")
	}
	tagType := info.TypeOf(sw.Tag)
	if tagType == nil {
		return errors.New("fixture switch tag has no checked type")
	}
	temp := "_covSwitchTag0"
	for suffix := 1; identifiers[temp]; suffix++ {
		temp = fmt.Sprintf("_covSwitchTag%d", suffix)
	}
	identifiers[temp] = true
	start := fset.Position(sw.Switch).Offset
	tagEnd := fset.Position(sw.Tag.End()).Offset
	*edits = append(*edits, sourceEdit{
		start: start, end: tagEnd,
		text: "switch " + temp + " := " + sourceText(source, sw.Tag, fset) + ";",
	})
	qualifier := func(pkg *types.Package) string {
		if pkg == nil || pkg.Path() == infoPackagePath(info, pkg) {
			return ""
		}
		return ""
	}
	tagTypeText := types.TypeString(tagType, qualifier)
	for _, rawClause := range sw.Body.List {
		clause, ok := rawClause.(*ast.CaseClause)
		if !ok {
			return errors.New("fixture switch contains an unsupported clause")
		}
		for _, expr := range clause.List {
			start := fset.Position(expr.Pos()).Offset
			pair, ok := branches[branchKey(start, "switch-equality")]
			if !ok || pair[0] < 0 || pair[1] < 0 {
				return fmt.Errorf("switch comparison branch IDs are incomplete at byte %d", start)
			}
			line := fset.Position(expr.Pos()).Line
			lineID, ok := lineIndex[line]
			if !ok {
				return fmt.Errorf("switch case expression line %d has no executable line ID", line)
			}
			caseText := sourceText(source, expr, fset)
			wrapped := fmt.Sprintf("covDecision(%d,%d,(%s == (func() %s { covLine(%d); return %s })()))", pair[0], pair[1], temp, tagTypeText, lineID, caseText)
			*edits = append(*edits, sourceEdit{start: start, end: fset.Position(expr.End()).Offset, text: wrapped})
			emitted[pair[0]], emitted[pair[1]] = true, true
			seenLine[line] = true
		}
	}
	return nil
}

func infoPackagePath(info *types.Info, pkg *types.Package) string {
	for _, obj := range info.Defs {
		if obj != nil && obj.Pkg() != nil && obj.Pkg().Path() == pkg.Path() {
			return pkg.Path()
		}
	}
	return ""
}

func rewriteDecisionExpr(source []byte, expr ast.Expr, kind string, branches map[string][2]int, emitted map[int]bool, fset *token.FileSet) (string, error) {
	return rewriteControlExpr(source, expr, kind, false, branches, emitted, fset)
}

func rewriteControlExpr(source []byte, expr ast.Expr, kind string, invert bool, branches map[string][2]int, emitted map[int]bool, fset *token.FileSet) (string, error) {
	if p, ok := expr.(*ast.ParenExpr); ok {
		inner, err := rewriteControlExpr(source, p.X, kind, invert, branches, emitted, fset)
		if err != nil {
			return "", err
		}
		return replaceChildText(source, expr, p.X, inner, fset)
	}
	if u, ok := expr.(*ast.UnaryExpr); ok && u.Op == token.NOT {
		inner, err := rewriteControlExpr(source, u.X, kind, !invert, branches, emitted, fset)
		if err != nil {
			return "", err
		}
		return replaceChildText(source, expr, u.X, inner, fset)
	}
	if b, ok := expr.(*ast.BinaryExpr); ok && (b.Op == token.LAND || b.Op == token.LOR) {
		shortKind := "short-circuit-" + b.Op.String()
		left, err := wrapDecision(source, b.X, shortKind, false, branches, emitted, fset)
		if err != nil {
			return "", err
		}
		right, err := rewriteControlExpr(source, b.Y, kind, invert, branches, emitted, fset)
		if err != nil {
			return "", err
		}
		out, err := replaceChildren(source, expr, []childReplacement{{b.X, left}, {b.Y, right}}, fset)
		return out, err
	}
	base, err := rewriteValueExpr(source, expr, branches, emitted, fset)
	if err != nil {
		return "", err
	}
	pair, ok := branches[branchKey(decisionStart(expr, fset), kind)]
	if !ok {
		return "", fmt.Errorf("missing decision IDs %s at byte %d", kind, fset.Position(expr.Pos()).Offset)
	}
	if invert {
		pair[0], pair[1] = pair[1], pair[0]
	}
	emitted[pair[0]], emitted[pair[1]] = true, true
	return fmt.Sprintf("covDecision(%d,%d,(%s))", pair[0], pair[1], base), nil
}

func wrapDecision(source []byte, expr ast.Expr, kind string, invert bool, branches map[string][2]int, emitted map[int]bool, fset *token.FileSet) (string, error) {
	base, err := rewriteValueExpr(source, expr, branches, emitted, fset)
	if err != nil {
		return "", err
	}
	pair, ok := branches[branchKey(decisionStart(expr, fset), kind)]
	if !ok {
		return "", fmt.Errorf("missing short-circuit IDs %s at byte %d", kind, fset.Position(expr.Pos()).Offset)
	}
	if invert {
		pair[0], pair[1] = pair[1], pair[0]
	}
	emitted[pair[0]], emitted[pair[1]] = true, true
	return fmt.Sprintf("covDecision(%d,%d,(%s))", pair[0], pair[1], base), nil
}

func rewriteValueExpr(source []byte, expr ast.Expr, branches map[string][2]int, emitted map[int]bool, fset *token.FileSet) (string, error) {
	if binary, ok := expr.(*ast.BinaryExpr); ok && (binary.Op == token.LAND || binary.Op == token.LOR) {
		left, err := wrapDecision(source, binary.X, "short-circuit-"+binary.Op.String(), false, branches, emitted, fset)
		if err != nil {
			return "", err
		}
		right, err := rewriteValueExpr(source, binary.Y, branches, emitted, fset)
		if err != nil {
			return "", err
		}
		return replaceChildren(source, expr, []childReplacement{{binary.X, left}, {binary.Y, right}}, fset)
	}
	if _, ok := expr.(*ast.FuncLit); ok {
		return sourceText(source, expr, fset), nil
	}
	children := directExpressionChildren(expr)
	text := sourceText(source, expr, fset)
	for i := len(children) - 1; i >= 0; i-- {
		child := children[i]
		updated, err := rewriteValueExpr(source, child, branches, emitted, fset)
		if err != nil {
			return "", err
		}
		if updated != sourceText(source, child, fset) {
			var err error
			text, err = replaceSubrange(text, expr, child, updated, fset)
			if err != nil {
				return "", err
			}
		}
	}
	return text, nil
}

func directExpressionChildren(expr ast.Expr) []ast.Expr {
	var out []ast.Expr
	ast.Inspect(expr, func(n ast.Node) bool {
		if n == nil || n == expr {
			return true
		}
		if _, ok := n.(*ast.FuncLit); ok {
			return false
		}
		if child, ok := n.(ast.Expr); ok {
			out = append(out, child)
			return false
		}
		return true
	})
	return out
}

func sourceText(source []byte, node ast.Node, fset *token.FileSet) string {
	return string(source[fset.Position(node.Pos()).Offset:fset.Position(node.End()).Offset])
}

func replaceChildText(source []byte, parent ast.Node, child ast.Node, replacement string, fset *token.FileSet) (string, error) {
	text := sourceText(source, parent, fset)
	return replaceSubrange(text, parent, child, replacement, fset)
}

type childReplacement struct {
	node ast.Node
	text string
}

func replaceChildren(source []byte, parent ast.Node, replacements []childReplacement, fset *token.FileSet) (string, error) {
	text := sourceText(source, parent, fset)
	sort.Slice(replacements, func(i, j int) bool {
		return fset.Position(replacements[i].node.Pos()).Offset > fset.Position(replacements[j].node.Pos()).Offset
	})
	for _, replacement := range replacements {
		var err error
		text, err = replaceSubrange(text, parent, replacement.node, replacement.text, fset)
		if err != nil {
			return "", err
		}
	}
	return text, nil
}

func replaceSubrange(text string, parent ast.Node, child ast.Node, replacement string, fset *token.FileSet) (string, error) {
	base := fset.Position(parent.Pos()).Offset
	lo := fset.Position(child.Pos()).Offset - base
	hi := fset.Position(child.End()).Offset - base
	if lo < 0 || hi > len(text) || lo > hi {
		return "", fmt.Errorf("child source span [%d,%d) is outside parent span after rewrite", lo, hi)
	}
	return text[:lo] + replacement + text[hi:], nil
}

func applySourceEdits(source []byte, edits []sourceEdit) (string, error) {
	sort.SliceStable(edits, func(i, j int) bool {
		if edits[i].start != edits[j].start {
			return edits[i].start > edits[j].start
		}
		return edits[i].end > edits[j].end
	})
	out := append([]byte(nil), source...)
	lastStart := len(source) + 1
	for _, edit := range edits {
		if edit.start < 0 || edit.end < edit.start || edit.end > len(out) || edit.end > lastStart {
			return "", errors.New("overlapping or invalid fixture source edits")
		}
		out = append(out[:edit.start], append([]byte(edit.text), out[edit.end:]...)...)
		lastStart = edit.start
	}
	return string(out), nil
}

func branchKey(start int, kind string) string { return strconv.Itoa(start) + ":" + kind }

func decisionStart(expr ast.Expr, fset *token.FileSet) int {
	for {
		switch x := expr.(type) {
		case *ast.ParenExpr:
			expr = x.X
		case *ast.UnaryExpr:
			if x.Op == token.NOT {
				expr = x.X
				continue
			}
			return fset.Position(expr.Pos()).Offset
		default:
			return fset.Position(expr.Pos()).Offset
		}
	}
}

func fixtureRuntimeHook(lines, branches int) string {
	return fmt.Sprintf(`package fixture
import "sync/atomic"
var fixtureLineBits [%d]atomic.Uint32
var fixtureBranchBits [%d]atomic.Uint32
func covLine(i int) { if i < 0 || i >= len(fixtureLineBits) { panic("bad line probe") }; fixtureLineBits[i].Store(1) }
func covBranchHit(i int) { if i < 0 || i >= len(fixtureBranchBits) { panic("bad branch probe") }; fixtureBranchBits[i].Store(1) }
func covDecision[T ~bool](yes, no int, value T) T { i := no; if value { i = yes }; if i < 0 || i >= len(fixtureBranchBits) { panic("bad branch probe") }; fixtureBranchBits[i].Store(1); return value }
`, lines, branches)
}

func fixtureTestMainHook(sourceSHA, lineIDs, branchIDs string) string {
	return fmt.Sprintf(`package fixture
import ("bytes"; "crypto/sha256"; "encoding/hex"; "encoding/json"; "errors"; "io"; "os"; "reflect"; "strconv"; "syscall"; "testing")
type fixtureChildStatus struct {
	Schema int `+"`json:\"schema\"`"+`
	Complete bool `+"`json:\"complete\"`"+`
	RunID string `+"`json:\"run_id\"`"+`
	SourceSHA string `+"`json:\"source_sha256\"`"+`
	BuildContext string `+"`json:\"build_context\"`"+`
	Toolchain string `+"`json:\"toolchain\"`"+`
	MRunAttempted bool `+"`json:\"m_run_attempted\"`"+`
	ReportedMRunStatus *int `+"`json:\"reported_m_run_status\"`"+`
	BindError string `+"`json:\"bind_error,omitempty\"`"+`
	SnapshotPrimaryError string `+"`json:\"snapshot_primary_error,omitempty\"`"+`
	SnapshotCloseError string `+"`json:\"snapshot_close_error,omitempty\"`"+`
	ChildDirectoryCloseError string `+"`json:\"child_directory_close_error,omitempty\"`"+`
	SnapshotSHA256 string `+"`json:\"snapshot_sha256,omitempty\"`"+`
	SnapshotSize int64 `+"`json:\"snapshot_size,omitempty\"`"+`
}
type fixtureStatusWriter interface { Write([]byte) (int,error); Close() error }
func fixtureWriteStatus(statusFile fixtureStatusWriter, status fixtureChildStatus, original int) (final int) {
	final = original
	defer func() { closeErr := statusFile.Close(); if closeErr != nil && final == 0 { final = 125 } }()
	var encoded bytes.Buffer
	if err := json.NewEncoder(&encoded).Encode(status); err != nil { if final == 0 { final = 125 }; return final }
	if encoded.Len() > 16<<10 { if final == 0 { final = 125 }; return final }
	n, writeErr := statusFile.Write(encoded.Bytes())
	if (writeErr != nil || n != encoded.Len()) && final == 0 { final = 125 }
	return final
}
type fixtureDirectoryCloser interface { Close() error }
func fixtureCloseDirectory(dir fixtureDirectoryCloser) string {
	if dir == nil { return "" }
	if err := dir.Close(); err != nil { return err.Error() }
	return ""
}
func TestMain(m *testing.M) {
	statusFile := os.NewFile(4, "coverage-status-pipe")
	if statusFile == nil { os.Exit(125) }
	status := fixtureChildStatus{Schema: 1, RunID: os.Getenv("COVERAGE_RUN_ID"), SourceSHA: os.Getenv("COVERAGE_SOURCE_SHA256"), BuildContext: os.Getenv("COVERAGE_BUILD_CONTEXT"), Toolchain: os.Getenv("COVERAGE_TOOLCHAIN")}
	runDir := os.NewFile(3, "coverage-run-directory")
	bindErr := ""
	var statusStat syscall.Stat_t
	if err := syscall.Fstat(4, &statusStat); err != nil || statusStat.Mode&syscall.S_IFMT != syscall.S_IFIFO { bindErr = "status descriptor is not an inherited pipe" }
	statusFlags, _, statusFlagsErr := syscall.Syscall(syscall.SYS_FCNTL, 4, uintptr(syscall.F_GETFL), 0)
	if statusFlagsErr != 0 || (statusFlags&syscall.O_ACCMODE != syscall.O_WRONLY && statusFlags&syscall.O_ACCMODE != syscall.O_RDWR) { bindErr = "status descriptor is not a writable inherited pipe" }
	if runDir == nil { bindErr = "missing inherited run directory" }
	if fixtureExpectedSHA != status.SourceSHA { bindErr = "source identity mismatch" }
	if status.RunID == "" || status.BuildContext == "" || status.Toolchain == "" { bindErr = "incomplete child identity" }
	var expectedDev, expectedIno uint64
	if value, err := strconv.ParseUint(os.Getenv("COVERAGE_RUN_DEVICE"), 10, 64); err != nil { bindErr = "invalid run device" } else { expectedDev = value }
	if value, err := strconv.ParseUint(os.Getenv("COVERAGE_RUN_INODE"), 10, 64); err != nil { bindErr = "invalid run inode" } else { expectedIno = value }
	if runDir != nil { var stat syscall.Stat_t; if err := syscall.Fstat(3, &stat); err != nil || stat.Mode&syscall.S_IFMT != syscall.S_IFDIR || uint64(stat.Dev) != expectedDev || stat.Ino != expectedIno { bindErr = "inherited run directory identity mismatch" } }
	if bindErr != "" {
		status.BindError = bindErr
		status.ChildDirectoryCloseError = fixtureCloseDirectory(runDir)
		status.Complete = true
		os.Exit(fixtureWriteStatus(statusFile, status, 125))
	}
	status.MRunAttempted = true
	mRunStatus := m.Run()
	status.ReportedMRunStatus = &mRunStatus
	primary, closeErr, snapshotSHA, snapshotSize := fixtureSnapshot(runDir, status)
	status.SnapshotSHA256 = snapshotSHA
	status.SnapshotSize = snapshotSize
	if primary != nil { status.SnapshotPrimaryError = primary.Error() }
	if closeErr != nil { status.SnapshotCloseError = closeErr.Error() }
	status.ChildDirectoryCloseError = fixtureCloseDirectory(runDir)
	status.Complete = true
	final := fixtureWriteStatus(statusFile, status, mRunStatus)
	if (primary != nil || closeErr != nil || status.ChildDirectoryCloseError != "") && final == 0 { final = 125 }
	os.Exit(final)
}
type fixtureSnapshotSink interface { Write([]byte) (int,error); Sync() error; Close() error }
type fixtureSnapshotStore interface { CreateExclusive(string) (fixtureSnapshotSink,error) }
type fixtureInheritedStore struct { dir *os.File }
func (s fixtureInheritedStore) CreateExclusive(name string) (fixtureSnapshotSink,error) {
	if s.dir == nil || name != "snapshot.json" { return nil, errors.New("invalid inherited snapshot target") }
	fd, err := syscall.Openat(int(s.dir.Fd()), name, syscall.O_CREAT|syscall.O_EXCL|syscall.O_WRONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0600)
	if err != nil { return nil, err }
	return os.NewFile(uintptr(fd), name),nil
}
func fixtureWriteSnapshot(store fixtureSnapshotStore, payload []byte) (primary error, closeErr error) {
	if store == nil { return errors.New("snapshot store is nil"),nil }
	sink, err := store.CreateExclusive("snapshot.json")
	if err != nil { return err,nil }
	defer func() { panicValue := recover(); closeErr = sink.Close(); if panicValue != nil { panic(panicValue) } }()
	n, writeErr := sink.Write(append([]byte(nil),payload...))
	if writeErr != nil { primary = writeErr } else if n != len(payload) { primary = io.ErrShortWrite }
	if primary == nil { primary = sink.Sync() }
	return primary,closeErr
}
func fixtureSnapshot(runDir *os.File, status fixtureChildStatus) (primary error, closeErr error, snapshotSHA string, snapshotSize int64) {
	artifact := struct { Schema int `+"`json:\"schema\"`"+`; RunID string `+"`json:\"run_id\"`"+`; SourceSHA string `+"`json:\"source_sha256\"`"+`; BuildContext string `+"`json:\"build_context\"`"+`; Toolchain string `+"`json:\"toolchain\"`"+`; LineIDs json.RawMessage `+"`json:\"line_ids\"`"+`; BranchIDs json.RawMessage `+"`json:\"branch_ids\"`"+`; Lines []uint32 `+"`json:\"lines\"`"+`; Branches []uint32 `+"`json:\"branches\"`"+`; TestStatus int `+"`json:\"test_exit_status\"`"+` }{1, status.RunID, status.SourceSHA, status.BuildContext, status.Toolchain, fixtureExpectedLines, fixtureExpectedBranches, fixtureLoadLines(), fixtureLoadBranches(), *status.ReportedMRunStatus}
	payload, err := json.Marshal(artifact)
	if err != nil { return err, nil, "", 0 }
	payload = append(payload, '\n')
	digest := sha256.Sum256(payload)
	snapshotSHA = hex.EncodeToString(digest[:]); snapshotSize = int64(len(payload))
	primary, closeErr = fixtureWriteSnapshot(fixtureInheritedStore{dir:runDir},payload)
	return primary, closeErr, snapshotSHA, snapshotSize
}
func fixtureLoadLines() []uint32 { out := make([]uint32, len(fixtureLineBits)); for i := range fixtureLineBits { out[i] = fixtureLineBits[i].Load() }; return out }
func fixtureLoadBranches() []uint32 { out := make([]uint32, len(fixtureBranchBits)); for i := range fixtureBranchBits { out[i] = fixtureBranchBits[i].Load() }; return out }
type fixtureLifecycleTestSink struct { writeN int; writeErr,errorSync,errorClose error; closes int; panicValue any; trace *[]string }
func (s *fixtureLifecycleTestSink) Write(p []byte) (int,error) { if s.trace != nil { *s.trace = append(*s.trace,"write") }; if s.panicValue != nil { panic(s.panicValue) }; if s.writeN < 0 { return len(p),s.writeErr }; return s.writeN,s.writeErr }
func (s *fixtureLifecycleTestSink) Sync() error { if s.trace != nil { *s.trace = append(*s.trace,"sync") }; return s.errorSync }
func (s *fixtureLifecycleTestSink) Close() error { s.closes++; if s.trace != nil { *s.trace = append(*s.trace,"close") }; return s.errorClose }
type fixtureLifecycleTestStore struct { sink fixtureSnapshotSink; err error; trace *[]string }
func (s fixtureLifecycleTestStore) CreateExclusive(string) (fixtureSnapshotSink,error) { if s.trace != nil { *s.trace = append(*s.trace,"create") }; return s.sink,s.err }
func TestFixtureSnapshotWriterClosesAndReportsPrimary(t *testing.T) {
	writeErr := errors.New("write fault"); syncErr := errors.New("sync fault"); closeErr := errors.New("close fault")
	for _,tc := range []struct{name string;sink *fixtureLifecycleTestSink;want error}{{"write",&fixtureLifecycleTestSink{writeN:0,writeErr:writeErr,errorClose:closeErr},writeErr},{"sync",&fixtureLifecycleTestSink{writeN:-1,errorSync:syncErr,errorClose:closeErr},syncErr},{"short",&fixtureLifecycleTestSink{writeN:1,errorClose:closeErr},io.ErrShortWrite}} {
		t.Run(tc.name,func(t *testing.T){trace:=[]string{}; tc.sink.trace=&trace; primary,cleanup:=fixtureWriteSnapshot(fixtureLifecycleTestStore{sink:tc.sink,trace:&trace},[]byte("payload")); if !errors.Is(primary,tc.want)||!errors.Is(cleanup,closeErr)||tc.sink.closes!=1{t.Fatalf("primary=%%v cleanup=%%v closes=%%d",primary,cleanup,tc.sink.closes)}; want:=[]string{"create","write","close"}; if tc.name=="sync" { want=[]string{"create","write","sync","close"} }; if !reflect.DeepEqual(trace,want){t.Fatalf("trace=%%v want=%%v",trace,want)} })
	}
}
func TestFixtureSnapshotWriterPreservesPanicAndClosesOnce(t *testing.T) {
	marker := errors.New("snapshot write panic")
	trace:=[]string{}; sink := &fixtureLifecycleTestSink{writeN:-1,panicValue:marker,trace:&trace}
	defer func(){ if got:=recover(); got!=marker { t.Fatalf("panic identity: %%v",got) }; if sink.closes!=1 { t.Fatalf("close count: %%d",sink.closes) }; if !reflect.DeepEqual(trace,[]string{"create","write","close"}) { t.Fatalf("panic trace=%%v",trace) } }()
	_,_ = fixtureWriteSnapshot(fixtureLifecycleTestStore{sink:sink,trace:&trace},[]byte("payload"))
}
type fixtureLifecycleTestStatusWriter struct { n int; err,closeErr error; closes int; trace *[]string }
func (w *fixtureLifecycleTestStatusWriter) Write(p []byte) (int,error) { if w.trace != nil { *w.trace=append(*w.trace,"write") }; if w.n < 0 { return len(p),w.err }; return w.n,w.err }
func (w *fixtureLifecycleTestStatusWriter) Close() error { w.closes++; if w.trace != nil { *w.trace=append(*w.trace,"close") }; return w.closeErr }
func TestFixtureStatusWriterCloseFaultDoesNotMasqueradeAsSuccess(t *testing.T) {
	status := fixtureChildStatus{Schema:1,Complete:true,MRunAttempted:true}
	for _,tc := range []struct{name string;original,n int;writeErr,closeErr error;want int}{{"close-with-success",0,-1,nil,errors.New("close"),125},{"write-with-success",0,0,errors.New("write"),nil,125},{"existing-failure",7,-1,nil,errors.New("close"),7}} {
		t.Run(tc.name,func(t *testing.T){trace:=[]string{}; writer:=&fixtureLifecycleTestStatusWriter{n:tc.n,err:tc.writeErr,closeErr:tc.closeErr,trace:&trace}; got:=fixtureWriteStatus(writer,status,tc.original);if got!=tc.want||writer.closes!=1{t.Fatalf("exit=%%d closes=%%d",got,writer.closes)}; if !reflect.DeepEqual(trace,[]string{"write","close"}) { t.Fatalf("status trace=%%v",trace) } })
	}
}
type fixtureLifecycleTestDirectory struct { closeErr error; closes int }
func (d *fixtureLifecycleTestDirectory) Close() error { d.closes++; return d.closeErr }
func TestFixtureDirectoryCloseFaultIsReported(t *testing.T) {
	marker := errors.New("directory close fault")
	dir := &fixtureLifecycleTestDirectory{closeErr:marker}
	if got := fixtureCloseDirectory(dir); got != marker.Error() || dir.closes != 1 { t.Fatalf("close report=%%q closes=%%d",got,dir.closes) }
}
var fixtureExpectedSHA = %q
var fixtureExpectedLines = json.RawMessage(%q)
var fixtureExpectedBranches = json.RawMessage(%q)
`, sourceSHA, lineIDs, branchIDs)
}
