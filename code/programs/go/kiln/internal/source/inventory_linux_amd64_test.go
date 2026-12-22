//go:build linux && amd64

package source

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"syscall"
	"testing"
	"time"
)

func TestInventorySourceCompatibilityMethods(t *testing.T) {
	root := t.TempDir()
	if err := os.WriteFile(filepath.Join(root, "BUILD"), []byte("kiln 1\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	i, err := OpenInventory(root)
	if err != nil {
		t.Fatal(err)
	}
	defer i.Close()
	f, err := i.Open("BUILD")
	if err != nil {
		t.Fatal(err)
	}
	b, err := io.ReadAll(f)
	f.Close()
	if err != nil || string(b) != "kiln 1\n" {
		t.Fatalf("Open bytes=%q err=%v", b, err)
	}
	if revision, err := i.Revision(); err != nil || revision != "" {
		t.Fatalf("Revision=(%q,%v)", revision, err)
	}
	if changed, known, err := i.Changed("anything"); err != nil || known || changed != nil {
		t.Fatalf("Changed=(%q,%t,%v)", changed, known, err)
	}
}

func TestInventoryEntryModesAndFreezeRefusals(t *testing.T) {
	for _, tc := range []struct {
		typ  uint32
		want fs.FileMode
	}{
		{syscall.S_IFDIR, fs.ModeDir}, {syscall.S_IFLNK, fs.ModeSymlink}, {syscall.S_IFIFO, fs.ModeNamedPipe},
		{syscall.S_IFSOCK, fs.ModeSocket}, {syscall.S_IFCHR, fs.ModeDevice | fs.ModeCharDevice}, {syscall.S_IFBLK, fs.ModeDevice},
	} {
		if got := fileMode(tc.typ); got.Type() != tc.want.Type() {
			t.Fatalf("fileMode(%#x) type=%v want=%v", tc.typ, got.Type(), tc.want.Type())
		}
	}
	root := t.TempDir()
	name := filepath.Join(root, "input")
	if err := os.WriteFile(name, []byte("four"), 0o600); err != nil {
		t.Fatal(err)
	}
	i, err := OpenInventory(root)
	if err != nil {
		t.Fatal(err)
	}
	defer i.Close()
	e, _ := i.Entry("input")
	wrong := e
	wrong.Ino++
	if _, err := i.FreezeRegular("input", wrong, 10); err == nil {
		t.Fatal("wrong inventory identity admitted")
	}
	wrongType := e
	wrongType.Mode = fs.ModeSymlink
	if _, err := i.FreezeRegular("input", wrongType, 10); err == nil {
		t.Fatal("non-regular inventory entry admitted")
	}
	if _, err := i.FreezeRegular("input", e, 2); err == nil {
		t.Fatal("over-limit input admitted")
	}
	if _, err := i.FreezeRegular("../input", e, 10); err == nil {
		t.Fatal("traversal path admitted")
	}
	if err := os.Remove(name); err != nil {
		t.Fatal(err)
	}
	if _, err := i.FreezeRegular("input", e, 10); err == nil {
		t.Fatal("missing input admitted")
	}
}

func TestInventoryFilesMatchFolderAndKeepSpecialsSeparate(t *testing.T) {
	root := t.TempDir()
	write := func(name, text string) {
		t.Helper()
		p := filepath.Join(root, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	write("BUILD", "marker")
	write("src/a.go", "package a")
	write(".build/cache", "ignored by planner only")
	write("pkg/nested/BUILD", "marker")
	write("pkg/nested/file", "nested")
	write(".git", "ordinary N1 file") // only a .git directory is special-cased by N1
	if err := os.MkdirAll(filepath.Join(root, ".gitdir"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.MkdirAll(filepath.Join(root, ".git", "objects"), 0o755); err == nil {
		t.Fatal(".git regular file unexpectedly became a directory")
	}
	if err := os.Symlink("src/a.go", filepath.Join(root, "src/link.go")); err != nil {
		t.Fatal(err)
	}
	if err := syscall.Mkfifo(filepath.Join(root, "src", "pipe"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, IgnoreFile), []byte("ignored/**\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	write("ignored/not-listed", "ignored")

	folder := NewFolder(root)
	gotFolder, err := folder.Files("", nil)
	if err != nil {
		t.Fatal(err)
	}
	inventory, err := OpenInventory(root)
	if err != nil {
		t.Fatal(err)
	}
	defer inventory.Close()
	gotInventory, err := inventory.Files("", nil)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(gotInventory, gotFolder) {
		t.Fatalf("inventory differs from N1 Folder.Files:\n got %q\nwant %q", gotInventory, gotFolder)
	}
	if !containsString(gotInventory, ".git") {
		t.Fatalf("regular .git entry missing from N1 inventory: %q", gotInventory)
	}
	if containsString(gotInventory, "src/pipe") {
		t.Fatalf("FIFO leaked into N1 files: %q", gotInventory)
	}
	special, err := inventory.SpecialFiles("src", []string{"**"})
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(special, []string{"src/pipe"}) {
		t.Fatalf("special side list = %q", special)
	}
}

func TestInventoryMetadataBudgetExactBoundsAndOneOver(t *testing.T) {
	t.Run("entries", func(t *testing.T) {
		limits := inventoryMetadataLimits{entries: 1, pathBytes: 20, components: 4}
		budget := inventoryMetadataBudget{}
		if err := budget.charge("", "a", limits); err != nil {
			t.Fatalf("exact entry limit refused: %v", err)
		}
		if err := budget.charge("", "b", limits); err == nil {
			t.Fatal("entry one-over admitted")
		}
	})
	t.Run("relative-path-bytes", func(t *testing.T) {
		limits := inventoryMetadataLimits{entries: 2, pathBytes: 3, components: 2}
		budget := inventoryMetadataBudget{}
		if err := budget.charge("a", "b", limits); err != nil {
			t.Fatalf("exact path-byte limit refused: %v", err)
		}
		if err := budget.charge("", "x", limits); err == nil {
			t.Fatal("path-byte one-over admitted")
		}
	})
	t.Run("components", func(t *testing.T) {
		limits := inventoryMetadataLimits{entries: 2, pathBytes: 20, components: 2}
		budget := inventoryMetadataBudget{}
		if err := budget.charge("a", "b", limits); err != nil {
			t.Fatalf("exact component limit refused: %v", err)
		}
		if err := budget.charge("a/b", "c", limits); err == nil {
			t.Fatal("component one-over admitted")
		}
	})
}

func TestInventoryBatchesLargeDirectoryAndKeepsN1Ordering(t *testing.T) {
	root := t.TempDir()
	for index := 299; index >= 0; index-- {
		name := filepath.Join(root, fmt.Sprintf("file-%03d", index))
		if err := os.WriteFile(name, []byte("x"), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	folder := NewFolder(root)
	want, err := folder.Files("", nil)
	if err != nil {
		t.Fatal(err)
	}
	inventory, err := OpenInventory(root)
	if err != nil {
		t.Fatal(err)
	}
	defer inventory.Close()
	got, err := inventory.Files("", nil)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("batched inventory order differs from N1:\n got %q\nwant %q", got, want)
	}
}

func TestInventoryChargesIgnoredRawEntriesBeforeFiltering(t *testing.T) {
	rootPath := t.TempDir()
	if err := os.WriteFile(filepath.Join(rootPath, IgnoreFile), []byte("ignored.txt\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(rootPath, "ignored.txt"), []byte("ignored"), 0o600); err != nil {
		t.Fatal(err)
	}
	newInventory := func() (*Inventory, []string, int) {
		fd, openErr := openDirectoryPath(rootPath)
		if openErr != nil {
			t.Fatal(openErr)
		}
		walkFD, openErr := openDirectoryPath(rootPath)
		if openErr != nil {
			t.Fatal(openErr)
		}
		i := &Inventory{root: os.NewFile(uintptr(fd), rootPath), entries: map[string]Entry{}}
		patterns, readErr := i.readIgnore()
		if readErr != nil {
			t.Fatal(readErr)
		}
		return i, patterns, walkFD
	}
	limits := inventoryMetadataLimits{entries: 2, pathBytes: 128, components: 4}
	i, patterns, walkFD := newInventory()
	if err := i.walk(walkFD, "", patterns, &inventoryMetadataBudget{}, limits); err != nil {
		t.Fatalf("exact count including ignored raw entry refused: %v", err)
	}
	_ = syscall.Close(walkFD)
	_ = i.Close()
	if _, listed := i.entries["ignored.txt"]; listed {
		t.Fatal("ignored regular file leaked into inventory")
	}
	i, patterns, walkFD = newInventory()
	limits.entries = 1
	if err := i.walk(walkFD, "", patterns, &inventoryMetadataBudget{}, limits); err == nil {
		t.Fatal("ignored raw entry did not consume the entry budget")
	}
	_ = syscall.Close(walkFD)
	_ = i.Close()
}

func TestInventoryIgnoresGitDirectoryButNotGitLeaf(t *testing.T) {
	root := t.TempDir()
	if err := os.Mkdir(filepath.Join(root, ".git"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, ".git", "hidden"), []byte("x"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "visible"), []byte("x"), 0o644); err != nil {
		t.Fatal(err)
	}
	i, err := OpenInventory(root)
	if err != nil {
		t.Fatal(err)
	}
	defer i.Close()
	got, err := i.Files("", nil)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(got, []string{"visible"}) {
		t.Fatalf("files = %q", got)
	}
}

func TestFreezeRegularRefusesFIFOAndSymlinkReplacementWithoutBlocking(t *testing.T) {
	for _, replacement := range []string{"fifo", "symlink"} {
		t.Run(replacement, func(t *testing.T) {
			root := t.TempDir()
			name := filepath.Join(root, "input")
			if err := os.WriteFile(name, []byte("stable"), 0o600); err != nil {
				t.Fatal(err)
			}
			i, err := OpenInventory(root)
			if err != nil {
				t.Fatal(err)
			}
			defer i.Close()
			entry, ok := i.Entry("input")
			if !ok {
				t.Fatal("missing inventory entry")
			}
			if err := os.Remove(name); err != nil {
				t.Fatal(err)
			}
			switch replacement {
			case "fifo":
				if err := syscall.Mkfifo(name, 0o600); err != nil {
					t.Fatal(err)
				}
			case "symlink":
				if err := os.Symlink("/etc/passwd", name); err != nil {
					t.Fatal(err)
				}
			}
			done := make(chan error, 1)
			go func() { _, e := i.FreezeRegular("input", entry, 1024); done <- e }()
			select {
			case err := <-done:
				if err == nil {
					t.Fatal("replacement was admitted")
				}
			case <-time.After(2 * time.Second):
				t.Fatal("opening replacement blocked")
			}
		})
	}
}

func TestFreezeRegularRefusesAncestorSymlinkSwap(t *testing.T) {
	root, outside := t.TempDir(), t.TempDir()
	if err := os.Mkdir(filepath.Join(root, "dir"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "dir", "input"), []byte("inside"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(outside, "input"), []byte("outside"), 0o600); err != nil {
		t.Fatal(err)
	}
	i, err := OpenInventory(root)
	if err != nil {
		t.Fatal(err)
	}
	defer i.Close()
	e, _ := i.Entry("dir/input")
	if err := os.RemoveAll(filepath.Join(root, "dir")); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(outside, filepath.Join(root, "dir")); err != nil {
		t.Fatal(err)
	}
	if _, err := i.FreezeRegular("dir/input", e, 1024); err == nil {
		t.Fatal("ancestor symlink was followed")
	}
}

func TestInventoryRefusesFIFOKilnignoreWithoutBlocking(t *testing.T) {
	root := t.TempDir()
	if err := syscall.Mkfifo(filepath.Join(root, IgnoreFile), 0o600); err != nil {
		t.Fatal(err)
	}
	done := make(chan error, 1)
	go func() { _, err := OpenInventory(root); done <- err }()
	select {
	case err := <-done:
		if err == nil {
			t.Fatal("FIFO ignore control was accepted")
		}
	case <-time.After(2 * time.Second):
		t.Fatal("opening FIFO .kilnignore blocked")
	}
}

func TestInventoryRefusesSymlinkedRootAndRestoredMtimeMutation(t *testing.T) {
	parent := t.TempDir()
	root := filepath.Join(parent, "root")
	if err := os.Mkdir(root, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "input"), []byte("first"), 0o600); err != nil {
		t.Fatal(err)
	}
	link := filepath.Join(parent, "root-link")
	if err := os.Symlink(root, link); err != nil {
		t.Fatal(err)
	}
	if _, err := OpenInventory(link); err == nil {
		t.Fatal("symlinked inventory root was accepted")
	}
	i, err := OpenInventory(root)
	if err != nil {
		t.Fatal(err)
	}
	defer i.Close()
	e, _ := i.Entry("input")
	info, err := os.Stat(filepath.Join(root, "input"))
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "input"), []byte("later"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Chtimes(filepath.Join(root, "input"), info.ModTime(), info.ModTime()); err != nil {
		t.Fatal(err)
	}
	if _, err := i.FreezeRegular("input", e, 1024); err == nil {
		t.Fatal("content mutation with restored mtime was accepted")
	}
}

func TestInventoryRejectsRawParentTraversalBeforeCleaning(t *testing.T) {
	parent := t.TempDir()
	root := filepath.Join(parent, "pkg")
	if err := os.Mkdir(root, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(parent, filepath.Join(parent, "link")); err != nil {
		t.Fatal(err)
	}
	raw := parent + "/link/../pkg"
	if _, err := OpenInventory(raw); err == nil {
		t.Fatal("root path with raw '..' was normalized and accepted")
	}
}

func TestInventoryDescriptorDuplicatesAreCloseOnExec(t *testing.T) {
	root, err := os.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer root.Close()
	dup, err := dupCloexec(int(root.Fd()))
	if err != nil {
		t.Fatal(err)
	}
	defer syscall.Close(dup)
	flags, _, errno := syscall.Syscall(syscall.SYS_FCNTL, uintptr(dup), uintptr(syscall.F_GETFD), 0)
	if errno != 0 {
		t.Fatal(errno)
	}
	if flags&syscall.FD_CLOEXEC == 0 {
		t.Fatal("duplicate lacks FD_CLOEXEC")
	}
}

func TestInventoryDetectsIgnoreControlChangesAcrossTheWalk(t *testing.T) {
	for _, scenario := range []string{"absent-to-present", "present-to-absent", "present-content-edit"} {
		t.Run(scenario, func(t *testing.T) {
			root := t.TempDir()
			ignorePath := filepath.Join(root, IgnoreFile)
			if scenario != "absent-to-present" {
				if err := os.WriteFile(ignorePath, []byte("before/**\n"), 0o600); err != nil {
					t.Fatal(err)
				}
			}
			dir, err := os.Open(root)
			if err != nil {
				t.Fatal(err)
			}
			defer dir.Close()
			i := &Inventory{root: dir, entries: map[string]Entry{}}
			pats, err := i.readIgnore()
			if err != nil {
				t.Fatal(err)
			}
			switch scenario {
			case "absent-to-present":
				if err := os.WriteFile(ignorePath, []byte("new/**\n"), 0o600); err != nil {
					t.Fatal(err)
				}
			case "present-to-absent":
				if err := os.Remove(ignorePath); err != nil {
					t.Fatal(err)
				}
			case "present-content-edit":
				info, err := os.Stat(ignorePath)
				if err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(ignorePath, []byte("other/**\n"), 0o600); err != nil {
					t.Fatal(err)
				}
				if err := os.Chtimes(ignorePath, info.ModTime(), info.ModTime()); err != nil {
					t.Fatal(err)
				}
			}
			walkErr := i.walk(int(dir.Fd()), "", pats, &inventoryMetadataBudget{}, nativeInventoryMetadataLimits)
			verifyErr := i.verifyIgnore()
			if walkErr == nil && verifyErr == nil {
				t.Fatal("changed ignore control was accepted")
			}
		})
	}
}

func containsString(items []string, want string) bool {
	for _, item := range items {
		if item == want {
			return true
		}
	}
	return false
}

// TestInventoryErrorsQuoteHostileNames is #22446. A file name on disk may
// hold any byte but '/' and NUL, and key.ValidatePath lets control
// characters through. Every inventory and FreezeRegular error that names a
// path must therefore print it as one quoted, printable string, never the raw
// bytes:
//
//	name on disk:  d<LF><ESC>[2J/f<ESC>]0;x<BEL>
//	error text:    ... "d[2J/f]0;x" ...
//
// Each case reaches its builder through the real walk on a real directory
// whose names hold a newline and an ESC.
func TestInventoryErrorsQuoteHostileNames(t *testing.T) {
	root := t.TempDir()
	dir := "d\n\x1b[2J"
	file := dir + "/f\x1b]0;x\a"
	if err := os.Mkdir(filepath.Join(root, dir), 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, file), []byte("four"), 0o600); err != nil {
		t.Fatal(err)
	}
	i, err := OpenInventory(root)
	if err != nil {
		t.Fatal(err)
	}
	defer i.Close()
	e, ok := i.Entry(file)
	if !ok {
		t.Fatalf("the walk did not record %q", file)
	}
	wrong := e
	wrong.Ino++
	_, changed := i.FreezeRegular(file, wrong, 10)
	_, tooBig := i.FreezeRegular(file, e, 2)
	_, missingLeaf := i.FreezeRegular(dir+"/gone\x1b[1m", e, 10)
	_, missingAncestor := i.FreezeRegular("gone\n\x1b[1m/f", e, 10)
	_, notInventory := i.Open("gone\r\x1b[K")
	for _, c := range []struct {
		name string
		err  error
		want string
	}{
		{"errInputChanged", changed, `input "d[2J/f]0;x" changed since inventory or is not regular`},
		{"errInputExceeds", tooBig, `input "d[2J/f]0;x" exceeds 2 bytes`},
		{"wrapOpenInput", missingLeaf, `open input "d[2J/gone[1m": `},
		{"wrapOpenInputAncestor", missingAncestor, `open input ancestor "gone[1m/f": `},
		{"errNotInventoryFile", notInventory, `"gone[K": not a regular inventory file`},
	} {
		if c.err == nil {
			t.Errorf("%s: no error", c.name)
			continue
		}
		text := c.err.Error()
		for _, r := range text {
			if r < 0x20 || r == 0x7f {
				t.Errorf("%s: control character %U in %q", c.name, r, text)
				break
			}
		}
		if !strings.HasPrefix(text, c.want) {
			t.Errorf("%s: text %q, want prefix %q", c.name, text, c.want)
		}
	}
	// Quoting the name keeps the cause reachable: a caller can still ask
	// errors.Is of the Errno underneath.
	if !errors.Is(missingLeaf, syscall.ENOENT) || !errors.Is(missingAncestor, syscall.ENOENT) {
		t.Errorf("the open errors no longer wrap ENOENT: %v / %v", missingLeaf, missingAncestor)
	}
	// Characters that are not controls but still move or hide text: a bidi
	// override, and a byte that is not UTF-8 (0x9b is the 8-bit CSI).
	// strconv.Quote escapes the first, and short turns the second into
	// U+FFFD (printable, so Quote keeps it as it is): neither reaches the
	// message raw.
	_, bidi := i.Open("a\u202ecod.exe\x9b")
	if text := bidi.Error(); strings.ContainsRune(text, '\u202e') || strings.Contains(text, "\x9b") ||
		!strings.HasPrefix(text, `"a\u202ecod.exe`+"\ufffd"+`": `) {
		t.Errorf("a bidi override or a raw byte reached the message: %q", text)
	}
}

// TestInventoryWalkQuotesItsDirectoryErrors is the rest of #22446: the walk
// read each directory through an *os.File named with the raw on-disk path,
// and Readdirnames and Close errors carry that name. Reading a directory
// that has been removed fails, which is what a tree changed mid-walk does.
func TestInventoryWalkQuotesItsDirectoryErrors(t *testing.T) {
	root := t.TempDir()
	hostile := "gone\n\x1b[31m"
	path := filepath.Join(root, hostile)
	if err := os.Mkdir(path, 0o700); err != nil {
		t.Fatal(err)
	}
	fd, err := syscall.Open(path, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer syscall.Close(fd)
	if err := os.Remove(path); err != nil {
		t.Fatal(err)
	}
	i := &Inventory{entries: map[string]Entry{}}
	budget := inventoryMetadataBudget{}
	err = i.walk(fd, hostile, nil, &budget, nativeInventoryMetadataLimits)
	if err == nil {
		t.Fatal("reading a removed directory did not fail")
	}
	text := err.Error()
	if strings.ContainsAny(text, "\n\x1b") || !strings.HasPrefix(text, `inventory "gone[31m": `) {
		t.Errorf("the walk's directory error is %q", text)
	}
	if !errors.Is(err, syscall.ENOENT) {
		t.Errorf("the walk's directory error no longer wraps ENOENT: %v", err)
	}
}
