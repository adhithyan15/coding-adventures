package pilothost

import "os/exec"

const (
	nonBlocking = 0
	noFollow    = 0
)

// Not built: ending a command's whole process tree on Windows needs a Job
// Object.  Until then a process a command leaves behind keeps running.  The
// standard library kills the command itself on a timeout.
func ownGroup(*exec.Cmd)  {}
func killGroup(*exec.Cmd) {}
