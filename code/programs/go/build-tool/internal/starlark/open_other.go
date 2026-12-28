//go:build !unix

package starlark

// openNonBlocking is nothing here: there are no FIFOs in the filesystem.
const openNonBlocking = 0
