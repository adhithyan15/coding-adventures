package main

import (
	"encoding/json"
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

func TestBothLoadersRejectBadTargetsAndKeepWebStorageNarrow(t *testing.T) {
	manifest := func(capabilities string) []byte {
		return []byte(`{"version":1,"package":"go/x","justification":"Long enough justification.","capabilities":[` + capabilities + `]}`)
	}
	row := func(category, action, target string) string {
		encoded, err := json.Marshal(map[string]string{
			"category": category, "action": action, "target": target,
			"justification": "Long enough justification.",
		})
		if err != nil {
			t.Fatal(err)
		}
		return string(encoded)
	}
	load := func(data []byte) (lenient, strict *ManifestData, lenientErr, strictErr error) {
		dir := filepath.Join(t.TempDir(), "x")
		if err := os.MkdirAll(dir, 0o700); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(dir, "required_capabilities.json"), data, 0o600); err != nil {
			t.Fatal(err)
		}
		lenient, lenientErr = LoadManifestData(dir)
		strict, strictErr = decodeStrictScopeManifest(data, true, "go/x", false)
		return
	}

	for _, bad := range loadTargetFixture(t).Invalid {
		if bad[2] == "" {
			continue
		}
		// A good row first: the whole manifest must go, not just the bad row.
		_, _, lenientErr, strictErr := load(manifest(row("fs", "read", "a.txt") + "," + row(bad[0], bad[1], bad[2])))
		if lenientErr == nil || strictErr == nil {
			t.Errorf("%v accepted: lenient=%v strict=%v", bad, lenientErr, strictErr)
		}
	}

	lenient, strict, lenientErr, strictErr := load(manifest(row("fs", "read", "web-storage:progress") + "," + row("audio", "write", "default")))
	if lenientErr != nil || strictErr != nil {
		t.Fatalf("valid manifest rejected: %v / %v", lenientErr, strictErr)
	}
	for name, data := range map[string]*ManifestData{"lenient": lenient, "strict": strict} {
		if data.Declared["fs:read:*"] {
			t.Errorf("%s: a web-storage declaration must not cover filesystem reads", name)
		}
		if !data.Declared["fs:read:web-storage:progress"] || !data.Declared["audio:write:default"] {
			t.Errorf("%s: exact declarations missing: %v", name, data.Declared)
		}
	}
}
