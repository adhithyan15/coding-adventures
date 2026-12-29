package validator

// Unlocked Vitest in BUILD files (#24248)
// ========================================
//
// A test step must run the Vitest that the package's own lockfile installed.
// Two common spellings do not promise that:
//
//	spelling                          what runs when the lockfile lacks vitest
//	────────────────────────────────  ────────────────────────────────────────
//	npx vitest run                    a cached copy, one on PATH, or a download
//	npm exec --offline -- vitest run  a cached copy (--offline only stops
//	                                  downloads)
//	node node_modules/vitest/vitest.mjs run
//	                                  nothing: "Cannot find module"
//
// The rules that generate TypeScript commands already use the last form
// (#24135). This check holds hand-written BUILD files to it as well.
//
// It is a guard for the spellings people write, not a shell parser. A runner
// reached through a variable, a script or an npm script is not seen, and a
// Starlark BUILD file is skipped because its rule generates the command.

import (
	"bytes"
	"path/filepath"
	"regexp"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/starlark"
)

// lockedVitest is the command the error message tells the author to write.
const lockedVitest = "node node_modules/vitest/vitest.mjs run"

// unlockedVitest matches `npx`, `npm exec` or `npm x` starting `vitest`, with
// any flags (and `--`) between them:
//
//	npx vitest run                     npx --no-install vitest
//	npm exec --offline -- vitest run   npx vitest@3 run
//
// It leaves `npx tsc`, `pnpm exec vitest` and `npx vitest-preview` alone.
// Windows command names ignore case, hence (?i).
var unlockedVitest = regexp.MustCompile(`(?i)(?:^|[\s;&|("'])(?:npx|npm\s+(?:exec|x))(?:\.cmd|\.exe)?` +
	`\s+(?:(?:--?[a-z][\w-]*(?:=\S+)?|--)\s+)*["']?vitest(?:@[^\s"']*)?(?:$|[\s;&|)"'])`)

// everyBuildFileName lists all the files some platform may run. Every one is
// checked on every host, so a Linux run also catches a BUILD_windows.
var everyBuildFileName = []string{"BUILD", "BUILD_mac", "BUILD_linux", "BUILD_windows", "BUILD_mac_and_linux"}

// validateNoUnlockedVitest rejects BUILD files that run Vitest through npx or
// npm exec.
func validateNoUnlockedVitest(r *reader, packages []discovery.Package) []string {
	var problems []string
	for _, pkg := range packages {
		for _, name := range everyBuildFileName {
			data, ok := r.read(filepath.Join(pkg.Path, name), maxMetadataFileBytes)
			if !ok || starlark.IsStarlarkBuild(string(data)) {
				continue
			}
			data = bytes.TrimPrefix(data, []byte("\xEF\xBB\xBF"))
			for number, line := range strings.Split(string(data), "\n") {
				trimmed := strings.TrimSpace(line)
				if strings.HasPrefix(trimmed, "#") || !unlockedVitest.MatchString(trimmed) {
					continue
				}
				problems = append(problems, unlockedVitestProblem(
					English(), pkg.Name, name, number+1, truncateForMessage(trimmed)))
			}
		}
	}
	return problems
}
