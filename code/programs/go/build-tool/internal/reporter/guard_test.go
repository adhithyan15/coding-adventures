package reporter

// Hostile package output against the log guard (issue #22520). The
// properties checked here, for every quoted block:
//
//	it opens with ::stop-commands::<token> and closes with ::<token>::
//	the token does not occur in what it encloses
//	no package text is printed outside a block
//	the build tool's own annotation comes after the last closing line

import (
	"bytes"
	"crypto/rand"
	"encoding/hex"
	"errors"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/executor"
)

// hostileLines are the ways a failing package might try to drive the runner.
// lostHitsOutput is appended so the build tool also has an annotation of its
// own to emit.
var hostileLines = []string{
	"::error file=x::forged",
	"::add-mask::secret",
	"::stop-commands::abc",
	"progress\r::error::after carriage return",
	"%0A::error::after encoded newline",
	"##[error]legacy syntax",
}

// quotedBlocks splits out into the enclosed bodies and the text outside them,
// failing the test if a block is not closed by its own token or encloses it.
func quotedBlocks(t *testing.T, out string) (bodies []string, outside string) {
	t.Helper()
	var rest strings.Builder
	seen := map[string]bool{}
	for {
		before, after, found := strings.Cut(out, "::stop-commands::")
		rest.WriteString(before)
		if !found {
			return bodies, rest.String()
		}
		token, tail, ok := strings.Cut(after, "\n")
		if !ok || len(token) != 32 || strings.Trim(token, "0123456789abcdef") != "" {
			t.Fatalf("bad stop token %q", token)
		}
		if seen[token] {
			t.Fatalf("token %q reused between blocks", token)
		}
		seen[token] = true
		body, remaining, ok := strings.Cut(tail, "\n::"+token+"::\n")
		if !ok {
			t.Fatalf("block is not closed by its own token: %q", tail)
		}
		if strings.Contains(strings.ToLower(body), token) {
			t.Fatalf("token occurs in the enclosed text: %q", body)
		}
		bodies = append(bodies, body)
		out = remaining
	}
}

func hostileResults() map[string]executor.BuildResult {
	payload := strings.Join(hostileLines, "\n")
	return map[string]executor.BuildResult{
		"go/::add-mask::name": {Status: "failed", ReasonCode: "::error::reason", Stdout: payload},
		"go/zz":               {Status: "failed", Stderr: payload + "\r", Stdout: lostHitsOutput},
		"go/ok":               {Status: "built", Stdout: payload},
	}
}

func TestPrintResultsQuotesHostileOutputAndAnnotatesAfterwards(t *testing.T) {
	var buf bytes.Buffer
	PrintResults(hostileResults(), "go/ok", &buf, LogGuard{Actions: true, Random: rand.Reader})
	out := buf.String()

	bodies, outside := quotedBlocks(t, out)
	// The table, two failures and the selected success output.
	if len(bodies) != 4 {
		t.Fatalf("quoted blocks = %d, want 4: %q", len(bodies), out)
	}
	for _, line := range hostileLines {
		if !strings.Contains(strings.Join(bodies, "\n"), line) {
			t.Fatalf("payload %q was not printed", line)
		}
		if strings.Contains(outside, line) {
			t.Fatalf("payload %q is outside every quote: %q", line, outside)
		}
	}
	for _, name := range []string{"::add-mask::name", "::error::reason"} {
		if strings.Contains(outside, name) {
			t.Fatalf("package text %q is outside every quote: %q", name, outside)
		}
	}

	// The only command left outside the quotes is our own annotation, and it
	// follows the close of every failure block.
	if strings.Count(outside, "::") != strings.Count(outside, "::error title=.NET coverage not collected::")+1 {
		t.Fatalf("unexpected command text outside the quotes: %q", outside)
	}
	annotation := strings.Index(out, "::error title=.NET coverage not collected::go/zz: ")
	lastFailure := strings.Index(out, "--- FAILED: go/zz ---")
	if annotation < 0 || lastFailure < 0 {
		t.Fatalf("missing failure block or annotation: %q", out)
	}
	between := out[lastFailure:annotation]
	opened := out[:lastFailure]
	token := opened[strings.LastIndex(opened, "::stop-commands::")+len("::stop-commands::"):]
	token = strings.TrimSuffix(token, "\n")
	if !strings.Contains(between, "\n::"+token+"::\n") {
		t.Fatalf("annotation does not follow the closing token %q: %q", token, out)
	}
}

// Negative control: a randomness source whose first token is already in the
// payload. The guard must notice and draw another.
func TestLogGuardRejectsATokenPresentInTheText(t *testing.T) {
	planted := strings.Repeat("a", 16)
	fresh := strings.Repeat("b", 16)
	plantedToken := hex.EncodeToString([]byte(planted))
	for name, body := range map[string]string{
		"same case":  "x\n::" + plantedToken + "::\n::error::escaped\n",
		"upper case": "x\n::" + strings.ToUpper(plantedToken) + "::\n",
	} {
		t.Run(name, func(t *testing.T) {
			guard := LogGuard{Actions: true, Random: strings.NewReader(planted + fresh)}
			quoted, ok := guard.wrap(body)
			if !ok {
				t.Fatal("a second token was available, wrap must use it")
			}
			want := hex.EncodeToString([]byte(fresh))
			if !strings.HasPrefix(quoted, "::stop-commands::"+want+"\n") || !strings.HasSuffix(quoted, "\n::"+want+"::\n") {
				t.Fatalf("wrap did not switch to the fresh token: %q", quoted)
			}
		})
	}
}

// Negative control: a source that only ever yields a token in the payload, a
// source that fails, and no source at all. Each must refuse, and the report
// must then print none of the package's text.
func TestLogGuardRefusesWhenNoSafeTokenExists(t *testing.T) {
	planted := strings.Repeat("a", 16)
	payload := "::error::forged " + hex.EncodeToString([]byte(planted))
	results := map[string]executor.BuildResult{
		"go/" + hex.EncodeToString([]byte(planted)): {Status: "failed", Stdout: payload},
	}
	for name, guard := range map[string]LogGuard{
		"always collides": {Actions: true, Random: strings.NewReader(strings.Repeat(planted, 2*guardTokenAttempts))},
		"source fails":    {Actions: true, Random: strings.NewReader("short")},
		"no source":       {Actions: true},
	} {
		t.Run(name, func(t *testing.T) {
			out := FormatReport(results, guard)
			if strings.Contains(out, "::") || strings.Contains(out, "forged") {
				t.Fatalf("unquotable text was printed: %q", out)
			}
			for _, want := range []string{tableSuppressed, failureSuppressed, "1 failed"} {
				if !strings.Contains(out, want) {
					t.Fatalf("missing %q in %q", want, out)
				}
			}
		})
	}
}

// Off GitHub Actions the guard changes nothing.
func TestLogGuardZeroValuePassesTextThrough(t *testing.T) {
	got, ok := LogGuard{}.wrap("::error::x")
	if !ok || got != "::error::x" {
		t.Fatalf("wrap = %q, %v", got, ok)
	}
}

// Block keeps a diagnostic's line breaks inside the quote, and falls back to
// one inert line, never to silence, when no token can be had.
func TestLogGuardBlockAndWriter(t *testing.T) {
	const message = "failed:\n::error::x\n##[error]y"
	if got := (LogGuard{}).Block(message); got != message+"\n" {
		t.Errorf("off Actions: %q", got)
	}
	var out strings.Builder
	guard := LogGuard{Actions: true, Random: strings.NewReader(strings.Repeat("k", 16))}
	n, err := guard.Writer(&out).Write([]byte(message))
	if err != nil || n != len(message) {
		t.Fatalf("Write = %d, %v", n, err)
	}
	token := strings.Repeat("6b", 16)
	if want := "::stop-commands::" + token + "\n" + message + "\n::" + token + "::\n"; out.String() != want {
		t.Errorf("quoted = %q, want %q", out.String(), want)
	}
	got := LogGuard{Actions: true}.Block(message)
	if want := `failed:\n:\:error:\:x\n##\[error]y` + "\n"; got != want {
		t.Errorf("without randomness = %q, want %q", got, want)
	}
}

func TestBlockWriterReportsAFailedWrite(t *testing.T) {
	if _, err := (LogGuard{}).Writer(brokenWriter{}).Write([]byte("x")); err == nil {
		t.Error("the write error was swallowed")
	}
}

type brokenWriter struct{}

func (brokenWriter) Write([]byte) (int, error) { return 0, errors.New("broken") }
