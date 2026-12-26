package main

import (
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"reflect"
	"sort"
	"strconv"
	"strings"
)

type warrantReaderLimits struct {
	readPage      int
	maxEntries    int
	maxPathBytes  int
	maxPathTotal  int
	maxFileBytes  int64
	maxTotalBytes int64
}

var defaultWarrantReaderLimits = warrantReaderLimits{
	readPage: 256, maxEntries: 100_000,
	maxPathBytes: 4_096, maxPathTotal: 32 * 1024 * 1024,
	maxFileBytes: 8 * 1024 * 1024, maxTotalBytes: 128 * 1024 * 1024,
}

type warrantGrammarReaderInventory struct {
	files    []string
	dirs     map[string]os.FileInfo
	fileInfo map[string]os.FileInfo
}

type warrantReaderBudget struct {
	entries   int
	pathBytes int
	fileBytes int64
	limits    warrantReaderLimits
}

func discoverWarrantGrammarReaderInputs(repoRoot string) (warrantGrammarReaderInventory, error) {
	return discoverWarrantGrammarReaderInputsWithLimits(repoRoot, defaultWarrantReaderLimits)
}

func discoverWarrantGrammarReaderInputsWithLimits(repoRoot string, limits warrantReaderLimits) (warrantGrammarReaderInventory, error) {
	if limits.readPage < 1 || limits.maxEntries < 1 || limits.maxPathBytes < 1 || limits.maxPathTotal < 1 ||
		limits.maxFileBytes < 1 || limits.maxTotalBytes < 1 {
		return warrantGrammarReaderInventory{}, fmt.Errorf("Warrant reader inventory limits are invalid")
	}
	root, err := filepath.Abs(repoRoot)
	if err != nil {
		return warrantGrammarReaderInventory{}, fmt.Errorf("resolve repository root: %w", err)
	}
	inventory := warrantGrammarReaderInventory{
		dirs:     make(map[string]os.FileInfo),
		fileInfo: make(map[string]os.FileInfo),
	}
	budget := warrantReaderBudget{limits: limits}
	if err := chargeWarrantReaderPath("code", &budget); err != nil {
		return warrantGrammarReaderInventory{}, err
	}

	specs, specsInfo, err := readWarrantReaderDirectory(root, "code/specs", &budget)
	if err != nil {
		return warrantGrammarReaderInventory{}, err
	}
	inventory.dirs["code/specs"] = specsInfo
	for _, entry := range specs {
		if entry.Name() == warrantContractsName {
			if err := addWarrantReaderContracts(root, warrantContractsDir, &inventory, &budget); err != nil {
				return warrantGrammarReaderInventory{}, err
			}
			continue
		}
		if !isWarrantReaderSpecName(entry.Name()) {
			continue
		}
		rel := "code/specs/" + entry.Name()
		if err := addWarrantReaderFile(root, rel, &inventory, &budget); err != nil {
			return warrantGrammarReaderInventory{}, err
		}
	}

	packages, packagesInfo, err := readWarrantReaderDirectory(root, "code/packages/rust", &budget)
	if err != nil {
		return warrantGrammarReaderInventory{}, err
	}
	inventory.dirs["code/packages/rust"] = packagesInfo
	for _, entry := range packages {
		name := entry.Name()
		packageRel := "code/packages/rust/" + name
		absolute := filepath.Join(root, filepath.FromSlash(packageRel))
		if err := ensureWarrantReaderPathComponents(root, absolute); err != nil {
			return warrantGrammarReaderInventory{}, fmt.Errorf("inspect Rust package path %q: %w", packageRel, err)
		}
		info, err := os.Lstat(absolute)
		if err != nil {
			return warrantGrammarReaderInventory{}, fmt.Errorf("inspect Rust package entry %q: %w", packageRel, err)
		}
		if isWarrantReaderLink(info) {
			return warrantGrammarReaderInventory{}, fmt.Errorf("Rust package entry %q is a link or reparse point", packageRel)
		}
		if !info.IsDir() {
			continue
		}
		inventory.dirs[packageRel] = info

		bindingRel := packageRel + "/evidence.bindings"
		bindingPath := filepath.Join(root, filepath.FromSlash(bindingRel))
		if err := chargeWarrantReaderPath(bindingRel, &budget); err != nil {
			return warrantGrammarReaderInventory{}, err
		}
		if err := ensureWarrantReaderPathComponents(root, absolute); err != nil {
			return warrantGrammarReaderInventory{}, fmt.Errorf("inspect evidence binding parent %q: %w", packageRel, err)
		}
		bindingInfo, err := os.Lstat(bindingPath)
		if os.IsNotExist(err) {
			continue
		}
		if err != nil {
			return warrantGrammarReaderInventory{}, fmt.Errorf("inspect evidence binding %q: %w", bindingRel, err)
		}
		if !isLegalWarrantPackageName(name) {
			return warrantGrammarReaderInventory{}, fmt.Errorf("bound Rust package directory %q has an invalid package name", name)
		}
		if isWarrantReaderLink(bindingInfo) || !bindingInfo.Mode().IsRegular() {
			return warrantGrammarReaderInventory{}, fmt.Errorf("evidence binding %q is not a stable regular file", bindingRel)
		}
		if err := addWarrantReaderFileWithInfo(bindingRel, bindingInfo, &inventory, &budget); err != nil {
			return warrantGrammarReaderInventory{}, err
		}

		testsRel := packageRel + "/tests"
		generatedRel := testsRel + "/generated"
		if err := chargeWarrantReaderPath(testsRel, &budget); err != nil {
			return warrantGrammarReaderInventory{}, err
		}
		for _, dirRel := range []string{testsRel} {
			dirPath := filepath.Join(root, filepath.FromSlash(dirRel))
			if err := ensureWarrantReaderPathComponents(root, dirPath); err != nil {
				return warrantGrammarReaderInventory{}, fmt.Errorf("inspect generated directory path %q: %w", dirRel, err)
			}
			dirInfo, err := os.Lstat(dirPath)
			if err != nil || !dirInfo.IsDir() || isWarrantReaderLink(dirInfo) {
				return warrantGrammarReaderInventory{}, fmt.Errorf("bound package generated directory %q is unavailable or unstable", dirRel)
			}
			inventory.dirs[dirRel] = dirInfo
		}
		outputs, outputDirInfo, err := readWarrantReaderDirectory(root, generatedRel, &budget)
		if err != nil {
			return warrantGrammarReaderInventory{}, err
		}
		inventory.dirs[generatedRel] = outputDirInfo
		for _, output := range outputs {
			if !isWarrantReaderOutputName(output.Name()) {
				continue
			}
			outputRel := generatedRel + "/" + output.Name()
			if err := addWarrantReaderFile(root, outputRel, &inventory, &budget); err != nil {
				return warrantGrammarReaderInventory{}, err
			}
		}
	}

	sort.Strings(inventory.files)
	return inventory, nil
}

// The contract documents, code/specs/contracts/<c>/<c>.warrant.
const (
	warrantContractsName = "contracts"
	warrantContractsDir  = "code/specs/" + warrantContractsName
)

// addWarrantReaderContracts inventories every Warrant document at or below the
// contracts directory, recursively.  Only <c>/<c>.warrant is legal, but the
// warrant-grammar tests are what refuse the other places, so a misplaced
// document has to change the hash too: otherwise a cached run would skip the
// very test that rejects it.  A link anywhere in the tree is an error here.
func addWarrantReaderContracts(root, rel string, inventory *warrantGrammarReaderInventory, budget *warrantReaderBudget) error {
	entries, info, err := readWarrantReaderDirectory(root, rel, budget)
	if err != nil {
		return err
	}
	inventory.dirs[rel] = info
	for _, entry := range entries {
		child := rel + "/" + entry.Name()
		info, err := os.Lstat(filepath.Join(root, filepath.FromSlash(child)))
		if err != nil {
			return err // an *os.PathError already names the entry
		}
		if isWarrantReaderLink(info) {
			return errors.New("contract entry " + strconv.Quote(child) + " is a link or reparse point")
		}
		switch {
		case info.IsDir():
			if err := addWarrantReaderContracts(root, child, inventory, budget); err != nil {
				return err
			}
		case isWarrantReaderSpecName(entry.Name()):
			if err := addWarrantReaderFileWithInfo(child, info, inventory, budget); err != nil {
				return err
			}
		}
	}
	return nil
}

func readWarrantReaderDirectory(repoRoot, rel string, budget *warrantReaderBudget) ([]os.DirEntry, os.FileInfo, error) {
	if err := chargeWarrantReaderPath(rel, budget); err != nil {
		return nil, nil, err
	}
	path := filepath.Join(repoRoot, filepath.FromSlash(rel))
	if err := ensureWarrantReaderDirectory(repoRoot, path); err != nil {
		return nil, nil, fmt.Errorf("inspect reader directory %q: %w", rel, err)
	}
	before, err := os.Lstat(path)
	if err != nil {
		return nil, nil, err
	}
	dir, err := os.Open(path)
	if err != nil {
		return nil, nil, err
	}
	opened, err := dir.Stat()
	if err != nil || !sameWarrantReaderSnapshot(before, opened) {
		_ = dir.Close()
		return nil, nil, fmt.Errorf("reader directory %q changed before enumeration", rel)
	}
	entries := make([]os.DirEntry, 0)
	for {
		batch, readErr := dir.ReadDir(budget.limits.readPage)
		for _, entry := range batch {
			entryRel := rel + "/" + entry.Name()
			if err := chargeWarrantReaderPath(entryRel, budget); err != nil {
				_ = dir.Close()
				return nil, nil, err
			}
			entries = append(entries, entry)
		}
		if readErr != nil {
			if readErr != io.EOF {
				_ = dir.Close()
				return nil, nil, fmt.Errorf("read reader directory %q: %w", rel, readErr)
			}
			break
		}
		if len(batch) == 0 {
			break
		}
	}
	afterFD, fdErr := dir.Stat()
	closeErr := dir.Close()
	afterPath, pathErr := os.Lstat(path)
	if fdErr != nil || closeErr != nil || pathErr != nil ||
		!sameWarrantReaderSnapshot(before, afterFD) || !sameWarrantReaderSnapshot(before, afterPath) {
		return nil, nil, fmt.Errorf("reader directory %q changed while enumerating", rel)
	}
	if err := ensureWarrantReaderDirectory(repoRoot, path); err != nil {
		return nil, nil, fmt.Errorf("reader directory %q became unstable", rel)
	}
	sort.Slice(entries, func(i, j int) bool { return entries[i].Name() < entries[j].Name() })
	return entries, before, nil
}

func chargeWarrantReaderPath(rel string, budget *warrantReaderBudget) error {
	budget.entries++
	if budget.entries > budget.limits.maxEntries {
		return fmt.Errorf("Warrant reader inventory exceeds entry limit")
	}
	if len(rel) > budget.limits.maxPathBytes || budget.pathBytes > budget.limits.maxPathTotal-len(rel) {
		return fmt.Errorf("Warrant reader inventory exceeds path limit")
	}
	budget.pathBytes += len(rel)
	return nil
}

func ensureWarrantReaderDirectory(repoRoot, path string) error {
	if err := ensureWarrantReaderPathComponents(repoRoot, path); err != nil {
		return err
	}
	info, err := os.Lstat(path)
	if err != nil || !info.IsDir() || isWarrantReaderLink(info) {
		return fmt.Errorf("not a stable directory")
	}
	return nil
}

func ensureWarrantReaderPathComponents(root, path string) error {
	rel, err := filepath.Rel(filepath.Clean(root), filepath.Clean(path))
	if err != nil || rel == ".." || strings.HasPrefix(rel, ".."+string(filepath.Separator)) {
		return fmt.Errorf("path escapes repository")
	}
	current := filepath.Clean(root)
	rootInfo, err := os.Lstat(current)
	if err != nil || !rootInfo.IsDir() || isWarrantReaderLink(rootInfo) {
		return fmt.Errorf("repository root is not stable")
	}
	for _, component := range strings.Split(rel, string(filepath.Separator)) {
		current = filepath.Join(current, component)
		info, err := os.Lstat(current)
		if err != nil || isWarrantReaderLink(info) {
			return fmt.Errorf("path contains a missing or linked component")
		}
	}
	return nil
}

func addWarrantReaderFile(repoRoot, rel string, inventory *warrantGrammarReaderInventory, budget *warrantReaderBudget) error {
	path := filepath.Join(repoRoot, filepath.FromSlash(rel))
	if err := ensureWarrantReaderPathComponents(repoRoot, path); err != nil {
		return fmt.Errorf("inspect consumed file path %q: %w", rel, err)
	}
	info, err := os.Lstat(path)
	if err != nil {
		return fmt.Errorf("inspect consumed file %q: %w", rel, err)
	}
	return addWarrantReaderFileWithInfo(rel, info, inventory, budget)
}

func addWarrantReaderFileWithInfo(rel string, info os.FileInfo, inventory *warrantGrammarReaderInventory, budget *warrantReaderBudget) error {
	if !info.Mode().IsRegular() || isWarrantReaderLink(info) {
		return fmt.Errorf("consumed input %q is not a stable regular file", rel)
	}
	if info.Size() < 0 || info.Size() > budget.limits.maxFileBytes || budget.fileBytes > budget.limits.maxTotalBytes-info.Size() {
		return fmt.Errorf("Warrant reader inventory exceeds file byte limit")
	}
	budget.fileBytes += info.Size()
	inventory.files = append(inventory.files, rel)
	inventory.fileInfo[rel] = info
	return nil
}

func isLegalWarrantPackageName(name string) bool {
	if name == "" || !isWarrantPackageNameByte(name[0], true) {
		return false
	}
	for i := 1; i < len(name); i++ {
		if !isWarrantPackageNameByte(name[i], false) {
			return false
		}
	}
	return true
}

func isWarrantPackageNameByte(b byte, first bool) bool {
	return b >= 'a' && b <= 'z' || b >= 'A' && b <= 'Z' || b >= '0' && b <= '9' || !first && (b == '_' || b == '-')
}

func isWarrantReaderSpecName(name string) bool {
	return name != ".warrant" && strings.HasSuffix(name, ".warrant")
}

func isWarrantReaderOutputName(name string) bool {
	return name != "" && strings.HasSuffix(name, ".rs")
}

func isWarrantReaderLink(info os.FileInfo) bool {
	if info == nil || info.Mode()&os.ModeSymlink != 0 {
		return true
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
	attributes := system.FieldByName("FileAttributes")
	return attributes.IsValid() && attributes.CanUint() && attributes.Uint()&0x400 != 0
}

func sameWarrantReaderSnapshot(left, right os.FileInfo) bool {
	return left != nil && right != nil && os.SameFile(left, right) && left.Mode() == right.Mode() &&
		left.Size() == right.Size() && left.ModTime().Equal(right.ModTime())
}

func sameWarrantGrammarReaderInventory(left, right warrantGrammarReaderInventory) bool {
	if len(left.files) != len(right.files) || len(left.dirs) != len(right.dirs) || len(left.fileInfo) != len(right.fileInfo) {
		return false
	}
	for i := range left.files {
		if left.files[i] != right.files[i] {
			return false
		}
	}
	for path, info := range left.dirs {
		if !sameWarrantReaderSnapshot(info, right.dirs[path]) {
			return false
		}
	}
	for path, info := range left.fileInfo {
		if !sameWarrantReaderSnapshot(info, right.fileInfo[path]) {
			return false
		}
	}
	return true
}

func isWarrantGrammarReaderPath(changed string) bool {
	if strings.Contains(changed, "\\") {
		return false
	}
	parts := strings.Split(changed, "/")
	if len(parts) == 3 && parts[0] == "code" && parts[1] == "specs" && isWarrantReaderSpecName(parts[2]) {
		return true
	}
	if len(parts) >= 4 && strings.HasPrefix(changed, warrantContractsDir+"/") &&
		isWarrantReaderSpecName(parts[len(parts)-1]) {
		return true
	}
	if len(parts) == 5 && parts[0] == "code" && parts[1] == "packages" && parts[2] == "rust" &&
		parts[3] != "" && parts[3] != "." && parts[3] != ".." && parts[4] == "evidence.bindings" {
		return true
	}
	return len(parts) == 7 && parts[0] == "code" && parts[1] == "packages" && parts[2] == "rust" &&
		isLegalWarrantPackageName(parts[3]) && parts[4] == "tests" && parts[5] == "generated" &&
		isWarrantReaderOutputName(parts[6])
}
