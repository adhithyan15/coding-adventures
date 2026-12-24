package gitdiff

import (
	"context"
	"errors"
	"sort"
	"strings"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitexec"
)

// CIWorkflowPath is the main monorepo CI workflow whose changes can affect
// toolchain setup and build behavior.
const CIWorkflowPath = ".github/workflows/ci.yml"

// CIWorkflowChange describes how a ci.yml patch should influence change
// detection. Toolchain-scoped edits can be verified without forcing a full
// rebuild; shared edits must still fan out to the whole repo.
type CIWorkflowChange struct {
	Toolchains          map[string]bool
	RequiresFullRebuild bool
}

var ciWorkflowToolchainMarkers = map[string][]string{
	"python": {
		"needs_python", "setup-python", "python-version", "setup-uv",
		"python --version", "uv --version", "pytest",
		"set up python", "install uv",
	},
	"ruby": {
		"needs_ruby", "setup-ruby", "ruby-version", "bundler",
		"gem install bundler", "ruby --version", "bundle --version",
		"set up ruby", "install bundler",
	},
	"go": {
		"needs_go", "setup-go", "go-version", "go version", "set up go",
	},
	"typescript": {
		"needs_typescript", "setup-node", "node-version", "npm install -g jest",
		"node --version", "npm --version", "set up node",
	},
	"rust": {
		"needs_rust", "rust-toolchain", "cargo", "rustc", "tarpaulin",
		"wasm32-unknown-unknown", "set up rust", "install cargo-tarpaulin",
	},
	"elixir": {
		"needs_elixir", "setup-beam", "elixir-version", "otp-version",
		"elixir --version", "mix --version", "set up elixir",
	},
	"lua": {
		"needs_lua", "gh-actions-lua", "gh-actions-luarocks", "luarocks",
		"lua -v", "luaversion", "msvc", "set up lua", "set up luarocks", "setup_lua.py",
		"pinned lua", "lua_bin", "lua-5.4.7", "path: .lua",
	},
	"perl": {
		"needs_perl", "cpanm", "perl --version", "install cpanm",
	},
	"swift": {
		"needs_swift", "swift.toolchain", "winget install --id swift.toolchain",
		"swift --version", "swift -version", "set up swift", "swift.exe", "sdkroot",
		"-language swift", "swift packages",
	},
	"dart": {
		"needs_dart", "setup-dart", "dart --version", "set up dart",
	},
	"haskell": {
		"needs_haskell", "haskell-actions/setup", "ghc-version", "cabal-version",
		"ghc --version", "cabal --version", "cabal list", "cabal-update", "cabal update", "cabal-store", "id: haskell",
		"test_haskell_cabal_config_bootstrap.py", "set up haskell",
		"verify haskell package index",
	},
	"ocaml": {
		"needs_ocaml", "setup-ocaml", "ocaml-compiler", "ocaml-version",
		"ocaml --version", "opam --version", "dune --version", "set up ocaml",
		"windows-compiler", "windows-environment",
		"opam exec -- bash -c",
		"x86_64-w64-mingw32-gcc", "x86_64-w64-mingw32-ar",
	},
	"java": {
		"needs_java", "setup-java", "java-version", "java --version",
		"temurin", "set up jdk", "set up gradle", "setup-gradle",
		"disable long-lived gradle services",
		"gradle_opts", "org.gradle.daemon", "org.gradle.vfs.watch",
	},
	"kotlin": {
		"needs_kotlin", "setup-java", "java-version",
		"temurin", "set up jdk", "set up gradle", "setup-gradle",
		"disable long-lived gradle services",
		"gradle_opts", "org.gradle.daemon", "org.gradle.vfs.watch",
	},
	"dotnet": {
		"needs_dotnet", "setup-dotnet", "dotnet-version", "dotnet --version",
		"set up .net",
	},
}

var ciWorkflowUnsafeMarkers = []string{
	"-detect-languages",
	"-emit-plan",
	"-force",
	"actions/checkout",
	"cancel-in-progress:",
	"concurrency:",
	"diff-base",
	"download-artifact",
	"event_name",
	"fetch-depth",
	"git fetch origin main",
	"git_ref",
	"is_main",
	"matrix:",
	"permissions:",
	"pr_base_ref",
	"pull_request:",
	"push:",
	"runs-on:",
	"strategy:",
	"upload-artifact",
}

// AnalyzeCIWorkflowChanges reads the current ci.yml patch against diffBase and
// classifies it as either toolchain-scoped or shared.
//
// If git cannot produce the patch, the answer is every toolchain: an empty
// patch would read as "no toolchain-scoped change" and leave the edited
// toolchain setup unexercised, so a failure must not look like that.
//
// git is the program and environment the composer resolved (issue
// #22197); the zero value fails, so the answer is every toolchain.
func AnalyzeCIWorkflowChanges(git gitexec.Git, repoRoot, diffBase string) CIWorkflowChange {
	patch, err := getFileDiff(git, repoRoot, diffBase, CIWorkflowPath)
	if err != nil {
		return allToolchains()
	}
	return AnalyzeCIWorkflowPatch(patch)
}

// allToolchains is the conservative answer: every toolchain this file
// knows how to recognise.
func allToolchains() CIWorkflowChange {
	change := CIWorkflowChange{Toolchains: make(map[string]bool, len(ciWorkflowToolchainMarkers))}
	for toolchain := range ciWorkflowToolchainMarkers {
		change.Toolchains[toolchain] = true
	}
	return change
}

// AnalyzeCIWorkflowPatch classifies a ci.yml patch. Conservative fallback:
// if a changed hunk touches shared CI behavior or cannot be tied to concrete
// toolchains, it requires a full rebuild.
func AnalyzeCIWorkflowPatch(patch string) CIWorkflowChange {
	change := CIWorkflowChange{
		Toolchains: make(map[string]bool),
	}

	var hunk []string
	flush := func() bool {
		toolchains, unsafe := classifyCIWorkflowHunk(hunk)
		if unsafe {
			change.RequiresFullRebuild = true
			change.Toolchains = nil
			return true
		}
		mergeToolchainSet(change.Toolchains, toolchains)
		hunk = hunk[:0]
		return false
	}

	for _, line := range strings.Split(patch, "\n") {
		switch {
		case strings.HasPrefix(line, "@@"):
			if flush() {
				return change
			}
		case strings.HasPrefix(line, "diff --git "),
			strings.HasPrefix(line, "index "),
			strings.HasPrefix(line, "--- "),
			strings.HasPrefix(line, "+++ "):
			continue
		default:
			hunk = append(hunk, line)
		}
	}

	flush()
	return change
}

func classifyCIWorkflowHunk(lines []string) (map[string]bool, bool) {
	hunkToolchains := make(map[string]bool)
	changedToolchains := make(map[string]bool)
	var changedLines []string

	for _, line := range lines {
		if len(line) == 0 {
			continue
		}
		if !isDiffLine(line) {
			continue
		}

		content := strings.TrimSpace(line[1:])
		mergeToolchainSet(hunkToolchains, detectCIWorkflowToolchains(content))

		if !isChangedLine(line) {
			continue
		}
		if content == "" || strings.HasPrefix(content, "#") {
			continue
		}
		changedLines = append(changedLines, content)
		mergeToolchainSet(changedToolchains, detectCIWorkflowToolchains(content))
	}

	if len(changedLines) == 0 {
		return nil, false
	}

	resolvedToolchains := changedToolchains
	if len(resolvedToolchains) == 0 {
		if len(hunkToolchains) != 1 {
			return nil, true
		}
		resolvedToolchains = hunkToolchains
	}

	for _, content := range changedLines {
		if lineTouchesSharedCIBehavior(content) {
			return nil, true
		}
		if len(detectCIWorkflowToolchains(content)) > 0 {
			continue
		}
		if isToolchainScopedStructuralLine(content) {
			continue
		}
		return nil, true
	}

	return resolvedToolchains, false
}

func detectCIWorkflowToolchains(content string) map[string]bool {
	found := make(map[string]bool)
	normalized := strings.ToLower(content)
	// These keys are setup-ocaml action inputs, even when their values name
	// tools also used by another language (for example `msvc`). Keep their
	// classification local to the OCaml bootstrap instead of letting value
	// substrings route the hunk to an unrelated toolchain.
	if strings.Contains(normalized, "windows-compiler:") ||
		strings.Contains(normalized, "windows-environment:") {
		return map[string]bool{"ocaml": true}
	}

	for toolchain, markers := range ciWorkflowToolchainMarkers {
		for _, marker := range markers {
			if strings.Contains(normalized, marker) {
				found[toolchain] = true
				break
			}
		}
	}

	return found
}

func lineTouchesSharedCIBehavior(content string) bool {
	normalized := strings.ToLower(content)
	for _, marker := range ciWorkflowUnsafeMarkers {
		if strings.Contains(normalized, marker) {
			return true
		}
	}
	return false
}

func isToolchainScopedStructuralLine(content string) bool {
	normalized := strings.ToLower(strings.TrimSpace(content))
	switch {
	case strings.HasPrefix(normalized, "if:"),
		strings.HasPrefix(normalized, "if "),
		strings.HasPrefix(normalized, "if ("),
		strings.HasPrefix(normalized, "if("),
		strings.HasPrefix(normalized, "run:"),
		strings.HasPrefix(normalized, "id:"),
		strings.HasPrefix(normalized, "uses:"),
		strings.HasPrefix(normalized, "shell:"),
		strings.HasPrefix(normalized, "with:"),
		strings.HasPrefix(normalized, "key:"),
		strings.HasPrefix(normalized, "path:"),
		strings.HasPrefix(normalized, "env:"),
		strings.HasPrefix(normalized, "$"),
		strings.HasPrefix(normalized, "set -euo pipefail"),
		strings.HasPrefix(normalized, "tmpdir=\"$(mktemp "),
		strings.HasPrefix(normalized, "trap "),
		strings.HasPrefix(normalized, "test -s "),
		normalized == "'",
		strings.HasPrefix(normalized, "("),
		strings.HasPrefix(normalized, ")"),
		strings.HasPrefix(normalized, "["),
		strings.HasPrefix(normalized, "{"),
		strings.HasPrefix(normalized, "}"),
		strings.HasPrefix(normalized, "else"),
		strings.HasPrefix(normalized, "fi"),
		strings.HasPrefix(normalized, "then"),
		strings.HasPrefix(normalized, "printf "),
		strings.HasPrefix(normalized, "echo "),
		strings.HasPrefix(normalized, "curl "),
		strings.HasPrefix(normalized, "brew "),
		strings.HasPrefix(normalized, "sudo apt-get "),
		strings.HasPrefix(normalized, "sed -i.bak "),
		strings.HasPrefix(normalized, "exit "),
		normalized == "rm -rf \"$tmpdir\"",
		strings.HasPrefix(normalized, "powershell "),
		strings.HasPrefix(normalized, "winget "),
		strings.HasPrefix(normalized, "foreach "),
		strings.HasPrefix(normalized, "where-object "),
		strings.HasPrefix(normalized, "sort-object "),
		strings.HasPrefix(normalized, "select-object "),
		strings.HasPrefix(normalized, "split-path "),
		strings.HasPrefix(normalized, "get-command "),
		strings.HasPrefix(normalized, "join-path "),
		strings.HasPrefix(normalized, "test-path "),
		strings.HasPrefix(normalized, "write-host "),
		strings.HasPrefix(normalized, "write-warning "),
		strings.HasPrefix(normalized, "write-output "),
		strings.HasPrefix(normalized, "where.exe "),
		strings.HasPrefix(normalized, "out-file "),
		strings.HasPrefix(normalized, "set-content "),
		strings.HasPrefix(normalized, "get-childitem "),
		strings.HasPrefix(normalized, "& "),
		strings.HasPrefix(normalized, "call "),
		strings.HasPrefix(normalized, "cd "):
		return true
	default:
		return false
	}
}

func isDiffLine(line string) bool {
	return strings.HasPrefix(line, " ") || isChangedLine(line)
}

func isChangedLine(line string) bool {
	return strings.HasPrefix(line, "+") || strings.HasPrefix(line, "-")
}

func mergeToolchainSet(dst, src map[string]bool) {
	for toolchain := range src {
		dst[toolchain] = true
	}
}

// fileDiffTimeout bounds each patch diff. A configuration include pointed
// at a FIFO otherwise blocks git forever; past this the patch counts as
// unreadable and every toolchain is selected.
var fileDiffTimeout = 30 * time.Second

// errUnreadablePatch reports a patch git produced but this file cannot
// classify (a file header with no hunk).
var errUnreadablePatch = errors.New("patch has a file header but no hunk")

// getFileDiff returns the zero-context patch of one file since diffBase,
// trying the merge base first and the two tips second. An error means git
// gave no usable answer, which callers must not read as "no change".
func getFileDiff(git gitexec.Git, repoRoot, diffBase, relativePath string) (string, error) {
	// gitexec adds --no-ext-diff and --no-textconv (a patch-mode diff would
	// otherwise run diff.external or a textconv driver named by the
	// repository's own config, issue #21793) and --no-color --text (so
	// color.diff=always or a "-diff" attribute cannot hide the lines).
	run := func(revisions ...string) ([]byte, error) {
		ctx, cancel := context.WithTimeout(context.Background(), fileDiffTimeout)
		defer cancel()
		args := append([]string{"--unified=0"}, revisions...)
		args = append(args, "--", relativePath)
		return git.CommandContext(ctx, repoRoot, "diff", args...).Output()
	}
	out, err := run(diffBase + "...HEAD")
	if err != nil {
		out, err = run(diffBase, "HEAD")
		if err != nil {
			return "", err
		}
	}
	if !isReadablePatch(string(out)) {
		return "", errUnreadablePatch
	}
	return string(out), nil
}

// isReadablePatch reports whether a patch is empty or carries hunks this
// file can classify. A file header ("diff --git") with no "@@" hunk means
// git described the change some other way ("Binary files ... differ", a
// mode change); reading that as "no changed lines" would select no
// toolchain for a real edit.
//
//	""                                       → true  (no change)
//	"diff --git a/x b/x\n…\n@@ -1 +1 @@\n…" → true
//	"diff --git a/x b/x\nBinary files …"     → false
func isReadablePatch(patch string) bool {
	return patch == "" || strings.HasPrefix(patch, "@@ ") || strings.Contains(patch, "\n@@ ")
}

// SortedToolchains returns the toolchain keys in a stable order for logging.
func SortedToolchains(toolchains map[string]bool) []string {
	var values []string
	for toolchain := range toolchains {
		values = append(values, toolchain)
	}
	sort.Strings(values)
	return values
}
