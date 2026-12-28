//go:build unix

package gitdiff

import (
	"context"
	"errors"
	"path/filepath"
	"syscall"
	"testing"
	"time"
)

// TestBlockingConfigIncludeTimesOut: a configuration include pointed at a
// FIFO blocks git forever; the patch diff gives up and selects every
// toolchain.
func TestBlockingConfigIncludeTimesOut(t *testing.T) {
	h := ciEditRepo(t)
	fifo := filepath.Join(filepath.Dir(h.dir), "include.fifo")
	if err := syscall.Mkfifo(fifo, 0o600); err != nil {
		t.Skipf("mkfifo: %v", err)
	}
	h.git("config", "include.path", fifo)
	saved := fileDiffTimeout
	fileDiffTimeout = time.Second
	defer func() { fileDiffTimeout = saved }()
	start := time.Now()
	change := AnalyzeCIWorkflowChanges(hostGit(t, h.dir), h.dir, "base")
	if len(change.Toolchains) != len(ciWorkflowToolchainMarkers) {
		t.Fatalf("blocked ci.yml patch = %+v, want every toolchain", change)
	}
	if elapsed := time.Since(start); elapsed > 10*time.Second {
		t.Fatalf("took %v", elapsed)
	}
}

// TestBlockingConfigIncludeCannotHangChangeDetection: the same FIFO include
// against change detection itself. The caller's deadline reaches the git
// process through the port, the adapter and the build tool's Runner, so
// detection gives up with no answer (and the run builds more) instead of
// waiting forever. The negative control is that git really does block:
// without the deadline nothing would return.
func TestBlockingConfigIncludeCannotHangChangeDetection(t *testing.T) {
	h := ciEditRepo(t)
	fifo := filepath.Join(filepath.Dir(h.dir), "include.fifo")
	if err := syscall.Mkfifo(fifo, 0o600); err != nil {
		t.Skipf("mkfifo: %v", err)
	}
	h.git("config", "include.path", fifo)
	ctx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()
	start := time.Now()
	files, statuses, err := GetChangedFilesWithStatus(ctx, gitSource(t, h.dir), h.dir, "base")
	if files != nil || statuses != nil || !errors.Is(err, context.DeadlineExceeded) {
		t.Fatalf("blocked detection = %v %v %v, want no answer and the deadline", files, statuses, err)
	}
	if elapsed := time.Since(start); elapsed < 900*time.Millisecond || elapsed > 10*time.Second {
		t.Fatalf("took %v: git did not block (no negative control) or the deadline did not stop it", elapsed)
	}
}
