package reporter

import (
	"bytes"
	"crypto/rand"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/executor"
)

// ---------------------------------------------------------------------------
// Tests for formatDuration
// ---------------------------------------------------------------------------

func TestFormatDurationZero(t *testing.T) {
	if formatDuration(0.0) != "-" {
		t.Fatalf("expected '-', got %s", formatDuration(0.0))
	}
}

func TestFormatDurationSmall(t *testing.T) {
	if formatDuration(0.001) != "-" {
		t.Fatalf("expected '-' for small duration, got %s", formatDuration(0.001))
	}
}

func TestFormatDurationNormal(t *testing.T) {
	result := formatDuration(2.345)
	if result != "2.3s" {
		t.Fatalf("expected 2.3s, got %s", result)
	}
}

func TestFormatDurationLarge(t *testing.T) {
	result := formatDuration(123.456)
	if result != "123.5s" {
		t.Fatalf("expected 123.5s, got %s", result)
	}
}

// ---------------------------------------------------------------------------
// Tests for FormatReport
// ---------------------------------------------------------------------------

func TestFormatReportEmpty(t *testing.T) {
	report := FormatReport(map[string]executor.BuildResult{}, LogGuard{})
	if !strings.Contains(report, "No packages processed") {
		t.Fatal("expected 'No packages processed' in empty report")
	}
}

func TestFormatReportSingleBuilt(t *testing.T) {
	results := map[string]executor.BuildResult{
		"python/pkg-a": {PackageName: "python/pkg-a", Status: "built", Duration: 1.5},
	}
	report := FormatReport(results, LogGuard{})

	if !strings.Contains(report, "BUILT") {
		t.Fatal("expected BUILT in report")
	}
	if !strings.Contains(report, "1.5s") {
		t.Fatal("expected 1.5s in report")
	}
	if !strings.Contains(report, "1 built") {
		t.Fatal("expected '1 built' in summary")
	}
}

func TestFormatReportMixed(t *testing.T) {
	results := map[string]executor.BuildResult{
		"python/pkg-a": {PackageName: "python/pkg-a", Status: "built", Duration: 2.0},
		"python/pkg-b": {PackageName: "python/pkg-b", Status: "skipped"},
		"python/pkg-c": {PackageName: "python/pkg-c", Status: "failed", Duration: 0.5},
		"python/pkg-d": {PackageName: "python/pkg-d", Status: "dep-skipped"},
		"elixir/pkg-e": {PackageName: "elixir/pkg-e", Status: "unsupported", ReasonCode: "ELIXIR_WINDOWS_NATIVE_UNAVAILABLE"},
		"elixir/pkg-f": {PackageName: "elixir/pkg-f", Status: "dep-unsupported", ReasonCode: "DEPENDENCY_UNSUPPORTED"},
	}
	report := FormatReport(results, LogGuard{})

	// Check all statuses appear.
	for _, expected := range []string{"BUILT", "SKIPPED", "FAILED", "DEP-SKIP", "UNSUPPORTED", "DEP-UNSUPPORTED"} {
		if !strings.Contains(report, expected) {
			t.Errorf("expected %s in report", expected)
		}
	}

	// Check summary.
	if !strings.Contains(report, "Total: 6 packages") {
		t.Error("expected 'Total: 6 packages' in summary")
	}
	if !strings.Contains(report, "1 built") {
		t.Error("expected '1 built' in summary")
	}
	if !strings.Contains(report, "1 skipped") {
		t.Error("expected '1 skipped' in summary")
	}
	if !strings.Contains(report, "1 failed") {
		t.Error("expected '1 failed' in summary")
	}
	if !strings.Contains(report, "1 dep-skipped") {
		t.Error("expected '1 dep-skipped' in summary")
	}
	if !strings.Contains(report, "1 unsupported") {
		t.Error("expected '1 unsupported' in summary")
	}
	if !strings.Contains(report, "1 dep-unsupported") {
		t.Error("expected '1 dep-unsupported' in summary")
	}
	if !strings.Contains(report, "ELIXIR_WINDOWS_NATIVE_UNAVAILABLE") {
		t.Error("expected stable unsupported reason code in report")
	}
}

func TestFormatReportDepSkippedDuration(t *testing.T) {
	results := map[string]executor.BuildResult{
		"python/pkg-a": {PackageName: "python/pkg-a", Status: "dep-skipped"},
	}
	report := FormatReport(results, LogGuard{})

	if !strings.Contains(report, "- (dep failed)") {
		t.Fatal("dep-skipped should show '- (dep failed)' for duration")
	}
}

func TestFormatReportSortedByName(t *testing.T) {
	results := map[string]executor.BuildResult{
		"python/zz-pkg": {PackageName: "python/zz-pkg", Status: "built"},
		"python/aa-pkg": {PackageName: "python/aa-pkg", Status: "built"},
		"python/mm-pkg": {PackageName: "python/mm-pkg", Status: "built"},
	}
	report := FormatReport(results, LogGuard{})

	// aa should appear before mm, mm before zz.
	aaIdx := strings.Index(report, "python/aa-pkg")
	mmIdx := strings.Index(report, "python/mm-pkg")
	zzIdx := strings.Index(report, "python/zz-pkg")

	if aaIdx > mmIdx || mmIdx > zzIdx {
		t.Fatal("report should be sorted by package name")
	}
}

func TestFormatReportWouldBuild(t *testing.T) {
	results := map[string]executor.BuildResult{
		"python/pkg-a": {PackageName: "python/pkg-a", Status: "would-build"},
	}
	report := FormatReport(results, LogGuard{})

	if !strings.Contains(report, "WOULD-BUILD") {
		t.Fatal("expected WOULD-BUILD in report")
	}
	if !strings.Contains(report, "1 would-build") {
		t.Fatal("expected '1 would-build' in summary")
	}
}

// ---------------------------------------------------------------------------
// Tests for PrintReport
// ---------------------------------------------------------------------------

func TestPrintReportToWriter(t *testing.T) {
	results := map[string]executor.BuildResult{
		"python/pkg-a": {PackageName: "python/pkg-a", Status: "built", Duration: 1.0},
	}

	var buf bytes.Buffer
	PrintReport(results, &buf, LogGuard{})

	output := buf.String()
	if !strings.Contains(output, "Build Report") {
		t.Fatal("expected 'Build Report' in output")
	}
}

func TestPrintSelectedSuccessOutputPreservesCapturedStreams(t *testing.T) {
	results := map[string]executor.BuildResult{
		"go/programs/build-tool": {
			PackageName: "go/programs/build-tool",
			Status:      "built",
			Stdout:      "test line\n  trailing spaces stay \n",
			Stderr:      "compiler note",
		},
	}
	var buf bytes.Buffer
	PrintSelectedSuccessOutput(results, "go/programs/build-tool", &buf, LogGuard{})

	want := "\n--- SUCCESS OUTPUT: go/programs/build-tool stdout ---\n" +
		"test line\n  trailing spaces stay \n" +
		"--- SUCCESS OUTPUT: go/programs/build-tool stderr ---\n" +
		"compiler note\n"
	if got := buf.String(); got != want {
		t.Fatalf("selected output = %q, want %q", got, want)
	}
}

func TestPrintSelectedSuccessOutputGuardsWorkflowCommandsInActions(t *testing.T) {
	guard := LogGuard{Actions: true, Random: rand.Reader}
	results := map[string]executor.BuildResult{
		"go/test": {
			PackageName: "go/test",
			Status:      "built",
			Stdout:      "::warning::payload warning\n::add-mask::payload secret\n::stop-commands::payload-resume\n",
			Stderr:      "::error::payload error\n",
		},
	}
	var buf bytes.Buffer
	PrintSelectedSuccessOutput(results, "go/test", &buf, guard)
	got := buf.String()

	firstLine, remainder, ok := strings.Cut(got, "\n")
	if !ok || !strings.HasPrefix(firstLine, "::stop-commands::") {
		t.Fatalf("output does not start with a stop-commands guard: %q", got)
	}
	token := strings.TrimPrefix(firstLine, "::stop-commands::")
	if len(token) != 32 || strings.Trim(token, "0123456789abcdef") != "" {
		t.Fatalf("stop-commands token is not 128-bit lowercase hex: %q", token)
	}
	var second bytes.Buffer
	PrintSelectedSuccessOutput(results, "go/test", &second, guard)
	secondFirstLine, _, ok := strings.Cut(second.String(), "\n")
	if !ok || !strings.HasPrefix(secondFirstLine, "::stop-commands::") || strings.TrimPrefix(secondFirstLine, "::stop-commands::") == token {
		t.Fatalf("separate payloads did not receive fresh stop tokens: %q and %q", token, secondFirstLine)
	}
	resume := "::" + token + "::\n"
	if strings.Count(got, resume) != 1 {
		t.Fatalf("matching resume token count = %d, want 1: %q", strings.Count(got, resume), got)
	}
	resumeAt := strings.Index(got, resume)
	for _, payload := range []string{
		"::warning::payload warning",
		"::add-mask::payload secret",
		"::stop-commands::payload-resume",
		"::error::payload error",
	} {
		at := strings.Index(got, payload)
		if at < len(firstLine) || at >= resumeAt {
			t.Fatalf("payload command %q is outside the stop-commands guard: %q", payload, got)
		}
	}
	if !strings.HasPrefix(remainder, "--- SUCCESS OUTPUT: go/test stdout ---\n") {
		t.Fatalf("selected sections do not follow the guard: %q", got)
	}
}

func TestPrintSelectedSuccessOutputSuppressesPayloadWhenGuardTokenFails(t *testing.T) {
	results := map[string]executor.BuildResult{
		"go/test": {PackageName: "go/test", Status: "built", Stdout: "::warning::must stay suppressed"},
	}
	var buf bytes.Buffer
	PrintSelectedSuccessOutput(results, "go/test", &buf, LogGuard{Actions: true, Random: strings.NewReader("too short")})
	got := buf.String()
	if !strings.Contains(got, "Selected successful output suppressed:") || strings.Contains(got, "must stay suppressed") || strings.Contains(got, "::") {
		t.Fatalf("failed guard generation did not suppress payload safely: %q", got)
	}
}

func TestPrintSelectedSuccessOutputOnlyShowsBuiltExactTarget(t *testing.T) {
	results := map[string]executor.BuildResult{
		"go/built":   {PackageName: "go/built", Status: "built", Stdout: "must not leak"},
		"go/failed":  {PackageName: "go/failed", Status: "failed", Stdout: "already in failure report"},
		"go/skipped": {PackageName: "go/skipped", Status: "skipped", Stdout: "must not leak"},
		"go/dry":     {PackageName: "go/dry", Status: "would-build", Stdout: "must not leak"},
	}
	for _, selected := range []string{"", "go/absent", "go/failed", "go/skipped", "go/dry"} {
		t.Run(selected, func(t *testing.T) {
			var buf bytes.Buffer
			PrintSelectedSuccessOutput(results, selected, &buf, LogGuard{})
			if got := buf.String(); got != "" {
				t.Fatalf("output for selected %q = %q, want empty", selected, got)
			}
		})
	}

	var buf bytes.Buffer
	PrintSelectedSuccessOutput(results, "go/built", &buf, LogGuard{})
	if got := strings.Count(buf.String(), "must not leak"); got != 1 {
		t.Fatalf("selected built payload count = %d, want 1; output=%q", got, buf.String())
	}
}

func TestFormatReportHeader(t *testing.T) {
	results := map[string]executor.BuildResult{
		"python/pkg-a": {PackageName: "python/pkg-a", Status: "built"},
	}
	report := FormatReport(results, LogGuard{})

	if !strings.Contains(report, "Build Report") {
		t.Fatal("expected 'Build Report' header")
	}
	if !strings.Contains(report, "============") {
		t.Fatal("expected '============' separator")
	}
	if !strings.Contains(report, "Package") {
		t.Fatal("expected 'Package' column header")
	}
	if !strings.Contains(report, "Status") {
		t.Fatal("expected 'Status' column header")
	}
	if !strings.Contains(report, "Duration") {
		t.Fatal("expected 'Duration' column header")
	}
}
