package pilotgate

// Holding the test tooling to base (KILN22 section 5.1, decision P18).
//
// [Overlay] takes every path under a judge prefix from base.  That is only
// worth something if the tooling an action uses is AT one of those paths, so
// three ways round it are closed:
//
//	what head does                                         refused as
//	adds Test-Bootstrap/..., which macOS and Windows       judge-path-alias
//	  stage over base's test-bootstrap/... (CWE-427)
//	declares ../elsewhere/... as an input or an output,    input-outside-judge
//	  which puts a head directory beside the package
//	  in the action's tree (CWE-22); the one exception
//	  is an input that is the package's own contract,
//	  which [contractRules] holds to base
//	takes a base tooling dependency from another           dependency-outside-judge,
//	  directory, or from a registry (CWE-427)              dependency-replaced
//
// What stays open: the package is head's, its tests included, and a test may
// import whatever the package itself holds.

import (
	"errors"
	"path"
	"strings"
	"unicode/utf8"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
)

// underJudge reports whether a repository path is one the judge serves,
// spelled exactly.
func underJudge(name string, prefixes []string) bool {
	return Overlay{Prefixes: prefixes}.fromBase(name)
}

// fileSystemName is a path as a forgiving file system may read it: Windows
// drops the dots and spaces that end a name.
func fileSystemName(name string) string {
	parts := strings.Split(name, "/")
	for i, p := range parts {
		parts[i] = strings.TrimRight(p, ". ")
	}
	return strings.Join(parts, "/")
}

// hasFoldPrefix is strings.HasPrefix under Unicode case folding, which also
// covers letters such as the long s that fold to ASCII ones.
func hasFoldPrefix(name, prefix string) bool {
	end := 0
	for range utf8.RuneCountInString(prefix) {
		_, size := utf8.DecodeRuneInString(name[end:])
		if size == 0 {
			return false
		}
		end += size
	}
	return strings.EqualFold(name[:end], prefix)
}

// judgeAliases are the head files that are not under a judge prefix as
// spelled, and could be once a file system has read the name.  A short name of
// Windows ("TEST-B~1") cannot be worked out from here, so a "~" beside a judge
// path is refused outright.
func judgeAliases(files, prefixes []string) []string {
	var out []string
	for _, f := range files {
		if underJudge(f, prefixes) {
			continue
		}
		read := fileSystemName(f)
		for _, p := range prefixes {
			beside := path.Dir(strings.TrimSuffix(p, "/")) + "/"
			short := false
			if hasFoldPrefix(read, beside) {
				next, _, _ := strings.Cut(read[len(beside):], "/")
				short = strings.Contains(next, "~")
			}
			// The added "/" catches a file or link that stands where a
			// directory of the judge does.
			if short || hasFoldPrefix(read+"/", p) {
				out = append(out, f)
				break
			}
		}
	}
	return out
}

// contractAliases are the head files that are not the contract as spelled and
// could be once a file system has read the name: the whole path in another
// spelling, a file or link standing where the contract or one of its
// directories is, or a "~" name (a Windows short name) standing where the
// contract or any directory from "contracts" down could be.
func contractAliases(files []string, contract string) []string {
	parts := strings.Split(contract, "/")
	var out []string
	for _, f := range files {
		if f == contract {
			continue
		}
		read := strings.Split(fileSystemName(f), "/")
		same := 0
		for same < len(parts) && same < len(read) && strings.EqualFold(read[same], parts[same]) {
			same++
		}
		short := same >= len(parts)-3 && same < len(parts) && same < len(read) && strings.Contains(read[same], "~")
		if same == len(parts) || same == len(read) || short {
			out = append(out, f)
		}
	}
	return out
}

// stagedRules holds what an action's tree can hold besides the package itself
// to the judge's sources and the package's one contract.  Only declared inputs
// and outputs are staged.
//
// The contract is let in as an input only, spelled exactly, and not into a
// "dep:" action: a pack may add files beside an outside input of one of those.
func stagedRules(v *Validation, name string, prefixes []string, got pilot.Inspection) {
	contract := contractInput(got.Dir)
	for _, action := range sortedDeclared(got.Declared) {
		d := got.Declared[action]
		for listed, list := range [][]string{d.Inputs, d.Outputs} {
			for _, rel := range list {
				if listed == 0 && rel == contract && !strings.HasPrefix(action, "dep:") {
					continue
				}
				full := path.Join(got.Dir, rel)
				if !strings.HasPrefix(full, got.Dir+"/") && !underJudge(full, prefixes) {
					v.fail("input-outside-judge", name+": "+action+" names "+rel+
						", which is neither the package's nor the judge's")
				}
			}
		}
	}
}

// packageReader is a pack's view of one package directory of a tree.
type packageReader struct {
	tree Tree
	dir  string
}

func (r packageReader) ReadFile(name string) ([]byte, error) {
	return read(r.tree, path.Join(r.dir, name), maxFile)
}

func (packageReader) Glob(string) ([]string, error) {
	return nil, errors.New("the gate reads a manifest by name")
}

// toolingRules holds the package's directory dependencies to the judge, and
// keeps the ones base had.  Which file says so is for the pack to know.
func toolingRules(v *Validation, name string, in Input, head Tree, got pilot.Inspection) {
	pack, ok := got.Pack.(kp.LocalDependent)
	if !ok {
		v.fail("dependency-outside-judge", name+": the pack cannot say what the package depends on")
		return
	}
	prefixes := JudgeSources(in.Packs)
	now, err := pack.LocalDependencies(packageReader{head, got.Dir})
	if err != nil {
		v.fail("marker-stale", name+": "+err.Error())
		return
	}
	for _, dep := range sortedKeys(now) {
		if !underJudge(path.Join(got.Dir, now[dep])+"/", prefixes) {
			v.fail("dependency-outside-judge", name+": "+dep+" comes from "+now[dep]+", which is not the judge's")
		}
	}
	// A package that is new at head has no base manifest to keep to.
	tracked, err := in.Base.Files("", nil)
	if err == nil && !anyUnder(tracked, got.Dir) {
		return
	}
	var before map[string]string
	if err == nil {
		before, err = pack.LocalDependencies(packageReader{in.Base, got.Dir})
	}
	if err != nil {
		v.fail("marker-stale", name+" at base: "+err.Error())
		return
	}
	for _, dep := range sortedKeys(before) {
		if now[dep] != before[dep] {
			v.fail("dependency-replaced", name+": "+dep+" came from "+before[dep]+" and no longer does")
		}
	}
}

func anyUnder(files []string, dir string) bool {
	for _, f := range files {
		if strings.HasPrefix(f, dir+"/") {
			return true
		}
	}
	return false
}
