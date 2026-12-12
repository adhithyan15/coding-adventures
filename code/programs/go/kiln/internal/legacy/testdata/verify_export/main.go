package main

import (
	"fmt"
	"os"
	"path/filepath"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/legacy"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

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
		fmt.Fprintln(os.Stderr, "usage: verify_export <graph-json> <source-root>")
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
		"code/kiln/legacy/pinned.json":    `{"languages": []}`,
		"code/kiln/legacy/never.json":     `{"packages": []}`,
		"code/kiln/legacy/toolchains.json": `{"cc":{"always":true,"pins":{"cc":"image"},"probes":[["cc","--version"]],"roots":{"cc":["/nonexistent/ble-export-test-bin"]}},"sh":{"always":true,"pins":{"sh":"image"}}}`,
		"code/kiln/legacy/env.json":       `{"names": []}`,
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
		if record.Name == "rust/board-vm-bluetooth" {
			fmt.Println(record.Key)
			return
		}
	}
	fail(fmt.Errorf("strict graph parse or plan omitted BLE package"))
}

func fail(err error) {
	fmt.Fprintln(os.Stderr, err)
	os.Exit(1)
}
