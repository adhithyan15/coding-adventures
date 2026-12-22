package storageleveldbreadwrite

import (
	"errors"
	"io"
	"io/fs"
	"os"
	"reflect"
	"testing"

	storageleveldbbootstrappublish "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-publish"
	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	storageleveldbdirectoryrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-recovery"
	storageleveldbwalprepare "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-prepare"
	storageleveldbwaltailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore"
)

type createReceiptCloser struct {
	events *[]string
	name   string
	err    error
	calls  int
}

func (closer *createReceiptCloser) Close() error {
	closer.calls++
	*closer.events = append(*closer.events, closer.name+".close")
	return closer.err
}

type createReceiptBootstrap struct {
	events *[]string
	err    error
	calls  int
}

type nilMapBootstrap map[string]struct{}

func (nilMapBootstrap) Lstat(string) (fs.FileInfo, error) { return nil, fs.ErrNotExist }
func (nilMapBootstrap) CreateExclusive(string, fs.FileMode) (storageleveldbbootstrappublish.File, error) {
	return nil, errors.New("unused")
}
func (nilMapBootstrap) PublishNoReplace(string, string) error { return nil }
func (nilMapBootstrap) Sync() error                           { return nil }
func (nilMapBootstrap) Close() error                          { return nil }

func (directory *createReceiptBootstrap) Lstat(string) (fs.FileInfo, error) {
	return nil, fs.ErrNotExist
}
func (directory *createReceiptBootstrap) CreateExclusive(string, fs.FileMode) (storageleveldbbootstrappublish.File, error) {
	return nil, errors.New("unused")
}
func (directory *createReceiptBootstrap) PublishNoReplace(string, string) error { return nil }
func (directory *createReceiptBootstrap) Sync() error                           { return nil }
func (directory *createReceiptBootstrap) Close() error {
	directory.calls++
	*directory.events = append(*directory.events, "bootstrap.close")
	return directory.err
}

type createReceiptRotation struct {
	events *[]string
	err    error
	calls  int
}

type nilMapRotation map[string]struct{}

func (nilMapRotation) CreateExclusive(string) (storageleveldbwalprepare.File, error) {
	return nil, errors.New("unused")
}
func (nilMapRotation) Sync() error            { return nil }
func (nilMapRotation) RemoveWAL(string) error { return nil }
func (nilMapRotation) Close() error           { return nil }

func (*createReceiptRotation) CreateExclusive(string) (storageleveldbwalprepare.File, error) {
	return nil, errors.New("unused")
}
func (*createReceiptRotation) Sync() error            { return nil }
func (*createReceiptRotation) RemoveWAL(string) error { return nil }
func (directory *createReceiptRotation) Close() error {
	directory.calls++
	*directory.events = append(*directory.events, "rotation.close")
	return directory.err
}

type createReceiptScenario struct {
	events       []string
	lease        *createReceiptCloser
	acquisition  storageleveldbdirectorylock.AcquisitionReceipt
	bootstrap    *createReceiptBootstrap
	rotation     *createReceiptRotation
	acquireErr   error
	freshErr     error
	bootstrapErr error
	publishErr   error
	rotationErr  error
	openErr      error
	flushErr     error
	recovery     storageleveldbwaltailrestore.Receipt
	bootstrapRec storageleveldbbootstrappublish.Receipt
}

func newCreateReceiptScenario() *createReceiptScenario {
	scenario := &createReceiptScenario{}
	scenario.lease = &createReceiptCloser{events: &scenario.events, name: "lease"}
	scenario.acquisition = storageleveldbdirectorylock.AcquisitionReceipt{HandleAcquired: true, LeaseTransferred: true}
	scenario.bootstrap = &createReceiptBootstrap{events: &scenario.events}
	scenario.rotation = &createReceiptRotation{events: &scenario.events}
	return scenario
}

func (scenario *createReceiptScenario) lifecycle() lockedCreateLifecycle {
	return lockedCreateLifecycle{
		acquireLease: func(*os.Root) (io.Closer, storageleveldbdirectorylock.AcquisitionReceipt, error) {
			scenario.events = append(scenario.events, "acquire")
			if scenario.acquireErr != nil {
				return nil, scenario.acquisition, scenario.acquireErr
			}
			return scenario.lease, scenario.acquisition, nil
		},
		checkFresh: func(*os.Root) error {
			scenario.events = append(scenario.events, "fresh")
			return scenario.freshErr
		},
		openBootstrap: func(*os.Root) (createBootstrapDirectory, error) {
			scenario.events = append(scenario.events, "bootstrap.open")
			if scenario.bootstrapErr != nil {
				return nil, scenario.bootstrapErr
			}
			return scenario.bootstrap, scenario.bootstrapErr
		},
		publish: func(createBootstrapDirectory, int, uint32) (storageleveldbbootstrappublish.Receipt, error) {
			scenario.events = append(scenario.events, "publish")
			return scenario.bootstrapRec, scenario.publishErr
		},
		openRotation: func(*os.Root) (rotationDirectory, error) {
			scenario.events = append(scenario.events, "rotation.open")
			return scenario.rotation, scenario.rotationErr
		},
		openRoot: func(*os.Root, storageleveldbdirectoryrecovery.Limits) (DB, storageleveldbwaltailrestore.Receipt, error) {
			scenario.events = append(scenario.events, "root.open")
			if scenario.openErr != nil {
				return DB{}, scenario.recovery, scenario.openErr
			}
			return DB{state: &state{}}, scenario.recovery, scenario.openErr
		},
		openFlushRoot: func(*os.Root) (*os.Root, error) {
			scenario.events = append(scenario.events, "flush.root")
			return nil, scenario.flushErr
		},
	}
}

func createReceiptRoot(t *testing.T) *os.Root {
	t.Helper()
	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = root.Close() })
	return root
}

func TestCreateLockedRootWithReceiptCleanupOrderingAndIdentity(t *testing.T) {
	primary := errors.New("publish failed")
	bootstrapClose := errors.New("bootstrap close failed")
	leaseClose := errors.New("lease close failed")
	scenario := newCreateReceiptScenario()
	scenario.publishErr = primary
	scenario.bootstrap.err = bootstrapClose
	scenario.lease.err = leaseClose
	scenario.bootstrapRec = storageleveldbbootstrappublish.Receipt{Stage: storageleveldbbootstrappublish.StageManifestCreated}

	_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), scenario.lifecycle())
	if err != primary {
		t.Fatalf("primary error identity=%p, want %p (%v)", err, primary, err)
	}
	if receipt.Bootstrap != scenario.bootstrapRec {
		t.Fatalf("Bootstrap=%+v, want %+v", receipt.Bootstrap, scenario.bootstrapRec)
	}
	if receipt.BootstrapAdapter.CloseError != bootstrapClose || receipt.DirectoryLease.CloseError != leaseClose {
		t.Fatalf("cleanup errors=%+v", receipt)
	}
	wantEvents := []string{"acquire", "fresh", "bootstrap.open", "publish", "bootstrap.close", "lease.close"}
	if !reflect.DeepEqual(scenario.events, wantEvents) {
		t.Fatalf("events=%v, want %v", scenario.events, wantEvents)
	}
	if scenario.bootstrap.calls != 1 || scenario.lease.calls != 1 || receipt.OpenAttempted {
		t.Fatalf("calls/open=%d/%d/%v receipt=%+v", scenario.bootstrap.calls, scenario.lease.calls, receipt.OpenAttempted, receipt)
	}
}

func TestCreateLockedRootWithReceiptBootstrapCloseRefusalBecomesPrimary(t *testing.T) {
	bootstrapClose := errors.New("bootstrap close refused")
	leaseClose := errors.New("lease close refused")
	scenario := newCreateReceiptScenario()
	scenario.bootstrap.err = bootstrapClose
	scenario.lease.err = leaseClose
	_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), scenario.lifecycle())
	if err != bootstrapClose {
		t.Fatalf("primary error identity=%p, want %p", err, bootstrapClose)
	}
	if receipt.BootstrapAdapter.CloseError != bootstrapClose || receipt.DirectoryLease.CloseError != leaseClose {
		t.Fatalf("cleanup errors=%+v", receipt)
	}
	wantEvents := []string{"acquire", "fresh", "bootstrap.open", "publish", "bootstrap.close", "lease.close"}
	if !reflect.DeepEqual(scenario.events, wantEvents) {
		t.Fatalf("events=%v, want %v", scenario.events, wantEvents)
	}
}

func TestCreateLockedRootWithReceiptCarriesFailedRecoveryAndClosesInOrder(t *testing.T) {
	openErr := errors.New("open root refused")
	rotationClose := errors.New("rotation close refused")
	leaseClose := errors.New("lease close refused")
	scenario := newCreateReceiptScenario()
	scenario.openErr = openErr
	scenario.recovery = storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageTruncateAttempted}
	scenario.rotation.err = rotationClose
	scenario.lease.err = leaseClose

	_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), scenario.lifecycle())
	if err != openErr {
		t.Fatalf("primary error identity=%p, want %p", err, openErr)
	}
	if !receipt.OpenAttempted || receipt.Recovery != scenario.recovery {
		t.Fatalf("failed recovery evidence=%+v", receipt)
	}
	if receipt.RotationAdapter.CloseError != rotationClose || receipt.DirectoryLease.CloseError != leaseClose {
		t.Fatalf("cleanup receipt=%+v", receipt)
	}
	wantEvents := []string{"acquire", "fresh", "bootstrap.open", "publish", "bootstrap.close", "rotation.open", "root.open", "rotation.close", "lease.close"}
	if !reflect.DeepEqual(scenario.events, wantEvents) {
		t.Fatalf("events=%v, want %v", scenario.events, wantEvents)
	}
}

func TestCreateLockedRootWithReceiptTransfersResourcesAndPreservesRotationRefusal(t *testing.T) {
	scenario := newCreateReceiptScenario()
	scenario.rotationErr = errors.New("rotation unavailable")
	scenario.rotation = nil
	scenario.recovery = storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageTruncateAttempted}

	db, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), scenario.lifecycle())
	if err != nil {
		t.Fatal(err)
	}
	if !receipt.OpenAttempted || receipt.Recovery != scenario.recovery || !receipt.DirectoryLease.Transferred {
		t.Fatalf("receipt=%+v", receipt)
	}
	if receipt.RotationAdapter.Acquired || receipt.RotationAdapter.Transferred || receipt.RotationAdapter.CloseAttempted {
		t.Fatalf("nil optional rotation adapter receipt=%+v", receipt.RotationAdapter)
	}
	if db.state.rotationErr != scenario.rotationErr || db.state.directoryLease != scenario.lease {
		t.Fatalf("DB resource transfer rotationErr=%v lease=%T", db.state.rotationErr, db.state.directoryLease)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if scenario.lease.calls != 1 {
		t.Fatalf("transferred lease Close calls=%d, want one from DB.Close", scenario.lease.calls)
	}
}

func TestCreateLockedRootWithReceiptTransfersRotationAdapter(t *testing.T) {
	scenario := newCreateReceiptScenario()
	db, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), scenario.lifecycle())
	if err != nil {
		t.Fatal(err)
	}
	if !receipt.DirectoryLease.Transferred || !receipt.RotationAdapter.Acquired || !receipt.RotationAdapter.Transferred {
		t.Fatalf("receipt=%+v", receipt)
	}
	if scenario.rotation.calls != 0 || scenario.lease.calls != 0 {
		t.Fatalf("helper closed transferred resources: rotation=%d lease=%d", scenario.rotation.calls, scenario.lease.calls)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if scenario.rotation.calls != 1 || scenario.lease.calls != 1 {
		t.Fatalf("DB.Close did not own transferred resources: rotation=%d lease=%d", scenario.rotation.calls, scenario.lease.calls)
	}
}

func TestCreateLockedRootWithReceiptFinalFlushRootRefusalStillTransfersDB(t *testing.T) {
	scenario := newCreateReceiptScenario()
	scenario.flushErr = errors.New("flush root unavailable")
	db, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), scenario.lifecycle())
	if err != nil || db.state == nil || db.state.flushUnavailable != scenario.flushErr {
		t.Fatalf("db=%+v err=%v", db, err)
	}
	if !receipt.DirectoryLease.Transferred || scenario.lease.calls != 0 || scenario.events[len(scenario.events)-1] != "flush.root" {
		t.Fatalf("receipt=%+v events=%v lease calls=%d", receipt, scenario.events, scenario.lease.calls)
	}
}

func TestCreateLockedRootWithReceiptRefusesUnownedOpenRootResult(t *testing.T) {
	scenario := newCreateReceiptScenario()
	lifecycle := scenario.lifecycle()
	lifecycle.openRoot = func(*os.Root, storageleveldbdirectoryrecovery.Limits) (DB, storageleveldbwaltailrestore.Receipt, error) {
		scenario.events = append(scenario.events, "root.open")
		return DB{}, storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageTruncateAttempted}, nil
	}
	_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), lifecycle)
	if err != errLockedCreateLifecycleInvalid || !receipt.OpenAttempted || receipt.Recovery.Stage != storageleveldbwaltailrestore.StageTruncateAttempted {
		t.Fatalf("err=%v receipt=%+v", err, receipt)
	}
	if !receipt.RotationAdapter.CloseAttempted || !receipt.DirectoryLease.CloseAttempted || scenario.rotation.calls != 1 || scenario.lease.calls != 1 {
		t.Fatalf("invalid DB cleanup receipt=%+v events=%v", receipt, scenario.events)
	}
}

func TestCreateLockedRootWithReceiptRefusalsCloseOnlyAcquiredResources(t *testing.T) {
	primary := errors.New("freshness refused")
	scenario := newCreateReceiptScenario()
	scenario.freshErr = primary
	_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), scenario.lifecycle())
	if err != primary || scenario.lease.calls != 1 || scenario.bootstrap.calls != 0 {
		t.Fatalf("err=%p lease calls=%d bootstrap calls=%d receipt=%+v", err, scenario.lease.calls, scenario.bootstrap.calls, receipt)
	}
	if !receipt.DirectoryLease.Acquired || !receipt.DirectoryLease.CloseAttempted || receipt.BootstrapAdapter.Acquired {
		t.Fatalf("freshness refusal receipt=%+v", receipt)
	}

	noAcquire := newCreateReceiptScenario()
	noAcquire.acquireErr = primary
	noAcquire.acquisition = storageleveldbdirectorylock.AcquisitionReceipt{HandleAcquired: true, CloseAttempted: true, CloseError: errors.New("lower close refused")}
	_, receipt, err = createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), noAcquire.lifecycle())
	if err != primary || noAcquire.lease.calls != 0 || receipt.DirectoryLease.Acquired || !receipt.Acquisition.CloseAttempted || receipt.Acquisition.LeaseTransferred {
		t.Fatalf("acquisition refusal err=%p calls=%d receipt=%+v", err, noAcquire.lease.calls, receipt)
	}
}

func TestCreateLockedRootWithReceiptBootstrapOpenRefusalClosesLeaseOnly(t *testing.T) {
	primary := errors.New("bootstrap adapter open refused")
	scenario := newCreateReceiptScenario()
	scenario.bootstrapErr = primary
	_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), scenario.lifecycle())
	if err != primary || scenario.lease.calls != 1 || scenario.bootstrap.calls != 0 || receipt.BootstrapAdapter.Acquired {
		t.Fatalf("err=%p lease=%d bootstrap=%d receipt=%+v", err, scenario.lease.calls, scenario.bootstrap.calls, receipt)
	}
	if !reflect.DeepEqual(scenario.events, []string{"acquire", "fresh", "bootstrap.open", "lease.close"}) {
		t.Fatalf("events=%v", scenario.events)
	}
}

func TestCreateLockedRootWithReceiptRejectsInvalidLifecycleResults(t *testing.T) {
	t.Run("nil lease", func(t *testing.T) {
		scenario := newCreateReceiptScenario()
		lifecycle := scenario.lifecycle()
		lifecycle.acquireLease = func(*os.Root) (io.Closer, storageleveldbdirectorylock.AcquisitionReceipt, error) {
			return nil, storageleveldbdirectorylock.AcquisitionReceipt{}, nil
		}
		_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), lifecycle)
		if err != errLockedCreateLifecycleInvalid || len(scenario.events) != 0 || receipt.DirectoryLease.Acquired {
			t.Fatalf("err=%v events=%v receipt=%+v", err, scenario.events, receipt)
		}
	})
	t.Run("nil bootstrap adapter", func(t *testing.T) {
		scenario := newCreateReceiptScenario()
		lifecycle := scenario.lifecycle()
		lifecycle.openBootstrap = func(*os.Root) (createBootstrapDirectory, error) { return nil, nil }
		_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), lifecycle)
		if err != errLockedCreateLifecycleInvalid || scenario.lease.calls != 1 || receipt.BootstrapAdapter.Acquired {
			t.Fatalf("err=%v lease calls=%d receipt=%+v", err, scenario.lease.calls, receipt)
		}
	})
	t.Run("typed nil bootstrap adapter", func(t *testing.T) {
		scenario := newCreateReceiptScenario()
		lifecycle := scenario.lifecycle()
		var adapter *createReceiptBootstrap
		lifecycle.openBootstrap = func(*os.Root) (createBootstrapDirectory, error) { return adapter, nil }
		_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), lifecycle)
		if err != errLockedCreateLifecycleInvalid || scenario.lease.calls != 1 || receipt.BootstrapAdapter.Acquired {
			t.Fatalf("err=%v lease calls=%d receipt=%+v", err, scenario.lease.calls, receipt)
		}
	})
	t.Run("nil map bootstrap adapter", func(t *testing.T) {
		scenario := newCreateReceiptScenario()
		lifecycle := scenario.lifecycle()
		var adapter nilMapBootstrap
		lifecycle.openBootstrap = func(*os.Root) (createBootstrapDirectory, error) { return adapter, nil }
		_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), lifecycle)
		if err != errLockedCreateLifecycleInvalid || scenario.lease.calls != 1 || receipt.BootstrapAdapter.Acquired {
			t.Fatalf("err=%v lease calls=%d receipt=%+v", err, scenario.lease.calls, receipt)
		}
	})
	t.Run("nil rotation adapter without error", func(t *testing.T) {
		scenario := newCreateReceiptScenario()
		lifecycle := scenario.lifecycle()
		lifecycle.openRotation = func(*os.Root) (rotationDirectory, error) { return nil, nil }
		_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), lifecycle)
		if err != errLockedCreateLifecycleInvalid || scenario.lease.calls != 1 || receipt.OpenAttempted {
			t.Fatalf("err=%v lease calls=%d receipt=%+v", err, scenario.lease.calls, receipt)
		}
	})
	t.Run("typed nil lease", func(t *testing.T) {
		scenario := newCreateReceiptScenario()
		lifecycle := scenario.lifecycle()
		var lease *createReceiptCloser
		lifecycle.acquireLease = func(*os.Root) (io.Closer, storageleveldbdirectorylock.AcquisitionReceipt, error) {
			return lease, storageleveldbdirectorylock.AcquisitionReceipt{}, nil
		}
		_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), lifecycle)
		if err != errLockedCreateLifecycleInvalid || len(scenario.events) != 0 || receipt.DirectoryLease.Acquired {
			t.Fatalf("err=%v events=%v receipt=%+v", err, scenario.events, receipt)
		}
	})
	t.Run("zero lease", func(t *testing.T) {
		scenario := newCreateReceiptScenario()
		lifecycle := scenario.lifecycle()
		lifecycle.acquireLease = func(*os.Root) (io.Closer, storageleveldbdirectorylock.AcquisitionReceipt, error) {
			return storageleveldbdirectorylock.Lease{}, storageleveldbdirectorylock.AcquisitionReceipt{}, nil
		}
		_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), lifecycle)
		if err != errLockedCreateLifecycleInvalid || len(scenario.events) != 0 || receipt.DirectoryLease.Acquired {
			t.Fatalf("err=%v events=%v receipt=%+v", err, scenario.events, receipt)
		}
	})
	t.Run("typed nil rotation adapter", func(t *testing.T) {
		scenario := newCreateReceiptScenario()
		lifecycle := scenario.lifecycle()
		var rotation *createReceiptRotation
		lifecycle.openRotation = func(*os.Root) (rotationDirectory, error) { return rotation, nil }
		_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), lifecycle)
		if err != errLockedCreateLifecycleInvalid || scenario.lease.calls != 1 || receipt.OpenAttempted {
			t.Fatalf("err=%v lease calls=%d receipt=%+v", err, scenario.lease.calls, receipt)
		}
	})
	t.Run("nil map rotation adapter", func(t *testing.T) {
		scenario := newCreateReceiptScenario()
		lifecycle := scenario.lifecycle()
		var rotation nilMapRotation
		lifecycle.openRotation = func(*os.Root) (rotationDirectory, error) { return rotation, nil }
		_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), lifecycle)
		if err != errLockedCreateLifecycleInvalid || scenario.lease.calls != 1 || receipt.OpenAttempted {
			t.Fatalf("err=%v lease calls=%d receipt=%+v", err, scenario.lease.calls, receipt)
		}
	})
}

func TestCreateLockedRootWithReceiptNilRootPrecedesLifecycle(t *testing.T) {
	scenario := newCreateReceiptScenario()
	_, receipt, err := createLockedRootWithLifecycle(nil, testLimits(), scenario.lifecycle())
	if err != ErrNilDirectory || len(scenario.events) != 0 || receipt != (CreateLockedReceipt{}) {
		t.Fatalf("err=%v events=%v receipt=%+v", err, scenario.events, receipt)
	}
}

func TestNilDynamicResourceCoversNilAbleInterfaceKinds(t *testing.T) {
	var nilChannel chan struct{}
	var nilFunction func()
	var nilMap map[string]struct{}
	var nilPointer *createReceiptCloser
	var nilSlice []byte
	for name, resource := range map[string]any{
		"nil interface": nil,
		"nil channel":   nilChannel,
		"nil function":  nilFunction,
		"nil map":       nilMap,
		"nil pointer":   nilPointer,
		"nil slice":     nilSlice,
	} {
		if !nilDynamicResource(resource) {
			t.Errorf("%s was accepted as nonnil", name)
		}
	}
	if nilDynamicResource(0) {
		t.Fatal("non-nil scalar was rejected")
	}
}

func FuzzCreateLockedRootReceiptLifecycle(f *testing.F) {
	for _, seed := range []byte{0, 1, 2, 3, 4, 5, 6, 7} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, mode byte) {
		mode &= 7
		scenario := newCreateReceiptScenario()
		failure := errors.New("scripted lifecycle refusal")
		switch mode {
		case 1:
			scenario.freshErr = failure
		case 2:
			scenario.bootstrapErr = failure
		case 3:
			scenario.publishErr = failure
		case 4:
			scenario.bootstrap.err = failure
		case 5:
			scenario.rotationErr = failure
			scenario.rotation = nil
		case 6:
			scenario.openErr = failure
		case 7:
			scenario.openErr = failure
			scenario.rotation.err = failure
		}
		_, receipt, err := createLockedRootWithLifecycle(createReceiptRoot(t), testLimits(), scenario.lifecycle())
		if mode == 0 || mode == 5 || mode == 7 {
			if mode == 7 {
				if err != failure || !receipt.RotationAdapter.CloseAttempted || !receipt.DirectoryLease.CloseAttempted {
					t.Fatalf("rotation close refusal err=%v receipt=%+v", err, receipt)
				}
				return
			}
			if err != nil || !receipt.DirectoryLease.Transferred || !receipt.OpenAttempted {
				t.Fatalf("success/open refusal mode=%d err=%v receipt=%+v", mode, err, receipt)
			}
			return
		}
		if err == nil {
			t.Fatalf("mode=%d unexpectedly succeeded: %+v", mode, receipt)
		}
		if scenario.lease.calls != 1 {
			t.Fatalf("mode=%d lease closes=%d receipt=%+v", mode, scenario.lease.calls, receipt)
		}
	})
}
