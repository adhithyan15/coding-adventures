//go:build linux && amd64

package main

import (
	"bytes"
	"context"
	"errors"
	"io"
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"testing"
	"time"
)

func nativeExportProduct(name string, data []byte) nativeOutputProduct {
	return nativeOutputProduct{Name: name, Size: int64(len(data)), SHA256: nativeDigest(data), Reader: bytes.NewReader(data)}
}

func TestNativeExportDirectoryUsesOnlyOrdinalsAndCloses(t *testing.T) {
	dir := t.TempDir()
	sink, err := openNativeExportDirectory(dir, []string{t.TempDir()})
	if err != nil {
		t.Fatal(err)
	}
	flags, _, errno := syscall.Syscall(syscall.SYS_FCNTL, sink.root.Fd(), syscall.F_GETFD, 0)
	if errno != 0 || flags&syscall.FD_CLOEXEC == 0 {
		t.Fatalf("export directory can leak across exec: flags=%d errno=%v", flags, errno)
	}
	// The sink treats names as opaque identifiers, even though native plans
	// separately admit only portable relative output paths.
	products := []nativeOutputProduct{nativeExportProduct("../opaque", nil), nativeExportProduct("z/nested", []byte("original"))}
	if err := sink.Deliver(products); err != nil {
		t.Fatal(err)
	}
	if sink.root != nil || sink.Close() != nil {
		t.Fatal("delivery did not close its directory binding idempotently")
	}
	entries, err := os.ReadDir(dir)
	if err != nil || len(entries) != 2 || entries[0].Name() != "000000.blob" || entries[1].Name() != "000001.blob" {
		t.Fatalf("ordinal set=%v err=%v", entries, err)
	}
	for i, want := range [][]byte{nil, []byte("original")} {
		name := filepath.Join(dir, nativeExportOrdinal(i))
		got, err := os.ReadFile(name)
		if err != nil || !bytes.Equal(got, want) {
			t.Fatalf("ordinal %d bytes=%q err=%v", i, got, err)
		}
		info, err := os.Stat(name)
		if err != nil || info.Mode().Perm()&0o077 != 0 {
			t.Fatalf("ordinal %d permissions=%v err=%v", i, info, err)
		}
	}
	if err := sink.Deliver(nil); err == nil {
		t.Fatal("closed binding accepted another delivery")
	}
}

func TestNativeExportEmptySetAndAdmission(t *testing.T) {
	dir := t.TempDir()
	sink, err := openNativeExportDirectory(dir, nil)
	if err != nil || sink.Deliver(nil) != nil {
		t.Fatalf("empty-set admission=%v", err)
	}
	if entries, err := os.ReadDir(dir); err != nil || len(entries) != 0 {
		t.Fatalf("empty set made files: %v %v", entries, err)
	}
	parent := t.TempDir()
	real := filepath.Join(parent, "real")
	if err := os.Mkdir(real, 0o700); err != nil {
		t.Fatal(err)
	}
	link := filepath.Join(parent, "link")
	if err := os.Symlink(real, link); err != nil {
		t.Fatal(err)
	}
	child := filepath.Join(real, "child")
	if err := os.Mkdir(child, 0o700); err != nil {
		t.Fatal(err)
	}
	nonempty := t.TempDir()
	if err := os.WriteFile(filepath.Join(nonempty, "sentinel"), []byte("keep"), 0o600); err != nil {
		t.Fatal(err)
	}
	for _, tc := range []struct {
		name, path string
		excluded   []string
	}{
		{"relative", "relative", nil},
		{"unclean", real + "/.", nil},
		{"missing", filepath.Join(parent, "missing"), nil},
		{"final link", link, nil},
		{"ancestor link", filepath.Join(link, "child"), nil},
		{"nonempty", nonempty, nil},
		{"same source", child, []string{child}},
		{"inside source", child, []string{real}},
		{"above source", child, []string{filepath.Join(child, "private")}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got, err := openNativeExportDirectory(tc.path, tc.excluded); err == nil {
				got.Close()
				t.Fatal("invalid export binding was admitted")
			}
		})
	}
}

func TestNativeExportRefusesChangedDirectoryAndEntriesWithoutOverwrite(t *testing.T) {
	for _, change := range []string{"root replacement", "late sentinel", "symlink", "fifo"} {
		t.Run(change, func(t *testing.T) {
			parent := t.TempDir()
			dir := filepath.Join(parent, "export")
			if err := os.Mkdir(dir, 0o700); err != nil {
				t.Fatal(err)
			}
			sink, err := openNativeExportDirectory(dir, nil)
			if err != nil {
				t.Fatal(err)
			}
			defer sink.Close()
			sentinel := filepath.Join(parent, "sentinel")
			if err := os.WriteFile(sentinel, []byte("keep"), 0o600); err != nil {
				t.Fatal(err)
			}
			switch change {
			case "root replacement":
				if err := os.Rename(dir, filepath.Join(parent, "held")); err != nil {
					t.Fatal(err)
				}
				if err := os.Mkdir(dir, 0o700); err != nil {
					t.Fatal(err)
				}
			case "late sentinel":
				if err := os.WriteFile(filepath.Join(dir, "000000.blob"), []byte("keep"), 0o600); err != nil {
					t.Fatal(err)
				}
			case "symlink":
				if err := os.Symlink(sentinel, filepath.Join(dir, "000000.blob")); err != nil {
					t.Fatal(err)
				}
			case "fifo":
				if err := syscall.Mkfifo(filepath.Join(dir, "000000.blob"), 0o600); err != nil {
					t.Fatal(err)
				}
			}
			if err := sink.Deliver([]nativeOutputProduct{nativeExportProduct("product", []byte("new"))}); err == nil {
				t.Fatal("changed binding/entry was accepted")
			}
			if got, err := os.ReadFile(sentinel); err != nil || string(got) != "keep" {
				t.Fatalf("caller sentinel changed: %q %v", got, err)
			}
			if change == "late sentinel" {
				if got, err := os.ReadFile(filepath.Join(dir, "000000.blob")); err != nil || string(got) != "keep" {
					t.Fatalf("ordinal was overwritten: %q %v", got, err)
				}
			}
		})
	}
}

type nativeExportWriter struct {
	bytes.Buffer
	writes, closes int
	short          bool
	writeErr       error
	closeErr       error
}

type nativeExportReaderFunc func([]byte) (int, error)

func (f nativeExportReaderFunc) Read(data []byte) (int, error) { return f(data) }

func TestNativeExportLateOrdinalCollisionIsExclusive(t *testing.T) {
	dir := t.TempDir()
	sink, err := openNativeExportDirectory(dir, nil)
	if err != nil {
		t.Fatal(err)
	}
	first := nativeExportProduct("a", []byte("first"))
	reader := first.Reader
	inserted := false
	first.Reader = nativeExportReaderFunc(func(data []byte) (int, error) {
		// Introduce the second entry after the bounded initial emptiness check.
		// Exclusive creation, rather than that check alone, must protect it.
		if !inserted {
			inserted = true
			if err := os.WriteFile(filepath.Join(dir, "000001.blob"), []byte("keep"), 0o600); err != nil {
				t.Fatal(err)
			}
		}
		return reader.Read(data)
	})
	if err := sink.Deliver([]nativeOutputProduct{first, nativeExportProduct("b", []byte("second"))}); err == nil {
		t.Fatal("late exclusive-creation collision was accepted")
	}
	if data, err := os.ReadFile(filepath.Join(dir, "000001.blob")); err != nil || string(data) != "keep" {
		t.Fatalf("late caller sentinel overwritten: %q %v", data, err)
	}
	if sink.root != nil {
		t.Fatal("failed delivery leaked directory binding")
	}
}

func (w *nativeExportWriter) Write(data []byte) (int, error) {
	w.writes++
	if w.writeErr != nil {
		return 0, w.writeErr
	}
	if w.short {
		return len(data) - 1, nil
	}
	return w.Buffer.Write(data)
}
func (w *nativeExportWriter) Close() error { w.closes++; return w.closeErr }

func TestNativeExportCopyBoundsAndTransportFailures(t *testing.T) {
	for _, tc := range []struct {
		name string
		item nativeOutputProduct
		out  *nativeExportWriter
	}{
		{"short write", nativeExportProduct("a", []byte("data")), &nativeExportWriter{short: true}},
		{"write error", nativeExportProduct("a", []byte("data")), &nativeExportWriter{writeErr: syscall.ENOSPC}},
		{"close error", nativeExportProduct("a", []byte("data")), &nativeExportWriter{closeErr: syscall.EIO}},
		{"short source", nativeOutputProduct{Name: "a", Size: 4, SHA256: nativeDigest([]byte("data")), Reader: strings.NewReader("dat")}, &nativeExportWriter{}},
		{"extra source", nativeOutputProduct{Name: "a", Size: 4, SHA256: nativeDigest([]byte("data")), Reader: strings.NewReader("data!")}, &nativeExportWriter{}},
		{"wrong hash", nativeOutputProduct{Name: "a", Size: 4, SHA256: nativeDigest([]byte("else")), Reader: strings.NewReader("data")}, &nativeExportWriter{}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if err := writeNativeExportProduct(tc.out, tc.item); err == nil {
				t.Fatal("transport failure accepted")
			}
			if tc.out.closes != 1 || tc.out.writes > 1 || int64(tc.out.Len()) > tc.item.Size {
				t.Fatalf("writes=%d closes=%d bytes=%d", tc.out.writes, tc.out.closes, tc.out.Len())
			}
		})
	}
	data := bytes.Repeat([]byte("chunk"), 25000)
	out := &nativeExportWriter{}
	if err := writeNativeExportProduct(out, nativeExportProduct("large", data)); err != nil || !bytes.Equal(out.Bytes(), data) || out.writes < 2 || out.closes != 1 {
		t.Fatalf("chunked copy writes=%d closes=%d err=%v", out.writes, out.closes, err)
	}
}

type nativeRecordingOutputSink struct {
	calls int
	fn    func([]nativeOutputProduct) error
}

func (s *nativeRecordingOutputSink) Deliver(products []nativeOutputProduct) error {
	s.calls++
	return s.fn(products)
}

func nativeExportControl(t *testing.T) *nativeBuildControl {
	t.Helper()
	ctx, cancel := context.WithCancel(context.Background())
	t.Cleanup(cancel)
	return &nativeBuildControl{ctx: ctx, cancel: cancel, deadline: time.Now().Add(nativeInvocationLimit)}
}

func requireStaticNativeTest(t *testing.T) {
	t.Helper()
	self, err := os.ReadFile("/proc/self/exe")
	if err != nil || checkNativeStaticELF(self) != nil {
		t.Skip("in-process native preparation requires CGO_ENABLED=0")
	}
}

func TestNativeExportCLIUsesOriginalBuildBytesAfterTestMutation(t *testing.T) {
	requireStaticNativeTest(t)
	root := makeNativeBuiltinFixture(t)
	build := "kiln 1\napp:\n  inputs: input.txt\n  outputs: (a.bin z.bin)\n  build:\n    copy input.txt z.bin\n    write a.bin \"\"\n  test:\n    remove z.bin\n    write z.bin \"test mutation\"\n    remove a.bin\n"
	if err := os.WriteFile(filepath.Join(root, "pkg", "BUILD"), []byte(build), 0o600); err != nil {
		t.Fatal(err)
	}
	dir := t.TempDir()
	var stdout, stderr bytes.Buffer
	status := runNativeBuild([]string{"--check", "--root", root, "--package", "pkg", "--export-dir", dir}, &stdout, &stderr)
	if status != 0 || stderr.Len() != 0 {
		t.Fatalf("status=%d stderr=%q", status, stderr.String())
	}
	for i, want := range []string{"", "frozen"} {
		got, err := os.ReadFile(filepath.Join(dir, nativeExportOrdinal(i)))
		if err != nil || string(got) != want {
			t.Fatalf("original output %d=%q err=%v", i, got, err)
		}
	}
	if !strings.Contains(stdout.String(), `"schema":"kiln.native-run.v1"`) || !strings.Contains(stdout.String(), nativeDigest([]byte("frozen"))) {
		t.Fatalf("receipt changed: %q", stdout.String())
	}
}

func TestNativeExportRunsOnlyAfterSuccessfulCleanupAndCommit(t *testing.T) {
	requireStaticNativeTest(t)
	for _, mode := range []string{"success", "sink failure", "test failure", "cancel", "cleanup failure"} {
		t.Run(mode, func(t *testing.T) {
			root := makeNativeBuiltinFixture(t)
			if mode == "test failure" {
				path := filepath.Join(root, "pkg", "BUILD")
				data, err := os.ReadFile(path)
				if err != nil {
					t.Fatal(err)
				}
				data = bytes.Replace(data, []byte("remove tested.bin"), []byte("remove missing.bin"), 1)
				if err := os.WriteFile(path, data, 0o600); err != nil {
					t.Fatal(err)
				}
			}
			prepared, err := prepareNativeRun(root, "pkg", "", nil)
			if err != nil {
				t.Fatal(err)
			}
			runPath := prepared.Layout.RootPath
			control := nativeExportControl(t)
			if mode == "cancel" {
				control.acceptSignal(os.Interrupt)
			}
			if mode == "cleanup failure" {
				if err := os.Mkdir(filepath.Join(runPath, "unexpected"), 0o700); err != nil {
					t.Fatal(err)
				}
				// The test owns this exact fresh run. Production correctly leaves
				// its unexpected entry as residue instead of guessing ownership.
				t.Cleanup(func() { os.RemoveAll(runPath) })
			}
			sink := &nativeRecordingOutputSink{fn: func(items []nativeOutputProduct) error {
				if !control.committed || prepared.Layout != nil {
					t.Fatal("sink ran before cleanup/publication decision")
				}
				if _, err := os.Stat(runPath); !os.IsNotExist(err) {
					t.Fatalf("sink observed private residue: %v", err)
				}
				if len(items) != 1 || items[0].Name != "artifact.bin" {
					t.Fatalf("products=%v", items)
				}
				data, err := io.ReadAll(items[0].Reader)
				if err != nil || string(data) != "frozen" {
					t.Fatalf("sink bytes=%q err=%v", data, err)
				}
				// Publication already committed: a later signal cannot relabel it.
				control.acceptSignal(syscall.SIGTERM)
				if mode == "sink failure" {
					return syscall.ENOSPC
				}
				return nil
			}}
			var stdout bytes.Buffer
			err = executePreparedNativeBuild(control, prepared, &stdout, sink)
			wantCalls := 0
			if mode == "success" || mode == "sink failure" {
				wantCalls = 1
			}
			if sink.calls != wantCalls {
				t.Fatalf("sink calls=%d want=%d", sink.calls, wantCalls)
			}
			if mode == "success" {
				if err != nil || stdout.Len() == 0 {
					t.Fatalf("success err=%v receipt=%q", err, stdout.String())
				}
			} else if err == nil || stdout.Len() != 0 {
				t.Fatalf("failed mode err=%v receipt=%q", err, stdout.String())
			}
		})
	}
}

func TestNativeExportRejectsInvalidMetadataBeforeCreatingFiles(t *testing.T) {
	valid := nativeExportProduct("a", []byte("x"))
	for _, tc := range []struct {
		name  string
		items []nativeOutputProduct
	}{
		{"negative", []nativeOutputProduct{{Name: "a", Size: -1, SHA256: valid.SHA256, Reader: valid.Reader}}},
		{"large", []nativeOutputProduct{{Name: "a", Size: maxNativeOutputBytes + 1, SHA256: valid.SHA256, Reader: valid.Reader}}},
		{"hash", []nativeOutputProduct{{Name: "a", Size: 1, SHA256: "bad", Reader: valid.Reader}}},
		{"reader", []nativeOutputProduct{{Name: "a", Size: 1, SHA256: valid.SHA256}}},
		{"duplicate", []nativeOutputProduct{valid, valid}},
		{"unordered", []nativeOutputProduct{nativeExportProduct("z", nil), nativeExportProduct("a", nil)}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			dir := t.TempDir()
			sink, err := openNativeExportDirectory(dir, nil)
			if err != nil {
				t.Fatal(err)
			}
			if err := sink.Deliver(tc.items); err == nil {
				t.Fatal("invalid metadata accepted")
			}
			if entries, err := os.ReadDir(dir); err != nil || len(entries) != 0 {
				t.Fatalf("invalid metadata made files: %v %v", entries, err)
			}
		})
	}
}

func TestNativeExportMetadataCountAndAggregateBounds(t *testing.T) {
	products := make([]nativeOutputProduct, maxNativeDeclaredOutputs)
	for i := range products {
		products[i] = nativeExportProduct(nativeExportOrdinal(i), nil)
	}
	if err := validateNativeDelivery(products); err != nil {
		t.Fatalf("exact output count: %v", err)
	}
	products = append(products, nativeExportProduct("last", nil))
	if err := validateNativeDelivery(products); err == nil {
		t.Fatal("output count plus one accepted")
	}
	products = products[:4]
	for i := range products {
		products[i].Size = maxNativeOutputBytes
	}
	if err := validateNativeDelivery(products); err != nil {
		t.Fatalf("exact aggregate output size: %v", err)
	}
	products = append(products, nativeExportProduct("last", []byte("x")))
	if err := validateNativeDelivery(products); err == nil {
		t.Fatal("aggregate output size plus one accepted")
	}
}

func TestNativeExportCLIFailureNeverWritesPrecommitPayload(t *testing.T) {
	requireStaticNativeTest(t)
	for _, mode := range []string{"empty flag", "relative", "overlap", "test failure"} {
		t.Run(mode, func(t *testing.T) {
			root := makeNativeBuiltinFixture(t)
			dir := t.TempDir()
			export := dir
			switch mode {
			case "empty flag":
				export = ""
			case "relative":
				export = "relative"
			case "overlap":
				export = filepath.Join(root, "empty")
				if err := os.Mkdir(export, 0o700); err != nil {
					t.Fatal(err)
				}
			case "test failure":
				path := filepath.Join(root, "pkg", "BUILD")
				data, err := os.ReadFile(path)
				if err != nil {
					t.Fatal(err)
				}
				data = bytes.Replace(data, []byte("remove tested.bin"), []byte("remove missing.bin"), 1)
				if err := os.WriteFile(path, data, 0o600); err != nil {
					t.Fatal(err)
				}
			}
			var stdout, stderr bytes.Buffer
			status := runNativeBuild([]string{"--check", "--root", root, "--package", "pkg", "--export-dir", export}, &stdout, &stderr)
			if status == 0 || stdout.Len() != 0 || stderr.Len() == 0 {
				t.Fatalf("status=%d stdout=%q stderr=%q", status, stdout.String(), stderr.String())
			}
			if entries, err := os.ReadDir(dir); err != nil || len(entries) != 0 {
				t.Fatalf("failure published payload: %v %v", entries, err)
			}
		})
	}
}

func TestNativeExportReceiptFailureDoesNotRetryOrDeleteTransport(t *testing.T) {
	requireStaticNativeTest(t)
	dir := t.TempDir()
	writer := &nativeCountWriter{n: 1}
	err := executeNativeBuildWithExport(nativeExportControl(t), makeNativeBuiltinFixture(t), "pkg", nil, writer, dir)
	var failure *nativeBuildFailure
	if !errors.As(err, &failure) || failure.Code != "INTERNAL" || writer.writes != 1 {
		t.Fatalf("receipt failure=%+v writes=%d err=%v", failure, writer.writes, err)
	}
	// Postcommit I/O cannot be rolled back. Caller-visible transport is not a
	// product result without exit zero and a complete valid receipt.
	if data, err := os.ReadFile(filepath.Join(dir, "000000.blob")); err != nil || string(data) != "frozen" {
		t.Fatalf("caller-owned transport was lost: %q %v", data, err)
	}
}

func TestNativeExportSinkFailureHasOutputCode(t *testing.T) {
	requireStaticNativeTest(t)
	prepared, err := prepareNativeRun(makeNativeBuiltinFixture(t), "pkg", "", nil)
	if err != nil {
		t.Fatal(err)
	}
	want := errors.New("sink unavailable")
	sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error { return want }}
	var stdout bytes.Buffer
	err = executePreparedNativeBuild(nativeExportControl(t), prepared, &stdout, sink)
	var failure *nativeBuildFailure
	if !errors.As(err, &failure) || failure.Code != "OUTPUT" || !errors.Is(err, want) || stdout.Len() != 0 {
		t.Fatalf("failure=%+v err=%v receipt=%q", failure, err, stdout.String())
	}
}
