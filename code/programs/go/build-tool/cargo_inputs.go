package main

// Crates that are no package (BUILD-EXEMPTIONS EXCLUDED), such as a JNI
// bridge, are built by the packages that name them. Those packages take the
// crate's directory as their own input, here for change selection and for the
// cache hash (spec 12, "Edges into Rust from other languages").

import (
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"path"
	"path/filepath"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/resolver"
)

// cargoInputTrees is each package's input crate directories, relative to the
// repository root with forward slashes. A directory outside the repository
// cannot be hashed or change-detected, so it stops the run rather than being
// left out.
func cargoInputTrees(inputs map[string]resolver.CargoInputs, repoRoot string) (map[string][]string, error) {
	trees := map[string][]string{}
	for name, input := range inputs {
		for _, dir := range input.Dirs {
			relative, err := filepath.Rel(repoRoot, dir)
			if err != nil || relative == ".." || strings.HasPrefix(filepath.ToSlash(relative), "../") {
				return nil, errors.New(name + " builds a crate outside the repository: " + dir)
			}
			trees[name] = append(trees[name], filepath.ToSlash(relative))
		}
	}
	return trees, nil
}

// selectCargoInputConsumers marks as changed every package one of whose input
// crates holds a changed file.
func selectCargoInputConsumers(changedFiles []string, packages []discovery.Package, repoRoot string, changed map[string]bool) error {
	if !anyCrateOutsidePackages(changedFiles, packages, repoRoot) {
		return nil
	}
	inputs, err := resolver.InferCargoInputs(packages, packages)
	if err != nil {
		return err
	}
	byPackage, err := cargoInputTrees(inputs, repoRoot)
	if err != nil {
		return err
	}
	for name, trees := range byPackage {
		for _, tree := range trees {
			for _, file := range changedFiles {
				if strings.HasPrefix(filepath.ToSlash(file), tree+"/") {
					changed[name] = true
				}
			}
		}
	}
	return nil
}

// anyCrateOutsidePackages reports whether a changed file could belong to a
// crate that is no package: it is in no package.
// It only saves reading every manifest for changes that cannot matter.
func anyCrateOutsidePackages(changedFiles []string, packages []discovery.Package, repoRoot string) bool {
	owned := map[string]bool{}
	for _, pkg := range packages {
		if relative, err := filepath.Rel(repoRoot, pkg.Path); err == nil {
			owned[filepath.ToSlash(relative)] = true
		}
	}
next:
	for _, file := range changedFiles {
		file = filepath.ToSlash(file)
		for dir := path.Dir(file); dir != "." && dir != "/"; dir = path.Dir(dir) {
			if owned[dir] {
				continue next
			}
		}
		return true
	}
	return false
}

// withCargoInputHash folds a package's input crates into its hash.
func withCargoInputHash(pkg discovery.Package, repoRoot string, trees []string, packageHash string) (string, error) {
	if len(trees) == 0 {
		return packageHash, nil
	}
	treeHash, err := hasher.HashPackageWithRepositoryInputsAndTrees(pkg, repoRoot, nil, trees)
	if err != nil {
		return "", err
	}
	sum := sha256.Sum256([]byte(packageHash + "\n" + treeHash))
	return hex.EncodeToString(sum[:]), nil
}
