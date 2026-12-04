//go:build windows

package typeexports

import (
	"os"
	"path/filepath"
	"testing"
	"unsafe"
)

func TestWindowsPrivateParentReadsInheritedACL(t *testing.T) {
	parent, err := os.MkdirTemp("", "go-type-export-parent-")
	if err != nil {
		t.Fatal(err)
	}
	defer os.RemoveAll(parent)
	if !windowsPrivateParent(filepath.Clean(parent)) {
		t.Fatal("fresh per-user temporary directory ACL was not accepted")
	}
}

func TestAceContainsSIDUsesCompleteBoundedSIDLength(t *testing.T) {
	tests := []struct {
		name          string
		aceSize       uint16
		subAuthorityN uint8
		want          bool
	}{
		{name: "zero subauthorities exact fit", aceSize: 16, subAuthorityN: 0, want: true},
		{name: "zero subauthorities one byte short", aceSize: 15, subAuthorityN: 0, want: false},
		{name: "one subauthority exact fit", aceSize: 20, subAuthorityN: 1, want: true},
		{name: "one subauthority one byte short", aceSize: 19, subAuthorityN: 1, want: false},
		{name: "maximum subauthority count exact fit", aceSize: 1036, subAuthorityN: 255, want: true},
		{name: "maximum subauthority count one byte short", aceSize: 1035, subAuthorityN: 255, want: false},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			var sidStorage [1028]byte
			sidStorage[1] = test.subAuthorityN
			if got := aceContainsSID(test.aceSize, unsafe.Pointer(&sidStorage[0])); got != test.want {
				t.Fatalf("aceContainsSID(%d, count=%d) = %t, want %t", test.aceSize, test.subAuthorityN, got, test.want)
			}
		})
	}
}

func TestAceContainsSIDRejectsShortACEBeforeReadingSID(t *testing.T) {
	if aceContainsSID(15, nil) {
		t.Fatal("15-byte ACE unexpectedly accepted with no readable SID")
	}
}
