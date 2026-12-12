package cigates

import "testing"

// The native macOS test lane is narrower than all Go changes: this package has
// temporary-path and architecture-selector controls whose behavior differs on
// Darwin, while unrelated Go packages retain the normal Linux-only matrix.
func TestGoCapabilityAnalyzerKeepsMacOSBuildLeg(t *testing.T) {
	reg := loadRealRegistry(t)
	const gate = "build-macos-os-suites"
	for _, tc := range []struct {
		name     string
		affected map[string]bool
		want     bool
	}{
		{name: "capability analyzer", affected: map[string]bool{"go/ca-capability-analyzer": true}, want: true},
		{name: "unrelated Go package", affected: map[string]bool{"go/neural-framework": true}, want: false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := mustEvaluate(t, reg, tc.affected, []string{}, false)[gate]; got != tc.want {
				t.Fatalf("%s = %v, want %v", gate, got, tc.want)
			}
		})
	}
}
