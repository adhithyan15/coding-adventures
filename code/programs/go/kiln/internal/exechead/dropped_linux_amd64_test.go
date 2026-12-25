//go:build linux && amd64

package exechead

import (
	"os"
	"testing"
)

// A notification that stops being valid while its thread group is being set up
// gets no line, so it must be counted in Dropped: Notified, Lines and Dropped
// are how a caller sees that no record was lost.  With no listener every
// notification reads as no longer valid, which reaches both ways out of
// groupFor: with a pidfd (this process) and without one (no such process).
func TestGroupForCountsAVanishedNotification(t *testing.T) {
	for _, c := range []struct {
		name string
		tgid int
	}{{"with a pidfd", os.Getpid()}, {"without a pidfd", 1 << 30}} {
		s := &Supervisor{tm: Timing{}.withDefaults(), groups: map[int]*group{}}
		s.lfd.Store(-1)
		if g, ok := s.groupFor(c.tgid, 1, false, c.tgid); ok || g != nil {
			t.Errorf("%s: a group for a notification that is not valid", c.name)
		}
		if n := s.dropped.Load(); n != 1 {
			t.Errorf("%s: dropped = %d, want 1", c.name, n)
		}
	}
}
