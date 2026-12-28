// kernel.go — reading the Kernel section's dump files
//
// # Why dump files
//
// A kernel primitive (HostButton) has no .mil package, so there is nothing for
// mosaic-compile to preview. Instead the Rust tool mosaic-kit-dump renders each
// primitive through the recording kit and writes what it *means*: the semantic
// outline, the screen reader transcript and the checker's findings. Those files
// are committed under kernel/ and embedded in this binary.
//
//	kernel/roster.kroster     one line per primitive on the Rust roster
//	kernel/<Primitive>.kdump  that primitive's stories
//
// The format (version 1) is lines of TAB-separated fields in pure ASCII; every
// other character is written \u{hex}. It is documented at the top of
// code/packages/rust/mosaic-kit-dump/src/lib.rs.
//
// # The reader trusts nothing
//
// The files are committed, but a parser that assumes its input is good is how a
// bad file becomes a panic or a page that echoes it. So:
//
//   - every size and count is capped before it is used (CWE-400, CWE-770);
//   - anything unexpected is a *kernelDumpError: a file name, a line number and
//     a closed reason. It never carries a byte of the file (CWE-209);
//   - the files hold no paths, and the only names opened are roster.kroster and
//     <tag>.kdump where tag is letters and digits, through an fs.FS that cannot
//     leave its root (CWE-22).

package main

import (
	"bytes"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"unicode/utf8"
)

const (
	kernelRosterFile  = "roster.kroster"
	kernelDumpSuffix  = ".kdump"
	kernelDumpVersion = "1"

	// The writer's limits (mosaic-kit-dump), applied again by the reader.
	kernelMaxFileBytes = 256 * 1024
	kernelMaxLines     = 4096
	kernelMaxLineBytes = 64 * 1024
	// The longest field is a 4,096-character text (four bytes each at most)
	// and what a reader says after it.
	kernelMaxFieldBytes = 4*4096 + 96

	kernelMaxPrimitives = 64
	kernelMaxStories    = 32
	kernelMaxCases      = 32
	// A column of 100 children is 102 nodes and 100 lines said.
	kernelMaxNodes = 128
	kernelMaxSaid  = 128
	// The levels of the tree the recording kit mounts into (UI96).
	kernelMaxDepth    = 64
	kernelMaxFindings = 64
)

var (
	// A primitive's tag becomes part of a file name and a URL.
	kernelTagPattern = regexp.MustCompile(`^[A-Za-z][A-Za-z0-9]{0,63}$`)
	// A story id becomes part of a URL.
	kernelStoryPattern = regexp.MustCompile(`^[a-z0-9]{1,32}(-[a-z0-9]{1,32}){0,3}$`)
	// Roles, states, actions, provenance and finding names are closed words.
	kernelWordPattern  = regexp.MustCompile(`^[a-z][a-z-]{0,63}$`)
	kernelLevelPattern = regexp.MustCompile(`^[1-3]$`)
	// A comma list of states, or of kind:risk actions.
	kernelListPattern = regexp.MustCompile(`^[a-z][a-z:,-]{0,511}$`)
)

// kernelReason is why a dump was refused. The set is closed, so an error can
// never quote the file.
type kernelReason string

const (
	reasonTooLarge   kernelReason = "the file is too large"
	reasonTooMany    kernelReason = "too many lines, stories, cases or entries"
	reasonLineLong   kernelReason = "a line is too long"
	reasonFieldLong  kernelReason = "a field is too long"
	reasonNotASCII   kernelReason = "a byte that is not printable ASCII, TAB or newline"
	reasonEscape     kernelReason = "a malformed escape"
	reasonTruncated  kernelReason = "the file ends early"
	reasonVersion    kernelReason = "not a version 1 file of this kind"
	reasonSyntax     kernelReason = "an unexpected line or field"
	reasonCount      kernelReason = "the summary does not match the lines"
	reasonDuplicate  kernelReason = "a repeated entry"
	reasonUnreadable kernelReason = "the file cannot be read"
	reasonMissing    kernelReason = "a primitive on the roster has no Kernel entry"
	reasonUnexpected kernelReason = "a file that no primitive on the roster names"
	reasonEmpty      kernelReason = "no entries"
)

// kernelDumpError is the only error the loader returns. File is a name this
// server chose or one it has checked, never text from inside a file.
type kernelDumpError struct {
	File   string
	Line   int // 1-based; 0 when the error is about the whole file
	Reason kernelReason
}

func (e *kernelDumpError) Error() string {
	if e.Line > 0 {
		return fmt.Sprintf("kernel dump %s line %d: %s", e.File, e.Line, e.Reason)
	}
	return fmt.Sprintf("kernel dump %s: %s", e.File, e.Reason)
}

type kernelNode struct {
	Depth      int
	Role       string
	Provenance string // "-" when the node has no name
	Name       string
	States     string
	Actions    string
	Level      string // "1" to "3" for a heading with a level, else empty
}

type kernelFinding struct {
	Problem string
	Node    string // a node line number from 0, or "-"
}

type kernelCase struct {
	Title      string
	InputBytes int
	Input      string // the first characters of the input
	Refused    string // why the kit refused it; empty when it was mounted
	Nodes      []kernelNode
	Said       []string
	Findings   []kernelFinding
}

type kernelStory struct {
	ID    string
	Title string
	Cases []kernelCase
}

type kernelPrimitive struct {
	Tag     string
	Title   string
	Stories []kernelStory
}

// kernelBook is everything the Kernel section shows.
type kernelBook struct {
	Primitives []kernelPrimitive
}

func (b kernelBook) storyCount() int {
	n := 0
	for _, p := range b.Primitives {
		n += len(p.Stories)
	}
	return n
}

// find returns one story, or false.
func (b kernelBook) find(tag, id string) (kernelPrimitive, kernelStory, bool) {
	for _, p := range b.Primitives {
		if p.Tag != tag {
			continue
		}
		for _, s := range p.Stories {
			if s.ID == id {
				return p, s, true
			}
		}
	}
	return kernelPrimitive{}, kernelStory{}, false
}

// loadKernelBook reads the roster and every primitive's dump from fsys.
//
// It returns the entries that loaded and, joined, every problem: a missing
// entry, a bad file, a file nothing names. The server shows both; --check fails
// on any problem.
func loadKernelBook(fsys fs.FS) (kernelBook, error) {
	var book kernelBook
	if fsys == nil {
		return book, &kernelDumpError{File: kernelRosterFile, Reason: reasonUnreadable}
	}
	roster, err := loadKernelRoster(fsys)
	if err != nil {
		return book, err
	}
	var problems []error
	expected := map[string]bool{kernelRosterFile: true}
	for _, tag := range roster {
		name := tag + kernelDumpSuffix
		expected[name] = true
		data, err := readKernelFile(fsys, name)
		if err != nil {
			problems = append(problems, err)
			continue
		}
		primitive, err := parseKernelDump(name, tag, data)
		if err != nil {
			problems = append(problems, err)
			continue
		}
		book.Primitives = append(book.Primitives, primitive)
	}

	entries, err := fs.ReadDir(fsys, ".")
	if err != nil {
		problems = append(problems, &kernelDumpError{File: ".", Reason: reasonUnreadable})
	}
	var strays []string
	for _, entry := range entries {
		if !expected[entry.Name()] {
			// The name is a directory entry, not file content. It is quoted
			// and cut all the same before it reaches a terminal or a page.
			strays = append(strays, fmt.Sprintf("%.80q", entry.Name()))
		}
	}
	sort.Strings(strays)
	for i, name := range strays {
		if i == kernelMaxPrimitives {
			break
		}
		problems = append(problems, &kernelDumpError{File: name, Reason: reasonUnexpected})
	}
	return book, errors.Join(problems...)
}

func loadKernelRoster(fsys fs.FS) ([]string, error) {
	data, err := readKernelFile(fsys, kernelRosterFile)
	if err != nil {
		return nil, err
	}
	return parseKernelRoster(data)
}

// readKernelFile reads one file, never more than the cap plus one byte.
func readKernelFile(fsys fs.FS, name string) ([]byte, error) {
	f, err := fsys.Open(name)
	if errors.Is(err, fs.ErrNotExist) {
		return nil, &kernelDumpError{File: name, Reason: reasonMissing}
	}
	if err != nil {
		return nil, &kernelDumpError{File: name, Reason: reasonUnreadable}
	}
	defer f.Close() //nolint:errcheck
	data, err := io.ReadAll(io.LimitReader(f, kernelMaxFileBytes+1))
	if err != nil {
		return nil, &kernelDumpError{File: name, Reason: reasonUnreadable}
	}
	if len(data) > kernelMaxFileBytes {
		return nil, &kernelDumpError{File: name, Reason: reasonTooLarge}
	}
	return data, nil
}

// kernelLines walks a file line by line. The first failure sticks: after it,
// next returns nothing and err says what and where.
type kernelLines struct {
	file   string
	rest   []byte
	number int
	err    error
}

func (l *kernelLines) fail(reason kernelReason) {
	if l.err == nil {
		l.err = &kernelDumpError{File: l.file, Line: l.number, Reason: reason}
	}
}

// next returns the keyword and the decoded fields of the next line. A missing
// line is a truncated file: every caller is waiting for something.
func (l *kernelLines) next() (string, []string) {
	if l.err != nil {
		return "", nil
	}
	l.number++
	if l.number > kernelMaxLines {
		l.fail(reasonTooMany)
		return "", nil
	}
	end := bytes.IndexByte(l.rest, '\n')
	if end < 0 {
		l.fail(reasonTruncated)
		return "", nil
	}
	line := l.rest[:end]
	l.rest = l.rest[end+1:]
	if len(line) > kernelMaxLineBytes {
		l.fail(reasonLineLong)
		return "", nil
	}
	for _, b := range line {
		if b != '\t' && (b < ' ' || b > '~') {
			l.fail(reasonNotASCII)
			return "", nil
		}
	}
	parts := strings.Split(string(line), "\t")
	fields := parts[1:]
	for i, field := range fields {
		decoded, reason := unescapeKernelField(field)
		if reason != "" {
			l.fail(reason)
			return "", nil
		}
		fields[i] = decoded
	}
	return parts[0], fields
}

// unescapeKernelField decodes `\\` and `\u{hex}`. Nothing else is accepted.
func unescapeKernelField(field string) (string, kernelReason) {
	var out strings.Builder
	for i := 0; i < len(field); {
		switch {
		case field[i] != '\\':
			out.WriteByte(field[i])
			i++
		case strings.HasPrefix(field[i:], `\\`):
			out.WriteByte('\\')
			i += 2
		case strings.HasPrefix(field[i:], `\u{`):
			digits, _, closed := strings.Cut(field[i+3:min(len(field), i+3+7)], "}")
			if !closed || len(digits) == 0 || len(digits) > 6 {
				return "", reasonEscape
			}
			value, err := strconv.ParseUint(digits, 16, 32)
			if err != nil || !utf8.ValidRune(rune(value)) {
				return "", reasonEscape
			}
			out.WriteRune(rune(value))
			i += 3 + len(digits) + 1
		default:
			return "", reasonEscape
		}
		if out.Len() > kernelMaxFieldBytes {
			return "", reasonFieldLong
		}
	}
	return out.String(), ""
}

// header reads the first line, which must name this kind of file and version 1.
func (l *kernelLines) header(kind string) {
	keyword, fields := l.next()
	if l.err == nil && (keyword != kind || len(fields) != 1 || fields[0] != kernelDumpVersion) {
		l.fail(reasonVersion)
	}
}

// finish checks that `end` was the last line.
func (l *kernelLines) finish() error {
	if l.err == nil && len(l.rest) != 0 {
		l.number++
		l.fail(reasonSyntax)
	}
	return l.err
}

func parseKernelRoster(data []byte) ([]string, error) {
	l := &kernelLines{file: kernelRosterFile, rest: data}
	l.header("mosaic-kernel-roster")
	var roster []string
	seen := map[string]bool{}
	for l.err == nil {
		keyword, fields := l.next()
		switch {
		case l.err != nil:
		case keyword == "end" && len(fields) == 0:
			if len(roster) == 0 {
				l.fail(reasonEmpty)
			}
			if err := l.finish(); err != nil {
				return nil, err
			}
			return roster, nil
		case keyword != "primitive" || len(fields) != 1 || !kernelTagPattern.MatchString(fields[0]):
			l.fail(reasonSyntax)
		case seen[fields[0]]:
			l.fail(reasonDuplicate)
		case len(roster) == kernelMaxPrimitives:
			l.fail(reasonTooMany)
		default:
			seen[fields[0]] = true
			roster = append(roster, fields[0])
		}
	}
	return nil, l.err
}

// parseKernelDump reads one primitive. tag is the roster's, and the file must
// agree with it.
func parseKernelDump(file, tag string, data []byte) (kernelPrimitive, error) {
	l := &kernelLines{file: file, rest: data}
	l.header("mosaic-kernel-dump")
	primitive := kernelPrimitive{Tag: tag}
	keyword, fields := l.next()
	if l.err == nil && (keyword != "primitive" || len(fields) != 2 || fields[0] != tag || fields[1] == "") {
		l.fail(reasonSyntax)
	}
	if l.err != nil {
		return kernelPrimitive{}, l.err
	}
	primitive.Title = fields[1]

	seen := map[string]bool{}
	for l.err == nil {
		keyword, fields := l.next()
		switch {
		case l.err != nil:
		case keyword == "end" && len(fields) == 0:
			if len(primitive.Stories) == 0 {
				l.fail(reasonEmpty)
			}
			if err := l.finish(); err != nil {
				return kernelPrimitive{}, err
			}
			return primitive, nil
		case keyword != "story" || len(fields) != 2 || !kernelStoryPattern.MatchString(fields[0]) || fields[1] == "":
			l.fail(reasonSyntax)
		case seen[fields[0]]:
			l.fail(reasonDuplicate)
		case len(primitive.Stories) == kernelMaxStories:
			l.fail(reasonTooMany)
		default:
			seen[fields[0]] = true
			story := kernelStory{ID: fields[0], Title: fields[1]}
			story.Cases = l.cases()
			primitive.Stories = append(primitive.Stories, story)
		}
	}
	return kernelPrimitive{}, l.err
}

// cases reads the cases of a story, up to and including `endstory`.
func (l *kernelLines) cases() []kernelCase {
	var cases []kernelCase
	for l.err == nil {
		keyword, fields := l.next()
		switch {
		case l.err != nil:
		case keyword == "endstory" && len(fields) == 0:
			if len(cases) == 0 {
				l.fail(reasonEmpty)
			}
			return cases
		case keyword != "case" || len(fields) != 1 || fields[0] == "":
			l.fail(reasonSyntax)
		case len(cases) == kernelMaxCases:
			l.fail(reasonTooMany)
		default:
			c := kernelCase{Title: fields[0]}
			l.caseBody(&c)
			cases = append(cases, c)
		}
	}
	return nil
}

// caseBody reads the input line, then either one `refused` line or the screen:
// nodes, what is said, findings and a summary that counts them. It ends after
// `endcase`.
func (l *kernelLines) caseBody(c *kernelCase) {
	keyword, fields := l.next()
	if l.err == nil && (keyword != "input" || len(fields) != 2) {
		l.fail(reasonSyntax)
	}
	if l.err != nil {
		return
	}
	size, err := strconv.Atoi(fields[0])
	if err != nil || size < 0 {
		l.fail(reasonSyntax)
		return
	}
	c.InputBytes, c.Input = size, fields[1]

	summarised := false
	for l.err == nil {
		keyword, fields := l.next()
		screen := len(c.Nodes)+len(c.Said)+len(c.Findings) > 0
		switch {
		case l.err != nil:
		case keyword == "endcase" && len(fields) == 0:
			if c.Refused == "" && !summarised {
				l.fail(reasonTruncated)
			}
			return
		case summarised || c.Refused != "":
			l.fail(reasonSyntax)
		case keyword == "refused" && len(fields) == 1 && fields[0] != "" && !screen:
			c.Refused = fields[0]
		case keyword == "node" && (len(fields) == 6 || len(fields) == 7) && len(c.Said)+len(c.Findings) == 0:
			l.node(c, fields)
		case keyword == "say" && len(fields) == 1 && len(c.Findings) == 0:
			if len(c.Said) == kernelMaxSaid {
				l.fail(reasonTooMany)
			}
			c.Said = append(c.Said, fields[0])
		case keyword == "finding" && len(fields) == 2 && kernelWordPattern.MatchString(fields[0]):
			if len(c.Findings) == kernelMaxFindings {
				l.fail(reasonTooMany)
			}
			if at, err := strconv.Atoi(fields[1]); fields[1] != "-" && (err != nil || at < 0 || at >= len(c.Nodes)) {
				l.fail(reasonSyntax)
			}
			c.Findings = append(c.Findings, kernelFinding{Problem: fields[0], Node: fields[1]})
		case keyword == "summary" && len(fields) == 3:
			want := []string{strconv.Itoa(len(c.Nodes)), strconv.Itoa(len(c.Said)), strconv.Itoa(len(c.Findings))}
			if len(c.Nodes) == 0 || fields[0] != want[0] || fields[1] != want[1] || fields[2] != want[2] {
				l.fail(reasonCount)
			}
			summarised = true
		default:
			l.fail(reasonSyntax)
		}
	}
}

func (l *kernelLines) node(c *kernelCase, fields []string) {
	depth, err := strconv.Atoi(fields[0])
	listed := func(s string) bool { return s == "-" || kernelListPattern.MatchString(s) }
	named := kernelWordPattern.MatchString(fields[2])
	// The seventh field is written for a heading only, and is its level.
	level := ""
	if len(fields) == 7 {
		level = fields[6]
		if fields[1] != "heading" || !kernelLevelPattern.MatchString(level) {
			l.fail(reasonSyntax)
			return
		}
	}
	switch {
	case len(c.Nodes) == kernelMaxNodes:
		l.fail(reasonTooMany)
	case err != nil || depth < 0 || depth >= kernelMaxDepth,
		!kernelWordPattern.MatchString(fields[1]),
		!named && (fields[2] != "-" || fields[3] != ""),
		!listed(fields[4]), !listed(fields[5]):
		l.fail(reasonSyntax)
	default:
		c.Nodes = append(c.Nodes, kernelNode{
			Depth: depth, Role: fields[1], Provenance: fields[2],
			Name: fields[3], States: fields[4], Actions: fields[5], Level: level,
		})
	}
}
