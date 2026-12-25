// Package logtext makes untrusted text safe to put on a line of a CI log.
//
// # Two ways text becomes a command
//
// The GitHub Actions runner reads every line a step prints, on standard
// output and on standard error, and obeys two spellings of a command:
//
//	::error::you broke it          only at the START of a line (leading
//	                               white space is ignored)
//	noise ##[error]you broke it    the legacy form, ANYWHERE in a line
//
// So a package directory named "x\n::add-mask::BUILT" forges a command by
// starting a new line (a carriage return ends a line too), and one named
// "x##[error]oops" forges one without any line break at all. Package names,
// paths, git's standard error and Starlark error messages are all chosen by
// the repository being built, so each is data.
//
// # The rule, and why it is visible
//
// Inert rewrites three things and leaves everything else alone:
//
//	input        output
//	CR           \r     (backslash, letter r)
//	LF           \n     (backslash, letter n)
//	::           :\:    (every colon that follows a colon gets a backslash)
//	##[          ##\[
//
// The escapes are visible on purpose. A zero-width space would also break the
// sequences, but a reader could not tell that the log differs from the real
// name, and a copied path would fail for no visible reason. The rewriting is
// for reading, not for reversing: a name that already holds a backslash is
// not escaped again.
//
// Note "::" can overlap with itself: replacing pairs in ":::" would leave a
// "::" behind, which is why the loop below works one byte at a time and looks
// at what it has already written.
//
// Use Inert for a value on a single line. For a message whose line breaks
// matter (a validator's bullet list, git's own complaint), use
// reporter.LogGuard.Block, which quotes the whole message instead.
//
// # What this does NOT cover
//
//   - Problem matchers. Setup steps register regular expressions that scan
//     every line, and an escaped or quoted line still matches, so a package
//     can still raise a file annotation (#22687).
//   - Other terminal control bytes (ANSI escapes and the like). They do not
//     issue runner commands.
//   - A build step writing to the tool's own output directly. This is not a
//     sandbox.
//   - Any line printed without going through here.
package logtext

import "strings"

// Inert returns s as one line that cannot issue a workflow command.
func Inert(s string) string {
	s = strings.NewReplacer("\r", `\r`, "\n", `\n`).Replace(s)
	if !strings.Contains(s, "::") && !strings.Contains(s, "##[") {
		return s
	}
	out := make([]byte, 0, len(s)+8)
	for i := 0; i < len(s); i++ {
		c := s[i]
		n := len(out)
		switch {
		case c == ':' && n > 0 && out[n-1] == ':':
			out = append(out, '\\')
		case c == '[' && n > 1 && out[n-1] == '#' && out[n-2] == '#':
			out = append(out, '\\')
		}
		out = append(out, c)
	}
	return string(out)
}
