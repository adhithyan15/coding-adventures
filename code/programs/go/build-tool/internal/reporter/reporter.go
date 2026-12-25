// Package reporter formats and prints a summary table of build results.
//
// # Output format
//
// The report is designed for terminal display — a fixed-width table with
// aligned columns, followed by a summary line:
//
//	Build Report
//	============
//	Package                    Status            Duration       Reason
//	python/logic-gates         SKIPPED           -
//	python/arithmetic          BUILT             2.3s
//	python/arm-simulator       FAILED            0.5s
//	python/riscv-simulator     DEP-SKIP          - (dep failed)
//	elixir/native              UNSUPPORTED       -              ELIXIR_WINDOWS_NIF_LINK_UNAVAILABLE
//
//	Total: 21 packages | 5 built | 14 skipped | 1 failed | 1 dep-skipped
//
// The report is sorted by package name for consistent output across runs.
// Status names are uppercased for visual prominence.
//
// # Package-controlled text
//
// On GitHub Actions, the package table, each failed package's output and the
// selected success output are each quoted so the runner obeys nothing inside
// them (see guard.go).
package reporter

import (
	"fmt"
	"io"
	"sort"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/executor"
)

// statusDisplay maps internal status strings to display names.
// We uppercase for visual clarity in the terminal.
var statusDisplay = map[string]string{
	"built":           "BUILT",
	"failed":          "FAILED",
	"skipped":         "SKIPPED",
	"dep-skipped":     "DEP-SKIP",
	"unsupported":     "UNSUPPORTED",
	"dep-unsupported": "DEP-UNSUPPORTED",
	"would-build":     "WOULD-BUILD",
}

// formatDuration converts seconds to a display string.
// Returns "-" for negligible durations, otherwise "X.Ys".
func formatDuration(seconds float64) string {
	if seconds < 0.01 {
		return "-"
	}
	return fmt.Sprintf("%.1fs", seconds)
}

// Printed in place of a block that could not be quoted safely. These are the
// build tool's own words: no package text, no "::".
const (
	tableSuppressed   = "Package table suppressed: could not create a GitHub Actions log guard.\n"
	failureSuppressed = "Failed package output suppressed: could not create a GitHub Actions log guard.\n"
	successSuppressed = "Selected successful output suppressed: could not create a GitHub Actions log guard.\n"
)

// writeGuarded appends body to buf, quoted by guard, or the notice if body
// cannot be quoted.
func writeGuarded(buf *strings.Builder, guard LogGuard, body, notice string) {
	quoted, ok := guard.wrap(body)
	if !ok {
		quoted = notice
	}
	buf.WriteString(quoted)
}

// FormatReport produces the build report as a string. This is the pure
// function — it doesn't print anything, making it easy to test. The guard
// quotes package-controlled text for the log that will receive it.
func FormatReport(results map[string]executor.BuildResult, guard LogGuard) string {
	var buf strings.Builder

	buf.WriteString("\nBuild Report\n")
	buf.WriteString("============\n")

	if len(results) == 0 {
		buf.WriteString("No packages processed.\n")
		return buf.String()
	}

	// Calculate the maximum package name length for column alignment.
	maxNameLen := len("Package")
	for name := range results {
		if len(name) > maxNameLen {
			maxNameLen = len(name)
		}
	}

	// Header row. The rows carry package names and reason codes, so the
	// whole table is built apart and quoted as one block.
	var table strings.Builder
	table.WriteString(fmt.Sprintf("%-*s   %-16s %-14s %s\n", maxNameLen, "Package", "Status", "Duration", "Reason"))

	// Sort results by package name for consistent output.
	names := make([]string, 0, len(results))
	for name := range results {
		names = append(names, name)
	}
	sort.Strings(names)

	// Data rows.
	for _, name := range names {
		result := results[name]
		status := statusDisplay[result.Status]
		if status == "" {
			status = strings.ToUpper(result.Status)
		}
		duration := formatDuration(result.Duration)
		if result.Status == "dep-skipped" {
			duration = "- (dep failed)"
		} else if result.Status == "dep-unsupported" {
			duration = "- (dep unsupported)"
		}
		table.WriteString(fmt.Sprintf("%-*s   %-16s %-14s %s\n", maxNameLen, name, status, duration, result.ReasonCode))
	}

	writeGuarded(&buf, guard, table.String(), tableSuppressed)

	// Show error details for failed packages, one quoted block each. The
	// blank line before a block is ours and stays outside it.
	for _, name := range names {
		result := results[name]
		if result.Status == "failed" && (result.Stderr != "" || result.Stdout != "") {
			var block strings.Builder
			block.WriteString("--- FAILED: " + name + " ---\n")
			// A .NET coverage failure with no hits recorded is a lost hits
			// file far more often than missing tests; say so before the
			// misleading "below the specified 80" (see coverage.go).
			if coverageNotCollected(result) {
				block.WriteString(coverageNotCollectedMessage + "\n")
			}
			if result.Stderr != "" {
				writePayloadSection(&block, result.Stderr)
			}
			if result.Stdout != "" {
				writePayloadSection(&block, result.Stdout)
			}
			buf.WriteString("\n")
			writeGuarded(&buf, guard, block.String(), failureSuppressed)
		}
	}

	// Summary line — counts of each status.
	total := len(results)
	built := 0
	skipped := 0
	failed := 0
	depSkipped := 0
	unsupported := 0
	depUnsupported := 0
	wouldBuild := 0
	for _, r := range results {
		switch r.Status {
		case "built":
			built++
		case "skipped":
			skipped++
		case "failed":
			failed++
		case "dep-skipped":
			depSkipped++
		case "unsupported":
			unsupported++
		case "dep-unsupported":
			depUnsupported++
		case "would-build":
			wouldBuild++
		}
	}

	buf.WriteString(fmt.Sprintf("\nTotal: %d packages", total))
	if built > 0 {
		buf.WriteString(fmt.Sprintf(" | %d built", built))
	}
	if skipped > 0 {
		buf.WriteString(fmt.Sprintf(" | %d skipped", skipped))
	}
	if failed > 0 {
		buf.WriteString(fmt.Sprintf(" | %d failed", failed))
	}
	if depSkipped > 0 {
		buf.WriteString(fmt.Sprintf(" | %d dep-skipped", depSkipped))
	}
	if unsupported > 0 {
		buf.WriteString(fmt.Sprintf(" | %d unsupported", unsupported))
	}
	if depUnsupported > 0 {
		buf.WriteString(fmt.Sprintf(" | %d dep-unsupported", depUnsupported))
	}
	if wouldBuild > 0 {
		buf.WriteString(fmt.Sprintf(" | %d would-build", wouldBuild))
	}
	buf.WriteString("\n")

	return buf.String()
}

// PrintResults writes everything the build tool says about a finished run, in
// the order that matters: the quoted report first, then the tool's own
// annotations (outside every quote, so no package output can mute them), then
// the optional selected success output, quoted again.
func PrintResults(results map[string]executor.BuildResult, selected string, w io.Writer, guard LogGuard) {
	PrintReport(results, w, guard)
	PrintCoverageAnnotations(results, w, guard)
	PrintSelectedSuccessOutput(results, selected, w, guard)
}

// PrintReport writes the build report to the given writer.
func PrintReport(results map[string]executor.BuildResult, w io.Writer, guard LogGuard) {
	_, _ = io.WriteString(w, FormatReport(results, guard))
}

// PrintSelectedSuccessOutput writes the captured output for one selected,
// successfully built package. It is opt-in so the default report remains
// unchanged. Both streams go to the same writer as the report; section
// boundaries are outside the captured payload bytes.
func PrintSelectedSuccessOutput(results map[string]executor.BuildResult, packageName string, w io.Writer, guard LogGuard) {
	if packageName == "" {
		return
	}
	result, ok := results[packageName]
	if !ok || result.Status != "built" {
		return
	}

	var block strings.Builder
	block.WriteString("--- SUCCESS OUTPUT: " + packageName + " stdout ---\n")
	writePayloadSection(&block, result.Stdout)
	block.WriteString("--- SUCCESS OUTPUT: " + packageName + " stderr ---\n")
	writePayloadSection(&block, result.Stderr)

	// A terminal gets a blank line before the sections; a runner log starts
	// straight with the stop line.
	var out strings.Builder
	if !guard.Actions {
		out.WriteString("\n")
	}
	writeGuarded(&out, guard, block.String(), successSuppressed)
	_, _ = io.WriteString(w, out.String())
}

// writePayloadSection writes payload without trimming or normalizing it, then
// adds a separator newline when needed so the following header starts cleanly.
func writePayloadSection(w io.Writer, payload string) {
	_, _ = io.WriteString(w, payload)
	if !strings.HasSuffix(payload, "\n") {
		_, _ = io.WriteString(w, "\n")
	}
}
