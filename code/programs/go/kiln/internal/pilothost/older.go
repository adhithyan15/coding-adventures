package pilothost

// Running the older build file's lines, for the gate's comparison (KILN22
// section 9).  These are the change's own commands, run as this user outside
// any isolation.  The variables through which a step talks to the CI service
// (its command files and tokens) are left out of their environment, which
// keeps them from being used by accident and not from a line that goes looking
// for them.  What holds is that the verdict is a value in the gate, decided
// before the first line runs, and the exit code with it.

import (
	"context"
	"errors"
	"io"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"time"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilotgate"
)

const (
	olderTail = 16 << 10
	// The most a report or coverage file may be.
	olderReport = 16 << 20
)

// Older runs BUILD lines in a checkout.
type Older struct {
	// Root is the head checkout.
	Root string
	// Timeout bounds each line.
	Timeout time.Duration
}

var _ pilotgate.Older = Older{}

// private reports a variable a BUILD line must not see: the CI service's
// command files and identity, anything that looks like a credential, and the
// option variable the gate sets itself.
func private(name string) bool {
	upper := strings.ToUpper(name)
	for _, prefix := range []string{"GITHUB_", "ACTIONS_", "RUNNER_", "INPUT_", "GIT_"} {
		if strings.HasPrefix(upper, prefix) {
			return true
		}
	}
	return strings.Contains(upper, "TOKEN") || strings.Contains(upper, "SECRET")
}

// scrubbed is the host environment less the private variables and less any the
// gate is about to set, plus those.
func scrubbed(host []string, set []kp.Env) []string {
	replaced := map[string]bool{}
	for _, e := range set {
		replaced[strings.ToUpper(e.Name)] = true
	}
	out := []string{}
	for _, entry := range host {
		name, _, _ := strings.Cut(entry, "=")
		if name != "" && !private(name) && !replaced[strings.ToUpper(name)] {
			out = append(out, entry)
		}
	}
	for _, e := range set {
		out = append(out, e.Name+"="+e.Value)
	}
	return out
}

// Run runs each line with the host's shell, as the build tool does, and stops
// at the first that fails.
func (o Older) Run(ctx context.Context, dir string, lines []string, env func(string, string) []kp.Env) (pilotgate.OlderOutcome, error) {
	var out pilotgate.OlderOutcome
	scratch, err := os.MkdirTemp("", "kiln-build-")
	if err != nil {
		return out, err
	}
	defer func() { _ = os.RemoveAll(scratch) }()
	report, coverage := filepath.Join(scratch, "report"), filepath.Join(scratch, "coverage")
	environment := scrubbed(os.Environ(), append(env(report, coverage), kp.Env{Name: "CI", Value: "true"}))
	timeout := o.Timeout
	if timeout <= 0 {
		timeout = 10 * time.Minute
	}
	out.Passed = true
	for _, line := range lines {
		ok, printed, err := runLine(ctx, filepath.Join(o.Root, filepath.FromSlash(dir)), line, environment, timeout)
		if err != nil {
			return out, err
		}
		if !ok {
			out.Passed, out.Tail = false, "$ "+line+"\n"+printed
			break
		}
	}
	if out.Report, err = readLeft(report); err != nil {
		return out, err
	}
	out.Coverage, err = readLeft(coverage)
	return out, err
}

func runLine(ctx context.Context, dir, line string, env []string, timeout time.Duration) (bool, string, error) {
	ctx, cancel := context.WithTimeout(ctx, timeout)
	defer cancel()
	cmd := exec.CommandContext(ctx, "sh", "-c", line)
	if runtime.GOOS == "windows" {
		cmd = exec.CommandContext(ctx, "cmd", "/C", line)
	}
	cmd.Dir, cmd.Env, cmd.WaitDelay = dir, env, 10*time.Second
	printed := &tail{limit: olderTail}
	cmd.Stdout, cmd.Stderr = printed, printed
	ownGroup(cmd)
	err := cmd.Run()
	killGroup(cmd)
	if ctx.Err() != nil {
		return false, string(printed.data), errors.New("a BUILD line did not finish in time: " + line)
	}
	var exit *exec.ExitError
	if err != nil && !errors.As(err, &exit) {
		return false, string(printed.data), err
	}
	return err == nil, string(printed.data), nil
}

// tail keeps the last limit bytes written to it.
type tail struct {
	limit int
	data  []byte
}

func (t *tail) Write(p []byte) (int, error) {
	t.data = append(t.data, p...)
	if len(t.data) > t.limit {
		t.data = append([]byte(nil), t.data[len(t.data)-t.limit:]...)
	}
	return len(p), nil
}

// readLeft reads a file a line left; absent is nil, and anything but a regular
// file of a sane size is an error.
func readLeft(name string) ([]byte, error) {
	info, err := os.Lstat(name)
	if errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	if !info.Mode().IsRegular() || info.Size() > olderReport {
		return nil, errors.New("the BUILD left something that is not a report file")
	}
	// A process a line left behind can swap the file between the two calls.
	// The flags keep a link from being followed and a pipe from blocking the
	// open, and the handle is looked at again.
	f, err := os.OpenFile(name, os.O_RDONLY|noFollow|nonBlocking, 0)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	if opened, err := f.Stat(); err != nil || !opened.Mode().IsRegular() {
		return nil, errors.New("the BUILD left something that is not a report file")
	}
	return io.ReadAll(io.LimitReader(f, olderReport))
}
