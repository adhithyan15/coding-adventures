package executor

// Tests for script_locks.go: the LuaRocks tree lock a BUILD needs when the
// `luarocks` write lives in a package-local script the BUILD runs, rather
// than in the BUILD text itself. The first test is lua/microbenchmark's
// exact shape, the one that turned 11 of 19 scheduled full builds red
// (issue #22497).

import (
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

const luarocksTreeKey = "global:luarocks-tree"

// microbenchmarkBuildScript is the part of
// code/packages/lua/microbenchmark/tools/build.sh that writes the tree,
// verbatim: the write sits inside a shell function and a subshell.
const microbenchmarkBuildScript = `#!/bin/sh
set -eu
make_rock() {
  package_dir=$1
  rockspec=$2
  if [ -n "${CA_LUAROCKS_TREE:-}" ]; then
    (cd "$package_dir" && luarocks --tree="$CA_LUAROCKS_TREE" make --deps-mode=none "$rockspec")
  else
    (cd "$package_dir" && luarocks make --local --deps-mode=none "$rockspec")
  fi
}
make_rock ../directed_graph coding-adventures-directed-graph-0.1.0-1.rockspec
`

// luaRocksLocked derives pkg's keys for goos and reports whether the
// LuaRocks tree lock is among them.
func luaRocksLocked(t *testing.T, root, language, goos string, commands ...string) bool {
	t.Helper()
	pkg := discovery.Package{
		Name:          language + "/pkg",
		Path:          filepath.Join(root, "pkg"),
		BuildCommands: commands,
		Language:      language,
	}
	return containsString(buildResourceKeysForOS(pkg, map[string]string{}, goos), luarocksTreeKey)
}

// The reported failure, reproduced: BUILD runs `sh tools/build.sh`, and
// build.sh runs `luarocks make --local`. The lock must be taken.
func TestLuaRocksLockFollowsMicrobenchmarkBuildScript(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg/BUILD":          "set -eu\nsh tools/build.sh\n",
		"pkg/tools/build.sh": microbenchmarkBuildScript,
	})
	if !luaRocksLocked(t, root, "lua", "linux", "sh tools/build.sh") {
		t.Fatal("`sh tools/build.sh` running `luarocks make --local` must take " + luarocksTreeKey)
	}
}

// Negative control. The pre-fix derivation looked only at BUILD text, and
// that text alone does not match, so the old code missed this package. The
// same BUILD line with a script that only *reads* the tree takes no lock,
// which shows the lock above comes from the script's content and not from
// the shape of the BUILD line.
func TestLuaRocksLockNegativeControls(t *testing.T) {
	if luarocksTreeWriteRe.MatchString("sh tools/build.sh") {
		t.Fatal("control broken: the BUILD text alone now matches, so the script test proves nothing")
	}
	root := makeFixture(t, map[string]string{
		"pkg/tools/build.sh": "#!/bin/sh\neval \"$(luarocks path)\"\nluarocks show dkjson\nlua tests/run.lua\n",
	})
	if luaRocksLocked(t, root, "lua", "linux", "sh tools/build.sh") {
		t.Fatal("a script that only runs `luarocks path`/`show` must not take " + luarocksTreeKey)
	}
}

// Every way a BUILD in this repo runs a package-local script, on the OS
// whose BUILD file uses it. The Windows rows are real: lua/microbenchmark,
// lua/rank_statistics, lua/conduit and lua/tcp_client all wrote the tree
// unserialized on Windows through exactly these lines.
func TestLuaRocksLockFollowsEveryScriptInvocationForm(t *testing.T) {
	cases := []struct {
		name, goos, script, command string
	}{
		{"sh", "linux", "tools/build.sh", "sh tools/build.sh"},
		{"bash with options", "linux", "scripts/x.sh", "bash -eu -o pipefail scripts/x.sh"},
		{"direct ./", "darwin", "tools/x.sh", "./tools/x.sh --fast"},
		{"after env assignment", "linux", "tools/x.sh", "CA_LUAROCKS_TREE=/tmp/t sh tools/x.sh"},
		{"after cd", "linux", "tests/run.sh", "cd tests && sh run.sh"},
		{"inside sh -c", "linux", "tools/x.sh", `sh -c "sh tools/x.sh"`},
		{"source", "linux", "tools/env.sh", ". tools/env.sh && lua t.lua"},
		{"cmd /c", "windows", "tools/build.cmd", `cmd /d /c tools\build.cmd`},
		{"call", "windows", "tools/smoke.cmd", `call tools\smoke.cmd`},
		{"direct .cmd", "windows", "tools/build.cmd", `tools\build.cmd`},
		{"powershell -File", "windows", "tools/run-tests.ps1", `powershell -NoProfile -ExecutionPolicy Bypass -File tools\run-tests.ps1`},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			root := makeFixture(t, map[string]string{
				"pkg/" + tc.script: "luarocks install luasocket --local\n",
			})
			if !luaRocksLocked(t, root, "lua", tc.goos, tc.command) {
				t.Errorf("%q should take %s", tc.command, luarocksTreeKey)
			}
			// An in-package script is read for every language, not only Lua.
			if !luaRocksLocked(t, root, "python", tc.goos, tc.command) {
				t.Errorf("%q in a non-Lua package should still take %s", tc.command, luarocksTreeKey)
			}
		})
	}
}

// A script outside the package is refused, never read. A Lua package fails
// closed and takes the lock; the outside file holds no `luarocks` at all,
// so the lock can only come from the refusal.
func TestLuaRocksLockFailsClosedOnScriptEscapingThePackage(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg/BUILD":       "sh ../outside.sh",
		"outside.sh":      "echo nothing to see\n",
		"pkg/tools/.keep": "",
	})
	for _, command := range []string{
		"sh ../outside.sh",
		"sh tools/../../outside.sh",
		"cd .. && sh outside.sh",
		"sh " + filepath.ToSlash(filepath.Join(root, "outside.sh")),
		"sh $HOME/outside.sh",
		`call %USERPROFILE%\outside.cmd`,
	} {
		if !luaRocksLocked(t, root, "lua", "linux", command) {
			t.Errorf("%q: a Lua package must fail closed on a script outside the package", command)
		}
	}
}

// A symlink inside the package that points outside it is refused: the
// target holds no `luarocks`, so a lock proves the refusal, not a read.
// A symlink that stays inside the package is followed like a file.
func TestLuaRocksLockRefusesSymlinkOutOfThePackage(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"outside.sh":         "echo nothing to see\n",
		"pkg/tools/real.sh":  "luarocks make --local x.rockspec\n",
		"pkg/tools/clean.sh": "echo clean\n",
	})
	link := filepath.Join(root, "pkg", "tools", "build.sh")
	if err := os.Symlink(filepath.Join(root, "outside.sh"), link); err != nil {
		t.Skipf("symlinks unavailable: %v", err)
	}
	if !luaRocksLocked(t, root, "lua", "linux", "sh tools/build.sh") {
		t.Error("a Lua package must fail closed on a symlink that leaves the package")
	}
	if luaRocksLocked(t, root, "python", "linux", "sh tools/build.sh") {
		t.Error("the escaping symlink must be refused, not read (outside.sh holds no luarocks)")
	}
	pkgRoot, err := os.OpenRoot(filepath.Join(root, "pkg"))
	if err != nil {
		t.Fatal(err)
	}
	defer pkgRoot.Close()
	if text, status := readPackageScript(pkgRoot, ".", "tools/build.sh"); status != scriptRefused || text != "" {
		t.Errorf("readPackageScript followed an escaping symlink: status %v, text %q", status, text)
	}

	inside := filepath.Join(root, "pkg", "tools", "alias.sh")
	if err := os.Symlink("real.sh", inside); err != nil {
		t.Fatal(err)
	}
	if !luaRocksLocked(t, root, "python", "linux", "sh tools/alias.sh") {
		t.Error("a symlink that stays inside the package should be read")
	}
}

// A script the BUILD names but that does not exist is UNRESOLVED: a Lua
// package takes the lock.
func TestLuaRocksLockFailsClosedOnMissingScript(t *testing.T) {
	root := makeFixture(t, map[string]string{"pkg/BUILD": "sh tools/build.sh"})
	if !luaRocksLocked(t, root, "lua", "linux", "sh tools/build.sh") {
		t.Fatal("a missing script must fail closed for a Lua package")
	}
}

// Oversized and non-regular files are refused, not read.
func TestLuaRocksLockFailsClosedOnUnreadableScript(t *testing.T) {
	big := strings.Repeat("#", maxScannedScriptBytes+1)
	root := makeFixture(t, map[string]string{
		"pkg/tools/big.sh":       big,
		"pkg/tools/dir.sh/.keep": "",
	})
	for _, command := range []string{"sh tools/big.sh", "sh tools/dir.sh"} {
		if !luaRocksLocked(t, root, "lua", "linux", command) {
			t.Errorf("%q: an unreadable script must fail closed for a Lua package", command)
		}
	}
}

// The fail-closed rule is scoped to Lua packages on purpose: 256 Perl
// BUILD_windows files run a shared script outside their package, and
// failing closed there would serialize all of them behind one mutex. A
// non-Lua package with an unreadable script takes no lock; this pins that
// trade so a change to it is a visible decision.
func TestLuaRocksLockDoesNotFailClosedOutsideLua(t *testing.T) {
	root := makeFixture(t, map[string]string{"pkg/BUILD_windows": "x"})
	perl := `pwsh -NoProfile -File ..\..\..\scripts\run-perl-tests-windows.ps1`
	if luaRocksLocked(t, root, "perl", "windows", perl) {
		t.Fatal("a Perl package running a shared out-of-package script must not take " + luarocksTreeKey)
	}
}

// Commands that run no package script, or only programs on PATH, take no
// lock and read nothing.
func TestLuaRocksLockIgnoresCommandsThatRunNoPackageScript(t *testing.T) {
	root := makeFixture(t, map[string]string{"pkg/BUILD": "x"})
	for _, command := range []string{
		`cd tests && LUA_PATH="./?.lua;../src/?.lua;;" lua test_hamurabi.lua`,
		`call npm ci --quiet`,
		`call busted . --verbose`,
		`lua tests/run.lua`,
		`busted . --verbose --pattern=test_`,
		`sh -c 'lua tests/run.lua'`,
		`echo tools/build.sh`,
	} {
		if luaRocksLocked(t, root, "lua", "linux", command) {
			t.Errorf("%q runs no package script and must not take %s", command, luarocksTreeKey)
		}
	}
}

// invokedScripts' reading of commands, pinned directly.
func TestInvokedScripts(t *testing.T) {
	cases := []struct {
		command string
		want    []scriptInvocation
	}{
		{"sh tools/build.sh", []scriptInvocation{{dir: ".", script: "tools/build.sh"}}},
		{`LUA_PATH="./?.lua;;" lua t.lua`, nil},
		{"(cd sub && sh x.sh) && sh y.sh", []scriptInvocation{{dir: "sub", script: "x.sh"}, {dir: ".", script: "y.sh"}}},
		{"cd $HOME && sh x.sh", []scriptInvocation{{dir: "", script: "x.sh"}}},
		{`sh -c "cd a && sh b.sh" && sh c.sh`, []scriptInvocation{{dir: "a", script: "b.sh"}, {dir: ".", script: "c.sh"}}},
		{"bash -o pipefail run.sh", []scriptInvocation{{dir: ".", script: "run.sh"}}},
		{`cmd /d /c tools\build.cmd`, []scriptInvocation{{dir: ".", script: `tools\build.cmd`}}},
		{"call npm ci", []scriptInvocation{{dir: ".", script: "npm", mayBeOnPath: true}}},
		{"call :label", nil},
		{"if true; then ./x.sh; fi", []scriptInvocation{{dir: ".", script: "./x.sh"}}},
	}
	for _, tc := range cases {
		if got := invokedScripts(tc.command); !reflect.DeepEqual(got, tc.want) {
			t.Errorf("invokedScripts(%q) = %+v, want %+v", tc.command, got, tc.want)
		}
	}
}

// Invocation forms behind a prefix command or a redirection, and the
// PowerShell forms other than -File, are recognised for every language.
func TestLuaRocksLockSeesThroughPrefixesAndPowerShellForms(t *testing.T) {
	cases := []struct{ goos, script, command string }{
		{"linux", "tools/x.sh", "timeout 600 sh tools/x.sh"},
		{"linux", "tools/x.sh", "timeout -s KILL 10m sh tools/x.sh"},
		{"linux", "tools/x.sh", "nice -n 5 sh tools/x.sh"},
		{"linux", "tools/x.sh", "env -u LUA_PATH FOO=1 sh tools/x.sh"},
		{"linux", "tools/x.sh", ">build.log sh tools/x.sh"},
		{"linux", "tools/x.sh", "> build.log 2>&1 sh tools/x.sh"},
		{"windows", "tools/x.ps1", "pwsh tools/x.ps1"},
		{"windows", "tools/x.ps1", "pwsh -NoProfile -ExecutionPolicy Bypass tools/x.ps1"},
		{"windows", "tools/x.ps1", `pwsh -NoProfile -Command "& ./tools/x.ps1"`},
		{"windows", "smoke.cmd", "call smoke"},
		{"windows", "smoke.bat", "call smoke"},
	}
	for _, tc := range cases {
		root := makeFixture(t, map[string]string{"pkg/" + tc.script: "luarocks make --local x.rockspec\n"})
		if !luaRocksLocked(t, root, "python", tc.goos, tc.command) {
			t.Errorf("%q should be read as running %s", tc.command, tc.script)
		}
	}
}

// The Lua word sweep: in a Lua package, a command that names a script-like
// file in the package anywhere, in a form the tokenizer does not know,
// takes the lock without the file being read. The files here contain no
// `luarocks` at all, so the lock can only come from the sweep; the Python
// package beside it, which has no sweep, takes none.
func TestLuaRocksLockWordSweepCatchesUnknownForms(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg/tools/x.sh":      "echo hello\n",
		"pkg/tools/x.ps1":     "Write-Host hello\n",
		"pkg/tests/run.lua":   "print('hello')\n",
		"pkg/tools/runner":    "#!/bin/sh\necho hello\n",
		"pkg/tools/notes.txt": "hello\n",
	})
	if err := os.Chmod(filepath.Join(root, "pkg", "tools", "runner"), 0o755); err != nil {
		t.Fatal(err)
	}
	for _, command := range []string{
		"xargs -0 sh < tools/x.sh",
		"some-runner --script=tools/x.sh",
		`pwsh -EncodedCommand ZQBjAGgAbwA= ; echo tools\x.ps1`,
		"cd tools && run-it x.sh",
	} {
		if !luaRocksLocked(t, root, "lua", "linux", command) {
			t.Errorf("%q names a package script; a Lua package must take the lock", command)
		}
	}
	// An extension-less file is script-like through its executable bit.
	// The sweep stats the HOST file system, and only a host that stores
	// permission bits can hold one: Go reports Windows files as 0666/0444
	// whatever chmod asked for, and Windows itself runs nothing without a
	// PATHEXT extension. So the claim checked depends on what the host kept.
	info, err := os.Stat(filepath.Join(root, "pkg", "tools", "runner"))
	if err != nil {
		t.Fatal(err)
	}
	if info.Mode().Perm()&0o111 != 0 {
		if !luaRocksLocked(t, root, "lua", "linux", "exec-helper tools/runner") {
			t.Error("an executable package file is script-like; a Lua package must take the lock")
		}
	} else if luaRocksLocked(t, root, "lua", "linux", "exec-helper tools/runner") {
		t.Error("a host with no executable bit kept none, so tools/runner is not script-like")
	}
	for _, command := range []string{
		"lua tests/run.lua",
		"cat tools/notes.txt",
		`LUA_PATH="./?.lua;../src/?.lua;;" lua tests/run.lua`,
	} {
		if luaRocksLocked(t, root, "lua", "linux", command) {
			t.Errorf("%q names no script-like file and must not take the lock", command)
		}
	}
	if luaRocksLocked(t, root, "python", "linux", "some-runner --script=tools/x.sh") {
		t.Error("the word sweep is for Lua packages only")
	}
}

// A command the tokenizer cannot read to the end is UNRESOLVED: an
// unterminated quote (a POSIX `\"` inside double quotes, or cmd's literal
// `'`), an opaque -EncodedCommand, nesting past maxCommandNesting, or more
// than maxScannedWords words. A Lua package fails closed on each.
func TestLuaRocksLockFailsClosedOnUnreadableCommands(t *testing.T) {
	root := makeFixture(t, map[string]string{"pkg/BUILD": "x"})
	nested := strings.Repeat("cmd /d /c ", maxCommandNesting+2) + "lua t.lua"
	for _, command := range []string{
		`echo "a \" b"`,
		`REM it's the Windows build`,
		`pwsh -EncodedCommand ZQBjAGgAbwA=`,
		nested,
		strings.Repeat("word ", maxScannedWords+1),
	} {
		if !luaRocksLocked(t, root, "lua", "linux", command) {
			t.Errorf("%.60q: an unreadable command must fail closed for a Lua package", command)
		}
		if luaRocksLocked(t, root, "python", "linux", command) {
			t.Errorf("%.60q: a non-Lua package does not fail closed", command)
		}
	}
}
