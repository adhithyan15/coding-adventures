//go:build unix

package executor

import "syscall"

// scriptOpenNonblock makes opening a FIFO return at once instead of
// waiting for a writer. It has no effect on reading a regular file. See
// readPackageScript.
const scriptOpenNonblock = syscall.O_NONBLOCK
