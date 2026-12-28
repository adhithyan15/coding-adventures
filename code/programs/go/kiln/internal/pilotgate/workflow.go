package pilotgate

// Rule 6 of section 8.2: while any marker exists, ci.yml defines the pilot's
// job, "CI gate" needs it, and only "success" passes.
//
// This reads the workflow as text.  A YAML reader would be a dependency, and
// would have to guess how the CI service reads anchors, merge keys and odd
// spellings.  Instead the job's text is FIXED: comments and blank lines aside,
// it equals one of the forms below, so an added `if:`, a `continue-on-error`,
// a different matrix or a different called workflow all fail alike.  Changing
// the job therefore takes two pull requests, this list first.
//
// What it cannot stop is an edit to the "CI gate" job's own script that keeps
// these lines and ignores them.  Section 5.4 accepts that (P20); the guard of
// section 5.5 is the answer to it.

import (
	"regexp"
	"strings"
)

// The workflow files the gate reads or requires.
const (
	ciWorkflow   = ".github/workflows/ci.yml"
	gateWorkflow = ".github/workflows/kiln-pilot.yml"
)

// pilotJobForms are the accepted texts of the calling job.
var pilotJobForms = []string{`  kiln-pilot:
    name: Kiln pilot (${{ matrix.os }})
    needs: detect
    strategy:
      fail-fast: false
      matrix:
        os: ${{ fromJSON(needs.detect.outputs.cross_os_full == 'true' && '["ubuntu-latest", "macos-latest", "windows-2025"]' || '["ubuntu-latest", "windows-2025"]') }}
    permissions:
      contents: read
    uses: ./.github/workflows/kiln-pilot.yml
    with:
      os: ${{ matrix.os }}`}

// The lines "CI gate" must hold.
const (
	gateNeedsResult = `          KILN_PILOT_RESULT: ${{ needs['kiln-pilot'].result }}`
	gateAlways      = `    if: always()`
	gateCase        = `          case "$KILN_PILOT_RESULT" in
            success) ;;
            *) echo "::error::the Kiln pilot did not pass (result: $KILN_PILOT_RESULT)"; fail=1 ;;
          esac`
)

var (
	jobHeader = regexp.MustCompile(`^  ([^\s#][^:]*):\s*(#.*)?$`)
	needsList = regexp.MustCompile(`^    needs: \[([^\]]*)\]\s*$`)
)

// jobBlocks splits the jobs of a workflow into their lines, comments and blank
// lines removed.  A job name that appears twice keeps both blocks.
func jobBlocks(text string) map[string][][]string {
	out := map[string][][]string{}
	inJobs, current := false, ""
	for _, line := range strings.Split(strings.ReplaceAll(text, "\r\n", "\n"), "\n") {
		trimmed := strings.TrimSpace(line)
		if trimmed == "" || strings.HasPrefix(trimmed, "#") {
			continue
		}
		line = strings.TrimRight(line, " \t")
		if !strings.HasPrefix(line, " ") {
			inJobs, current = line == "jobs:", ""
			continue
		}
		if !inJobs {
			continue
		}
		if m := jobHeader.FindStringSubmatch(line); m != nil {
			current = m[1]
			out[current] = append(out[current], nil)
		}
		if current != "" {
			last := len(out[current]) - 1
			out[current][last] = append(out[current][last], line)
		}
	}
	return out
}

// checkWorkflow lists what is wrong with ci.yml's wiring of the pilot.
func checkWorkflow(text string) []string {
	blocks := jobBlocks(text)
	var wrong []string
	switch pilot := blocks["kiln-pilot"]; {
	case len(pilot) != 1:
		wrong = append(wrong, "ci.yml must define the job kiln-pilot exactly once")
	default:
		known := false
		for _, form := range pilotJobForms {
			known = known || strings.Join(pilot[0], "\n") == form
		}
		if !known {
			wrong = append(wrong, "the job kiln-pilot is not in an accepted form (it may have no `if:` and no other change)")
		}
	}
	gates := blocks["ci-gate"]
	if len(gates) != 1 {
		return append(wrong, "ci.yml must define the job ci-gate exactly once")
	}
	gate := gates[0]
	needed, always, results := false, false, 0
	for _, line := range gate {
		if m := needsList.FindStringSubmatch(line); m != nil {
			for _, n := range strings.Split(m[1], ",") {
				needed = needed || strings.TrimSpace(n) == "kiln-pilot"
			}
		}
		always = always || line == gateAlways
		if strings.Contains(line, "kiln-pilot") && strings.Contains(line, ".result") {
			results++
			if line != gateNeedsResult {
				wrong = append(wrong, "ci-gate reads the pilot's result in an unexpected way")
			}
		}
		if strings.Contains(line, "continue-on-error") {
			wrong = append(wrong, "ci-gate may not continue on error")
		}
		if strings.Contains(line, "KILN_PILOT_RESULT=") {
			wrong = append(wrong, "ci-gate may not assign the pilot's result")
		}
	}
	if !needed {
		wrong = append(wrong, "ci-gate must list kiln-pilot in `needs`")
	}
	if !always {
		wrong = append(wrong, "ci-gate must run with `if: always()`")
	}
	if results != 1 {
		wrong = append(wrong, "ci-gate must take the pilot's result into KILN_PILOT_RESULT, once")
	}
	if !strings.Contains("\n"+strings.Join(gate, "\n")+"\n", "\n"+gateCase+"\n") {
		wrong = append(wrong, "ci-gate must fail unless the pilot's result is exactly success")
	}
	return wrong
}
