package cleanconsumers

import (
	"context"
)

// Cleaner empties paths of one checkout of everything git does not track.
type Cleaner interface {
	// Check fails if cleaning paths would lose work: a modified, staged or
	// untracked file that is not ignored.
	Check(ctx context.Context, paths []string) error
	// Clean removes untracked and ignored files from paths and restores the
	// tracked ones.
	Clean(ctx context.Context, paths []string) error
}

// Runner runs one package's BUILD in one checkout.
type Runner interface {
	Run(ctx context.Context, name string) (passed bool, output string)
}

// Checkout is one tree to run consumers in.
type Checkout struct {
	Workspace       *Workspace
	TypeScriptRoots []string // directories that hold TypeScript packages
	Cleaner         Cleaner
	Runner          Runner
}

// Outcome is what became of one consumer.
type Outcome int

const (
	// Passed on the first try.
	Passed Outcome = iota
	// PassedOnRetry failed once and then passed.
	PassedOnRetry
	// NewFailure fails here and not at base, or no base was given.
	NewFailure
	// PreExisting fails here and at base.
	PreExisting
)

// Result is one consumer's run.
type Result struct {
	Name    string
	Outcome Outcome
	Failed  string // the package whose BUILD failed: Name or a prerequisite
	Output  string // that BUILD's output
}

// attempt cleans, builds the non-TypeScript prerequisites, then the
// consumer. It returns the first package that failed, or "".
func (c Checkout) attempt(ctx context.Context, name string) (failed, output string, err error) {
	if err := c.Cleaner.Clean(ctx, c.Workspace.CleanPaths(name, c.TypeScriptRoots)); err != nil {
		return "", "", failure{msgCleaning + name, err}
	}
	for _, next := range append(c.Workspace.Prerequisites(name), name) {
		passed, out := c.Runner.Run(ctx, next)
		// A BUILD killed by cancellation says nothing about the code.
		if ctx.Err() != nil {
			return "", "", ctx.Err()
		}
		if !passed {
			return next, out, nil
		}
	}
	return "", "", nil
}

// twice attempts a consumer, and once more if it fails.
func (c Checkout) twice(ctx context.Context, name string) (failed, output string, retried bool, err error) {
	failed, output, err = c.attempt(ctx, name)
	if err != nil || failed == "" {
		return failed, output, false, err
	}
	failed, output, err = c.attempt(ctx, name)
	return failed, output, true, err
}

// check refuses, before anything is removed, a checkout with work in the way.
func (c Checkout) check(ctx context.Context, names []string) error {
	var all []string
	seen := map[string]bool{}
	for _, name := range names {
		for _, p := range c.Workspace.CleanPaths(name, c.TypeScriptRoots) {
			if !seen[p] {
				seen[p] = true
				all = append(all, p)
			}
		}
	}
	return c.Cleaner.Check(ctx, all)
}

// Run runs the named consumers one at a time. base, when not nil, is a
// second checkout at the base revision: a consumer that fails here is run
// there the same way, to tell a new failure from an old one.
//
// An error means the question could not be answered (a tree that could not
// be checked or cleaned, a cancelled run). The results so far are returned
// with it. progress, when not nil, hears each result as it lands.
func Run(ctx context.Context, head Checkout, base *Checkout, names []string, progress func(Result)) ([]Result, error) {
	if len(names) == 0 {
		return nil, nil
	}
	if err := head.check(ctx, names); err != nil {
		return nil, failure{msgRefuseHead, err}
	}
	if base != nil {
		var atBase []string
		for _, name := range names {
			if base.Workspace.consumer(name) {
				atBase = append(atBase, name)
			}
		}
		if len(atBase) > 0 {
			if err := base.check(ctx, atBase); err != nil {
				return nil, failure{msgRefuseBase, err}
			}
		}
	}
	var results []Result
	for _, name := range names {
		failed, output, retried, err := head.twice(ctx, name)
		if err != nil {
			return results, err
		}
		result := Result{Name: name, Failed: failed, Output: output}
		switch {
		case failed == "" && retried:
			result.Outcome = PassedOnRetry
		case failed == "":
			result.Outcome = Passed
		default:
			result.Outcome = NewFailure
			// A consumer the base does not have cannot have failed there.
			if base != nil && base.Workspace.consumer(name) {
				before, _, _, err := base.twice(ctx, name)
				if err != nil {
					return results, failure{msgBaseline, err}
				}
				if before != "" {
					result.Outcome = PreExisting
				}
			}
		}
		results = append(results, result)
		if progress != nil {
			progress(result)
		}
	}
	return results, nil
}
