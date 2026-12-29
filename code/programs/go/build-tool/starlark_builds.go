package main

import (
	"errors"
	"io"
	"os"
	"path/filepath"
	"runtime"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/executor"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/logtext"
	starlarkeval "github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/starlark"
)

// starlarkPanic is an evaluation that panicked in one package's BUILD file.
type starlarkPanic struct {
	name string
	err  *starlarkeval.PanicError
}

// starlarkEvalCode names the failure of a BUILD file that is Starlark and
// does not evaluate. It appears in logs and in the report's Reason column.
const starlarkEvalCode = executor.StarlarkEvalFailed

// errNoTargets is why a Starlark BUILD that evaluates and declares nothing
// fails. The usual cause is a rule call whose result is dropped: a rule
// returns its target, it does not register it.
var errNoTargets = errors.New("no target declared; assign the rule calls to _targets, as in _targets = [py_library(...)]")

// starlarkFailure is the one-line, log-safe account of such a BUILD: the code,
// the file relative to the repository and the first line of the error.
func starlarkFailure(code, repoRoot, file string, err error) error {
	if rel, relErr := filepath.Rel(repoRoot, file); relErr == nil {
		file = rel
	}
	// The evaluator's own prefix repeats the file as an absolute path.
	if cause := errors.Unwrap(err); cause != nil {
		err = cause
	}
	first, _, _ := strings.Cut(strings.TrimSpace(err.Error()), "\n")
	return errors.New(logtext.Inert(code + ": " + filepath.ToSlash(file) + ": " + first))
}

// selectedBuildFile is the BUILD file pkg's content came from. A package
// built by hand, not by discovery, has only the generic one.
func selectedBuildFile(pkg discovery.Package) string {
	if pkg.BuildFile != "" {
		return pkg.BuildFile
	}
	return filepath.Join(pkg.Path, "BUILD")
}

// evaluateSelectedBuild gives a package whose selected BUILD file is Starlark
// the commands of its rule, or fails it closed. The file that was classified
// is the file evaluated: evaluating another one (BUILD beside a BUILD_linux)
// would leave the classified file's own lines to run as shell.
//
//	evaluation          the package's commands
//	-----------------   ------------------------------------------------
//	targets declared    generated from the first target
//	no target           none, and EvalError is set (STARLARK_NO_TARGETS)
//	error               none, and EvalError is set (STARLARK_EVAL_FAILED)
//	panic               returned; the caller stops
//
// A package with EvalError fails if it would run.
//
// It reports whether commands were generated, and the failure if any.
func evaluateSelectedBuild(pkg *discovery.Package, repoRoot string, buildContext map[string]interface{}) (bool, error, *starlarkPanic) {
	file := selectedBuildFile(*pkg)
	pkg.IsStarlark = true
	result, err := starlarkeval.EvaluateBuildFile(file, pkg.Path, repoRoot, buildContext)
	var panicked *starlarkeval.PanicError
	if errors.As(err, &panicked) {
		return false, nil, &starlarkPanic{pkg.Name, panicked}
	}
	code := starlarkEvalCode
	if err == nil && len(result.Targets) == 0 {
		code, err = executor.StarlarkNoTargets, errNoTargets
	}
	if err != nil {
		failure := starlarkFailure(code, repoRoot, file, err)
		// IsStarlark stays true, so no later step re-reads the file as
		// shell lines.
		pkg.EvalError = failure.Error()
		pkg.BuildCommands = nil
		return false, failure, nil
	}
	// Use the first target's metadata (most BUILD files have one target).
	t := result.Targets[0]
	pkg.DeclaredSrcs = t.Srcs
	pkg.DeclaredDeps = t.Deps
	pkg.BuildCommands = starlarkeval.GenerateCommands(t)
	return true, nil, nil
}

// evaluateStarlarkBuilds replaces the raw lines of every Starlark BUILD file
// that discovery selected with the commands its rule generates, so that a
// normal build and the clean-checkout consumer check (CI-S26) cannot run the
// same package differently. failed hears about each BUILD that does not
// evaluate.
//
// A file that looks like Starlark is never run as shell because it does not
// evaluate or declares no target: a typo would otherwise turn a declaration
// into a script, which can even pass (issues #24203, #24229).
//
// It returns how many packages took generated commands.
func evaluateStarlarkBuilds(packages []discovery.Package, repoRoot string, ci bool, failed func(name string, err error)) (int, *starlarkPanic) {
	count := 0
	buildContext := starlarkeval.BuildContext(runtime.GOOS, runtime.GOARCH, runtime.NumCPU(), ci, repoRoot)
	for i := range packages {
		pkg := &packages[i]
		if !starlarkeval.IsStarlarkBuild(pkg.BuildContent) {
			continue
		}
		generated, failure, panicked := evaluateSelectedBuild(pkg, repoRoot, buildContext)
		if panicked != nil {
			return count, panicked
		}
		if failure != nil {
			failed(pkg.Name, failure)
		}
		if generated {
			count++
		}
	}
	return count, nil
}

// evaluatePlatformBuilds is the same step for a view that a platform's BUILD
// files were laid over (packagesForPlatform). There the file that supplies the
// commands may be one discovery never classified, such as a BUILD_windows
// beside a shell BUILD. Packages already marked Starlark keep their result.
func evaluatePlatformBuilds(packages []discovery.Package, goos, repoRoot string, ci bool) *starlarkPanic {
	buildContext := starlarkeval.BuildContext(goos, runtime.GOARCH, runtime.NumCPU(), ci, repoRoot)
	for i := range packages {
		pkg := &packages[i]
		if pkg.IsStarlark || !starlarkeval.IsStarlarkBuild(pkg.BuildContent) {
			continue
		}
		if _, _, panicked := evaluateSelectedBuild(pkg, repoRoot, buildContext); panicked != nil {
			return panicked
		}
	}
	return nil
}

// refuseBrokenBuilds reports every package with a BUILD that failed evaluation
// and that the output being written would run, and says whether there was one.
func refuseBrokenBuilds(packages []discovery.Package, wouldRun func(name string) bool) bool {
	refused := false
	for _, pkg := range packages {
		if pkg.EvalError != "" && wouldRun(pkg.Name) {
			refused = true
			io.WriteString(os.Stderr, "Error: not writing a plan that would run "+
				logtext.Inert(pkg.Name)+": "+pkg.EvalError+"\n")
		}
	}
	return refused
}

// hasEvalError says whether the named package is already broken in packages.
func hasEvalError(packages []discovery.Package, name string) bool {
	for _, pkg := range packages {
		if pkg.Name == name {
			return pkg.EvalError != ""
		}
	}
	return false
}

// reportStarlarkPanic reports an evaluation that must stop the run, escaping
// its message, and returns the exit status.
func reportStarlarkPanic(panicked *starlarkPanic) int {
	io.WriteString(os.Stderr, "Error: Starlark eval panicked for "+
		logtext.Inert(panicked.name)+": "+logtext.Inert(panicked.err.Value)+"\n")
	return 2
}
