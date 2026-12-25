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
	"cmp"
	"encoding/json"
	"errors"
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
	maxRanges     = 2_000_000
)

type v8Range struct {
	Start int `json:"startOffset"`
	End   int `json:"endOffset"`
	Count int `json:"count"`
}

type v8Function struct {
	Name   string    `json:"functionName"`
	Ranges []v8Range `json:"ranges"`
}

type v8Script struct {
	URL       string       `json:"url"`
	Functions []v8Function `json:"functions"`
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
	out := map[string][]v8Script{}
	ranges := 0
	for _, data := range files {
		var doc struct {
			Result []v8Script `json:"result"`
		}
		if err := json.Unmarshal(data, &doc); err != nil {
			return nil, errors.New("a raw coverage file is not JSON of the expected shape: " + clip(err.Error()))
		}
		if doc.Result == nil {
			return nil, errors.New("a raw coverage file has no result list")
		}
		for _, s := range doc.Result {
			for _, f := range s.Functions {
				ranges += len(f.Ranges)
			}
			if ranges > maxRanges {
				return nil, errors.New("there are more than " + strconv.Itoa(maxRanges) + " ranges")
			}
			if at, ok := filePath(s.URL); ok && want[at] {
				out[at] = append(out[at], s)
			}
		}
	}
	return out, nil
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
