package cleanconsumers

import (
	"bytes"
	"context"
	"errors"
	"io/fs"
	"path/filepath"
	"strconv"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitexec"
)

// GitTree is one checkout as git sees it, through the hardened git the
// composer resolved.
type GitTree struct {
	Git  gitexec.Git
	Root string
}

func (t GitTree) run(ctx context.Context, subcommand string, args ...string) ([]byte, error) {
	cmd := t.Git.CommandContext(ctx, t.Root, subcommand, args...)
	var out, errs bytes.Buffer
	cmd.Stdout, cmd.Stderr = &out, &errs
	if err := cmd.Run(); err != nil {
		return nil, failure{"git " + subcommand + ": " + strings.TrimSpace(errs.String()), err}
	}
	return out.Bytes(), nil
}

// literal turns paths into pathspecs that match only themselves. It refuses
// an empty list, because "git clean" with no path cleans everything, and any
// path that is not strictly inside the checkout.
func literal(paths []string) ([]string, error) {
	if len(paths) == 0 {
		return nil, errors.New(msgNoPaths)
	}
	specs := make([]string, 0, len(paths))
	for _, p := range paths {
		native := filepath.FromSlash(p)
		if !filepath.IsLocal(native) || filepath.Clean(native) == "." {
			return nil, errors.New(strconv.Quote(p) + msgOutsidePath)
		}
		specs = append(specs, ":(literal)"+p)
	}
	return specs, nil
}

// flagged splits the index entries under specs by the flags that hide local
// edits from git status. "git ls-files -v" tags them:
//
//	a lowercase letter   assume-unchanged: git is told not to look
//	S                    skip-worktree: how a sparse checkout leaves files out
func (t GitTree) flagged(ctx context.Context, specs []string) (assumed []string, skipped map[string]bool, err error) {
	out, err := t.run(ctx, "ls-files", append([]string{"-v", "-z", "--"}, specs...)...)
	if err != nil {
		return nil, nil, err
	}
	skipped = map[string]bool{}
	for _, entry := range nulList(out) {
		tag, path, _ := strings.Cut(entry, " ")
		switch {
		case tag != strings.ToUpper(tag):
			assumed = append(assumed, path)
		case tag == "S":
			skipped[path] = true
		}
	}
	return assumed, skipped, nil
}

func nulList(out []byte) []string {
	if len(out) == 0 {
		return nil
	}
	return strings.Split(strings.TrimRight(string(out), "\x00"), "\x00")
}

// Check implements Cleaner.
func (t GitTree) Check(ctx context.Context, paths []string) error {
	specs, err := literal(paths)
	if err != nil {
		return err
	}
	out, err := t.run(ctx, "status", append([]string{"--porcelain", "-z", "--untracked-files=all", "--"}, specs...)...)
	if err != nil {
		return err
	}
	if entries := nulList(out); len(entries) > 0 {
		return errors.New(strconv.Itoa(len(entries)) + msgDirty + strconv.Quote(entries[0]))
	}
	// An assume-unchanged file may hold edits that status does not show and
	// that Clean would revert.
	assumed, _, err := t.flagged(ctx, specs)
	if err != nil {
		return err
	}
	if len(assumed) > 0 {
		return errors.New(strconv.Itoa(len(assumed)) + msgAssumed + strconv.Quote(assumed[0]))
	}
	return nil
}

// Clean implements Cleaner:
//
//	git clean -ffdx      every untracked file, ignored ones and nested
//	                     repositories included
//	git restore          every tracked file a BUILD may have rewritten
//	                     (npm updating a lock file, say)
func (t GitTree) Clean(ctx context.Context, paths []string) error {
	specs, err := literal(paths)
	if err != nil {
		return err
	}
	if _, err := t.run(ctx, "clean", append([]string{"-ffdx", "-q", "--"}, specs...)...); err != nil {
		return err
	}
	// Restore only what differs, by name, and never a skip-worktree file: a
	// restore of the whole directory would write over one.
	_, skipped, err := t.flagged(ctx, specs)
	if err != nil {
		return err
	}
	var changed []string
	seen := map[string]bool{}
	for _, query := range [][]string{
		{"ls-files", "-z", "--modified", "--deleted"},                     // worktree against index
		{"diff", "--cached", "--name-only", "--no-renames", "-z", "HEAD"}, // index against HEAD
	} {
		out, err := t.run(ctx, query[0], append(append(query[1:], "--"), specs...)...)
		if err != nil {
			return err
		}
		for _, path := range nulList(out) {
			if !skipped[path] && !seen[path] {
				seen[path] = true
				changed = append(changed, ":(literal)"+path)
			}
		}
	}
	// In batches, so a long list does not overflow the command line.
	for len(changed) > 0 {
		n := min(len(changed), restoreBatch)
		if _, err := t.run(ctx, "restore", append([]string{"--source=HEAD", "--staged", "--worktree", "--"}, changed[:n]...)...); err != nil {
			return err
		}
		changed = changed[n:]
	}
	return nil
}

// restoreBatch bounds the paths of one "git restore".
const restoreBatch = 100

// Commit returns the commit a revision names.
func (t GitTree) Commit(ctx context.Context, rev string) (string, error) {
	out, err := t.run(ctx, "rev-parse", "--verify", "--end-of-options", rev+"^{commit}")
	return strings.TrimSpace(string(out)), err
}

// MergeBase returns where HEAD and base parted, or base's own commit when
// they share no history: the revision the change list is measured from.
func (t GitTree) MergeBase(ctx context.Context, base string) (string, error) {
	commit, err := t.Commit(ctx, base)
	if err != nil {
		return "", err
	}
	out, err := t.run(ctx, "merge-base", commit, "HEAD")
	if err != nil {
		return commit, nil
	}
	return strings.TrimSpace(string(out)), nil
}

// ReadAt returns a file's content at a commit. A path the commit does not
// have is fs.ErrNotExist. Anything but a regular file of at most maxBytes,
// or a blob a partial clone does not hold, is an error.
func (t GitTree) ReadAt(ctx context.Context, rev, path string, maxBytes int) ([]byte, error) {
	out, err := t.run(ctx, "ls-tree", "-z", rev, "--", ":(literal)"+path)
	if err != nil {
		return nil, err
	}
	if len(out) == 0 {
		return nil, fs.ErrNotExist
	}
	// "<mode> <type> <object>\t<path>\x00"
	fields := strings.Fields(string(out))
	if len(fields) < 3 || (fields[0] != "100644" && fields[0] != "100755") {
		return nil, errors.New(strconv.Quote(path) + msgNotRegular + rev)
	}
	size, err := t.run(ctx, "cat-file", "-s", fields[2])
	if err != nil {
		return nil, err
	}
	if n, err := strconv.Atoi(strings.TrimSpace(string(size))); err != nil || n > maxBytes {
		return nil, errors.New(strconv.Quote(path) + msgTooLarge + rev)
	}
	return t.run(ctx, "cat-file", "blob", fields[2])
}
