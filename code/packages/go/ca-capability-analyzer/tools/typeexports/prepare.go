package typeexports

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"go/ast"
	"go/build"
	"go/parser"
	"go/token"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"runtime"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/adhithyan15/coding-adventures/code/packages/go/ca-capability-analyzer/internal/modidentity"
)

type archiveEntry struct {
	ImportPath string `json:"import_path"`
	Path       string `json:"path"`
	SHA256     string `json:"sha256"`
}

type sourceEntry struct {
	Path   string `json:"path"`
	SHA256 string `json:"sha256"`
}

type buildContext struct {
	GoVersion       string   `json:"go_version"`
	LanguageVersion string   `json:"language_version"`
	GOOS            string   `json:"goos"`
	GOARCH          string   `json:"goarch"`
	ArchFeature     string   `json:"arch_feature"`
	CGOEnabled      bool     `json:"cgo_enabled"`
	GoExperiment    string   `json:"goexperiment"`
	GoFlags         string   `json:"goflags"`
	GoEnv           string   `json:"goenv"`
	BuildTags       []string `json:"build_tags"`
	ToolDigests     []string `json:"tool_digests"`
	GOROOTDigests   []string `json:"goroot_digests"`
}

type bundleManifest struct {
	Version       int            `json:"version"`
	Module        string         `json:"module"`
	Package       string         `json:"package"`
	SelfImport    string         `json:"self_import"`
	SourceSHA256  string         `json:"source_sha256"`
	DirectRoots   []string       `json:"direct_roots"`
	ImportClosure []string       `json:"import_closure"`
	Sources       []sourceEntry  `json:"sources"`
	Archives      []archiveEntry `json:"archives"`
	Context       buildContext   `json:"context"`
}

type packageImports struct {
	module          string
	identity        string
	languageVersion string
	roots           []string
	sourceFiles     []string
	manifestFiles   []string
	sourceBytes     map[string][]byte
	manifestBytes   map[string][]byte
}

type listedPackage struct {
	ImportPath string
	Dir        string
	Standard   bool
	Export     string
	Imports    []string
	GoFiles    []string
	CgoFiles   []string
	CFiles     []string
	HFiles     []string
	SFiles     []string
	SysoFiles  []string
	EmbedFiles []string
}

const (
	maxSourceInventoryEntries = 8192
	maxSourceInventoryFiles   = 4096
	maxSourceInventoryBytes   = 256 << 20
	maxDirectImportRoots      = 4096
	maxDirectImportRootBytes  = 1 << 20
	maxExportInventoryFiles   = 4096
	maxStandardCatalog        = 8192
)

// Prepare writes a fresh offline standard-library export bundle for the
// package sources and the host build context. It is intended for build-time
// callers, never for the analyzer process itself.
func Prepare(packageDir, outputDir, goTool string, tags []string) error {
	if goTool == "" {
		return fmt.Errorf("pinned Go executable is required")
	}
	canonicalTags, err := canonicalBuildTags(tags)
	if err != nil {
		return err
	}
	tags = canonicalTags
	absDir, err := filepath.Abs(packageDir)
	if err != nil {
		return err
	}
	if err := rejectPathLinks(absDir); err != nil {
		return err
	}
	if err := requireRegularDirectory(absDir); err != nil {
		return err
	}
	absOutput, err := filepath.Abs(outputDir)
	if err != nil {
		return err
	}
	if err := rejectPathLinks(filepath.Dir(absOutput)); err != nil {
		return err
	}
	parentInfo, err := os.Lstat(filepath.Dir(absOutput))
	if err != nil || !privateBundleParent(filepath.Dir(absOutput), parentInfo) {
		return fmt.Errorf("bundle parent directory must be private")
	}
	if _, err := os.Lstat(absOutput); err == nil || !os.IsNotExist(err) {
		return fmt.Errorf("fresh bundle output directory already exists")
	}
	if err := os.Mkdir(absOutput, 0o700); err != nil {
		return fmt.Errorf("cannot create private bundle directory: %w", err)
	}
	work, err := os.MkdirTemp("", "go-type-export-prep-")
	if err != nil {
		return err
	}
	defer os.RemoveAll(work)
	if err := os.Chmod(work, 0o700); err != nil {
		return err
	}
	tools, err := os.MkdirTemp(work, "tools-")
	if err != nil {
		return err
	}
	cache, err := os.MkdirTemp(work, "cache-")
	if err != nil {
		return err
	}
	modCache, err := os.MkdirTemp(work, "modcache-")
	if err != nil {
		return err
	}
	gopath, err := os.MkdirTemp(work, "gopath-")
	if err != nil {
		return err
	}
	if !filepath.IsAbs(goTool) {
		return fmt.Errorf("pinned Go executable path must be absolute")
	}
	goAbs, err := filepath.Abs(goTool)
	if err != nil {
		return err
	}
	if err := rejectPathLinks(goAbs); err != nil {
		return err
	}
	goInfo, err := os.Lstat(goAbs)
	if err != nil || !goInfo.Mode().IsRegular() || goInfo.Mode()&os.ModeSymlink != 0 || windowsReparse(goInfo) {
		return fmt.Errorf("pinned Go tool is not a regular file")
	}
	goName := goExecutableName()
	canonicalGo := filepath.Join(runtime.GOROOT(), "bin", goName)
	canonicalInfo, err := os.Lstat(canonicalGo)
	if err != nil || !canonicalInfo.Mode().IsRegular() || !os.SameFile(goInfo, canonicalInfo) {
		return fmt.Errorf("pinned Go executable is not the runtime GOROOT binary")
	}
	pinnedGoBytes, err := readBoundedRegular(goAbs, 128<<20)
	if err != nil {
		return fmt.Errorf("cannot snapshot pinned Go executable: %w", err)
	}
	pinnedGoSum := sha256.Sum256(pinnedGoBytes)
	pinnedGoDigest := hex.EncodeToString(pinnedGoSum[:])
	goVersion, err := runPinnedGoVersion(goAbs, work, tools, cache, modCache, gopath)
	if err != nil {
		return err
	}
	if goVersion != runtime.Version() {
		return fmt.Errorf("pinned Go executable version %s differs from preparer runtime %s", goVersion, runtime.Version())
	}
	if err := verifyPinnedGoDigest(goAbs, pinnedGoDigest); err != nil {
		return err
	}
	feature := defaultArchFeature(runtime.GOARCH)
	if err := validateAmbientBuildContext(runtime.GOOS, runtime.GOARCH, feature); err != nil {
		return err
	}
	contextEnv := []string{
		"GOOS=" + runtime.GOOS,
		"GOARCH=" + runtime.GOARCH,
		"CGO_ENABLED=0",
		"GOEXPERIMENT=",
	}
	contextEnv = append(contextEnv, architectureFeatureEnv(runtime.GOARCH, feature)...)
	rootEnv := append([]string(nil), contextEnv...)
	env := closedGoEnvironment(goAbs, runtime.GOROOT(), work, tools, cache, modCache, gopath, rootEnv)
	standardPackages, err := listStandardPackages(goAbs, work, env)
	if err != nil {
		return err
	}
	if err := verifyPinnedGoDigest(goAbs, pinnedGoDigest); err != nil {
		return err
	}
	imports, err := scanPackage(absDir, tags, runtime.GOOS, runtime.GOARCH)
	if err != nil {
		return err
	}
	if err := validateStandardRoots(imports.roots, standardPackages); err != nil {
		return err
	}
	if imports.identity == "" || imports.module == "" {
		return fmt.Errorf("target module identity is unavailable")
	}
	roots := append([]string{}, imports.roots...)
	sort.Strings(roots)
	listed := make(map[string]listedPackage)
	if len(roots) > 0 {
		args := []string{"list", "-deps", "-export", "-json"}
		if len(tags) > 0 {
			args = append(args, "-tags="+strings.Join(tags, ","))
		}
		args = append(args, roots...)
		output, err := runGoCommand(goAbs, args, work, env, 3*time.Minute)
		if err != nil {
			return fmt.Errorf("offline standard-library export listing failed: %w", err)
		}
		if err := verifyPinnedGoDigest(goAbs, pinnedGoDigest); err != nil {
			return err
		}
		decoder := json.NewDecoder(bytes.NewReader(output))
		for {
			var pkg listedPackage
			if err := decoder.Decode(&pkg); err == io.EOF {
				break
			} else if err != nil {
				return fmt.Errorf("invalid go list output: %w", err)
			}
			if pkg.ImportPath == "unsafe" {
				if _, ok := listed[pkg.ImportPath]; !ok && len(listed) >= maxExportInventoryFiles {
					return fmt.Errorf("standard-library closure exceeds file-count limit")
				}
				listed[pkg.ImportPath] = pkg
				continue
			}
			if !pkg.Standard || pkg.Dir == "" || pkg.Export == "" {
				return fmt.Errorf("import %q is not a standard-library package with export data", pkg.ImportPath)
			}
			if _, ok := listed[pkg.ImportPath]; !ok && len(listed) >= maxExportInventoryFiles {
				return fmt.Errorf("standard-library closure exceeds file-count limit")
			}
			listed[pkg.ImportPath] = pkg
		}
	}
	if len(listed) > maxExportInventoryFiles {
		return fmt.Errorf("standard-library closure exceeds file-count limit")
	}
	closure := make([]string, 0, len(listed))
	for path := range listed {
		closure = append(closure, path)
	}
	sort.Strings(closure)
	archiveDir := filepath.Join(absOutput, "archives")
	if err := os.Mkdir(archiveDir, 0o700); err != nil {
		return err
	}
	sourceDigest, err := hashInputSnapshots(imports.sourceBytes, imports.manifestBytes)
	if err != nil {
		return fmt.Errorf("hash admitted package inputs: %w", err)
	}
	manifest := bundleManifest{
		Version:       1,
		Module:        imports.module,
		Package:       imports.identity,
		SelfImport:    imports.module,
		SourceSHA256:  sourceDigest,
		DirectRoots:   roots,
		ImportClosure: closure,
		Sources:       make([]sourceEntry, 0),
		Archives:      make([]archiveEntry, 0),
		Context: buildContext{
			GoVersion:       goVersion,
			LanguageVersion: imports.languageVersion,
			GOOS:            runtime.GOOS,
			GOARCH:          runtime.GOARCH,
			ArchFeature:     feature,
			CGOEnabled:      false,
			GoExperiment:    "",
			GoFlags:         "",
			GoEnv:           "off",
			BuildTags:       append([]string{}, tags...),
			GOROOTDigests:   make([]string, 0),
			ToolDigests:     make([]string, 0),
		},
	}
	sort.Strings(manifest.Context.BuildTags)
	totalArchiveBytes := int64(0)
	for _, importPath := range closure {
		pkg := listed[importPath]
		if importPath == "unsafe" {
			continue
		}
		archiveBytes, err := readBoundedRegular(pkg.Export, 32<<20)
		if err != nil {
			return fmt.Errorf("read export for %q: %w", importPath, err)
		}
		totalArchiveBytes += int64(len(archiveBytes))
		if totalArchiveBytes > 256<<20 {
			return fmt.Errorf("standard-library export set exceeds byte limit")
		}
		digest := sha256.Sum256(archiveBytes)
		pathHash := sha256.Sum256([]byte(importPath))
		filename := hex.EncodeToString(pathHash[:]) + ".a"
		relative := filepath.ToSlash(filepath.Join("archives", filename))
		if err := os.WriteFile(filepath.Join(absOutput, filepath.FromSlash(relative)), archiveBytes, 0o600); err != nil {
			return err
		}
		manifest.Archives = append(manifest.Archives, archiveEntry{ImportPath: importPath, Path: relative, SHA256: hex.EncodeToString(digest[:])})
		for _, source := range packageSourceFiles(pkg) {
			if len(manifest.Sources) >= maxExportInventoryFiles {
				return fmt.Errorf("standard-library source inventory exceeds file-count limit")
			}
			rel, err := filepath.Rel(runtime.GOROOT(), source)
			if err != nil || rel == ".." || strings.HasPrefix(rel, ".."+string(filepath.Separator)) {
				return fmt.Errorf("standard-library source escaped GOROOT")
			}
			sourceBytes, err := readBoundedRegular(source, 8<<20)
			if err != nil {
				return err
			}
			sourceDigest := sha256.Sum256(sourceBytes)
			sourceRel := filepath.ToSlash(rel)
			entry := sourceEntry{Path: sourceRel, SHA256: hex.EncodeToString(sourceDigest[:])}
			manifest.Sources = append(manifest.Sources, entry)
			manifest.Context.GOROOTDigests = append(manifest.Context.GOROOTDigests, sourceRel+"="+entry.SHA256)
		}
	}
	toolNames := []string{
		filepath.ToSlash(filepath.Join("bin", goName)),
		filepath.ToSlash(filepath.Join("pkg", "tool", runtime.GOOS+"_"+runtime.GOARCH, executableName("compile"))),
		filepath.ToSlash(filepath.Join("pkg", "tool", runtime.GOOS+"_"+runtime.GOARCH, executableName("asm"))),
	}
	for _, relative := range toolNames {
		if relative == filepath.ToSlash(filepath.Join("bin", goName)) {
			digest := sha256.Sum256(pinnedGoBytes)
			manifest.Context.ToolDigests = append(manifest.Context.ToolDigests, relative+"="+hex.EncodeToString(digest[:]))
			continue
		}
		toolPath := filepath.Join(runtime.GOROOT(), filepath.FromSlash(relative))
		toolBytes, err := readBoundedRegular(toolPath, 128<<20)
		if err != nil {
			return fmt.Errorf("toolchain input %s: %w", relative, err)
		}
		digest := sha256.Sum256(toolBytes)
		manifest.Context.ToolDigests = append(manifest.Context.ToolDigests, relative+"="+hex.EncodeToString(digest[:]))
	}
	sort.Slice(manifest.Sources, func(i, j int) bool { return manifest.Sources[i].Path < manifest.Sources[j].Path })
	sort.Strings(manifest.Context.GOROOTDigests)
	sort.Strings(manifest.Context.ToolDigests)
	manifestBytes, err := json.MarshalIndent(manifest, "", "  ")
	if err != nil {
		return err
	}
	if err := os.WriteFile(filepath.Join(absOutput, "manifest.json"), append(manifestBytes, '\n'), 0o600); err != nil {
		return err
	}
	return nil
}

func scanPackage(dir string, tags []string, goos, goarch string) (packageImports, error) {
	canonicalTags, err := canonicalBuildTags(tags)
	if err != nil {
		return packageImports{}, err
	}
	tags = canonicalTags
	moduleFile := filepath.Join(dir, "go.mod")
	moduleBytes, err := readBoundedRegular(moduleFile, 1<<20)
	if err != nil {
		return packageImports{}, fmt.Errorf("read target go.mod: %w", err)
	}
	module, languageVersion, err := parseModule(string(moduleBytes))
	if err != nil {
		return packageImports{}, err
	}
	identity := packageIdentityFromModule(module)
	context := build.Default
	context.GOOS, context.GOARCH = goos, goarch
	context.Compiler = "gc"
	context.CgoEnabled = false
	context.ToolTags = canonicalToolTags(context.ToolTags, goarch, defaultArchFeature(goarch))
	context.BuildTags = append([]string(nil), tags...)
	directory, err := os.Open(dir)
	if err != nil {
		return packageImports{}, err
	}
	entries, err := directory.ReadDir(maxSourceInventoryEntries + 1)
	closeErr := directory.Close()
	if err != nil && err != io.EOF {
		return packageImports{}, err
	}
	if closeErr != nil {
		return packageImports{}, closeErr
	}
	if len(entries) > maxSourceInventoryEntries {
		return packageImports{}, fmt.Errorf("target source directory exceeds inventory limit")
	}
	sort.Slice(entries, func(i, j int) bool { return entries[i].Name() < entries[j].Name() })
	type parsedSource struct {
		name string
		path string
		data []byte
		file *ast.File
	}
	parsed := make([]parsedSource, 0)
	sourceSnapshots := make(map[string][]byte)
	var totalSourceBytes int64
	packageName := ""
	for _, entry := range entries {
		if entry.IsDir() || !strings.HasSuffix(entry.Name(), ".go") {
			continue
		}
		if len(parsed) >= maxSourceInventoryFiles {
			return packageImports{}, fmt.Errorf("target source file count exceeds inventory limit")
		}
		path := filepath.Join(dir, entry.Name())
		data, err := readBoundedRegular(path, 8<<20)
		if err != nil {
			return packageImports{}, fmt.Errorf("source %s: %w", entry.Name(), err)
		}
		totalSourceBytes += int64(len(data))
		if totalSourceBytes > maxSourceInventoryBytes {
			return packageImports{}, fmt.Errorf("target source exceeds aggregate byte limit")
		}
		matched, err := matchFileSnapshot(context, dir, entry.Name(), path, data)
		if err != nil {
			return packageImports{}, fmt.Errorf("build context for %s: %w", entry.Name(), err)
		}
		if !matched {
			continue
		}
		file, err := parser.ParseFile(token.NewFileSet(), path, data, parser.ParseComments|parser.AllErrors)
		if err != nil {
			return packageImports{}, fmt.Errorf("parse %s: %w", entry.Name(), err)
		}
		parsed = append(parsed, parsedSource{name: entry.Name(), path: path, data: data, file: file})
		sourceSnapshots["src/"+entry.Name()] = append([]byte(nil), data...)
		if !strings.HasSuffix(entry.Name(), "_test.go") {
			if packageName != "" && packageName != file.Name.Name {
				return packageImports{}, fmt.Errorf("target source contains mixed production package names")
			}
			packageName = file.Name.Name
		}
	}
	if packageName == "" {
		return packageImports{}, fmt.Errorf("target package has no admitted production Go source")
	}
	for _, item := range parsed {
		if strings.HasSuffix(item.name, "_test.go") && item.file.Name.Name != packageName && item.file.Name.Name != packageName+"_test" {
			return packageImports{}, fmt.Errorf("test package name %q is not conventional", item.file.Name.Name)
		}
	}
	rootSet := map[string]bool{}
	rootBytes := 0
	sourceFiles := make([]string, 0)
	for _, item := range parsed {
		sourceFiles = append(sourceFiles, item.path)
		isExternalTest := strings.HasSuffix(item.name, "_test.go") && item.file.Name.Name == packageName+"_test"
		for _, spec := range item.file.Imports {
			importPath, err := strconv.Unquote(spec.Path.Value)
			if err != nil {
				return packageImports{}, fmt.Errorf("invalid import in %s: %w", item.name, err)
			}
			if importPath == "C" {
				return packageImports{}, fmt.Errorf("cgo source is unsupported by the offline bundle producer")
			}
			if importPath == module {
				if !isExternalTest {
					return packageImports{}, fmt.Errorf("target self-import is only permitted in a conventional external test package")
				}
				continue
			}
			if !rootSet[importPath] {
				if len(rootSet) >= maxDirectImportRoots {
					return packageImports{}, fmt.Errorf("target has too many direct import roots")
				}
				rootBytes += len(importPath)
				if rootBytes > maxDirectImportRootBytes {
					return packageImports{}, fmt.Errorf("target direct import roots exceed byte limit")
				}
				rootSet[importPath] = true
			}
		}
	}
	roots := make([]string, 0, len(rootSet))
	for root := range rootSet {
		roots = append(roots, root)
	}
	sort.Strings(roots)
	metadataFiles := []string{}
	metadataSnapshots := map[string][]byte{"meta/go.mod": append([]byte(nil), moduleBytes...)}
	for _, name := range []string{"required_capabilities.json", "required_test_capabilities.json"} {
		path := filepath.Join(dir, name)
		if _, err := os.Lstat(path); err == nil {
			data, err := readBoundedRegular(path, 1<<20)
			if err != nil {
				return packageImports{}, err
			}
			metadataFiles = append(metadataFiles, path)
			metadataSnapshots["meta/"+name] = append([]byte(nil), data...)
		} else if !os.IsNotExist(err) {
			return packageImports{}, err
		}
	}
	metadataFiles = append(metadataFiles, moduleFile)
	sort.Strings(sourceFiles)
	sort.Strings(metadataFiles)
	return packageImports{module: module, identity: identity, languageVersion: languageVersion, roots: roots, sourceFiles: sourceFiles, manifestFiles: metadataFiles, sourceBytes: sourceSnapshots, manifestBytes: metadataSnapshots}, nil
}

func matchFileSnapshot(context build.Context, dir, name, path string, data []byte) (bool, error) {
	snapshotContext := context
	snapshotContext.OpenFile = func(requested string) (io.ReadCloser, error) {
		if filepath.Clean(requested) != filepath.Clean(path) {
			return nil, fmt.Errorf("build matcher requested unexpected source path")
		}
		return io.NopCloser(bytes.NewReader(data)), nil
	}
	return snapshotContext.MatchFile(dir, name)
}

func listStandardPackages(goTool, work string, env []string) (map[string]bool, error) {
	// This invocation has a fixed operand and runs before any target-derived
	// import string is passed to the Go command.
	output, err := runGoCommand(goTool, []string{"list", "std"}, work, env, 3*time.Minute)
	if err != nil {
		return nil, fmt.Errorf("pinned Go standard-library catalog failed: %w", err)
	}
	packages := map[string]bool{"unsafe": true}
	for _, line := range strings.Split(string(output), "\n") {
		name := strings.TrimSpace(line)
		if name == "" {
			continue
		}
		if !canonicalImportPath(name) {
			return nil, fmt.Errorf("pinned Go returned noncanonical standard-library package %q", name)
		}
		if !packages[name] && len(packages) >= maxStandardCatalog {
			return nil, fmt.Errorf("pinned Go standard-library catalog exceeds package-count limit")
		}
		packages[name] = true
	}
	if len(packages) < 2 {
		return nil, fmt.Errorf("pinned Go returned an empty standard-library catalog")
	}
	return packages, nil
}

func validateStandardRoots(roots []string, standardPackages map[string]bool) error {
	if len(roots) > maxDirectImportRoots {
		return fmt.Errorf("target has too many direct standard-library import roots")
	}
	var total int
	for _, root := range roots {
		total += len(root)
		if total > maxDirectImportRootBytes {
			return fmt.Errorf("target direct import roots exceed byte limit")
		}
		if len(root) > 512 || !canonicalImportPath(root) || !standardPackages[root] {
			return fmt.Errorf("target imports non-standard or noncanonical package %q", root)
		}
	}
	return nil
}

func canonicalImportPath(path string) bool {
	if path == "" || len(path) > 512 || strings.HasPrefix(path, "/") || strings.Contains(path, "\\") || strings.Contains(path, "...") || strings.Contains(path, "//") {
		return false
	}
	for _, segment := range strings.Split(path, "/") {
		if segment == "" || segment == "." || segment == ".." {
			return false
		}
		for i, r := range segment {
			if !(r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z' || r >= '0' && r <= '9' || r == '_' || r == '.') || i == 0 && (r == '.' || r == '_') {
				return false
			}
		}
	}
	return true
}

func canonicalBuildTags(tags []string) ([]string, error) {
	out := append([]string{}, tags...)
	sort.Strings(out)
	for i, tag := range out {
		if tag == "" || (i > 0 && out[i-1] == tag) {
			return nil, fmt.Errorf("build tags must be nonempty and unique")
		}
		for j, r := range tag {
			letter := r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z'
			digit := r >= '0' && r <= '9'
			if !(letter || digit || r == '_' || r == '.') || j == 0 && !letter {
				return nil, fmt.Errorf("build tag %q is not a canonical Go tag", tag)
			}
		}
	}
	return out, nil
}

func canonicalToolTags(existing []string, arch, feature string) []string {
	result := make([]string, 0, len(existing)+1)
	for _, tag := range existing {
		if strings.HasPrefix(tag, arch+".") {
			continue
		}
		result = append(result, tag)
	}
	result = append(result, arch+"."+feature)
	sort.Strings(result)
	return result
}

func validateAmbientBuildContext(goos, goarch, feature string) error {
	if build.Default.GOOS != goos || build.Default.GOARCH != goarch {
		return fmt.Errorf("ambient Go build context differs from runtime platform")
	}
	for _, key := range []string{"GOOS", "GOARCH"} {
		if value := os.Getenv(key); value != "" {
			want := goos
			if key == "GOARCH" {
				want = goarch
			}
			if value != want {
				return fmt.Errorf("ambient %s differs from the pinned build context", key)
			}
		}
	}
	if os.Getenv("GOEXPERIMENT") != "" {
		return fmt.Errorf("ambient GOEXPERIMENT differs from the pinned build context")
	}
	for _, pair := range architectureFeatureEnv(goarch, feature) {
		key, want, _ := strings.Cut(pair, "=")
		if value := os.Getenv(key); value != "" && value != want {
			return fmt.Errorf("ambient %s differs from the pinned build context", key)
		}
	}
	for _, tag := range build.Default.ToolTags {
		if strings.HasPrefix(tag, goarch+".") && tag != goarch+"."+feature {
			return fmt.Errorf("ambient architecture tool tag %q differs from the pinned build context", tag)
		}
	}
	return nil
}

func parseModule(data string) (string, string, error) {
	module, languageVersion, err := modidentity.Parse([]byte(data))
	if err != nil {
		return "", "", err
	}
	if err := modidentity.ValidateToolchainVersion(languageVersion, runtime.Version()); err != nil {
		return "", "", err
	}
	return module, languageVersion, nil
}

func packageIdentityFromModule(module string) string {
	marker := "/code/packages/"
	index := strings.LastIndex(module, marker)
	if index < 0 {
		return ""
	}
	return module[index+len(marker):]
}

func packageSourceFiles(pkg listedPackage) []string {
	var names []string
	for _, list := range [][]string{pkg.GoFiles, pkg.CgoFiles, pkg.CFiles, pkg.HFiles, pkg.SFiles, pkg.SysoFiles, pkg.EmbedFiles} {
		names = append(names, list...)
	}
	sort.Strings(names)
	paths := make([]string, 0, len(names))
	seen := map[string]bool{}
	for _, name := range names {
		path := filepath.Join(pkg.Dir, name)
		if !seen[path] {
			seen[path] = true
			paths = append(paths, path)
		}
	}
	return paths
}

func goExecutableName() string { return executableName("go") }

func verifyPinnedGoDigest(path, expected string) error {
	data, err := readBoundedRegular(path, 128<<20)
	if err != nil {
		return fmt.Errorf("cannot revalidate pinned Go executable: %w", err)
	}
	sum := sha256.Sum256(data)
	if hex.EncodeToString(sum[:]) != expected {
		return fmt.Errorf("pinned Go executable changed during preparation")
	}
	return nil
}

func executableName(name string) string {
	return executableNameForOS(name, runtime.GOOS)
}

func executableNameForOS(name, goos string) string {
	if goos == "windows" {
		return name + ".exe"
	}
	return name
}

func readBoundedRegular(path string, limit int64) ([]byte, error) {
	info, err := os.Lstat(path)
	if err != nil || !info.Mode().IsRegular() || info.Mode()&os.ModeSymlink != 0 || windowsReparse(info) || info.Size() < 0 || info.Size() > limit {
		return nil, fmt.Errorf("path is not a bounded regular file")
	}
	file, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer file.Close()
	opened, err := file.Stat()
	if err != nil || !opened.Mode().IsRegular() || !os.SameFile(info, opened) {
		return nil, fmt.Errorf("file identity changed while opening")
	}
	data, err := io.ReadAll(io.LimitReader(file, limit+1))
	if err != nil || int64(len(data)) > limit {
		return nil, fmt.Errorf("file exceeds byte limit")
	}
	after, err := file.Stat()
	if err != nil || !os.SameFile(opened, after) || opened.Size() != after.Size() || !opened.ModTime().Equal(after.ModTime()) || int64(len(data)) != after.Size() {
		return nil, fmt.Errorf("file changed while reading")
	}
	return data, nil
}

func requireRegularDirectory(path string) error {
	info, err := os.Lstat(path)
	if err != nil || !info.IsDir() || info.Mode()&os.ModeSymlink != 0 || windowsReparse(info) {
		return fmt.Errorf("package directory is not regular")
	}
	return nil
}

func privateBundleParent(path string, info os.FileInfo) bool {
	return privateBundleParentForPlatform(path, info, runtime.GOOS)
}

func privateBundleParentForPlatform(path string, info os.FileInfo, goos string) bool {
	if info == nil || !info.IsDir() || info.Mode()&os.ModeSymlink != 0 || windowsReparse(info) {
		return false
	}
	if goos != "windows" {
		return info.Mode().Perm()&0o077 == 0
	}
	return windowsPrivateParent(path)
}

func rejectPathLinks(path string) error {
	volume := filepath.VolumeName(path)
	current := volume + string(filepath.Separator)
	rest := strings.TrimPrefix(path, current)
	for _, part := range strings.Split(rest, string(filepath.Separator)) {
		if part == "" {
			continue
		}
		current = filepath.Join(current, part)
		info, err := os.Lstat(current)
		if err != nil || info.Mode()&os.ModeSymlink != 0 || windowsReparse(info) {
			return fmt.Errorf("path contains a link or unreadable component")
		}
	}
	return nil
}

func windowsReparse(info os.FileInfo) bool {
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

func hashInputs(sourceFiles, metadataFiles []string) (string, error) {
	sourceData := make(map[string][]byte, len(sourceFiles))
	metadataData := make(map[string][]byte, len(metadataFiles))
	for _, path := range sourceFiles {
		data, err := readBoundedRegular(path, 32<<20)
		if err != nil {
			return "", fmt.Errorf("read %s: %w", filepath.Base(path), err)
		}
		sourceData["src/"+filepath.Base(path)] = data
	}
	for _, path := range metadataFiles {
		data, err := readBoundedRegular(path, 32<<20)
		if err != nil {
			return "", fmt.Errorf("read %s: %w", filepath.Base(path), err)
		}
		metadataData["meta/"+filepath.Base(path)] = data
	}
	return hashInputSnapshots(sourceData, metadataData)
}

func hashInputSnapshots(sourceData, metadataData map[string][]byte) (string, error) {
	hash := sha256.New()
	entries := make(map[string][]byte, len(sourceData)+len(metadataData)+2)
	present := make(map[string]bool, len(sourceData)+len(metadataData))
	for key, data := range sourceData {
		if !strings.HasPrefix(key, "src/") || strings.Contains(strings.TrimPrefix(key, "src/"), "/") {
			return "", fmt.Errorf("invalid source snapshot key %q", key)
		}
		entries[key] = data
		present[key] = true
	}
	for key, data := range metadataData {
		if !strings.HasPrefix(key, "meta/") || strings.Contains(strings.TrimPrefix(key, "meta/"), "/") {
			return "", fmt.Errorf("invalid metadata snapshot key %q", key)
		}
		entries[key] = data
		present[key] = true
	}
	for _, name := range []string{"required_capabilities.json", "required_test_capabilities.json"} {
		key := "meta/" + name
		if _, ok := entries[key]; !ok {
			entries[key] = nil
			present[key] = false
		}
	}
	keys := make([]string, 0, len(entries))
	for key := range entries {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	var total int64
	for _, key := range keys {
		data := []byte{0}
		if present[key] {
			data = append([]byte{1}, entries[key]...)
		}
		total += int64(len(data))
		if total > maxSourceInventoryBytes {
			return "", fmt.Errorf("package source snapshots exceed aggregate byte limit")
		}
		fmt.Fprintf(hash, "%d:%s%d:", len(key), key, len(data))
		_, _ = hash.Write(data)
	}
	return hex.EncodeToString(hash.Sum(nil)), nil
}

func defaultArchFeature(arch string) string {
	switch arch {
	case "amd64":
		return "v1"
	case "arm64":
		return "v8.0"
	case "arm":
		return "7"
	case "386":
		return "sse2"
	case "mips", "mipsle":
		return "softfloat"
	case "mips64", "mips64le":
		return "hardfloat"
	default:
		return "default"
	}
}

func architectureFeatureEnv(arch, feature string) []string {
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

func closedGoEnvironment(goTool, goroot, work, tools, cache, modCache, gopath string, contextValues []string) []string {
	values := map[string]string{
		"GOROOT": goroot, "GOTOOLCHAIN": "local", "GOWORK": "off", "GO111MODULE": "off", "GOENV": "off", "GOFLAGS": "",
		"GOPROXY": "off", "GOSUMDB": "off", "GOPATH": gopath, "GOMODCACHE": modCache, "GOCACHE": cache,
		"HOME": work, "USERPROFILE": work, "TMPDIR": work, "TMP": work, "TEMP": work,
		"PATH": filepath.Join(goroot, "bin"),
	}
	for _, pair := range contextValues {
		parts := strings.SplitN(pair, "=", 2)
		if len(parts) == 2 {
			values[parts[0]] = parts[1]
		}
	}
	_ = goTool
	_ = tools
	keys := make([]string, 0, len(values))
	for key := range values {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	env := make([]string, 0, len(keys))
	for _, key := range keys {
		env = append(env, key+"="+values[key])
	}
	return env
}

func runPinnedGoVersion(goTool, work, tools, cache, modCache, gopath string) (string, error) {
	ctxEnv := []string{"GOOS=" + runtime.GOOS, "GOARCH=" + runtime.GOARCH, "CGO_ENABLED=0", "GOEXPERIMENT="}
	ctxEnv = append(ctxEnv, architectureFeatureEnv(runtime.GOARCH, defaultArchFeature(runtime.GOARCH))...)
	env := closedGoEnvironment(goTool, runtime.GOROOT(), work, tools, cache, modCache, gopath, ctxEnv)
	output, err := runGoCommand(goTool, []string{"version"}, work, env, 20*time.Second)
	if err != nil {
		return "", err
	}
	fields := strings.Fields(string(output))
	if len(fields) < 3 {
		return "", fmt.Errorf("unexpected go version output")
	}
	return fields[2], nil
}

func runGoCommand(goTool string, args []string, dir string, env []string, timeout time.Duration) ([]byte, error) {
	ctx, cancel := context.WithTimeout(context.Background(), timeout)
	defer cancel()
	command := exec.CommandContext(ctx, goTool, args...)
	command.Dir = dir
	command.Env = env
	var stdout, stderr bytes.Buffer
	command.Stdout = &limitedWriter{writer: &stdout, limit: 16 << 20}
	command.Stderr = &limitedWriter{writer: &stderr, limit: 1 << 20}
	if err := command.Run(); err != nil {
		if ctx.Err() != nil {
			return nil, fmt.Errorf("pinned Go command timed out")
		}
		return nil, fmt.Errorf("pinned Go command failed: %s", strings.TrimSpace(stderr.String()))
	}
	return stdout.Bytes(), nil
}

type limitedWriter struct {
	writer io.Writer
	limit  int
	count  int
}

func (w *limitedWriter) Write(p []byte) (int, error) {
	if w.count+len(p) > w.limit {
		return 0, fmt.Errorf("subprocess output exceeds limit")
	}
	n, err := w.writer.Write(p)
	w.count += n
	return n, err
}
