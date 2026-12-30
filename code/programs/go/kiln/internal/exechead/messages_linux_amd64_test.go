package exechead

import (
	"fmt"
	"testing"
)

// TestNotifSizesText: the real notifSizes renders as %+v did.
func TestNotifSizesText(t *testing.T) {
	for _, z := range []notifSizes{{}, {notif: 80, resp: 24, data: 64}, {notif: 65535, resp: 1}} {
		if got, want := z.text(), fmt.Sprintf("%+v", z); got != want {
			t.Errorf("got %q, want %q", got, want)
		}
	}
}
