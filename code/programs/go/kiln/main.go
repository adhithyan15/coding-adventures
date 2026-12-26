// Command kiln is the Kiln build system (see code/specs/KILN00-kiln-build-system.md).
//
// The CLI contains the canonical key encoder of KILN02, the native BUILD
// planner and bounded Linux/amd64 check, and the existing trace/ledger tools:
//
//	kiln version                   print the version and key schema
//	kiln verify-vectors <path>     check every golden vector; non-zero on mismatch
//	kiln plan --root DIR --package REL  inspect one native BUILD structurally
//	kiln build --check --root DIR --package REL  run one native build/test check
//	kiln legacy-plan ...           compute legacy keys for every package (KILN03)
//	kiln explain ...               print one package's record from a plan
//	kiln sandbox-exec ...          run one traced BUILD step in the sandbox (KILN04 section 4.7)
//	kiln record prepare ...        the recorder's pre-BUILD phase (KILN04 section 4.8)
//	kiln record-merge ...          join every shard and write the ledger (KILN04 section 7.1)
//	kiln pilot run ...             run one package's declared actions (KILN22)
//	kiln pilot validate|gate ...   the pilot's base-built CI gate (KILN22 section 9)
package main

import (
	"fmt"
	"io"
	"os"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/key"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/sandbox"
)

// Version is the program version.
const Version = "0.1.0"

func main() {
	os.Exit(run(os.Args[1:], os.Stdout, os.Stderr))
}

// run executes the CLI and returns the process exit code.
func run(args []string, stdout, stderr io.Writer) int {
	if len(args) == 0 {
		fmt.Fprintln(stderr, "usage: kiln <version|verify-vectors <path>|plan|build|legacy-plan|explain|record|record-merge|sandbox-exec|pilot>")
		return 2
	}
	switch args[0] {
	case "version":
		fmt.Fprintf(stdout, "kiln %s (key schema %d)\n", Version, key.SchemaVersion)
		return 0
	case "verify-vectors":
		if len(args) != 2 {
			fmt.Fprintln(stderr, "usage: kiln verify-vectors <path>")
			return 2
		}
		data, err := key.ReadVectorFile(args[1])
		if err != nil {
			fmt.Fprintf(stderr, "kiln: %v\n", err)
			return 1
		}
		vf, err := key.ParseVectors(data)
		if err != nil {
			fmt.Fprintf(stderr, "kiln: %v\n", err)
			return 1
		}
		if fails := vf.Verify(); len(fails) > 0 {
			for _, f := range fails {
				fmt.Fprintln(stderr, "FAIL", f)
			}
			return 1
		}
		fmt.Fprintf(stdout, "ok: %d valid, %d invalid vectors; %d digests, %d strong-consumed, %d refused entries\n",
			len(vf.Valid), len(vf.Invalid), len(vf.Digests), len(vf.StrongConsumed), len(vf.RefusedEntries))
		return 0
	case "legacy-plan":
		return runLegacyPlan(args[1:], stdout, stderr)
	case "plan":
		return runNativePlan(args[1:], stdout, stderr)
	case "build":
		return runNativeBuild(args[1:], stdout, stderr)
	case "explain":
		return runExplain(args[1:], stdout, stderr)
	case "record":
		return runRecord(args[1:], stdout, stderr)
	case "pilot":
		return runPilot(args[1:], stdout, stderr)
	case "record-merge":
		return runRecordMerge(args[1:], stdout, stderr)
	case sandbox.ExecCommand:
		return sandbox.RunExec(args[1:], stderr)
	case sandbox.InitCommand:
		return sandbox.RunInit(args[1:], stderr)
	case sandbox.NativeSupervisorCommand:
		return sandbox.RunNativeSupervisor(args[1:], stderr)
	case sandbox.NativeInitCommand:
		return sandbox.RunNativeInit(args[1:], stderr)
	}
	fmt.Fprintf(stderr, "kiln: unknown command %q\n", args[0])
	return 2
}
