package reporter

import (
	"bytes"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/executor"
)

// lostHitsOutput is real `dotnet test` output from fsharp/csharp-parser
// (coverlet.msbuild 6.0.2, vstest 17.12) with VSTEST_TESTHOST_SHUTDOWN_TIMEOUT=0,
// which makes vstest kill the test host before coverlet writes its hits file.
// Paths are rewritten to the CI runner's. The one test passed; coverage still
// reads 0%, which is exactly the table CI showed in #22497.
const lostHitsOutput = `  [coverlet] _mapping file name: 'CoverletSourceRootsMapping_CodingAdventures.CSharpParser.Tests'
Test run for /home/runner/work/coding-adventures/coding-adventures/code/packages/fsharp/csharp-parser/tests/CodingAdventures.CSharpParser.Tests/bin/Debug/net9.0/CodingAdventures.CSharpParser.Tests.dll (.NETCoreApp,Version=v9.0)
VSTest version 17.12.0 (x64)

Starting test execution, please wait...
A total of 1 test files matched the specified pattern.

Passed!  - Failed:     0, Passed:     1, Skipped:     0, Total:     1, Duration: 28 ms - CodingAdventures.CSharpParser.Tests.dll (net9.0)
  [coverlet]
  Calculating coverage result...
   Generating report '/home/runner/work/coding-adventures/coding-adventures/code/packages/fsharp/csharp-parser/tests/CodingAdventures.CSharpParser.Tests/coverage.json'

+-------------------------------+------+--------+--------+
| Module                        | Line | Branch | Method |
+-------------------------------+------+--------+--------+
| CodingAdventures.CSharpParser | 0%   | 100%   | 0%     |
+-------------------------------+------+--------+--------+

+---------+------+--------+--------+
|         | Line | Branch | Method |
+---------+------+--------+--------+
| Total   | 0%   | 100%   | 0%     |
+---------+------+--------+--------+
| Average | 0%   | 100%   | 0%     |
+---------+------+--------+--------+

/home/runner/.nuget/packages/coverlet.msbuild/6.0.2/build/coverlet.msbuild.targets(72,5): error : The minimum line coverage is below the specified 80 [/home/runner/work/coding-adventures/coding-adventures/code/packages/fsharp/csharp-parser/tests/CodingAdventures.CSharpParser.Tests/CodingAdventures.CSharpParser.Tests.fsproj]
`

// table builds a coverlet module table from (module, line, method) rows.
func table(rows ...[3]string) string {
	var b strings.Builder
	b.WriteString("+--------+------+--------+--------+\n")
	b.WriteString("| Module | Line | Branch | Method |\n")
	b.WriteString("+--------+------+--------+--------+\n")
	for _, r := range rows {
		b.WriteString("| " + r[0] + " | " + r[1] + " | 100% | " + r[2] + " |\n")
	}
	b.WriteString("+--------+------+--------+--------+\n\n")
	return b.String()
}

const thresholdError = "coverlet.msbuild.targets(72,5): error : The minimum line coverage is below the specified 80 [x.fsproj]\n"

func TestCoverletNoCoverageDataMatchesTheRealLostHitsLog(t *testing.T) {
	if !coverletNoCoverageData(lostHitsOutput) {
		t.Fatal("the real lost-hits log must be diagnosed as no coverage data")
	}
	crlf := strings.ReplaceAll(lostHitsOutput, "\n", "\r\n")
	if !coverletNoCoverageData(crlf) {
		t.Fatal("Windows line endings must not hide the signature")
	}
}

// Negative controls: each one changes exactly one part of the signature and
// must not be diagnosed. If any of these matched, a real under-tested package
// would be reported as a toolchain race.
func TestCoverletNoCoverageDataNegativeControls(t *testing.T) {
	cases := map[string]string{
		"real low coverage": strings.Replace(lostHitsOutput,
			"| CodingAdventures.CSharpParser | 0%   | 100%   | 0%     |",
			"| CodingAdventures.CSharpParser | 45%  | 100%   | 50%    |", 1),
		"lines 0% but a method entered": table([3]string{"A", "0%", "50%"}) + thresholdError,
		"one module of two has hits":    table([3]string{"A", "0%", "0%"}, [3]string{"B", "45%", "60%"}) + thresholdError,
		"no threshold failure (a test failed instead)": strings.Replace(lostHitsOutput,
			"The minimum line coverage is below the specified 80", "Failed!  - Failed: 1", 1),
		"threshold failure without a module table": "Passed!\n" + thresholdError,
		"empty module table":                       table() + thresholdError,
		"empty output":                             "",
		"only an earlier table is all zero": table([3]string{"A", "0%", "0%"}) +
			table([3]string{"A", "45%", "50%"}) + thresholdError,
		"zero table only after the failure": table([3]string{"A", "45%", "50%"}) + thresholdError +
			table([3]string{"A", "0%", "0%"}),
	}
	for name, output := range cases {
		if coverletNoCoverageData(output) {
			t.Errorf("%s: must not be diagnosed as no coverage data", name)
		}
	}
}

func TestCoverletNoCoverageDataUsesTheLastTableBeforeTheFailure(t *testing.T) {
	output := table([3]string{"A", "100%", "100%"}) + table([3]string{"A", "0%", "0%"}, [3]string{"B", "0%", "0%"}) + thresholdError
	if !coverletNoCoverageData(output) {
		t.Fatal("every module of the last table reads 0%: expected a diagnosis")
	}
}

func TestCoverletNoCoverageDataTrustsCoverletsOwnHitsFileMessage(t *testing.T) {
	// At -v:d coverlet names the cause itself; the table can then say anything.
	output := "[coverlet] Hits file:'/tmp/X_ea9a24a7' not found for module: 'X'\n" +
		table([3]string{"X", "12%", "20%"}) + thresholdError
	if !coverletNoCoverageData(output) {
		t.Fatal("coverlet's own 'Hits file ... not found' must be diagnosed")
	}
	if coverletNoCoverageData("[coverlet] Hits file:'/tmp/X' not found for module: 'X'\n") {
		t.Fatal("without a threshold failure there is nothing to explain")
	}
}

func TestFormatReportExplainsMissingCoverageButKeepsTheFailure(t *testing.T) {
	results := map[string]executor.BuildResult{
		"fsharp/csharp-parser": {PackageName: "fsharp/csharp-parser", Status: "failed", Stdout: lostHitsOutput, ReturnCode: 1},
		"fsharp/low":           {PackageName: "fsharp/low", Status: "failed", Stdout: table([3]string{"Low", "45%", "50%"}) + thresholdError},
	}
	report := FormatReport(results, LogGuard{})

	if strings.Count(report, "COVERAGE NOT COLLECTED") != 1 {
		t.Fatalf("expected exactly one diagnosis (csharp-parser only), report:\n%s", report)
	}
	section := report[strings.Index(report, "--- FAILED: fsharp/csharp-parser ---"):]
	if !strings.HasPrefix(section, "--- FAILED: fsharp/csharp-parser ---\nCOVERAGE NOT COLLECTED") {
		t.Fatalf("diagnosis must sit right under the package's FAILED header, got:\n%s", section)
	}
	if !strings.Contains(report, "| 2 failed") {
		t.Fatalf("the diagnosis must never change the failure count, report:\n%s", report)
	}
	if results["fsharp/csharp-parser"].Status != "failed" {
		t.Fatal("FormatReport must not change a result's status")
	}
}

func TestFormatReportDoesNotDiagnoseBuiltPackages(t *testing.T) {
	// The reporter shows output only for failures, and the diagnosis only for
	// failures; a built result carrying the text is left alone.
	results := map[string]executor.BuildResult{
		"fsharp/x": {PackageName: "fsharp/x", Status: "built", Stdout: lostHitsOutput},
	}
	if strings.Contains(FormatReport(results, LogGuard{}), "COVERAGE NOT COLLECTED") {
		t.Fatal("a built package must not be diagnosed")
	}
}

func TestPrintCoverageAnnotations(t *testing.T) {
	results := map[string]executor.BuildResult{
		"fsharp/csharp-parser": {Status: "failed", Stdout: lostHitsOutput},
		"fsharp/low":           {Status: "failed", Stdout: table([3]string{"Low", "45%", "50%"}) + thresholdError},
		"fsharp/built":         {Status: "built", Stdout: lostHitsOutput},
		"csharp/stderr-only":   {Status: "failed", Stderr: lostHitsOutput},
	}

	var off bytes.Buffer
	PrintCoverageAnnotations(results, &off, LogGuard{Actions: false})
	if off.Len() != 0 {
		t.Fatalf("outside GitHub Actions nothing is annotated, got %q", off.String())
	}

	var on bytes.Buffer
	PrintCoverageAnnotations(results, &on, LogGuard{Actions: true})
	lines := strings.Split(strings.TrimSuffix(on.String(), "\n"), "\n")
	if len(lines) != 2 {
		t.Fatalf("expected one annotation per diagnosed failure (2), got %d:\n%s", len(lines), on.String())
	}
	if !strings.HasPrefix(lines[0], "::error title=.NET coverage not collected::csharp/stderr-only: ") ||
		!strings.HasPrefix(lines[1], "::error title=.NET coverage not collected::fsharp/csharp-parser: ") {
		t.Fatalf("annotations must be sorted ::error lines naming the package, got:\n%s", on.String())
	}
	if !strings.Contains(lines[1], "(0%25 in every module)") {
		t.Fatalf("'%%' must be escaped in workflow-command data, got %q", lines[1])
	}
}

func TestPrintCoverageAnnotationsEscapesPackageNames(t *testing.T) {
	results := map[string]executor.BuildResult{
		"evil\n::warning::x": {Status: "failed", Stdout: lostHitsOutput},
	}
	var out bytes.Buffer
	PrintCoverageAnnotations(results, &out, LogGuard{Actions: true})
	if strings.Count(out.String(), "\n") != 1 || !strings.Contains(out.String(), "evil%0A::warning::x") {
		t.Fatalf("a package name must not be able to start a second workflow command, got %q", out.String())
	}
}

func TestPrintCoverageAnnotationsFollowsTheGuard(t *testing.T) {
	results := map[string]executor.BuildResult{"fsharp/x": {Status: "failed", Stdout: lostHitsOutput}}

	var on bytes.Buffer
	PrintCoverageAnnotations(results, &on, LogGuard{Actions: true})
	if !strings.HasPrefix(on.String(), "::error title=.NET coverage not collected::fsharp/x: ") {
		t.Fatalf("on GitHub Actions the failure must be annotated, got %q", on.String())
	}

	var off bytes.Buffer
	PrintCoverageAnnotations(results, &off, LogGuard{})
	if off.Len() != 0 {
		t.Fatalf("outside GitHub Actions nothing is annotated, got %q", off.String())
	}
}
