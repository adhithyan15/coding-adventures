package npm

// Reading the coverage records.
//
// The runner writes one record per source file:
//
//	SF:src/lz77.ts      <- the file
//	DA:12,4             <- per-line detail, not needed here
//	FN:9,compress       <- a function and its line
//	FNDA:3,compress     <- how often it was called
//	FNF:1               <- functions found
//	FNH:1               <- functions called
//	BRF:32              <- branches found
//	BRH:31              <- branches hit
//	LF:314              <- lines found
//	LH:314              <- lines hit
//	end_of_record
//
// Lines and branches alone miss a function on one line that nothing calls:
// its line also runs the declaration, and an unrun function adds no branch.
// So every function must have been called as well.
//
// The floors apply to each source file on its own.  A total would let a large
// well-tested file hide a small untested one.

import (
	"errors"
	"strconv"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

type record struct {
	linesFound, linesHit, branchesFound, branchesHit, functionsFound, functionsHit int
	uncalled                                                                       string // names, comma separated
}

// functionLine splits "<number>,<name>".
func functionLine(value string) (int, string, error) {
	number, name, ok := strings.Cut(value, ",")
	n, err := strconv.Atoi(number)
	if !ok || err != nil || n < 0 {
		return 0, "", errors.New("a function line is malformed: " + clip(value))
	}
	return n, name, nil
}

// parseRecords reads the whole report.  Anything it cannot account for is an
// error, as is an empty report.
func parseRecords(data string) (map[string]record, error) {
	out := map[string]record{}
	var file string
	var counts map[string]int
	// The current record's functions, and their calls, in the order written.
	var found, called, uncalled []string
	for _, line := range strings.Split(data, "\n") {
		line = strings.TrimSuffix(line, "\r")
		tag, value, _ := strings.Cut(line, ":")
		switch {
		case line == "" || tag == "TN" && counts == nil:
		case tag == "SF":
			if counts != nil {
				return nil, errors.New("a record is not closed")
			}
			file, counts = strings.ReplaceAll(value, `\`, "/"), map[string]int{}
			found, called, uncalled = nil, nil, nil
			if _, dup := out[file]; dup {
				return nil, errors.New("a file has two records: " + clip(file))
			}
		case counts == nil:
			return nil, errors.New("a line outside any record")
		case line == "end_of_record":
			// The function counts and the lines behind them must tell one story.
			agree := len(found) == counts["FNF"] && len(called) == len(found) &&
				len(called)-len(uncalled) == counts["FNH"]
			for i := 0; agree && i < len(found); i++ {
				agree = found[i] == called[i]
			}
			if len(counts) != 6 || counts["LH"] > counts["LF"] || counts["BRH"] > counts["BRF"] ||
				counts["FNH"] > counts["FNF"] || !agree {
				return nil, errors.New("a record lacks consistent counts: " + clip(file))
			}
			out[file] = record{counts["LF"], counts["LH"], counts["BRF"], counts["BRH"], counts["FNF"], counts["FNH"],
				strings.Join(uncalled, ", ")}
			counts = nil
		case tag == "FN" || tag == "FNDA":
			n, name, err := functionLine(value)
			if err != nil {
				return nil, err
			}
			if tag == "FN" {
				found = append(found, name)
				break
			}
			called = append(called, name)
			if n == 0 {
				uncalled = append(uncalled, name)
			}
		case tag == "DA" || tag == "BRDA": // per line detail
		case tag == "LF" || tag == "LH" || tag == "BRF" || tag == "BRH" || tag == "FNF" || tag == "FNH":
			n, err := strconv.Atoi(value)
			if _, dup := counts[tag]; dup || err != nil || n < 0 {
				return nil, errors.New("a count is malformed: " + clip(line))
			}
			counts[tag] = n
		default:
			// A name with a line break in it, among other things.
			return nil, errors.New("a line of no known kind: " + clip(line))
		}
	}
	if counts != nil {
		return nil, errors.New("a record is not closed")
	}
	if len(out) == 0 {
		return nil, errors.New("the report has no records")
	}
	return out, nil
}

// hundredths is hit/found as a percentage times 100, rounded down.
func hundredths(hit, found int) int {
	if found == 0 {
		return 0
	}
	return hit * 10000 / found
}

// enough reports hit/found >= 95%, in integers, and false for nothing found.
func enough(hit, found int) bool { return found > 0 && hit*100 >= found*minPercent }

// judgeCoverage holds the report to the declared sources exactly: every record
// is for one of them, and every one but the barrel has a record at or above
// both floors.  inputs are the test action's declared inputs, which Expand has
// held to include every source of the package.
func judgeCoverage(v *kp.Verdict, r kp.TestRunResult, inputs []string) {
	if r.LCOV == nil {
		v.Fail("unparseable-coverage", "the coverage report was not written")
		return
	}
	records, err := parseRecords(string(r.LCOV))
	if err != nil {
		v.Fail("unparseable-coverage", err.Error())
		return
	}
	declared := map[string]bool{}
	for _, in := range inputs {
		if strings.HasPrefix(in, "src/") && isSource(in) {
			declared[in] = true
		}
	}
	for _, f := range sortedKeys(records) {
		if !declared[f] {
			v.Fail("measured-not-declared", clip(f)+" is measured and is not a declared source")
		}
	}
	// Every declared source with a record, the barrel included.
	for _, f := range sortedKeys(declared) {
		if rec, ok := records[f]; ok && rec.functionsHit != rec.functionsFound {
			v.Fail("function-coverage", f+": never called: "+clip(rec.uncalled))
		}
	}
	measured := 0
	for _, f := range sortedKeys(declared) {
		if f == barrel {
			continue
		}
		measured++
		rec, ok := records[f]
		if !ok {
			v.Fail("source-not-measured", f+" is not in the coverage report")
			continue
		}
		v.Coverage = append(v.Coverage, kp.Coverage{File: f,
			Line: hundredths(rec.linesHit, rec.linesFound), Branch: hundredths(rec.branchesHit, rec.branchesFound)})
		if !enough(rec.linesHit, rec.linesFound) {
			v.Fail("line-coverage", f+" is below 95% line coverage")
		}
		if !enough(rec.branchesHit, rec.branchesFound) {
			v.Fail("branch-coverage", f+" is below 95% branch coverage")
		}
	}
	if measured == 0 {
		v.Fail("source-not-measured", "there is no source file to measure")
	}
}
