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
// The history job (slice 5b) is held the same way, and the workflow it calls
// byte for byte, so that every step of it is fixed.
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
	// historyWorkflow is what the history job calls.
	historyWorkflow = ".github/workflows/kiln-history.yml"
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

// historyJobForms are the accepted texts of the calling job of the history
// check (KILN22 section 11, slice 5b).
var historyJobForms = []string{`  kiln-history:
    name: kiln-pilot-history
    permissions:
      contents: read
      actions: read
    uses: ./.github/workflows/kiln-history.yml`}

// historyWorkflowForms are the accepted texts of the called workflow, the
// whole file, comments included: GitHub reads "${{ }}" even in a comment
// line of a script.  It is a file of its own because a caller's top-level
// env and defaults are not passed into a called workflow.
var historyWorkflowForms = []string{`name: Kiln pilot history

# KILN22 slice 5b, kiln-pilot-history: may a pilot package be retired? It is
# decided from the reports of earlier runs of main by a judge built from the
# base commit, and no code of the change runs. With no retirement proposed it
# asks nothing and passes.
#
# Called only by the kiln-history job of ci.yml. It is a file of its own so
# that no top-level env or defaults of ci.yml reaches it. "kiln pilot
# validate" holds this whole file byte for byte: change the accepted form in
# internal/pilotgate/workflow.go first, in its own pull request.

on:
  workflow_call:

permissions:
  contents: read
  actions: read

jobs:
  prove:
    name: prove
    runs-on: ubuntu-latest
    timeout-minutes: 45
    permissions:
      contents: read
      actions: read
    defaults:
      run:
        shell: bash
    steps:
      - name: Check out the tree under test
        uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          path: head
          fetch-depth: 2
          persist-credentials: false
          filter: blob:none
          sparse-checkout: |
            .github
            code/kiln
            code/programs/go/kiln
            code/packages/go

      - name: Find the base commit
        id: base
        env:
          EVENT: ${{ github.event_name }}
          BEFORE: ${{ github.event.before }}
        run: |
          set -euo pipefail
          sha="$(git -C "$GITHUB_WORKSPACE/head" rev-parse 'HEAD^1')"
          [[ "$sha" =~ ^[0-9a-f]{40}$ ]]
          if [ "$EVENT" = push ] && [ "$BEFORE" != "$sha" ]; then
            echo "::error::this push did not add exactly one first-parent commit, so the judge has no trusted base"
            exit 1
          fi
          echo "sha=$sha" >> "$GITHUB_OUTPUT"

      - name: Check out the base commit
        uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          ref: ${{ steps.base.outputs.sha }}
          path: base
          persist-credentials: false
          filter: blob:none
          sparse-checkout: |
            .github
            code/kiln
            code/programs/go/kiln
            code/packages/go

      - name: Set up Go
        uses: actions/setup-go@b7ad1dad31e06c5925ef5d2fc7ad053ef454303e # v7.0.0
        with:
          go-version: '1.26.1'
          cache: false

      - name: Prove any retirement from the history of main
        env:
          GOWORK: 'off'
          GOFLAGS: -mod=readonly
          GOPROXY: 'off'
          GOTOOLCHAIN: local
          CGO_ENABLED: '0'
          BASE_SHA: ${{ steps.base.outputs.sha }}
          REPOSITORY: ${{ github.repository }}
          KILN_HISTORY_TOKEN: ${{ github.token }}
        run: |
          set -euo pipefail
          source="$GITHUB_WORKSPACE/base/code/programs/go/kiln"
          if [ ! -f "$source/pilotgatecmd.go" ]; then
            echo "::error::base holds no pilot gate, so there is no judge to build"
            exit 1
          fi
          if [ ! -f "$source/pilothistorycmd.go" ]; then
            echo "::notice::base has no history check; its validator refuses every retirement"
            exit 0
          fi
          cd "$source"
          go build -buildvcs=true -o "$RUNNER_TEMP/kiln-history/kiln" .
          "$RUNNER_TEMP/kiln-history/kiln" pilot history --head "$GITHUB_WORKSPACE/head" --base "$GITHUB_WORKSPACE/base" --base-commit "$BASE_SHA" --repository "$REPOSITORY" --summary "$GITHUB_STEP_SUMMARY"
`}

// checkHistoryFile lists what is wrong with head's called workflow.
func checkHistoryFile(head Tree) []string {
	text, err := read(head, historyWorkflow, maxWorkflow)
	if err != nil {
		return []string{historyWorkflow + " cannot be read"}
	}
	for _, form := range historyWorkflowForms {
		if strings.ReplaceAll(string(text), "\r\n", "\n") == form {
			return nil
		}
	}
	return []string{historyWorkflow + " is not in an accepted form"}
}

// The lines "CI gate" must hold for the history job.
const (
	historyNeedsResult = `          KILN_HISTORY_RESULT: ${{ needs['kiln-history'].result }}`
	historyCase        = `          case "$KILN_HISTORY_RESULT" in
            success) ;;
            *) echo "::error::kiln-pilot-history did not pass (result: $KILN_HISTORY_RESULT)"; fail=1 ;;
          esac`
)

// checkHistoryWiring lists what is wrong with ci.yml's wiring of the history
// job.
func checkHistoryWiring(blocks map[string][][]string) []string {
	var wrong []string
	job := blocks["kiln-history"]
	if len(job) != 1 {
		return []string{"ci.yml must define the job kiln-history exactly once"}
	}
	known := false
	for _, form := range historyJobForms {
		// The forms are compared as the file's lines are read: without blank
		// and comment lines.
		known = known || strings.Join(job[0], "\n") == form
	}
	if !known {
		wrong = append(wrong, "the job kiln-history is not in an accepted form")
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
				needed = needed || strings.TrimSpace(n) == "kiln-history"
			}
		}
		always = always || line == gateAlways
		if strings.Contains(line, "kiln-history") && strings.Contains(line, ".result") {
			results++
			if line != historyNeedsResult {
				wrong = append(wrong, "ci-gate reads the history's result in an unexpected way")
			}
		}
		if strings.Contains(line, "continue-on-error") {
			wrong = append(wrong, "ci-gate may not continue on error")
		}
		if strings.Contains(line, "KILN_HISTORY_RESULT=") {
			wrong = append(wrong, "ci-gate may not assign the history's result")
		}
	}
	if !needed {
		wrong = append(wrong, "ci-gate must list kiln-history in `needs`")
	}
	if !always {
		wrong = append(wrong, "ci-gate must run with `if: always()`")
	}
	if results != 1 {
		wrong = append(wrong, "ci-gate must take the history's result into KILN_HISTORY_RESULT, once")
	}
	if !strings.Contains("\n"+strings.Join(gate, "\n")+"\n", "\n"+historyCase+"\n") {
		wrong = append(wrong, "ci-gate must fail unless the history's result is exactly success")
	}
	return wrong
}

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
	wrong := checkHistoryWiring(blocks)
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
