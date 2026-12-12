package cigates

import "testing"

// The Windows Go suite is package-specific: the capability analyzer owns a
// Windows path-ordering regression, while unrelated Go packages keep the
// existing matrix.
func TestGoCapabilityAnalyzerKeepsWindowsBuildLeg(t *testing.T) {
	reg := loadRealRegistry(t)
	const gate = "build-windows-os-suites"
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
