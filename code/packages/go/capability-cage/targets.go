// targets.go holds the closed target grammars of Spec 13 for the device
// categories and for the fs "web-storage:<name>" form.
//
// Most targets are paths, hosts or names that the categories interpret for
// themselves. Device targets are different: each has a small fixed shape, and a
// string outside that shape is an error rather than a narrower or wider grant.
//
//	audio, gpu               "default", a label, or "*"
//	clipboard, notification  "default"
//	bluetooth                "service:<uuid>", a label, or "*"
//	hid                      "<vid>:<pid>", "usage:<page>:<id>", or "*"
//	serial                   a label, "COM<n>", or a /dev/ path or glob
//	fs "web-storage:<name>"  read and write only
//
// A label is chosen by the application ("studio-monitors"). It can hold no
// "/", "\\", ":" or "*", so it can never be mistaken for a path, a host:port or a
// pattern.

package capabilitycage

import (
	"regexp"
	"strings"
)

const webStoragePrefix = "web-storage:"

// Go's "$" matches only at the very end of the text (there is no multi-line
// flag here), so a trailing newline cannot slip past these patterns.
var (
	labelTarget      = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9._-]*$`)
	serviceTarget    = regexp.MustCompile(`^service:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`)
	hidTarget        = regexp.MustCompile(`^(usage:)?[0-9a-f]{4}:[0-9a-f]{4}$`)
	webStorageTarget = regexp.MustCompile(`^web-storage:[A-Za-z0-9._-]+$`)
	devSegment       = regexp.MustCompile(`^[A-Za-z0-9._-]+$`)
	devGlobSegment   = regexp.MustCompile(`^(tty|cu\.)[A-Za-z0-9._-]+\*([A-Za-z0-9._-]+\*)*[A-Za-z0-9._-]*$`)
)

// isDeviceCategory reports whether category is one of the seven Spec 13 device
// categories.
func isDeviceCategory(category string) bool {
	switch category {
	case "audio", "clipboard", "gpu", "serial", "bluetooth", "hid", "notification":
		return true
	}
	return false
}

// validTarget reports whether target fits the grammar of (category, action).
// Categories without a closed grammar accept any target here.
func validTarget(category, action, target string) bool {
	isLabel := labelTarget.MatchString(target) && target != "default"
	switch category {
	case "audio", "gpu":
		return target == "*" || labelTarget.MatchString(target)
	case "clipboard", "notification":
		return target == "default"
	case "bluetooth":
		return target == "*" || isLabel || serviceTarget.MatchString(target)
	case "hid":
		return target == "*" || hidTarget.MatchString(target)
	case "serial":
		// "COM<n>" is itself label-shaped, so it needs no case of its own.
		return isLabel || validSerialPath(target)
	case "fs":
		if strings.HasPrefix(target, webStoragePrefix) {
			return (action == "read" || action == "write") &&
				webStorageTarget.MatchString(target)
		}
	}
	return true
}

// validSerialPath accepts an absolute /dev/ path, or one whose final segment is
// a restricted glob such as "ttyUSB*".
func validSerialPath(target string) bool {
	if !strings.HasPrefix(target, "/dev/") {
		return false
	}
	segments := strings.Split(strings.TrimPrefix(target, "/dev/"), "/")
	last := len(segments) - 1
	for i, segment := range segments {
		if segment == "." || segment == ".." {
			return false
		}
		if devSegment.MatchString(segment) {
			continue
		}
		if i != last || !devGlobSegment.MatchString(segment) {
			return false
		}
	}
	return true
}
