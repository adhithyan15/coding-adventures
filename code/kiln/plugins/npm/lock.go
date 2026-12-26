package npm

// The lockfile is what makes the dependency directory a known thing: every
// package in it comes from the one registry and is checked against a SHA-512,
// or is a link to a sibling the manifest takes from a directory.  The install
// refuses anything else.
//
// The install does what the lockfile says, so the lockfile is where to check
// the outcome.  However a manifest managed to say it, a "file:" dependency's
// name must end up as a link to its directory and as nothing else:
//
//	node_modules/tb                 {"resolved":"../tb","link":true}   required
//	node_modules/tb                 {"version":"6.6.6",...}            refused
//	node_modules/x/node_modules/tb  anything                           refused
//	node_modules/TB                 anything                           refused
//	node_modules/y                  {"resolved":"../tb","link":true}   refused

import (
	"errors"
	"path"
	"regexp"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

const registry = "https://registry.npmjs.org/"

var (
	sha512  = regexp.MustCompile(`^sha512-[A-Za-z0-9+/]+={0,2}$`)
	version = regexp.MustCompile(`^[0-9A-Za-z][0-9A-Za-z.+-]*$`)
)

// installed is a place in the dependency directory: one package name, or
// several nested.  The names may have capitals, as old registry names do, but
// only ASCII, so that folding their case is all that can make two equal.
var installed = regexp.MustCompile(`^node_modules/` + anyName + `(/node_modules/` + anyName + `)*$`)

const anyName = `(@[A-Za-z0-9~_-][A-Za-z0-9._~-]*/)?[A-Za-z0-9~_-][A-Za-z0-9._~-]*`

// tarball is the registry's address for one version of a package, scoped or
// not.
func tarball(name, version string) string {
	return registry + name + "/-/" + path.Base(name) + "-" + version + ".tgz"
}

// checkLock holds one lockfile to the registry and to the siblings.  own maps
// each "file:" dependency of the manifest beside the lockfile to its
// directory: each must be linked.  root does the same for the package being
// built, whose names a sibling's lockfile may not give to anything else.
func checkLock(read kp.Reader, name string, own, root map[string]string) error {
	bad := func(detail string) error { return errors.New("lockfile-unenforceable: " + name + ": " + detail) }
	o, err := readObject(read, name)
	if err != nil {
		return err
	}
	if err := onlyKeys(o, "name", "version", "lockfileVersion", "requires", "packages"); err != nil {
		return bad(err.Error())
	}
	if v, ok := o["lockfileVersion"].(interface{ String() string }); !ok || v.String() != "3" {
		return bad("the lockfile version must be 3")
	}
	packages, ok := o["packages"].(object)
	if !ok {
		return bad("there are no packages")
	}
	siblings := map[string]string{} // dependency name -> its directory
	linked := map[string]bool{}
	for _, names := range []map[string]string{root, own} {
		for dependency, dir := range names {
			siblings[dependency], linked[dir] = dir, true
		}
	}
	for _, key := range sortedKeys(packages) {
		if key == "" || linked[key] {
			continue // the package itself, or a sibling's own description
		}
		within := key
		for dir := range linked {
			if rest, ok := strings.CutPrefix(key, dir+"/"); ok {
				within = rest
			}
		}
		if !installed.MatchString(within) {
			return bad(clip(key) + " is outside the dependency directory")
		}
		entry, ok := packages[key].(object)
		if !ok {
			return bad(clip(key) + " is not an entry")
		}
		if err := exactKeys(entry, "name", "version", "resolved", "integrity", "link", "inBundle"); err != nil {
			return bad(err.Error())
		}
		// The entry's name is where it is installed.
		at := within[strings.LastIndex(within, "node_modules/")+len("node_modules/"):]
		resolved, _ := entry["resolved"].(string)
		dir, sibling := siblings[strings.ToLower(at)]
		link, isLink := entry["link"]
		if sibling || isLink {
			// One shape is allowed, so that nothing else can stand for a
			// sibling and a sibling can stand for nothing else.
			if !sibling || key != "node_modules/"+at || siblings[at] != dir ||
				len(entry) != 2 || link != true || resolved != dir {
				return bad("an entry is not the link of a file: dependency under its own name")
			}
			continue
		}
		integrity, _ := entry["integrity"].(string)
		// An alias, which installs one package under another's name, is
		// refused.
		if other, present := entry["name"]; present && other != at {
			return bad(clip(key) + " is an alias for another package")
		}
		release, _ := entry["version"].(string)
		if !version.MatchString(release) || resolved != tarball(at, release) {
			return bad(clip(key) + " does not come from " + registry + " under its own name and version")
		}
		if !sha512.MatchString(integrity) {
			return bad(clip(key) + " has no single sha512 integrity")
		}
	}
	for dependency := range own {
		if _, present := packages["node_modules/"+dependency]; !present {
			return bad("a file: dependency is not linked")
		}
	}
	return nil
}
