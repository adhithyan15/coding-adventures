package main

// KILN23 E0, the reader of section 3.3 on Windows.
//
// Two facts need a different route here.  Reading a file's OWNER from a handle
// needs GetSecurityInfo, which Go's standard library does not export; the module
// that does (golang.org/x/sys/windows) is not in Kiln and may not be added
// without owner review.  So this spike only OBSERVES owners, by name, through
// `whoami /user` and PowerShell's Get-Acl.  A real reader must read them from the
// handle.  Everything else uses the standard syscall package.

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"slices"
	"sort"
	"strings"
	"syscall"
	"unsafe"
)

const k23Administrators = "S-1-5-32-544"

// Values of the TOKEN_INFORMATION_CLASS enumeration that syscall may not name.
const (
	k23TokenOwner     = 4
	k23TokenElevation = 20
)

func k23ShortPath(path string) (string, error) {
	long, err := syscall.UTF16PtrFromString(path)
	if err != nil {
		return "", err
	}
	buffer := make([]uint16, 1024)
	n, err := syscall.GetShortPathName(long, &buffer[0], uint32(len(buffer)))
	if err != nil || n == 0 || int(n) > len(buffer) {
		return "", errors.Join(err, errors.New("GetShortPathName"))
	}
	return syscall.UTF16ToString(buffer[:n]), nil
}

// k23Open opens a path's own object (a reparse point itself, never its target),
// sharing it for reading and writing but NOT for delete.
func k23Open(path string) (syscall.Handle, syscall.ByHandleFileInformation, error) {
	var info syscall.ByHandleFileInformation
	name, err := syscall.UTF16PtrFromString(path)
	if err != nil {
		return syscall.InvalidHandle, info, err
	}
	h, err := syscall.CreateFile(name, syscall.GENERIC_READ, syscall.FILE_SHARE_READ|syscall.FILE_SHARE_WRITE, nil,
		syscall.OPEN_EXISTING, syscall.FILE_FLAG_OPEN_REPARSE_POINT|syscall.FILE_FLAG_BACKUP_SEMANTICS, 0)
	if err != nil {
		return syscall.InvalidHandle, info, err
	}
	if err := syscall.GetFileInformationByHandle(h, &info); err != nil {
		syscall.CloseHandle(h)
		return syscall.InvalidHandle, info, err
	}
	return h, info, nil
}

// k23Judge is every handle check of section 3.3 except the owner.
func k23Judge(info syscall.ByHandleFileInformation, wantDir bool) string {
	isDir := info.FileAttributes&syscall.FILE_ATTRIBUTE_DIRECTORY != 0
	size := uint64(info.FileSizeHigh)<<32 | uint64(info.FileSizeLow)
	switch {
	case info.FileAttributes&syscall.FILE_ATTRIBUTE_REPARSE_POINT != 0:
		return "reparse point"
	case wantDir && !isDir:
		return "not a directory"
	case !wantDir && isDir:
		return "a directory"
	case !wantDir && info.NumberOfLinks != 1:
		return fmt.Sprintf("links %d", info.NumberOfLinks)
	case !wantDir && size > 1<<20:
		return "size over 1 MiB"
	}
	return ""
}

type k23Token struct {
	User, Owner string
	Elevated    bool
}

func k23ReadToken() (k23Token, error) {
	var out k23Token
	token, err := syscall.OpenCurrentProcessToken()
	if err != nil {
		return out, err
	}
	defer token.Close()
	user, err := token.GetTokenUser()
	if err != nil {
		return out, err
	}
	if out.User, err = user.User.Sid.String(); err != nil {
		return out, err
	}
	// TOKEN_OWNER is one pointer to a SID, followed in the buffer by the SID.
	var owner [256]uint64
	var n uint32
	if err := syscall.GetTokenInformation(token, k23TokenOwner, (*byte)(unsafe.Pointer(&owner[0])), uint32(unsafe.Sizeof(owner)), &n); err != nil {
		return out, err
	}
	sid := *(**syscall.SID)(unsafe.Pointer(&owner[0]))
	if out.Owner, err = sid.String(); err != nil {
		return out, err
	}
	var elevated uint32
	if err := syscall.GetTokenInformation(token, k23TokenElevation, (*byte)(unsafe.Pointer(&elevated)), 4, &n); err != nil {
		return out, err
	}
	out.Elevated = elevated != 0
	return out, nil
}

// ownerByName asks Get-Acl who owns a path.  The path travels in a variable, so
// nothing in it is read as PowerShell.
func (s *k23Spike) ownerByName(path string) (string, error) {
	const script = "$ProgressPreference = 'SilentlyContinue'; (Get-Acl -LiteralPath $env:K23_PATH).GetOwner([System.Security.Principal.SecurityIdentifier]).Value"
	// A PSModulePath inherited from PowerShell 7 keeps Windows PowerShell from
	// loading the module Get-Acl lives in.
	env := slices.DeleteFunc(k23Env("K23_PATH="+path), func(kv string) bool {
		return strings.HasPrefix(strings.ToUpper(kv), "PSMODULEPATH=")
	})
	p := s.command(s.work, env, "powershell", "-NoProfile", "-NonInteractive", "-Command", script)
	sid := strings.TrimSpace(p.Output)
	if p.Exit != 0 || !strings.HasPrefix(sid, "S-1-") {
		return "", fmt.Errorf("Get-Acl: exit %d: %s", p.Exit, sid)
	}
	return sid, nil
}

func (s *k23Spike) owners() {
	token, err := k23ReadToken()
	s.must(err)
	whoami := s.command(s.work, k23Env(), "whoami", "/user", "/fo", "csv", "/nh")
	s.add("owner.token", "observed", "the run's user SID, the token's default owner, elevation", map[string]any{
		"whoami": strings.TrimSpace(whoami.Output), "tokenUser": token.User, "tokenOwner": token.Owner, "elevated": token.Elevated})

	accepted := func(sid string) bool {
		return sid == token.User || (sid == k23Administrators && token.Elevated && token.Owner == k23Administrators)
	}
	// The files the PRELOAD makes, and a directory made as Kiln would.
	got := s.run(k23Run{cases: []string{"identity"}})
	evidence := filepath.Join(s.work, fmt.Sprintf("run-%02d", s.runs), "evidence")
	entries, err := os.ReadDir(evidence)
	s.must(err)
	paths := map[string]string{"evidence-directory": evidence}
	if len(entries) == 1 {
		paths["preload-file"] = filepath.Join(evidence, entries[0].Name())
	} else {
		s.add("owner.preload-file", "not-run", "the preload writes one file", got.seen())
	}
	for name, path := range paths {
		sid, err := s.ownerByName(path)
		if err != nil {
			s.add("owner."+name, "not-run", "owner accepted by the rule of section 3.3", err.Error())
			continue
		}
		s.holds("owner."+name, accepted(sid), "the user SID, or Administrators when elevated and default owner", sid)
	}
	// Another user's file: hand one to SYSTEM and see that the rule refuses it.
	other := filepath.Join(s.work, "other-owner.jsonl")
	s.must(os.WriteFile(other, []byte("x\n"), 0o600))
	set := s.command(s.work, k23Env(), "icacls", other, "/setowner", "*S-1-5-18")
	sid, err := s.ownerByName(other)
	if set.Exit != 0 || err != nil || sid != "S-1-5-18" {
		s.add("owner.other-user-refused", "not-run", "another user's file is refused",
			map[string]any{"icacls": strings.TrimSpace(set.Output), "owner": sid, "error": fmt.Sprint(err)})
		return
	}
	s.holds("owner.other-user-refused", !accepted(sid), "another user's file is refused", sid)
}

func (s *k23Spike) reader() {
	s.owners()
	base := filepath.Join(s.work, "reader")
	parent := filepath.Join(base, "parent")
	ev := filepath.Join(parent, "ev")
	s.must(os.MkdirAll(ev, 0o700))
	at := func(name string) string { return filepath.Join(ev, name) }
	write := func(path string, data []byte) { s.must(os.WriteFile(path, data, 0o600)) }

	write(at("1-good.jsonl"), []byte("real\n"))
	symlinkErr := os.Symlink("1-good.jsonl", at("2-symlink.jsonl"))
	elsewhere := filepath.Join(base, "elsewhere")
	s.must(os.Mkdir(elsewhere, 0o700))
	s.junction(at("3-junction.jsonl"), elsewhere)
	s.must(os.Mkdir(at("4-directory.jsonl"), 0o700))
	write(filepath.Join(base, "outside"), []byte("o\n"))
	s.must(os.Link(filepath.Join(base, "outside"), at("5-hardlink.jsonl")))
	write(at("6-oversize.jsonl"), make([]byte, 1<<20+1))

	// The directory, held without delete sharing.
	h, info, err := k23Open(ev)
	s.must(err)
	s.holds("reader.dir.held", k23Judge(info, true) == "", "a plain directory is accepted on its handle", k23Judge(info, true))
	held := os.NewFile(uintptr(h), ev)
	defer held.Close()

	root, err := os.OpenRoot(ev)
	s.must(err)
	defer root.Close()
	heldInfo, errA := held.Stat()
	rootInfo, errB := root.Stat(".")
	s.holds("reader.dir.osroot-is-held", errA == nil && errB == nil && os.SameFile(heldInfo, rootInfo),
		"os.SameFile(held handle, os.Root)", map[string]any{"heldError": fmt.Sprint(errA), "rootError": fmt.Sprint(errB)})

	names, err := held.Readdirnames(-1)
	sort.Strings(names)
	s.add("reader.list-held-handle", "observed", "list from the open handle", map[string]any{"names": names, "error": fmt.Sprint(err)})

	for _, c := range []struct{ name, expected, want string }{
		{"1-good.jsonl", "accepted", ""},
		{"2-symlink.jsonl", "refused: a symbolic link", "reparse point"},
		{"3-junction.jsonl", "refused: a junction", "reparse point"},
		{"4-directory.jsonl", "refused: a directory", "a directory"},
		{"5-hardlink.jsonl", "refused: link count", "links "},
		{"6-oversize.jsonl", "refused: over 1 MiB", "size over"},
	} {
		id := "reader.file." + strings.TrimSuffix(c.name[2:], ".jsonl")
		if c.name == "2-symlink.jsonl" && symlinkErr != nil {
			s.add(id, "not-run", c.expected, symlinkErr.Error())
			continue
		}
		// By full path with OPEN_REPARSE_POINT ...
		f, info, err := k23Open(at(c.name))
		why := ""
		if err != nil {
			why = "open: " + err.Error()
		} else {
			why = k23Judge(info, false)
			syscall.CloseHandle(f)
		}
		s.holds(id, (c.want == "") == (why == "") && strings.HasPrefix(why, c.want), c.expected, why)
		// ... and through os.Root, which opens relative to its own handle.
		s.add(id+".osroot", "observed", "what os.Root's Lstat and Open say", k23ThroughRoot(root, c.name))
	}

	// The directory's own place: a junction, a link, a file.
	junction := filepath.Join(base, "dir-junction")
	s.junction(junction, ev)
	write(filepath.Join(base, "plain"), nil)
	places := map[string]string{"junction": junction, "file-in-place": filepath.Join(base, "plain")}
	link := filepath.Join(base, "dir-symlink")
	if err := os.Symlink(ev, link); err != nil {
		s.add("reader.dir.symlink", "not-run", "refused", err.Error())
	} else {
		places["symlink"] = link
	}
	for id, path := range places {
		f, info, err := k23Open(path)
		why := ""
		if err != nil {
			why = "open: " + err.Error()
		} else {
			why = k23Judge(info, true)
			syscall.CloseHandle(f)
		}
		s.holds("reader.dir."+id, why != "", "refused on the handle", why)
		if r, err := os.OpenRoot(path); err == nil {
			r.Close()
			s.add("reader.osroot.follows-"+id, "observed", "whether os.OpenRoot takes it", true)
		} else {
			s.add("reader.osroot.follows-"+id, "observed", "whether os.OpenRoot takes it", err.Error())
		}
	}

	// Can the held directory, or an ancestor, be renamed or removed?  The
	// os.Root is closed first: the question is about our own handle.
	root.Close()
	for id, path := range map[string]string{"directory": ev, "ancestor": parent} {
		err := os.Rename(path, path+".moved")
		s.holds("reader.dir.held-blocks-rename-of-"+id, err != nil, "rename fails while the handle is held", fmt.Sprint(err))
		if err == nil {
			s.must(os.Rename(path+".moved", path))
		}
	}
	err = os.RemoveAll(ev)
	_, statErr := os.Lstat(ev)
	s.holds("reader.dir.held-blocks-removal", statErr == nil, "the held directory cannot be removed", fmt.Sprint(err))
}

// k23ThroughRoot reports what the os.Root form sees of one entry.
func k23ThroughRoot(root *os.Root, name string) map[string]any {
	seen := map[string]any{}
	before, err := root.Lstat(name)
	if err != nil {
		seen["lstat"] = err.Error()
		return seen
	}
	seen["lstat"] = before.Mode().String()
	f, err := root.OpenFile(name, os.O_RDONLY, 0)
	if err != nil {
		seen["open"] = err.Error()
		return seen
	}
	defer f.Close()
	after, err := f.Stat()
	if err != nil {
		seen["fstat"] = err.Error()
		return seen
	}
	seen["fstat"], seen["sameFile"] = after.Mode().String(), os.SameFile(before, after)
	if after.Mode()&fs.ModeDir == 0 {
		n, err := io.Copy(io.Discard, io.LimitReader(f, 1<<20+1))
		seen["bytesRead"], seen["readError"] = n, fmt.Sprint(err)
	}
	return seen
}
