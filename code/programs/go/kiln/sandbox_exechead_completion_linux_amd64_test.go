//go:build linux && amd64

package main

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"testing"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/exechead"
)

// observeExecHeadLines tails only bytes appended to this run's sidecar. EOF on
// a growing regular file is temporary; the ticker schedules another read, never
// extends a process lifetime or retries a test. Partial lines are retained until
// their newline arrives. The normal final Decode remains the strict oracle.
func observeExecHeadLines(path string, visit func(exechead.Line) error, abort func()) (func() error, error) {
	if visit == nil {
		return func() error { return nil }, nil
	}
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	stop, done := make(chan struct{}), make(chan error, 1)
	go func() {
		defer f.Close()
		tick := time.NewTicker(time.Millisecond)
		defer tick.Stop()
		r := bufio.NewReader(f)
		var pending []byte
		fail := func(err error) { abort(); done <- err }
		for {
			part, err := r.ReadBytes('\n')
			pending = append(pending, part...)
			if len(pending) > exechead.MaxLineBytes+1 {
				fail(errors.New("oversize observer line"))
				return
			}
			if len(pending) > 0 && pending[len(pending)-1] == '\n' {
				var line exechead.Line
				if err := json.Unmarshal(pending, &line); err != nil {
					fail(err)
					return
				}
				pending = pending[:0]
				if line.Status != "" {
					if err := visit(line); err != nil {
						fail(err)
						return
					}
				}
			}
			if err != nil {
				if err != io.EOF {
					fail(err)
					return
				}
				select {
				case <-stop:
					done <- nil
					return
				case <-tick.C:
				}
			}
		}
	}()
	var once sync.Once
	var result error
	return func() error { once.Do(func() { close(stop); result = <-done }); return result }, nil
}

// completeExecHeadFixture has two independent observations: the emitted record
// and the live process's actual executable. Only their agreement releases b.
// The FIFO is in that process's private tmpfs, not a wider shared directory.
func completeExecHeadFixture(line exechead.Line, target, fifo string) error {
	if line.Path != target {
		return nil
	}
	if line.Status != exechead.StatusConfirmed || line.Tid != line.Tgid {
		return fmt.Errorf("b was not confirmed as its leader: %s", formatLine(line))
	}
	proc := "/proc/" + strconv.Itoa(line.Tgid)
	var st syscall.Stat_t
	if err := syscall.Stat(proc+"/exe", &st); err != nil {
		return err
	}
	if uint64(st.Dev) != line.Dev || st.Ino != line.Ino {
		return errors.New("live b identity differs from its record")
	}
	fd, err := syscall.Open(proc+"/root"+fifo, syscall.O_WRONLY|syscall.O_NONBLOCK|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return err
	}
	defer syscall.Close(fd)
	if err := syscall.Fstat(fd, &st); err != nil {
		return err
	}
	if st.Mode&syscall.S_IFMT != syscall.S_IFIFO {
		return errors.New("completion gate is not a FIFO")
	}
	n, err := syscall.Write(fd, []byte{'K'})
	if err == nil && n != 1 {
		err = io.ErrShortWrite
	}
	return err
}

// checkExecHeadCompletion pairs each round's independent report with its two
// records. Counts alone would miss duplicated groups or reordered a/b lines.
func checkExecHeadCompletion(as, bs []exechead.Line, ready, done []string, head []byte, rounds int) error {
	if len(as) != rounds || len(bs) != rounds || len(ready) != rounds || len(done) != rounds {
		return errors.New("completion counts differ")
	}
	seen := map[int]bool{}
	for i := 0; i < rounds; i++ {
		a, b := as[i], bs[i]
		if a.Status != exechead.StatusConfirmed || b.Status != exechead.StatusConfirmed || a.Tid != a.Tgid || b.Tid != b.Tgid || a.Tid != b.Tid || seen[a.Tgid] || a.Seq >= b.Seq {
			return fmt.Errorf("round %d: identity/count/order differs", i)
		}
		seen[a.Tgid] = true
		var round string
		var dev, ino uint64
		if n, err := fmt.Sscanf(ready[i], "%s dev=%d ino=%d", &round, &dev, &ino); err != nil || n != 3 || round != strconv.Itoa(i) || done[i] != round || dev != b.Dev || ino != b.Ino {
			return fmt.Errorf("round %d: independent completion identity differs", i)
		}
		if !bytes.Equal(b.Head, head) {
			return fmt.Errorf("round %d: b head differs", i)
		}
	}
	return nil
}

// The completion probe is tested outside namespaces too. Its own identity report
// and inherited pipe give this oracle evidence independent of supervisor status.
// Release is an event, not a sleep chosen to outlast the poller.
func TestExecHeadCompletionProbe(t *testing.T) {
	for _, release := range []string{"correct", "wrong", "eof", "missing-exec"} {
		t.Run(release, func(t *testing.T) {
			ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
			defer cancel()
			r, w, err := os.Pipe()
			if err != nil {
				t.Fatal(err)
			}
			defer r.Close()
			defer w.Close()
			argv := []string{execHeadProbeCommand, "await-completion", "3", "round"}
			if release == "missing-exec" {
				argv = append(argv, t.TempDir()+"/not-created")
			}
			cmd := exec.CommandContext(ctx, os.Args[0], argv...)
			cmd.Env = withCover(t, os.Environ())
			cmd.ExtraFiles = []*os.File{r}
			var childErr bytes.Buffer
			cmd.Stderr = &childErr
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
				waitErr := cmd.Wait()
				waited = true
				t.Fatalf("completion probe exited before ready: %q (%v; %v), stderr %q", ready, err, waitErr, childErr.String())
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
			// Seeing the leader blocked in read(fd=3) is a liveness barrier. A
			// probe that prints done and exits without waiting cannot pass merely
			// because the parent happened to write its token before that exit.
			if err := waitExecHeadCompletionRead(ctx, cmd.Process.Pid, 3); err != nil {
				t.Fatal(err)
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
			remaining, readErr := io.ReadAll(reader)
			if readErr != nil {
				t.Fatal(readErr)
			}
			err = cmd.Wait()
			waited = true
			if release == "correct" {
				if err != nil || line != "completion-done=round\n" {
					t.Fatalf("release: %q, %v", line, err)
				}
			} else if release == "missing-exec" {
				if err == nil || line != "completion-done=round\n" || string(remaining) != "completion-exec-errno=2\n" {
					t.Fatalf("post-release exec: %q %q, %v", line, remaining, err)
				}
			} else if err == nil || !strings.HasPrefix(line, "completion-error=") {
				t.Fatalf("invalid release succeeded: %q, %v", line, err)
			}
		})
	}
}

func waitExecHeadCompletionRead(ctx context.Context, pid, fd int) error {
	tick := time.NewTicker(time.Millisecond)
	defer tick.Stop()
	for {
		data, err := os.ReadFile(fmt.Sprintf("/proc/%d/syscall", pid))
		if err != nil {
			return fmt.Errorf("completion read barrier: %w", err)
		}
		fields := strings.Fields(string(data))
		if len(fields) > 1 && fields[0] == "0" {
			got, err := strconv.ParseUint(fields[1], 0, 64)
			if err == nil && got == uint64(fd) {
				return nil
			}
		}
		select {
		case <-ctx.Done():
			return fmt.Errorf("completion probe never waited on its gate: %w", ctx.Err())
		case <-tick.C:
		}
	}
}

func TestExecHeadCompletionOracleControls(t *testing.T) {
	for _, bad := range []string{"valid", "missing", "duplicate group", "different thread", "reversed", "wrong identity", "wrong head", "missing done", "wrong round", "mismatch"} {
		t.Run(bad, func(t *testing.T) {
			as := []exechead.Line{{Seq: 1, Tid: 11, Tgid: 11, Status: exechead.StatusConfirmed}, {Seq: 4, Tid: 12, Tgid: 12, Status: exechead.StatusConfirmed}}
			bs := []exechead.Line{{Seq: 2, Tid: 11, Tgid: 11, Status: exechead.StatusConfirmed, Dev: 8, Ino: 3, Head: []byte("ELF")}, {Seq: 5, Tid: 12, Tgid: 12, Status: exechead.StatusConfirmed, Dev: 8, Ino: 3, Head: []byte("ELF")}}
			ready, done := []string{"0 dev=8 ino=3", "1 dev=8 ino=3"}, []string{"0", "1"}
			switch bad {
			case "missing":
				bs = bs[:1]
			case "duplicate group":
				as[1].Tid, as[1].Tgid, bs[1].Tid, bs[1].Tgid = 11, 11, 11, 11
			case "different thread":
				bs[0].Tid++
			case "reversed":
				bs[0].Seq = 0
			case "wrong identity":
				bs[0].Ino++
			case "wrong head":
				bs[0].Head = []byte("other")
			case "missing done":
				done = done[:1]
			case "wrong round":
				done[0] = "1"
			case "mismatch":
				bs[0].Status = exechead.StatusMismatch
			}
			err := checkExecHeadCompletion(as, bs, ready, done, []byte("ELF"), 2)
			if (err == nil) != (bad == "valid") {
				t.Fatalf("%s: %v", bad, err)
			}
		})
	}
}

func TestExecHeadCompletionReleaseIdentityControl(t *testing.T) {
	line := exechead.Line{Tid: os.Getpid(), Tgid: os.Getpid(), Path: "b", Status: exechead.StatusConfirmed}
	// A live process is insufficient: the emitted record must identify its
	// actual executable. This wrong identity is refused before any FIFO open.
	if err := completeExecHeadFixture(line, "b", "/not-opened"); err == nil {
		t.Fatal("wrong live identity released")
	}
	line.Status = exechead.StatusMismatch
	if err := completeExecHeadFixture(line, "b", "/not-opened"); err == nil {
		t.Fatal("mismatch released")
	}
	if err := completeExecHeadFixture(line, "another-target", "/not-opened"); err != nil {
		t.Fatal(err)
	}
}

func TestExecHeadCompletionObserver(t *testing.T) {
	for _, malformed := range []bool{false, true} {
		t.Run(strconv.FormatBool(malformed), func(t *testing.T) {
			f, err := os.CreateTemp(t.TempDir(), "sidecar")
			if err != nil {
				t.Fatal(err)
			}
			defer f.Close()
			lines := make(chan exechead.Line, 1)
			aborted := make(chan struct{}, 1)
			stop, err := observeExecHeadLines(f.Name(), func(l exechead.Line) error { lines <- l; return nil }, func() { aborted <- struct{}{} })
			if err != nil {
				t.Fatal(err)
			}
			defer stop()
			if malformed {
				f.WriteString("{invalid}\n")
				select {
				case <-aborted:
				case <-time.After(5 * time.Second):
					t.Fatal("observer did not abort malformed input")
				}
				if err := stop(); err == nil {
					t.Fatal("malformed line accepted")
				}
				return
			}
			// Append in pieces, including a header and a split notification. There
			// is no assumption about which writes the reader sees together.
			for _, part := range []string{"{\"v\":1}\n", "{\"seq\":1,\"tid\":11,", "\"tgid\":11,\"path\":\"b\",\"status\":\"confirmed\"}\n"} {
				if _, err := f.WriteString(part); err != nil {
					t.Fatal(err)
				}
			}
			select {
			case line := <-lines:
				if line.Tgid != 11 || line.Path != "b" {
					t.Fatalf("%+v", line)
				}
			case <-time.After(5 * time.Second):
				t.Fatal("observer did not emit the complete line")
			}
			if err := stop(); err != nil {
				t.Fatal(err)
			}
		})
	}
}
