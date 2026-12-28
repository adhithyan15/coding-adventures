// These tests hand rendered lines to a real sh, and model the two parsers
// that read a Windows line, instead of trusting the expected strings.
package cmdrender

import (
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"testing"
	"unicode/utf8"
)

// hostile is the seed corpus: each entry would do something if a shell read it.
var hostile = []string{
	"", "plain", "two words", "it's", "'", "''", `'\''`, `"`, `\`, `\\`,
	"$(id)", "`id`", "$HOME", "${PATH}", "$((1+1))", "*", "?", "[a-z]", "~", "{a,b}",
	"; id", "| id", "& id", "&& id", "> out", "< in", "#c", "a\nid", "a\r\nid", "\t",
	"%PATH%", "!PATH!", "^&", "-n", "--", "é ✓", "';id;'", "\\\n",
}

// words parses line with a real sh, exactly as `sh -c` would, and returns the
// words it produced.  The NUL separator cannot occur inside an argument, so
// the result is unambiguous even when arguments hold newlines.
func words(t *testing.T, dir, line string) []string {
	t.Helper()
	cmd := exec.Command("sh", "-c", "set -- "+line+"\n"+`printf '%s\000' "$@"`)
	cmd.Dir = dir
	out, err := cmd.Output()
	if err != nil {
		t.Fatalf("sh failed on %q: %v", line, err)
	}
	return strings.Split(strings.TrimSuffix(string(out), "\x00"), "\x00")
}

func needSh(tb testing.TB) {
	tb.Helper()
	if runtime.GOOS == "windows" {
		tb.Skip("POSIX sh round-trip runs on Unix hosts")
	}
}

func TestPOSIXRoundTripThroughSh(t *testing.T) {
	needSh(t)
	line, err := RenderCommand(command("tool", hostile...), POSIX)
	if err != nil {
		t.Fatal(err)
	}
	want := append([]string{"tool"}, hostile...)
	if got := words(t, t.TempDir(), line); !slices.Equal(got, want) {
		t.Fatalf("sh saw %q, want %q", got, want)
	}
}

// TestPOSIXExecutesNothing runs the rendered line itself, the way the
// executor does, with arguments that try to create a file.
func TestPOSIXExecutesNothing(t *testing.T) {
	needSh(t)
	dir := t.TempDir()
	attacks := []string{"$(touch a)", "`touch b`", "; touch c", "\ntouch d", "| touch e", "> f", "' ; touch g ; '"}
	line, err := RenderCommand(command("printf", append([]string{`%s\000`}, attacks...)...), POSIX)
	if err != nil {
		t.Fatal(err)
	}
	cmd := exec.Command("sh", "-c", line)
	cmd.Dir = dir
	out, err := cmd.Output()
	if err != nil {
		t.Fatal(err)
	}
	if want := strings.Join(attacks, "\x00") + "\x00"; string(out) != want {
		t.Errorf("printf received %q, want %q", out, want)
	}
	entries, err := os.ReadDir(dir)
	if err != nil || len(entries) != 0 {
		t.Errorf("an argument was executed: %v %v", entries, err)
	}
}

// TestNegativeControlDoubleQuotes proves the harness can fail: the quoting
// this package used to do lets sh run a substitution, and words() sees it.
func TestNegativeControlDoubleQuotes(t *testing.T) {
	needSh(t)
	dir := t.TempDir()
	old := `"$(touch owned; echo run)"`
	if got := words(t, dir, old); !slices.Equal(got, []string{"run"}) {
		t.Fatalf("sh saw %q; the control expected the substitution to run", got)
	}
	if _, err := os.Stat(filepath.Join(dir, "owned")); err != nil {
		t.Fatalf("control did not execute: %v", err)
	}
}

func FuzzPOSIXRoundTrip(f *testing.F) {
	needSh(f)
	for i, s := range hostile {
		f.Add(s, hostile[len(hostile)-1-i])
	}
	f.Fuzz(func(t *testing.T, a, b string) {
		line, err := RenderCommand(command("tool", a, b), POSIX)
		if strings.ContainsRune(a+b, 0) || !utf8.ValidString(a) || !utf8.ValidString(b) {
			if err == nil {
				t.Fatalf("accepted unrepresentable arguments %q %q", a, b)
			}
			return
		}
		if err != nil {
			t.Fatal(err)
		}
		if got := words(t, t.TempDir(), line); !slices.Equal(got, []string{"tool", a, b}) {
			t.Fatalf("line %q: sh saw %q, want %q", line, got, []string{"tool", a, b})
		}
	})
}

// ---------------------------------------------------------------------------
// A model of how Windows reads a line.  cmd.exe first: every '"' toggles
// "quoted", and a metacharacter acts only when not quoted.
// ---------------------------------------------------------------------------
func cmdActsOn(line string) bool {
	quoted := false
	for _, r := range line {
		switch r {
		case '"':
			quoted = !quoted
		case '%', '!', '\r', '\n':
			return true // act even inside quotes
		case '&', '|', '<', '>', '^', '(', ')':
			if !quoted {
				return true
			}
		}
	}
	return false
}

// crtArgs then models the Microsoft C runtime: 2n backslashes before a quote
// give n backslashes and a delimiter; 2n+1 give n and a literal quote.
func crtArgs(line string) []string {
	var args []string
	var current strings.Builder
	quoted, started, slashes := false, false, 0
	flush := func() {
		current.WriteString(strings.Repeat(`\`, slashes))
		slashes = 0
	}
	for _, r := range line {
		switch {
		case r == '\\':
			slashes++
			started = true
		case r == '"':
			current.WriteString(strings.Repeat(`\`, slashes/2))
			if slashes%2 == 1 {
				current.WriteByte('"')
			} else {
				quoted = !quoted
			}
			slashes, started = 0, true
		case (r == ' ' || r == '\t') && !quoted:
			flush()
			if started {
				args = append(args, current.String())
				current.Reset()
				started = false
			}
		default:
			flush()
			current.WriteRune(r)
			started = true
		}
	}
	flush()
	if started {
		args = append(args, current.String())
	}
	return args
}

// TestWindowsNegativeControls shows the model rejects the two tempting
// shortcuts: escaping a quote with \" and not doubling trailing backslashes.
func TestWindowsNegativeControls(t *testing.T) {
	if !cmdActsOn(`tool "a\" & id"`) {
		t.Error(`model must see that \" exposes the & to cmd.exe`)
	}
	if got := crtArgs(`tool "dir\" "next"`); slices.Equal(got, []string{"tool", `dir\`, "next"}) {
		t.Errorf("model must see the swallowed quote, got %q", got)
	}
}

func FuzzCmdExeQuoting(f *testing.F) {
	for i, s := range hostile {
		f.Add(s, hostile[len(hostile)-1-i])
	}
	f.Add(`C:\dir\`, `a b\\`)
	f.Fuzz(func(t *testing.T, a, b string) {
		line, err := RenderCommand(command("tool", a, b), CmdExe)
		if err != nil {
			return // refusing is always safe; the table pins what is refused
		}
		if cmdActsOn(line) {
			t.Fatalf("cmd.exe would act on %q", line)
		}
		if got := crtArgs(line); !slices.Equal(got, []string{"tool", a, b}) {
			t.Fatalf("line %q: program sees %q, want %q", line, got, []string{"tool", a, b})
		}
	})
}
