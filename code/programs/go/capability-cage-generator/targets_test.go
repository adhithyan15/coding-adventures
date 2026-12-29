package main

import (
	"encoding/json"
	"go/parser"
	"go/token"
	"os"
	"path/filepath"
	"strings"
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

// Device pairs and browser storage are recognised but have no generated
// interface, so generation fails closed; a bad target fails validation first.
func TestGenerationRefusesDevicesAndWebStorage(t *testing.T) {
	generate := func(category, action, target string) error {
		source, err := generateSource("required_capabilities.json", &manifestJSON{
			Version: 1,
			Package: "go/x",
			Capabilities: []capabilityJSON{{
				Category: category, Action: action, Target: target,
				Justification: "Long enough justification.",
			}},
		})
		if err != nil && source != "" {
			t.Errorf("%s:%s: partial output alongside an error", category, action)
		}
		return err
	}
	fixture := loadTargetFixture(t)
	for _, row := range fixture.Valid {
		if !isDeviceCategory(row[0]) && !strings.HasPrefix(row[2], webStoragePrefix) {
			continue
		}
		err := generate(row[0], row[1], row[2])
		if err == nil {
			t.Errorf("%v: generation must fail closed", row)
		} else if !strings.Contains(err.Error(), "unsupported") && !strings.Contains(err.Error(), "browser storage") {
			t.Errorf("%v: unclear error %v", row, err)
		}
	}
	if err := generate("hid", "connect", "1050:*"); err == nil || !strings.Contains(err.Error(), "invalid") {
		t.Errorf("bad target: got %v", err)
	}
}

func TestWildcardFileMethodsRefuseWebStorage(t *testing.T) {
	var capabilities []capabilityJSON
	for _, action := range []string{"read", "write", "create", "delete", "list"} {
		capabilities = append(capabilities, capabilityJSON{
			Category: "fs", Action: action, Target: "*", Justification: "Long enough justification.",
		})
	}
	source, err := generateSource("required_capabilities.json", &manifestJSON{Version: 1, Package: "go/x", Capabilities: capabilities})
	if err != nil {
		t.Fatal(err)
	}
	if got := strings.Count(source, `path[:12] == "web-storage:"`); got != 5 {
		t.Errorf("web-storage guards = %d, want 5", got)
	}
	if _, err := parser.ParseFile(token.NewFileSet(), "gen.go", source, 0); err != nil {
		t.Errorf("generated source does not parse: %v", err)
	}
}
