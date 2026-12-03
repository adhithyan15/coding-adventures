//go:build !windows

package typeexports

func windowsPrivateParent(string) bool { return false }
