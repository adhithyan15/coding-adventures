package parser

// The frame budget on the lazy path (security review of the Go F12 port)
// ======================================================================
//
// HardMaxFrames is an upper bound on the Go stack frames the matcher can have
// live, measured so the worst case at the budget fits a 64 MB stack. A lazy
// parse nests more frames per level than a token-slice parse: every element
// goes through match -> matchLazy -> match, and every rule adds
// parseRuleBodyLazy. Charged like the slice path, a lazy parse at the budget
// overflowed 96 MB. parseRule therefore charges a lazy rule level
// 2 x weight + 1 frames.
//
// Overflowing the stack is fatal to the whole process (not a panic a test
// can recover), so the deep parse runs in a child process: the test binary
// re-runs itself with an environment variable naming the case.

import (
	"errors"
	"os"
	"os/exec"
	"runtime/debug"
	"strings"
	"testing"
)

const stackChildEnv = "PARSER_RELEX_STACK_CHILD"

// deepGroupGrammar is the frame budget's worst case: a rule whose body is 50
// groups deep, recursing through an optional at the centre.
func deepGroupGrammar() string {
	const groups = 50
	return "a = " + strings.Repeat("( ", groups) + "LBRACKET [ a ] RBRACKET" +
		strings.Repeat(" )", groups) + " | NUMBER ;"
}

// stackCap is the stack the worst case must fit: 64 MB, as HardMaxFrames
// documents, or 128 MB under the race detector, whose instrumentation makes
// every frame larger (the token-slice path does not fit 64 MB there either).
func stackCap() int {
	if raceEnabled {
		return 128 << 20
	}
	return 64 << 20
}

// runStackChild parses 1,000,000 nested brackets with no MaxDepth limit
// (clamped to HardMaxDepth) under the stackCap, lazily or not, and exits 0
// if the frame budget refused it, 3 on any other outcome. A stack overflow
// kills the process with Go's fatal error instead.
func runStackChild(lazy bool) {
	debug.SetMaxStack(stackCap())
	toks := nestedTokens(1_000_000)
	g, err := parseGrammarText(deepGroupGrammar())
	if err != nil {
		os.Exit(3)
	}
	opts := Options{MaxDepth: int(^uint(0) >> 1)}
	var perr error
	if lazy {
		_, perr = NewGrammarParserWithLexer[int](&sliceLexer{toks: toks}, g, opts).Parse()
	} else {
		_, perr = NewGrammarParserWithOptions(toks, g, opts).Parse()
	}
	if errors.Is(perr, ErrMaxDepth) && strings.Contains(perr.Error(), "stack-frame budget") {
		os.Exit(0)
	}
	os.Exit(3)
}

func TestRelexLazyParseAtTheFrameBudgetFitsA64MBStack(t *testing.T) {
	switch os.Getenv(stackChildEnv) {
	case "lazy":
		runStackChild(true)
	case "slice":
		runStackChild(false)
	}
	if testing.Short() {
		t.Skip("spawns child processes that use 64 MB of stack or more")
	}
	for _, mode := range []string{"slice", "lazy"} {
		cmd := exec.Command(os.Args[0], "-test.run=^TestRelexLazyParseAtTheFrameBudgetFitsA64MBStack$")
		cmd.Env = append(os.Environ(), stackChildEnv+"="+mode)
		out, err := cmd.CombinedOutput()
		if err != nil {
			msg := string(out)
			if i := strings.Index(msg, "goroutine "); i > 0 {
				msg = msg[:i] // the overflow message, not the whole trace
			}
			t.Fatalf("%s parse at the frame budget did not stop cleanly under a %d MB stack: %v\n%s", mode, stackCap()>>20, err, msg)
		}
	}
}

// The lazy charge per rule level, directly: the same nesting that a token
// slice parses within the budget costs a lazy parse more than twice as many
// frames, so it stops at less than half the depth.
func TestRelexLazyRuleLevelsAreChargedMoreFrames(t *testing.T) {
	g, err := parseGrammarText(deepGroupGrammar())
	if err != nil {
		t.Fatal(err)
	}
	depthAt := func(lazy bool) int {
		opts := Options{MaxDepth: int(^uint(0) >> 1)}
		toks := nestedTokens(10_000)
		var perr error
		if lazy {
			_, perr = NewGrammarParserWithLexer[int](&sliceLexer{toks: toks}, g, opts).Parse()
		} else {
			_, perr = NewGrammarParserWithOptions(toks, g, opts).Parse()
		}
		var pe *GrammarParseError
		if !errors.As(perr, &pe) || !strings.Contains(perr.Error(), "stack-frame budget") {
			t.Fatalf("lazy=%v: %v", lazy, perr)
		}
		// "... frames in use at rule depth N"
		msg := perr.Error()
		i := strings.LastIndex(msg, "rule depth ")
		n := 0
		for _, c := range msg[i+len("rule depth "):] {
			if c < '0' || c > '9' {
				break
			}
			n = n*10 + int(c-'0')
		}
		return n
	}
	slice, lazy := depthAt(false), depthAt(true)
	if lazy*2 >= slice {
		t.Fatalf("lazy refused at rule depth %d, slice at %d: lazy levels are not charged extra", lazy, slice)
	}
}
