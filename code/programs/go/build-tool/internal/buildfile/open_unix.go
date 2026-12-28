//go:build unix

package buildfile

import "syscall"

// openNonBlocking makes opening a FIFO return at once, should one replace the
// file between the check and the open.
const openNonBlocking = syscall.O_NONBLOCK
