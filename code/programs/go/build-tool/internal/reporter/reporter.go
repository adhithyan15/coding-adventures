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
package reporter

import (
	"crypto/rand"
	"encoding/hex"
	"fmt"
	"io"
	"os"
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

// FormatReport produces the build report as a string. This is the pure
// function — it doesn't print anything, making it easy to test.
func FormatReport(results map[string]executor.BuildResult) string {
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

	// Header row.
	buf.WriteString(fmt.Sprintf("%-*s   %-16s %-14s %s\n", maxNameLen, "Package", "Status", "Duration", "Reason"))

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
		buf.WriteString(fmt.Sprintf("%-*s   %-16s %-14s %s\n", maxNameLen, name, status, duration, result.ReasonCode))
	}

	// Show error details for failed packages.
	for _, name := range names {
		result := results[name]
		if result.Status == "failed" && (result.Stderr != "" || result.Stdout != "") {
			buf.WriteString(fmt.Sprintf("\n--- FAILED: %s ---\n", name))
			// A .NET coverage failure with no hits recorded is a lost hits
			// file far more often than missing tests; say so before the
			// misleading "below the specified 80" (see coverage.go).
			if coverageNotCollected(result) {
				buf.WriteString(coverageNotCollectedMessage + "\n")
			}
			if result.Stderr != "" {
				buf.WriteString(result.Stderr)
				if !strings.HasSuffix(result.Stderr, "\n") {
					buf.WriteString("\n")
				}
			}
			if result.Stdout != "" {
				buf.WriteString(result.Stdout)
				if !strings.HasSuffix(result.Stdout, "\n") {
					buf.WriteString("\n")
				}
			}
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

// PrintReport prints the build report to the given writer (or stdout).
func PrintReport(results map[string]executor.BuildResult, w io.Writer) {
	if w == nil {
		w = os.Stdout
	}
	report := FormatReport(results)
	fmt.Fprint(w, report)
}

// PrintSelectedSuccessOutput writes the captured output for one selected,
// successfully built package. It is opt-in so the default report remains
// unchanged. Both streams go to the same writer as the report; section
// boundaries are outside the captured payload bytes.
func PrintSelectedSuccessOutput(results map[string]executor.BuildResult, packageName string, w io.Writer) {
	printSelectedSuccessOutput(results, packageName, w, os.Getenv("GITHUB_ACTIONS") == "true", rand.Reader)
}

func printSelectedSuccessOutput(results map[string]executor.BuildResult, packageName string, w io.Writer, githubActions bool, random io.Reader) {
	if packageName == "" {
		return
	}
	result, ok := results[packageName]
	if !ok || result.Status != "built" {
		return
	}
	if w == nil {
		w = os.Stdout
	}
	if githubActions {
		token, err := githubActionsStopToken(random)
		if err != nil {
			fmt.Fprintln(w, "Selected successful output suppressed: could not create a GitHub Actions log guard.")
			return
		}
		if _, err := fmt.Fprintf(w, "::stop-commands::%s\n", token); err != nil {
			return
		}
		fmt.Fprintf(w, "--- SUCCESS OUTPUT: %s stdout ---\n", packageName)
		writePayloadSection(w, result.Stdout)
		fmt.Fprintf(w, "--- SUCCESS OUTPUT: %s stderr ---\n", packageName)
		writePayloadSection(w, result.Stderr)
		fmt.Fprintf(w, "::%s::\n", token)
		return
	}

	fmt.Fprintf(w, "\n--- SUCCESS OUTPUT: %s stdout ---\n", packageName)
	writePayloadSection(w, result.Stdout)
	fmt.Fprintf(w, "--- SUCCESS OUTPUT: %s stderr ---\n", packageName)
	writePayloadSection(w, result.Stderr)
}

// writePayloadSection writes payload without trimming or normalizing it, then
// adds a separator newline when needed so the following header starts cleanly.
func writePayloadSection(w io.Writer, payload string) {
	_, _ = io.WriteString(w, payload)
	if !strings.HasSuffix(payload, "\n") {
		_, _ = io.WriteString(w, "\n")
	}
}

// githubActionsStopToken returns a 128-bit opaque token for the workflow
// command stop/resume protocol. Callers must not fall back to a fixed token.
func githubActionsStopToken(random io.Reader) (string, error) {
	var raw [16]byte
	if _, err := io.ReadFull(random, raw[:]); err != nil {
		return "", err
	}
	return hex.EncodeToString(raw[:]), nil
}
