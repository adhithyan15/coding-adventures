package validator

// Retired Kiln packages (KILN22 sections 8.1 and 8.3).
//
// A package moves from this build tool to Kiln one step at a time, and says
// where it is in a marker file, code/kiln/owners/<language>/<name>.json:
//
//	marker state   BUILD     who builds it        orphan root without a BUILD?
//	------------   -------   ------------------   -----------------------------
//	(no marker)    present   this tool            yes: refused
//	shadow         present   this tool, Kiln too  yes: refused
//	native         present   Kiln, BUILD beside   yes: refused
//	retired        absent    Kiln only            no: accepted
//
// So exactly one state excuses a missing BUILD file.  Everything that is not a
// well-formed marker saying "retired" (no file, a misspelled field, a repeated
// one, another package's name, a link) leaves the root refused, as before.
//
// What a marker may do to a pull request (one state step at a time, no BUILD
// beside "retired", a marker for a missing package) is `kiln pilot validate`'s
// to judge, from a binary built from the base commit.  This tool only answers
// the one question above.

import (
	"bytes"
	"encoding/json"
	"io"
	"path/filepath"
	"strings"
)

const (
	kilnOwnersDirectory = "code/kiln/owners"
	maxKilnMarkerBytes  = 64 << 10
)

// kilnRetired reports whether rootPath (code/packages/<language>/<name>) has a
// readable marker that names it and says "retired".  Every failure answers
// false, which keeps the root refused.
func kilnRetired(repoRoot, rootPath string) bool {
	name, ok := strings.CutPrefix(rootPath, "code/packages/")
	if !ok {
		return false
	}
	language, _, ok := strings.Cut(name, "/")
	if !ok {
		return false
	}
	// The directory is opened the stable way first, so a linked directory
	// cannot stand in for the owners tree.
	directory, exists, err := openStableDirectory(repoRoot, kilnOwnersDirectory+"/"+language)
	if err != nil || !exists {
		return false
	}
	if err := directory.Close(); err != nil {
		return false
	}
	path := filepath.Join(repoRoot, filepath.FromSlash(kilnOwnersDirectory+"/"+name+".json"))
	data, exists, err := readStableRegularFile(path, maxKilnMarkerBytes)
	if err != nil || !exists {
		return false
	}
	fields, ok := uniqueJSONFields(data)
	return ok && fields["schema"] == "kiln-owner/1" &&
		fields["package"] == name && fields["state"] == "retired"
}

// uniqueJSONFields reads one JSON object and returns its string fields, keyed
// by their exact spelling.  It refuses a repeated key and trailing data: Go's
// ordinary decoder would let a second "state" replace the first, and would
// accept "State" for "state".
func uniqueJSONFields(data []byte) (map[string]string, bool) {
	decoder := json.NewDecoder(bytes.NewReader(data))
	if token, err := decoder.Token(); err != nil || token != json.Delim('{') {
		return nil, false
	}
	seen := map[string]bool{}
	fields := map[string]string{}
	for decoder.More() {
		token, err := decoder.Token()
		if err != nil {
			return nil, false
		}
		key, ok := token.(string)
		if !ok || seen[key] {
			return nil, false
		}
		seen[key] = true
		var value any
		if err := decoder.Decode(&value); err != nil {
			return nil, false
		}
		if text, ok := value.(string); ok {
			fields[key] = text
		}
	}
	if _, err := decoder.Token(); err != nil {
		return nil, false
	}
	if _, err := decoder.Token(); err != io.EOF {
		return nil, false
	}
	return fields, true
}

// withoutRetiredRoots drops the "this root has no BUILD" diagnostic for roots
// whose marker says retired.  Only that code: an empty BUILD file, a stale
// exemption and every other diagnostic stand, because a retired package has no
// BUILD file of any kind.
//
// This is applied to the repository scan and not to the shared snapshot
// contract (ValidateOrphanPackageRootSnapshot), which other implementations
// replay from fixtures that know nothing about markers.
func withoutRetiredRoots(repoRoot string, result OrphanPackageValidationResult) OrphanPackageValidationResult {
	kept := make([]OrphanPackageDiagnostic, 0, len(result.Diagnostics))
	for _, diagnostic := range result.Diagnostics {
		if diagnostic.Code == "ORPHAN_PACKAGE_ROOT_UNLISTED" && kilnRetired(repoRoot, diagnostic.Path) {
			continue
		}
		kept = append(kept, diagnostic)
	}
	result.Diagnostics = kept
	result.Valid = len(kept) == 0
	return result
}
