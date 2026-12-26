package pilotgate

// Holding a package to its behaviour contract (KILN22 sections 5.1 and 10.4).
//
// A package may have one Warrant contract, at a path fixed by its name:
//
//	code/packages/<language>/<pkg>/        the package
//	code/specs/contracts/<pkg>/<pkg>.warrant  its contract, and no other file
//
// The contract lives outside the package and outside the judge, so the gate
// reads it from BOTH trees and the declared tests must stand for every block
// of each:
//
//	what a change does                          refused by
//	drops a block and its test                  base's copy (CWE-693)
//	drops the contract from the declarations    base's copy (CWE-693)
//	adds a block and no test for it             head's copy (CWE-693)
//	puts a link or a directory at the path      either copy (CWE-59)
//	declares another file under contracts/      input-outside-judge (CWE-22)
//
// The other way round, a test may be named by either copy: [basePrior] hands
// base's to the run.  So a block is removed in two changes, the contract first
// and its test second, and never both in one.
//
// The bytes are data: the pack reads block names from them and nothing in them
// runs.  Every diagnostic here is fixed text, apart from the package's name,
// so nothing a contract holds reaches the job's log.

import (
	"path"
	"slices"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
)

const contractsRoot = "code/specs/contracts"

// contractPath is the repository path of the contract of the package in dir.
func contractPath(dir string) string {
	name := path.Base(dir)
	return path.Join(contractsRoot, name, name+".warrant")
}

// contractInput is that path as a declaration of the package spells it.  A
// package directory is code/packages/<language>/<pkg>, three levels under
// code.
func contractInput(dir string) string {
	name := path.Base(dir)
	return "../../../specs/contracts/" + name + "/" + name + ".warrant"
}

// contractReader is a pack that can say whether declared tests stand for every
// block of a contract.
type contractReader interface {
	CoversContract(contract []byte, declared map[string]kp.Declared) (bool, error)
}

// declaresContract reports whether any action takes the contract as an input.
func declaresContract(got pilot.Inspection) bool {
	for _, d := range got.Declared {
		if slices.Contains(d.Inputs, contractInput(got.Dir)) {
			return true
		}
	}
	return false
}

// basePrior is base's copy of the package's contract, for the run to accept the
// names it holds.  It is empty when base tracks no file there; a copy that
// cannot be opened has already failed [contractRules] where it matters.
func basePrior(base Tree, pkg string) map[string][]byte {
	file := contractPath(path.Join("code/packages", pkg))
	tracked, err := base.Files("", nil)
	if err != nil || !slices.Contains(tracked, file) {
		return nil
	}
	data, err := read(base, file, maxFile)
	if err != nil {
		return nil
	}
	return map[string][]byte{file: data}
}

// contractRules applies when base or head declares the contract.  A package
// new at head, and a contract new at head, have no base copy to keep to.
func contractRules(v *Validation, name string, in Input, head, base pilot.Inspection) {
	declaredAtBase := declaresContract(base)
	if !declaredAtBase && !declaresContract(head) {
		return
	}
	// Planning stops before it picks a pack when the log and the tree disagree,
	// as they do for a link or a directory at a declared path.  The contract is
	// still read, so that the report names what is wrong with it.
	pack, ok := head.Pack.(contractReader)
	if !ok {
		pack, ok = base.Pack.(contractReader)
	}
	if !ok {
		v.fail("contract-unreadable", name+": the pack cannot read a contract")
		return
	}
	file := contractPath(head.Dir)
	baseFiles, err := in.Base.Files("", nil)
	if err != nil {
		v.fail("contract-unreadable", name+": the base tree cannot be listed")
		return
	}
	if declaredAtBase || slices.Contains(baseFiles, file) {
		contractCopy(v, name, "base", pack, in.Base, file, head.Declared)
	}
	contractCopy(v, name, "head", pack, in.Head, file, head.Declared)
}

// contractCopy holds the head's declared tests to one tree's contract.
//
// The path must be tracked exactly as written: a link standing where one of its
// directories should be is listed under the link's name, so it is not.  Open
// refuses a link at the path itself and anything that is not a regular file.
func contractCopy(v *Validation, name, side string, pack contractReader, tree Tree, file string,
	declared map[string]kp.Declared) {
	tracked, err := tree.Files("", nil)
	if err != nil || !slices.Contains(tracked, file) {
		v.fail("contract-unreadable", name+": the "+side+" copy of the contract is not a tracked file")
		return
	}
	data, err := read(tree, file, maxFile)
	if err != nil {
		v.fail("contract-unreadable", name+": the "+side+" copy of the contract cannot be opened as a regular file")
		return
	}
	covered, err := pack.CoversContract(data, declared)
	switch {
	case err != nil:
		v.fail("contract-unreadable", name+": the "+side+" copy of the contract cannot be read as a contract")
	case !covered:
		v.fail("contract-untested", name+": the "+side+" copy of the contract has a block that no declared test stands for")
	}
}
