package storageleveldbreadwrite

import (
	"errors"
	"io"
	"io/fs"
	"os"
	"reflect"
	"testing"

	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	storageleveldbwallinuxdirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-linux-directory"
	storageleveldbwalprepare "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-prepare"
	storageleveldbwaltailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore"
)

type receiptTestCloser struct {
	name  string
	err   error
	calls int
	order *[]string
}

func (closer *receiptTestCloser) Close() error {
	closer.calls++
	if closer.order != nil {
		*closer.order = append(*closer.order, closer.name)
	}
	return closer.err
}

type receiptTestRotationDirectory struct{ receiptTestCloser }

func (*receiptTestRotationDirectory) CreateExclusive(string) (storageleveldbwalprepare.File, error) {
	return nil, errors.New("unexpected create")
}
func (*receiptTestRotationDirectory) Sync() error            { return nil }
func (*receiptTestRotationDirectory) RemoveWAL(string) error { return fs.ErrNotExist }

func TestLockedOpenReceiptPreservesPrimaryWALAndCleanupErrors(t *testing.T) {
	primaryErr := errors.New("discovery refused")
	adapterErr := errors.New("adapter close refused")
	leaseErr := errors.New("lease close refused")
	walReceipt := storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageSyncUncertain, AppendOffset: 123, Truncated: true}
	order := make([]string, 0, 4)
	lease := &receiptTestCloser{name: "lease-close", err: leaseErr, order: &order}
	adapter := &receiptTestRotationDirectory{receiptTestCloser: receiptTestCloser{name: "adapter-close", err: adapterErr, order: &order}}
	callbacks := 0
	lifecycle := lockedOpenLifecycle{
		acquireLease: func(*os.Root) (io.Closer, error) {
			order = append(order, "acquire")
			return lease, nil
		},
		openRotation: func(*os.Root) (rotationDirectory, error) {
			order = append(order, "rotation-open")
			return adapter, nil
		},
	}
	db, receipt, err := openLockedRootWithDiscoveryReceipt(nil, func() (DB, storageleveldbwaltailrestore.Receipt, error) {
		callbacks++
		order = append(order, "callback")
		return DB{}, walReceipt, primaryErr
	}, lifecycle)
	if db.state != nil || err != primaryErr {
		t.Fatalf("open=(state %v, err %v), want zero DB and exact primary %v", db.state, err, primaryErr)
	}
	if receipt.Recovery != walReceipt {
		t.Fatalf("recovery receipt=%+v, want %+v", receipt.Recovery, walReceipt)
	}
	if !reflect.DeepEqual(order, []string{"acquire", "rotation-open", "callback", "adapter-close", "lease-close"}) {
		t.Fatalf("callback order=%v", order)
	}
	if callbacks != 1 || adapter.calls != 1 || lease.calls != 1 {
		t.Fatalf("calls callback=%d adapter=%d lease=%d", callbacks, adapter.calls, lease.calls)
	}
	if receipt.RotationAdapter != (LockedOpenResourceReceipt{Acquired: true, CloseAttempted: true, CloseError: adapterErr}) {
		t.Fatalf("adapter receipt=%+v", receipt.RotationAdapter)
	}
	if receipt.DirectoryLease != (LockedOpenResourceReceipt{Acquired: true, CloseAttempted: true, CloseError: leaseErr}) {
		t.Fatalf("lease receipt=%+v", receipt.DirectoryLease)
	}
}

func TestLockedOpenReceiptCloseErrorMatrix(t *testing.T) {
	adapterFailure := errors.New("adapter close failure")
	leaseFailure := errors.New("lease close failure")
	primary := errors.New("primary refusal")
	for _, tc := range []struct {
		name       string
		adapterErr error
		leaseErr   error
	}{
		{"nil-close-errors", nil, nil},
		{"adapter-only", adapterFailure, nil},
		{"lease-only", nil, leaseFailure},
		{"simultaneous", adapterFailure, leaseFailure},
	} {
		t.Run(tc.name, func(t *testing.T) {
			lease := &receiptTestCloser{err: tc.leaseErr}
			adapter := &receiptTestRotationDirectory{receiptTestCloser: receiptTestCloser{err: tc.adapterErr}}
			_, receipt, err := openLockedRootWithDiscoveryReceipt(nil, func() (DB, storageleveldbwaltailrestore.Receipt, error) {
				return DB{}, storageleveldbwaltailrestore.Receipt{}, primary
			}, lockedOpenLifecycle{
				acquireLease: func(*os.Root) (io.Closer, error) { return lease, nil },
				openRotation: func(*os.Root) (rotationDirectory, error) { return adapter, nil },
			})
			if err != primary || lease.calls != 1 || adapter.calls != 1 {
				t.Fatalf("primary=%v lease calls=%d adapter calls=%d", err, lease.calls, adapter.calls)
			}
			if receipt.DirectoryLease.CloseError != tc.leaseErr || receipt.RotationAdapter.CloseError != tc.adapterErr {
				t.Fatalf("close error identity mismatch: %+v", receipt)
			}
		})
	}
}

func TestLockedOpenReceiptNilResourcesAndAcquisitionRefusals(t *testing.T) {
	acquireErr := errors.New("lease acquisition refused")
	callbackErr := errors.New("callback refused")
	var adapterCalls, callbackCalls int
	_, receipt, err := openLockedRootWithDiscoveryReceipt(nil, func() (DB, storageleveldbwaltailrestore.Receipt, error) {
		callbackCalls++
		return DB{}, storageleveldbwaltailrestore.Receipt{}, callbackErr
	}, lockedOpenLifecycle{
		acquireLease: func(*os.Root) (io.Closer, error) { return nil, acquireErr },
		openRotation: func(*os.Root) (rotationDirectory, error) {
			adapterCalls++
			return nil, nil
		},
	})
	if err != acquireErr || receipt != (LockedOpenReceipt{}) || adapterCalls != 0 || callbackCalls != 0 {
		t.Fatalf("acquisition refusal receipt=%+v err=%v adapter=%d callback=%d", receipt, err, adapterCalls, callbackCalls)
	}

	var nilAdapterOpenErr = errors.New("optional rotation adapter unavailable")
	lease := &receiptTestCloser{}
	_, receipt, err = openLockedRootWithDiscoveryReceipt(nil, func() (DB, storageleveldbwaltailrestore.Receipt, error) {
		callbackCalls++
		return DB{}, storageleveldbwaltailrestore.Receipt{}, callbackErr
	}, lockedOpenLifecycle{
		acquireLease: func(*os.Root) (io.Closer, error) { return lease, nil },
		openRotation: func(*os.Root) (rotationDirectory, error) {
			adapterCalls++
			return nil, nilAdapterOpenErr
		},
	})
	if err != callbackErr || adapterCalls != 1 || callbackCalls != 1 || lease.calls != 1 {
		t.Fatalf("nil adapter call counts adapter=%d callback=%d lease=%d err=%v", adapterCalls, callbackCalls, lease.calls, err)
	}
	if receipt.RotationAdapter != (LockedOpenResourceReceipt{}) || !receipt.DirectoryLease.CloseAttempted {
		t.Fatalf("nil adapter receipt=%+v", receipt)
	}

	root, openErr := os.OpenRoot(t.TempDir())
	if openErr != nil {
		t.Fatal(openErr)
	}
	defer root.Close()
	lease = &receiptTestCloser{}
	db, receipt, err := openLockedRootWithDiscoveryReceipt(root, func() (DB, storageleveldbwaltailrestore.Receipt, error) {
		callbackCalls++
		return DB{state: &state{}}, storageleveldbwaltailrestore.Receipt{}, nil
	}, lockedOpenLifecycle{
		acquireLease: func(*os.Root) (io.Closer, error) { return lease, nil },
		openRotation: func(*os.Root) (rotationDirectory, error) { return nil, nilAdapterOpenErr },
	})
	if err != nil || db.state == nil {
		t.Fatalf("adapter-open refusal changed callback success: db=%v receipt=%+v err=%v", db.state, receipt, err)
	}
	if db.state.rotationErr != nilAdapterOpenErr {
		t.Fatalf("rotation open error identity=%v want=%v", db.state.rotationErr, nilAdapterOpenErr)
	}
	if receipt.RotationAdapter != (LockedOpenResourceReceipt{}) || !receipt.DirectoryLease.Transferred || receipt.DirectoryLease.CloseAttempted {
		t.Fatalf("optional adapter success receipt=%+v", receipt)
	}
	if err := db.Close(); err != nil || lease.calls != 1 {
		t.Fatalf("DB.Close=%v lease calls=%d", err, lease.calls)
	}

	callbackCalls, adapterCalls = 0, 0
	_, receipt, err = openLockedRootWithDiscoveryReceipt(nil, func() (DB, storageleveldbwaltailrestore.Receipt, error) {
		callbackCalls++
		return DB{}, storageleveldbwaltailrestore.Receipt{}, callbackErr
	}, lockedOpenLifecycle{
		acquireLease: func(*os.Root) (io.Closer, error) { return nil, nil },
		openRotation: func(*os.Root) (rotationDirectory, error) {
			adapterCalls++
			return nil, nil
		},
	})
	if err != errLockedOpenLeaseMissing || receipt != (LockedOpenReceipt{}) || adapterCalls != 0 || callbackCalls != 0 {
		t.Fatalf("missing lease receipt=%+v err=%v adapter=%d callback=%d", receipt, err, adapterCalls, callbackCalls)
	}
	_, receipt, err = openLockedRootWithDiscoveryReceipt(nil, func() (DB, storageleveldbwaltailrestore.Receipt, error) {
		t.Fatal("callback ran after zero-value Lease")
		return DB{}, storageleveldbwaltailrestore.Receipt{}, nil
	}, lockedOpenLifecycle{
		acquireLease: func(*os.Root) (io.Closer, error) { return storageleveldbdirectorylock.Lease{}, nil },
		openRotation: func(*os.Root) (rotationDirectory, error) {
			t.Fatal("adapter opened after zero-value Lease")
			return nil, nil
		},
	})
	if err != errLockedOpenLeaseMissing || receipt != (LockedOpenReceipt{}) {
		t.Fatalf("zero-value lease receipt=%+v err=%v", receipt, err)
	}

	var typedNil *receiptTestCloser
	_, receipt, err = openLockedRootWithDiscoveryReceipt(nil, func() (DB, storageleveldbwaltailrestore.Receipt, error) {
		t.Fatal("callback ran after typed-nil lease")
		return DB{}, storageleveldbwaltailrestore.Receipt{}, nil
	}, lockedOpenLifecycle{
		acquireLease: func(*os.Root) (io.Closer, error) { return typedNil, nil },
		openRotation: func(*os.Root) (rotationDirectory, error) {
			t.Fatal("adapter opened after typed-nil lease")
			return nil, nil
		},
	})
	if err != errLockedOpenLeaseMissing || receipt != (LockedOpenReceipt{}) {
		t.Fatalf("typed-nil lease receipt=%+v err=%v", receipt, err)
	}
}

func TestProductionLockedLifecycleNormalizesNilAdapter(t *testing.T) {
	adapter, err := productionLockedOpenLifecycle().openRotation(nil)
	if adapter != nil || !errors.Is(err, storageleveldbwallinuxdirectory.ErrNilRoot) {
		t.Fatalf("nil root adapter=(%#v,%v), want true nil and ErrNilRoot", adapter, err)
	}
}

func TestLockedOpenReceiptRootCloneRefusalRemainsSuccessfulOpen(t *testing.T) {
	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	lease := &receiptTestCloser{}
	db, receipt, err := openLockedRootWithDiscoveryReceipt(root, func() (DB, storageleveldbwaltailrestore.Receipt, error) {
		return DB{state: &state{}}, storageleveldbwaltailrestore.Receipt{}, nil
	}, lockedOpenLifecycle{
		acquireLease: func(*os.Root) (io.Closer, error) { return lease, nil },
		openRotation: func(*os.Root) (rotationDirectory, error) { return nil, nil },
	})
	if err != nil || db.state == nil || !errors.Is(db.state.flushUnavailable, fs.ErrClosed) {
		t.Fatalf("root clone refusal changed successful callback: db=%v receipt=%+v err=%v", db.state, receipt, err)
	}
	if !receipt.DirectoryLease.Transferred || receipt.DirectoryLease.CloseAttempted || receipt.RotationAdapter != (LockedOpenResourceReceipt{}) {
		t.Fatalf("root clone refusal receipt=%+v", receipt)
	}
	if err := db.Close(); err != nil || lease.calls != 1 {
		t.Fatalf("DB.Close=%v lease calls=%d", err, lease.calls)
	}
}

func TestLockedOpenReceiptTransfersResourcesToDBClose(t *testing.T) {
	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer root.Close()
	adapterErr := errors.New("adapter close refusal")
	leaseErr := errors.New("lease close refusal")
	lease := &receiptTestCloser{err: leaseErr}
	adapter := &receiptTestRotationDirectory{receiptTestCloser: receiptTestCloser{err: adapterErr}}
	walReceipt := storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageReady, AppendOffset: 9}
	db, receipt, err := openLockedRootWithDiscoveryReceipt(root, func() (DB, storageleveldbwaltailrestore.Receipt, error) {
		return DB{state: &state{}}, walReceipt, nil
	}, lockedOpenLifecycle{
		acquireLease: func(*os.Root) (io.Closer, error) { return lease, nil },
		openRotation: func(*os.Root) (rotationDirectory, error) { return adapter, nil },
	})
	if err != nil || db.state == nil || receipt.Recovery != walReceipt {
		t.Fatalf("successful open db=%v receipt=%+v err=%v", db.state, receipt, err)
	}
	if !receipt.DirectoryLease.Acquired || !receipt.DirectoryLease.Transferred || receipt.DirectoryLease.CloseAttempted || receipt.DirectoryLease.CloseError != nil {
		t.Fatalf("lease was not transferred: %+v", receipt.DirectoryLease)
	}
	if !receipt.RotationAdapter.Acquired || !receipt.RotationAdapter.Transferred || receipt.RotationAdapter.CloseAttempted || receipt.RotationAdapter.CloseError != nil {
		t.Fatalf("adapter was not transferred: %+v", receipt.RotationAdapter)
	}
	if lease.calls != 0 || adapter.calls != 0 {
		t.Fatalf("resources closed before DB.Close: adapter=%d lease=%d", adapter.calls, lease.calls)
	}
	if got := db.Close(); got != adapterErr {
		t.Fatalf("DB.Close=%v, want first adapter close refusal %v", got, adapterErr)
	}
	if got := db.Close(); got != adapterErr || lease.calls != 1 || adapter.calls != 1 {
		t.Fatalf("repeated DB.Close=%v calls adapter=%d lease=%d", got, adapter.calls, lease.calls)
	}
}

func TestOpenLockedRootWithRecoveryBudgetReceiptNativeFailureAndSuccess(t *testing.T) {
	requireLinuxLockProfile(t)
	t.Run("discovery-failure", func(t *testing.T) {
		path := writeRootFixture(t)
		if err := os.WriteFile(path+"/CURRENT", []byte("MISSING\n"), 0o600); err != nil {
			t.Fatal(err)
		}
		root, err := os.OpenRoot(path)
		if err != nil {
			t.Fatal(err)
		}
		defer root.Close()
		db, receipt, err := OpenLockedRootWithRecoveryBudgetReceipt(root, testLimits(), 16, exactEmptyWALBudget(1))
		if err == nil || db.state != nil {
			t.Fatalf("malformed open=(%v,%+v)", db.state, receipt)
		}
		if !receipt.DirectoryLease.Acquired || receipt.DirectoryLease.Transferred || !receipt.DirectoryLease.CloseAttempted || receipt.DirectoryLease.CloseError != nil {
			t.Fatalf("lease cleanup receipt=%+v", receipt.DirectoryLease)
		}
		if !receipt.RotationAdapter.Acquired || receipt.RotationAdapter.Transferred || !receipt.RotationAdapter.CloseAttempted || receipt.RotationAdapter.CloseError != nil {
			t.Fatalf("rotation cleanup receipt=%+v", receipt.RotationAdapter)
		}
		if receipt.Recovery != (storageleveldbwaltailrestore.Receipt{}) {
			t.Fatalf("discovery failure WAL receipt=%+v", receipt.Recovery)
		}
		lease, acquireErr := storageleveldbdirectorylock.Acquire(root)
		if acquireErr != nil {
			t.Fatalf("reacquire after nil-error close acknowledgement: %v", acquireErr)
		}
		if err := lease.Close(); err != nil {
			t.Fatal(err)
		}
	})

	t.Run("success-transfer", func(t *testing.T) {
		path := writeRootFixture(t)
		root, err := os.OpenRoot(path)
		if err != nil {
			t.Fatal(err)
		}
		defer root.Close()
		db, receipt, err := OpenLockedRootWithRecoveryBudgetReceipt(root, testLimits(), 16, exactEmptyWALBudget(1))
		if err != nil || db.state == nil || receipt.Recovery.Stage != storageleveldbwaltailrestore.StageReady {
			t.Fatalf("success=(%v,%+v,%v)", db.state, receipt, err)
		}
		for name, resource := range map[string]LockedOpenResourceReceipt{"lease": receipt.DirectoryLease, "adapter": receipt.RotationAdapter} {
			if !resource.Acquired || !resource.Transferred || resource.CloseAttempted || resource.CloseError != nil {
				t.Fatalf("%s success receipt=%+v", name, resource)
			}
		}
		contender, err := os.OpenRoot(path)
		if err != nil {
			t.Fatal(err)
		}
		if lease, acquireErr := storageleveldbdirectorylock.Acquire(contender); !errors.Is(acquireErr, storageleveldbdirectorylock.ErrBusy) {
			if acquireErr == nil {
				_ = lease.Close()
			}
			t.Fatalf("returned DB did not retain lease: %v", acquireErr)
		}
		_ = contender.Close()
		if err := db.Close(); err != nil {
			t.Fatal(err)
		}
		lease, err := storageleveldbdirectorylock.Acquire(root)
		if err != nil {
			t.Fatalf("DB.Close did not release transferred lease: %v", err)
		}
		if err := lease.Close(); err != nil {
			t.Fatal(err)
		}
	})
}

func FuzzLockedOpenCleanupEvidence(f *testing.F) {
	f.Add([]byte{0, 0, 0, 0, 0})
	f.Add([]byte{1, 0, 0, 3, 3})
	f.Add([]byte{2, 1, 0, 0, 0})
	f.Add([]byte{4, 0, 0, 0, 0})
	f.Add([]byte{0, 1, 0, 2, 2})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 5 {
			t.Skip()
		}
		var flags [5]byte
		copy(flags[:], input)
		acquireRefusal := flags[0]&1 != 0
		missingLease := !acquireRefusal && flags[0]&2 != 0
		zeroLease := !acquireRefusal && !missingLease && flags[0]&4 != 0
		nilAdapter := flags[1]&1 != 0
		adapterCloseRefusal := flags[3]&1 != 0
		leaseCloseRefusal := flags[4]&1 != 0
		primaryErr := errors.New("primary callback refusal")
		acquireErr := errors.New("lease acquisition refusal")
		adapterErr := errors.New("adapter close refusal")
		leaseErr := errors.New("lease close refusal")
		walReceipt := storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageNoEffects, AppendOffset: int64(flags[2]), Truncated: flags[2]&1 != 0}
		order := make([]string, 0, 5)
		lease := &receiptTestCloser{name: "lease-close", order: &order}
		if leaseCloseRefusal {
			lease.err = leaseErr
		}
		adapter := &receiptTestRotationDirectory{receiptTestCloser: receiptTestCloser{name: "adapter-close", order: &order}}
		if adapterCloseRefusal {
			adapter.err = adapterErr
		}
		callbacks := 0
		adapterOpens := 0
		lifecycle := lockedOpenLifecycle{
			acquireLease: func(*os.Root) (io.Closer, error) {
				order = append(order, "acquire")
				if acquireRefusal {
					return nil, acquireErr
				}
				if missingLease {
					return nil, nil
				}
				if zeroLease {
					return storageleveldbdirectorylock.Lease{}, nil
				}
				return lease, nil
			},
			openRotation: func(*os.Root) (rotationDirectory, error) {
				adapterOpens++
				order = append(order, "rotation-open")
				if nilAdapter {
					return nil, errors.New("adapter unavailable")
				}
				return adapter, nil
			},
		}
		_, receipt, err := openLockedRootWithDiscoveryReceipt(nil, func() (DB, storageleveldbwaltailrestore.Receipt, error) {
			callbacks++
			order = append(order, "callback")
			return DB{}, walReceipt, primaryErr
		}, lifecycle)
		var wantOrder []string
		var wantErr error
		if acquireRefusal {
			wantOrder, wantErr = []string{"acquire"}, acquireErr
		} else if missingLease || zeroLease {
			wantOrder, wantErr = []string{"acquire"}, errLockedOpenLeaseMissing
		} else {
			wantOrder = []string{"acquire", "rotation-open", "callback"}
			wantErr = primaryErr
			if !nilAdapter {
				wantOrder = append(wantOrder, "adapter-close")
			}
			wantOrder = append(wantOrder, "lease-close")
		}
		if err != wantErr || !reflect.DeepEqual(order, wantOrder) {
			t.Fatalf("err=%v order=%v; want err=%v order=%v", err, order, wantErr, wantOrder)
		}
		wantCallbacks, wantAdapterOpens, wantLeaseCloses, wantAdapterCloses := 1, 1, 1, 0
		if acquireRefusal || missingLease || zeroLease {
			wantCallbacks, wantAdapterOpens, wantLeaseCloses = 0, 0, 0
		} else if !nilAdapter {
			wantAdapterCloses = 1
		}
		if callbacks != wantCallbacks || adapterOpens != wantAdapterOpens || lease.calls != wantLeaseCloses || adapter.calls != wantAdapterCloses {
			t.Fatalf("calls callback=%d adapterOpen=%d adapterClose=%d leaseClose=%d", callbacks, adapterOpens, adapter.calls, lease.calls)
		}
		if acquireRefusal || missingLease || zeroLease {
			if receipt != (LockedOpenReceipt{}) {
				t.Fatalf("early refusal receipt=%+v", receipt)
			}
			return
		}
		if receipt.Recovery != walReceipt {
			t.Fatalf("recovery receipt=%+v want=%+v", receipt.Recovery, walReceipt)
		}
		if receipt.DirectoryLease != (LockedOpenResourceReceipt{Acquired: true, CloseAttempted: true, CloseError: func() error {
			if leaseCloseRefusal {
				return leaseErr
			}
			return nil
		}()}) {
			t.Fatalf("lease receipt=%+v", receipt.DirectoryLease)
		}
		wantAdapter := LockedOpenResourceReceipt{}
		if !nilAdapter {
			wantAdapter = LockedOpenResourceReceipt{Acquired: true, CloseAttempted: true}
			if adapterCloseRefusal {
				wantAdapter.CloseError = adapterErr
			}
		}
		if receipt.RotationAdapter != wantAdapter {
			t.Fatalf("adapter receipt=%+v want=%+v", receipt.RotationAdapter, wantAdapter)
		}
	})
}
