package npm

// Which code units of a script ran, from the runtime's raw block coverage
// (KILN22 section 4.5).
//
// Each process under NODE_V8_COVERAGE writes one JSON file:
//
//	{"result": [ {"url": "file:///.../lz77.js", "functions": [
//	    {"functionName": "f", "ranges": [
//	        {"startOffset": 0,  "endOffset": 90, "count": 3},   <- the function
//	        {"startOffset": 40, "endOffset": 60, "count": 0}    <- a block in it
//	    ]} ]} ]}
//
// Offsets count UTF-16 code units of the script's text, as JavaScript strings
// do.  Ranges nest like brackets, and the innermost one holding a unit gives
// that unit's count:
//
//	offset   0          40        60          90
//	         |----------- count 3 -------------|
//	                    |- count 0 -|
//	ran?     yes yes yes no  no  no  yes yes yes
//
// One process's answer is not the whole run's: a unit ran if it ran in any of
// them.
//
// These files are written by the processes under test, so nothing in them is
// trusted beyond what the lcov records are (both come from the same
// directory).  Every size is bounded, and a shape that is not understood is an
// error.

import (
	"bytes"
	"cmp"
	"encoding/json"
	"errors"
	"io"
	"net/url"
	"path"
	"slices"
	"strconv"
	"strings"
)

// The bounds of section 4.5.
const (
	maxRangeFiles = 256
	maxRangeBytes = 64 << 20
	maxScripts    = 100_000
	maxFunctions  = 1_000_000
	maxRanges     = 2_000_000
	// How deeply a value that is skipped may nest.  The values the runtime
	// writes there need a handful of levels.
	maxSkipDepth = 64
)

type v8Range struct{ Start, End, Count int }

type v8Function struct {
	Name   string
	Ranges []v8Range
}

type v8Script struct {
	URL       string
	Functions []v8Function
}

// coverageReader walks one raw coverage file token by token, so that every
// limit is applied before what it limits is held in memory.  Decoding a file
// into structures first would let 64 MiB of "{}," allocate gigabytes before
// anything was counted.
//
// It reads as strictly as strict.go does: a key is spelled exactly, appears
// once, and is one the runtime writes.
type coverageReader struct {
	d    *json.Decoder
	want map[string]bool
	out  map[string][]v8Script
	// What has been met so far, in all files.
	scripts, functions, ranges int
}

var errShape = errors.New("an unexpected token")

// open reads the opening bracket of a list or an object.
func (c *coverageReader) open(bracket json.Delim) error {
	t, err := c.d.Token()
	if err == nil && t != bracket {
		err = errShape
	}
	return err
}

// object reads an object whose keys are among known, calling value for each.
// Each known key has one bit, so a repeated one is seen without keeping them.
func (c *coverageReader) object(known []string, value func(key string) error) error {
	if err := c.open('{'); err != nil {
		return err
	}
	seen := 0
	for c.d.More() {
		t, err := c.d.Token()
		if err != nil {
			return err
		}
		key, ok := t.(string)
		at := slices.Index(known, key)
		if !ok || at < 0 {
			return errors.New("the key " + clip(key) + " is not one the runtime writes")
		}
		if seen&(1<<at) != 0 {
			return errors.New("the key " + key + " appears twice")
		}
		seen |= 1 << at
		if err := value(key); err != nil {
			return err
		}
	}
	_, err := c.d.Token()
	return err
}

// list reads a list, calling item for each element, and counts the elements
// against a limit on the way.
func (c *coverageReader) list(count *int, limit int, what string, item func() error) error {
	if err := c.open('['); err != nil {
		return err
	}
	for c.d.More() {
		if *count++; *count > limit {
			return errors.New("there are more than " + strconv.Itoa(limit) + " " + what)
		}
		if err := item(); err != nil {
			return err
		}
	}
	_, err := c.d.Token()
	return err
}

// skip reads past one value of any shape, keeping none of it.
//
// "Keeping none of it" is not the same as costing nothing: the JSON decoder
// remembers every bracket still open, so 64 MiB of "[" cost it gigabytes.
// Nesting is therefore bounded, and checked as each bracket opens.  The depth
// is that of the skipped value itself: "[1]" is 1 deep.
func (c *coverageReader) skip() error {
	depth := 0
	for {
		t, err := c.d.Token()
		if err != nil {
			return err
		}
		switch t {
		case json.Delim('['), json.Delim('{'):
			if depth++; depth > maxSkipDepth {
				return errors.New("a value nests more than " + strconv.Itoa(maxSkipDepth) + " deep")
			}
		case json.Delim(']'), json.Delim('}'):
			depth--
		}
		if depth == 0 {
			return nil
		}
	}
}

func (c *coverageReader) text(into *string) error {
	t, err := c.d.Token()
	s, ok := t.(string)
	if err == nil && !ok {
		err = errShape
	}
	*into = s
	return err
}

func (c *coverageReader) number(into *int) error {
	t, err := c.d.Token()
	if err != nil {
		return err
	}
	n, ok := t.(json.Number)
	if !ok {
		return errShape
	}
	*into, err = strconv.Atoi(n.String())
	return err
}

var (
	fileKeys     = []string{"result", "timestamp", "source-map-cache"}
	scriptKeys   = []string{"scriptId", "url", "functions"}
	functionKeys = []string{"functionName", "ranges", "isBlockCoverage"}
	rangeKeys    = []string{"startOffset", "endOffset", "count"}
)

func (c *coverageReader) function() (v8Function, error) {
	var f v8Function
	err := c.object(functionKeys, func(key string) error {
		switch key {
		case "functionName":
			return c.text(&f.Name)
		case "ranges":
			return c.list(&c.ranges, maxRanges, "ranges", func() error {
				var r v8Range
				err := c.object(rangeKeys, func(key string) error {
					switch key {
					case "startOffset":
						return c.number(&r.Start)
					case "endOffset":
						return c.number(&r.End)
					}
					return c.number(&r.Count)
				})
				f.Ranges = append(f.Ranges, r)
				return err
			})
		}
		return c.skip()
	})
	return f, err
}

// script reads one script, and keeps it only if it is wanted.
func (c *coverageReader) script() error {
	var s v8Script
	err := c.object(scriptKeys, func(key string) error {
		switch key {
		case "url":
			return c.text(&s.URL)
		case "functions":
			return c.list(&c.functions, maxFunctions, "functions", func() error {
				f, err := c.function()
				s.Functions = append(s.Functions, f)
				return err
			})
		}
		return c.skip()
	})
	if at, ok := filePath(s.URL); err == nil && ok && c.want[at] {
		c.out[at] = append(c.out[at], s)
	}
	return err
}

func (c *coverageReader) file(data []byte) error {
	c.d = json.NewDecoder(bytes.NewReader(data))
	c.d.UseNumber()
	result := false
	err := c.object(fileKeys, func(key string) error {
		if key != "result" {
			return c.skip()
		}
		result = true
		return c.list(&c.scripts, maxScripts, "scripts", c.script)
	})
	if err == nil && !result {
		return errors.New("a raw coverage file has no result list")
	}
	if err == nil {
		if _, more := c.d.Token(); more != io.EOF {
			err = errors.New("data after the document")
		}
	}
	if err != nil {
		return errors.New("a raw coverage file is not JSON of the expected shape: " + clip(err.Error()))
	}
	return nil
}

// readRanges decodes every coverage file and keeps the entries whose script is
// one of want (file paths), by path.  The limits cover all of the files.
func readRanges(files [][]byte, want map[string]bool) (map[string][]v8Script, error) {
	if len(files) == 0 {
		return nil, errors.New("no raw coverage was written")
	}
	if len(files) > maxRangeFiles {
		return nil, errors.New("there are more than " + strconv.Itoa(maxRangeFiles) + " raw coverage files")
	}
	size := 0
	for _, f := range files {
		size += len(f)
	}
	if size > maxRangeBytes {
		return nil, errors.New("the raw coverage is larger than " + strconv.Itoa(maxRangeBytes) + " bytes")
	}
	c := coverageReader{want: want, out: map[string][]v8Script{}}
	for _, data := range files {
		if err := c.file(data); err != nil {
			return nil, err
		}
	}
	return c.out, nil
}

// filePath is the path a file: URL names.
func filePath(raw string) (string, bool) {
	u, err := url.Parse(raw)
	if err != nil || u.Scheme != "file" || u.Host != "" || u.RawQuery != "" || u.Fragment != "" {
		return "", false
	}
	return drive(u.Path), true
}

// scriptPath is where the runtime will say it loaded rel from, under the
// directory the run used.  It takes both kinds of separator, since the
// directory is spelled as the host spells paths.
func scriptPath(workDir, rel string) string {
	dir := strings.ReplaceAll(workDir, `\`, "/")
	if !strings.HasPrefix(dir, "/") {
		dir = "/" + dir // "C:/x" is "/C:/x" in a URL
	}
	return drive(path.Join(dir, rel))
}

// drive lower-cases a drive letter, which tools spell either way.
func drive(p string) string {
	if len(p) > 2 && p[0] == '/' && p[2] == ':' {
		return "/" + strings.ToLower(p[1:2]) + p[2:]
	}
	return p
}

// funcKey names one function of a script.
type funcKey struct {
	name       string
	start, end int
}

// executed merges every entry for one script of length code units.  ran[i]
// says whether unit i ran in some process, and uncalled lists the functions no
// process called, in order.
//
// The work is a sort and one pass over the ranges of each entry, then one pass
// over the script: never (ranges x length).
func executed(entries []v8Script, length int) (ran []bool, uncalled []funcKey, err error) {
	// delta is a difference array: +1 where a run of executed units starts and
	// -1 where it ends, so that its running sum is positive exactly on them.
	delta := make([]int, length+1)
	calls := map[funcKey]int{}
	for _, s := range entries {
		var all []v8Range
		whole := false
		for _, f := range s.Functions {
			if len(f.Ranges) == 0 {
				return nil, nil, errors.New("a function has no range")
			}
			for _, r := range f.Ranges {
				if r.Start < 0 || r.End < r.Start || r.End > length || r.Count < 0 {
					return nil, nil, errors.New("a range does not fit the script of " + strconv.Itoa(length) + " code units")
				}
				whole = whole || (r.Start == 0 && r.End == length)
				if r.End > r.Start {
					all = append(all, r)
				}
			}
			first := f.Ranges[0]
			key := funcKey{f.Name, first.Start, first.End}
			calls[key] = max(calls[key], first.Count)
		}
		// The module itself covers its whole text.  Without that, these offsets
		// are of some other script.
		if !whole {
			return nil, nil, errors.New("no range is the whole script of " + strconv.Itoa(length) + " code units")
		}
		if err := sweep(all, delta); err != nil {
			return nil, nil, err
		}
	}
	ran = make([]bool, length)
	for i, depth := 0, 0; i < length; i++ {
		depth += delta[i]
		ran[i] = depth > 0
	}
	for key, n := range calls {
		if n == 0 {
			uncalled = append(uncalled, key)
		}
	}
	slices.SortFunc(uncalled, func(a, b funcKey) int {
		return cmp.Or(cmp.Compare(a.start, b.start), cmp.Compare(a.end, b.end), cmp.Compare(a.name, b.name))
	})
	return ran, uncalled, nil
}

// sweep turns one entry's nested ranges into executed runs.
//
// Sorted by start, outer before inner, the ranges are read like brackets with
// a stack: the top of the stack is the innermost range open at pos.  Two
// ranges with the same extent become one with the smaller count, so that
// doubt reads as "did not run".
func sweep(all []v8Range, delta []int) error {
	slices.SortFunc(all, func(a, b v8Range) int {
		return cmp.Or(cmp.Compare(a.Start, b.Start), cmp.Compare(b.End, a.End), cmp.Compare(a.Count, b.Count))
	})
	var stack []v8Range
	pos := 0
	// emit accounts for [pos, to) under the innermost open range.
	emit := func(to int) {
		if to > pos && len(stack) > 0 && stack[len(stack)-1].Count > 0 {
			delta[pos]++
			delta[to]--
		}
		pos = max(pos, to)
	}
	closeUpTo := func(at int) {
		for len(stack) > 0 && stack[len(stack)-1].End <= at {
			emit(stack[len(stack)-1].End)
			stack = stack[:len(stack)-1]
		}
	}
	for i, r := range all {
		if i > 0 && r.Start == all[i-1].Start && r.End == all[i-1].End {
			continue // sorted: the first had the smallest count
		}
		closeUpTo(r.Start)
		emit(r.Start)
		if len(stack) > 0 && r.End > stack[len(stack)-1].End {
			return errors.New("two ranges overlap without nesting")
		}
		stack = append(stack, r)
	}
	closeUpTo(len(delta))
	return nil
}
