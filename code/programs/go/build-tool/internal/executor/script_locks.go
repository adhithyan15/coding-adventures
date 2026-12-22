package executor

// # Package-manager writes hidden behind a package-local script
//
// buildResourceKeysForOS decides which shared resources a package's build
// touches by reading the text of its BUILD commands. That works only while
// the write is *in* that text. lua/microbenchmark's whole BUILD is
//
//	sh tools/build.sh
//
// and tools/build.sh runs `luarocks make --local` nine times. The word
// `luarocks` never appears in the BUILD, so the package never took the
// `global:luarocks-tree` lock, ran beside packages that did, and LuaRocks
// refused one of the two writers:
//
//	Error: command 'make' requires exclusive write access to
//	/home/runner/.luarocks - try --force-lock to overwrite the lock
//
// That hit 11 of 19 scheduled full builds (tracking issue #22497), in
// whichever Lua package happened to be running beside microbenchmark.
//
// This file looks one level further. For every script a BUILD command
// *invokes* (`sh tools/build.sh`, `bash scripts/x.sh`, `./tools/x.sh`,
// `call tools\x.cmd`, `cmd /d /c tools\build.cmd`,
// `powershell -File tools\run-tests.ps1`), it reads the script and applies
// the same luarocksTreeWriteRe that the BUILD text gets.
//
// # The picture
//
//	BUILD line ──tokenize──▶ invoked script tokens ──resolve──▶ file inside pkg
//	                                                   │              │
//	                                          escapes / missing   read ≤ 1 MiB
//	                                          / unreadable           │
//	                                                   ▼              ▼
//	                                             UNRESOLVED     regex matches?
//
// # Fail closed, but only where it can matter
//
// A script we cannot read safely could do anything, so for a Lua package an
// UNRESOLVED script takes the lock exactly as a match would. A missed lock
// costs a red shard; an extra one costs a little parallelism.
//
// For packages outside the Lua bucket an unresolved script does NOT take
// the lock. That is a deliberate, measured trade, not an oversight: 256
// Perl packages run `..\..\..\scripts\run-perl-tests-windows.ps1` from
// their BUILD_windows, a shared script outside the package that this scan
// refuses to read. Failing closed there would put all 256 behind the one
// global LuaRocks mutex and run them one at a time. A non-Lua package's
// *in-package* scripts are still read and still take the lock on a match;
// only the unreadable case is not escalated.
//
// # What "inside the package" means
//
// The script path is resolved against the package directory (after any
// `cd`/`pushd` the same command made) and must stay there. Absolute paths,
// `..` that climbs out, drive letters, and anything with a shell expansion
// (`$`, `%`, `~`, globs) are refused rather than guessed at. Symlinks are
// resolved and the *target* must also be inside the package's real
// directory, so a link to /etc/passwd, to a sibling package, or to a FIFO is
// never opened. A script larger than maxScannedScriptBytes is refused too.
// "Refused" always means UNRESOLVED, never "clean".
//
// # Bounded on purpose
//
// Exactly one level of indirection is followed: the scripts a BUILD line
// invokes, not the scripts *those* invoke. lua/microbenchmark's build.sh
// calls tools/coverage.sh, which also writes the tree, and that write is not
// seen here -- but build.sh's own `luarocks make` already takes the lock.
// Following an unbounded chain would turn lock derivation, which runs inside
// every build goroutine, into a recursive file walk. The backstop for deeper
// chains is the packages themselves: lua/microbenchmark and
// lua/rank_statistics point CA_LUAROCKS_TREE and CA_LUAROCKS_COVERAGE_TREE
// at package-private trees in their BUILD files, so they never write the
// shared tree at all.

import (
	"errors"
	"io"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"strings"
)

// maxScannedScriptBytes bounds one script read. The largest script a BUILD
// in this repo invokes is a few KB; a megabyte is not a build script.
const maxScannedScriptBytes = 1 << 20

// scriptScanResult is what the scan learned about one BUILD command.
type scriptScanResult struct {
	// writesTree: a script the command invokes matches luarocksTreeWriteRe.
	writesTree bool
	// unresolved: the command invokes a script the scan refused to read
	// (outside the package, missing, a symlink out, oversized, ...).
	unresolved bool
}

// luaRocksTreeWriteViaScript reports whether the command reaches the shared
// LuaRocks tree through a script it invokes, failing closed for Lua
// packages as described at the top of this file.
func luaRocksTreeWriteViaScript(pkgLanguage, pkgPath, command string) bool {
	result := scanInvokedScripts(pkgPath, command, luarocksTreeWriteRe)
	if result.writesTree {
		return true
	}
	return result.unresolved && pkgLanguage == "lua"
}

// scanInvokedScripts reads every script the command invokes and reports
// whether any matches re, and whether any could not be read.
func scanInvokedScripts(pkgPath, command string, re *regexp.Regexp) scriptScanResult {
	var result scriptScanResult
	for _, invocation := range invokedScripts(command) {
		text, status := readPackageScript(pkgPath, invocation.dir, invocation.script)
		if status == scriptMissing && invocation.mayBeOnPath {
			continue // `call npm ci`: a program on PATH, not a package file
		}
		if status != scriptRead {
			result.unresolved = true
			continue
		}
		if re.MatchString(text) {
			result.writesTree = true
		}
	}
	return result
}

// scriptInvocation is one script a command runs, with the directory
// (relative to the package, slash-separated) the command had `cd`-ed to when
// it ran it. An empty dir means a `cd` the scan could not follow.
type scriptInvocation struct {
	dir    string
	script string
	// mayBeOnPath: the word is a bare name given to `call`, `source` or
	// `.`, which also look programs up on PATH (`call npm ci`). If no such
	// file exists in the package it is a program, not a package script.
	mayBeOnPath bool
}

// shellInterpreters run their first non-option argument as a script.
var shellInterpreters = map[string]bool{
	"sh": true, "bash": true, "dash": true, "ksh": true, "zsh": true,
}

// commandPrefixes are words that run the rest of the segment as a command,
// so the word after them is the one that matters.
var commandPrefixes = map[string]bool{
	"env": true, "exec": true, "time": true, "nice": true, "command": true,
	"then": true, "do": true, "else": true, "elif": true, "if": true,
	"while": true, "until": true, "!": true, "{": true,
}

// scriptExtensions are the file types a BUILD can run directly by name.
var scriptExtensions = []string{".sh", ".bash", ".cmd", ".bat", ".ps1"}

// shellCommandStringFlagRe matches `-c` alone or in a flag cluster (`-ec`,
// `-xc`), after which a shell reads a command string, not a script path.
var shellCommandStringFlagRe = regexp.MustCompile(`^-[A-Za-z]*c[A-Za-z]*$`)

// envAssignmentRe matches a leading `NAME=value` word.
var envAssignmentRe = regexp.MustCompile(`^[A-Za-z_][A-Za-z0-9_]*=`)

// invokedScripts lists the scripts a BUILD command runs, starting in the
// package directory.
func invokedScripts(command string) []scriptInvocation {
	var found []scriptInvocation
	scanCommand(command, ".", &found)
	return found
}

// scanCommand splits a command into segments and examines each one. It is a
// small shell-ish reader, not a shell parser:
//
//   - single and double quotes group a word, so the `;` inside
//     `LUA_PATH="./?.lua;;"` neither ends a segment nor makes `./?.lua`
//     look like a script being run;
//   - backslash is literal, because it is the Windows path separator
//     (`call tools\x.cmd`), not an escape;
//   - unquoted `;`, `&`, `|`, newlines and backticks end a segment;
//   - `(` starts a subshell and `)` ends it, so a `cd` inside
//     `(cd ../x && sh BUILD)` does not leak into what follows.
//
// Anything it mistakes for a script and cannot read is UNRESOLVED, which
// fails closed, so its errors lean towards taking the lock.
func scanCommand(command, dir string, found *[]scriptInvocation) {
	var (
		words  []string
		word   strings.Builder
		inWord bool
		quote  rune
		dirs   []string // directories to restore at each `)`
	)
	endWord := func() {
		if inWord {
			words = append(words, word.String())
			word.Reset()
			inWord = false
		}
	}
	endSegment := func() {
		endWord()
		dir = scanSegment(words, dir, found)
		words = nil
	}

	for _, r := range command {
		switch {
		case quote != 0:
			if r == quote {
				quote = 0
			} else {
				word.WriteRune(r)
			}
		case r == '"' || r == '\'':
			quote = r
			inWord = true
		case r == ' ' || r == '\t':
			endWord()
		case r == ';' || r == '&' || r == '|' || r == '\n' || r == '\r' || r == '`':
			endSegment()
		case r == '(':
			endSegment()
			dirs = append(dirs, dir)
		case r == ')':
			endSegment()
			if len(dirs) > 0 {
				dir = dirs[len(dirs)-1]
				dirs = dirs[:len(dirs)-1]
			}
		default:
			word.WriteRune(r)
			inWord = true
		}
	}
	endSegment()
}

// scanSegment examines one segment's words, appends any script it runs to
// found, and returns the working directory after the segment (it changes
// only for `cd`/`pushd`).
func scanSegment(words []string, dir string, found *[]scriptInvocation) string {
	for len(words) > 0 && (commandPrefixes[words[0]] || envAssignmentRe.MatchString(words[0])) {
		words = words[1:]
	}
	if len(words) == 0 {
		return dir
	}

	program := strings.ToLower(path.Base(strings.ReplaceAll(words[0], `\`, "/")))
	program = strings.TrimSuffix(program, ".exe")
	args := words[1:]

	switch {
	case program == "cd" || program == "pushd" || program == "chdir":
		return changeDir(dir, args)

	case shellInterpreters[program]:
		for i := 0; i < len(args); i++ {
			arg := args[i]
			switch {
			case arg == "-o" || arg == "+o":
				i++ // `-o pipefail`: the next word is the option's value
			case shellCommandStringFlagRe.MatchString(arg):
				// `sh -c CMD`: CMD is a command string, not a script. It
				// runs in a child shell, so its `cd` does not leak out.
				if i+1 < len(args) {
					scanCommand(args[i+1], dir, found)
				}
				return dir
			case strings.HasPrefix(arg, "-") || strings.HasPrefix(arg, "+"):
				// another option; keep looking for the script
			default:
				*found = append(*found, scriptInvocation{dir: dir, script: arg})
				return dir
			}
		}

	case program == "source" || program == "." || program == "call":
		if len(args) > 0 && !strings.HasPrefix(args[0], ":") {
			bare := !strings.ContainsAny(args[0], `/\`) && !hasScriptExtension(args[0])
			*found = append(*found, scriptInvocation{dir: dir, script: args[0], mayBeOnPath: bare})
		}

	case program == "cmd":
		// `cmd /d /c tools\build.cmd`: skip the switches, then the rest is a
		// command in its own right.
		for len(args) > 0 && strings.HasPrefix(args[0], "/") && len(args[0]) <= 6 {
			args = args[1:]
		}
		scanCommand(strings.Join(args, " "), dir, found)
		return dir

	case program == "powershell" || program == "pwsh":
		for i := 0; i+1 < len(args); i++ {
			if strings.EqualFold(args[i], "-File") || strings.EqualFold(args[i], "-f") {
				*found = append(*found, scriptInvocation{dir: dir, script: args[i+1]})
				break
			}
		}

	case isDirectScript(words[0]):
		*found = append(*found, scriptInvocation{dir: dir, script: words[0]})
	}
	return dir
}

// isDirectScript reports whether a command's first word runs a file by path:
// `./tools/x.sh`, `.\tools\x.cmd`, or any word ending in a script extension.
func isDirectScript(word string) bool {
	return strings.HasPrefix(word, "./") || strings.HasPrefix(word, `.\`) || hasScriptExtension(word)
}

// hasScriptExtension reports whether a word names a script file by type.
func hasScriptExtension(word string) bool {
	lower := strings.ToLower(word)
	for _, ext := range scriptExtensions {
		if strings.HasSuffix(lower, ext) {
			return true
		}
	}
	return false
}

// changeDir follows `cd X`. Only a plain relative X is followed; anything
// else makes the directory unknown ("") so later scripts are UNRESOLVED.
func changeDir(dir string, args []string) string {
	for len(args) > 0 && (args[0] == "/d" || args[0] == "/D" || args[0] == "--" || args[0] == "-P" || args[0] == "-L") {
		args = args[1:]
	}
	if dir == "" || len(args) == 0 {
		// A bare `cd` goes to HOME, outside the package.
		return ""
	}
	target, ok := plainRelativePath(args[0])
	if !ok {
		return ""
	}
	return path.Join(dir, target)
}

// plainRelativePath normalizes a path word to slash form and reports
// whether it is a literal relative path the scan can resolve: no shell
// expansion, no drive letter, not absolute.
func plainRelativePath(word string) (string, bool) {
	if word == "" || strings.ContainsAny(word, "$%~*?[]{}") {
		return "", false
	}
	slashed := strings.ReplaceAll(word, `\`, "/")
	if strings.HasPrefix(slashed, "/") || (len(slashed) >= 2 && slashed[1] == ':') {
		return "", false
	}
	return slashed, true
}

// scriptStatus is the outcome of trying to read one invoked script.
type scriptStatus int

const (
	// scriptRead: the script is a regular file inside the package and its
	// text was read.
	scriptRead scriptStatus = iota
	// scriptMissing: nothing by that name exists, in a directory that is
	// itself inside the package. Only a bare `call`/`source` name may be
	// excused for this (it is then a program on PATH); a missing
	// `sh tools/build.sh` is UNRESOLVED like any other refusal.
	scriptMissing
	// scriptRefused: the scan must not or could not read it.
	scriptRefused
)

// readPackageScript resolves a script word against the package directory
// and returns its text. Every outcome but scriptRead returns no text, and
// none of them reads anything outside the package.
func readPackageScript(pkgPath, dir, word string) (string, scriptStatus) {
	if dir == "" {
		return "", scriptRefused
	}
	rel, ok := plainRelativePath(word)
	if !ok {
		return "", scriptRefused
	}
	rel = path.Clean(path.Join(dir, rel))
	if rel == ".." || strings.HasPrefix(rel, "../") || path.IsAbs(rel) {
		return "", scriptRefused
	}

	// Resolve symlinks on both sides and require the real script to sit in
	// the real package directory, so a link to /etc/passwd or to a sibling
	// package is refused without being opened.
	realRoot, err := filepath.EvalSymlinks(pkgPath)
	if err != nil {
		return "", scriptRefused
	}
	candidate := filepath.Join(pkgPath, filepath.FromSlash(rel))
	realScript, err := filepath.EvalSymlinks(candidate)
	if err != nil {
		// Missing only if no link of that name exists (a dangling link is
		// refused) and the directory it would be in is inside the package.
		_, lstatErr := os.Lstat(candidate)
		realDir, dirErr := filepath.EvalSymlinks(filepath.Dir(candidate))
		if errors.Is(lstatErr, fs.ErrNotExist) && dirErr == nil && within(realRoot, realDir) {
			return "", scriptMissing
		}
		return "", scriptRefused
	}
	if !within(realRoot, realScript) {
		return "", scriptRefused
	}

	// Lstat before opening, as fileDependencyDirs does: a FIFO would block
	// the open forever inside a build goroutine, and /dev/zero never ends.
	info, err := os.Lstat(realScript)
	if err != nil || !info.Mode().IsRegular() || info.Size() > maxScannedScriptBytes {
		return "", scriptRefused
	}
	file, err := os.Open(realScript)
	if err != nil {
		return "", scriptRefused
	}
	defer file.Close()
	// Re-check the opened file is the one we vetted, then read with a cap
	// so a file that grew since the Lstat still cannot exceed it.
	opened, err := file.Stat()
	if err != nil || !os.SameFile(info, opened) {
		return "", scriptRefused
	}
	raw, err := io.ReadAll(io.LimitReader(file, maxScannedScriptBytes+1))
	if err != nil || len(raw) > maxScannedScriptBytes {
		return "", scriptRefused
	}
	return string(raw), scriptRead
}

// within reports whether target is root or a path below it. Both must
// already be symlink-free.
func within(root, target string) bool {
	inside, err := filepath.Rel(root, target)
	if err != nil || filepath.IsAbs(inside) {
		return false
	}
	return inside != ".." && !strings.HasPrefix(inside, ".."+string(filepath.Separator))
}
