//go:build !windows

package typeexports

import "syscall"

func setTestUmask022() func() {
	old := syscall.Umask(0o022)
	return func() { syscall.Umask(old) }
}
