package storageleveldbbootstrapplan

import (
	"encoding/hex"
	"reflect"
	"testing"

	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

func TestComposeMatchesLevelDB123BootstrapBytes(t *testing.T) {
	plan, err := Compose(64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	if plan.CurrentName != "CURRENT" || plan.ManifestName != "MANIFEST-000001" || plan.WALName != "000002.log" {
		t.Fatalf("names=%q %q %q", plan.CurrentName, plan.ManifestName, plan.WALName)
	}
	wantCurrent, _ := hex.DecodeString("4d414e49464553542d3030303030310a")
	wantManifest, _ := hex.DecodeString("5326fe5b220001011a6c6576656c64622e4279746577697365436f6d70617261746f72020203030400")
	if !reflect.DeepEqual(plan.Current, wantCurrent) {
		t.Fatalf("CURRENT=%x, want %x", plan.Current, wantCurrent)
	}
	if !reflect.DeepEqual(plan.Manifest, wantManifest) {
		t.Fatalf("manifest=%x, want %x", plan.Manifest, wantManifest)
	}
	if len(plan.WAL) != 0 || plan.WAL == nil {
		t.Fatalf("initial WAL must be an owned empty slice: %#v", plan.WAL)
	}
}

func TestComposeReturnsFreshOwnedBytes(t *testing.T) {
	first, err := Compose(64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	second, err := Compose(64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	first.Current[0] ^= 0xff
	first.Manifest[0] ^= 0xff
	if second.Current[0] != 'M' || second.Manifest[0] != 0x53 {
		t.Fatal("Compose shared returned bytes between plans")
	}
}

func TestComposePreservesVersionEditErrorsExactly(t *testing.T) {
	for _, limit := range []struct {
		record int
		field  uint32
	}{{record: -1, field: 1024}, {record: 0, field: 1024}, {record: 64, field: 1}} {
		edit := storageleveldbversionedit.Edit{
			Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("leveldb.BytewiseComparator")},
			LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: 2},
			NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 3},
			LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: 0},
		}
		_, wantErr := storageleveldbversionedit.Encode(edit, limit.record, limit.field)
		plan, gotErr := Compose(limit.record, limit.field)
		if wantErr == nil || gotErr != wantErr {
			t.Fatalf("limits=%+v error=%v, want exact %v", limit, gotErr, wantErr)
		}
		if !reflect.DeepEqual(plan, Plan{}) {
			t.Fatalf("refusal returned partial Plan: %#v", plan)
		}
	}
}

func FuzzComposeBoundedModel(f *testing.F) {
	f.Add(64, uint8(255))
	f.Add(-1, uint8(255))
	f.Add(0, uint8(255))
	f.Add(64, uint8(1))
	f.Fuzz(func(t *testing.T, recordLimit int, fieldLimit uint8) {
		if recordLimit < -1 || recordLimit > 4096 {
			return
		}
		plan, err := Compose(recordLimit, uint32(fieldLimit))
		if err != nil {
			if !reflect.DeepEqual(plan, Plan{}) {
				t.Fatalf("error returned partial plan: %#v", plan)
			}
			return
		}
		if plan.CurrentName != CurrentName || plan.ManifestName != ManifestName || plan.WALName != WALName {
			t.Fatalf("unexpected names: %+v", plan)
		}
		if len(plan.Current) != 16 || len(plan.Manifest) != 41 || len(plan.WAL) != 0 {
			t.Fatalf("unexpected lengths: current=%d manifest=%d log=%d", len(plan.Current), len(plan.Manifest), len(plan.WAL))
		}
	})
}
