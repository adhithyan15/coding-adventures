package pilot

// Looking at a package without running it.  The validator (KILN22 section 8.2)
// needs what the change log declares, and whether the tree agrees with it.

import kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"

// Inspection is what planning found, before anything ran.
type Inspection struct {
	// Dir is the package's repository path.
	Dir string
	// Tracked is every tracked file of the repository.
	Tracked []string
	// Pack is the pack that claimed the package.
	Pack kp.Pack
	// Declared are the declared actions, by name.
	Declared map[string]kp.Declared
	// Roles is every declared file of the package and its role.
	Roles map[string]string
	// Unaccounted are files the log and the tree disagree about (section 3.6).
	Unaccounted []kp.Failure
}

// Inspect plans a package and runs nothing: no command, no tool probe.  A
// package that cannot be planned (no manifest, no declarations) is an error.
func Inspect(c Config) (Inspection, error) {
	p, err := plan(c)
	if err != nil {
		return Inspection{}, err
	}
	return Inspection{Dir: p.dir, Pack: p.pack, Tracked: p.tracked, Declared: p.declared, Roles: p.roles,
		Unaccounted: p.unaccounted}, nil
}
