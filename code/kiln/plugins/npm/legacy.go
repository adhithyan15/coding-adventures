package npm

// Reading what the package's older BUILD file did (KILN22 section 9).
//
// While Kiln is on trial, the BUILD file still runs beside it, and the two
// results are compared.  The BUILD's test run prints for a person, so it is
// asked, through the environment, to write the same two things Kiln reads to
// files as well: the runner's TAP report and its coverage records.
//
//	BUILD line:  npm run test:coverage
//	             (NODE_OPTIONS adds two reporters, each with a destination)
//	             -> report file    TAP, the same grammar Judge reads
//	             -> coverage file  lcov, the same grammar Judge reads
//
// Nothing here decides a verdict: it only turns bytes into names and numbers,
// with the same parsers Judge uses, so a difference is a difference in the
// runs and not in the readers.

import (
	"errors"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

var _ kp.Comparer = Pack{}

// LegacyEnv asks the runner for the two files.  The runtime reads NODE_OPTIONS
// with its own quoting, in which a backslash escapes, so a path is written
// with "/" (which every host accepts) and quoted against spaces.
func (Pack) LegacyEnv(reportFile, coverageFile string) []kp.Env {
	quote := func(p string) string {
		return `"` + strings.ReplaceAll(strings.ReplaceAll(p, `\`, "/"), `"`, `\"`) + `"`
	}
	return []kp.Env{{Name: "NODE_OPTIONS", Value: "--test-reporter=tap --test-reporter-destination=" + quote(reportFile) +
		" --test-reporter=lcov --test-reporter-destination=" + quote(coverageFile)}}
}

// LegacyResults reads the report and the coverage records.  A skipped or todo
// test counts as not passed, as it does in Judge.
func (Pack) LegacyResults(report, coverage []byte) ([]kp.Test, []kp.Coverage, error) {
	if report == nil || coverage == nil {
		return nil, nil, errors.New("the older build wrote no test report or no coverage records")
	}
	rep, err := parseReport(string(report))
	if err != nil {
		return nil, nil, err
	}
	var tests []kp.Test
	rep.walk(func(n *node, name string) {
		if !n.suite {
			tests = append(tests, kp.Test{Name: name, Passed: n.ok && n.directive == ""})
		}
	})
	records, err := parseRecords(string(coverage))
	if err != nil {
		return nil, nil, err
	}
	var covered []kp.Coverage
	for _, f := range sortedKeys(records) {
		r := records[f]
		covered = append(covered, kp.Coverage{File: f,
			Line: hundredths(r.linesHit, r.linesFound), Branch: hundredths(r.branchesHit, r.branchesFound)})
	}
	return tests, covered, nil
}
