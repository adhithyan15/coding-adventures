//go:build linux && amd64

package main

import (
	"bytes"
	"fmt"
	"io"
	"path"
	"sort"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

const (
	maxFrozenInputFiles       = 4096
	maxFrozenInputBytes       = int64(16 << 20)
	maxFrozenTotalBytes       = int64(256 << 20)
	maxNativePackagePathBytes = 4096
)

// frozenNativeSource exposes the N1 inventory while allowing reads only from
// bytes admitted and copied before the planner runs.
type frozenNativeSource struct {
	inventory *source.Inventory
	bytes     map[string][]byte
}

func (s *frozenNativeSource) Files(root string, patterns []string) ([]string, error) {
	return s.inventory.Files(root, patterns)
}
func (s *frozenNativeSource) SpecialFiles(root string, patterns []string) ([]string, error) {
	return s.inventory.SpecialFiles(root, patterns)
}
func (s *frozenNativeSource) Open(name string) (io.ReadCloser, error) {
	b, ok := s.bytes[name]
	if !ok {
		return nil, fmt.Errorf("%s was not frozen before planning", name)
	}
	return io.NopCloser(bytes.NewReader(b)), nil
}
func (s *frozenNativeSource) Revision() (string, error)              { return "", nil }
func (s *frozenNativeSource) Changed(string) ([]string, bool, error) { return nil, false, nil }

// frozenNativePlan owns the inventory handle until Close. Its Plan was parsed
// from one frozen BUILD and the selected inputs were copied from that same
// rooted inventory before the final planner pass.
type frozenNativePlan struct {
	Inventory *source.Inventory
	Source    *frozenNativeSource
	Plan      NativePlan
}

func (f *frozenNativePlan) Close() error { return f.Inventory.Close() }

func prepareFrozenNativePlan(root, pkg string) (*frozenNativePlan, error) {
	if err := validateNativeExecutionPackage(pkg); err != nil {
		return nil, err
	}
	inventory, err := source.OpenInventory(root)
	if err != nil {
		return nil, fmt.Errorf("inventory source: %w", err)
	}
	failed := true
	defer func() {
		if failed {
			inventory.Close()
		}
	}()
	buildPath := path.Join(pkg, "BUILD")
	buildEntry, ok := inventory.Entry(buildPath)
	if !ok {
		return nil, fmt.Errorf("BUILD %q is not a regular or symlink inventory entry", buildPath)
	}
	buildBytes, err := inventory.FreezeRegular(buildPath, buildEntry, maxNativeBuildBytes)
	if err != nil {
		return nil, fmt.Errorf("freeze BUILD: %w", err)
	}
	frozen := map[string][]byte{buildPath: buildBytes}
	view := &frozenNativeSource{inventory: inventory, bytes: frozen}
	first, err := (nativePlanner{source: view}).Plan(pkg)
	if err != nil {
		return nil, err
	}
	selected := map[string]bool{}
	for _, name := range first.Inputs {
		if err := validateNativeExecutionPath(name); err != nil {
			return nil, fmt.Errorf("input %q is not admitted for execution: %w", name, err)
		}
		full := path.Join(pkg, name)
		if err := validateNativeExecutionPath(full); err != nil {
			return nil, fmt.Errorf("input %q is not admitted for execution: %w", name, err)
		}
		selected[full] = true
	}
	for _, phase := range first.Phases {
		if phase.Name == "test" {
			for _, name := range phase.Inputs {
				if err := validateNativeExecutionPath(name); err != nil {
					return nil, fmt.Errorf("test input %q is not admitted for execution: %w", name, err)
				}
				full := path.Join(pkg, name)
				if err := validateNativeExecutionPath(full); err != nil {
					return nil, fmt.Errorf("test input %q is not admitted for execution: %w", name, err)
				}
				selected[full] = true
			}
		}
	}
	if err := freezeSelectedNativeInputs(inventory, frozen, selected, maxFrozenInputFiles, maxFrozenInputBytes, maxFrozenTotalBytes); err != nil {
		return nil, err
	}
	failed = false
	return &frozenNativePlan{Inventory: inventory, Source: view, Plan: first}, nil
}

func validateNativeExecutionPackage(pkg string) error {
	if pkg == "." {
		return nil
	}
	if len(pkg) > maxNativePackagePathBytes {
		return fmt.Errorf("package path exceeds %d bytes", maxNativePackagePathBytes)
	}
	if err := validateNativePath(pkg); err != nil {
		return fmt.Errorf("package path %q: %w", pkg, err)
	}
	return rejectNativeGitPath(pkg)
}

func validateNativeExecutionPath(name string) error {
	if !utf8.ValidString(name) {
		return fmt.Errorf("path contains invalid UTF-8")
	}
	for _, r := range name {
		if unicode.IsControl(r) {
			return fmt.Errorf("path contains a control character")
		}
	}
	return rejectNativeGitPath(name)
}

func rejectNativeGitPath(name string) error {
	for _, part := range strings.Split(name, "/") {
		if part == ".git" {
			return fmt.Errorf("path contains reserved .git component")
		}
	}
	return nil
}

func freezeSelectedNativeInputs(inventory *source.Inventory, frozen map[string][]byte, selected map[string]bool, maxFiles int, perFileLimit, totalLimit int64) error {
	if len(selected) > maxFiles {
		return fmt.Errorf("selected inputs exceed %d files", maxFiles)
	}
	total := int64(0)
	for _, name := range sortedNativeKeys(selected) {
		if b, exists := frozen[name]; exists {
			if int64(len(b)) > totalLimit-total {
				return fmt.Errorf("frozen inputs exceed %d bytes", totalLimit)
			}
			total += int64(len(b))
			continue
		}
		entry, ok := inventory.Entry(name)
		if !ok {
			return fmt.Errorf("input %q is absent from frozen inventory", name)
		}
		remaining := totalLimit - total
		limit := perFileLimit
		if remaining < limit {
			limit = remaining
		}
		b, err := inventory.FreezeRegular(name, entry, limit)
		if err != nil {
			return err
		}
		total += int64(len(b))
		frozen[name] = b
	}
	return nil
}

func sortedNativeKeys(set map[string]bool) []string {
	keys := make([]string, 0, len(set))
	for name := range set {
		keys = append(keys, name)
	}
	sort.Strings(keys)
	return keys
}
