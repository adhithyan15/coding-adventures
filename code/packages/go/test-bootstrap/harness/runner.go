package harness

import (
	"fmt"
	"io"
	"os"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/adhithyan15/coding-adventures/code/packages/go/test-bootstrap/prng"
	"github.com/adhithyan15/coding-adventures/code/packages/go/test-bootstrap/tfv"
)

const (
	// Lane is the TF01 lane identifier emitted in `# tf-lane:`.
	Lane = "go"
	// UsageExit is the exit code returned when CLI arguments are invalid.
	UsageExit = 2
)

// RunOptions configures a Suite run.
type RunOptions struct {
	Seed     uint64
	Sabotage bool
}

// ParseArgs parses TF01 runner flags (`--seed <u64>`, `--sabotage always-pass`,
// and ignored runner flag `--nocapture`).  Any unknown flag, non-digit seed,
// overflow, or unsupported sabotage mode returns an error.
func ParseArgs(args []string) (RunOptions, error) {
	var opts RunOptions
	for i := 0; i < len(args); i++ {
		arg := args[i]
		switch arg {
		case "--seed":
			i++
			if i >= len(args) {
				return RunOptions{}, fmt.Errorf("--seed needs a value")
			}
			raw := args[i]
			if !isASCIIDigits(raw) {
				return RunOptions{}, fmt.Errorf("--seed needs a decimal u64, got %q", raw)
			}
			v, err := strconv.ParseUint(raw, 10, 64)
			if err != nil {
				return RunOptions{}, fmt.Errorf("--seed %q does not fit in a u64", raw)
			}
			opts.Seed = v
		case "--sabotage":
			i++
			if i >= len(args) || args[i] != "always-pass" {
				return RunOptions{}, fmt.Errorf("--sabotage needs the mode always-pass")
			}
			opts.Sabotage = true
		case "--nocapture":
			// Ignored for runner flag compatibility.
		default:
			return RunOptions{}, fmt.Errorf("unknown argument %q", arg)
		}
	}
	return opts, nil
}

func isASCIIDigits(s string) bool {
	if s == "" {
		return false
	}
	for i := 0; i < len(s); i++ {
		if s[i] < '0' || s[i] > '9' {
			return false
		}
	}
	return true
}

// Ctx is passed to each test callback.  Tests call Ctx.DeepEqual and
// Ctx.ErrorIs rather than the top-level verdict functions so `--sabotage
// always-pass` can stand between the test and the verdict core (TF01 §6).
type Ctx struct {
	seed     uint64
	sabotage bool
}

// Seed returns this test's isolated sub-seed: SplitMix64(runSeed XOR FNV1a64(id)).
func (c *Ctx) Seed() uint64 { return c.seed }

// Sabotage reports whether `--sabotage always-pass` is active.
func (c *Ctx) Sabotage() bool { return c.sabotage }

// DeepEqual delegates to DeepEqual, or returns Pass() when Sabotage is true.
func (c *Ctx) DeepEqual(actual, expected tfv.Value) Verdict {
	if c.sabotage {
		return Pass()
	}
	return DeepEqual(actual, expected)
}

// ErrorIs delegates to ErrorIs, or returns Pass() when Sabotage is true.
func (c *Ctx) ErrorIs(raised *string, expectedID string) Verdict {
	if c.sabotage {
		return Pass()
	}
	return ErrorIs(raised, expectedID)
}

// Outcome records one test's executed verdict.
type Outcome struct {
	ID      string
	Verdict Verdict
}

// Passed reports whether this test outcome passed.
func (o Outcome) Passed() bool { return o.Verdict.Passed }

// Summary tallies a Suite execution.
type Summary struct {
	Total  int
	Passed int
	Failed int
	Bailed bool
}

// ExitCode returns 0 when no test failed and the run did not bail out, else 1.
func (s Summary) ExitCode() int {
	if s.Bailed || s.Failed > 0 {
		return 1
	}
	return 0
}

type registeredTest struct {
	id   string
	body func(*Ctx) Verdict
}

// Suite holds a collection of uniquely named TF01 tests.
type Suite struct {
	tests    []registeredTest
	seenIDs  map[string]bool
	problems []string
}

// NewSuite creates an empty Suite.
func NewSuite() *Suite {
	return &Suite{seenIDs: make(map[string]bool)}
}

func isValidTestID(id string) bool {
	if id == "" {
		return false
	}
	for i := 0; i < len(id); i++ {
		c := id[i]
		if !(c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9' ||
			c == '.' || c == '_' || c == '/' || c == '-') {
			return false
		}
	}
	return true
}

// Add registers a test with id matching `[A-Za-z0-9._/-]+`.  Invalid or
// duplicate IDs are recorded and cause Run/RunRecorded to emit `Bail out!`
// before any test executes (TF01 §5.2).
func (s *Suite) Add(id string, body func(*Ctx) Verdict) {
	if s.seenIDs == nil {
		s.seenIDs = make(map[string]bool)
	}
	if !isValidTestID(id) {
		s.problems = append(s.problems, fmt.Sprintf("invalid test id %s", strconv.Quote(id)))
		return
	}
	if s.seenIDs[id] {
		s.problems = append(s.problems, fmt.Sprintf("duplicate test id %s", strconv.Quote(id)))
		return
	}
	s.seenIDs[id] = true
	s.tests = append(s.tests, registeredTest{id: id, body: body})
}

// Run executes the suite in deterministic shuffled order, writing TAP v14 to out.
func (s *Suite) Run(opts RunOptions, out io.Writer) (Summary, error) {
	summary, _, err := s.RunRecorded(opts, out)
	return summary, err
}

// RunRecorded executes the suite and also returns each executed Outcome in run order.
func (s *Suite) RunRecorded(opts RunOptions, out io.Writer) (Summary, []Outcome, error) {
	var summary Summary
	if err := writeLine(out, "TAP version 14"); err != nil {
		return summary, nil, err
	}
	if err := writeLine(out, fmt.Sprintf("# tf-lane: %s", Lane)); err != nil {
		return summary, nil, err
	}
	if err := writeLine(out, fmt.Sprintf("# tf-seed: %d", opts.Seed)); err != nil {
		return summary, nil, err
	}
	if len(s.problems) > 0 {
		if err := writeLine(out, fmt.Sprintf("Bail out! %s", strings.Join(s.problems, "; "))); err != nil {
			return summary, nil, err
		}
		if err := flushIfFlusher(out); err != nil {
			return summary, nil, err
		}
		summary.Bailed = true
		return summary, nil, nil
	}

	ids := make([]string, len(s.tests))
	bodies := make(map[string]func(*Ctx) Verdict, len(s.tests))
	for i, t := range s.tests {
		ids[i] = t.id
		bodies[t.id] = t.body
	}
	order := prng.ShuffleOrder(opts.Seed, ids)
	summary.Total = len(order)

	// Emit and flush the 1..N plan before running any test so a mid-run crash
	// or os.Exit leaves an observable plan count for the supervisor (TF01 §6).
	if err := writeLine(out, fmt.Sprintf("1..%d", len(order))); err != nil {
		return summary, nil, err
	}
	if err := flushIfFlusher(out); err != nil {
		return summary, nil, err
	}

	outcomes := make([]Outcome, 0, len(order))
	for idx, id := range order {
		number := idx + 1
		ctx := &Ctx{
			seed:     prng.SubSeed(opts.Seed, id),
			sabotage: opts.Sabotage,
		}
		verdict := runBodySafely(bodies[id], ctx)
		if verdict.Passed {
			summary.Passed++
			outcomes = append(outcomes, Outcome{ID: id, Verdict: verdict})
			if err := writeLine(out, fmt.Sprintf("ok %d - %s", number, id)); err != nil {
				return summary, outcomes, err
			}
			continue
		}

		// Closed failure vocabulary check at the TAP serialization boundary
		// (TF01 §5.3).  Unregistered IDs bail out immediately without leaking
		// the offending ID or callback message.
		if !IsRegisteredFailureID(verdict.FailureID) {
			if err := writeLine(out, "Bail out! invalid failure id"); err != nil {
				return summary, outcomes, err
			}
			if err := flushIfFlusher(out); err != nil {
				return summary, outcomes, err
			}
			summary.Bailed = true
			return summary, outcomes, nil
		}

		summary.Failed++
		outcomes = append(outcomes, Outcome{ID: id, Verdict: verdict})
		if err := writeLine(out, fmt.Sprintf("not ok %d - %s", number, id)); err != nil {
			return summary, outcomes, err
		}
		if err := writeLine(out, "  ---"); err != nil {
			return summary, outcomes, err
		}
		if err := writeLine(out, fmt.Sprintf("  failure_id: %s", yamlQuote(verdict.FailureID))); err != nil {
			return summary, outcomes, err
		}
		if err := writeLine(out, fmt.Sprintf("  message: %s", yamlQuote(verdict.Message))); err != nil {
			return summary, outcomes, err
		}
		if err := writeLine(out, "  ..."); err != nil {
			return summary, outcomes, err
		}
	}
	if err := flushIfFlusher(out); err != nil {
		return summary, outcomes, err
	}
	return summary, outcomes, nil
}

func runBodySafely(body func(*Ctx) Verdict, ctx *Ctx) (verdict Verdict) {
	completed := false
	defer func() {
		if r := recover(); r != nil || !completed {
			// Never copy panic payloads into TAP output (VER00 §7.3, TF01 §5.2).
			verdict = Fail(FailurePanic, "the test panicked")
		}
	}()
	verdict = body(ctx)
	completed = true
	return verdict
}

func writeLine(w io.Writer, line string) error {
	_, err := io.WriteString(w, line+"\n")
	return err
}

func flushIfFlusher(w io.Writer) error {
	if f, ok := w.(interface{ Flush() error }); ok {
		return f.Flush()
	}
	return nil
}

// yamlQuote encodes s as a YAML double-quoted scalar, escaping quotes,
// backslashes, control characters, and Unicode line breaks so no message can
// terminate a YAML block or forge a TAP line.
func yamlQuote(s string) string {
	var b strings.Builder
	b.Grow(len(s) + 2)
	b.WriteByte('"')
	for i := 0; i < len(s); {
		r, width := utf8.DecodeRuneInString(s[i:])
		if r == utf8.RuneError && width == 1 {
			b.WriteString(`\ufffd`)
			i++
			continue
		}
		i += width
		switch {
		case r == '"':
			b.WriteString(`\"`)
		case r == '\\':
			b.WriteString(`\\`)
		case r == '\n':
			b.WriteString(`\n`)
		case r == '\t':
			b.WriteString(`\t`)
		case r == '\r':
			b.WriteString(`\r`)
		case unicode.IsControl(r) || r == '\u2028' || r == '\u2029' || r == '\ufeff':
			fmt.Fprintf(&b, `\u%04x`, r)
		default:
			b.WriteRune(r)
		}
	}
	b.WriteByte('"')
	return b.String()
}

// RunMain parses os.Args[1:], runs suite to os.Stdout (diagnostics to
// os.Stderr), and returns the TF01 exit code (0 pass, 1 fail/bail/IO error,
// 2 usage error).
func RunMain(suite *Suite) int {
	return RunMainWithIO(suite, os.Args[1:], os.Stdout, os.Stderr)
}

// RunMainWithIO is RunMain parameterized over args, stdout, and stderr.
func RunMainWithIO(suite *Suite, args []string, stdout, stderr io.Writer) int {
	opts, err := ParseArgs(args)
	if err != nil {
		_, _ = fmt.Fprintf(stderr, "test-bootstrap: %v\n", err)
		_, _ = fmt.Fprintln(stderr, "usage: <test binary> [--seed <u64>] [--sabotage always-pass]")
		return UsageExit
	}
	if suite == nil {
		_, _ = fmt.Fprintln(stderr, "test-bootstrap: nil suite")
		return 1
	}
	summary, err := suite.Run(opts, stdout)
	if err != nil {
		_, _ = fmt.Fprintf(stderr, "test-bootstrap: failed writing TAP report: %v\n", err)
		return 1
	}
	return summary.ExitCode()
}
