package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"go/importer"
	"go/token"
	"go/types"
	"io"
	"os"
	"path/filepath"
	"runtime"
	"sort"
	"strconv"
	"strings"
	"unicode/utf8"

	"github.com/adhithyan15/coding-adventures/code/packages/go/ca-capability-analyzer/internal/modidentity"
)

const (
	typeExportManifestName   = "manifest.json"
	maxTypeExportFiles       = 4096
	maxTypeExportFileBytes   = 32 << 20
	maxTypeExportTotalBytes  = 256 << 20
	maxTypeExportDirectRoots = 4096
	maxTypeExportRootBytes   = 1 << 20
)

type exportArchiveEntry struct {
	ImportPath string `json:"import_path"`
	Path       string `json:"path"`
	SHA256     string `json:"sha256"`
}

type exportSourceEntry struct {
	Path   string `json:"path"`
	SHA256 string `json:"sha256"`
}

type exportBuildContext struct {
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

type typeExportManifest struct {
	Version       int                  `json:"version"`
	Module        string               `json:"module"`
	Package       string               `json:"package"`
	SelfImport    string               `json:"self_import"`
	SourceSHA256  string               `json:"source_sha256"`
	DirectRoots   []string             `json:"direct_roots"`
	ImportClosure []string             `json:"import_closure"`
	Sources       []exportSourceEntry  `json:"sources"`
	Archives      []exportArchiveEntry `json:"archives"`
	Context       exportBuildContext   `json:"context"`
}

type typeExportBundle struct {
	Dir      string
	Manifest typeExportManifest
	Archives map[string][]byte
}

func loadTypeExportBundle(dir string) (*typeExportBundle, error) {
	abs, err := filepath.Abs(dir)
	if err != nil {
		return nil, err
	}
	if err := rejectSymlinkComponents(abs); err != nil {
		return nil, err
	}
	info, err := os.Lstat(abs)
	if err != nil || !info.IsDir() || info.Mode()&os.ModeSymlink != 0 || hasWindowsReparsePoint(info) {
		return nil, fmt.Errorf("type export bundle path is not a regular directory")
	}
	manifestPath := filepath.Join(abs, typeExportManifestName)
	manifestInfo, err := os.Lstat(manifestPath)
	if err != nil || !manifestInfo.Mode().IsRegular() || manifestInfo.Mode()&os.ModeSymlink != 0 || hasWindowsReparsePoint(manifestInfo) {
		return nil, fmt.Errorf("type export bundle manifest is not a regular file")
	}
	if manifestInfo.Size() > 1<<20 {
		return nil, fmt.Errorf("type export bundle manifest is too large")
	}
	manifestBytes, err := readStableRegularFile(manifestPath, 1<<20)
	if err != nil {
		return nil, fmt.Errorf("cannot read type export bundle manifest: %w", err)
	}
	if !utf8.Valid(manifestBytes) {
		return nil, fmt.Errorf("type export bundle manifest is not valid UTF-8 JSON")
	}
	var top map[string]json.RawMessage
	if err := json.Unmarshal(manifestBytes, &top); err != nil {
		return nil, fmt.Errorf("invalid type export bundle manifest: %w", err)
	}
	for _, key := range []string{"version", "module", "package", "self_import", "source_sha256", "direct_roots", "import_closure", "sources", "archives", "context"} {
		if _, ok := top[key]; !ok {
			return nil, fmt.Errorf("type export bundle manifest is missing %q", key)
		}
	}
	if err := validateManifestObjectKeys(top, []string{"version", "module", "package", "self_import", "source_sha256", "direct_roots", "import_closure", "sources", "archives", "context"}, []string{"version", "module", "package", "self_import", "source_sha256", "direct_roots", "import_closure", "sources", "archives", "context"}); err != nil {
		return nil, fmt.Errorf("invalid type export bundle manifest: %w", err)
	}
	for _, key := range []string{"direct_roots", "import_closure", "sources", "archives"} {
		if bytes.Equal(bytes.TrimSpace(top[key]), []byte("null")) {
			return nil, fmt.Errorf("type export bundle manifest field %q must be an array", key)
		}
		var rows []json.RawMessage
		if err := json.Unmarshal(top[key], &rows); err != nil {
			return nil, fmt.Errorf("type export bundle manifest field %q must be an array", key)
		}
		if len(rows) > maxTypeExportFiles {
			return nil, fmt.Errorf("type export bundle field %q exceeds file-count limit", key)
		}
	}
	var contextFields map[string]json.RawMessage
	if err := json.Unmarshal(top["context"], &contextFields); err != nil {
		return nil, fmt.Errorf("type export bundle context must be an object")
	}
	for _, key := range []string{"go_version", "language_version", "goos", "goarch", "arch_feature", "cgo_enabled", "goexperiment", "goflags", "goenv", "build_tags", "tool_digests", "goroot_digests"} {
		if _, ok := contextFields[key]; !ok {
			return nil, fmt.Errorf("type export bundle context is missing %q", key)
		}
	}
	if err := validateManifestObjectKeys(contextFields, []string{"go_version", "language_version", "goos", "goarch", "arch_feature", "cgo_enabled", "goexperiment", "goflags", "goenv", "build_tags", "tool_digests", "goroot_digests"}, []string{"go_version", "language_version", "goos", "goarch", "arch_feature", "cgo_enabled", "goexperiment", "goflags", "goenv", "build_tags", "tool_digests", "goroot_digests"}); err != nil {
		return nil, fmt.Errorf("invalid type export bundle context: %w", err)
	}
	for _, rowSet := range []struct {
		field   string
		allowed []string
	}{
		{"archives", []string{"import_path", "path", "sha256"}},
		{"sources", []string{"path", "sha256"}},
	} {
		var rows []json.RawMessage
		if err := json.Unmarshal(top[rowSet.field], &rows); err != nil {
			return nil, fmt.Errorf("type export bundle field %q must be an array", rowSet.field)
		}
		for i, row := range rows {
			var fields map[string]json.RawMessage
			if err := json.Unmarshal(row, &fields); err != nil || fields == nil {
				return nil, fmt.Errorf("type export bundle %s entry %d must be an object", rowSet.field, i)
			}
			if err := validateManifestObjectKeys(fields, rowSet.allowed, rowSet.allowed); err != nil {
				return nil, fmt.Errorf("type export bundle %s entry %d: %w", rowSet.field, i, err)
			}
		}
	}
	for _, key := range []string{"build_tags", "tool_digests", "goroot_digests"} {
		if bytes.Equal(bytes.TrimSpace(contextFields[key]), []byte("null")) {
			return nil, fmt.Errorf("type export bundle context field %q must be an array", key)
		}
	}
	var manifest typeExportManifest
	decoder := json.NewDecoder(bytes.NewReader(manifestBytes))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(&manifest); err != nil {
		return nil, fmt.Errorf("invalid type export bundle manifest: %w", err)
	}
	if err := decoder.Decode(new(any)); err != io.EOF {
		return nil, fmt.Errorf("type export bundle manifest has trailing JSON")
	}
	if err := validateTypeExportManifest(manifest); err != nil {
		return nil, err
	}
	bundle := &typeExportBundle{Dir: abs, Manifest: manifest, Archives: make(map[string][]byte, len(manifest.Archives))}
	seenPaths := make(map[string]bool, len(manifest.Archives))
	total := int64(0)
	for _, entry := range manifest.Archives {
		if seenPaths[entry.ImportPath] {
			return nil, fmt.Errorf("duplicate type export for import %q", entry.ImportPath)
		}
		seenPaths[entry.ImportPath] = true
		archivePath, err := safeBundlePath(abs, entry.Path)
		if err != nil {
			return nil, err
		}
		archiveInfo, err := os.Lstat(archivePath)
		if err != nil || !archiveInfo.Mode().IsRegular() || archiveInfo.Mode()&os.ModeSymlink != 0 || hasWindowsReparsePoint(archiveInfo) {
			return nil, fmt.Errorf("archive for %q is not a regular file", entry.ImportPath)
		}
		if archiveInfo.Size() < 1 || archiveInfo.Size() > maxTypeExportFileBytes {
			return nil, fmt.Errorf("archive for %q has invalid size", entry.ImportPath)
		}
		if total+archiveInfo.Size() > maxTypeExportTotalBytes {
			return nil, fmt.Errorf("type export bundle exceeds byte limit")
		}
		archive, err := readStableRegularFile(archivePath, maxTypeExportFileBytes)
		if err != nil {
			return nil, fmt.Errorf("cannot read archive for %q: %w", entry.ImportPath, err)
		}
		total += int64(len(archive))
		if total > maxTypeExportTotalBytes {
			return nil, fmt.Errorf("type export bundle exceeds byte limit")
		}
		sum := sha256.Sum256(archive)
		if hex.EncodeToString(sum[:]) != entry.SHA256 {
			return nil, fmt.Errorf("archive digest mismatch for %q", entry.ImportPath)
		}
		bundle.Archives[entry.ImportPath] = archive
	}
	expectedArchives := len(manifest.ImportClosure)
	for _, importPath := range manifest.ImportClosure {
		if importPath == "unsafe" {
			expectedArchives--
		}
	}
	if len(bundle.Archives) != expectedArchives {
		return nil, fmt.Errorf("type export bundle archive set does not match import closure")
	}
	for _, importPath := range manifest.ImportClosure {
		if _, ok := bundle.Archives[importPath]; !ok && importPath != "unsafe" {
			return nil, fmt.Errorf("missing type export archive for %q", importPath)
		}
	}
	return bundle, nil
}

func validateTypeExportManifest(manifest typeExportManifest) error {
	if manifest.Version != 1 || manifest.Module == "" || manifest.Package == "" || manifest.SelfImport != manifest.Module {
		return fmt.Errorf("type export bundle manifest is incomplete")
	}
	if len(manifest.Archives) > maxTypeExportFiles || len(manifest.Sources) > maxTypeExportFiles {
		return fmt.Errorf("type export bundle exceeds file-count limit")
	}
	if !validSHA256(manifest.SourceSHA256) || manifest.Context.GoVersion == "" || manifest.Context.LanguageVersion == "" || manifest.Context.GOOS == "" || manifest.Context.GOARCH == "" || manifest.Context.ArchFeature == "" || manifest.Context.CGOEnabled || manifest.Context.GoExperiment != "" || manifest.Context.GoFlags != "" || manifest.Context.GoEnv != "off" {
		return fmt.Errorf("type export bundle context or source digest is invalid")
	}
	for i, tag := range manifest.Context.BuildTags {
		if tag == "" || (i > 0 && manifest.Context.BuildTags[i-1] >= tag) {
			return fmt.Errorf("type export bundle build tags are not canonical")
		}
	}
	archives := append([]exportArchiveEntry(nil), manifest.Archives...)
	sort.Slice(archives, func(i, j int) bool { return archives[i].ImportPath < archives[j].ImportPath })
	for i, entry := range archives {
		if entry.ImportPath == "" || entry.Path == "" || !validSHA256(entry.SHA256) || (i > 0 && archives[i-1].ImportPath == entry.ImportPath) {
			return fmt.Errorf("type export archive entry is invalid")
		}
	}
	seenClosure := make(map[string]bool, len(manifest.ImportClosure))
	for _, importPath := range manifest.ImportClosure {
		if importPath == "" || strings.HasPrefix(importPath, "/") || strings.Contains(importPath, "\\") || strings.Contains(importPath, "../") {
			return fmt.Errorf("non-standard import %q in export closure", importPath)
		}
		if seenClosure[importPath] {
			return fmt.Errorf("duplicate import closure entry %q", importPath)
		}
		seenClosure[importPath] = true
	}
	seenRoots := make(map[string]bool, len(manifest.DirectRoots))
	for _, root := range manifest.DirectRoots {
		if root == "" || strings.HasPrefix(root, "/") || strings.Contains(root, "\\") || strings.Contains(root, "../") {
			return fmt.Errorf("invalid direct import root %q", root)
		}
		if seenRoots[root] {
			return fmt.Errorf("duplicate direct import root %q", root)
		}
		seenRoots[root] = true
		if !seenClosure[root] {
			return fmt.Errorf("direct import root %q is absent from closure", root)
		}
	}
	seenSources := make(map[string]bool, len(manifest.Sources))
	sourceDigests := make(map[string]string, len(manifest.Sources))
	for _, source := range manifest.Sources {
		if source.Path == "" || !validSHA256(source.SHA256) || filepath.IsAbs(source.Path) || strings.Contains(source.Path, "\\") || filepath.ToSlash(filepath.Clean(source.Path)) != source.Path || strings.HasPrefix(source.Path, "../") {
			return fmt.Errorf("invalid standard-library source digest entry")
		}
		if seenSources[source.Path] {
			return fmt.Errorf("duplicate standard-library source digest entry")
		}
		seenSources[source.Path] = true
		sourceDigests[source.Path] = source.SHA256
	}
	if len(manifest.Context.GOROOTDigests) != len(sourceDigests) {
		return fmt.Errorf("standard-library source digest inventory is incomplete")
	}
	seenTools := make(map[string]bool, len(manifest.Context.ToolDigests))
	for _, tool := range manifest.Context.ToolDigests {
		parts := strings.SplitN(tool, "=", 2)
		if len(parts) != 2 || !validSHA256(parts[1]) || filepath.IsAbs(parts[0]) || strings.Contains(parts[0], "..") || seenTools[parts[0]] {
			return fmt.Errorf("invalid Go toolchain digest entry")
		}
		seenTools[parts[0]] = true
	}
	for _, name := range []string{
		filepath.ToSlash(filepath.Join("bin", toolExecutableName("go", manifest.Context.GOOS))),
		filepath.ToSlash(filepath.Join("pkg", "tool", manifest.Context.GOOS+"_"+manifest.Context.GOARCH, toolExecutableName("compile", manifest.Context.GOOS))),
		filepath.ToSlash(filepath.Join("pkg", "tool", manifest.Context.GOOS+"_"+manifest.Context.GOARCH, toolExecutableName("asm", manifest.Context.GOOS))),
	} {
		if !seenTools[name] {
			return fmt.Errorf("Go toolchain digest is missing %s", name)
		}
	}
	seenGOROOT := make(map[string]bool, len(manifest.Context.GOROOTDigests))
	for _, source := range manifest.Context.GOROOTDigests {
		parts := strings.SplitN(source, "=", 2)
		if len(parts) != 2 || sourceDigests[parts[0]] != parts[1] || seenGOROOT[parts[0]] {
			return fmt.Errorf("Go root digest index does not match source list")
		}
		seenGOROOT[parts[0]] = true
	}
	return nil
}

func toolExecutableName(name, goos string) string {
	if goos == "windows" {
		return name + ".exe"
	}
	return name
}

func validSHA256(value string) bool {
	if len(value) != 64 {
		return false
	}
	_, err := hex.DecodeString(value)
	return err == nil
}

func readStableRegularFile(path string, limit int64) ([]byte, error) {
	before, err := os.Lstat(path)
	if err != nil || !before.Mode().IsRegular() || before.Mode()&os.ModeSymlink != 0 || hasWindowsReparsePoint(before) || before.Size() < 0 || before.Size() > limit {
		return nil, fmt.Errorf("path is not a bounded regular file")
	}
	file, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer file.Close()
	opened, err := file.Stat()
	if err != nil || !opened.Mode().IsRegular() || !os.SameFile(before, opened) {
		return nil, fmt.Errorf("file identity changed while opening")
	}
	data, err := io.ReadAll(io.LimitReader(file, limit+1))
	if err != nil || int64(len(data)) > limit {
		return nil, fmt.Errorf("file exceeds byte limit or cannot be read")
	}
	after, err := file.Stat()
	if err != nil || !os.SameFile(opened, after) || opened.Size() != after.Size() || !opened.ModTime().Equal(after.ModTime()) || int64(len(data)) != after.Size() {
		return nil, fmt.Errorf("file changed while reading")
	}
	return data, nil
}

func rejectSymlinkComponents(path string) error {
	current := filepath.VolumeName(path) + string(filepath.Separator)
	rest := strings.TrimPrefix(path, current)
	for _, part := range strings.Split(rest, string(filepath.Separator)) {
		if part == "" {
			continue
		}
		current = filepath.Join(current, part)
		info, err := os.Lstat(current)
		if err != nil || info.Mode()&os.ModeSymlink != 0 || hasWindowsReparsePoint(info) {
			return fmt.Errorf("type export bundle path contains a link or unreadable component")
		}
	}
	return nil
}

func safeBundlePath(root, relative string) (string, error) {
	if filepath.IsAbs(relative) || strings.Contains(relative, "\\") || filepath.ToSlash(filepath.Clean(relative)) != relative || relative == "." || strings.HasPrefix(relative, "../") {
		return "", fmt.Errorf("archive path is not canonical and relative")
	}
	path := filepath.Join(root, filepath.FromSlash(relative))
	rel, err := filepath.Rel(root, path)
	if err != nil || rel == ".." || strings.HasPrefix(rel, ".."+string(filepath.Separator)) {
		return "", fmt.Errorf("archive path escapes bundle")
	}
	for current := filepath.Dir(path); current != root && current != filepath.Dir(current); current = filepath.Dir(current) {
		info, err := os.Lstat(current)
		if err != nil || !info.IsDir() || info.Mode()&os.ModeSymlink != 0 || hasWindowsReparsePoint(info) {
			return "", fmt.Errorf("archive path contains an unsafe directory")
		}
	}
	return path, nil
}

func (bundle *typeExportBundle) importer(fset *token.FileSet) types.Importer {
	base := importer.ForCompiler(fset, "gc", func(path string) (io.ReadCloser, error) {
		archive, ok := bundle.Archives[path]
		if !ok {
			return nil, fmt.Errorf("standard-library import %q is absent from the closed export bundle", path)
		}
		return io.NopCloser(bytes.NewReader(archive)), nil
	})
	return base
}

func validateBundleForPackage(bundle *typeExportBundle, dir, identity, module string, moduleBytes []byte, prod, tests *sourceScope) error {
	manifest := bundle.Manifest
	if manifest.Package != identity || manifest.Module != module {
		return fmt.Errorf("type export bundle package or module identity does not match target")
	}
	if manifest.Context.GOOS != runtime.GOOS || manifest.Context.GOARCH != runtime.GOARCH || manifest.Context.GoVersion != runtime.Version() {
		return fmt.Errorf("type export bundle build context does not match analyzer runtime")
	}
	if manifest.Context.ArchFeature != defaultArchFeature(runtime.GOARCH) {
		return fmt.Errorf("type export bundle architecture feature does not match supported context")
	}
	languageVersion, err := goVersionFromModuleBytes(moduleBytes)
	if err != nil || languageVersion != manifest.Context.LanguageVersion {
		return fmt.Errorf("type export bundle Go language version does not match target go.mod")
	}
	digest, err := packageSourceDigest(moduleBytes, prod, tests)
	if err != nil {
		return err
	}
	if digest != manifest.SourceSHA256 {
		return fmt.Errorf("type export bundle package source digest is stale")
	}
	roots, err := sourceDirectImports(prod, tests, module)
	if err != nil {
		return err
	}
	if len(roots) != len(manifest.DirectRoots) {
		return fmt.Errorf("type export bundle direct import roots do not match admitted source")
	}
	for i := range roots {
		if roots[i] != manifest.DirectRoots[i] {
			return fmt.Errorf("type export bundle direct import roots do not match admitted source")
		}
	}
	return nil
}

func sourceDirectImports(prod, tests *sourceScope, module string) ([]string, error) {
	roots := map[string]bool{}
	rootBytes := 0
	productionFiles := sortedASTFiles(prod.files)
	productionName := ""
	if len(productionFiles) > 0 {
		productionName = productionFiles[0].Name.Name
	}
	for _, scope := range []*sourceScope{prod, tests} {
		for name, file := range scope.files {
			for _, spec := range file.Imports {
				importPath, err := strconv.Unquote(spec.Path.Value)
				if err != nil {
					return nil, fmt.Errorf("invalid source import in %s", name)
				}
				if importPath == module {
					if scope.name != "tests" || !strings.HasSuffix(name, "_test.go") || file.Name.Name != productionName+"_test" {
						return nil, fmt.Errorf("target self-import is only permitted in a conventional external test package")
					}
					continue
				}
				if !roots[importPath] {
					if len(roots) >= maxTypeExportDirectRoots || len(importPath) > 512 {
						return nil, fmt.Errorf("source has too many or oversized direct import roots")
					}
					rootBytes += len(importPath)
					if rootBytes > maxTypeExportRootBytes {
						return nil, fmt.Errorf("source direct import roots exceed byte limit")
					}
					roots[importPath] = true
				}
			}
		}
	}
	result := make([]string, 0, len(roots))
	for root := range roots {
		result = append(result, root)
	}
	sort.Strings(result)
	return result, nil
}

func packageSourceDigest(moduleBytes []byte, prod, tests *sourceScope) (string, error) {
	hash := sha256.New()
	entries := make(map[string][]byte, len(prod.snapshots)+len(tests.snapshots)+3)
	for name, data := range prod.snapshots {
		entries["src/"+name] = data
	}
	for name, data := range tests.snapshots {
		entries["src/"+name] = data
	}
	present := make(map[string]bool, len(entries)+3)
	for key := range entries {
		present[key] = true
	}
	entries["meta/go.mod"] = moduleBytes
	present["meta/go.mod"] = true
	for _, item := range []struct {
		name  string
		scope *sourceScope
	}{{"required_capabilities.json", prod}, {testManifestName, tests}} {
		if item.scope.manifestErr != nil {
			return "", fmt.Errorf("cannot hash package metadata %s: %w", item.name, item.scope.manifestErr)
		}
		key := "meta/" + item.name
		entries[key] = item.scope.manifestData
		present[key] = item.scope.manifestPresent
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
		if total > maxTypeExportTotalBytes {
			return "", fmt.Errorf("package source inputs exceed byte limit")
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

func sizesFor(bundle *typeExportBundle) types.Sizes {
	return types.SizesFor("gc", bundle.Manifest.Context.GOARCH)
}

func goVersionFromModule(moduleFile string) (string, error) {
	data, err := readStableRegularFile(moduleFile, 1<<20)
	if err != nil {
		return "", err
	}
	return goVersionFromModuleBytes(data)
}

func goVersionFromModuleBytes(data []byte) (string, error) {
	_, version, err := modidentity.Parse(data)
	if err != nil {
		return "", err
	}
	if err := modidentity.ValidateToolchainVersion(version, runtime.Version()); err != nil {
		return "", err
	}
	return version, nil
}
