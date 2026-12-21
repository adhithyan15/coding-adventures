//go:build linux && amd64

package main

import (
	"bufio"
	"context"
	"fmt"
	"os"
	"os/exec"
	"strings"
	"syscall"
	"testing"
	"time"
)

// The completion probe is tested outside namespaces too. Its own identity report
// and inherited pipe give this oracle evidence independent of supervisor status.
// Release is an event, not a sleep chosen to outlast the poller.
func TestExecHeadCompletionProbe(t *testing.T) {
	for _, release := range []string{"correct", "wrong", "eof"} {
		t.Run(release, func(t *testing.T) {
			ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
			defer cancel()
			r, w, err := os.Pipe()
			if err != nil {
				t.Fatal(err)
			}
			defer r.Close()
			defer w.Close()
			cmd := exec.CommandContext(ctx, os.Args[0], execHeadProbeCommand, "await-completion", "3", "round")
			cmd.Env = withCover(t, os.Environ())
			cmd.ExtraFiles = []*os.File{r}
			stdout, err := cmd.StdoutPipe()
			if err != nil {
				t.Fatal(err)
			}
			if err := cmd.Start(); err != nil {
				t.Fatal(err)
			}
			waited := false
			defer func() {
				if !waited {
					cmd.Process.Kill()
					cmd.Wait()
				}
			}()
			r.Close()
			reader := bufio.NewReader(stdout)
			ready, err := reader.ReadString('\n')
			if err != nil {
				t.Fatalf("completion probe exited before ready: %q (%v)", ready, err)
			}
			var token string
			var dev, ino uint64
			if n, err := fmt.Sscanf(ready, "completion-ready=%s dev=%d ino=%d", &token, &dev, &ino); err != nil || n != 3 || token != "round" {
				t.Fatalf("identity report %q: %v", ready, err)
			}
			var st syscall.Stat_t
			if err := syscall.Stat(fmt.Sprintf("/proc/%d/exe", cmd.Process.Pid), &st); err != nil || dev != uint64(st.Dev) || ino != st.Ino {
				t.Fatalf("ready probe identity differs from live executable: %q (%v)", ready, err)
			}
			if err := cmd.Process.Signal(syscall.Signal(0)); err != nil {
				t.Fatalf("probe is not alive before release: %v", err)
			}
			if release != "eof" {
				b := byte('K')
				if release == "wrong" {
					b = 'X'
				}
				if _, err := w.Write([]byte{b}); err != nil {
					t.Fatal(err)
				}
			}
			w.Close()
			line, _ := reader.ReadString('\n')
			err = cmd.Wait()
			waited = true
			if release == "correct" {
				if err != nil || line != "completion-done=round\n" {
					t.Fatalf("release: %q, %v", line, err)
				}
			} else if err == nil || !strings.HasPrefix(line, "completion-error=") {
				t.Fatalf("invalid release succeeded: %q, %v", line, err)
			}
		})
	}
}
