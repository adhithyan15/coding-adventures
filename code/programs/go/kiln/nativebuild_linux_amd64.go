//go:build linux && amd64

package main

import (
	"bytes"
	"crypto/rand"
	"crypto/sha256"
	"debug/elf"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"os/user"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"syscall"
	"unicode"
	"unicode/utf8"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/sandbox"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

const (
	maxNativeCallerTools          = 32
	maxNativeExecutableBytes      = int64(64 << 20)
	maxNativeExecutableTotalBytes = int64(256 << 20)
	maxNativePlanSteps            = 256
	maxNativeDeclaredOutputs      = 256
	maxNativeOutputPathBytes      = 256
	maxNativeOutputBytes          = int64(16 << 20)
	maxNativeOutputTotalBytes     = int64(64 << 20)
	maxNativeReceiptBytes         = 256 << 10
)

var nativeToolNamePattern = regexp.MustCompile(`^[A-Za-z_][A-Za-z0-9_-]*$`)

type nativeToolPin struct{ Name, SHA256, Path string }
type nativeStagedTool struct {
	Name, SHA256, Path string
	Size               int64
}
type nativeStagedExecutables struct {
	RunnerPath   string
	RunnerSHA256 string
	RunnerSize   int64
	Tools        []nativeStagedTool
	TotalBytes   int64
}

type nativeReceiptTool struct {
	Name   string `json:"name"`
	SHA256 string `json:"sha256"`
}
type nativeReceiptOutput struct {
	Path   string `json:"path"`
	Size   int64  `json:"size"`
	SHA256 string `json:"sha256"`
}
type nativeReceipt struct {
	Schema     string                `json:"schema"`
	Package    string                `json:"package"`
	Target     string                `json:"target"`
	BuildSteps int                   `json:"build_steps"`
	TestSteps  int                   `json:"test_steps"`
	Tools      []nativeReceiptTool   `json:"tools"`
	Outputs    []nativeReceiptOutput `json:"outputs"`
}

// nativeLayout keeps the action-visible roots and private control/executable
// staging in sibling directories under one unique owner-only run directory.
// The run root itself is never mounted into an action.
type nativeLayout struct {
	RunID, RootPath                        string
	RunnerPath, ToolsPath, ControlPath     string
	BuildPath, TestPath, HomePath, TmpPath string
	root                                   *os.File
	dirs                                   map[string]*os.File
}

func (l *nativeLayout) CloseDescriptors() error {
	var first error
	for _, f := range l.dirs {
		if err := f.Close(); err != nil && first == nil {
			first = err
		}
	}
	if l.root != nil {
		if err := l.root.Close(); err != nil && first == nil {
			first = err
		}
	}
	return first
}

func (l *nativeLayout) dir(name string) *os.File { return l.dirs[name] }

func nativeUserHome() (string, error) {
	u, err := user.Current()
	if err != nil {
		return "", fmt.Errorf("resolve current user home: %w", err)
	}
	if !filepath.IsAbs(u.HomeDir) {
		return "", errors.New("current user home is not absolute")
	}
	return u.HomeDir, nil
}

func createNativeLayout(home, checkout string) (*nativeLayout, error) {
	homeFD, homePath, err := openNativeDirectoryPath(home)
	if err != nil {
		return nil, fmt.Errorf("open user home: %w", err)
	}
	defer syscall.Close(homeFD)
	var homeStat syscall.Stat_t
	if err := syscall.Fstat(homeFD, &homeStat); err != nil {
		return nil, err
	}
	if homeStat.Uid != uint32(os.Geteuid()) || homeStat.Mode&0o022 != 0 {
		return nil, errors.New("user home is not privately owned")
	}
	parent := homeFD
	owned := []int{}
	defer func() {
		for _, fd := range owned {
			syscall.Close(fd)
		}
	}()
	for _, part := range []string{".local", "share", "kiln", "native-n2", "runs"} {
		fd, e := openOrCreateNativeDir(parent, part, 0o700, part == "kiln" || part == "native-n2" || part == "runs")
		if e != nil {
			return nil, fmt.Errorf("prepare private data path: %w", e)
		}
		owned = append(owned, fd)
		parent = fd
	}
	runsFD := parent
	runsPath := filepath.Join(homePath, ".local", "share", "kiln", "native-n2", "runs")
	if err := checkNativeStageLocation(runsPath, checkout); err != nil {
		return nil, err
	}
	var token [8]byte
	if _, err := rand.Read(token[:]); err != nil {
		return nil, err
	}
	runID := hex.EncodeToString(token[:])
	if err := syscall.Mkdirat(runsFD, runID, 0o700); err != nil {
		return nil, fmt.Errorf("create private run directory: %w", err)
	}
	runFD, err := syscall.Openat(runsFD, runID, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		_ = syscall.Unlinkat(runsFD, runID)
		return nil, err
	}
	rootFile := os.NewFile(uintptr(runFD), runID)
	rootPath := filepath.Join(runsPath, runID)
	l := &nativeLayout{RunID: runID, RootPath: rootPath, root: rootFile, dirs: map[string]*os.File{}}
	children := []struct {
		key, name string
		dst       *string
	}{
		{"runner", "runner", &l.RunnerPath}, {"tools", "tools", &l.ToolsPath}, {"control", "control", &l.ControlPath},
		{"build", "build", &l.BuildPath}, {"test", "test", &l.TestPath}, {"home", "home", &l.HomePath}, {"tmp", "tmp", &l.TmpPath},
	}
	for _, child := range children {
		if err := syscall.Mkdirat(runFD, child.name, 0o700); err != nil {
			_ = l.CloseDescriptors()
			_ = os.RemoveAll(rootPath)
			return nil, err
		}
		fd, err := syscall.Openat(runFD, child.name, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
		if err != nil {
			_ = l.CloseDescriptors()
			_ = os.RemoveAll(rootPath)
			return nil, err
		}
		f := os.NewFile(uintptr(fd), child.name)
		l.dirs[child.key] = f
		*child.dst = filepath.Join(rootPath, child.name)
		if err := verifyPrivateDirectory(fd); err != nil {
			_ = l.CloseDescriptors()
			_ = os.RemoveAll(rootPath)
			return nil, err
		}
	}
	return l, nil
}

func openNativeDirectoryPath(name string) (int, string, error) {
	if !filepath.IsAbs(name) {
		return -1, "", errors.New("directory path is not absolute")
	}
	for _, part := range strings.Split(name, string(filepath.Separator)) {
		if part == ".." {
			return -1, "", errors.New("directory path contains parent traversal")
		}
	}
	clean := filepath.Clean(name)
	fd, err := syscall.Open(string(filepath.Separator), syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC, 0)
	if err != nil {
		return -1, "", err
	}
	parts := strings.Split(strings.TrimPrefix(clean, string(filepath.Separator)), string(filepath.Separator))
	for _, part := range parts {
		if part == "" || part == "." {
			continue
		}
		next, e := syscall.Openat(fd, part, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
		if e != nil {
			syscall.Close(fd)
			return -1, "", e
		}
		syscall.Close(fd)
		fd = next
	}
	return fd, clean, nil
}

func openOrCreateNativeDir(parent int, name string, mode uint32, private bool) (int, error) {
	err := syscall.Mkdirat(parent, name, mode)
	if err != nil && err != syscall.EEXIST {
		return -1, err
	}
	fd, err := syscall.Openat(parent, name, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return -1, err
	}
	if err := verifyNativeOwnerDir(fd, private); err != nil {
		syscall.Close(fd)
		return -1, err
	}
	return fd, nil
}

func verifyNativeOwnerDir(fd int, private bool) error {
	var st syscall.Stat_t
	if err := syscall.Fstat(fd, &st); err != nil {
		return err
	}
	if st.Mode&syscall.S_IFMT != syscall.S_IFDIR || st.Uid != uint32(os.Geteuid()) || st.Mode&0o022 != 0 || (private && st.Mode&0o077 != 0) {
		return errors.New("private user data directory has unsafe owner or mode")
	}
	return nil
}
func verifyPrivateDirectory(fd int) error { return verifyNativeOwnerDir(fd, true) }

func checkNativeStageLocation(stage, checkout string) error {
	for _, scratch := range []string{"/tmp", "/var/tmp", "/run"} {
		if nativePathsOverlap(stage, scratch) {
			return fmt.Errorf("private staging location overlaps %s", scratch)
		}
	}
	if checkout != "" && nativePathsOverlap(stage, checkout) {
		return errors.New("private staging location overlaps checkout")
	}
	return nil
}

func nativePathsOverlap(a, b string) bool { return nativeWithin(a, b) || nativeWithin(b, a) }
func nativeWithin(child, parent string) bool {
	rel, err := filepath.Rel(filepath.Clean(parent), filepath.Clean(child))
	return err == nil && (rel == "." || (rel != ".." && !strings.HasPrefix(rel, ".."+string(filepath.Separator))))
}

func validateNativeRunPlan(plan NativePlan) error {
	if err := validateNativeExecutionPackage(plan.Package); err != nil {
		return err
	}
	if len(plan.Target) > 256 || !validIdentifier(plan.Target) {
		return errors.New("target identifier is invalid or too long")
	}
	if len(plan.Tools) > maxNativeCallerTools {
		return fmt.Errorf("too many tools (maximum %d)", maxNativeCallerTools)
	}
	declared := map[string]bool{}
	for _, name := range plan.Tools {
		if len(name) > 64 || !nativeToolNamePattern.MatchString(name) {
			return fmt.Errorf("tool name %q is not executable by N2", name)
		}
		if declared[name] {
			return fmt.Errorf("duplicate declared tool %q", name)
		}
		declared[name] = true
	}
	phaseSteps := map[string]int{}
	stepCount := 0
	for _, phase := range plan.Phases {
		if phase.Name != "build" && phase.Name != "test" {
			return fmt.Errorf("phase %q is not supported by N2", phase.Name)
		}
		if _, exists := phaseSteps[phase.Name]; exists {
			return fmt.Errorf("duplicate %s phase", phase.Name)
		}
		phaseSteps[phase.Name] = len(phase.Steps)
		for _, step := range phase.Steps {
			stepCount++
			if step.Kind != "tool" && step.Kind != "builtin" {
				return fmt.Errorf("step kind %q is unsupported", step.Kind)
			}
			if step.Kind == "tool" && !declared[step.Name] {
				return fmt.Errorf("undeclared tool %q", step.Name)
			}
			if step.Kind == "builtin" && step.Name != "copy" && step.Name != "mkdir" && step.Name != "remove" && step.Name != "write" {
				return fmt.Errorf("builtin %q is unsupported", step.Name)
			}
			for _, arg := range step.Argv {
				if !nativePlanText(arg) {
					return errors.New("step argument is not valid UTF-8 text or contains NUL")
				}
			}
		}
	}
	if _, ok := phaseSteps["build"]; !ok {
		return errors.New("build phase is missing")
	}
	if phaseSteps["test"] == 0 {
		return errors.New("N2 requires a nonempty test phase")
	}
	if stepCount > maxNativePlanSteps {
		return fmt.Errorf("plan exceeds %d total steps", maxNativePlanSteps)
	}
	if len(plan.Outputs) > maxNativeDeclaredOutputs {
		return fmt.Errorf("plan exceeds %d declared outputs", maxNativeDeclaredOutputs)
	}
	inputs := map[string]bool{}
	for _, name := range plan.Inputs {
		if err := validateNativeWorkspacePath(name); err != nil {
			return fmt.Errorf("input path: %w", err)
		}
		inputs[name] = true
	}
	for _, phase := range plan.Phases {
		if phase.Name == "test" {
			for _, name := range phase.Inputs {
				if err := validateNativeWorkspacePath(name); err != nil {
					return fmt.Errorf("test input path: %w", err)
				}
				inputs[name] = true
			}
		}
	}
	outputs := map[string]bool{}
	for _, out := range plan.Outputs {
		if len(out) > maxNativeOutputPathBytes || !utf8.ValidString(out) {
			return fmt.Errorf("output path exceeds %d UTF-8 bytes or is invalid", maxNativeOutputPathBytes)
		}
		if err := validateNativePath(out); err != nil {
			return fmt.Errorf("output path: %w", err)
		}
		if outputs[out] {
			return fmt.Errorf("duplicate output %q", out)
		}
		outputs[out] = true
		for in := range inputs {
			if nativePathCollision(out, in) {
				return fmt.Errorf("input/output path collision: %q and %q", in, out)
			}
		}
	}
	outs := make([]string, 0, len(outputs))
	for out := range outputs {
		outs = append(outs, out)
	}
	sort.Strings(outs)
	for i, out := range outs {
		for _, other := range outs[i+1:] {
			if nativePathCollision(out, other) {
				return fmt.Errorf("output path collision: %q and %q", out, other)
			}
		}
	}
	return nil
}

func nativePlanText(s string) bool { return utf8.ValidString(s) && !strings.ContainsRune(s, 0) }
func nativePathCollision(a, b string) bool {
	return a == b || strings.HasPrefix(a, b+"/") || strings.HasPrefix(b, a+"/")
}

func parseNativeToolPins(raw []string, declared []string) ([]nativeToolPin, error) {
	if len(raw) > maxNativeCallerTools {
		return nil, fmt.Errorf("too many --tool pins (maximum %d)", maxNativeCallerTools)
	}
	want := map[string]bool{}
	for _, name := range declared {
		want[name] = true
	}
	seen := map[string]bool{}
	pins := make([]nativeToolPin, 0, len(raw))
	for _, value := range raw {
		eq := strings.IndexByte(value, '=')
		if eq <= 0 {
			return nil, errors.New("malformed --tool pin")
		}
		name, tail := value[:eq], value[eq+1:]
		at := strings.IndexByte(tail, '@')
		if at != 64 {
			return nil, fmt.Errorf("pin %q must use NAME=SHA256@ABSFILE", name)
		}
		digest, file := tail[:at], tail[at+1:]
		if !nativeToolNamePattern.MatchString(name) || len(name) > 64 {
			return nil, fmt.Errorf("invalid tool name %q", name)
		}
		if !nativeLowerSHA256(digest) {
			return nil, fmt.Errorf("tool %q has malformed lowercase SHA-256", name)
		}
		if !want[name] {
			return nil, fmt.Errorf("extra tool pin %q", name)
		}
		if seen[name] {
			return nil, fmt.Errorf("duplicate tool pin %q", name)
		}
		if !filepath.IsAbs(file) || !utf8.ValidString(file) {
			return nil, fmt.Errorf("tool %q path must be absolute UTF-8", name)
		}
		for _, r := range file {
			if unicode.IsControl(r) {
				return nil, fmt.Errorf("tool %q path contains a control character", name)
			}
		}
		seen[name] = true
		pins = append(pins, nativeToolPin{Name: name, SHA256: digest, Path: file})
	}
	for _, name := range declared {
		if !seen[name] {
			return nil, fmt.Errorf("missing tool pin %q", name)
		}
	}
	sort.Slice(pins, func(i, j int) bool { return pins[i].Name < pins[j].Name })
	return pins, nil
}

func nativeLowerSHA256(s string) bool {
	if len(s) != 64 {
		return false
	}
	for _, c := range s {
		if !((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f')) {
			return false
		}
	}
	return true
}

func nativeReceiptFromPlan(plan NativePlan, toolRows []nativeReceiptTool, outputRows []nativeReceiptOutput) nativeReceipt {
	build, test := 0, 0
	for _, phase := range plan.Phases {
		if phase.Name == "build" {
			build = len(phase.Steps)
		}
		if phase.Name == "test" {
			test = len(phase.Steps)
		}
	}
	tools := append([]nativeReceiptTool(nil), toolRows...)
	outputs := append([]nativeReceiptOutput(nil), outputRows...)
	sort.Slice(tools, func(i, j int) bool { return tools[i].Name < tools[j].Name })
	sort.Slice(outputs, func(i, j int) bool { return outputs[i].Path < outputs[j].Path })
	return nativeReceipt{Schema: "kiln.native-run.v1", Package: plan.Package, Target: plan.Target, BuildSteps: build, TestSteps: test, Tools: tools, Outputs: outputs}
}

func encodeNativeReceipt(r nativeReceipt) ([]byte, error) {
	var out bytes.Buffer
	enc := json.NewEncoder(&out)
	enc.SetEscapeHTML(false)
	if err := enc.Encode(r); err != nil {
		return nil, err
	}
	return out.Bytes(), nil
}

func nativeReceiptWorstCase(plan NativePlan) ([]byte, error) {
	tools := make([]nativeReceiptTool, 0, len(plan.Tools))
	for _, name := range plan.Tools {
		tools = append(tools, nativeReceiptTool{Name: name, SHA256: strings.Repeat("0", 64)})
	}
	outputs := make([]nativeReceiptOutput, 0, len(plan.Outputs))
	for _, name := range plan.Outputs {
		outputs = append(outputs, nativeReceiptOutput{Path: name, Size: maxNativeOutputBytes, SHA256: strings.Repeat("0", 64)})
	}
	return encodeNativeReceipt(nativeReceiptFromPlan(plan, tools, outputs))
}

func checkNativeReceiptBudget(plan NativePlan, limit int) error {
	b, err := nativeReceiptWorstCase(plan)
	if err != nil {
		return err
	}
	if len(b) > limit {
		return fmt.Errorf("worst-case receipt exceeds %d bytes", limit)
	}
	return nil
}

func stageCurrentNativeExecutable(l *nativeLayout) (string, string, int64, error) {
	// /proc/self/exe is intentionally followed: it is the kernel magic link to
	// this running image, not an ordinary symlink path.
	f, err := os.Open("/proc/self/exe")
	if err != nil {
		return "", "", 0, fmt.Errorf("open running executable image: %w", err)
	}
	data, err := readNativeHandle(f, maxNativeExecutableBytes)
	closeErr := f.Close()
	if err != nil {
		return "", "", 0, err
	}
	if closeErr != nil {
		return "", "", 0, closeErr
	}
	if err := checkNativeStaticELF(data); err != nil {
		return "", "", 0, fmt.Errorf("running executable profile: %w", err)
	}
	digest := nativeDigest(data)
	staged, err := stageNativeExecutable(l.dir("runner"), l.RunnerPath, "kiln", data, digest, maxNativeExecutableBytes)
	if err != nil {
		return "", "", 0, err
	}
	return staged, digest, int64(len(data)), nil
}

func readNativeHandle(f *os.File, max int64) ([]byte, error) {
	var before syscall.Stat_t
	if err := syscall.Fstat(int(f.Fd()), &before); err != nil {
		return nil, err
	}
	if before.Mode&syscall.S_IFMT != syscall.S_IFREG {
		return nil, errors.New("executable source is not a regular file")
	}
	if before.Size > max {
		return nil, fmt.Errorf("executable exceeds %d bytes", max)
	}
	b, err := io.ReadAll(io.LimitReader(f, max+1))
	if err != nil {
		return nil, err
	}
	if int64(len(b)) > max {
		return nil, fmt.Errorf("executable exceeds %d bytes", max)
	}
	var after syscall.Stat_t
	if err := syscall.Fstat(int(f.Fd()), &after); err != nil {
		return nil, err
	}
	if before.Dev != after.Dev || before.Ino != after.Ino || before.Size != after.Size || before.Mtim != after.Mtim || before.Ctim != after.Ctim {
		return nil, errors.New("executable changed while being read")
	}
	return b, nil
}

func checkNativeStaticELF(data []byte) error {
	ef, err := elf.NewFile(bytes.NewReader(data))
	if err != nil {
		return fmt.Errorf("not a valid ELF: %w", err)
	}
	defer ef.Close()
	if ef.Class != elf.ELFCLASS64 || ef.Data != elf.ELFDATA2LSB || ef.Machine != elf.EM_X86_64 || (ef.Type != elf.ET_EXEC && ef.Type != elf.ET_DYN) {
		return errors.New("executable is not Linux/amd64 ELF64 little-endian")
	}
	if ef.OSABI != elf.ELFOSABI_NONE && ef.OSABI != elf.ELFOSABI_LINUX {
		return errors.New("ELF OS ABI is not Linux-compatible")
	}
	loadExec := false
	for _, p := range ef.Progs {
		if p.Type == elf.PT_INTERP {
			return errors.New("dynamic ELF interpreter is not allowed")
		}
		if p.Type == elf.PT_LOAD && p.Flags&elf.PF_X != 0 {
			loadExec = true
		}
	}
	if !loadExec {
		return errors.New("ELF has no executable load segment")
	}
	libs, err := ef.ImportedLibraries()
	if err != nil {
		return fmt.Errorf("inspect ELF dependencies: %w", err)
	}
	if len(libs) != 0 {
		return errors.New("ELF has shared-library dependencies")
	}
	return nil
}

func stageNativeExecutable(dir *os.File, dirPath, name string, data []byte, expected string, max int64) (string, error) {
	if int64(len(data)) > max {
		return "", fmt.Errorf("executable exceeds %d bytes", max)
	}
	fd, err := syscall.Openat(int(dir.Fd()), name, syscall.O_WRONLY|syscall.O_CREAT|syscall.O_EXCL|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0o700)
	if err != nil {
		return "", err
	}
	f := os.NewFile(uintptr(fd), name)
	n, writeErr := f.Write(data)
	if writeErr == nil && n != len(data) {
		writeErr = io.ErrShortWrite
	}
	if writeErr == nil {
		writeErr = f.Sync()
	}
	if writeErr == nil {
		writeErr = f.Chmod(0o500)
	}
	closeErr := f.Close()
	if writeErr != nil {
		return "", writeErr
	}
	if closeErr != nil {
		return "", closeErr
	}
	rfd, err := syscall.Openat(int(dir.Fd()), name, syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
	if err != nil {
		return "", err
	}
	r := os.NewFile(uintptr(rfd), name)
	readback, err := readNativeHandle(r, max)
	closeErr = r.Close()
	if err != nil {
		return "", err
	}
	if closeErr != nil {
		return "", closeErr
	}
	if int64(len(readback)) != int64(len(data)) || nativeDigest(readback) != expected {
		return "", errors.New("staged executable digest does not match source bytes")
	}
	if err := checkNativeStaticELF(readback); err != nil {
		return "", fmt.Errorf("staged executable profile: %w", err)
	}
	full := filepath.Join(dirPath, name)
	real, err := filepath.EvalSymlinks(full)
	if err != nil || real != full {
		return "", errors.New("staged executable path is not canonical")
	}
	return full, nil
}

func stageNativeExecutables(l *nativeLayout, raw []string, plan NativePlan) (nativeStagedExecutables, error) {
	// Admit the maximum receipt before opening any caller-supplied tool path.
	if err := checkNativeReceiptBudget(plan, maxNativeReceiptBytes); err != nil {
		return nativeStagedExecutables{}, err
	}
	if len(plan.Tools) > maxNativeCallerTools {
		return nativeStagedExecutables{}, fmt.Errorf("too many tools")
	}
	pins, err := parseNativeToolPins(raw, plan.Tools)
	if err != nil {
		return nativeStagedExecutables{}, err
	}
	runnerPath, runnerHash, runnerSize, err := stageCurrentNativeExecutable(l)
	if err != nil {
		return nativeStagedExecutables{}, err
	}
	out := nativeStagedExecutables{RunnerPath: runnerPath, RunnerSHA256: runnerHash, RunnerSize: runnerSize}
	tools, total, err := stageNativePinnedTools(l, pins, runnerSize)
	if err != nil {
		return nativeStagedExecutables{}, err
	}
	out.Tools = tools
	out.TotalBytes = total
	return out, nil
}

func stageNativePinnedTools(l *nativeLayout, pins []nativeToolPin, runnerSize int64) ([]nativeStagedTool, int64, error) {
	total := runnerSize
	var tools []nativeStagedTool
	for _, pin := range pins {
		remaining := maxNativeExecutableTotalBytes - total
		limit := maxNativeExecutableBytes
		if remaining < limit {
			limit = remaining
		}
		if limit < 0 {
			return nil, total, errors.New("runner exceeds aggregate executable budget")
		}
		data, err := source.ReadNativeRegular(pin.Path, limit)
		if err != nil {
			return nil, total, fmt.Errorf("tool %q: %w", pin.Name, err)
		}
		if nativeDigest(data) != pin.SHA256 {
			return nil, total, fmt.Errorf("tool %q digest mismatch", pin.Name)
		}
		file, err := stageNativeExecutable(l.dir("tools"), l.ToolsPath, pin.Name, data, pin.SHA256, limit)
		if err != nil {
			return nil, total, fmt.Errorf("stage tool %q: %w", pin.Name, err)
		}
		total += int64(len(data))
		tools = append(tools, nativeStagedTool{Name: pin.Name, SHA256: pin.SHA256, Path: file, Size: int64(len(data))})
	}
	return tools, total, nil
}

func nativeDigest(data []byte) string { sum := sha256.Sum256(data); return hex.EncodeToString(sum[:]) }

func sealNativeStepConfig(l *nativeLayout, exe nativeStagedExecutables, workspace, phase string, step int) (sandbox.Config, []byte, string, string, error) {
	if (phase != "build" && phase != "test") || step < 0 || step >= maxNativePlanSteps {
		return sandbox.Config{}, nil, "", "", errors.New("invalid phase configuration identity")
	}
	homeName := fmt.Sprintf("%s-%03d", phase, step)
	tmpName := homeName
	homePath, err := createNativeChild(l.dir("home"), l.HomePath, homeName)
	if err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	tmpPath, err := createNativeChild(l.dir("tmp"), l.TmpPath, tmpName)
	if err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	env := []string{"PATH=" + l.ToolsPath, "HOME=" + homePath, "TMPDIR=" + tmpPath, "LC_ALL=C", "SOURCE_DATE_EPOCH=0"}
	cfg := sandbox.Config{RepoRoot: workspace, Home: homePath, Tmpdir: tmpPath, RoRoots: []string{l.ToolsPath}, StateRoots: []string{}, Masks: []string{}, EnvByAction: map[string][]string{".": env}, KilnExe: exe.RunnerPath}
	if err := cfg.Validate(); err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	var buf bytes.Buffer
	enc := json.NewEncoder(&buf)
	enc.SetEscapeHTML(false)
	if err := enc.Encode(cfg); err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	data := buf.Bytes()
	if _, err := sandbox.ParseConfig(data); err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	name := fmt.Sprintf("%s-%03d.json", phase, step)
	configPath := filepath.Join(l.ControlPath, name)
	fd, err := syscall.Openat(int(l.dir("control").Fd()), name, syscall.O_WRONLY|syscall.O_CREAT|syscall.O_EXCL|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0o600)
	if err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	f := os.NewFile(uintptr(fd), name)
	n, writeErr := f.Write(data)
	if writeErr == nil && n != len(data) {
		writeErr = io.ErrShortWrite
	}
	if writeErr == nil {
		writeErr = f.Sync()
	}
	if writeErr == nil {
		writeErr = f.Chmod(0o400)
	}
	closeErr := f.Close()
	if writeErr != nil {
		return sandbox.Config{}, nil, "", "", writeErr
	}
	if closeErr != nil {
		return sandbox.Config{}, nil, "", "", closeErr
	}
	if err := cfg.CheckHost(".", sandbox.HostFacts{Exe: exe.RunnerPath, Cwd: workspace, ConfigPath: configPath}); err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	rfd, err := syscall.Openat(int(l.dir("control").Fd()), name, syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
	if err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	r := os.NewFile(uintptr(rfd), name)
	readback, err := readNativeHandle(r, sandbox.MaxConfigBytes)
	closeErr = r.Close()
	if err != nil {
		return sandbox.Config{}, nil, "", "", err
	}
	if closeErr != nil {
		return sandbox.Config{}, nil, "", "", closeErr
	}
	if !bytes.Equal(readback, data) {
		return sandbox.Config{}, nil, "", "", errors.New("sealed configuration bytes changed")
	}
	return cfg, data, nativeDigest(data), configPath, nil
}

func createNativeChild(parent *os.File, parentPath, name string) (string, error) {
	if err := syscall.Mkdirat(int(parent.Fd()), name, 0o700); err != nil {
		return "", err
	}
	fd, err := syscall.Openat(int(parent.Fd()), name, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return "", err
	}
	if err := verifyPrivateDirectory(fd); err != nil {
		syscall.Close(fd)
		return "", err
	}
	parentPathFD := os.NewFile(uintptr(fd), name)
	// The parent layout retains its descriptors; per-step directories are
	// intentionally retained in the owned run root and not exposed in PATH.
	_ = parentPathFD.Close() // the sandbox config refers to the canonical path
	return filepath.Join(parentPath, name), nil
}

// nativePreparedRun owns only private preparation state. Close releases its
// held descriptors; it does not erase staging residue or represent execution.
type nativePreparedRun struct {
	Frozen      *frozenNativePlan
	Plan        NativePlan
	Executables nativeStagedExecutables
	Layout      *nativeLayout
	Build       *nativeWorkspace
	Test        *nativeWorkspace
	Configs     map[string]nativeSealedConfig
}

type nativeSealedConfig struct {
	Config sandbox.Config
	Bytes  []byte
	SHA256 string
	Path   string
}

func (p *nativePreparedRun) Close() error {
	var first error
	for _, closeFn := range []func() error{
		func() error {
			if p.Build != nil {
				return p.Build.Close()
			}
			return nil
		},
		func() error {
			if p.Test != nil {
				return p.Test.Close()
			}
			return nil
		},
		func() error {
			if p.Frozen != nil {
				return p.Frozen.Close()
			}
			return nil
		},
		func() error {
			if p.Layout != nil {
				return p.Layout.CloseDescriptors()
			}
			return nil
		},
	} {
		if err := closeFn(); err != nil && first == nil {
			first = err
		}
	}
	return first
}

// prepareNativeRun completes admission, freezing, private staging, and phase
// workspace construction. It never launches Kiln or a caller tool.
func prepareNativeRun(root, pkg, home string, rawPins []string) (*nativePreparedRun, error) {
	frozen, err := prepareFrozenNativePlan(root, pkg)
	if err != nil {
		return nil, err
	}
	prepared := &nativePreparedRun{Frozen: frozen, Plan: frozen.Plan, Configs: map[string]nativeSealedConfig{}}
	failed := true
	defer func() {
		if failed {
			_ = prepared.Close()
		}
	}()
	if err := validateNativeRunPlan(prepared.Plan); err != nil {
		return nil, err
	}
	// This worst-case check precedes every caller-supplied pin-file open.
	if err := checkNativeReceiptBudget(prepared.Plan, maxNativeReceiptBytes); err != nil {
		return nil, err
	}
	if home == "" {
		home, err = nativeUserHome()
		if err != nil {
			return nil, err
		}
	}
	prepared.Layout, err = createNativeLayout(home, root)
	if err != nil {
		return nil, err
	}
	prepared.Executables, err = stageNativeExecutables(prepared.Layout, rawPins, prepared.Plan)
	if err != nil {
		return nil, err
	}
	prepared.Build, prepared.Test, err = createNativePhaseWorkspaces(prepared.Layout, frozen)
	if err != nil {
		return nil, err
	}
	for _, phase := range prepared.Plan.Phases {
		workspace := prepared.Build
		if phase.Name == "test" {
			workspace = prepared.Test
		}
		for index, step := range phase.Steps {
			if step.Kind != "tool" {
				continue
			}
			cfg, data, digest, configPath, err := sealNativeStepConfig(prepared.Layout, prepared.Executables, workspace.Path, phase.Name, index)
			if err != nil {
				return nil, fmt.Errorf("prepare %s step %d configuration: %w", phase.Name, index, err)
			}
			prepared.Configs[fmt.Sprintf("%s:%d", phase.Name, index)] = nativeSealedConfig{Config: cfg, Bytes: data, SHA256: digest, Path: configPath}
		}
	}
	failed = false
	return prepared, nil
}
