//go:build !linux

package main

// limitChildMemory does nothing here: Windows has no rlimit and macOS does not
// enforce RLIMIT_AS. The child's deadline still applies.
func limitChildMemory(string) error { return nil }
