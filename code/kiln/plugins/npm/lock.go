package npm

// The lockfile is what makes the dependency directory a known thing: every
// package in it comes from the one registry and is checked against a SHA-512.
// The install refuses anything else.

import (
	"errors"
	"regexp"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

const registry = "https://registry.npmjs.org/"

var sha512 = regexp.MustCompile(`^sha512-[A-Za-z0-9+/]+={0,2}$`)

// checkLock holds one lockfile to the registry.  siblings are the directories
// the manifest names as "file:" dependencies: the only places a link may go.
func checkLock(read kp.Reader, name string, siblings map[string]string) error {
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
	linked := map[string]bool{}
	for _, dir := range siblings {
		linked[dir] = true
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
		if !strings.HasPrefix(within, "node_modules/") || strings.Contains(within+"/", "/../") {
			return bad(clip(key) + " is outside the dependency directory")
		}
		entry, ok := packages[key].(object)
		if !ok {
			return bad(clip(key) + " is not an entry")
		}
		if err := exactKeys(entry, "resolved", "integrity", "link", "inBundle"); err != nil {
			return bad(err.Error())
		}
		resolved, _ := entry["resolved"].(string)
		if link, present := entry["link"]; present {
			if link != true || !linked[resolved] {
				return bad(clip(key) + " is a link to something that is not a declared sibling")
			}
			continue
		}
		integrity, _ := entry["integrity"].(string)
		if !strings.HasPrefix(resolved, registry) || strings.Contains(resolved, "..") {
			return bad(clip(key) + " does not come from " + registry)
		}
		if !sha512.MatchString(integrity) {
			return bad(clip(key) + " has no single sha512 integrity")
		}
	}
	return nil
}
