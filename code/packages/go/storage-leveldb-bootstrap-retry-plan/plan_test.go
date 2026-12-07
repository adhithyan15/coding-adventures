package storageleveldbbootstrapretryplan

import (
	"bytes"
	"errors"
	"testing"

	storageleveldbbootstrapassess "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-assess"
	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
	storageleveldbbootstrappublish "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-publish"
)

func file(data []byte) storageleveldbbootstrapassess.File {
	return storageleveldbbootstrapassess.File{Present: true, Regular: true, Data: bytes.Clone(data)}
}

func compose(t *testing.T, snapshot storageleveldbbootstrapassess.Snapshot) Plan {
	t.Helper()
	got, err := Compose(snapshot, 64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	return got
}

func findWrite(plan Plan, name string) (Action, bool) {
	for _, action := range plan.Actions {
		if action.Kind == OperationWriteAt && action.Name == name {
			return action, true
		}
	}
	return Action{}, false
}

func TestComposeEmptyAndManifestPrefixActions(t *testing.T) {
	bootstrap, err := storageleveldbbootstrapplan.Compose(64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	empty := compose(t, storageleveldbbootstrapassess.Snapshot{Entries: []string{"LOCK"}})
	wantKinds := []Operation{
		OperationCreateExclusive, OperationWriteAt, OperationSyncFile, OperationCloseFile,
		OperationCreateExclusive, OperationSyncFile, OperationCloseFile, OperationSyncDirectory,
		OperationCreateExclusive, OperationWriteAt, OperationSyncFile, OperationCloseFile,
		OperationPublishNoReplace, OperationSyncDirectory, OperationValidateOpen,
	}
	if empty.Projection != storageleveldbbootstrapassess.ProjectionEmpty || len(empty.Actions) != len(wantKinds) {
		t.Fatalf("empty plan projection=%s action count=%d", empty.Projection, len(empty.Actions))
	}
	for index, want := range wantKinds {
		if empty.Actions[index].Kind != want {
			t.Fatalf("action %d kind=%v, want %v", index, empty.Actions[index].Kind, want)
		}
	}
	for _, action := range empty.Actions {
		if action.Kind == OperationCreateExclusive && action.Mode != 0644 {
			t.Fatalf("create mode=%#o, want 0644", action.Mode)
		}
	}

	prefix := bytes.Clone(bootstrap.Manifest[:9])
	snapshot := storageleveldbbootstrapassess.Snapshot{Entries: []string{"LOCK", bootstrap.ManifestName}, Manifest: file(prefix)}
	partial := compose(t, snapshot)
	write, ok := findWrite(partial, bootstrap.ManifestName)
	if !ok || partial.Actions[0].Kind != OperationVerifyExisting || !bytes.Equal(partial.Actions[0].Expected, prefix) || write.Offset != int64(len(prefix)) || !bytes.Equal(write.Data, bootstrap.Manifest[len(prefix):]) {
		t.Fatalf("partial manifest actions verify=%+v write=%+v", partial.Actions[0], write)
	}
	copyData := bytes.Clone(write.Data)
	for index := range snapshot.Manifest.Data {
		snapshot.Manifest.Data[index] ^= 0xff
	}
	if again, ok := findWrite(partial, bootstrap.ManifestName); !ok || !bytes.Equal(again.Data, copyData) || !bytes.Equal(partial.Actions[0].Expected, prefix) {
		t.Fatalf("plan changed after caller mutation: %+v", partial)
	}
}

func TestComposeCurrentTempWritesOnlySuffixAndOmitsEmptySuffix(t *testing.T) {
	bootstrap, err := storageleveldbbootstrapplan.Compose(64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	for offset := 0; offset <= len(bootstrap.Current); offset++ {
		snapshot := storageleveldbbootstrapassess.Snapshot{
			Entries:    []string{"LOCK", bootstrap.ManifestName, bootstrap.WALName, storageleveldbbootstrappublish.CurrentTempName},
			Manifest:   file(bootstrap.Manifest),
			WAL:        file(nil),
			CurrentTmp: file(bootstrap.Current[:offset]),
		}
		plan := compose(t, snapshot)
		write, ok := findWrite(plan, storageleveldbbootstrappublish.CurrentTempName)
		if offset < len(bootstrap.Current) {
			if !ok || write.Offset != int64(offset) || !bytes.Equal(write.Data, bootstrap.Current[offset:]) {
				t.Fatalf("temp prefix offset=%d suffix action=%+v", offset, write)
			}
		} else if ok {
			t.Fatal("complete staging CURRENT received an empty/rewrite action")
		}
		if plan.Actions[len(plan.Actions)-1].Kind != OperationValidateOpen {
			t.Fatalf("temp prefix offset=%d final action=%v", offset, plan.Actions[len(plan.Actions)-1].Kind)
		}
	}
}

func TestComposeResyncsExistingDataBeforeAuthority(t *testing.T) {
	bootstrap, err := storageleveldbbootstrapplan.Compose(64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	snapshot := storageleveldbbootstrapassess.Snapshot{
		Entries:  []string{"LOCK", bootstrap.ManifestName, bootstrap.WALName},
		Manifest: file(bootstrap.Manifest),
		WAL:      file(nil),
	}
	dataPlan := compose(t, snapshot)
	if dataPlan.Actions[0].Kind != OperationVerifyExisting || dataPlan.Actions[1].Kind != OperationVerifyExisting {
		t.Fatalf("data verification actions=%+v", dataPlan.Actions[:2])
	}
	if dataPlan.Actions[2].Kind != OperationSyncFile || dataPlan.Actions[3].Kind != OperationCloseFile || dataPlan.Actions[4].Kind != OperationSyncFile || dataPlan.Actions[5].Kind != OperationCloseFile || dataPlan.Actions[6].Kind != OperationSyncDirectory {
		t.Fatalf("existing data barrier=%+v", dataPlan.Actions[:7])
	}
	for _, action := range dataPlan.Actions {
		if action.Kind == OperationCreateExclusive && action.Name == bootstrap.WALName {
			t.Fatal("existing WAL scheduled for creation")
		}
	}

	snapshot.Entries = []string{"LOCK", bootstrap.CurrentName, bootstrap.ManifestName, bootstrap.WALName}
	snapshot.Current = file(bootstrap.Current)
	published := compose(t, snapshot)
	var currentSync, directorySync bool
	for _, action := range published.Actions {
		currentSync = currentSync || action.Kind == OperationSyncFile && action.Name == bootstrap.CurrentName
		directorySync = directorySync || action.Kind == OperationSyncDirectory
	}
	if !currentSync || !directorySync || published.Actions[len(published.Actions)-1].Kind != OperationValidateOpen {
		t.Fatalf("published plan omitted durability/validation: %+v", published.Actions)
	}
}

func TestComposeRefusesUnrecognizedAndPreservesLowerError(t *testing.T) {
	snapshot := storageleveldbbootstrapassess.Snapshot{Entries: []string{"LOCK", "000007.log"}}
	if got, err := Compose(snapshot, 64, 1024); !errors.Is(err, ErrUnrecognized) || len(got.Actions) != 0 {
		t.Fatalf("foreign snapshot=(%+v,%v)", got, err)
	}
	_, wantErr := storageleveldbbootstrapplan.Compose(-1, 1024)
	if got, err := Compose(storageleveldbbootstrapassess.Snapshot{Entries: []string{"LOCK"}}, -1, 1024); err != wantErr || got.Projection != 0 || len(got.Actions) != 0 {
		t.Fatalf("lower error=(%+v,%v), want exact %v", got, err, wantErr)
	}
}

func FuzzComposeManifestSuffixPreservesPrefix(f *testing.F) {
	bootstrap, err := storageleveldbbootstrapplan.Compose(64, 1024)
	if err != nil {
		f.Fatal(err)
	}
	f.Add([]byte{})
	f.Add(bytes.Clone(bootstrap.Manifest[:len(bootstrap.Manifest)/2]))
	f.Add(bytes.Clone(bootstrap.Manifest))
	f.Add([]byte("foreign"))
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 128 {
			return
		}
		snapshot := storageleveldbbootstrapassess.Snapshot{Entries: []string{"LOCK", bootstrap.ManifestName}, Manifest: file(data)}
		plan, err := Compose(snapshot, 64, 1024)
		if len(data) <= len(bootstrap.Manifest) && bytes.Equal(data, bootstrap.Manifest[:len(data)]) {
			if err != nil {
				t.Fatal(err)
			}
			write, ok := findWrite(plan, bootstrap.ManifestName)
			if len(data) < len(bootstrap.Manifest) && (!ok || write.Offset != int64(len(data)) || !bytes.Equal(write.Data, bootstrap.Manifest[len(data):])) {
				t.Fatalf("prefix len=%d planned write=%+v", len(data), write)
			}
			if len(data) == len(bootstrap.Manifest) && ok {
				t.Fatalf("complete manifest planned rewrite=%+v", write)
			}
		} else if !errors.Is(err, ErrUnrecognized) || len(plan.Actions) != 0 {
			t.Fatalf("nonprefix bytes admitted: plan=%+v err=%v", plan, err)
		}
	})
}
