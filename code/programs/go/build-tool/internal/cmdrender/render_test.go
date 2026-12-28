package cmdrender

import (
	"errors"
	"strings"
	"testing"
)

// command builds the dict a BUILD rule would produce.
func command(program string, args ...string) map[string]interface{} {
	list := make([]interface{}, len(args))
	for i, a := range args {
		list[i] = a
	}
	return map[string]interface{}{"type": "cmd", "program": program, "args": list}
}

// TestRenderCommand_Table pins the exact text for each shell.
func TestRenderCommand_Table(t *testing.T) {
	cases := []struct {
		name    string
		args    []string
		posix   string
		windows string // "" means cmd.exe must refuse
	}{
		{"none", nil, `'tool'`, `tool`},
		{"plain", []string{"ci", "--quiet"}, `'tool' 'ci' '--quiet'`, `tool "ci" "--quiet"`},
		{"empty", []string{""}, `'tool' ''`, `tool ""`},
		{"spaces", []string{"a b\tc"}, "'tool' 'a b\tc'", "tool \"a b\tc\""},
		{"substitution", []string{"$(id)", "`id`"}, "'tool' '$(id)' '`id`'", "tool \"$(id)\" \"`id`\""},
		{"variable", []string{"$HOME", "${X}"}, `'tool' '$HOME' '${X}'`, `tool "$HOME" "${X}"`},
		{"globs", []string{"*.go", "?", "[a]", "~"}, `'tool' '*.go' '?' '[a]' '~'`, `tool "*.go" "?" "[a]" "~"`},
		{"separators", []string{"a;b|c&d<e>f^g()"}, `'tool' 'a;b|c&d<e>f^g()'`, `tool "a;b|c&d<e>f^g()"`},
		{"single quote", []string{"it's", "'"}, `'tool' 'it'\''s' ''\'''`, `tool "it's" "'"`},
		{"trailing backslash", []string{`C:\dir\`, `a\\`, `a\b`}, `'tool' 'C:\dir\' 'a\\' 'a\b'`, `tool "C:\dir\\" "a\\\\" "a\b"`},
		{"unicode", []string{"é ✓"}, `'tool' 'é ✓'`, `tool "é ✓"`},
		{"double quote", []string{`" & id & "`}, `'tool' '" & id & "'`, ""},
		{"percent", []string{"%PATH%"}, `'tool' '%PATH%'`, ""},
		{"bang", []string{"!PATH!"}, `'tool' '!PATH!'`, ""},
		{"newline", []string{"a\nid"}, "'tool' 'a\nid'", ""},
		{"carriage return", []string{"a\rid"}, "'tool' 'a\rid'", ""},
		{"ctrl-z", []string{"a\x1a"}, "'tool' 'a\x1a'", ""},
		{"delete", []string{"a\x7f"}, "'tool' 'a\x7f'", ""},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := RenderCommand(command("tool", tc.args...), POSIX)
			if err != nil || got != tc.posix {
				t.Errorf("POSIX = %q, %v; want %q", got, err, tc.posix)
			}
			got, err = RenderCommand(command("tool", tc.args...), CmdExe)
			switch {
			case tc.windows == "":
				if err == nil || got != "" {
					t.Errorf("CmdExe = %q, %v; want an error and no text", got, err)
				}
			case err != nil || got != tc.windows:
				t.Errorf("CmdExe = %q, %v; want %q", got, err, tc.windows)
			}
		})
	}
}

// TestRenderCommand_Invalid covers every way a command dict can be wrong.
// Each case starts from a valid dict and breaks one thing.
func TestRenderCommand_Invalid(t *testing.T) {
	cases := map[string]func(map[string]interface{}){
		"missing type":    func(d map[string]interface{}) { delete(d, "type") },
		"wrong type":      func(d map[string]interface{}) { d["type"] = "shell" },
		"unknown key":     func(d map[string]interface{}) { d["shell"] = true },
		"missing program": func(d map[string]interface{}) { delete(d, "program") },
		"numeric program": func(d map[string]interface{}) { d["program"] = 1 },
		"empty program":   func(d map[string]interface{}) { d["program"] = "" },
		"program path":    func(d map[string]interface{}) { d["program"] = "/bin/sh" },
		"program space":   func(d map[string]interface{}) { d["program"] = "a b" },
		"program inject":  func(d map[string]interface{}) { d["program"] = "a;id" },
		"program newline": func(d map[string]interface{}) { d["program"] = "a\n" },
		"missing args":    func(d map[string]interface{}) { delete(d, "args") },
		"nil args":        func(d map[string]interface{}) { d["args"] = nil },
		"string args":     func(d map[string]interface{}) { d["args"] = "-v" },
		"numeric arg":     func(d map[string]interface{}) { d["args"] = []interface{}{1} },
		"none arg":        func(d map[string]interface{}) { d["args"] = []interface{}{nil} },
		"NUL arg":         func(d map[string]interface{}) { d["args"] = []interface{}{"a\x00b"} },
		"invalid UTF-8":   func(d map[string]interface{}) { d["args"] = []interface{}{"a\xff"} },
	}
	for name, breakIt := range cases {
		for _, shell := range []Shell{POSIX, CmdExe} {
			dict := command("tool", "ok")
			breakIt(dict)
			if got, err := RenderCommand(dict, shell); err == nil {
				t.Errorf("%s (shell %d): rendered %q, want error", name, shell, got)
			}
		}
	}
}

func TestShellSelection(t *testing.T) {
	for goos, want := range map[string]Shell{"windows": CmdExe, "linux": POSIX, "darwin": POSIX, "freebsd": POSIX} {
		if got := ShellForOS(goos); got != want {
			t.Errorf("ShellForOS(%q) = %d, want %d", goos, got, want)
		}
	}
	if _, err := RenderCommand(command("tool"), Shell(0)); err == nil {
		t.Error("the zero Shell must be refused")
	}
}

func TestRenderCommands(t *testing.T) {
	// None entries are other platforms' commands; order is preserved.
	got, err := RenderCommands([]interface{}{command("go", "build"), nil, command("go", "test")}, POSIX)
	if err != nil || strings.Join(got, "|") != "'go' 'build'|'go' 'test'" {
		t.Fatalf("got %q, %v", got, err)
	}
	for name, value := range map[string]interface{}{"empty": []interface{}{}, "only None": []interface{}{nil, nil}} {
		if got, err := RenderCommands(value, POSIX); !errors.Is(err, ErrNoCommands) || got != nil {
			t.Errorf("%s: got %q, %v; want ErrNoCommands", name, got, err)
		}
	}
	for name, value := range map[string]interface{}{
		"None":         nil,
		"string":       "go build",
		"dict":         command("go"),
		"string entry": []interface{}{"go build"},
		"bad second":   []interface{}{command("go"), command("a b")},
	} {
		if got, err := RenderCommands(value, POSIX); err == nil || got != nil {
			t.Errorf("%s: got %q, %v; want an error and no partial result", name, got, err)
		}
	}
	// The error says which command and which argument.
	_, err = RenderCommands([]interface{}{command("a"), command("b", "ok", "%")}, CmdExe)
	if err == nil || !strings.Contains(err.Error(), "command[1]: args[1]") {
		t.Errorf("error %v should name command[1]: args[1]", err)
	}
}

// TestProgramNameMatchesInFull rejects names that a `^...$` test would let
// through in Python, Perl or Ruby.  cmd.exe gets the program bare, so the
// second one would run a second command.
func TestProgramNameMatchesInFull(t *testing.T) {
	for _, program := range []string{"npm\n", "npm\n& calc"} {
		for _, shell := range []Shell{POSIX, CmdExe} {
			got, err := RenderCommand(command(program, "ci"), shell)
			var failure *Error
			if got != "" || !errors.As(err, &failure) || failure.Problem != ProblemProgramName {
				t.Errorf("%q (shell %d): got %q, %v; want ProblemProgramName", program, shell, got, err)
			}
		}
	}
}

// TestErrorValues pins what callers may branch on, and that every Problem has
// a sentence.
func TestErrorValues(t *testing.T) {
	_, err := RenderCommands([]interface{}{command("a"), command("b", "ok", "%")}, CmdExe)
	var got *Error
	if !errors.As(err, &got) || *got != (Error{Problem: ProblemCmdUnsafe, Command: 1, Arg: 1, Token: `'%'`}) {
		t.Errorf("got %#v", err)
	}
	// With two unknown keys the smaller is named, whatever the map order.
	dict := command("a")
	dict["zz"], dict["bb"] = 1, 2
	if _, err := RenderCommand(dict, POSIX); err == nil || !strings.HasSuffix(err.Error(), `unknown key "bb"`) {
		t.Errorf("got %v", err)
	}
	if !MessagesComplete(English()) {
		t.Error("a Problem has no sentence")
	}
	if MessagesComplete(Messages{}) {
		t.Error("an empty catalog must be reported incomplete")
	}
}
