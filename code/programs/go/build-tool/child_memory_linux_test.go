package main

import (
	"strconv"
	"syscall"
)

// limitChildMemory caps this process's address space at limit bytes. It is
// called only in a test's child process; "" means no cap was asked for.
func limitChildMemory(limit string) error {
	if limit == "" {
		return nil
	}
	bytes, err := strconv.ParseUint(limit, 10, 64)
	if err != nil {
		return err
	}
	return syscall.Setrlimit(syscall.RLIMIT_AS, &syscall.Rlimit{Cur: bytes, Max: bytes})
}
