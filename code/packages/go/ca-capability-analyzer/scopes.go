package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"go/ast"
	"go/build"
	"go/parser"
	"go/token"
	"go/types"
	"io"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"sort"
	"strconv"
	"strings"
	"unicode/utf8"

	"github.com/adhithyan15/coding-adventures/code/packages/go/ca-capability-analyzer/internal/modidentity"
)

const testManifestName = "required_test_capabilities.json"
const maxAdmittedSourceFiles = 4096
const maxSourceDirectoryEntries = 8192

func hasWindowsReparsePoint(info os.FileInfo) bool {
	if info == nil {
		return false
	}
	system := reflect.ValueOf(info.Sys())
	if !system.IsValid() {
		return false
	}
	if system.Kind() == reflect.Pointer {
		if system.IsNil() {
			return false
		}
		system = system.Elem()
	}
	if system.Kind() != reflect.Struct {
		return false
	}
	field := system.FieldByName("FileAttributes")
	return field.IsValid() && field.CanUint() && field.Uint()&0x400 != 0
}

// ScopedAnalysisResult keeps production and test findings under independent
// declarations. AnalyzeDir remains a compatibility projection of both scopes.
type ScopedAnalysisResult struct {
	Dir        string
	Production AnalysisResult
	Tests      AnalysisResult
}

func (r *ScopedAnalysisResult) Passed() bool {
	return r != nil && r.Production.Passed() && r.Tests.Passed()
}

type sourceScope struct {
	name                             string
	files                            map[string]*ast.File
	paths                            map[string]string
	snapshots                        map[string][]byte
	manifestData                     []byte
	manifestPresent                  bool
	manifestErr                      error
	fset                             *token.FileSet
	parseErrs                        []string
	module                           string
	analysisErrors                   []string
	typedContexts                    []netTypedContext
	extraDetections                  []DetectedCapability
	helperUseInventory               []helperUseInventoryRecord
	helperUseInventoryReady          bool
	helperUseInventoryComplete       bool
	helperTestSourceIncomplete       bool
	helperProductionSourceIncomplete bool
	helperOwnerLedger                *helperOwnerLedger
	helperCheckerContext             string
}

func AnalyzeScopes(dir string) (*ScopedAnalysisResult, error) {
	return analyzeScopes(dir, nil)
}

// AnalyzeScopesWithTypeExports analyzes network operations using a validated
// offline standard-library export bundle. The caller owns bundle provenance;
// the SDK build gate creates the bundle privately for each invocation.
func AnalyzeScopesWithTypeExports(dir, bundleDir string) (*ScopedAnalysisResult, error) {
	if bundleDir == "" {
		return nil, fmt.Errorf("type export bundle path is empty")
	}
	bundle, err := loadTypeExportBundle(bundleDir)
	if err != nil {
		return nil, err
	}
	return analyzeScopes(dir, bundle)
}

func analyzeScopes(dir string, bundle *typeExportBundle) (*ScopedAnalysisResult, error) {
	absDir, err := filepath.Abs(dir)
	if err != nil {
		return nil, err
	}
	if err := rejectSymlinkComponents(absDir); err != nil {
		return nil, err
	}
	rootInfo, err := os.Lstat(absDir)
	if err != nil {
		return nil, err
	}
	if !rootInfo.IsDir() || rootInfo.Mode()&os.ModeSymlink != 0 || hasWindowsReparsePoint(rootInfo) {
		return nil, fmt.Errorf("package path is not a regular directory")
	}
	identity, module, moduleBytes, err := packageIdentitySnapshot(absDir)
	if err != nil {
		return nil, err
	}
	buildContext := build.Default
	buildContext.GOOS, buildContext.GOARCH = runtime.GOOS, runtime.GOARCH
	buildContext.Compiler = "gc"
	buildContext.CgoEnabled = false
	if bundle != nil {
		buildContext.BuildTags = append([]string(nil), bundle.Manifest.Context.BuildTags...)
		buildContext.GOOS = bundle.Manifest.Context.GOOS
		buildContext.GOARCH = bundle.Manifest.Context.GOARCH
		buildContext.ToolTags = toolTagsForExportContext(bundle.Manifest.Context)
	}
	prod, tests, err := readSourceScopes(absDir, module, buildContext)
	if err != nil {
		return nil, err
	}
	prod.manifestData, prod.manifestPresent, prod.manifestErr = readScopeManifestSnapshot(absDir, "required_capabilities.json")
	tests.manifestData, tests.manifestPresent, tests.manifestErr = readScopeManifestSnapshot(absDir, testManifestName)
	if contextErr := analyzerBuildContextError(); contextErr != "" {
		prod.parseErrs = append(prod.parseErrs, contextErr)
		tests.parseErrs = append(tests.parseErrs, contextErr)
	}
	packageHasNetImports := hasNetImport(prod.files) || hasNetImport(tests.files)
	result := &ScopedAnalysisResult{Dir: absDir}
	var prodInfo, testInfo map[string]*types.Info
	var prodTypeErrors, testTypeErrors []string
	var typedContexts []netTypedContext
	if bundle != nil {
		if err := validateBundleForPackage(bundle, absDir, identity, module, moduleBytes, prod, tests); err != nil {
			prodTypeErrors = append(prodTypeErrors, err.Error())
			testTypeErrors = append(testTypeErrors, err.Error())
		} else {
			prodInfo, testInfo, prodTypeErrors, testTypeErrors, typedContexts = typeCheckNetScopes(prod, tests, bundle, module)
		}
	}
	prod.typedContexts, tests.typedContexts = typedContexts, typedContexts
	ownerLimits := defaultHelperOwnerLimits()
	prod.helperOwnerLedger = newHelperOwnerLedger("production", ownerLimits)
	tests.helperOwnerLedger = newHelperOwnerLedger("tests", ownerLimits)
	if bundle != nil && len(typedContexts) != 0 {
		findings, errors := crossScopeHelperUses(prod, tests, typedContexts)
		tests.extraDetections = append(tests.extraDetections, findings...)
		for _, message := range errors {
			prod.analysisErrors = append(prod.analysisErrors, message)
			// crossScopeHelperUses returns only shared intake/metadata errors.
			// Structured owner-budget refusals stay on the production ledger and
			// are routed by the production coordinator below.
			tests.analysisErrors = append(tests.analysisErrors, message)
		}
	}
	result.Production = analyzeSourceScope(absDir, identity, "production", prod, bundle, prodInfo, prodTypeErrors, packageHasNetImports)
	result.Tests = analyzeSourceScope(absDir, identity, "tests", tests, bundle, testInfo, testTypeErrors, packageHasNetImports)
	return result, nil
}

func toolTagsForExportContext(context exportBuildContext) []string {
	tags := make([]string, 0, len(build.Default.ToolTags)+1)
	for _, tag := range build.Default.ToolTags {
		if !strings.HasPrefix(tag, context.GOARCH+".") {
			tags = append(tags, tag)
		}
	}
	tags = append(tags, context.GOARCH+"."+context.ArchFeature)
	sort.Strings(tags)
	return tags
}

func analyzerBuildContextError() string {
	if build.Default.GOOS != runtime.GOOS || build.Default.GOARCH != runtime.GOARCH {
		return "ambient Go build context differs from analyzer runtime platform"
	}
	if os.Getenv("GOEXPERIMENT") != "" {
		return "ambient GOEXPERIMENT differs from the validated default context"
	}
	if value := os.Getenv("GOOS"); value != "" && value != runtime.GOOS {
		return "ambient GOOS differs from analyzer runtime platform"
	}
	if value := os.Getenv("GOARCH"); value != "" && value != runtime.GOARCH {
		return "ambient GOARCH differs from analyzer runtime platform"
	}
	for _, pair := range analyzerArchitectureFeatureEnv(runtime.GOARCH, defaultArchFeature(runtime.GOARCH)) {
		key, value, _ := strings.Cut(pair, "=")
		if actual := os.Getenv(key); actual != "" && actual != value {
			return "ambient " + key + " differs from analyzer default architecture context"
		}
	}
	for _, tag := range build.Default.ToolTags {
		if strings.HasPrefix(tag, runtime.GOARCH+".") && tag != runtime.GOARCH+"."+defaultArchFeature(runtime.GOARCH) {
			return "ambient architecture tool tags differ from analyzer default context"
		}
	}
	return ""
}

func analyzerArchitectureFeatureEnv(arch, feature string) []string {
	switch arch {
	case "amd64":
		return []string{"GOAMD64=" + feature}
	case "arm64":
		return []string{"GOARM64=" + feature}
	case "arm":
		return []string{"GOARM=" + feature}
	case "386":
		return []string{"GO386=" + feature}
	case "mips", "mipsle":
		return []string{"GOMIPS=" + feature}
	case "mips64", "mips64le":
		return []string{"GOMIPS64=" + feature}
	default:
		return nil
	}
}

func readSourceScopes(dir, module string, context build.Context) (*sourceScope, *sourceScope, error) {
	fset := token.NewFileSet()
	production := &sourceScope{name: "production", files: map[string]*ast.File{}, paths: map[string]string{}, snapshots: map[string][]byte{}, fset: fset, module: module}
	tests := &sourceScope{name: "tests", files: map[string]*ast.File{}, paths: map[string]string{}, snapshots: map[string][]byte{}, fset: fset, module: module}
	directory, err := os.Open(dir)
	if err != nil {
		return nil, nil, err
	}
	defer directory.Close()
	entries, err := directory.ReadDir(maxSourceDirectoryEntries + 1)
	if err != nil && err != io.EOF {
		return nil, nil, err
	}
	if len(entries) > maxSourceDirectoryEntries {
		return nil, nil, fmt.Errorf("package directory exceeds source inventory limit")
	}
	sort.Slice(entries, func(i, j int) bool { return entries[i].Name() < entries[j].Name() })
	var sourceBytes int64
	admittedFiles := 0
	for _, entry := range entries {
		name := entry.Name()
		if !strings.HasSuffix(name, ".go") {
			continue
		}
		path := filepath.Join(dir, name)
		info, err := os.Lstat(path)
		if err != nil {
			return nil, nil, err
		}
		if !info.Mode().IsRegular() || info.Mode()&os.ModeSymlink != 0 || hasWindowsReparsePoint(info) {
			owner := production
			if strings.HasSuffix(name, "_test.go") {
				owner = tests
			}
			recordSourceParseError(owner, name, fmt.Sprintf("%s: source is not a regular file", name))
			continue
		}
		if info.Size() < 0 || info.Size() > maxTypeExportFileBytes {
			owner := production
			if strings.HasSuffix(name, "_test.go") {
				owner = tests
			}
			recordSourceParseError(owner, name, fmt.Sprintf("%s: source exceeds byte limit", name))
			continue
		}
		remaining := maxTypeExportTotalBytes - sourceBytes
		if info.Size() > remaining {
			return nil, nil, fmt.Errorf("package exceeds admitted Go source byte limit")
		}
		fileLimit := int64(maxTypeExportFileBytes)
		if remaining < fileLimit {
			fileLimit = remaining
		}
		source, err := readStableRegularFile(path, fileLimit)
		if err != nil {
			owner := production
			if strings.HasSuffix(name, "_test.go") {
				owner = tests
			}
			recordSourceParseError(owner, name, fmt.Sprintf("%s: %v", name, err))
			continue
		}
		if int64(len(source)) > remaining {
			return nil, nil, fmt.Errorf("package exceeds admitted Go source byte limit")
		}
		sourceBytes += int64(len(source))
		// MatchFile reads source to evaluate build tags. Give it the same bounded
		// stable snapshot that the parser will consume, not a second path read.
		snapshotContext := context
		snapshotContext.OpenFile = func(requested string) (io.ReadCloser, error) {
			if filepath.Clean(requested) != filepath.Clean(path) {
				return nil, fmt.Errorf("build matcher requested unexpected source path")
			}
			return io.NopCloser(bytes.NewReader(source)), nil
		}
		matched, err := snapshotContext.MatchFile(dir, name)
		if err != nil {
			owner := production
			if strings.HasSuffix(name, "_test.go") {
				owner = tests
			}
			recordSourceParseError(owner, name, fmt.Sprintf("%s: build context: %v", name, err))
			continue
		}
		if !matched {
			continue
		}
		admittedFiles++
		if admittedFiles > maxAdmittedSourceFiles {
			return nil, nil, fmt.Errorf("package exceeds admitted Go source file limit")
		}
		owner := production
		if strings.HasSuffix(name, "_test.go") {
			owner = tests
		}
		f, err := parser.ParseFile(owner.fset, path, source, parser.ParseComments|parser.AllErrors)
		if err != nil {
			recordSourceParseError(owner, name, fmt.Sprintf("%s: parse error: %v", name, err))
			continue
		}
		owner.files[name] = f
		owner.paths[name] = path
		owner.snapshots[name] = append([]byte(nil), source...)
	}
	productionNames := sortedASTFiles(production.files)
	productionName := ""
	if len(productionNames) > 0 {
		productionName = productionNames[0].Name.Name
		for _, file := range productionNames[1:] {
			if file.Name.Name != productionName {
				production.parseErrs = append(production.parseErrs, fmt.Sprintf("%s: package name %q differs from production package %q", filepath.Base(fset.Position(file.Pos()).Filename), file.Name.Name, productionName))
			}
		}
	}
	for filename, file := range tests.files {
		if productionName == "" {
			recordSourceParseError(tests, filename, fmt.Sprintf("%s: test package name cannot be checked without production Go source", filename))
			continue
		}
		if file.Name.Name != productionName && file.Name.Name != productionName+"_test" {
			recordSourceParseError(tests, filename, fmt.Sprintf("%s: test package name %q must be %q or %q", filename, file.Name.Name, productionName, productionName+"_test"))
		}
	}
	validatePackageSelfImports(module, productionName, production, tests)
	sort.Strings(production.parseErrs)
	sort.Strings(tests.parseErrs)
	return production, tests, nil
}

func recordSourceParseError(scope *sourceScope, name, message string) {
	scope.parseErrs = append(scope.parseErrs, message)
	if scope.name == "tests" && strings.HasSuffix(name, "_test.go") {
		scope.helperTestSourceIncomplete = true
	}
	if scope.name == "production" && strings.HasSuffix(name, ".go") && !strings.HasSuffix(name, "_test.go") {
		scope.helperProductionSourceIncomplete = true
	}
}

func validatePackageSelfImports(module, productionName string, production, tests *sourceScope) {
	for _, scope := range []*sourceScope{production, tests} {
		for filename, file := range scope.files {
			for _, spec := range file.Imports {
				importPath, err := strconv.Unquote(spec.Path.Value)
				if err != nil || importPath != module {
					continue
				}
				if scope == tests && strings.HasSuffix(filename, "_test.go") && file.Name.Name == productionName+"_test" {
					continue
				}
				recordSourceParseError(scope, filename, fmt.Sprintf("%s: target package self-import is only permitted from a conventional external test package", filename))
			}
		}
	}
}

func analyzeSourceScope(dir, identity, scopeName string, scope *sourceScope, bundle *typeExportBundle, typeInfo map[string]*types.Info, typeErrors []string, packageHasNetImports bool) AnalysisResult {
	limits := helperAnalysisLimits{originStateEntries: maxHelperOriginStateEntries, resultOccurrences: maxHelperResultOccurrences}
	return analyzeSourceScopeWithLimits(dir, identity, scopeName, scope, bundle, typeInfo, typeErrors, packageHasNetImports, limits)
}

func analyzeSourceScopeWithLimits(dir, identity, scopeName string, scope *sourceScope, bundle *typeExportBundle, typeInfo map[string]*types.Info, typeErrors []string, packageHasNetImports bool, limits helperAnalysisLimits) AnalysisResult {
	result, _ := analyzeSourceScopeWithBudgetDetails(dir, identity, scopeName, scope, bundle, typeInfo, typeErrors, packageHasNetImports, limits)
	return result
}

func analyzeSourceScopeWithBudgetDetails(dir, identity, scopeName string, scope *sourceScope, bundle *typeExportBundle, typeInfo map[string]*types.Info, typeErrors []string, packageHasNetImports bool, limits helperAnalysisLimits) (AnalysisResult, *helperScopeBudgets) {
	result := AnalysisResult{Dir: dir}
	var budgetDetails *helperScopeBudgets
	result.ParseErrors = append(result.ParseErrors, scope.parseErrs...)
	result.Errors = append(result.Errors, typeErrors...)
	var manifest *ManifestData
	var err error
	if scope.manifestErr != nil {
		err = scope.manifestErr
	} else {
		manifest, err = decodeStrictScopeManifest(scope.manifestData, scope.manifestPresent, identity, true)
	}
	if err != nil {
		result.Errors = append(result.Errors, fmt.Sprintf("%s manifest: %v", scopeName, err))
		manifest = &ManifestData{Declared: map[CapabilityString]bool{}, BannedConstructExceptions: map[string]bool{}, NetGrants: nil, Package: identity}
	}
	for cap := range manifest.Declared {
		result.Declared = append(result.Declared, cap)
	}
	sort.Slice(result.Declared, func(i, j int) bool { return result.Declared[i] < result.Declared[j] })
	result.Detected = DetectCapabilities(scope.fset, scope.files)
	result.Detected = removeLegacyNetImportFindings(result.Detected)
	for file, parsed := range scope.files {
		if isGeneratedCapabilityFile(file) {
			continue
		}
		banned := DetectBanned(scope.fset, parsed, file)
		result.Banned = append(result.Banned, banned...)
	}
	if packageHasNetImports {
		if bundle == nil {
			result.Detected = append(result.Detected, coarseNetFinding(scope.fset, scope.files)...)
		} else {
			netFindings, netErrors, budgets := classifyNetOperationsByOwnerContextWithBudgetDetails(scope, scopeName, limits)
			budgetDetails = budgets
			result.Detected = append(result.Detected, netFindings...)
			result.Errors = append(result.Errors, netErrors...)
		}
	}
	result.Detected = append(result.Detected, scope.extraDetections...)
	result.Errors = append(result.Errors, scope.analysisErrors...)
	sourceIdentities := normalizedSourceIdentities(scope.files)
	for i := range result.Detected {
		if identity, ok := sourceIdentities[result.Detected[i].File]; ok {
			result.Detected[i].source = applySourceIdentity(result.Detected[i].source, identity)
		}
	}
	for i := range result.Banned {
		if identity, ok := sourceIdentities[result.Banned[i].File]; ok {
			result.Banned[i].source = applySourceIdentity(result.Banned[i].source, identity)
		}
	}
	result.Detected = dedupeDetections(result.Detected)
	for _, detection := range result.Detected {
		if !capabilityAuthorized(manifest, detection.Capability) {
			result.Violations = append(result.Violations, newViolationCAP001(detection))
		}
	}
	remainingBanned := make([]BannedConstruct, 0, len(result.Banned))
	for _, banned := range result.Banned {
		allowed, hint := allowBannedConstruct(manifest, banned)
		if !allowed {
			remainingBanned = append(remainingBanned, banned)
			result.Violations = append(result.Violations, newViolationCAP002Hint(banned, hint))
		}
	}
	result.Banned = remainingBanned
	sortAnalysisFindings(&result)
	return result, budgetDetails
}

// classifyNetOperationsByOwnerContext only uses completed checker contexts for
// their own files. It prepares all complete contexts under one source-scope
// scratch budget before rendering any typed results; an incomplete context
// falls back to source-based coarse findings for its files.
func classifyNetOperationsByOwnerContext(scope *sourceScope, scopeName string) ([]DetectedCapability, []string) {
	limits := helperAnalysisLimits{originStateEntries: maxHelperOriginStateEntries, resultOccurrences: maxHelperResultOccurrences}
	return classifyNetOperationsByOwnerContextWithLimits(scope, scopeName, limits)
}

type preparedNetContext struct {
	scope *sourceScope
	infos map[string]*types.Info
	flow  *helperOriginFlow
}

// classifyNetOperationsByOwnerContextWithLimits prepares all complete checker
// contexts in an owner scope before publishing any A1-refined findings. The
// limits are an immutable per-invocation value; production always supplies the
// package constants, while tests may exercise the same coordinator at a small
// finite boundary.
func classifyNetOperationsByOwnerContextWithLimits(scope *sourceScope, scopeName string, limits helperAnalysisLimits) ([]DetectedCapability, []string) {
	findings, errors, _ := classifyNetOperationsByOwnerContextWithBudgetDetails(scope, scopeName, limits)
	return findings, errors
}

func classifyNetOperationsByOwnerContextWithBudgetDetails(scope *sourceScope, scopeName string, limits helperAnalysisLimits) ([]DetectedCapability, []string, *helperScopeBudgets) {
	if scope.helperOwnerLedger == nil {
		scope.helperOwnerLedger = newHelperOwnerLedger(scopeName, defaultHelperOwnerLimits())
	}
	contexts := append([]netTypedContext(nil), scope.typedContexts...)
	sort.Slice(contexts, func(i, j int) bool { return contexts[i].name < contexts[j].name })
	seen := make(map[string]bool, len(scope.files))
	var findings []DetectedCapability
	var errors []string
	budgets := newHelperScopeBudgets(limits)
	var prepared []preparedNetContext
	for _, context := range contexts {
		files := make(map[string]*ast.File)
		infos := make(map[string]*types.Info)
		for _, name := range sortedFileKeys(context.files) {
			if context.owners[name] != scopeName || scopeName == "production" && context.name != "production" {
				continue
			}
			file := context.files[name]
			if file == nil {
				continue
			}
			files[name] = file
			seen[name] = true
			if info := context.infos[name]; info != nil {
				infos[name] = info
			}
		}
		if len(files) == 0 {
			continue
		}
		if !context.complete {
			findings = append(findings, coarseNetFinding(scope.fset, files)...)
			continue
		}
		complete := true
		for name := range files {
			if infos[name] == nil {
				complete = false
				break
			}
		}
		if !complete {
			findings = append(findings, coarseNetFinding(scope.fset, files)...)
			continue
		}
		contextScope := *scope
		contextScope.files = files
		contextScope.typedContexts = scope.typedContexts
		contextScope.helperCheckerContext = context.name
		contextScope.analysisErrors = nil
		flow := buildHelperOriginFlowWithBudgets(&contextScope, infos, budgets, false)
		prepared = append(prepared, preparedNetContext{scope: &contextScope, infos: infos, flow: flow})
	}

	// A refusal in any checker context invalidates all tentative precision for
	// this owner scope. Render only after this rollback, so earlier contexts
	// cannot publish certificates before a later context crosses the shared cap.
	if len(budgets.errors()) != 0 {
		for _, item := range prepared {
			item.flow.precisionAllowed = false
			clearHelperOriginPrecision(item.flow)
		}
		errors = append(errors, budgets.errors()...)
	}
	ownerFailures := scope.helperOwnerLedger.failures()
	if len(ownerFailures) != 0 {
		for _, item := range prepared {
			item.flow.precisionAllowed = false
			clearHelperOriginPrecision(item.flow)
		}
		for _, failure := range ownerFailures {
			errors = append(errors, failure.Error())
		}
	}
	for _, item := range prepared {
		findings = append(findings, classifyNetOperationsWithFlow(item.scope, item.infos, item.flow)...)
		errors = append(errors, item.scope.analysisErrors...)
	}
	var omitted map[string]*ast.File
	for _, name := range sortedFileKeys(scope.files) {
		if seen[name] {
			continue
		}
		if omitted == nil {
			omitted = make(map[string]*ast.File)
		}
		omitted[name] = scope.files[name]
	}
	if len(omitted) != 0 {
		findings = append(findings, coarseNetFinding(scope.fset, omitted)...)
	}
	sort.Strings(errors)
	return findings, errors, budgets
}

func loadStrictScopeManifest(dir, name, identity string, optional bool) (*ManifestData, error) {
	data, present, err := readScopeManifestSnapshot(dir, name)
	if err != nil {
		return nil, err
	}
	return decodeStrictScopeManifest(data, present, identity, optional)
}

func readScopeManifestSnapshot(dir, name string) ([]byte, bool, error) {
	path := filepath.Join(dir, name)
	info, err := os.Lstat(path)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return nil, false, nil
		}
		return nil, false, fmt.Errorf("cannot inspect file: %w", err)
	}
	if !info.Mode().IsRegular() || info.Mode()&os.ModeSymlink != 0 || hasWindowsReparsePoint(info) {
		return nil, false, fmt.Errorf("manifest is not a regular file")
	}
	data, err := readStableRegularFile(path, 1<<20)
	if err != nil {
		return nil, false, fmt.Errorf("cannot read file: %w", err)
	}
	return data, true, nil
}

func decodeStrictScopeManifest(data []byte, present bool, identity string, optional bool) (*ManifestData, error) {
	if !present {
		if optional {
			return &ManifestData{Declared: map[CapabilityString]bool{}, BannedConstructExceptions: map[string]bool{}, Package: identity}, nil
		}
		return nil, fmt.Errorf("required file is missing")
	}
	if !utf8.Valid(data) {
		return nil, fmt.Errorf("manifest is not valid UTF-8 JSON")
	}
	var top map[string]json.RawMessage
	if err := json.Unmarshal(data, &top); err != nil {
		return nil, fmt.Errorf("invalid JSON: %w", err)
	}
	if err := validateManifestObjectKeys(top, []string{"$schema", "version", "package", "capabilities", "justification", "banned_construct_exceptions"}, []string{"version", "package", "capabilities", "justification"}); err != nil {
		return nil, err
	}
	if schema, ok := top["$schema"]; ok && bytes.Equal(bytes.TrimSpace(schema), []byte("null")) {
		return nil, fmt.Errorf("$schema must be a string when present")
	}
	var capabilityRows []json.RawMessage
	if err := json.Unmarshal(top["capabilities"], &capabilityRows); err != nil {
		return nil, fmt.Errorf("capabilities must be an array")
	}
	for i, row := range capabilityRows {
		var fields map[string]json.RawMessage
		if err := json.Unmarshal(row, &fields); err != nil || fields == nil {
			return nil, fmt.Errorf("capability %d must be an object", i)
		}
		if err := validateManifestObjectKeys(fields, []string{"category", "action", "target", "justification"}, []string{"category", "action", "target", "justification"}); err != nil {
			return nil, fmt.Errorf("capability %d: %w", i, err)
		}
	}
	if rawExceptions, ok := top["banned_construct_exceptions"]; ok {
		var rows []json.RawMessage
		if err := json.Unmarshal(rawExceptions, &rows); err != nil {
			return nil, fmt.Errorf("banned_construct_exceptions must be an array")
		}
		for i, row := range rows {
			var fields map[string]json.RawMessage
			if err := json.Unmarshal(row, &fields); err != nil || fields == nil {
				return nil, fmt.Errorf("banned construct exception %d must be an object", i)
			}
			if err := validateManifestObjectKeys(fields, []string{"construct", "language", "justification"}, []string{"construct", "language", "justification"}); err != nil {
				return nil, fmt.Errorf("banned construct exception %d: %w", i, err)
			}
		}
	}
	for _, required := range []string{"version", "package", "capabilities", "justification"} {
		if _, ok := top[required]; !ok {
			return nil, fmt.Errorf("required property %q is missing", required)
		}
	}
	if bytes.Equal(bytes.TrimSpace(top["capabilities"]), []byte("null")) || bytes.Equal(bytes.TrimSpace(top["justification"]), []byte("null")) {
		return nil, fmt.Errorf("capabilities and justification must have their declared JSON types")
	}
	if bannedRaw, ok := top["banned_construct_exceptions"]; ok && bytes.Equal(bytes.TrimSpace(bannedRaw), []byte("null")) {
		return nil, fmt.Errorf("banned_construct_exceptions must be an array when present")
	}
	decoder := json.NewDecoder(strings.NewReader(string(data)))
	decoder.DisallowUnknownFields()
	var raw manifestJSON
	if err := decoder.Decode(&raw); err != nil {
		return nil, fmt.Errorf("invalid JSON: %w", err)
	}
	if err := decoder.Decode(new(any)); err != io.EOF {
		return nil, fmt.Errorf("manifest has trailing JSON data")
	}
	if raw.Version != 1 {
		return nil, fmt.Errorf("unsupported manifest version %d", raw.Version)
	}
	if raw.Package == "" || !validGoPackageIdentity(raw.Package) || utf8.RuneCountInString(raw.Justification) < 10 {
		return nil, fmt.Errorf("package and a justification of at least 10 characters are required")
	}
	if raw.Package != identity {
		return nil, fmt.Errorf("package identity %q does not match directory identity %q", raw.Package, identity)
	}
	manifest := &ManifestData{Declared: map[CapabilityString]bool{}, BannedConstructExceptions: map[string]bool{}, Package: identity}
	for i, cap := range raw.Capabilities {
		if cap.Category == "" || cap.Action == "" || utf8.RuneCountInString(cap.Target) < 1 || utf8.RuneCountInString(cap.Justification) < 10 {
			return nil, fmt.Errorf("capability %d is missing a required field", i)
		}
		if !validCapabilityPair(cap.Category, cap.Action) {
			return nil, fmt.Errorf("capability %d has invalid category/action pair %q:%q", i, cap.Category, cap.Action)
		}
		if !validTarget(cap.Category, cap.Action, cap.Target) {
			return nil, fmt.Errorf("capability %d has an invalid %s:%s target %q", i, cap.Category, cap.Action, cap.Target)
		}
		canonical := canonicalCapabilityString(cap.Category, cap.Action, cap.Target)
		manifest.Declared[canonical] = true
		if cap.Category == "net" {
			manifest.NetGrants = append(manifest.NetGrants, canonical)
		} else if cap.Category != "fs" || !strings.HasPrefix(cap.Target, webStoragePrefix) {
			// A web-storage declaration never covers filesystem access.
			manifest.Declared[canonicalCapabilityString(cap.Category, cap.Action, "*")] = true
		}
	}
	for i, exception := range raw.BannedConstructExceptions {
		if exception.Construct == "" || !validBannedExceptionLanguage(exception.Language) || utf8.RuneCountInString(exception.Justification) < 10 {
			return nil, fmt.Errorf("banned construct exception %d is missing a required field", i)
		}
		manifest.BannedConstructExceptions[canonicalBannedConstructExceptionKey(exception.Language, exception.Construct)] = true
	}
	return manifest, nil
}

func validGoPackageIdentity(value string) bool {
	if !strings.HasPrefix(value, "go/") {
		return false
	}
	name := strings.TrimPrefix(value, "go/")
	if name == "" || !(name[0] >= 'a' && name[0] <= 'z' || name[0] >= '0' && name[0] <= '9') {
		return false
	}
	for _, r := range name {
		if !(r >= 'a' && r <= 'z' || r >= '0' && r <= '9' || r == '_' || r == '-') {
			return false
		}
	}
	return true
}

func validateManifestObjectKeys(fields map[string]json.RawMessage, allowed, required []string) error {
	allowedSet := make(map[string]bool, len(allowed))
	for _, name := range allowed {
		allowedSet[name] = true
	}
	for name := range fields {
		if !allowedSet[name] {
			return fmt.Errorf("unknown or incorrectly cased property %q", name)
		}
	}
	for _, name := range required {
		if _, ok := fields[name]; !ok {
			return fmt.Errorf("required property %q is missing", name)
		}
	}
	return nil
}

func validBannedExceptionLanguage(language string) bool {
	switch language {
	case "python", "ruby", "go", "typescript", "rust", "elixir", "lua", "ocaml":
		return true
	default:
		return false
	}
}

func packageIdentity(dir string) (string, string, error) {
	identity, module, _, err := packageIdentitySnapshot(dir)
	return identity, module, err
}

func packageIdentitySnapshot(dir string) (string, string, []byte, error) {
	modulePath := filepath.Join(dir, "go.mod")
	info, err := os.Lstat(modulePath)
	if err != nil {
		return "", "", nil, fmt.Errorf("cannot determine package identity: go.mod is required: %w", err)
	}
	if !info.Mode().IsRegular() || info.Mode()&os.ModeSymlink != 0 || hasWindowsReparsePoint(info) {
		return "", "", nil, fmt.Errorf("go.mod is not a regular file")
	}
	data, err := readStableRegularFile(modulePath, 1<<20)
	if err != nil {
		return "", "", nil, err
	}
	module, languageVersion, err := modidentity.Parse(data)
	if err != nil {
		return "", "", nil, fmt.Errorf("go.mod is malformed: %w", err)
	}
	if err := modidentity.ValidateToolchainVersion(languageVersion, runtime.Version()); err != nil {
		return "", "", nil, fmt.Errorf("go.mod is malformed: %w", err)
	}
	marker := "/code/packages/"
	if index := strings.LastIndex(module, marker); index >= 0 {
		identity := module[index+len(marker):]
		if identity != "" && !strings.Contains(identity, "/") {
			return "", "", nil, fmt.Errorf("go.mod module path does not identify a Go package")
		}
		if identity != "" {
			return identity, module, data, nil
		}
	}
	return "", module, nil, fmt.Errorf("module %q does not encode a code/packages identity", module)
}

func dedupeDetections(items []DetectedCapability) []DetectedCapability {
	type eventKey struct {
		source     sourcePosition
		capability CapabilityString
		evidence   string
	}
	seen := make(map[eventKey]bool, len(items))
	out := make([]DetectedCapability, 0, len(items))
	for _, item := range items {
		key := eventKey{source: item.source, capability: item.Capability, evidence: item.Evidence}
		if !seen[key] {
			seen[key] = true
			out = append(out, item)
		}
	}
	return out
}
