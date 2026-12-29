//go:build !unix

package executor

// scriptOpenNonblock is zero where there is no O_NONBLOCK (Windows). A
// Windows path inside a package cannot name a FIFO, so the open cannot
// block on one there.
const scriptOpenNonblock = 0
