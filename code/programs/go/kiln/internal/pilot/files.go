package pilot

// Every file is accounted for.  The change log declares each file of the
// package: as an input of an action, or with an "@file:" record saying it is
// kept or removed.  Nothing is inferred from a pattern or from what a compiler
// happens to reach, so a file cannot arrive or vanish unnoticed.

import (
	"regexp"
	"sort"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// The change log's own files need no record, in exactly these shapes; nothing
// else under its directory is let off.
var logFile = regexp.MustCompile(`^CHANGELOG\.d/(kiln-[0-9a-f]{64}\.json|pilot/(run|revoke)-[0-9a-f]{64}\.json|_meta\.md|[0-9]+-[A-Za-z0-9_.-]+\.md)$`)

// fileRoles reads the "@file:" records: the role of each declared path, and
// the set of tombstoned ones.
func fileRoles(state State) (roles map[string]string, tombstoned map[string]bool) {
	roles, tombstoned = map[string]string{}, map[string]bool{}
	for key, value := range state.Values {
		name, ok := strings.CutPrefix(key, filePrefix)
		switch {
		case !ok:
		case value == nil:
			tombstoned[name] = true
		default:
			roles[name] = value.(map[string]any)["role"].(string) // Replay validated the shape.
		}
	}
	return roles, tombstoned
}

// account compares the declarations with the tracked files.  dir is the
// package's repository path; tracked is every tracked file of the repository;
// regular reports whether one of them is an ordinary file, not a link.
func account(dir string, tracked []string, declared map[string]kp.Declared, roles map[string]string,
	tombstoned map[string]bool, regular func(string) bool) ([]kp.Failure, error) {
	named := map[string]bool{} // repository paths declared to exist
	for _, d := range declared {
		for _, in := range d.Inputs {
			full, err := within(dir, in)
			if err != nil {
				return nil, err
			}
			named[full] = true
		}
	}
	for name := range roles {
		named[dir+"/"+name] = true
	}
	var out []kp.Failure
	present := map[string]bool{}
	for _, f := range tracked {
		present[f] = true
		rel, ours := strings.CutPrefix(f, dir+"/")
		if !ours {
			continue
		}
		_, live := roles[rel]
		switch {
		case tombstoned[rel]:
			out = append(out, kp.Failure{Code: "tombstoned-file-present", Detail: rel})
		case !live && !logFile.MatchString(rel):
			out = append(out, kp.Failure{Code: "undeclared-file", Detail: rel})
		}
	}
	for f := range named {
		if !present[f] || !regular(f) {
			out = append(out, kp.Failure{Code: "declared-file-missing", Detail: f})
		}
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Code+out[i].Detail < out[j].Code+out[j].Detail })
	return out, nil
}
