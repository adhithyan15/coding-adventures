package main

// The clean-checkout consumer check (CI-S26, -clean-consumers): the wiring
// between the pure packages internal/entrychange and internal/cleanconsumers
// and this checkout. Everything that reaches the host is assembled here.
//
//	diff ─▶ entrychange.Detect ─▶ triggered packages
//	                                   │
//	discovery + resolver ─▶ Workspace ─┴▶ Select ─▶ Run ─▶ Report
//	                                                 │
//	                               GitTree (clean) + executor (BUILD)
//
// The mode deletes files, so it runs only when -clean-consumers asks for it.
// With -dry-run it selects, reports and touches nothing.

import (
	"context"
	"crypto/rand"
	"encoding/json"
	"errors"
	"io"
	"io/fs"
	"os"
	"os/signal"
	"path"
	"path/filepath"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"syscall"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/buildfile"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/cleanconsumers"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/entrychange"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/executor"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitexec"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/logtext"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/plan"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/resolver"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/validator"
)

const defaultConsumerWeights = "code/specs/data/ci-package-durations.json"

// Every sentence this file and the flag checks in main print (no fmt:
// KILN18 §3.5.1).
const (
	msgConsumerError     = "Error: "
	msgConsumerReport    = "Error: -consumer-report: "
	msgConsumerShard     = "-consumer-shard wants i/n with 1 <= i <= n, got "
	msgConsumerSeed      = "-consumer-sample-seed wants digits only, got "
	msgConsumerBuild     = "evaluating the BUILD of "
	msgConsumerChanged   = "Consumers of changed entry points."
	msgConsumerFull      = "Full run: every TypeScript BUILD with an in-repo dependency."
	msgConsumerNoChanges = "cannot list the changes: "
	msgConsumerBaseline  = "-consumer-baseline-root: "
	msgBaselineIsHead    = "it is the checkout under test"
	msgBaselineCommit    = "it is at "
	msgBaselineNotTop    = " is not the top level of a worktree (git does not use a .git of its own there)"
	msgConsumerExclusive = "Error: -clean-consumers cannot be combined with -force, plan, export or language-detection modes.\n"
	msgConsumerNeedsMode = " is only valid with -clean-consumers.\n"
)

// typescriptRoots are the directories whose immediate children are
// TypeScript packages.
var typescriptRoots = []string{"code/packages/typescript", "code/programs/typescript"}

// consumerOptions are the flags of the mode, as parsed.
type consumerOptions struct {
	all          bool
	dryRun       bool
	seed         string
	capCount     int
	budget       int
	shard        string
	baselineRoot string
	report       string
	diffBase     string
	weights      string
	timeout      time.Duration
}

var digitsRe = regexp.MustCompile(`^[0-9]+$`)

func parseConsumerShard(value string) (index, count int, err error) {
	if value == "" {
		return 0, 0, nil
	}
	left, right, ok := strings.Cut(value, "/")
	if ok && digitsRe.MatchString(left) && digitsRe.MatchString(right) {
		index, _ = strconv.Atoi(left)
		count, _ = strconv.Atoi(right)
		if index >= 1 && index <= count {
			return index, count, nil
		}
	}
	return 0, 0, errors.New(msgConsumerShard + strconv.Quote(value))
}

// runCleanConsumers runs the mode and returns the exit status (0, 1 or 2;
// see cleanconsumers.Report.ExitCode).
func runCleanConsumers(repoRoot string, git gitexec.Git, o consumerOptions, out, errs io.Writer) int {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	report, err := cleanConsumers(ctx, repoRoot, git, o, out, errs)
	if err != nil {
		report.Incomplete = err.Error()
		io.WriteString(errs, msgConsumerError+logtext.Inert(err.Error())+"\n")
	}
	text := report.Markdown()
	io.WriteString(out, hostLogGuard(os.Getenv, rand.Reader).Block(text))
	if o.report != "" {
		if err := replacedFiles(repoRoot, 0o644)(o.report, []byte(text)); err != nil {
			io.WriteString(errs, msgConsumerReport+logtext.Inert(err.Error())+"\n")
			return 2
		}
	}
	return report.ExitCode()
}

// consumerWorkspace is one checkout's packages and graph.
type consumerWorkspace struct {
	workspace *cleanconsumers.Workspace
	builds    map[string]discovery.Package
	broken    map[string]error // BUILDs that could not be evaluated
}

// loadConsumerWorkspace discovers a checkout's packages and resolves their
// graph. TypeScript directories with a package.json but no BUILD join the
// graph as well, so that a chain of dependents is not cut at one of them.
// removed names directories the change deleted a manifest from, which the
// graph must still know to find who pointed at them.
func loadConsumerWorkspace(repoRoot string, weights *plan.ShardWeights, removed []string) (consumerWorkspace, []entrychange.Package, error) {
	var none consumerWorkspace
	packages, err := discovery.DiscoverPackages(filepath.Join(repoRoot, "code"))
	if err != nil {
		return none, nil, err
	}
	// A BUILD that cannot be evaluated must not be run from its source
	// lines. It matters only if the run would execute it, which is not known
	// until consumers are selected, so remember it.
	broken := map[string]error{}
	if _, panicked := evaluateStarlarkBuilds(packages, repoRoot, os.Getenv("CI") != "", func(name string, err error) {
		broken[name] = err
	}); panicked != nil {
		return none, nil, errors.New(msgConsumerBuild + panicked.name + ": " + panicked.err.Value)
	}
	builds := map[string]discovery.Package{}
	byDir := map[string]string{}
	for _, pkg := range packages {
		// A TypeScript BUILD also declares edges of the graph, so without it
		// the selection itself cannot be trusted.
		if err := broken[pkg.Name]; err != nil && pkg.Language == cleanconsumers.TypeScript {
			return none, nil, errors.New(msgConsumerBuild + pkg.Name + ": " + err.Error())
		}
		rel, err := filepath.Rel(repoRoot, pkg.Path)
		if err != nil {
			return none, nil, err
		}
		builds[pkg.Name] = pkg
		byDir[filepath.ToSlash(rel)] = pkg.Name
	}

	manifests := map[string][]byte{} // TypeScript directory -> package.json
	for _, root := range typescriptRoots {
		entries, err := os.ReadDir(filepath.Join(repoRoot, filepath.FromSlash(root)))
		if errors.Is(err, fs.ErrNotExist) {
			continue
		} else if err != nil {
			return none, nil, err
		}
		for _, entry := range entries {
			dir := root + "/" + entry.Name()
			if !entry.IsDir() {
				continue
			}
			data, err := buildfile.Read(repoRoot, dir+"/package.json", buildfile.MaxBytes)
			if errors.Is(err, fs.ErrNotExist) {
				// A link to nothing is a manifest that cannot be read, not a
				// directory without one.
				if _, lerr := os.Lstat(filepath.Join(repoRoot, filepath.FromSlash(dir), "package.json")); lerr != nil {
					continue
				}
			}
			// Unreadable (too large, not a regular file, a link out): keep the
			// directory with no content, so the detector sees it and reports it.
			if err != nil {
				data = nil
			}
			manifests[dir] = data
		}
	}
	dirs := append([]string(nil), removed...)
	for dir := range manifests {
		dirs = append(dirs, dir)
	}
	sort.Strings(dirs)
	all := packages
	var typescript []entrychange.Package
	seen := map[string]bool{}
	for _, dir := range dirs {
		if seen[dir] {
			continue
		}
		seen[dir] = true
		name, ok := byDir[dir]
		if !ok {
			name = typescriptPackageName(dir)
			byDir[dir] = name
			all = append(all, discovery.Package{
				Name: name, Path: filepath.Join(repoRoot, filepath.FromSlash(dir)),
				Language: cleanconsumers.TypeScript, Root: repoRoot,
			})
		}
		typescript = append(typescript, entrychange.Package{Name: name, Dir: dir})
	}

	graph, _, err := resolver.ResolveWithTestTriggersAgainst(repoRoot, validator.DiskFiles(repoRoot), all, all)
	if err != nil {
		return none, nil, err
	}
	// The resolver matches dependencies by name. A renamed or deleted library
	// is still pointed at by path, so add the file: edges too.
	edges := graphEdges(graph)
	for dir, data := range manifests {
		for _, target := range fileTargets(dir, data) {
			if name, ok := byDir[target]; ok {
				edges = append(edges, [2]string{name, byDir[dir]})
			}
		}
	}

	fallback := typicalSeconds(weights)
	nodes := make([]cleanconsumers.Package, 0, len(all))
	for _, pkg := range all {
		rel, err := filepath.Rel(repoRoot, pkg.Path)
		if err != nil {
			return none, nil, err
		}
		node := cleanconsumers.Package{
			Name: pkg.Name, Dir: filepath.ToSlash(rel), Language: pkg.Language,
			// A broken BUILD is still one: it must be selected to be refused.
			HasBuild: len(pkg.BuildCommands) > 0 || pkg.EvalError != "", Weight: fallback,
		}
		if seconds, ok := weights.Durations[pkg.Name]; ok {
			node.Weight = seconds
		}
		nodes = append(nodes, node)
	}
	return consumerWorkspace{cleanconsumers.NewWorkspace(nodes, edges), builds, broken}, typescript, nil
}

// runnable fails if running any of the consumers would execute a BUILD that
// could not be evaluated.
func (w consumerWorkspace) runnable(consumers []string) error {
	for _, consumer := range consumers {
		for _, name := range append(w.workspace.Prerequisites(consumer), consumer) {
			if err := w.broken[name]; err != nil {
				return errors.New(msgConsumerBuild + name + ": " + err.Error())
			}
		}
	}
	return nil
}

// typescriptPackageName names a directory below a TypeScript root as
// discovery would.
func typescriptPackageName(dir string) string {
	if strings.HasPrefix(dir, "code/programs/") {
		return "typescript/programs/" + path.Base(dir)
	}
	return "typescript/" + path.Base(dir)
}

// fileTargets returns the directories a manifest's file: dependencies name.
func fileTargets(dir string, manifest []byte) []string {
	var sections map[string]json.RawMessage
	if json.Unmarshal(manifest, &sections) != nil {
		return nil
	}
	var targets []string
	for _, field := range []string{"dependencies", "devDependencies", "optionalDependencies", "peerDependencies"} {
		var dependencies map[string]any
		if json.Unmarshal(sections[field], &dependencies) != nil {
			continue
		}
		for _, value := range dependencies {
			spec, _ := value.(string)
			if target, ok := strings.CutPrefix(spec, "file:"); ok {
				targets = append(targets, path.Join(dir, target))
			}
		}
	}
	return targets
}

// typicalSeconds is the median measured TypeScript duration, the weight of a
// package the file has not measured.
func typicalSeconds(weights *plan.ShardWeights) float64 {
	var seconds []float64
	for name, value := range weights.Durations {
		if strings.HasPrefix(name, cleanconsumers.TypeScript+"/") {
			seconds = append(seconds, value)
		}
	}
	if len(seconds) == 0 {
		return 1
	}
	sort.Float64s(seconds)
	return seconds[len(seconds)/2]
}

// buildRunner runs a discovered package's BUILD.
type buildRunner map[string]discovery.Package

func (r buildRunner) Run(_ context.Context, name string) (bool, string) {
	result := executor.RunPackage(r[name])
	return result.Status == "built", result.Stdout + result.Stderr
}

func consumerCheckout(root string, git gitexec.Git, w consumerWorkspace) cleanconsumers.Checkout {
	return cleanconsumers.Checkout{
		Workspace:       w.workspace,
		TypeScriptRoots: typescriptRoots,
		Cleaner:         cleanconsumers.GitTree{Git: git, Root: root},
		Runner:          buildRunner(w.builds),
	}
}

func cleanConsumers(ctx context.Context, repoRoot string, git gitexec.Git, o consumerOptions, out, errs io.Writer) (cleanconsumers.Report, error) {
	report := cleanconsumers.Report{Mode: msgConsumerChanged, Executed: !o.dryRun}
	if o.all {
		report.Mode = msgConsumerFull
	}
	index, count, err := parseConsumerShard(o.shard)
	if err != nil {
		return report, err
	}
	if count > 0 {
		report.Mode += " Shard " + strconv.Itoa(index) + " of " + strconv.Itoa(count) + "."
	}
	if !digitsRe.MatchString(o.seed) {
		return report, errors.New(msgConsumerSeed + strconv.Quote(o.seed))
	}
	weightsPath := o.weights
	if weightsPath == "" {
		weightsPath = defaultConsumerWeights
	}
	if !filepath.IsAbs(weightsPath) {
		weightsPath = filepath.Join(repoRoot, filepath.FromSlash(weightsPath))
	}
	weights, err := plan.LoadShardWeights(weightsPath, boundedFiles(repoRoot))
	if err != nil {
		return report, err
	}

	tree := cleanconsumers.GitTree{Git: git, Root: repoRoot}
	var changes []entrychange.Change
	var removed []string
	mergeBase := ""
	if !o.all || o.baselineRoot != "" {
		log := hostLogGuard(os.Getenv, rand.Reader).Writer(errs)
		files, statuses, err := detectChanges(newChangeSource(git, repoRoot, log), repoRoot, o.diffBase)
		if err != nil {
			return report, errors.New(msgConsumerNoChanges + err.Error())
		}
		if mergeBase, err = tree.MergeBase(ctx, o.diffBase); err != nil {
			return report, err
		}
		for _, file := range files {
			status := byte('M') // anything unrecognised is a modification
			if s := statuses[file]; s == 'A' || s == 'D' {
				status = s
			}
			changes = append(changes, entrychange.Change{Path: file, Status: status})
			dir := path.Dir(file)
			for _, root := range typescriptRoots {
				if status == 'D' && path.Base(file) == "package.json" && path.Dir(dir) == root {
					removed = append(removed, dir)
				}
			}
		}
	}

	head, typescript, err := loadConsumerWorkspace(repoRoot, weights, removed)
	if err != nil {
		return report, err
	}
	var triggered []string
	if !o.all {
		read := func(rev, file string) ([]byte, error) {
			return tree.ReadAt(ctx, rev, file, buildfile.MaxBytes)
		}
		report.Triggers = entrychange.Detect(changes, typescript, mergeBase, "HEAD", read)
		for _, trigger := range report.Triggers {
			triggered = append(triggered, trigger.Package)
		}
	}
	report.Selection, err = cleanconsumers.Select(head.workspace, triggered, cleanconsumers.Options{
		All: o.all, Seed: o.seed, Cap: o.capCount, Budget: float64(o.budget),
		ShardIndex: index, ShardCount: count,
	})
	if err != nil {
		return report, err
	}
	if o.dryRun || len(report.Selection.Selected) == 0 {
		return report, nil
	}
	if err := head.runnable(report.Selection.Selected); err != nil {
		return report, err
	}

	var base *cleanconsumers.Checkout
	if o.baselineRoot != "" {
		checkout, err := baselineCheckout(ctx, repoRoot, o.baselineRoot, mergeBase, git, weights, report.Selection.Selected)
		if err != nil {
			return report, errors.New(msgConsumerBaseline + err.Error())
		}
		base = &checkout
		report.Baseline = true
	}

	executor.CommandTimeout = o.timeout
	executor.RootContext = ctx
	defer func() { executor.RootContext = nil }()

	guard := hostLogGuard(os.Getenv, rand.Reader)
	report.Results, err = cleanconsumers.Run(ctx, consumerCheckout(repoRoot, git, head), base, report.Selection.Selected,
		func(r cleanconsumers.Result) {
			verdict := [...]string{"passed", "passed on retry", "NEW FAILURE", "pre-existing failure"}[r.Outcome]
			io.WriteString(out, logtext.Inert(r.Name+": "+verdict)+"\n")
			if r.Failed != "" {
				io.WriteString(out, guard.Block(r.Output))
			}
		})
	return report, err
}

// ownsGitDir says whether the git directory git uses in root is the one root's
// own .git names: the directory itself, or what a worktree's .git file points
// to. A .git that is merely there is not enough. Git passes over an empty .git
// directory and answers from the repository above.
func ownsGitDir(ctx context.Context, git gitexec.Git, root string) bool {
	own := filepath.Join(root, ".git")
	info, err := os.Lstat(own)
	// Only the two forms git writes. A link to a "gitdir:" file is refused.
	if err != nil || !(info.IsDir() || info.Mode().IsRegular()) {
		return false
	}
	if !info.IsDir() {
		data, err := buildfile.Read(root, ".git", buildfile.MaxBytes)
		if err != nil {
			return false
		}
		target, ok := strings.CutPrefix(strings.TrimRight(string(data), "\r\n"), "gitdir: ")
		if !ok {
			return false
		}
		own = filepath.FromSlash(target)
		if !filepath.IsAbs(own) {
			own = filepath.Join(root, own)
		}
	}
	output, err := git.CommandContext(ctx, root, "rev-parse", "--absolute-git-dir").Output()
	if err != nil {
		return false
	}
	used, err := os.Stat(strings.TrimRight(string(output), "\r\n"))
	if err != nil {
		return false
	}
	named, err := os.Stat(own)
	return err == nil && os.SameFile(used, named)
}

// baselineCheckout prepares the second tree. It must be another directory,
// at the merge base: the head itself, or any other commit, would call new
// failures old.
func baselineCheckout(ctx context.Context, repoRoot, baselineRoot, mergeBase string, git gitexec.Git, weights *plan.ShardWeights, selected []string) (cleanconsumers.Checkout, error) {
	var none cleanconsumers.Checkout
	root, err := filepath.Abs(baselineRoot)
	if err != nil {
		return none, err
	}
	headInfo, err := os.Stat(repoRoot)
	if err != nil {
		return none, err
	}
	baseInfo, err := os.Stat(root)
	if err != nil {
		return none, err
	}
	if os.SameFile(headInfo, baseInfo) {
		return none, errors.New(msgBaselineIsHead)
	}
	// Anything below a checkout answers git as that checkout does, and would
	// then be cleaned in its place. (git rev-parse --show-toplevel cannot
	// tell: gitexec's --work-tree=. makes it answer with the directory.)
	if !ownsGitDir(ctx, git, root) {
		return none, errors.New(strconv.Quote(baselineRoot) + msgBaselineNotTop)
	}
	commit, err := cleanconsumers.GitTree{Git: git, Root: root}.Commit(ctx, "HEAD")
	if err != nil {
		return none, err
	}
	if commit != mergeBase {
		return none, errors.New(msgBaselineCommit + commit + ", not at the merge base " + mergeBase)
	}
	w, _, err := loadConsumerWorkspace(root, weights, nil)
	if err != nil {
		return none, err
	}
	// Only what the base has can be run there.
	var there []string
	for _, name := range selected {
		if _, ok := w.builds[name]; ok {
			there = append(there, name)
		}
	}
	if err := w.runnable(there); err != nil {
		return none, err
	}
	return consumerCheckout(root, git, w), nil
}
