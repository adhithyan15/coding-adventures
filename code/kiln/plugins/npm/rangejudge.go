package npm

// The range judge (KILN22 section 4.5).
//
// The line, branch and function floors of judge.go do not grow with the amount
// of code: a large block that never runs, written on one line of a called
// function, is one covered line and one branch.  This judge asks instead how
// much of each source ran, from the runtime's block ranges (v8ranges.go),
// taken back to the TypeScript through the compiler's map (sourcemap.go).
//
// # The unit
//
// The map names positions in the source, one for each piece of syntax the
// compiler wrote out.  They do not depend on layout, comments or types, so
// they measure code, not text:
//
//	source      if (x > 5) { a(); b(); c(); }      return x;
//	positions   ^   ^   ^    ^    ^    ^           ^      ^
//	ran?        yes yes yes  no   no   no          yes    yes   -> 5 of 8
//
// A position is covered only if V8 reports everything generated from it as
// executed.  That is not always the same as having run: skipped code with no
// counter of its own, such as what follows a call that throws, takes the
// enclosing count and reads as covered, however much of it there is (KILN22
// section 4.5, "What it still does not show").  Generated code that the map
// does not account for counts against the file.
//
// It only ever adds failures: the other floors are judged as before.

import (
	"errors"
	"path"
	"slices"
	"sort"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf16"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

const (
	// rangeDir is the directory, in the run's scratch space, the runtime
	// writes its raw coverage to.
	rangeDir      = "v8-coverage"
	rangeVariable = "NODE_V8_COVERAGE"

	mapDirective = "//# sourceMappingURL="

	// shown is how many uncovered places a failure names.
	shown = 5
)

// builtPaths are the compiled file and map of a source under outDir.
func builtPaths(out, source string) (js, sourceMap string) {
	js = out + "/" + strings.TrimSuffix(source, ".ts") + ".js"
	return js, js + ".map"
}

// builtReader serves the bytes captured before the tests ran.
type builtReader struct{ files map[string][]byte }

func (b builtReader) ReadFile(name string) ([]byte, error) {
	data, ok := b.files[name]
	switch {
	case !ok:
		return nil, errors.New(name + " was not built")
	case len(data) > maxBuiltBytes:
		return nil, errors.New(name + " is larger than " + strconv.Itoa(maxBuiltBytes) + " bytes")
	}
	return data, nil
}

func (builtReader) Glob(string) ([]string, error) { return nil, nil }

// compiledSource is one source that has to be measured.
type compiledSource struct{ source, js, sourceMap, script string }

// judgeRanges holds every declared source but the barrel to the range rules.
func judgeRanges(v *kp.Verdict, a kp.Action, r kp.TestRunResult, read kp.Reader) {
	unreadable := func(detail string) { v.Fail("range-unreadable", detail) }
	// The output directory the run compiled with (npm.go, test), so that a
	// source is matched to exactly its own built file.
	cfg, err := parseConfig(read, "tsconfig."+a.Name+".json")
	if err != nil {
		unreadable(err.Error())
		return
	}
	var sources []compiledSource
	want := map[string]bool{}
	for _, f := range a.Inputs {
		if !strings.HasPrefix(f, "src/") || !isSource(f) || f == barrel {
			continue
		}
		js, sourceMap := builtPaths(cfg.OutDir, f)
		s := compiledSource{source: f, js: js, sourceMap: sourceMap}
		if !contains(a.BuiltFiles, js) || !contains(a.BuiltFiles, sourceMap) || r.WorkDir == "" {
			unreadable(f + " has no built file to measure")
			continue
		}
		s.script = scriptPath(r.WorkDir, s.js)
		sources, want[s.script] = append(sources, s), true
	}
	if len(sources) == 0 {
		return // judgeCoverage already refuses a run with nothing to measure
	}
	scripts, err := readRanges(r.Ranges, want)
	if err != nil {
		unreadable(err.Error())
		return
	}
	for _, s := range sources {
		entries := scripts[s.script]
		if len(entries) == 0 {
			v.Fail("range-not-measured", s.source+" was loaded by no process")
			continue
		}
		m, err := measure(s, entries, builtReader{r.Built}, read)
		if err != nil {
			unreadable(s.source + ": " + err.Error())
			continue
		}
		reportRanges(v, s.source, m)
	}
}

// reportRanges turns one file's measurement into coverage and failures.
func reportRanges(v *kp.Verdict, source string, m measurement) {
	for i := range v.Coverage {
		if v.Coverage[i].File == source {
			v.Coverage[i].Range = hundredths(m.covered, m.total)
		}
	}
	for _, f := range m.uncalled {
		v.Fail("range-uncalled-function", source+": never called: "+f)
	}
	switch {
	case m.total == 0 && !m.empty:
		v.Fail("range-not-measured", source+" has code and no mapped position")
	case m.total > 0 && !enough(m.covered, m.total):
		v.Fail("range-coverage", source+" is below 95% range coverage: "+strconv.Itoa(m.covered)+" of "+
			strconv.Itoa(m.total)+" positions ran; not run at "+strings.Join(m.missed, ", "))
	}
}

// position is a place in the source, both numbers from 0.
type position struct{ line, col int }

// measurement is what one source came to.
type measurement struct {
	covered, total int
	missed         []string // the first few places that did not run
	uncalled       []string
	empty          bool // the built file holds no code at all
}

// units splits a text into lines of UTF-16 code units, and says where each
// line starts, counting its line end.
func units(text []uint16) (lines [][]uint16, starts []int) {
	start := 0
	for i := 0; i <= len(text); i++ {
		if i < len(text) && text[i] != '\n' {
			continue
		}
		line := text[start:i]
		if n := len(line); n > 0 && line[n-1] == '\r' {
			line = line[:n-1]
		}
		lines, starts = append(lines, line), append(starts, start)
		start = i + 1
	}
	return lines, starts
}

func isSpace(u uint16) bool { return unicode.IsSpace(rune(u)) }

// code drops what is not code from the front of [from, to) of a line: white
// space and whole comments.  open says a block comment was left unclosed.
func code(line []uint16, from, to int) (at int, open bool) {
	for from < to {
		switch {
		case isSpace(line[from]):
			from++
		case from+1 < to && line[from] == '/' && line[from+1] == '/':
			return to, false
		case from+1 < to && line[from] == '/' && line[from+1] == '*':
			end := closeOfComment(line, from+2, to)
			if end < 0 {
				return to, true
			}
			from = end
		default:
			return from, false
		}
	}
	return to, false
}

// closeOfComment is the unit after the first "*/" in [from, to), or -1.
func closeOfComment(line []uint16, from, to int) int {
	for i := from; i+1 < to; i++ {
		if line[i] == '*' && line[i+1] == '/' {
			return i + 2
		}
	}
	return -1
}

// onlyPunctuation reports whether [from, to) does nothing by itself.
func onlyPunctuation(line []uint16, from, to int) bool {
	for _, u := range line[from:to] {
		if !isSpace(u) && !strings.ContainsRune("{}();,", rune(u)) {
			return false
		}
	}
	return true
}

// mayQuote reports whether text holds a character that could open a string or
// a regular expression.
func mayQuote(text []uint16) bool {
	return slices.ContainsFunc(text, func(u uint16) bool { return strings.ContainsRune("\"'`/", rune(u)) })
}

// quoteScan answers, for one line, "may there be a string or a pattern before
// unit at?"  Asking by rescanning line[:at] after every run of text costs the
// square of the line's length (a 200 KiB line without a quote, such as the
// inside of a template literal, took half a minute).  The answer only ever
// goes from no to yes as at grows, so each unit is looked at once:
//
//	line     a b c " x " d
//	scanned  ----->|                 found = false
//	then     ------------>|          found = true, and stays true
//
// One value serves the whole line, so the many stretches a map can cut a line
// into share the work too.  at must not go backwards, which measure's ordered
// columns ensure; an earlier at would be answered for the furthest one seen,
// which errs towards counting text.
type quoteScan struct {
	line    []uint16
	scanned int
	found   bool
}

func (q *quoteScan) before(at int) bool {
	if !q.found && at > q.scanned {
		q.found, q.scanned = mayQuote(q.line[q.scanned:at]), at
	}
	return q.found
}

// allRan reports whether every unit of [from, to) that is not white space ran.
func allRan(line []uint16, ran []bool, start, from, to int) bool {
	for i := from; i < to; i++ {
		if !isSpace(line[i]) && !ran[start+i] {
			return false
		}
	}
	return true
}

// measure maps what ran in one built file back to its source.
func measure(s compiledSource, entries []v8Script, built, read kp.Reader) (measurement, error) {
	var m measurement
	js, err := built.ReadFile(s.js)
	if err != nil {
		return m, err
	}
	// The same rule as for sources, so that every tool sees the same lines and
	// the same units.
	if err := sourceText(s.js, js); err != nil {
		return m, err
	}
	trimmed := strings.TrimRight(string(js), "\r\n")
	if !strings.HasSuffix(trimmed, "\n"+mapDirective+path.Base(s.sourceMap)) &&
		trimmed != mapDirective+path.Base(s.sourceMap) {
		return m, errors.New(s.js + " does not end by naming its own map")
	}
	mapData, err := built.ReadFile(s.sourceMap)
	if err != nil {
		return m, err
	}
	mapped, err := readMap(mapOnly{s.sourceMap, mapData}, s.sourceMap, s.source)
	if err != nil {
		return m, err
	}
	source, err := read.ReadFile(s.source)
	if err != nil {
		return m, err
	}
	sourceLines, _ := units(utf16.Encode([]rune(string(source))))
	text := utf16.Encode([]rune(string(js)))
	lines, starts := units(text)
	ran, uncalled, err := executed(entries, len(text))
	if err != nil {
		return m, err
	}
	if len(mapped) > len(lines) {
		return m, errors.New(s.sourceMap + " has more lines than " + s.js)
	}

	covered := map[position]bool{} // every position, and whether all of it ran
	var order []position           // the positions, as first met
	unmapped := 0                  // unexecuted runs the map does not account for
	var rest []string              // every code line, for "empty"
	inComment := false             // inside a block comment a segment opened
	// loose accounts for text no segment covers.  quotes is the line's, and is
	// shared by every call for that line.
	loose := func(n, from, to int, quotes *quoteScan) {
		line := lines[n]
		if inComment {
			end := closeOfComment(line, from, to)
			if end < 0 {
				return
			}
			from, inComment = end, false
		}
		at, _ := code(line, from, to)
		for at < to {
			end := at
			for end < to && !isSpace(line[end]) {
				end++
			}
			if !onlyPunctuation(line, at, end) && !allRan(line, ran, starts[n], at, end) {
				unmapped++
				if len(m.missed) < shown {
					m.missed = append(m.missed, s.js+":"+strconv.Itoa(n+1)+":"+strconv.Itoa(at+1)+" (unmapped)")
				}
			}
			for at = end; at < to && isSpace(line[at]); at++ {
			}
			// A comment after code is dropped only where the text before it
			// cannot hold a string or a pattern that merely looks like one.
			// Otherwise it counts, which can only add uncovered text.
			if !quotes.before(at) {
				at, _ = code(line, at, to)
			}
		}
	}
	for n, line := range lines {
		var segments []segment
		if n < len(mapped) {
			segments = mapped[n]
		}
		if at, _ := code(line, 0, len(line)); at < len(line) {
			rest = append(rest, strings.TrimSpace(string(utf16.Decode(line[at:]))))
		}
		done := 0
		quotes := &quoteScan{line: line}
		for i, seg := range segments {
			end := len(line)
			if i+1 < len(segments) {
				end = segments[i+1].col
			}
			if seg.col < done || seg.col > len(line) || end < seg.col || end > len(line) {
				return m, errors.New(s.sourceMap + " has a column outside its line, or out of order")
			}
			if i == 0 {
				loose(n, 0, seg.col, quotes)
			}
			done = seg.col
			inComment = false
			if !seg.mapped {
				loose(n, seg.col, end, quotes)
				continue
			}
			if seg.line >= len(sourceLines) || seg.srcCol > len(sourceLines[seg.line]) {
				return m, errors.New(s.sourceMap + " names a position outside " + s.source)
			}
			at, open := code(line, seg.col, end)
			inComment = open
			if at >= end || onlyPunctuation(line, at, end) {
				continue
			}
			p := position{seg.line, seg.srcCol}
			was, seen := covered[p]
			if !seen {
				order, was = append(order, p), true
			}
			covered[p] = was && allRan(line, ran, starts[n], at, end)
		}
		if len(segments) == 0 {
			loose(n, 0, len(line), quotes)
		}
	}
	for _, p := range order {
		if covered[p] {
			m.covered++
		} else if len(m.missed) < shown {
			m.missed = append(m.missed, s.source+":"+strconv.Itoa(p.line+1)+":"+strconv.Itoa(p.col+1))
		}
	}
	m.total = len(order) + unmapped
	m.empty = len(rest) == 0 || (len(rest) == 1 && rest[0] == "export {};")
	// Only the first few are named, so the report stays small however many
	// there are.
	for _, f := range uncalled[:min(len(uncalled), shown)] {
		name := f.name
		if name == "" {
			name = "(anonymous)"
		}
		at := sort.SearchInts(starts, f.start+1) - 1 // the line holding f.start
		where := s.js + ":" + strconv.Itoa(at+1)
		if at < len(mapped) {
			for _, seg := range mapped[at] {
				if seg.mapped && starts[at]+seg.col >= f.start {
					where = s.source + ":" + strconv.Itoa(seg.line+1)
					break
				}
			}
		}
		m.uncalled = append(m.uncalled, clip(name)+" at "+where)
	}
	if n := len(uncalled) - shown; n > 0 {
		m.uncalled = append(m.uncalled, "and "+strconv.Itoa(n)+" more")
	}
	return m, nil
}

// mapOnly is a Reader of the one captured map, for the strict JSON reader.
type mapOnly struct {
	name string
	data []byte
}

func (m mapOnly) ReadFile(name string) ([]byte, error) {
	if name != m.name {
		return nil, errors.New(name + ": not captured")
	}
	return m.data, nil
}

func (mapOnly) Glob(string) ([]string, error) { return nil, nil }
