//go:build linux && amd64

package main

import (
	"bytes"
	"fmt"
	"io"
	"path"
	"sort"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

const (
	maxFrozenInputFiles = 4096
	maxFrozenInputBytes = int64(16 << 20)
	maxFrozenTotalBytes = int64(256 << 20)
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
		selected[path.Join(pkg, name)] = true
	}
	for _, phase := range first.Phases {
		if phase.Name == "test" {
			for _, name := range phase.Inputs {
				selected[path.Join(pkg, name)] = true
			}
		}
	}
	if len(selected) > maxFrozenInputFiles {
		return nil, fmt.Errorf("selected inputs exceed %d files", maxFrozenInputFiles)
	}
	total := int64(len(buildBytes))
	if total > maxFrozenTotalBytes {
		return nil, fmt.Errorf("frozen inputs exceed %d bytes", maxFrozenTotalBytes)
	}
	for _, name := range sortedNativeKeys(selected) {
		if _, exists := frozen[name]; exists {
			continue
		}
		entry, ok := inventory.Entry(name)
		if !ok {
			return nil, fmt.Errorf("input %q is absent from frozen inventory", name)
		}
		b, err := inventory.FreezeRegular(name, entry, maxFrozenInputBytes)
		if err != nil {
			return nil, err
		}
		if int64(len(b)) > maxFrozenTotalBytes-total {
			return nil, fmt.Errorf("frozen inputs exceed %d bytes", maxFrozenTotalBytes)
		}
		total += int64(len(b))
		frozen[name] = b
	}
	finalPlan, err := (nativePlanner{source: view}).Plan(pkg)
	if err != nil {
		return nil, err
	}
	failed = false
	return &frozenNativePlan{Inventory: inventory, Source: view, Plan: finalPlan}, nil
}

func sortedNativeKeys(set map[string]bool) []string {
	keys := make([]string, 0, len(set))
	for name := range set {
		keys = append(keys, name)
	}
	sort.Strings(keys)
	return keys
}
