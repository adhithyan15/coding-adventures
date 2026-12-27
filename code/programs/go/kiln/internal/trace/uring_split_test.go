package trace

import (
	"errors"
	"strings"
	"testing"
)

// io_uring_setup's parameter block is in/out, so strace can split the line
// inside its braces.  The parser keeps refusing that shape; the recorder
// instead asks strace for a bare address (sandbox.StraceArgs), which splits
// between arguments and parses, still judged by the filter's EPERM: a ring the
// kernel actually created is refused in that shape too.
func TestSplitIoUringSetup(t *testing.T) {
	parse := func(start, resume, result string) error {
		text := "100   execve(\"/bin/sh\", [\"sh\"], 0x1 /* 0 vars */) = 0\n" +
			"100   io_uring_setup(256, " + start + " <unfinished ...>\n" +
			"100   <... io_uring_setup resumed>" + resume + " = " + result + "\n" +
			"100   +++ exited with 0 +++\n"
		_, err := Parse(strings.NewReader(text), "/w", Limits{})
		return err
	}
	const eperm = "-1 EPERM (Operation not permitted)"
	reason := func(err error) string {
		var te *Error
		if !errors.As(err, &te) {
			return ""
		}
		return te.Reason
	}
	if err := parse("{flags=0, sq_thread_idle=0", "})", eperm); reason(err) != "unparsable-line" {
		t.Errorf("a split inside the parameter block: %v, want unparsable-line", err)
	}
	if err := parse("0x7ffd0000", ")", eperm); err != nil {
		t.Errorf("a split with a bare address: %v", err)
	}
	if err := parse("0x7ffd0000", ")", "3<anon_inode:[io_uring]>"); reason(err) != "refused:io_uring_setup" {
		t.Errorf("a split call that succeeded: %v, want refused:io_uring_setup", err)
	}
}
