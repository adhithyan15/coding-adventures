// fake_compiler_test.go — the test binary doubles as mosaic-compile.
//
// The compiler is already injected, as Server.compilerPath. Passing the path of
// this test binary gives the server a real subprocess to run on every
// platform, with no environment variable and nothing patched. TestMain tells
// the two roles apart by the first argument: `go test` passes only -test.*
// flags, and every compiler invocation starts with one of the three below.
//
// What the fake does is chosen by the text of the file it is given to compile.

package main

import (
	"encoding/json"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

func TestMain(m *testing.M) {
	if len(os.Args) > 1 && (os.Args[1] == "pkg" || os.Args[1] == "--backend" || os.Args[1] == "--interface") {
		os.Exit(fakeCompile(os.Args[1:], os.Stdout))
	}
	os.Exit(m.Run())
}

// fakeCompiler is the path to hand a Server.
func fakeCompiler(t *testing.T) string {
	t.Helper()
	path, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	return path
}

func argAfter(args []string, flag string) string {
	if i := slices.Index(args, flag); i >= 0 && i+1 < len(args) {
		return args[i+1]
	}
	return ""
}

// fakeCompile answers the three forms: a component compile, --describe and pkg.
//
// Directives, at the start of the input file:
//
//	fail        print a message and exit 1
//	silent      exit 1 and print nothing
//	no-output   succeed, but remove the output
//	<anything>  succeed
func fakeCompile(args []string, stdout io.Writer) int {
	input := argAfter(args, "--interface")
	if input == "" {
		input = args[len(args)-1]
	}
	if args[0] == "pkg" {
		input = filepath.Join(input, "fake-report")
	}
	data, _ := os.ReadFile(input)
	text := string(data)
	switch {
	case strings.HasPrefix(text, "fail"):
		fmt.Fprint(stdout, "boom <b>")
		return 1
	case strings.HasPrefix(text, "silent"):
		return 1
	}

	output := argAfter(args, "--output")
	switch {
	case slices.Contains(args, "--describe"):
		// The file's own text is the description.
		fmt.Fprint(stdout, text)
	case args[0] == "pkg":
		if text == "" {
			return 0 // succeeds and writes no report
		}
		dir := filepath.Join(output, argAfter(args, "--backend"))
		if os.MkdirAll(dir, 0o755) != nil || os.WriteFile(filepath.Join(dir, "mosaic-degradations.json"), data, 0o644) != nil {
			return 1
		}
	case strings.HasPrefix(text, "no-output"):
		if os.Remove(output) != nil {
			return 1
		}
	default:
		// What was asked for, so a test can see it arrived.
		var fixtures map[string]any
		if raw, err := os.ReadFile(argAfter(args, "--fixtures")); err == nil {
			_ = json.Unmarshal(raw, &fixtures)
		}
		body := fmt.Sprintf("</script>compiled %v", fixtures["label"])
		if argAfter(args, "--backend") == "paint" && !strings.HasPrefix(text, "not-png") {
			body = "\x89PNG\r\n\x1a\n" + body
		}
		if os.WriteFile(output, []byte(body), 0o644) != nil {
			return 1
		}
	}
	return 0
}
