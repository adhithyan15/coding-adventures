package cmdrender

import (
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"syscall"
	"testing"
)

const echoArgsVariable = "CMDRENDER_TEST_ECHO_ARGS"

// TestMain lets this test binary double as the program under test: started
// with the variable set, it prints its arguments and exits.
func TestMain(m *testing.M) {
	if os.Getenv(echoArgsVariable) == "1" {
		for _, a := range os.Args[1:] {
			fmt.Printf("%s\x00", a)
		}
		os.Exit(0)
	}
	os.Exit(m.Run())
}

// TestCmdExeRoundTrip checks the model in shell_test.go against the real
// cmd.exe, launching it the way the executor does (raw command line).
func TestCmdExeRoundTrip(t *testing.T) {
	self, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	args := []string{"", "two words", "it's", "$(id)", "`id`", "a&b|c<d>e^f(g)", "*.go", ";", `C:\dir\`, `a\\`, "é ✓", "\t"}
	line, err := RenderCommand(command(filepath.Base(self), args...), CmdExe)
	if err != nil {
		t.Fatal(err)
	}
	cmd := exec.Command("cmd", "/C", line)
	cmd.SysProcAttr = &syscall.SysProcAttr{CmdLine: "/C " + line}
	cmd.Dir = filepath.Dir(self)
	cmd.Env = append(os.Environ(), echoArgsVariable+"=1")
	out, err := cmd.Output()
	if err != nil {
		t.Fatalf("cmd /C %q: %v", line, err)
	}
	got := strings.Split(strings.TrimSuffix(string(out), "\x00"), "\x00")
	if !slices.Equal(got, args) {
		t.Fatalf("program saw %q, want %q", got, args)
	}
}
