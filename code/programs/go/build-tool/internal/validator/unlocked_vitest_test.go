package validator

import (
	"strings"
	"testing"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
)

func TestUnlockedVitestPattern(t *testing.T) {
	cases := []struct {
		line string
		want bool
	}{
		{"npx vitest run --coverage", true},
		{"npx vitest", true},
		{"npx --no-install vitest run", true},
		{"npx --yes vitest@3.2.0 run", true},
		{"npm ci --quiet && npx vitest run", true},
		{`cd ..\web && npx vitest run`, true},
		{"(cd ../x && npx vitest)", true},
		{`bash -c "npx vitest run"`, true},
		{"NPX.CMD vitest run", true},
		{"npm exec --offline -- vitest run --coverage", true},
		{"npm exec vitest run", true},
		{"npm x -- vitest", true},
		{"node node_modules/vitest/vitest.mjs run --coverage", false},
		{"npx tsc --noEmit", false},
		{"npx vitest-preview", false},
		{"pnpm exec vitest run", false},
		{"npm test", false},
		{"npm ci && echo vitest", false},
	}
	for _, c := range cases {
		if got := unlockedVitest.MatchString(c.line); got != c.want {
			t.Errorf("unlockedVitest.MatchString(%q) = %v, want %v", c.line, got, c.want)
		}
	}
}

func TestValidateBuildFilesRejectsNpxVitestInEveryBuildFile(t *testing.T) {
	for _, name := range everyBuildFileName {
		t.Run(name, func(t *testing.T) {
			pkgs := makePackages(t, []struct {
				name     string
				relPath  string
				lang     string
				commands []string
			}{{name: "typescript/demo", relPath: "code/packages/typescript/demo", lang: "typescript"}})
			// A byte-order mark and CRLF endings, as a Windows editor saves.
			writeBuildFile(t, pkgs[0].Path, name, "\xEF\xBB\xBFnpm ci --quiet\r\nnpx vitest run --coverage\r\n")

			graph := directedgraph.New()
			graph.AddNode("typescript/demo")

			err := ValidateBuildFiles(pkgs, graph)
			if err == nil {
				t.Fatal("expected npx vitest to be rejected")
			}
			for _, want := range []string{"typescript/demo (" + name + " line 2)", lockedVitest, "npm ci"} {
				if !strings.Contains(err.Error(), want) {
					t.Errorf("error missing %q: %v", want, err)
				}
			}
		})
	}
}

func TestValidateBuildFilesAllowsLockedVitestCommentsAndStarlark(t *testing.T) {
	pkgs := makePackages(t, []struct {
		name     string
		relPath  string
		lang     string
		commands []string
	}{{name: "typescript/demo", relPath: "code/packages/typescript/demo", lang: "typescript"}})
	writeBuildFile(t, pkgs[0].Path, "BUILD",
		"# never npx vitest here\nnpm ci --quiet\nnode node_modules/vitest/vitest.mjs run --coverage\n")
	writeBuildFile(t, pkgs[0].Path, "BUILD_windows",
		"load(\"rules.star\", \"ts_library\")\n\"\"\"Not npx vitest.\"\"\"\n")

	graph := directedgraph.New()
	graph.AddNode("typescript/demo")

	if err := ValidateBuildFiles(pkgs, graph); err != nil {
		t.Fatalf("expected no problem, got %v", err)
	}
}
