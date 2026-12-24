package main

import (
	"errors"
	"os"
	"path/filepath"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/legacy"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

// The program's messages, kept in one place (KILN18 §3.5.1). They stay in
// this file rather than a messages.go because the build tool's
// board_vm_bluetooth_inputs_test.go runs this program as
// `go run .../verify_export/main.go`, which compiles that one file only.
//
// fmt is not used: KILN18 §3.5.1 bans it from Kiln. Output is written with
// plain string concatenation, so these bytes are exactly what the caller
// sees:
//
//	stdout: the package key, then "\n"     (exit 0)
//	stderr: msgUsage, then "\n"            (exit 2, wrong argument count)
//	stderr: the error's text, then "\n"    (exit 1, anything else)
const (
	msgUsage   = "usage: verify_export <graph-json> <source-root>"
	msgOmitted = "strict graph parse or plan omitted BLE package"
	newline    = "\n"
)

// The package whose key this check prints.
const blePackage = "rust/board-vm-bluetooth"

type testImage string

func (image testImage) ImageID() string { return string(image) }

func writeFixtureFile(root, relative, contents string) error {
	path := filepath.Join(root, filepath.FromSlash(relative))
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	return os.WriteFile(path, []byte(contents), 0o644)
}

func main() {
	if len(os.Args) != 3 {
		_, _ = os.Stderr.WriteString(msgUsage + newline)
		os.Exit(2)
	}
	graphBytes, err := os.ReadFile(os.Args[1])
	if err != nil {
		fail(err)
	}
	graph, err := legacy.ParseGraph(graphBytes)
	if err != nil {
		fail(err)
	}
	root := os.Args[2]
	for path, body := range map[string]string{
		"code/kiln/legacy/pinned.json":     `{"languages": []}`,
		"code/kiln/legacy/never.json":      `{"packages": []}`,
		"code/kiln/legacy/toolchains.json": `{"cc":{"always":true,"pins":{"cc":"image"},"probes":[["cc","--version"]],"roots":{"cc":["/nonexistent/ble-export-test-bin"]}},"sh":{"always":true,"pins":{"sh":"image"}}}`,
		"code/kiln/legacy/env.json":        `{"names": []}`,
		"code/kiln/legacy/host-roots.json": `{"roots":[{"path":"/usr","kind":"image"}],"ephemeral":["/dev/null"],"absent-ok":[]}`,
		legacy.BoundaryPath:                `{"schema_version":1,"language_source_input_registry_sha256":"00","boundaries":[]}`,
		legacy.BuildToolPath + "/go.mod":   "module example.invalid/build-tool\n\ngo 1.26\n",
		legacy.BuildToolPath + "/main.go":  "package main\n",
		"go.work":                          "go 1.26\n",
	} {
		if err := writeFixtureFile(root, path, body); err != nil {
			fail(err)
		}
	}
	plan, err := legacy.BuildPlan(graph, legacy.Options{
		Source: source.NewFolder(root), Host: testImage("test/ble-export"),
		OS: "linux", Arch: "x64", Environ: []string{},
	})
	if err != nil {
		fail(err)
	}
	for _, record := range plan.Packages {
		if record.Name == blePackage {
			// The caller reads the key from stdout, so a failed write
			// must not look like success.
			if _, err := os.Stdout.WriteString(record.Key + newline); err != nil {
				fail(err)
			}
			return
		}
	}
	fail(errors.New(msgOmitted))
}

// fail reports err on stderr and exits 1. A failed write to stderr is
// ignored: there is nowhere left to report it, and the exit status
// already says the check failed.
func fail(err error) {
	_, _ = os.Stderr.WriteString(err.Error() + newline)
	os.Exit(1)
}
