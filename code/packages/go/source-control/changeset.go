// Package sourcecontrol is the change port (KILN19): one narrow interface
// that answers "which paths changed between two revisions?", with nothing in
// it that belongs to any particular storage system.
//
// # The idea in one picture
//
//	build tool ──▶ ChangeProvider ──┬──▶ git adapter        (go/source-control-git)
//	                                ├──▶ a Mercurial adapter, a Google Drive
//	                                │    adapter, anything that can answer
//	                                ├──▶ ChangeList          (a list someone handed over)
//	                                └──▶ simulated           (tests only)
//
// The caller never learns where the answer came from. It cannot, because
// nothing in this package's types carries a trace of the source.
//
// # Leaving nothing for callers to come to depend on (Hyrum's Law)
//
// "With enough users, every observable behaviour of a system will be
// depended on by somebody." So this package makes as little as possible
// observable:
//
//   - **Revisions are opaque.** A Revision is a token the caller got from
//     somewhere (a command line, CI) and hands back unread. This package
//     never parses revision syntax. Each adapter decides what its own
//     revisions look like.
//   - **Three kinds of change, and no more.** Added, Modified, Deleted.
//     Renames, copies and type changes are things some systems track and
//     others do not, so adapters translate them. A rename becomes a
//     deletion plus an addition.
//   - **One canonical answer.** NewChangeSet sorts by path, merges
//     duplicates, and validates every path. Two adapters that agree on
//     what changed therefore produce identical values, whatever order or
//     duplication their storage reports.
//   - **Fields are hidden.** A ChangeSet can be read only through methods
//     that return copies, so no caller can depend on, or alter, how it is
//     stored.
//   - **Branch on outcomes, not messages.** ChangesOrEverything reports why
//     it fell back as a closed enum. Error text is for logs and may change.
//
// # Doubt means "everything changed"
//
// A change set is used to skip work, so a path wrongly left out could skip
// a test. ChangesOrEverything turns every error, timeout or invalid answer
// into "everything changed". A failure costs time, never correctness.
package sourcecontrol

import (
	"sort"
	"strings"
	"unicode"
	"unicode/utf8"
)

// Kind says how a path changed. There are deliberately only three.
type Kind uint8

const (
	Added    Kind = iota + 1 // the path did not exist before
	Modified                 // the path exists on both sides and differs
	Deleted                  // the path no longer exists
)

// String gives the kind's stable word (see tokens.go).
func (k Kind) String() string {
	switch k {
	case Added:
		return wordAdded
	case Modified:
		return wordModified
	case Deleted:
		return wordDeleted
	}
	return unknownCode
}

// wordKind reads a kind word back (the inverse of String).
func wordKind(w string) (Kind, bool) {
	switch w {
	case wordAdded:
		return Added, true
	case wordModified:
		return Modified, true
	case wordDeleted:
		return Deleted, true
	}
	return 0, false
}

// Change is one changed path.
type Change struct {
	Path string
	Kind Kind
}

// ChangeSet is the answer to "what changed?": either everything, or an exact
// list of changes, sorted by path with one entry per path. Its fields are
// hidden; build one with NewChangeSet or EverythingChanged.
//
// The zero value is the precise empty answer: nothing changed.
type ChangeSet struct {
	everything bool
	changes    []Change
}

// EverythingChanged is the fail-closed answer.
func EverythingChanged() ChangeSet { return ChangeSet{everything: true} }

// IsEverything reports whether the answer is "everything changed".
func (c ChangeSet) IsEverything() bool { return c.everything }

// Changes returns a copy of the changes, sorted by path. It is empty when
// IsEverything is true.
func (c ChangeSet) Changes() []Change { return append([]Change(nil), c.changes...) }

// Paths returns a copy of the changed paths, sorted.
func (c ChangeSet) Paths() []string {
	out := make([]string, len(c.changes))
	for i, ch := range c.changes {
		out[i] = ch.Path
	}
	return out
}

// Len is the number of changed paths (0 for "everything").
func (c ChangeSet) Len() int { return len(c.changes) }

// Limits bounds what is accepted. Every field must be positive.
type Limits struct {
	MaxChanges   int // most changes in one answer
	MaxPathBytes int // longest path
	MaxInput     int // most bytes an adapter reads from its source
}

// DefaultLimits returns generous defaults that still refuse a runaway answer.
func DefaultLimits() Limits {
	return Limits{MaxChanges: 1 << 20, MaxPathBytes: 4096, MaxInput: 64 << 20}
}

// Valid reports whether every limit is positive.
func (l Limits) Valid() bool { return l.MaxChanges > 0 && l.MaxPathBytes > 0 && l.MaxInput > 0 }

// ValidatePath checks one repository-relative path and returns the rule it
// breaks, or ProblemNone if it is acceptable. Paths use "/" whatever the
// host is.
//
//	"code/a.go"      ok
//	""               ProblemEmptyPath
//	"/etc/passwd"    ProblemAbsolutePath
//	"a/../b"         ProblemDotSegment
//	"a//b"           ProblemEmptySegment
//	`a\b`            ProblemBackslash
//	"a\nb"           ProblemControlCharacter
//	"C:x"            ProblemColon (a drive letter or stream on Windows)
//
// A path must also mean the same file on every operating system, because
// a build may check the tree out on Windows or macOS. These are refused
// with ProblemNotPortable:
//
//	"a./b", "a /b"   a segment ending in a dot or space (Windows drops it)
//	"nul.txt"        a Windows device name, in any case, with any extension
//	"a?b", "a|b"     a character Windows forbids: < > " | ? *
//	"CODE~1/x"       ~ and a digit: could be a Windows short name for
//	                 another directory
//	"e\u0301"        a combining mark, Hangul jamo, or a character whose
//	                 normal form is another character (OHM SIGN, CJK
//	                 compatibility ideographs): signs that the name is not
//	                 in NFC, so macOS may treat it as another name. This is
//	                 a cheap table, not full normalization: consumers on a
//	                 normalizing host still compare normalized (KILN19 §3).
//	"a\u200cb"       an invisible format character (macOS ignores some)
//
// Two paths that differ only in letter case are both accepted: whether
// they alias depends on the host, so consumers that map paths to packages
// on a case-insensitive host must compare without case (KILN19 §3).
//
// Refusing a path is safe: ChangesOrEverything turns the refusal into
// "everything changed".
func ValidatePath(p string, maxBytes int) Problem {
	switch {
	case p == "":
		return ProblemEmptyPath
	case len(p) > maxBytes:
		return ProblemPathTooLong
	case !utf8.ValidString(p):
		return ProblemPathNotUTF8
	case p[0] == '/':
		return ProblemAbsolutePath
	}
	for i := 0; i < len(p); i++ {
		switch c := p[i]; {
		case c < 0x20 || c == 0x7f:
			return ProblemControlCharacter
		case c == '\\':
			return ProblemBackslash
		case c == ':':
			return ProblemColon
		}
	}
	for _, seg := range strings.Split(p, "/") {
		switch seg {
		case "":
			return ProblemEmptySegment
		case ".", "..":
			return ProblemDotSegment
		}
		if !portableSegment(seg) {
			return ProblemNotPortable
		}
	}
	return ProblemNone
}

// portableSegment applies the rules above to one non-empty segment.
func portableSegment(seg string) bool {
	if last := seg[len(seg)-1]; last == '.' || last == ' ' {
		return false
	}
	if strings.ContainsAny(seg, windowsIllegal) {
		return false
	}
	base, _, _ := strings.Cut(seg, ".")
	base = strings.TrimRight(base, " ")
	for _, name := range reservedNames {
		if strings.EqualFold(base, name) {
			return false
		}
	}
	for i := 0; i+1 < len(seg); i++ {
		if seg[i] == '~' && seg[i+1] >= '0' && seg[i+1] <= '9' {
			return false
		}
	}
	for _, r := range seg {
		if unicode.In(r, unicode.Mn, unicode.Me, unicode.Cf) || notNFC(r) {
			return false
		}
	}
	return true
}

// notNFC reports characters that never appear in NFC text, or that
// combine into a precomposed character, without needing normalization
// tables: Hangul conjoining jamo, and the compatibility singletons that
// normalize to a different character.
func notNFC(r rune) bool {
	switch {
	case r >= 0x1100 && r <= 0x11FF, // Hangul jamo
		r >= 0xA960 && r <= 0xA97F,            // Hangul jamo extended-A
		r >= 0xD7B0 && r <= 0xD7FF,            // Hangul jamo extended-B
		r == 0x2126, r == 0x212A, r == 0x212B, // OHM, KELVIN, ANGSTROM signs
		r == 0x0340, r == 0x0341, r == 0x0343, r == 0x0374, r == 0x037E, r == 0x0387,
		r >= 0xF900 && r <= 0xFAFF,   // CJK compatibility ideographs
		r >= 0x2F800 && r <= 0x2FA1F: // CJK compatibility ideographs supplement
		return true
	}
	return false
}

// NewChangeSet validates changes and returns the canonical change set.
//
// Canonical means sorted by path with one entry per path. When a path
// appears more than once, the entries are merged by what they mean:
//
//	same kind twice      → that kind
//	any two other kinds  → modified (for example, a deletion and an
//	                       addition of one path: it was replaced)
//
// Merging this way means two adapters that see the same history produce
// the same value, however their storage reports it.
//
// A refusal is an *Error whose Index is the offending change's position.
func NewChangeSet(changes []Change, limits Limits) (ChangeSet, error) {
	if !limits.Valid() {
		return ChangeSet{}, fail(ProblemInvalidLimits, -1)
	}
	if len(changes) > limits.MaxChanges {
		return ChangeSet{}, fail(ProblemTooManyChanges, -1)
	}
	for i, ch := range changes {
		if ch.Kind < Added || ch.Kind > Deleted {
			return ChangeSet{}, fail(ProblemUnknownKind, i)
		}
		if p := ValidatePath(ch.Path, limits.MaxPathBytes); p != ProblemNone {
			return ChangeSet{}, fail(p, i)
		}
	}
	sorted := append([]Change(nil), changes...)
	sort.SliceStable(sorted, func(i, j int) bool { return sorted[i].Path < sorted[j].Path })
	out := make([]Change, 0, len(sorted))
	for _, ch := range sorted {
		if n := len(out); n > 0 && out[n-1].Path == ch.Path {
			if out[n-1].Kind != ch.Kind {
				out[n-1].Kind = Modified
			}
			continue
		}
		out = append(out, ch)
	}
	return ChangeSet{changes: out}, nil
}
