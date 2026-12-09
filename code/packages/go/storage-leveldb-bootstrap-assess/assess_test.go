package storageleveldbbootstrapassess

import (
	"bytes"
	"testing"

	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
)

func admittedFile(data []byte) File {
	return File{Present: true, Regular: true, Data: bytes.Clone(data)}
}

func requireProjection(t *testing.T, snapshot Snapshot, want Projection) {
	t.Helper()
	got, err := Assess(snapshot, 64, 1024)
	if err != nil || got.Projection != want {
		t.Fatalf("Assess=(%+v,%v), want projection %v", got, err, want)
	}
}

func TestAssessCanonicalOrderedProjections(t *testing.T) {
	plan, err := storageleveldbbootstrapplan.Compose(64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	lock := []string{"LOCK"}
	requireProjection(t, Snapshot{Entries: lock}, ProjectionEmpty)

	manifestEntries := []string{"LOCK", plan.ManifestName}
	for length := 0; length < len(plan.Manifest); length++ {
		requireProjection(t, Snapshot{Entries: manifestEntries, Manifest: admittedFile(plan.Manifest[:length])}, ProjectionManifestBytesPrefix)
	}
	requireProjection(t, Snapshot{Entries: manifestEntries, Manifest: admittedFile(plan.Manifest)}, ProjectionManifestComplete)

	dataEntries := []string{"LOCK", plan.ManifestName, plan.WALName}
	data := Snapshot{Entries: dataEntries, Manifest: admittedFile(plan.Manifest), WAL: admittedFile(nil)}
	requireProjection(t, data, ProjectionManifestAndEmptyWAL)

	tempEntries := append(append([]string{}, dataEntries...), "000001.dbtmp")
	for length := 0; length <= len(plan.Current); length++ {
		temp := data
		temp.Entries = tempEntries
		temp.CurrentTmp = admittedFile(plan.Current[:length])
		requireProjection(t, temp, ProjectionCurrentTempPrefix)
	}

	currentEntries := []string{"LOCK", plan.CurrentName, plan.ManifestName, plan.WALName}
	current := Snapshot{Entries: currentEntries, Current: admittedFile(plan.Current), Manifest: admittedFile(plan.Manifest), WAL: admittedFile(nil)}
	requireProjection(t, current, ProjectionCurrentPublished)
}

func TestProjectionStableCorpusTags(t *testing.T) {
	for projection, want := range map[Projection]string{
		ProjectionEmpty:               "Empty",
		ProjectionManifestBytesPrefix: "ManifestBytesPrefix",
		ProjectionManifestComplete:    "ManifestComplete",
		ProjectionManifestAndEmptyWAL: "ManifestAndEmptyWAL",
		ProjectionCurrentTempPrefix:   "CurrentTempBytesPrefix",
		ProjectionCurrentPublished:    "CurrentPublished",
		ProjectionUnrecognized:        "Unrecognized",
	} {
		if projection.String() != want {
			t.Errorf("Projection(%d).String()=%q, want %q", projection, projection.String(), want)
		}
	}
}

func TestAssessRejectsUnorderedOrNoncanonicalEvidence(t *testing.T) {
	plan, err := storageleveldbbootstrapplan.Compose(64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	wrongManifest := bytes.Clone(plan.Manifest)
	wrongManifest[len(wrongManifest)-1] ^= 1
	wrongTemp := bytes.Clone(plan.Current)
	wrongTemp[len(wrongTemp)-1] ^= 1
	cases := map[string]Snapshot{
		"foreign orphan WAL":               {Entries: []string{"LOCK", "000007.log"}},
		"duplicate entry":                  {Entries: []string{"LOCK", "LOCK"}},
		"missing lock":                     {Entries: nil},
		"name and observation disagree":    {Entries: []string{"LOCK", plan.ManifestName}},
		"WAL before manifest":              {Entries: []string{"LOCK", plan.WALName}, WAL: admittedFile(nil)},
		"nonempty WAL":                     {Entries: []string{"LOCK", plan.ManifestName, plan.WALName}, Manifest: admittedFile(plan.Manifest), WAL: admittedFile([]byte{1})},
		"manifest suffix mismatch":         {Entries: []string{"LOCK", plan.ManifestName}, Manifest: admittedFile(wrongManifest)},
		"manifest extends canonical bytes": {Entries: []string{"LOCK", plan.ManifestName}, Manifest: admittedFile(append(bytes.Clone(plan.Manifest), 0))},
		"partial manifest with WAL":        {Entries: []string{"LOCK", plan.ManifestName, plan.WALName}, Manifest: admittedFile(plan.Manifest[:len(plan.Manifest)-1]), WAL: admittedFile(nil)},
		"temp before durable data files":   {Entries: []string{"LOCK", "000001.dbtmp"}, CurrentTmp: admittedFile(plan.Current[:1])},
		"temp with nonempty WAL":           {Entries: []string{"LOCK", plan.ManifestName, plan.WALName, "000001.dbtmp"}, Manifest: admittedFile(plan.Manifest), WAL: admittedFile([]byte{1}), CurrentTmp: admittedFile(plan.Current[:1])},
		"temp suffix mismatch":             {Entries: []string{"LOCK", plan.ManifestName, plan.WALName, "000001.dbtmp"}, Manifest: admittedFile(plan.Manifest), WAL: admittedFile(nil), CurrentTmp: admittedFile(wrongTemp)},
		"partial published CURRENT":        {Entries: []string{"LOCK", plan.CurrentName, plan.ManifestName, plan.WALName}, Current: admittedFile(plan.Current[:1]), Manifest: admittedFile(plan.Manifest), WAL: admittedFile(nil)},
		"published and temp coexist":       {Entries: []string{"LOCK", plan.CurrentName, plan.ManifestName, plan.WALName, "000001.dbtmp"}, Current: admittedFile(plan.Current), Manifest: admittedFile(plan.Manifest), WAL: admittedFile(nil), CurrentTmp: admittedFile(plan.Current)},
		"nonregular manifest":              {Entries: []string{"LOCK", plan.ManifestName}, Manifest: File{Present: true, Data: plan.Manifest}},
		"absent file has detached bytes":   {Entries: []string{"LOCK"}, Current: File{Data: []byte{}}},
	}
	for name, snapshot := range cases {
		t.Run(name, func(t *testing.T) { requireProjection(t, snapshot, ProjectionUnrecognized) })
	}
}

func FuzzAssessOnlyCanonicalManifestPrefixes(f *testing.F) {
	plan, err := storageleveldbbootstrapplan.Compose(64, 1024)
	if err != nil {
		f.Fatal(err)
	}
	f.Add([]byte{})
	f.Add(bytes.Clone(plan.Manifest))
	f.Add(bytes.Clone(plan.Manifest[:len(plan.Manifest)/2]))
	f.Add([]byte("not a manifest prefix"))
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 256 {
			return
		}
		snapshot := Snapshot{
			Entries:  []string{"LOCK", plan.ManifestName},
			Manifest: admittedFile(data),
		}
		got, err := Assess(snapshot, 64, 1024)
		if err != nil {
			t.Fatal(err)
		}
		want := ProjectionUnrecognized
		if prefixOf(data, plan.Manifest) {
			want = ProjectionManifestBytesPrefix
			if len(data) == len(plan.Manifest) {
				want = ProjectionManifestComplete
			}
		}
		if got.Projection != want {
			t.Fatalf("Assess=%s, want %s for manifest bytes %x", got.Projection, want, data)
		}
	})
}
