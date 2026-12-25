// Package pilot is the core of Kiln's leaf-package pilot (KILN22): it replays a
// package's change log, asks exactly one language pack what the declared
// actions mean, runs each one in its own fresh copy of only its declared
// inputs, and judges the result.  There is no skipping here.
//
// # What the core knows
//
// Paths, bytes, argv, environment pairs and digests.  Nothing about any
// language: that is the pack's (code/packages/go/kiln-plugin).  A test walks
// this module's string literals to keep it that way.
//
// # One action, end to end (KILN22 section 4)
//
//	declared inputs  + outputs of `uses`
//	      |  copy into an EMPTY tree at repository-relative paths
//	      v
//	   hash every file          (before)
//	      |  run argv, no shell, near-empty environment
//	      v
//	   hash every file          (after): nothing staged may change, and new
//	      |                              files only under the outputs
//	      v
//	   Pack.Judge               -> passed, or a list of failures
//
// A file that is not an input is simply not there, so a test that reads the
// README fails instead of silently depending on it.
//
// # Host services
//
// This package opens no file, starts no process, reads no environment and no
// clock, and prints nothing.  It asks through [HostEntryList], [HostTextRead],
// [Trees], [Runner], [HostReport] and a Getenv function (see host.go); internal/pilothost implements them and
// the command wires them.  [Runner] is also the seam where a tracer wraps each
// command (KILN22 section 4.1), and [Command] carries what it needs.
package pilot
