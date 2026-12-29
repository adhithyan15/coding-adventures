package main

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"go/ast"
	"go/importer"
	"go/parser"
	"go/token"
	"go/types"
	"io"
	"math/big"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"time"
)

type LineID struct {
	File string `json:"file"`
	Line int    `json:"line"`
	Role string `json:"role"`
}

type BranchID struct {
	File  string `json:"file"`
	Line  int    `json:"line"`
	Start int    `json:"start_byte"`
	Kind  string `json:"kind"`
	Edge  string `json:"edge"`
}

type FileInventory struct {
	Name          string     `json:"name"`
	SHA256        string     `json:"sha256"`
	TypeAware     bool       `json:"type_aware"`
	Lines         []LineID   `json:"line_ids"`
	Branches      []BranchID `json:"branch_ids"`
	UnmappedNodes []string   `json:"unmapped_nodes,omitempty"`
	ParseError    string     `json:"parse_error,omitempty"`
}

type Manifest struct {
	SourceRoot              string          `json:"source_root"`
	Package                 string          `json:"package"`
	ExpectedHead            string          `json:"expected_head"`
	ActualHead              string          `json:"actual_head"`
	InventoryComplete       bool            `json:"inventory_complete"`
	TypeChecked             bool            `json:"type_checked"`
	GoVersion               string          `json:"go_version"`
	GoBinary                string          `json:"go_binary"`
	GOOS                    string          `json:"goos"`
	GOARCH                  string          `json:"goarch"`
	BuildTags               []string        `json:"build_tags"`
	Files                   []FileInventory `json:"files"`
	InstrumentationComplete bool            `json:"instrumentation_complete"`
	LineMeasured            bool            `json:"line_measured"`
	BranchMeasured          bool            `json:"branch_measured"`
	CoverageStatus          string          `json:"coverage_status"`
	GoFiles                 []string        `json:"go_files"`
	CgoFiles                []string        `json:"cgo_files"`
	IgnoredGoFiles          []string        `json:"ignored_go_files"`
	TestGoFiles             []string        `json:"test_go_files"`
	XTestGoFiles            []string        `json:"external_test_go_files"`
	Blockers                []string        `json:"blockers"`
}

type MetricCounts struct {
	LinesCovered     int64 `json:"lines_covered"`
	LinesEligible    int64 `json:"lines_eligible"`
	BranchesCovered  int64 `json:"branches_covered"`
	BranchesEligible int64 `json:"branches_eligible"`
}

type PackageList struct {
	Dir            string   `json:"Dir"`
	ImportPath     string   `json:"ImportPath"`
	Name           string   `json:"Name"`
	GoFiles        []string `json:"GoFiles"`
	CgoFiles       []string `json:"CgoFiles"`
	IgnoredGoFiles []string `json:"IgnoredGoFiles"`
	TestGoFiles    []string `json:"TestGoFiles"`
	XTestGoFiles   []string `json:"XTestGoFiles"`
	Module         *struct {
		Path string `json:"Path"`
	} `json:"Module"`
}

func main() {
	code := RunCLI(os.Args[1:], os.Stdin, os.Stdout, os.Stderr, NativeRootedFixtureFSOpener{}, NativeCommandRunner{}, NativeExportDataOpener{})
	os.Exit(code)
}

func RunCLI(args []string, stdin io.Reader, stdout, stderr io.Writer, roots RootedFixtureFSOpener, runner CommandRunner, exports ExportDataOpener) int {
	_ = stdin
	set := flag.NewFlagSet("journal-coverage-gate", flag.ContinueOnError)
	set.SetOutput(stderr)
	root := set.String("root", "", "actual package directory; required")
	expectedHead := set.String("expected-head", "", "expected full 40-character Git HEAD; required")
	goBin := set.String("go-bin", "", "absolute Go 1.26.1 executable; required")
	gitBin := set.String("git-bin", "", "absolute Git executable; required")
	scratchRoot := set.String("scratch-root", "", "caller-owned scratch root; required")
	goCache := set.String("go-cache", "", "owned Go build cache; required")
	moduleCache := set.String("module-cache", "", "owned Go module cache; required")
	home := set.String("home", "", "owned child home directory; required")
	path := set.String("path", "", "explicit child executable search path; required")
	goos := set.String("goos", "linux", "metadata build context GOOS")
	goarch := set.String("goarch", "amd64", "metadata build context GOARCH")
	tags := set.String("tags", "", "comma-separated metadata build tags")
	if err := set.Parse(args); err != nil {
		return 2
	}
	if *root == "" || !fullCommitID(*expectedHead) || !filepath.IsAbs(*goBin) || !filepath.IsAbs(*gitBin) || set.NArg() != 0 || roots == nil || runner == nil || exports == nil {
		_, _ = fmt.Fprintln(stderr, "usage: journal-coverage-gate -root PACKAGE -expected-head FULL40 -go-bin /absolute/go1.26.1 -git-bin /absolute/git -scratch-root DIR -go-cache DIR -module-cache DIR -home DIR -path PATH [-goos OS -goarch ARCH -tags TAGS]")
		return 2
	}
	if err := validateCLIEnvironmentPaths(*scratchRoot, *goCache, *moduleCache, *home, *path); err != nil {
		_, _ = fmt.Fprintln(stderr, err)
		return 2
	}
	if !supportedMetadataContext(*goos, *goarch) {
		_, _ = fmt.Fprintf(stderr, "unsupported metadata build context %s/%s\n", *goos, *goarch)
		return 2
	}
	tmpDir := filepath.Join(*scratchRoot, "tmp")
	env := ExplicitChildEnvironment(*goos, *goarch, tmpDir, *goCache, *moduleCache, *home, *path)
	manifest, err := BuildManifest(*root, *expectedHead, *goBin, *gitBin, *goos, *goarch, splitTags(*tags), roots, runner, exports, env)
	if err != nil {
		_, _ = fmt.Fprintln(stderr, err)
		return 1
	}
	enc := json.NewEncoder(stdout)
	enc.SetIndent("", "  ")
	if err := enc.Encode(manifest); err != nil {
		_, _ = fmt.Fprintln(stderr, err)
		return 1
	}
	return 0
}

func supportedMetadataContext(goos, goarch string) bool {
	switch goos + "/" + goarch {
	case "linux/amd64", "linux/386", "windows/amd64":
		return true
	default:
		return false
	}
}

func validateCLIEnvironmentPaths(scratchRoot, goCache, moduleCache, home, path string) error {
	if !filepath.IsAbs(scratchRoot) || filepath.Clean(scratchRoot) != scratchRoot {
		return errors.New("scratch root must be a clean absolute path")
	}
	for name, value := range map[string]string{"go-cache": goCache, "module-cache": moduleCache, "home": home, "temporary directory": filepath.Join(scratchRoot, "tmp")} {
		if !filepath.IsAbs(value) || filepath.Clean(value) != value {
			return fmt.Errorf("%s must be a clean absolute path", name)
		}
		rel, err := filepath.Rel(scratchRoot, value)
		if err != nil || rel == "." || rel == ".." || strings.HasPrefix(rel, ".."+string(filepath.Separator)) {
			return fmt.Errorf("%s must be below the owned scratch root", name)
		}
	}
	entries := filepath.SplitList(path)
	if len(entries) == 0 {
		return errors.New("an explicit child PATH is required")
	}
	for _, entry := range entries {
		if entry == "" || !filepath.IsAbs(entry) || filepath.Clean(entry) != entry {
			return errors.New("child PATH entries must be nonempty clean absolute paths")
		}
	}
	return nil
}

func splitTags(s string) []string {
	if s == "" {
		return nil
	}
	parts := strings.Split(s, ",")
	for i := range parts {
		parts[i] = strings.TrimSpace(parts[i])
	}
	sort.Strings(parts)
	return parts
}

func BuildManifest(root, expectedHead, goBin, gitBin, goos, goarch string, tags []string, roots RootedFixtureFSOpener, runner CommandRunner, exports ExportDataOpener, env []string) (manifest Manifest, retErr error) {
	if !filepath.IsAbs(root) {
		return Manifest{}, errors.New("source package root must be absolute")
	}
	abs := filepath.Clean(root)
	if !fullCommitID(expectedHead) {
		return Manifest{}, errors.New("expected head must be a full 40-character commit ID")
	}
	if !supportedMetadataContext(goos, goarch) {
		return Manifest{}, fmt.Errorf("unsupported metadata build context %s/%s", goos, goarch)
	}
	if !filepath.IsAbs(goBin) || !filepath.IsAbs(gitBin) {
		return Manifest{}, errors.New("go and git executables must be absolute paths")
	}
	if roots == nil || runner == nil || exports == nil {
		return Manifest{}, errors.New("metadata host interfaces are required")
	}
	version, err := runtimeVersion(goBin, goos, goarch, env, runner)
	if err != nil || !strings.Contains(version, "go version go1.26.1 ") {
		return Manifest{}, fmt.Errorf("required Go 1.26.1 toolchain unavailable: %s (%v)", version, err)
	}
	actualHead, err := gitHead(abs, gitBin, env, runner)
	if err != nil {
		return Manifest{}, err
	}
	if actualHead != expectedHead {
		return Manifest{}, fmt.Errorf("source HEAD mismatch: expected %s, got %s", expectedHead, actualHead)
	}
	cleanBefore, err := gitClean(abs, gitBin, env, runner)
	if err != nil || !cleanBefore {
		return Manifest{}, errors.New("source worktree must be clean before inventory")
	}
	pkg, err := listPackage(abs, goBin, tags, goos, goarch, env, runner)
	if err != nil {
		return Manifest{}, err
	}
	if pkg.Dir == "" || pkg.ImportPath == "" {
		return Manifest{}, errors.New("go list omitted package identity")
	}
	if filepath.Clean(pkg.Dir) != filepath.Clean(abs) {
		return Manifest{}, errors.New("go list package directory does not match requested root")
	}
	files := append([]string(nil), pkg.GoFiles...)
	sort.Strings(files)
	rootFS, err := roots.OpenRoot(abs, files)
	if err != nil {
		return Manifest{}, err
	}
	defer func() { retErr = errors.Join(retErr, rootFS.Close()) }()
	if filepath.Clean(rootFS.CanonicalRoot()) != filepath.Clean(pkg.Dir) {
		return Manifest{}, errors.New("rooted source capability does not match go list package")
	}
	manifest = Manifest{
		SourceRoot: rootFS.CanonicalRoot(), Package: pkg.ImportPath, ExpectedHead: expectedHead, ActualHead: actualHead, GoVersion: version, GoBinary: goBin,
		GoFiles: append([]string(nil), pkg.GoFiles...), CgoFiles: append([]string(nil), pkg.CgoFiles...),
		IgnoredGoFiles: append([]string(nil), pkg.IgnoredGoFiles...), TestGoFiles: append([]string(nil), pkg.TestGoFiles...), XTestGoFiles: append([]string(nil), pkg.XTestGoFiles...),
		GOOS: goos, GOARCH: goarch, BuildTags: append([]string(nil), tags...),
		InventoryComplete: false, TypeChecked: false, InstrumentationComplete: false, LineMeasured: false, BranchMeasured: false,
		CoverageStatus: "unmeasured", Blockers: []string{"phase-one inventory only; no probes or coverage execution", "typed role inventory is provisional", "context-preserving instrumentation and line-hit mapping have not been validated", "backend instrumentation is not implemented or qualified"},
	}
	if len(pkg.CgoFiles) != 0 {
		manifest.Blockers = append(manifest.Blockers, "Cgo source is outside the phase-one inventory")
	}
	deps, err := listExports(abs, goBin, tags, goos, goarch, env, runner)
	if err != nil {
		return Manifest{}, err
	}
	var syntax []*ast.File
	sourceBytes := make(map[string][]byte, len(files))
	parsedByName := make(map[string]*ast.File, len(files))
	fset := token.NewFileSet()
	for _, name := range files {
		reader, err := rootFS.OpenRegular(name)
		if err != nil {
			return Manifest{}, fmt.Errorf("open production source %s: %w", name, err)
		}
		data, err := ReadBoundedAndClose(reader, 32<<20)
		if err != nil {
			return Manifest{}, fmt.Errorf("read production source %s: %w", name, err)
		}
		f, parseErr := parser.ParseFile(fset, filepath.Join(rootFS.CanonicalRoot(), name), data, parser.ParseComments|parser.AllErrors)
		if parseErr != nil {
			return Manifest{}, fmt.Errorf("parse production source %s: %w", name, parseErr)
		}
		syntax = append(syntax, f)
		sourceBytes[name] = data
		parsedByName[name] = f
	}
	if len(syntax) > 0 {
		allowedExports := make(map[string]bool, len(deps))
		for _, exportPath := range deps {
			if exportPath != "" {
				allowedExports[exportPath] = true
			}
		}
		tracked, err := NewCloseTrackingExportOpener(exports, 256<<20, allowedExports)
		if err != nil {
			return Manifest{}, err
		}
		exportImporter := importer.ForCompiler(fset, "gc", func(path string) (io.ReadCloser, error) {
			export := deps[path]
			if export == "" {
				return nil, fmt.Errorf("missing export data for import %s", path)
			}
			return tracked.OpenExport(export)
		})
		info := &types.Info{Types: make(map[ast.Expr]types.TypeAndValue), Defs: make(map[*ast.Ident]types.Object), Uses: make(map[*ast.Ident]types.Object), Selections: make(map[*ast.SelectorExpr]*types.Selection), Implicits: make(map[ast.Node]types.Object), Scopes: make(map[ast.Node]*types.Scope), Instances: make(map[*ast.Ident]types.Instance)}
		sizes := types.SizesFor("gc", goarch)
		if sizes == nil {
			_ = tracked.CloseAll()
			return Manifest{}, fmt.Errorf("unsupported Go architecture %s", goarch)
		}
		conf := types.Config{Importer: exportImporter, Sizes: sizes}
		_, checkErr := conf.Check(pkg.ImportPath, fset, syntax, info)
		closeErr := tracked.CloseAll()
		if checkErr != nil || closeErr != nil {
			return Manifest{}, errors.Join(fmt.Errorf("type-check production source: %w", checkErr), closeErr)
		}
		manifest.TypeChecked = true
		for _, name := range files {
			fileInventory := AnalyzeParsedSource(name, sourceBytes[name], fset, parsedByName[name], info)
			if len(fileInventory.UnmappedNodes) > 0 {
				manifest.Blockers = append(manifest.Blockers, fmt.Sprintf("%s has %d AST nodes without a typed phase-one role mapping", name, len(fileInventory.UnmappedNodes)))
			}
			manifest.Files = append(manifest.Files, fileInventory)
		}
		manifest.Blockers = append(manifest.Blockers, "typed role inventory is prototype-only and not independently accepted")
	}
	if len(manifest.Files) == 0 {
		manifest.Blockers = append(manifest.Blockers, "go list selected no production Go files")
	}
	finalHead, err := gitHead(abs, gitBin, env, runner)
	if err != nil || finalHead != expectedHead {
		return Manifest{}, errors.New("source HEAD changed during inventory")
	}
	clean, err := gitClean(abs, gitBin, env, runner)
	if err != nil || !clean {
		return Manifest{}, errors.New("source worktree is not clean")
	}
	return manifest, nil
}

func fullCommitID(s string) bool {
	if len(s) != 40 {
		return false
	}
	_, err := hex.DecodeString(s)
	return err == nil
}

func runChecked(ctx context.Context, runner CommandRunner, spec CommandSpec) ([]byte, error) {
	if runner == nil {
		return nil, errors.New("command runner is nil")
	}
	spec.Args = append([]string(nil), spec.Args...)
	spec.Env = append([]string(nil), spec.Env...)
	result := runner.Run(ctx, spec)
	if !result.Started {
		startErr := result.StartErr
		if startErr == nil {
			startErr = errors.New("command did not start")
		}
		return nil, errors.Join(startErr, result.CleanupErr)
	}
	if result.TimedOut || result.Canceled || result.Signal != "" || result.WaitErr != nil {
		var executionErr error
		switch {
		case result.TimedOut:
			executionErr = context.DeadlineExceeded
		case result.Canceled:
			executionErr = context.Canceled
		case result.Signal != "":
			executionErr = fmt.Errorf("command terminated by signal %s", result.Signal)
		default:
			executionErr = result.WaitErr
		}
		return nil, errors.Join(executionErr, result.WaitErr, result.CleanupErr)
	}
	if result.ExitCode != 0 {
		return nil, errors.Join(fmt.Errorf("command exited with status %d: %s", result.ExitCode, strings.TrimSpace(string(result.Stderr))), result.CleanupErr)
	}
	if result.StdoutTruncated || result.StderrTruncated {
		return nil, errors.Join(errors.New("command output exceeded configured limit"), result.CleanupErr)
	}
	if result.CleanupErr != nil {
		return nil, result.CleanupErr
	}
	return append([]byte(nil), result.Stdout...), nil
}

func gitHead(root, gitBin string, env []string, runner CommandRunner) (string, error) {
	out, err := runChecked(context.Background(), runner, CommandSpec{
		Path: gitBin, Args: []string{"-C", root, "rev-parse", "HEAD"}, Dir: root,
		Env: append([]string(nil), env...), Timeout: 2 * time.Minute, OutputLimit: 4 << 20,
	})
	if err != nil {
		return "", fmt.Errorf("read source Git HEAD: %w", err)
	}
	return strings.TrimSpace(string(out)), nil
}

func gitClean(root, gitBin string, env []string, runner CommandRunner) (bool, error) {
	out, err := runChecked(context.Background(), runner, CommandSpec{
		Path: gitBin, Args: []string{"-C", root, "status", "--porcelain=v1"}, Dir: root,
		Env: append([]string(nil), env...), Timeout: 2 * time.Minute, OutputLimit: 4 << 20,
	})
	if err != nil {
		return false, err
	}
	return len(bytes.TrimSpace(out)) == 0, nil
}

func listPackage(root, goBin string, tags []string, goos, goarch string, env []string, runner CommandRunner) (PackageList, error) {
	args := []string{"list", "-json"}
	if len(tags) != 0 {
		args = append(args, "-tags", strings.Join(tags, ","))
	}
	args = append(args, ".")
	out, err := runChecked(context.Background(), runner, CommandSpec{
		Path: goBin, Args: args, Dir: root, Env: append([]string(nil), env...),
		Timeout: 2 * time.Minute, OutputLimit: 4 << 20,
	})
	if err != nil {
		return PackageList{}, fmt.Errorf("go list package metadata: %w", err)
	}
	var pkg PackageList
	dec := json.NewDecoder(bytes.NewReader(out))
	if err := dec.Decode(&pkg); err != nil {
		return PackageList{}, fmt.Errorf("decode go list package: %w", err)
	}
	var extra any
	if err := dec.Decode(&extra); err != io.EOF {
		return PackageList{}, errors.New("go list emitted more than one package record")
	}
	return pkg, nil
}

func listExports(root, goBin string, tags []string, goos, goarch string, env []string, runner CommandRunner) (map[string]string, error) {
	args := []string{"list", "-deps", "-export", "-json"}
	if len(tags) != 0 {
		args = append(args, "-tags", strings.Join(tags, ","))
	}
	args = append(args, ".")
	out, err := runChecked(context.Background(), runner, CommandSpec{
		Path: goBin, Args: args, Dir: root, Env: append([]string(nil), env...),
		Timeout: 2 * time.Minute, OutputLimit: 4 << 20,
	})
	if err != nil {
		return nil, fmt.Errorf("go list export metadata: %w", err)
	}
	dec := json.NewDecoder(bytes.NewReader(out))
	exports := map[string]string{}
	for {
		var pkg struct {
			ImportPath string `json:"ImportPath"`
			Export     string `json:"Export"`
		}
		if err := dec.Decode(&pkg); err == io.EOF {
			break
		} else if err != nil {
			return nil, fmt.Errorf("decode go list exports: %w", err)
		}
		if pkg.ImportPath != "" && pkg.Export != "" {
			exports[pkg.ImportPath] = pkg.Export
		}
	}
	return exports, nil
}

func runtimeVersion(goBin, goos, goarch string, env []string, runner CommandRunner) (string, error) {
	commandEnv := append([]string(nil), env...)
	commandEnv = withEnv(commandEnv, map[string]string{"GOOS": goos, "GOARCH": goarch})
	out, err := runChecked(context.Background(), runner, CommandSpec{
		Path: goBin, Args: []string{"version"}, Dir: filepath.Dir(goBin),
		Env: commandEnv, Timeout: 2 * time.Minute, OutputLimit: 4 << 20,
	})
	if err != nil {
		return "", err
	}
	return strings.TrimSpace(string(out)), nil
}

func withEnv(base []string, updates map[string]string) []string {
	values := make(map[string]string, len(base)+len(updates))
	for _, entry := range base {
		parts := strings.SplitN(entry, "=", 2)
		if len(parts) == 2 {
			values[parts[0]] = parts[1]
		}
	}
	for key, value := range updates {
		values[key] = value
	}
	keys := make([]string, 0, len(values))
	for key := range values {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	out := make([]string, 0, len(keys))
	for _, key := range keys {
		out = append(out, key+"="+values[key])
	}
	return out
}

func AnalyzeSource(name string, src []byte) FileInventory {
	fs := token.NewFileSet()
	parsed, err := parser.ParseFile(fs, name, src, parser.ParseComments|parser.AllErrors)
	if err != nil {
		return FileInventory{Name: name, ParseError: err.Error()}
	}
	return AnalyzeParsedSource(name, src, fs, parsed, nil)
}

// AnalyzeParsedSource inventories the exact AST and FileSet that the package
// type checker saw. Passing nil info is a syntax-only provisional analysis.
func AnalyzeParsedSource(name string, src []byte, fs *token.FileSet, parsed *ast.File, info *types.Info) FileInventory {
	f := FileInventory{Name: name, TypeAware: info != nil}
	sum := sha256.Sum256(src)
	f.SHA256 = hex.EncodeToString(sum[:])
	if fs == nil || parsed == nil {
		f.ParseError = "missing parsed syntax or FileSet"
		return f
	}
	lineRoles := map[int]map[string]bool{}
	addLine := func(pos token.Pos, role string) {
		if !pos.IsValid() {
			return
		}
		line := fs.Position(pos).Line
		if lineRoles[line] == nil {
			lineRoles[line] = map[string]bool{}
		}
		lineRoles[line][role] = true
	}
	parents := parentMap(parsed)
	// Package-level initialized variables have the same runtime declaration
	// obligations as local var declarations. Keep their declaration ID at the
	// GenDecl start and add one package-var-init role at each ValueSpec start;
	// package zero-init specs retain their distinct storage role below.
	for _, declaration := range parsed.Decls {
		gen, ok := declaration.(*ast.GenDecl)
		if !ok || gen.Tok != token.VAR {
			continue
		}
		addLine(gen.Pos(), "var-decl")
		for _, rawSpec := range gen.Specs {
			spec, ok := rawSpec.(*ast.ValueSpec)
			if !ok || len(spec.Values) == 0 {
				continue
			}
			addLine(spec.Pos(), "package-var-init")
		}
	}
	for node, parent := range parents {
		if role, ok := statementRole(node); ok {
			addLine(node.Pos(), role)
		}
		if spec, ok := node.(*ast.ValueSpec); ok && len(spec.Values) == 0 {
			if decl, ok := parent.(*ast.GenDecl); ok && decl.Tok == token.VAR {
				addLine(spec.Pos(), "package-var-zero-init")
			}
		}
		if role, ok := expressionRole(node, parent, parents, info); ok {
			pos := node.Pos()
			if selector, isSelector := node.(*ast.SelectorExpr); isSelector && isPackageSelector(selector, info) {
				pos = selector.Sel.Pos()
			}
			if call, isCall := node.(*ast.CallExpr); isCall {
				if selector, isSelector := call.Fun.(*ast.SelectorExpr); isSelector && isPackageSelector(selector, info) {
					pos = selector.Sel.Pos()
				}
			}
			addLine(pos, role)
		} else if _, isExpr := node.(ast.Expr); isExpr && !compileTimeOnly(node, parent, parents) && !typedTypeExpression(node, info) && !excludedIdentRole(node, parent, parents, info) && !transparentExpression(node) {
			f.UnmappedNodes = append(f.UnmappedNodes, fmt.Sprintf("expression %T at byte %d", node, fs.Position(node.Pos()).Offset))
		} else if stmt, isStmt := node.(ast.Stmt); isStmt && !knownNonEntryStatement(stmt) {
			f.UnmappedNodes = append(f.UnmappedNodes, fmt.Sprintf("statement %T at byte %d", node, fs.Position(node.Pos()).Offset))
		}
		if selector, ok := node.(*ast.SelectorExpr); ok && !typedTypeExpression(selector, info) && fs.Position(selector.Sel.Pos()).Line != fs.Position(selector.X.Pos()).Line {
			role := "selector-field-provisional"
			if info != nil {
				role = "selector-field-access"
			}
			addLine(selector.Sel.Pos(), role)
		}
	}
	sort.Strings(f.UnmappedNodes)
	for line, roles := range lineRoles {
		ordered := make([]string, 0, len(roles))
		for role := range roles {
			ordered = append(ordered, role)
		}
		sort.Strings(ordered)
		f.Lines = append(f.Lines, LineID{File: name, Line: line, Role: strings.Join(ordered, "+")})
	}
	sort.Slice(f.Lines, func(i, j int) bool { return f.Lines[i].Line < f.Lines[j].Line })
	f.Branches = branchInventory(name, fs, parsed, parents)
	return f
}

func excludedIdentRole(node, parent ast.Node, parents map[ast.Node]ast.Node, info *types.Info) bool {
	if kv, ok := node.(*ast.KeyValueExpr); ok && structLiteralKey(kv.Key, parents, info) {
		return true
	}
	id, ok := node.(*ast.Ident)
	if !ok {
		if kv, isKeyValue := parent.(*ast.KeyValueExpr); isKeyValue && kv.Key == node {
			return structLiteralKey(node, parents, info) // maps and unsupported literal kinds remain visible
		}
		return false
	}
	if kv, isKey := parent.(*ast.KeyValueExpr); isKey && kv.Key == id {
		return structLiteralKey(id, parents, info)
	}
	if idUsedAsSelectorName(parent, id) || declarationIdentifier(parent, id) || isAssignmentTarget(id, parents) {
		return true
	}
	if info == nil {
		return idUsedAsType(parent, id)
	}
	if obj := info.Defs[id]; obj != nil {
		return true
	}
	if obj := info.Uses[id]; obj != nil {
		if _, ok := obj.(*types.PkgName); ok {
			return true
		}
		if _, ok := obj.(*types.TypeName); ok {
			if call, isCallFun := parent.(*ast.CallExpr); isCallFun && call.Fun == id {
				return false // type conversion is executable at the call site
			}
			return true
		}
	}
	return false
}

func transparentExpression(node ast.Node) bool {
	_, ok := node.(*ast.ParenExpr)
	return ok
}

func knownNonEntryStatement(stmt ast.Stmt) bool {
	switch stmt.(type) {
	case *ast.BlockStmt, *ast.EmptyStmt, *ast.CaseClause:
		return true
	case *ast.DeclStmt:
		return true // declarations are either excluded or have their initializer expressions inventoried
	}
	_, ok := statementRole(stmt)
	return ok
}

func statementRole(n ast.Node) (string, bool) {
	switch x := n.(type) {
	case *ast.AssignStmt:
		return "assign", true
	case *ast.ExprStmt:
		return "expr-stmt", true
	case *ast.ReturnStmt:
		return "return", true
	case *ast.IncDecStmt:
		return "incdec", true
	case *ast.IfStmt:
		return "if", true
	case *ast.ForStmt:
		return "for", true
	case *ast.RangeStmt:
		return "range", true
	case *ast.SwitchStmt:
		return "switch", true
	case *ast.BranchStmt:
		if x.Tok == token.BREAK || x.Tok == token.CONTINUE {
			return "branch-" + strings.ToLower(x.Tok.String()), true
		}
		return "unsupported-branch-" + strings.ToLower(x.Tok.String()), true
	case *ast.DeclStmt:
		if gd, ok := x.Decl.(*ast.GenDecl); ok && gd.Tok == token.VAR {
			return "var-decl", true
		}
	}
	return "", false
}

func expressionRole(n ast.Node, parent ast.Node, parents map[ast.Node]ast.Node, info *types.Info) (string, bool) {
	if compileTimeOnly(n, parent, parents) || typedTypeExpression(n, info) {
		return "", false
	}
	switch x := n.(type) {
	case *ast.BasicLit:
		return "literal", true
	case *ast.Ident:
		if excludedIdentRole(x, parent, parents, info) {
			return "", false
		}
		if info == nil {
			return "ident-read-provisional", true
		}
		return "typed-ident-runtime-use", true
	case *ast.CallExpr:
		return "call-or-conversion-provisional", true
	case *ast.BinaryExpr:
		return "binary-expr", true
	case *ast.UnaryExpr:
		return "unary-expr", true
	case *ast.SelectorExpr:
		if isPackageSelector(x, info) {
			return "package-selector-use", true
		}
		if isAssignmentTarget(x, parents) {
			return "lvalue-selector", true
		}
		return "selector-access", true
	case *ast.IndexExpr:
		if isAssignmentTarget(x, parents) {
			return "lvalue-index", true
		}
		return "index-expr", true
	case *ast.IndexListExpr:
		return "generic-index-provisional", true
	case *ast.SliceExpr:
		return "slice-expr", true
	case *ast.StarExpr:
		if isAssignmentTarget(x, parents) {
			return "lvalue-deref", true
		}
		return "deref-or-type-provisional", true
	case *ast.CompositeLit:
		return "composite-literal", true
	case *ast.KeyValueExpr:
		if structLiteralKey(x.Key, parents, info) {
			return "", false
		}
		if !mapLiteralKey(x.Key, parents, info) {
			return "", false // unknown keyed-literal roles are reported as unmapped
		}
		return "key-value-expr", true
	case *ast.FuncLit:
		return "func-literal-creation", true
	case *ast.ParenExpr:
		return "", false // transparent syntax; child nodes own executable lines
	case *ast.TypeAssertExpr:
		return "type-assert-provisional", true
	}
	return "", false
}

func typedTypeExpression(node ast.Node, info *types.Info) bool {
	if info == nil {
		return false
	}
	expr, ok := node.(ast.Expr)
	if !ok {
		return false
	}
	tv, ok := info.Types[expr]
	return ok && tv.IsType()
}

func idUsedAsSelectorName(parent ast.Node, id *ast.Ident) bool {
	x, ok := parent.(*ast.SelectorExpr)
	return ok && x.Sel == id
}

func idUsedAsType(parent ast.Node, id *ast.Ident) bool {
	switch p := parent.(type) {
	case *ast.ArrayType:
		return p.Len == id || p.Elt == id
	case *ast.StarExpr:
		return p.X == id
	case *ast.FuncType:
		return true
	}
	return false
}

func declarationIdentifier(parent ast.Node, id *ast.Ident) bool {
	switch p := parent.(type) {
	case *ast.File:
		return p.Name == id
	case *ast.FuncDecl:
		return p.Name == id
	case *ast.TypeSpec:
		return p.Name == id
	case *ast.ValueSpec:
		for _, name := range p.Names {
			if name == id {
				return true
			}
		}
	case *ast.Field:
		for _, name := range p.Names {
			if name == id {
				return true
			}
		}
	case *ast.ImportSpec:
		return p.Name == id
	}
	return false
}

func isPackageSelector(selector *ast.SelectorExpr, info *types.Info) bool {
	if info == nil {
		return false
	}
	base, ok := selector.X.(*ast.Ident)
	if !ok {
		return false
	}
	_, isPackage := info.Uses[base].(*types.PkgName)
	return isPackage
}

func literalForKey(key ast.Node, parents map[ast.Node]ast.Node) *ast.CompositeLit {
	for parent := parents[key]; parent != nil; parent = parents[parent] {
		if literal, ok := parent.(*ast.CompositeLit); ok {
			return literal
		}
		if _, ok := parent.(*ast.FuncLit); ok {
			return nil
		}
	}
	return nil
}

func structLiteralKey(key ast.Node, parents map[ast.Node]ast.Node, info *types.Info) bool {
	if info == nil {
		return false
	}
	literal := literalForKey(key, parents)
	if literal == nil {
		return false
	}
	tv, ok := info.Types[literal]
	if !ok || tv.Type == nil {
		return false
	}
	_, isStruct := types.Unalias(tv.Type).Underlying().(*types.Struct)
	return isStruct
}

func mapLiteralKey(key ast.Node, parents map[ast.Node]ast.Node, info *types.Info) bool {
	if info == nil {
		return false
	}
	literal := literalForKey(key, parents)
	if literal == nil {
		return false
	}
	tv, ok := info.Types[literal]
	if !ok || tv.Type == nil {
		return false
	}
	_, isMap := types.Unalias(tv.Type).Underlying().(*types.Map)
	return isMap
}

func isAssignmentTarget(expr ast.Expr, parents map[ast.Node]ast.Node) bool {
	node := ast.Node(expr)
	for {
		parent := parents[node]
		if paren, ok := parent.(*ast.ParenExpr); ok && paren.X == node {
			node = paren
			continue
		}
		switch p := parent.(type) {
		case *ast.AssignStmt:
			for _, lhs := range p.Lhs {
				if lhs == node {
					return true
				}
			}
		case *ast.IncDecStmt:
			return p.X == node
		case *ast.RangeStmt:
			return p.Key == node || p.Value == node
		}
		return false
	}
}

func isAssignmentIdentifier(id *ast.Ident, parent ast.Node) bool {
	switch p := parent.(type) {
	case *ast.AssignStmt:
		for _, lhs := range p.Lhs {
			if lhs == id {
				return true
			}
		}
	case *ast.IncDecStmt:
		return p.X == id
	case *ast.RangeStmt:
		return p.Key == id || p.Value == id
	}
	return false
}

func compileTimeOnly(node, parent ast.Node, parents map[ast.Node]ast.Node) bool {
	switch node.(type) {
	case *ast.ArrayType, *ast.FuncType, *ast.MapType, *ast.StructType, *ast.InterfaceType, *ast.ChanType:
		return true
	}
	if imp, ok := parent.(*ast.ImportSpec); ok && imp.Path == node {
		return true
	}
	if field, ok := parent.(*ast.Field); ok {
		if field.Tag == node || nodeWithin(node, field.Type) {
			return true
		}
	}
	if array, ok := parent.(*ast.ArrayType); ok && nodeWithin(node, array.Len) {
		return true
	}
	for ancestor := parents[node]; ancestor != nil; ancestor = parents[ancestor] {
		if field, ok := ancestor.(*ast.Field); ok && (field.Tag == node || nodeWithin(node, field.Type)) {
			return true
		}
		if array, ok := ancestor.(*ast.ArrayType); ok && nodeWithin(node, array.Len) {
			return true
		}
		if decl, ok := ancestor.(*ast.GenDecl); ok && (decl.Tok == token.CONST || decl.Tok == token.TYPE) {
			return true
		}
		if _, ok := ancestor.(*ast.FuncType); ok {
			// Signature parameter/result types are declarations, not runtime entries.
			return true
		}
		if _, ok := ancestor.(*ast.BlockStmt); ok {
			break
		}
	}
	return false
}

func nodeWithin(node, container ast.Node) bool {
	return node != nil && container != nil && node.Pos() >= container.Pos() && node.End() <= container.End()
}

func parentMap(root ast.Node) map[ast.Node]ast.Node {
	parents := make(map[ast.Node]ast.Node)
	var stack []ast.Node
	ast.Inspect(root, func(n ast.Node) bool {
		if n == nil {
			if len(stack) > 0 {
				stack = stack[:len(stack)-1]
			}
			return false
		}
		if len(stack) > 0 {
			parents[n] = stack[len(stack)-1]
		}
		stack = append(stack, n)
		return true
	})
	return parents
}

func branchInventory(name string, fs *token.FileSet, file *ast.File, parents map[ast.Node]ast.Node) []BranchID {
	var out []BranchID
	seen := map[string]bool{}
	add := func(pos token.Pos, kind, edge string) {
		if !pos.IsValid() {
			return
		}
		position := fs.Position(pos)
		id := fmt.Sprintf("%d:%s:%s", position.Offset, kind, edge)
		if seen[id] {
			return
		}
		seen[id] = true
		out = append(out, BranchID{File: name, Line: position.Line, Start: position.Offset, Kind: kind, Edge: edge})
	}
	handled := map[ast.Expr]bool{}
	var valueExpr func(ast.Expr)
	var controlExpr func(ast.Expr, string)
	controlExpr = func(expr ast.Expr, kind string) {
		if expr == nil {
			return
		}
		if handled[expr] {
			return
		}
		handled[expr] = true
		switch x := expr.(type) {
		case *ast.ParenExpr:
			controlExpr(x.X, kind)
		case *ast.UnaryExpr:
			if x.Op == token.NOT {
				controlExpr(x.X, kind)
			} else {
				add(x.Pos(), kind, "true")
				add(x.Pos(), kind, "false")
				valueExpr(x.X)
			}
		case *ast.BinaryExpr:
			if x.Op == token.LAND || x.Op == token.LOR {
				controlExpr(x.X, "short-circuit-"+x.Op.String())
				controlExpr(x.Y, kind)
			} else {
				add(x.Pos(), kind, "true")
				add(x.Pos(), kind, "false")
				valueExpr(x.X)
				valueExpr(x.Y)
			}
		default:
			add(expr.Pos(), kind, "true")
			add(expr.Pos(), kind, "false")
			walkExprChildren(expr, valueExpr)
		}
	}
	valueExpr = func(expr ast.Expr) {
		if expr == nil || handled[expr] {
			return
		}
		if _, isLiteral := expr.(*ast.FuncLit); isLiteral {
			return // body decisions are found by the package-level AST walk
		}
		if binary, ok := expr.(*ast.BinaryExpr); ok && (binary.Op == token.LAND || binary.Op == token.LOR) {
			handled[expr] = true
			controlExpr(binary.X, "short-circuit-"+binary.Op.String())
			valueExpr(binary.Y)
			return
		}
		walkExprChildren(expr, valueExpr)
	}
	// Dedicated control decisions.
	ast.Inspect(file, func(n ast.Node) bool {
		switch x := n.(type) {
		case *ast.LabeledStmt:
			add(x.Label.Pos(), "unsupported", "label")
		case *ast.BranchStmt:
			if x.Tok == token.GOTO || x.Tok == token.FALLTHROUGH {
				add(x.Pos(), "unsupported", strings.ToLower(x.Tok.String()))
			} else if (x.Tok == token.BREAK || x.Tok == token.CONTINUE) && nearestLoopIsRange(x, parents) {
				add(x.Pos(), "unsupported", "range-targeted-"+strings.ToLower(x.Tok.String()))
			}
		case *ast.IfStmt:
			controlExpr(x.Cond, "if")
		case *ast.ForStmt:
			if x.Cond != nil {
				controlExpr(x.Cond, "for")
			}
		case *ast.RangeStmt:
			add(x.For, "range-guard", "true-body")
			add(x.For, "range-guard", "false-exhausted")
		case *ast.SwitchStmt:
			if x.Tag != nil {
				valueExpr(x.Tag)
			}
			var cases []*ast.CaseClause
			for _, stmt := range x.Body.List {
				clause, ok := stmt.(*ast.CaseClause)
				if ok {
					cases = append(cases, clause)
				}
			}
			for _, clause := range cases {
				for _, expr := range clause.List {
					if x.Tag == nil {
						controlExpr(expr, "switch-bool-case")
					} else {
						add(expr.Pos(), "switch-equality", "true-dispatch")
						add(expr.Pos(), "switch-equality", "false-next-comparison-or-no-match")
						valueExpr(expr)
					}
				}
			}
		case *ast.TypeSwitchStmt:
			add(x.Pos(), "unsupported", "type-switch")
		case *ast.SelectStmt:
			add(x.Pos(), "unsupported", "select")
		}
		return true
	})
	// Short-circuit expressions in value contexts, excluding expressions already
	// visited as control conditions or case comparisons.
	var roots []ast.Expr
	ast.Inspect(file, func(n ast.Node) bool {
		binary, ok := n.(*ast.BinaryExpr)
		if !ok || (binary.Op != token.LAND && binary.Op != token.LOR) || handled[binary] || insideConstDecl(binary, parents) {
			return true
		}
		if parent, ok := parents[binary].(*ast.BinaryExpr); ok && (parent.Op == token.LAND || parent.Op == token.LOR) {
			return true
		}
		roots = append(roots, binary)
		return true
	})
	for _, root := range roots {
		valueExpr(root)
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].Start != out[j].Start {
			return out[i].Start < out[j].Start
		}
		if out[i].Kind != out[j].Kind {
			return out[i].Kind < out[j].Kind
		}
		return out[i].Edge < out[j].Edge
	})
	return out
}

func nearestLoopIsRange(node ast.Node, parents map[ast.Node]ast.Node) bool {
	for parent := parents[node]; parent != nil; parent = parents[parent] {
		switch parent.(type) {
		case *ast.RangeStmt:
			return true
		case *ast.ForStmt, *ast.FuncDecl, *ast.FuncLit:
			return false
		}
	}
	return false
}

func insideConstDecl(node ast.Node, parents map[ast.Node]ast.Node) bool {
	for parent := parents[node]; parent != nil; parent = parents[parent] {
		if decl, ok := parent.(*ast.GenDecl); ok {
			return decl.Tok == token.CONST
		}
	}
	return false
}

func walkExprChildren(expr ast.Expr, visit func(ast.Expr)) {
	ast.Inspect(expr, func(n ast.Node) bool {
		if n == nil || n == expr {
			return true
		}
		if literal, ok := n.(*ast.FuncLit); ok {
			visit(literal)
			return false // a literal's body has its own function-scope CFG walk
		}
		if child, ok := n.(ast.Expr); ok {
			// Visit each expression child through the callback and don't descend
			// here; the callback owns its subtree.
			visit(child)
			return false
		}
		return true
	})
}

func ValidateRatio(covered, eligible int64) error {
	if covered < 0 || eligible < 0 {
		return errors.New("coverage counts must be nonnegative")
	}
	if eligible == 0 {
		return errors.New("zero coverage denominator is unmeasured")
	}
	if covered > eligible {
		return errors.New("covered count exceeds eligible count")
	}
	left := new(big.Int).Mul(big.NewInt(covered), big.NewInt(100))
	right := new(big.Int).Mul(big.NewInt(eligible), big.NewInt(95))
	if left.Cmp(right) < 0 {
		return errors.New("coverage below 95 percent")
	}
	return nil
}

// ValidateMetrics enforces the release gate independently for line and branch
// coverage. Passing one metric cannot compensate for failing the other.
func ValidateMetrics(counts MetricCounts) error {
	if err := ValidateRatio(counts.LinesCovered, counts.LinesEligible); err != nil {
		return fmt.Errorf("line metric: %w", err)
	}
	if err := ValidateRatio(counts.BranchesCovered, counts.BranchesEligible); err != nil {
		return fmt.Errorf("branch metric: %w", err)
	}
	return nil
}

// ParseCountJSON accepts only a base-10 JSON integer token that fits int64.
// It deliberately rejects strings, decimals, exponents, null, and overflow.
func ParseCountJSON(raw json.RawMessage) (int64, error) {
	text := strings.TrimSpace(string(raw))
	if text == "" {
		return 0, errors.New("missing count")
	}
	digits := text
	if strings.HasPrefix(digits, "-") {
		digits = digits[1:]
	}
	if digits == "" || (len(digits) > 1 && digits[0] == '0') {
		return 0, errors.New("count is not a canonical JSON integer token")
	}
	for _, r := range digits {
		if r < '0' || r > '9' {
			return 0, errors.New("count is not a JSON integer token")
		}
	}
	value, err := strconv.ParseInt(text, 10, 64)
	if err != nil {
		return 0, fmt.Errorf("count must be an int64 JSON integer: %w", err)
	}
	return value, nil
}

func ValidateIDs(expected, observed []string, expectedSource, reportedSource string, complete bool) error {
	if !complete {
		return errors.New("instrumentation incomplete")
	}
	if expectedSource == "" || expectedSource != reportedSource {
		return errors.New("source identity mismatch")
	}
	want := make(map[string]bool, len(expected))
	for _, id := range expected {
		if id == "" || want[id] {
			return errors.New("empty or duplicate expected ID")
		}
		want[id] = true
	}
	seen := make(map[string]bool, len(observed))
	for _, id := range observed {
		if !want[id] {
			return fmt.Errorf("extra or unknown ID %q", id)
		}
		if seen[id] {
			return fmt.Errorf("duplicate observed ID %q", id)
		}
		seen[id] = true
	}
	for id := range want {
		if !seen[id] {
			return fmt.Errorf("missing expected ID %q", id)
		}
	}
	return nil
}

func sameJSON(a, b any) bool {
	left, _ := json.Marshal(a)
	right, _ := json.Marshal(b)
	return bytes.Equal(left, right)
}
