package main

import (
	"go/ast"
	"go/token"
	"path/filepath"
	"sort"
	"strings"
)

// sourcePosition is an internal physical ordering key. It deliberately keeps
// no token.Position filename or absolute analysis root: //line directives may
// change display positions, while the parsed file and its byte offset remain
// tied to the source bytes.
type sourcePosition struct {
	path      string
	offset    int
	namespace uint8
	aliasRank int
}

const (
	sourceNamespaceRelative uint8 = iota
	sourceNamespaceAbsolute
)

type sourceIdentity struct {
	path      string
	namespace uint8
	aliasRank int
}

func physicalSourcePosition(filename string, fset *token.FileSet, pos token.Pos) sourcePosition {
	path := filepath.Clean(filename)
	if filepath.IsAbs(path) {
		// The analyzer's source scopes pass package-relative map keys. Keep the
		// exported AST helper safe for callers that supply an absolute key.
		path = filepath.Base(path)
	}
	position := sourcePosition{path: filepath.ToSlash(path)}
	if filepath.IsAbs(filepath.Clean(filename)) {
		position.namespace = sourceNamespaceAbsolute
	}
	if file := fset.File(pos); file != nil {
		position.offset = file.Offset(pos)
	}
	return position
}

// normalizedSourcePaths gives AST-only callers stable package-relative keys.
// Scope analysis already supplies relative basenames; for callers that supply
// absolute filenames, the common parent is treated as the package root so two
// same-basename files in different directories remain distinct without
// retaining a temporary absolute root in the ordering metadata.
func normalizedSourcePaths(files map[string]*ast.File) map[string]string {
	identities := normalizedSourceIdentities(files)
	paths := make(map[string]string, len(files))
	for filename, identity := range identities {
		paths[filename] = identity.path
	}
	return paths
}

func normalizedSourceIdentities(files map[string]*ast.File) map[string]sourceIdentity {
	identities := make(map[string]sourceIdentity, len(files))
	var root, firstVolume string
	rootSet, mixedVolumes := false, false
	for filename := range files {
		clean := filepath.Clean(filename)
		if !filepath.IsAbs(clean) {
			continue
		}
		volume := filepath.VolumeName(clean)
		dir := filepath.Dir(clean)
		if !rootSet {
			root, firstVolume, rootSet = dir, volume, true
			continue
		}
		if !strings.EqualFold(firstVolume, volume) {
			mixedVolumes = true
			root = ""
			continue
		}
		if mixedVolumes {
			continue
		}
		for {
			relative, err := filepath.Rel(root, dir)
			if err == nil && relative != ".." && !strings.HasPrefix(relative, ".."+string(filepath.Separator)) {
				break
			}
			parent := filepath.Dir(root)
			if parent == root {
				root = ""
				break
			}
			root = parent
		}
	}
	for filename := range files {
		clean := filepath.Clean(filename)
		if !filepath.IsAbs(clean) {
			identities[filename] = sourceIdentity{path: filepath.ToSlash(clean), namespace: sourceNamespaceRelative}
			continue
		}
		var relative string
		if mixedVolumes || root == "" {
			volume := strings.Trim(strings.TrimSuffix(filepath.ToSlash(filepath.VolumeName(clean)), ":"), "/")
			relative = strings.TrimLeft(filepath.ToSlash(strings.TrimPrefix(clean, filepath.VolumeName(clean))), "/")
			if volume != "" {
				relative = volume + "/" + relative
			}
		} else if value, err := filepath.Rel(root, clean); err == nil && value != "." && value != ".." && !strings.HasPrefix(value, ".."+string(filepath.Separator)) {
			relative = filepath.ToSlash(value)
		} else {
			relative = filepath.ToSlash(filepath.Base(clean))
		}
		identities[filename] = sourceIdentity{path: relative, namespace: sourceNamespaceAbsolute}
	}
	// Distinct caller-supplied names can clean to the same path. Give each
	// cleaned-path namespace group a stable rank derived from its original keys.
	groups := make(map[sourceIdentity][]string)
	for filename, identity := range identities {
		group := sourceIdentity{path: identity.path, namespace: identity.namespace}
		groups[group] = append(groups[group], filename)
	}
	for _, names := range groups {
		sort.Strings(names)
		for rank, filename := range names {
			identity := identities[filename]
			identity.aliasRank = rank
			identities[filename] = identity
		}
	}
	return identities
}

func applySourceIdentity(position sourcePosition, identity sourceIdentity) sourcePosition {
	position.path = identity.path
	position.namespace = identity.namespace
	position.aliasRank = identity.aliasRank
	return position
}

func sourcePositionLess(left, right sourcePosition) bool {
	if left.path != right.path {
		return left.path < right.path
	}
	if left.offset != right.offset {
		return left.offset < right.offset
	}
	if left.namespace != right.namespace {
		return left.namespace < right.namespace
	}
	return left.aliasRank < right.aliasRank
}

func sortDetectedCapabilities(items []DetectedCapability) {
	sort.SliceStable(items, func(i, j int) bool {
		left, right := items[i], items[j]
		if left.source != right.source {
			return sourcePositionLess(left.source, right.source)
		}
		if left.Capability != right.Capability {
			return left.Capability < right.Capability
		}
		if left.Evidence != right.Evidence {
			return left.Evidence < right.Evidence
		}
		if comparison := compareOriginKeys(left.orderToken, right.orderToken); comparison != 0 {
			return comparison < 0
		}
		if left.orderOrdinal != right.orderOrdinal {
			return left.orderOrdinal < right.orderOrdinal
		}
		return false
	})
}

func sortBannedConstructs(items []BannedConstruct) {
	sort.SliceStable(items, func(i, j int) bool {
		left, right := items[i], items[j]
		if left.source != right.source {
			return sourcePositionLess(left.source, right.source)
		}
		if left.Construct != right.Construct {
			return left.Construct < right.Construct
		}
		if left.Kind != right.Kind {
			return left.Kind < right.Kind
		}
		return false
	})
}

func sortAnalysisFindings(result *AnalysisResult) {
	sortDetectedCapabilities(result.Detected)
	sortBannedConstructs(result.Banned)
	sort.SliceStable(result.Violations, func(i, j int) bool {
		left, right := result.Violations[i], result.Violations[j]
		if left.source != right.source {
			return sourcePositionLess(left.source, right.source)
		}
		if left.Code != right.Code {
			return left.Code < right.Code
		}
		if left.sortPrimary != right.sortPrimary {
			return left.sortPrimary < right.sortPrimary
		}
		if left.sortSecondary != right.sortSecondary {
			return left.sortSecondary < right.sortSecondary
		}
		if comparison := compareOriginKeys(left.tokenOrder, right.tokenOrder); comparison != 0 {
			return comparison < 0
		}
		if left.ordinalOrder != right.ordinalOrder {
			return left.ordinalOrder < right.ordinalOrder
		}
		return false
	})
}
