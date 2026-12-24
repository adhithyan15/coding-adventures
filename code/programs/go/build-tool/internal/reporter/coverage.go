package reporter

// # Telling "no coverage data" apart from "coverage too low"
//
// About 230 .NET BUILD files run
//
//	dotnet test ... /p:CollectCoverage=true /p:Threshold=80 /p:ThresholdType=line
//
// with coverlet.msbuild. coverlet rewrites the package's DLL so every line
// bumps a counter, and the test host writes those counters to a "hits file"
// from a ProcessExit handler. When the tests finish, vstest asks the test host
// to exit and waits VSTEST_TESTHOST_SHUTDOWN_TIMEOUT milliseconds (100 by
// default) before killing it. If the kill wins, the hits file is never
// written, coverlet reads every counter as zero, and the BUILD fails with
//
//	| CodingAdventures.CSharpParser | 0%   | 100%   | 0%     |
//	coverlet.msbuild.targets(72,5): error : The minimum line coverage is below the specified 80
//
// even though every test passed. At normal verbosity coverlet says nothing
// else: its "Hits file ... not found" line is logged only at detailed
// verbosity. So the log reads like an under-tested package, and whoever
// triages it goes looking for missing tests (#22497, #11859).
//
// This file recognises that shape in a FAILED package's captured output and
// lets the report say so in its own words. It is a diagnosis, never a
// verdict: nothing here reads or changes BuildResult.Status, so a failure
// stays a failure. The only effect is extra text in the report and, on
// GitHub Actions, one ::error annotation per affected package.
//
// # The signature
//
// A package matches when all of these hold:
//
//  1. coverlet's threshold check failed: a line containing
//     "coverage is below the specified" (coverlet words it as "The minimum
//     line coverage is below the specified 80"; the "total" and "average"
//     statistics use the same tail).
//  2. The last coverlet module table before that line has at least one
//     module row, and EVERY module row reads 0% for Line and 0% for Method.
//
// Or, instead of 2, coverlet itself said "[coverlet] Hits file ... not found"
// (only visible when someone runs at -v:d).
//
// Why Line AND Method: a module whose code ran at all has at least one hit
// line and one entered method, so all-zero means "no hits recorded", not
// "few hits". Branch is ignored on purpose: a module with no branches reports
// 100% branch coverage even when nothing ran (see the table above).
//
// Truth table for the module rows of that last table (threshold failed):
//
//	rows            | every Line 0% | every Method 0% | diagnosis?
//	----------------+---------------+-----------------+-----------
//	none            |       -       |        -        | no
//	one, 0%/0%      |      yes      |       yes       | yes
//	two, 0%/0%, 45% |      no       |        -        | no
//	one, 0% / 50%   |      yes      |       no        | no
//
// The diagnosis cannot tell a lost hits file from a package whose tests never
// call its own code: both record no hits. The message names both causes, the
// first one first because it is by far the more common.

import (
	"io"
	"os"
	"regexp"
	"sort"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/executor"
)

// coverageLessonPath is the lesson that explains the race and the stopgap.
const coverageLessonPath = "lessons.d/coverlet-msbuild-flushes-hits-at-process-exit-and-vstest-s-shutdown-timeout.md"

// coverageNotCollectedMessage is printed under a matching package's
// "--- FAILED:" header, before its captured output.
const coverageNotCollectedMessage = "COVERAGE NOT COLLECTED: coverlet recorded no hits at all " +
	"(every module reads 0% line and 0% method coverage), so the \"coverage is below the specified\" " +
	"error below is not a measurement of the tests. Usual cause: vstest killed the test host before " +
	"coverlet.msbuild wrote its hits file at process exit (raise VSTEST_TESTHOST_SHUTDOWN_TIMEOUT; see " +
	coverageLessonPath + "). Otherwise no test ran the package's own code. The package still FAILED."

// The GitHub Actions annotation: prefix, then the escaped package name followed
// by coverageAnnotationMessage.
const (
	coverageAnnotationPrefix  = "::error title=.NET coverage not collected::"
	coverageAnnotationMessage = ": coverlet recorded no coverage data (0% in every module), not low coverage; " +
		"most likely the test host was killed before coverlet wrote its hits file. See " + coverageLessonPath
)

var (
	// coverletThresholdFailure matches coverlet.msbuild's threshold error.
	coverletThresholdFailure = regexp.MustCompile(`coverage is below the specified\b`)

	// coverletModuleHeader matches the header row of coverlet's per-module
	// table. The totals table that follows it has a blank first column, so it
	// never matches.
	coverletModuleHeader = regexp.MustCompile(`^\|\s*Module\s*\|\s*Line\s*\|\s*Branch\s*\|\s*Method\s*\|$`)

	// coverletRow matches one data row: | name | line | branch | method |.
	coverletRow = regexp.MustCompile(`^\|([^|]+)\|([^|]+)\|([^|]+)\|([^|]+)\|$`)

	// coverletHitsFileNotFound matches coverlet's detailed-verbosity message,
	// e.g. [coverlet] Hits file:'/tmp/X_guid' not found for module: 'X'.
	coverletHitsFileNotFound = regexp.MustCompile(`\[coverlet\] Hits file\b.*\bnot found\b`)
)

// coverletNoCoverageData reports whether captured .NET BUILD output shows
// coverlet's threshold failing on a run that recorded no hits. See the file
// comment for the exact signature.
func coverletNoCoverageData(output string) bool {
	lines := strings.Split(strings.ReplaceAll(output, "\r\n", "\n"), "\n")

	lastFailure := -1
	for i, line := range lines {
		if coverletThresholdFailure.MatchString(line) {
			lastFailure = i
		}
	}
	if lastFailure < 0 {
		return false
	}

	for _, line := range lines[:lastFailure] {
		if coverletHitsFileNotFound.MatchString(line) {
			return true
		}
	}

	// Find the last module table header before the failure, then read its
	// rows until the table ends (a blank or non-table line).
	header := -1
	for i := lastFailure - 1; i >= 0; i-- {
		if coverletModuleHeader.MatchString(strings.TrimSpace(lines[i])) {
			header = i
			break
		}
	}
	if header < 0 {
		return false
	}

	rows := 0
	for _, raw := range lines[header+1 : lastFailure] {
		line := strings.TrimSpace(raw)
		if strings.HasPrefix(line, "+") {
			continue // a +----+ border
		}
		match := coverletRow.FindStringSubmatch(line)
		if match == nil {
			break // end of the table
		}
		rows++
		if strings.TrimSpace(match[2]) != "0%" || strings.TrimSpace(match[4]) != "0%" {
			return false
		}
	}
	return rows > 0
}

// coverageNotCollected reports whether a result is a FAILED package whose
// output carries the no-coverage-data signature.
func coverageNotCollected(result executor.BuildResult) bool {
	if result.Status != "failed" {
		return false
	}
	return coverletNoCoverageData(result.Stdout) || coverletNoCoverageData(result.Stderr)
}

// PrintCoverageAnnotations writes one GitHub Actions ::error annotation per
// failed package whose output shows coverlet recorded no coverage data, so the
// cause is on the run summary instead of only deep in a shard log. Outside
// GitHub Actions it writes nothing; the report text already says it.
func PrintCoverageAnnotations(results map[string]executor.BuildResult, w io.Writer) {
	if w == nil {
		w = os.Stdout
	}
	printCoverageAnnotations(results, w, os.Getenv("GITHUB_ACTIONS") == "true")
}

func printCoverageAnnotations(results map[string]executor.BuildResult, w io.Writer, githubActions bool) {
	if !githubActions {
		return
	}
	names := make([]string, 0, len(results))
	for name, result := range results {
		if coverageNotCollected(result) {
			names = append(names, name)
		}
	}
	sort.Strings(names)
	// Plain concatenation, not fmt: build-tool code is moving off fmt
	// (KILN18 §3.5.1, enforced by TestFmtRatchet).
	for _, name := range names {
		message := name + coverageAnnotationMessage
		_, _ = io.WriteString(w, coverageAnnotationPrefix+escapeWorkflowCommandData(message)+"\n")
	}
}

// escapeWorkflowCommandData escapes a workflow-command message so a package
// name cannot end the annotation early or start a second command ('%' first,
// so the escapes it introduces are not escaped again).
func escapeWorkflowCommandData(message string) string {
	return strings.NewReplacer("%", "%25", "\r", "%0D", "\n", "%0A").Replace(message)
}
