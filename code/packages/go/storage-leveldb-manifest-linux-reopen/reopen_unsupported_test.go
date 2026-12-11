//go:build !linux

package storageleveldbmanifestlinuxreopen

import (
	"errors"
	"io/fs"
	"reflect"
	"testing"

	storageleveldbretaineddirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory"
)

func TestOpenUnsupportedDirectoryFailsBeforeEffects(t *testing.T) {
	opened, receipt, err := Open(&storageleveldbretaineddirectory.Directory{}, "cmp", standardLimits())
	if !errors.Is(err, storageleveldbretaineddirectory.ErrUnsupported) || !reflect.DeepEqual(opened, Opened{}) || receipt != noEffects() {
		t.Fatalf("unsupported Open=(%#v,%+v,%v)", opened, receipt, err)
	}
	var nilDirectory *storageleveldbretaineddirectory.Directory
	if _, _, err := Open(nilDirectory, "cmp", standardLimits()); !errors.Is(err, storageleveldbretaineddirectory.ErrUnsupported) && !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("nil unsupported directory error=%v", err)
	}
}
