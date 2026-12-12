//go:build windows

package typeexports

import (
	"os"
	"path/filepath"
	"testing"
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
			reads := 0
			got := aceContainsSID(test.aceSize, func() uint8 {
				reads++
				return test.subAuthorityN
			})
			if got != test.want {
				t.Fatalf("aceContainsSID(%d, count=%d) = %t, want %t", test.aceSize, test.subAuthorityN, got, test.want)
			}
			wantReads := 1
			if test.aceSize < 16 {
				wantReads = 0
			}
			if reads != wantReads {
				t.Fatalf("aceContainsSID(%d, count=%d) read count %d times, want %d", test.aceSize, test.subAuthorityN, reads, wantReads)
			}
		})
	}
}

func TestAceContainsSIDRejectsShortACEBeforeReadingSID(t *testing.T) {
	reads := 0
	if aceContainsSID(15, func() uint8 {
		reads++
		return 0
	}) {
		t.Fatal("15-byte ACE unexpectedly accepted with no readable SID")
	}
	if reads != 0 {
		t.Fatalf("15-byte ACE read SID count %d times, want zero", reads)
	}
}
