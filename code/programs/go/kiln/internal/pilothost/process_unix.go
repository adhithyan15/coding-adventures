//go:build !windows

package pilothost

import (
	"os/exec"
	"syscall"
)

// Opening must not wait on a pipe, nor follow a link that replaced a file.
const (
	nonBlocking = syscall.O_NONBLOCK
	noFollow    = syscall.O_NOFOLLOW
)

// ownGroup starts the command as the leader of a new process group, and kills
// the group on a timeout.  A process that makes a session of its own leaves
// the group; only a sandbox stops that.
func ownGroup(cmd *exec.Cmd) {
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	cmd.Cancel = func() error { return syscall.Kill(-cmd.Process.Pid, syscall.SIGKILL) }
}

// killGroup ends what is left of the group.  No group left is no error.
func killGroup(cmd *exec.Cmd) {
	if cmd.Process != nil {
		_ = syscall.Kill(-cmd.Process.Pid, syscall.SIGKILL)
	}
}
