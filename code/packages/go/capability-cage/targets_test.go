package capabilitycage

import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"testing"
)

type targetFixture struct {
	Valid   [][3]string `json:"valid"`
	Invalid [][3]string `json:"invalid"`
	Match   [][5]any    `json:"match"`
}

func loadTargetFixture(t *testing.T) targetFixture {
	t.Helper()
	data, err := os.ReadFile(filepath.Join("..", "..", "..", "specs", "fixtures", "capability-security-v1", "targets.json"))
	if err != nil {
		t.Fatalf("read shared target fixture: %v", err)
	}
	var fixture targetFixture
	if err := json.Unmarshal(data, &fixture); err != nil {
		t.Fatalf("parse shared target fixture: %v", err)
	}
	if len(fixture.Valid) < 40 || len(fixture.Invalid) < 100 {
		t.Fatalf("shared target fixture looks truncated")
	}
	return fixture
}

func TestTargetGrammarMatchesSharedFixture(t *testing.T) {
	fixture := loadTargetFixture(t)
	for _, row := range fixture.Valid {
		if !validTarget(row[0], row[1], row[2]) {
			t.Errorf("%s:%s:%q must be valid", row[0], row[1], row[2])
		}
	}
	for _, row := range fixture.Invalid {
		if validTarget(row[0], row[1], row[2]) {
			t.Errorf("%s:%s:%q must be rejected", row[0], row[1], row[2])
		}
	}
	// Named by Spec 13 S2 so that a fixture edit cannot drop them.
	for _, row := range [][3]string{
		{"hid", "connect", "1050:*"},
		{"bluetooth", "connect", "service:*"},
		{"audio", "write", "studio*"},
		{"serial", "write", "/dev/*"},
		{"serial", "write", "/dev/tty*"},
		{"serial", "read", "*"},
		{"serial", "read", "/dev/../x"},
		{"serial", "read", `\\.\COM3`},
		{"clipboard", "read", "*"},
		{"fs", "read", "web-storage:*"},
		{"fs", "delete", "web-storage:x"},
	} {
		if validTarget(row[0], row[1], row[2]) {
			t.Errorf("%s:%s:%q must be rejected", row[0], row[1], row[2])
		}
	}
}

func TestCapabilityMatchingFollowsSharedFixture(t *testing.T) {
	for _, row := range loadTargetFixture(t).Match {
		category, action := row[0].(string), row[1].(string)
		held, requested, want := row[2].(string), row[3].(string), row[4].(bool)
		if got := matchCapabilityTarget(category, action, held, requested); got != want {
			t.Errorf("%s:%s held %q requested %q = %v, want %v", category, action, held, requested, got, want)
		}
	}
	if matchTarget("*", "web-storage:x") {
		t.Error(`"*" must not cover browser storage`)
	}
}

func TestNewManifestRejectsBadDeviceTarget(t *testing.T) {
	defer func() {
		if recover() == nil {
			t.Fatal("expected a bad device target to panic")
		}
	}()
	_ = NewManifest([]Capability{{Category: CategoryHID, Action: ActionConnect, Target: "1050:*"}})
}

func TestDeviceManifestChecks(t *testing.T) {
	m := NewManifest([]Capability{
		{Category: CategoryClipboard, Action: ActionWrite, Target: "default"},
		{Category: CategoryHID, Action: ActionConnect, Target: "1050:0407"},
	})
	if err := m.Check(CategoryClipboard, ActionWrite, "default"); err != nil {
		t.Errorf("declared write denied: %v", err)
	}
	// No action implies another.
	if m.Has(CategoryClipboard, ActionRead, "default") || m.Has(CategoryHID, ActionList, "1050:0407") {
		t.Error("one action must not imply another")
	}
	if m.Has(CategoryHID, ActionConnect, "1050:0408") {
		t.Error("another product must not be covered")
	}
}

// Path providers refuse browser storage even when the manifest grants it.
func TestPathProvidersRefuseWebStorage(t *testing.T) {
	m := NewManifest([]Capability{
		{Category: CategoryFS, Action: ActionRead, Target: "web-storage:x"},
		{Category: CategoryFS, Action: ActionWrite, Target: "web-storage:x"},
		{Category: CategoryFS, Action: ActionList, Target: "*"},
		{Category: CategoryFS, Action: ActionCreate, Target: "*"},
		{Category: CategoryFS, Action: ActionDelete, Target: "*"},
	})
	_, readErr := ReadFile(m, "web-storage:x")
	_, listErr := ListDir(m, "web-storage:x")
	for name, err := range map[string]error{
		"read":   readErr,
		"write":  WriteFile(m, "web-storage:x", nil, 0o600),
		"create": CreateFile(m, "web-storage:x"),
		"delete": DeleteFile(m, "web-storage:x"),
		"list":   listErr,
	} {
		var violation *CapabilityViolationError
		if !errors.As(err, &violation) {
			t.Errorf("%s: want a capability violation, got %v", name, err)
		}
	}
}
