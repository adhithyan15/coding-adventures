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
// Lua packages also get a second net, the *word sweep*. The tokenizer knows
// the common invocation forms, but a shell has endless others
// (`timeout 600 sh x.sh`, `>log sh x.sh`, `xargs sh < list`, a PowerShell
// `& ./x.ps1`). So in a Lua package every word of the command, wherever it
// appears, is also tried as a package path. A word that names a regular file
// inside the package with a script extension or an executable bit takes the
// lock outright, unread: it is named, so it may run, and it may be a binary
// or reach the tree through a further script. Measured against the repo,
// this adds no package beyond those the invocation forms already lock. A
// command the tokenizer cannot finish reading (an unterminated quote, or
// past the nesting and count caps below) is UNRESOLVED.
//
// For packages outside the Lua bucket an unresolved script does NOT take
// the lock, and there is no word sweep. That is a deliberate, measured
// trade, not an oversight: 256 Perl packages run
// `..\..\..\scripts\run-perl-tests-windows.ps1` from their BUILD_windows, a
// shared script outside the package that this scan refuses to read. Failing
// closed there would put all 256 behind the one global LuaRocks mutex and
// run them one at a time. A non-Lua package's *in-package* scripts are still
// read and still take the lock on a match; only the unreadable case is not
// escalated.
//
// # What "inside the package" means
//
// The script path is resolved against the package directory (after any
// `cd`/`pushd` the same command made) and must stay there. Absolute paths,
// `..` that climbs out, drive letters, and anything with a shell expansion
// (`$`, `%`, `~`, globs) are refused rather than guessed at.
//
// The file is then opened through an os.Root for the package directory.
// The root resolves every path component itself, one `openat` at a time,
// and refuses any symlink -- in the last component or a directory on the
// way -- that leads out of the package. Checking a path first and opening
// it afterwards would leave a gap in which a directory could be swapped for
// a symlink; opening through the root leaves none. On Unix the open also
// carries O_NONBLOCK, so a FIFO, even one renamed into place after any
// earlier look, opens at once instead of blocking a build goroutine
// forever. Every check after that is made on the open handle: it must be a
// regular file of at most maxScannedScriptBytes, and the read is capped
// too. "Refused" always means UNRESOLVED, never "clean".
//
// # Bounded on purpose
//
// Exactly one level of indirection is followed: the scripts a BUILD line
// invokes, not the scripts *those* invoke. lua/microbenchmark's build.sh
// calls tools/coverage.sh, which also writes the tree, and that write is not
// seen here -- but build.sh's own `luarocks make` already takes the lock.
// Following an unbounded chain would turn lock derivation, which runs inside
// every build goroutine, into a recursive file walk. Nested command strings
// (`sh -c "..."`, `cmd /c ...`) are followed at most maxCommandNesting deep,
// and a command may name at most maxScannedWords words; past either cap the
// command is UNRESOLVED. The backstop for deeper chains is the packages
// themselves: lua/microbenchmark and lua/rank_statistics point
// CA_LUAROCKS_TREE and CA_LUAROCKS_COVERAGE_TREE at package-private trees,
// so they never write the shared tree at all.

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

// maxCommandNesting bounds how deep `sh -c "sh -c ..."` and `cmd /c ...`
// strings are followed. Real BUILD lines nest once.
const maxCommandNesting = 4

// maxScannedWords bounds the words one command may contribute. The longest
// BUILD line in the repo has well under a hundred.
const maxScannedWords = 512

// scriptScanResult is what the scan learned about one BUILD command.
type scriptScanResult struct {
	// writesTree: a script the command invokes matches the pattern, or (the
	// Lua word sweep) the command names a script-like file in the package.
	writesTree bool
	// unresolved: the command invokes a script the scan refused to read
	// (outside the package, missing, a symlink out, oversized, ...), or the
	// command itself could not be read to the end.
	unresolved bool
}

// luaRocksTreeWriteViaScript reports whether the command reaches the shared
// LuaRocks tree through a script it invokes, failing closed for Lua
// packages as described at the top of this file.
func luaRocksTreeWriteViaScript(pkgLanguage, pkgPath, command string) bool {
	isLua := pkgLanguage == "lua"
	result := scanInvokedScripts(pkgPath, command, luarocksTreeWriteRe, isLua)
	if result.writesTree {
		return true
	}
	return result.unresolved && isLua
}

// scanInvokedScripts reads every script the command invokes and reports
// whether any matches re, and whether any could not be read. With sweep set
// (Lua packages), every word that names a script-like file in the package is
// counts as a write.
func scanInvokedScripts(pkgPath, command string, re *regexp.Regexp, sweep bool) scriptScanResult {
	scan := readCommand(command)
	invocations := scan.invocations
	if len(invocations) == 0 && !(sweep && len(scan.words) > 0) && !scan.unreadable {
		return scriptScanResult{} // nothing to open; most commands end here
	}

	result := scriptScanResult{unresolved: scan.unreadable}
	root, err := os.OpenRoot(pkgPath)
	if err != nil {
		// No package directory to read from: every invocation is refused.
		result.unresolved = result.unresolved || len(invocations) > 0
		return result
	}
	defer root.Close()

	seen := make(map[string]bool)
	check := func(text string) {
		if re.MatchString(text) {
			result.writesTree = true
		}
	}

	for _, invocation := range invocations {
		if invocation.mayBeOnPath {
			// `call NAME` also runs NAME.cmd or NAME.bat from the current
			// directory, and only otherwise looks on PATH (`call npm ci`).
			text, status, found := readFirstOf(root, invocation.dir, invocation.script,
				invocation.script+".cmd", invocation.script+".bat")
			if !found {
				continue // a program on PATH, not a package file
			}
			if status != scriptRead {
				result.unresolved = true
			}
			check(text)
			continue
		}
		text, status := readPackageScript(root, invocation.dir, invocation.script)
		if status != scriptRead {
			result.unresolved = true
			continue
		}
		seen[invocation.dir+"\x00"+invocation.script] = true
		check(text)
	}

	if sweep {
		for _, word := range scan.words {
			for _, candidate := range sweepCandidates(word.script) {
				key := word.dir + "\x00" + candidate
				if seen[key] {
					continue
				}
				seen[key] = true
				if isScriptLikeFile(root, word.dir, candidate) {
					// Named in a form the tokenizer did not recognise, so
					// it may well be run. Take the lock without reading it:
					// the file could be a binary, or reach the tree through
					// a further script this scan does not follow.
					result.writesTree = true
					return result
				}
			}
		}
	}
	return result
}

// readFirstOf reads the first of names that exists in dir. found is false
// when none of them exists (each one is scriptMissing).
func readFirstOf(root *os.Root, dir string, names ...string) (text string, status scriptStatus, found bool) {
	for _, name := range names {
		text, status = readPackageScript(root, dir, name)
		if status != scriptMissing {
			return text, status, true
		}
	}
	return "", scriptMissing, false
}

// sweepCandidates are the path-like parts of one word: the word itself and,
// for `NAME=value` or `--opt=value`, the value.
func sweepCandidates(word string) []string {
	candidates := []string{word}
	if i := strings.LastIndex(word, "="); i >= 0 && i+1 < len(word) {
		candidates = append(candidates, word[i+1:])
	}
	return candidates
}

// isScriptLikeFile reports whether word, resolved inside the package, is a
// regular file that could be run: it has a script extension or, on Unix,
// an executable bit. Stat follows symlinks only inside the root and never
// opens the file, so it cannot block. Anything it cannot stat is not a
// script for the sweep's purposes -- the sweep looks at every word,
// including plain arguments such as `../../x/src/?.lua`, and failing
// closed on those would lock nearly every Lua package.
func isScriptLikeFile(root *os.Root, dir, word string) bool {
	rel, ok := packageRelativePath(dir, word)
	if !ok {
		return false
	}
	info, err := root.Stat(filepath.FromSlash(rel))
	if err != nil || !info.Mode().IsRegular() {
		return false
	}
	return hasScriptExtension(rel) || info.Mode().Perm()&0o111 != 0
}

// commandScan is what readCommand found in one BUILD command.
type commandScan struct {
	// invocations are the scripts the command runs in a recognised form.
	invocations []scriptInvocation
	// words is every word of the command with the directory it was read
	// in, for the Lua word sweep.
	words []scriptInvocation
	// unreadable: the command could not be read to the end -- an
	// unterminated quote, or past maxCommandNesting or maxScannedWords.
	unreadable bool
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
// so the word after them is the one that matters. Their own options are
// skipped; prefixValueOptions lists the ones that take a value.
var commandPrefixes = map[string]bool{
	"env": true, "exec": true, "time": true, "nice": true, "command": true,
	"timeout": true, "nohup": true, "stdbuf": true,
	"then": true, "do": true, "else": true, "elif": true, "if": true,
	"while": true, "until": true, "!": true, "{": true,
}

// prefixValueOptions are prefix-command options followed by a separate
// value word (`env -u NAME`, `nice -n 5`, `timeout -s KILL`).
var prefixValueOptions = map[string]bool{
	"-u": true, "-n": true, "-s": true, "-k": true, "-C": true,
}

// powershellValueOptions are PowerShell switches followed by a value word,
// so that value is not mistaken for the script.
var powershellValueOptions = map[string]bool{
	"-executionpolicy": true, "-ep": true, "-ex": true, "-workingdirectory": true,
	"-wd": true, "-outputformat": true, "-of": true, "-inputformat": true,
	"-if": true, "-version": true, "-v": true, "-windowstyle": true, "-w": true,
	"-configurationname": true, "-custompipename": true, "-settingsfile": true,
	"-psconsolefile": true,
}

// scriptExtensions are the file types a BUILD can run directly by name.
var scriptExtensions = []string{".sh", ".bash", ".cmd", ".bat", ".ps1"}

// shellCommandStringFlagRe matches `-c` alone or in a flag cluster (`-ec`,
// `-xc`), after which a shell reads a command string, not a script path.
var shellCommandStringFlagRe = regexp.MustCompile(`^-[A-Za-z]*c[A-Za-z]*$`)

// envAssignmentRe matches a leading `NAME=value` word.
var envAssignmentRe = regexp.MustCompile(`^[A-Za-z_][A-Za-z0-9_]*=`)

// redirectionRe matches a redirection word: `>log`, `2>&1`, `<in`, `>>`.
// A bare operator (`>`, `2>`) takes the next word as its target.
var redirectionRe = regexp.MustCompile(`^[0-9]*(>>?|<)`)

// invokedScripts lists the scripts a BUILD command runs, starting in the
// package directory.
func invokedScripts(command string) []scriptInvocation {
	return readCommand(command).invocations
}

// readCommand reads one BUILD command from the package directory.
func readCommand(command string) commandScan {
	var scan commandScan
	scan.scanCommand(command, ".", 0)
	return scan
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
// Where those rules misread a real shell (a POSIX `\"` inside double
// quotes, cmd treating `'` as an ordinary character), the usual result is an
// unterminated quote, which makes the command UNRESOLVED. Anything it
// mistakes for a script and cannot read is UNRESOLVED too, so its errors
// lean towards taking the lock.
func (scan *commandScan) scanCommand(command, dir string, depth int) {
	if depth > maxCommandNesting {
		scan.unreadable = true
		return
	}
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
		for _, w := range words {
			scan.words = append(scan.words, scriptInvocation{dir: dir, script: w})
		}
		if len(scan.words) > maxScannedWords {
			scan.unreadable = true
		}
		dir = scan.scanSegment(words, dir, depth)
		words = nil
	}

	var prev rune
	for _, r := range command {
		if scan.unreadable {
			return
		}
		last := prev
		prev = r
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
		case r == '&' && inWord && (last == '>' || last == '<'):
			word.WriteRune(r) // `2>&1`, `<&0`: a redirection, not `&`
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
	if quote != 0 {
		scan.unreadable = true
	}
	endSegment()
}

// scanSegment examines one segment's words, records any script it runs,
// and returns the working directory after the segment (it changes only for
// `cd`/`pushd`).
func (scan *commandScan) scanSegment(words []string, dir string, depth int) string {
	words = skipCommandPrefixes(words)
	if len(words) == 0 {
		return dir
	}
	invoke := func(script string, mayBeOnPath bool) {
		scan.invocations = append(scan.invocations, scriptInvocation{dir: dir, script: script, mayBeOnPath: mayBeOnPath})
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
					scan.scanCommand(args[i+1], dir, depth+1)
				}
				return dir
			case strings.HasPrefix(arg, "-") || strings.HasPrefix(arg, "+"):
				// another option; keep looking for the script
			default:
				invoke(arg, false)
				return dir
			}
		}

	case program == "source" || program == "." || program == "call":
		if len(args) > 0 && !strings.HasPrefix(args[0], ":") {
			bare := !strings.ContainsAny(args[0], `/\`) && !hasScriptExtension(args[0])
			invoke(args[0], bare)
		}

	case program == "cmd":
		// `cmd /d /c tools\build.cmd`: skip the switches, then the rest is a
		// command in its own right.
		for len(args) > 0 && strings.HasPrefix(args[0], "/") && len(args[0]) <= 6 {
			args = args[1:]
		}
		scan.scanCommand(strings.Join(args, " "), dir, depth+1)
		return dir

	case program == "powershell" || program == "pwsh":
		scan.scanPowerShell(args, dir, depth)

	case isDirectScript(words[0]):
		invoke(words[0], false)
	}
	return dir
}

// skipCommandPrefixes drops leading words that only set up the real
// command: `NAME=value` assignments, redirections, and prefix commands
// (`env`, `timeout 600`, `nice -n 5`, `then`, ...) with their options.
func skipCommandPrefixes(words []string) []string {
	for len(words) > 0 {
		first := words[0]
		switch {
		case envAssignmentRe.MatchString(first):
			words = words[1:]
		case redirectionRe.MatchString(first):
			bare := redirectionRe.FindString(first) == strings.TrimRight(first, "&")
			words = words[1:]
			if bare && len(words) > 0 {
				words = words[1:] // `> log`: the target is the next word
			}
		case commandPrefixes[first]:
			words = words[1:]
			for len(words) > 0 && strings.HasPrefix(words[0], "-") && len(words[0]) > 1 {
				option := words[0]
				words = words[1:]
				if prefixValueOptions[option] && len(words) > 0 {
					words = words[1:]
				}
			}
			if first == "timeout" && len(words) > 0 {
				words = words[1:] // the duration
			}
		default:
			return words
		}
	}
	return words
}

// scanPowerShell finds the script a `powershell`/`pwsh` command runs:
// `-File x.ps1`, the first positional argument (which pwsh also runs as a
// file), or the scripts named inside a `-Command` string.
func (scan *commandScan) scanPowerShell(args []string, dir string, depth int) {
	for i := 0; i < len(args); i++ {
		lower := strings.ToLower(args[i])
		switch {
		case lower == "-file" || lower == "-f":
			if i+1 < len(args) {
				scan.invocations = append(scan.invocations, scriptInvocation{dir: dir, script: args[i+1]})
			}
			return
		case lower == "-command" || lower == "-c":
			scan.scanCommand(strings.Join(args[i+1:], " "), dir, depth+1)
			return
		case lower == "-encodedcommand" || lower == "-e" || lower == "-ec":
			scan.unreadable = true // an opaque base64 command
			return
		case powershellValueOptions[lower]:
			i++
		case strings.HasPrefix(lower, "-"):
			// a switch such as -NoProfile
		default:
			scan.invocations = append(scan.invocations, scriptInvocation{dir: dir, script: args[i]})
			return
		}
	}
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

// packageRelativePath joins a script word to the directory the command was
// in and returns it relative to the package, refusing anything that does
// not lexically stay inside. os.Root enforces the same again, through
// symlinks, when the file is opened.
func packageRelativePath(dir, word string) (string, bool) {
	if dir == "" {
		return "", false
	}
	rel, ok := plainRelativePath(word)
	if !ok {
		return "", false
	}
	rel = path.Clean(path.Join(dir, rel))
	if rel == "." || rel == ".." || strings.HasPrefix(rel, "../") || path.IsAbs(rel) {
		return "", false
	}
	return rel, true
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

// readPackageScript opens a script word through the package root and
// returns its text. Every outcome but scriptRead returns no text, and none
// of them reads anything outside the package.
//
// There is no check-then-open: the open itself is the containment check
// (os.Root refuses a path, or a symlink anywhere along it, that leaves the
// package) and it cannot block (O_NONBLOCK on Unix, so a FIFO opens at
// once). Everything else is decided on the open handle.
func readPackageScript(root *os.Root, dir, word string) (string, scriptStatus) {
	rel, ok := packageRelativePath(dir, word)
	if !ok {
		return "", scriptRefused
	}
	name := filepath.FromSlash(rel)
	file, err := root.OpenFile(name, os.O_RDONLY|scriptOpenNonblock, 0)
	if err != nil {
		// Missing only if no entry of that name exists at all: a dangling
		// symlink also fails to open, but Lstat finds it, and it is refused.
		// A path through a symlink that leaves the package fails Lstat with
		// an "escapes" error, not ErrNotExist, so it is refused as well.
		if errors.Is(err, fs.ErrNotExist) {
			if _, lstatErr := root.Lstat(name); errors.Is(lstatErr, fs.ErrNotExist) {
				return "", scriptMissing
			}
		}
		return "", scriptRefused
	}
	defer file.Close()

	info, err := file.Stat()
	if err != nil || !info.Mode().IsRegular() || info.Size() > maxScannedScriptBytes {
		return "", scriptRefused
	}
	// Capped, so a file that grows after the Stat still cannot exceed it.
	raw, err := io.ReadAll(io.LimitReader(file, maxScannedScriptBytes+1))
	if err != nil || len(raw) > maxScannedScriptBytes {
		return "", scriptRefused
	}
	return string(raw), scriptRead
}
