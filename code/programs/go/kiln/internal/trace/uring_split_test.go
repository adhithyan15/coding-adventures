package trace

import (
	"strings"
	"testing"
)

// io_uring_setup's parameter block is in/out, so strace can split the line
// inside its braces.  The parser keeps refusing that shape; the recorder
// instead asks strace for a bare address (sandbox.StraceArgs), which splits
// between arguments and parses, still judged by the filter's EPERM.
func TestSplitIoUringSetup(t *testing.T) {
	parse := func(start, resume string) error {
		text := "100   execve(\"/bin/sh\", [\"sh\"], 0x1 /* 0 vars */) = 0\n" +
			"100   io_uring_setup(256, " + start + " <unfinished ...>\n" +
			"100   <... io_uring_setup resumed>" + resume + " = -1 EPERM (Operation not permitted)\n" +
			"100   +++ exited with 0 +++\n"
		_, err := Parse(strings.NewReader(text), "/w", Limits{})
		return err
	}
	if err := parse("{flags=0, sq_thread_idle=0", "})"); err == nil {
		t.Error("a split inside the parameter block parsed")
	}
	if err := parse("0x7ffd0000", ")"); err != nil {
		t.Errorf("a split with a bare address: %v", err)
	}
}
