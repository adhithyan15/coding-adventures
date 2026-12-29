package main

// The BUILD validator and the run must classify a BUILD_windows alike: a file
// the validator skips as Starlark but a Windows run treats as shell is checked
// by neither (#24238).

import (
	"path/filepath"
	"strings"
	"testing"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/validator"
)

func TestValidatorAndWindowsRunClassifyTheSameBytes(t *testing.T) {
	const bom, nbsp = "\xEF\xBB\xBF", "\u00a0"
	// An unclosed quote and a /dev/null: one for each Windows line rule.
	const lf = "load(\"r.star\", \"go_library\")\necho \"unclosed\necho x >/dev/null\n"
	crlf := strings.ReplaceAll(lf, "\n", "\r\n")
	for name, c := range map[string]struct {
		content  string
		starlark bool
	}{
		"single BOM":   {bom + lf, true},
		"double BOM":   {bom + bom + lf, false},
		"CRLF":         {crlf, true},
		"BOM and CRLF": {bom + crlf, true},
		"leading NBSP": {nbsp + lf, true},
	} {
		t.Run(name, func(t *testing.T) {
			root := windowsValidatorRepo(t, c.content)
			ran := windowsView(t, root)
			if ran.IsStarlark != c.starlark {
				t.Errorf("Windows run: Starlark=%v, want %v", ran.IsStarlark, c.starlark)
			}

			packages, err := discovery.DiscoverPackages(filepath.Join(root, "code"))
			if err != nil {
				t.Fatal(err)
			}
			graph := directedgraph.New()
			for _, pkg := range packages {
				graph.AddNode(pkg.Name)
			}
			message := ""
			if err := validator.ValidateBuildFiles(packages, graph); err != nil {
				message = err.Error()
			}
			for _, finding := range []string{"unclosed", validator.WindowsPOSIXSyntaxRule} {
				if checked := strings.Contains(message, finding); checked == ran.IsStarlark {
					t.Errorf("%s: validator checked=%v but the run's Starlark=%v\n%s", finding, checked, ran.IsStarlark, message)
				}
			}
		})
	}
}
