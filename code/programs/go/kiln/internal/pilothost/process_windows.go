package pilothost

import "os/exec"

// The standard library has no open flag here for either, so both are nothing:
// between readLeft's two looks at a file, a process that outlived its BUILD
// line can still swap it for a link, and the open follows it (KILN22 section
// 9.1, known gap; #22955).
const (
	nonBlocking = 0
	noFollow    = 0
)

// Not built: ending a command's whole process tree on Windows needs a Job
// Object.  Until then a process a command leaves behind keeps running.  The
// standard library kills the command itself on a timeout.
func ownGroup(*exec.Cmd)  {}
func killGroup(*exec.Cmd) {}
