//go:build !unix

package buildfile

// openNonBlocking is nothing here: there are no FIFOs in the filesystem.
const openNonBlocking = 0
