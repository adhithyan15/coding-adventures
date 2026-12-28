package main

// Type changes: the filesystem half of a change's kind
// ====================================================
//
// The source-control port reports three kinds of change: added, modified
// and deleted (KILN19 §2). Git also knows a fourth, T, "type changed": a
// regular file that became a symlink, or a submodule, or the reverse. The
// port leaves it out on purpose, because not every store has it, and the
// git adapter reports a T as Modified.
//
// The classifier (internal/gitdiff.ClassifyChangedFiles) lets a modified
// metadata file (a changelog, a capability manifest) or a cleared BUILD
// front stay package-local: the package rebuilds, its dependents do not.
// That is right for an edit of a file's contents. It is not right for a
// file that is now a symlink: a dependent that packages the file could find
// it dangling. Git's T used to keep such a change propagating.
//
// So the host checks the checked-out tree itself. A path the port calls
// Modified is vetoed to gitdiff.StatusOrdinary, exactly as the marker and
// BUILD-front vetoes are, unless its work-tree entry is shown to be a
// regular file. Anything the host cannot show (the entry is missing, or
// Lstat fails for any other reason) is vetoed too: the veto only adds work,
// so not knowing must not keep a change package-local.
//
//	port says    work tree has          status the classifier sees
//	---------    -------------------    --------------------------
//	Modified     a regular file         M   (may stay local)
//	Modified     a symlink              !   (ordinary: propagates)
//	Modified     a directory            !   (a submodule, say)
//	Modified     nothing (sparse, or    !   (ordinary: nothing shows it is
//	             removed but not            a plain file)
//	             committed)
//	Modified     unreadable (Lstat      !   (ordinary, likewise)
//	             fails: permissions,
//	             a name too long, …)
//	anything     anything               unchanged
//	else
//
// Compared with git's T this is a little stricter in one case and a
// little looser in another, and both are safe: a symlink whose target was
// edited (git: M) now propagates, and a symlink that became a regular file
// (git: T) may stay local, since it is a plain file in the tree being
// built. A regular file that became a symlink or a submodule, the case the
// rule exists for, propagates as before.
//
// Nothing is read unless a path's status is exactly M, and then only its
// own directory entry (Lstat, which does not follow links).

import (
	"os"
	"path/filepath"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitdiff"
)

// modifiedNonRegular returns the changed paths with status M whose work-tree
// entry is not shown to be a regular file: it is something else, it is
// missing, or Lstat fails. A nil result means none.
func modifiedNonRegular(changed []string, statuses gitdiff.ChangeStatuses, repoRoot string) map[string]bool {
	var vetoed map[string]bool
	for _, path := range changed {
		if !statuses.Modified(path) {
			continue
		}
		info, err := os.Lstat(filepath.Join(repoRoot, filepath.FromSlash(path)))
		if err == nil && info.Mode().IsRegular() {
			continue
		}
		if vetoed == nil {
			vetoed = map[string]bool{}
		}
		vetoed[path] = true
	}
	return vetoed
}
