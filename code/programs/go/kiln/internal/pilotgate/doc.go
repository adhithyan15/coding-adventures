// Package pilotgate is the gate of Kiln's leaf-package pilot (KILN22 sections
// 5, 8 and 9): the part of the CI job that decides.
//
// # One picture
//
//	      base checkout                    head checkout
//	(first parent of the merge)        (the tree under test)
//	           |                                 |
//	Kiln is BUILT here                            |
//	           |  markers, declarations           |  markers, declarations,
//	           |  test tooling  ------.           |  package, BUILD, ci.yml
//	           v                       \          v
//	    +-------------- the gate, one process --------------+
//	    | 1. check that this binary was built from base     |
//	    | 2. validate the change (markers, wiring, tests)   |   no head code
//	    | 3. run each package's actions with Kiln           |   head tests run
//	    | 4. only now run the BUILD lines, and compare      |   head's lines run
//	    +---------------------------------------------------+
//	                          |
//	                          v
//	                   a Report, a verdict
//
// Head code runs from step 3 on: the package's tests, through the runtime, with
// no tracer in this slice (section 5.4's Linux tracer does not apply yet).  It
// runs as the same user with no sandbox.  Kiln's verdicts are values in this
// process before any BUILD line runs, and the exit code follows from them, but
// nothing keeps head code from the job's files or the runner's command files.
//
// # Why base
//
// A change that judged itself could make its own Judge always pass.  Built
// from base, the edited Judge is only a file nobody runs.  The same holds for
// the test tooling (decision P18): [Overlay] serves the pack's JudgeSources
// from base while everything else comes from head.
//
// # Host services
//
// Like the pilot core, this package opens no file, starts no process, reads no
// environment and prints nothing.  It asks through [Tree], [Pilot] and
// [Older]; the `kiln pilot gate` command wires them.  It also names no
// language: whatever it must know about one, the pack says.
package pilotgate
