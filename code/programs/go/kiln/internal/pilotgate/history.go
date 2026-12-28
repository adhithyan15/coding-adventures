package pilotgate

// The history check, `kiln-pilot-history` (KILN22 sections 8.1 and 11, slice
// 5b): may a package be retired?
//
// Retiring deletes the BUILD file, and with it the comparison that would show
// Kiln being wrong.  So it is allowed only after the two have agreed for a
// while.  The evidence is not a file in the repository, which any change
// could write.  It is what the gate reported on earlier runs of main:
//
//	runs of main, newest first        one host's verdict
//	+----------------------+
//	| run 90  clean        |  count 1
//	| run 89  no gate step |  (compared nothing: neither counts nor breaks)
//	| run 88  clean        |  count 2
//	|   ...                |
//	| run 60  clean        |  count 20, and 7 days back  ->  PROVEN
//	| run 59  finding      |  older than what was needed: resolved
//	+----------------------+
//
// Had run 70 held the finding, the count would have stopped at 19 there and
// the answer would be no.  Three hosts need that answer each.
//
// One rule runs through the whole file: what cannot be read is "not proven".
// There is no error that turns into a pass.
//
// Like the rest of this package, it opens no connection and reads no clock.
// It asks a [History] and is told the time, as seconds since 1970, which is
// all the arithmetic here needs.

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"strconv"
	"strings"
)

// The thresholds of section 8.1.
const (
	// NeededRuns clean comparisons in a row, on each host ...
	NeededRuns = 20
	// ... whose oldest and newest are at least this far apart.
	NeededSpan int64 = 7 * 24 * 3600
	// MaxAge is how old the newest comparison may be.  A pilot that stopped
	// running says nothing about the package as it is now.
	MaxAge int64 = 72 * 3600
	// maxRuns bounds how far back one check looks.
	maxRuns = 2500
)

// HistoryRun is one run of the CI workflow on the main branch.
type HistoryRun struct {
	ID      int64
	HeadSHA string
	// Created is when the run was made, in seconds since 1970.
	Created int64
}

// Leg is one attempt at the pilot's job for one host.
type Leg struct {
	// Host is the runner label of the matrix leg.
	Host string
	// Conclusion is the job's.
	Conclusion string
	// GateRan says the step that runs the gate was reached.
	GateRan bool
	// Steps says the service listed the job's steps.  Without them nothing
	// shows where a job stopped.
	Steps             bool
	Started, Finished int64
}

// History is the record of earlier runs.  Every method fails rather than
// return part of an answer.
type History interface {
	// Runs gives one page, numbered from 1, of the CI workflow's runs on
	// main for one event, newest first.  An empty page is the end.
	Runs(ctx context.Context, event string, page int) ([]HistoryRun, error)
	// Ancestor says whether sha is the commit of, or an ancestor of it.
	Ancestor(ctx context.Context, sha, of string) (bool, error)
	// Legs gives the pilot's jobs of a run, every attempt included.
	Legs(ctx context.Context, run HistoryRun) ([]Leg, error)
	// Reports gives the gate reports the run kept for a host.  An expired or
	// unreadable one is an error.
	Reports(ctx context.Context, run HistoryRun, host string) ([][]byte, error)
}

// pilotHosts are the hosts section 8.1 means by "each host", with the name
// the gate gives their operating system and the events whose runs have them.
// macOS joins only the daily schedule (section 9.1), so push runs need not be
// asked for it.
var pilotHosts = []struct {
	label, os string
	events    []string
}{
	{"ubuntu-latest", "linux", []string{"push", "schedule"}},
	{"windows-2025", "windows", []string{"push", "schedule"}},
	{"macos-latest", "darwin", []string{"schedule"}},
}

var historyEvents = []string{"push", "schedule"}

// Evidence is what one host's count came to.
type Evidence struct {
	Host   string
	Clean  int
	Newest int64
	Oldest int64
}

func (e Evidence) enough() bool {
	return e.Clean >= NeededRuns && e.Newest-e.Oldest >= NeededSpan
}

func (e Evidence) String() string {
	s := e.Host + ": " + itoa(e.Clean) + " clean comparisons"
	if e.Clean > 0 {
		s += " spanning " + strconv.FormatFloat(float64(e.Newest-e.Oldest)/86400, 'f', 1, 64) + " days"
	}
	return s
}

func counted(counts []Evidence) string {
	parts := make([]string, len(counts))
	for i, e := range counts {
		parts[i] = e.String()
	}
	return "[" + strings.Join(parts, "; ") + "]"
}

func runID(r HistoryRun) string { return strconv.FormatInt(r.ID, 10) }

// stream reads one event's runs a page at a time.
type stream struct {
	event string
	page  int
	buf   []HistoryRun
	last  int64
	seen  map[int64]bool
	done  bool
}

// next returns the newest run not yet taken, without taking it; nil is the
// end of the list.  New runs arriving while paging push older ones onto the
// next page, so a run seen before is dropped.  A run newer than the one
// before it means the list is not what it says, which is an error.
func (s *stream) next(ctx context.Context, h History) (*HistoryRun, error) {
	for !s.done {
		if len(s.buf) > 0 {
			return &s.buf[0], nil
		}
		s.page++
		// Far more pages than maxRuns runs can fill: the service repeats.
		if s.page > maxRuns/20 {
			return nil, errors.New("the list of " + s.event + " runs does not end")
		}
		runs, err := h.Runs(ctx, s.event, s.page)
		if err != nil {
			return nil, err
		}
		s.done = len(runs) == 0
		for _, r := range runs {
			if s.seen[r.ID] {
				continue
			}
			if r.Created <= 0 || (s.last != 0 && r.Created > s.last) {
				return nil, errors.New("the list of " + s.event + " runs is out of order")
			}
			s.seen[r.ID], s.last = true, r.Created
			s.buf = append(s.buf, r)
		}
	}
	return nil, nil
}

// Prove says whether the history shows that pkg may be retired.  tested is
// the commit under judgement, whose own runs are not evidence.  base is the
// commit it is judged from, on main: a clean comparison counts only if its
// commit is base or an ancestor of it, since a run can call itself "main"
// (a tag of that name does) on a commit main never had.  An unclean one stops
// the count wherever its commit is.  A nil error is the only yes.  The
// evidence counted so far is returned either way.
func Prove(ctx context.Context, h History, pkg, tested, base string, now int64) ([]Evidence, error) {
	counts := make([]Evidence, len(pilotHosts))
	for i, host := range pilotHosts {
		counts[i].Host = host.label
	}
	if h == nil || now <= 0 || !commitID.MatchString(base) {
		return counts, errors.New("there is no history to read")
	}
	// Three hosts share a run's commit, so each is asked about once.
	onMain := map[string]bool{}
	streams := map[string]*stream{}
	for _, event := range historyEvents {
		streams[event] = &stream{event: event, seen: map[int64]bool{}}
	}
	for looked := 0; ; looked++ {
		// Which lists can still help an undecided host.
		wanted := map[string]bool{}
		for i, host := range pilotHosts {
			if !counts[i].enough() {
				for _, event := range host.events {
					wanted[event] = true
				}
			}
		}
		if len(wanted) == 0 {
			return counts, nil
		}
		if looked >= maxRuns {
			return counts, errors.New("not enough evidence in the newest " + itoa(maxRuns) + " runs: " + counted(counts))
		}
		var run *HistoryRun
		var from *stream
		for _, event := range historyEvents {
			if !wanted[event] {
				continue
			}
			r, err := streams[event].next(ctx, h)
			if err != nil {
				return counts, errors.New("the runs cannot be listed: " + err.Error())
			}
			if r != nil && (run == nil || r.Created > run.Created) {
				run, from = r, streams[event]
			}
		}
		if run == nil {
			return counts, errors.New("the runs of main end before there is enough evidence: " + counted(counts))
		}
		at := *run
		from.buf = from.buf[1:]
		if at.HeadSHA == tested {
			continue
		}
		legs, err := h.Legs(ctx, at)
		if err != nil {
			return counts, errors.New("run " + runID(at) + ": its jobs cannot be read: " + err.Error())
		}
		for i, host := range pilotHosts {
			if counts[i].enough() || !contains(host.events, from.event) {
				continue
			}
			ran := attempts(legs, host.label)
			if len(ran) == 0 {
				continue
			}
			if err := clean(ctx, h, at, ran, pkg, host.label, host.os); err != nil {
				return counts, errors.New(host.label + ": run " + runID(at) + " is not clean, after " + itoa(counts[i].Clean) +
					" clean comparisons of the " + itoa(NeededRuns) + " needed: " + err.Error())
			}
			on, asked := onMain[at.HeadSHA]
			if !asked {
				if on, err = h.Ancestor(ctx, at.HeadSHA, base); err != nil {
					return counts, errors.New("run " + runID(at) + ": whether its commit is on main cannot be read: " + err.Error())
				}
				onMain[at.HeadSHA] = on
			}
			if !on {
				continue
			}
			if counts[i].Clean == 0 {
				counts[i].Newest = at.Created
				if now-at.Created > MaxAge {
					return counts, errors.New(host.label + ": the newest comparison, run " + runID(at) + ", is older than " +
						strconv.FormatInt(MaxAge/3600, 10) + " hours")
				}
			}
			counts[i].Clean++
			counts[i].Oldest = at.Created
		}
	}
}

// attempts lists the distinct attempts of a host's job that reached the gate
// step.  A re-run of other jobs lists an untouched job again, unchanged, so
// identical entries are one attempt.
func attempts(legs []Leg, host string) []Leg {
	var out []Leg
	seen := map[Leg]bool{}
	for _, l := range legs {
		if l.Host != host {
			continue
		}
		// "Nothing was compared" needs a reason: the job was skipped or
		// cancelled, or its steps show it stopped before the gate.  A job
		// that succeeded without the gate, or that lists no steps, is
		// something this check does not understand, and is kept as unclean.
		stopped := l.Conclusion == "skipped" || l.Conclusion == "cancelled" || (l.Steps && l.Conclusion != "success")
		if !l.GateRan && stopped {
			continue
		}
		if !seen[l] {
			seen[l] = true
			out = append(out, l)
		}
	}
	return out
}

// clean is nil when one host's comparison in one run found nothing.
func clean(ctx context.Context, h History, run HistoryRun, ran []Leg, pkg, host, goos string) error {
	switch {
	case len(ran) > 1:
		return errors.New("the gate ran in more than one attempt, and an earlier report may be gone")
	case !ran[0].Steps:
		return errors.New("the job lists no steps")
	case !ran[0].GateRan:
		return errors.New("the job succeeded without running the gate")
	case ran[0].Conclusion != "success":
		return errors.New("the job's conclusion is " + ran[0].Conclusion)
	}
	reports, err := h.Reports(ctx, run, host)
	if err != nil {
		return errors.New("its report cannot be read: " + err.Error())
	}
	if len(reports) == 0 {
		return errors.New("it kept no report")
	}
	for _, data := range reports {
		if err := cleanReport(data, run, pkg, goos); err != nil {
			return err
		}
	}
	return nil
}

// cleanReport holds one kiln-pilot-gate-report/1 to what it must say.  Every
// condition is one the report states outright; a missing field has its zero
// value, which none of them accepts.
func cleanReport(data []byte, run HistoryRun, pkg, goos string) error {
	var r Report
	d := json.NewDecoder(bytes.NewReader(data))
	if err := d.Decode(&r); err != nil {
		return errors.New("the report does not parse")
	}
	if d.More() {
		return errors.New("data follows the report")
	}
	switch {
	case r.Schema != ReportSchema:
		return errors.New("not a " + ReportSchema)
	case r.Head != run.HeadSHA || !commitID.MatchString(r.Head) || !commitID.MatchString(r.Base):
		return errors.New("the report is not of this run's commit")
	case r.OS != goos:
		return errors.New("the report is from another operating system")
	case r.Bootstrap:
		return errors.New("its judge was not built from base")
	case !r.Passed || r.Failures == nil || len(r.Failures) != 0:
		return errors.New("the gate did not pass")
	}
	found := 0
	for _, p := range r.Packages {
		if p.Name != pkg {
			continue
		}
		found++
		switch {
		case p.State != Native:
			return errors.New("the package was not native")
		case p.Kiln == nil || !p.Kiln.Passed || p.Kiln.Package != pkg:
			return errors.New("Kiln did not pass")
		case !p.Comparison.Ran || p.Comparison.Findings == nil:
			return errors.New("no comparison was made")
		case len(p.Comparison.Findings) != 0:
			return errors.New("it has " + itoa(len(p.Comparison.Findings)) + " unresolved finding(s)")
		}
	}
	if found != 1 {
		return errors.New("the report does not list the package exactly once")
	}
	return nil
}
