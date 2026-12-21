//go:build unix

package gitdiff

import (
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
	change := AnalyzeCIWorkflowChanges(h.dir, "base")
	if len(change.Toolchains) != len(ciWorkflowToolchainMarkers) {
		t.Fatalf("blocked ci.yml patch = %+v, want every toolchain", change)
	}
	if elapsed := time.Since(start); elapsed > 10*time.Second {
		t.Fatalf("took %v", elapsed)
	}
}
