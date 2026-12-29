package main

import (
	"encoding/json"
	"fmt"
	"go/build"
	"go/token"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/ca-capability-analyzer/tools/typeexports"
)

const exportTestModule = "example.com/code/packages/go/export-fixture"

func TestAnalyzeScopesWithOfflineExports(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("the local toolchain fixture uses the host go executable path")
	}
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	module := exportTestModule
	writeFixture(t, root, "client.go", `package fixture
import (
    "context"
    network "net"
    "time"
)
func NewDialer() network.Dialer { return network.Dialer{} }
func dial(ctx context.Context, host, port string) error {
    dialer := NewDialer()
    conn, err := dialer.DialContext(ctx, "tcp", network.JoinHostPort(host, port))
    if err != nil { return err }
    return conn.Close()
}

func dialLegacy() {
    conn, err := network.Dial("udp4", "198.51.100.7:443")
    if err == nil { _ = conn.Close() }
    timed, err := network.DialTimeout("tcp6", "[2001:0db8::1]:443", time.Second)
    if err == nil { _ = timed.Close() }
    var dialer network.Dialer
    dialerConn, err := dialer.Dial("tcp4", "198.51.100.8:443")
    if err == nil { _ = dialerConn.Close() }
}
func lookup() {
    _, _ = network.LookupHost("lookup.example")
    resolver := network.DefaultResolver
    ctx := context.Background()
    _, _ = resolver.LookupIP(ctx, "ip", "ip.example")
    _, _ = resolver.LookupNetIP(ctx, "ip", "netip.example")
    _, _, _ = resolver.LookupSRV(ctx, "service", "tcp", "srv.example")
    _, _, _ = network.LookupSRV("service", "tcp", "srv.example")
    _, _ = resolver.LookupCNAME(ctx, "cname.example")
    _, _ = resolver.LookupAddr(ctx, "198.51.100.7")
    _, _ = resolver.LookupMX(ctx, "mx.example")
    _, _ = resolver.LookupNS(ctx, "ns.example")
    _, _ = resolver.LookupTXT(ctx, "txt.example")
}
type networkTypeSurface struct {
    Conn *network.Conn
    IPs []network.IP
    Nested map[string][]network.Addr
    Format func(network.Addr) string
    Handler interface { Close() error }
}
type addressList[T network.Addr] []T
type connectionStream chan network.Conn
type connectionHandler func(...network.Conn)
type genericPair[A, B any] struct { First A; Second B }
type parenthesizedAddress = (network.Addr)
var _ genericPair[int, parenthesizedAddress]
var _ network.TCPAddr
func inspectNetworkType(value any) {
    _, _ = value.(network.Conn)
}
func formatNetworkType(addr network.Addr) string { return addr.String() }
`)
	writeFixture(t, root, "client_test.go", `package fixture
import (
    "context"
    "io"
    "net"
    "testing"
)
func TestListener(t *testing.T) {
    listener, err := net.Listen("tcp", "127.0.0.1:0")
    if err != nil { t.Fatal(err) }
    conn, acceptErr := listener.Accept()
    if acceptErr == nil {
        _, _ = conn.Write([]byte("fixture"))
        _, _ = io.Copy(io.Discard, conn)
        _ = conn.Close()
    }
    if err := listener.Close(); err != nil { t.Fatal(err) }
    var config net.ListenConfig
    configured, err := config.Listen(context.Background(), "tcp", "127.0.0.1:0")
    if err != nil { t.Fatal(err) }
    _ = configured.Close()
    configuredPacket, err := config.ListenPacket(context.Background(), "udp", "127.0.0.1:0")
    if err != nil { t.Fatal(err) }
    _ = configuredPacket.Close()
    packet, err := net.ListenPacket("udp4", "127.0.0.1:0")
    if err != nil { t.Fatal(err) }
    _ = packet.Close()
}
func TestInternalProductionSymbol(t *testing.T) {
    lookup()
    _ = NewDialer()
}
`)
	writeFixture(t, root, "external_test.go", fmt.Sprintf(`package fixture_test
import (
    "testing"
    fixture %q
)
func TestExternalImport(t *testing.T) { _ = fixture.NewDialer() }
`, module))
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"connect","target":"*:*","justification":"Connect to configured service endpoints."},{"category":"net","action":"dns","target":"lookup.example","justification":"Resolve the explicitly requested lookup name."},{"category":"net","action":"dns","target":"ip.example","justification":"Resolve the explicitly requested IP lookup name."},{"category":"net","action":"dns","target":"netip.example","justification":"Resolve the explicitly requested IP lookup name."},{"category":"net","action":"dns","target":"srv.example","justification":"Resolve the explicitly requested service name."},{"category":"net","action":"dns","target":"cname.example","justification":"Resolve the explicitly requested canonical name."},{"category":"net","action":"dns","target":"198.51.100.7","justification":"Resolve the explicitly requested reverse name."},{"category":"net","action":"dns","target":"mx.example","justification":"Resolve the explicitly requested mail name."},{"category":"net","action":"dns","target":"ns.example","justification":"Resolve the explicitly requested name server."},{"category":"net","action":"dns","target":"txt.example","justification":"Resolve the explicitly requested text records."}],"justification":"This package dials and explicitly looks up service endpoints."}`)
	writeFixture(t, root, testManifestName, `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"listen","target":"127.0.0.1:*","justification":"Bind a loopback listener for tests."}],"justification":"Tests bind only a loopback listener."}`)

	goenv := filepath.Join(physicalTestDir(t), "ambient-go.env")
	if err := os.WriteFile(goenv, []byte("GOOS=windows\nGOARCH=386\nGOFLAGS=-tags=ambient\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	t.Setenv("GOENV", goenv)
	t.Setenv("GOFLAGS", "-tags=ambient")
	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatalf("prepare offline stdlib exports: %v", err)
	}
	prepared, err := loadTypeExportBundle(bundle)
	if err != nil {
		t.Fatal(err)
	}
	if prepared.Manifest.Context.GOOS != runtime.GOOS || prepared.Manifest.Context.GOARCH != runtime.GOARCH || prepared.Manifest.Context.GoFlags != "" || prepared.Manifest.Context.GoEnv != "off" {
		t.Fatalf("producer did not clear ambient Go configuration: %+v", prepared.Manifest.Context)
	}
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatalf("analyze with exports: %v", err)
	}
	if !result.Production.Passed() || !result.Tests.Passed() {
		t.Fatalf("expected both scopes to pass; production=%+v tests=%+v", result.Production, result.Tests)
	}
	if !hasDetection(result.Production.Detected, "net:connect:*:*") {
		t.Fatalf("authorized production connect must remain visible: %+v", result.Production.Detected)
	}
	if !hasDetection(result.Tests.Detected, "net:listen:127.0.0.1:0") {
		t.Fatalf("authorized test listener must remain visible: %+v", result.Tests.Detected)
	}
	if countDetection(result.Tests.Detected, "net:listen:") != 4 {
		t.Fatalf("Listen, ListenConfig.Listen/ListenPacket, and ListenPacket must all be visible: %+v", result.Tests.Detected)
	}
	if !hasDetection(result.Production.Detected, "net:dns:lookup.example") {
		t.Fatalf("direct hostname lookup must remain a separate DNS finding: %+v", result.Production.Detected)
	}
	if !hasDetection(result.Production.Detected, "net:dns:ip.example") || !hasDetection(result.Production.Detected, "net:dns:srv.example") {
		t.Fatalf("Resolver lookups must use their host arguments: %+v", result.Production.Detected)
	}
	if countDetection(result.Production.Detected, "net:dns:") != 10 {
		t.Fatalf("DialContext hostname resolution must not create a second standalone DNS finding: %+v", result.Production.Detected)
	}
	if countDetection(result.Production.Detected, "net:connect:") != 4 {
		t.Fatalf("Dial, DialTimeout, Dialer.Dial, and Dialer.DialContext must all be visible: %+v", result.Production.Detected)
	}
	var cliOut, cliErr strings.Builder
	if code := runWithTypeExports(root, bundle, true, &cliOut, &cliErr); code != 0 {
		t.Fatalf("all-scope CLI should pass with the exact bundle: exit=%d stdout=%q stderr=%q", code, cliOut.String(), cliErr.String())
	}
	if !strings.Contains(cliOut.String(), "production scope") || !strings.Contains(cliOut.String(), "tests scope") {
		t.Fatalf("verbose CLI must retain detections in both scopes: %q", cliOut.String())
	}

	// A valid archive digest is necessary but a bundle is still bound to this
	// exact package source and context.
	writeFixture(t, root, "client.go", `package fixture
import "net"
func NewDialer() net.Dialer { return net.Dialer{} }
`)
	stale, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatalf("stale bundle should produce scoped failure, not a tool error: %v", err)
	}
	if stale.Production.Passed() || !containsSubstring(stale.Production.Errors, "package source digest is stale") {
		t.Fatalf("stale source bundle was not rejected: %+v", stale.Production)
	}
}

func TestIncompleteInternalTestIntakeDisablesProductionHelperPrecision(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("the local toolchain fixture uses the host go executable path")
	}
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", `package fixture
import "net"
func consume(conn net.Conn) { _ = conn.Close() }
func dialAndUse() {
    conn, err := net.Dial("tcp", "192.0.2.1:80")
    if err == nil { consume(conn) }
}
func Public() {}
`)
	writeFixture(t, root, "client_test.go", `package fixture
import "testing"
func TestInternal(t *testing.T) { Public() }
`)
	writeFixture(t, root, "external_test.go", fmt.Sprintf(`package fixture_test
import (
    "testing"
    fixture %q
)
func TestExternal(t *testing.T) { fixture.Public() }
`, exportTestModule))
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"connect","target":"192.0.2.1:80","justification":"Connect to the configured service endpoint."}],"justification":"Connect to the configured service endpoint."}`)
	writeFixture(t, root, testManifestName, `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"Tests make no network calls."}`)

	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatalf("prepare exact fixture exports: %v", err)
	}
	baseline, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatalf("baseline analysis: %v", err)
	}
	if !baseline.Production.Passed() || !baseline.Tests.Passed() {
		t.Fatalf("valid internal/external test contexts should pass before mutation: production=%+v tests=%+v", baseline.Production, baseline.Tests)
	}
	if !hasDetection(baseline.Production.Detected, "net:connect:192.0.2.1:80") || hasDetection(baseline.Production.Detected, "net:*:*") {
		t.Fatalf("proven helper should be precise before mutation: %+v", baseline.Production.Detected)
	}
	var baselineOut, baselineErr strings.Builder
	if code := runWithTypeExports(root, bundle, true, &baselineOut, &baselineErr); code != 0 {
		t.Fatalf("real analyzer CLI baseline should pass: exit=%d stdout=%q stderr=%q", code, baselineOut.String(), baselineErr.String())
	}

	writeFixture(t, root, "bad_test.go", "package fixture\nimport \"testing\"\nfunc TestBroken(t *testing.T) { consume(\n")
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatalf("malformed test should produce scoped diagnostics: %v", err)
	}
	const incomplete = "internal test source inventory is incomplete; private helper precision is disabled"
	if !containsSubstring(result.Production.Errors, incomplete) {
		t.Fatalf("production scope must explain disabled helper precision: %+v", result.Production.Errors)
	}
	if !hasDetection(result.Production.Detected, "net:connect:192.0.2.1:80") || !hasDetection(result.Production.Detected, "net:*:*") {
		t.Fatalf("production acquisition and unresolved helper edge must both remain visible: %+v", result.Production.Detected)
	}
	var retainedHelperEdge bool
	for _, detection := range result.Production.Detected {
		if detection.File == "client.go" && detection.Line == 6 && detection.Capability == "net:*:*" && strings.Contains(detection.Evidence, "escapes to an unclassified call") {
			retainedHelperEdge = true
		}
	}
	if !retainedHelperEdge {
		t.Fatalf("the exact production helper call must remain coarse: %+v", result.Production.Detected)
	}
	if !containsSubstring(result.Tests.ParseErrors, "bad_test.go: parse error:") {
		t.Fatalf("malformed test intake error must remain visible: %+v", result.Tests.ParseErrors)
	}
	if containsSubstring(result.Production.Errors, "package source digest is stale") {
		t.Fatalf("new malformed test must not masquerade as a stale export bundle: %+v", result.Production.Errors)
	}
	var cliOut, cliErr strings.Builder
	if code := runWithTypeExports(root, bundle, true, &cliOut, &cliErr); code == 0 {
		t.Fatalf("real analyzer CLI must refuse incomplete intake: stdout=%q stderr=%q", cliOut.String(), cliErr.String())
	}
	cliCombined := cliOut.String() + cliErr.String()
	if !strings.Contains(cliCombined, incomplete) || !strings.Contains(cliCombined, "net:connect:192.0.2.1:80") || !strings.Contains(cliCombined, "net:*:*") {
		t.Fatalf("CLI must retain the scoped refusal and both production facts: stdout=%q stderr=%q", cliOut.String(), cliErr.String())
	}

	if err := os.Remove(filepath.Join(root, "bad_test.go")); err != nil {
		t.Fatal(err)
	}
	writeFixture(t, root, "excluded_test.go", "//go:build a1_no_match_tag\n\npackage fixture\nfunc TestExcluded( {\n")
	excluded, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatalf("build-excluded malformed test should remain analyzable: %v", err)
	}
	if !excluded.Production.Passed() || !excluded.Tests.Passed() || containsSubstring(excluded.Production.Errors, incomplete) {
		t.Fatalf("successfully excluded test file must not invalidate complete intake: production=%+v tests=%+v", excluded.Production, excluded.Tests)
	}
}

func TestAnalyzeScopesWithTypeExportsRejectsMissingOrEmptyBundle(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", "package fixture\nconst value = 1\n")
	if _, err := AnalyzeScopesWithTypeExports(root, ""); err == nil || !strings.Contains(err.Error(), "path is empty") {
		t.Fatalf("empty export bundle path must fail closed: %v", err)
	}
	if _, err := AnalyzeScopesWithTypeExports(root, filepath.Join(physicalTestDir(t), "missing")); err == nil || !strings.Contains(err.Error(), "link or unreadable component") {
		t.Fatalf("missing export bundle must fail closed: %v", err)
	}
}

func TestTypeExportBundleRejectsArchiveMutationAndWrongContext(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", `package fixture
import "net"
func NewDialer() net.Dialer { return net.Dialer{} }
`)
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"A fixture with no declared runtime capability."}`)
	bundleDir := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundleDir, hostGoTool(), nil); err != nil {
		t.Fatalf("prepare: %v", err)
	}
	manifestPath := filepath.Join(bundleDir, typeExportManifestName)
	manifestBytes, err := os.ReadFile(manifestPath)
	if err != nil {
		t.Fatal(err)
	}
	var manifest typeExportManifest
	if err := json.Unmarshal(manifestBytes, &manifest); err != nil {
		t.Fatal(err)
	}
	if len(manifest.Archives) == 0 {
		t.Fatal("net export bundle unexpectedly has no archives")
	}
	archivePath := filepath.Join(bundleDir, filepath.FromSlash(manifest.Archives[0].Path))
	archive, err := os.ReadFile(archivePath)
	if err != nil {
		t.Fatal(err)
	}
	archive[0] ^= 1
	if err := os.WriteFile(archivePath, archive, 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := loadTypeExportBundle(bundleDir); err == nil || !strings.Contains(err.Error(), "digest mismatch") {
		t.Fatalf("archive mutation not rejected with a digest error: %v", err)
	}
	archive[0] ^= 1
	if err := os.WriteFile(archivePath, archive, 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Remove(archivePath); err != nil {
		t.Fatal(err)
	}
	if _, err := loadTypeExportBundle(bundleDir); err == nil || !strings.Contains(err.Error(), "not a regular file") {
		t.Fatalf("missing archive not rejected: %v", err)
	}
	if err := os.WriteFile(archivePath, archive, 0o600); err != nil {
		t.Fatal(err)
	}
	manifest.Context.GOARCH = "wrong-arch"
	encoded, err := json.Marshal(manifest)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(manifestPath, encoded, 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := loadTypeExportBundle(bundleDir); err == nil || !strings.Contains(err.Error(), "Go toolchain digest is missing") {
		t.Fatalf("wrong architecture context not rejected: %v", err)
	}
}

func TestClosedImporterRejectsMissingArchiveWithoutFallback(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", "package fixture\nimport \"net\"\nvar _ net.Conn\n")
	bundleDir := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundleDir, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	bundle, err := loadTypeExportBundle(bundleDir)
	if err != nil {
		t.Fatal(err)
	}
	delete(bundle.Archives, "net")
	if _, err := bundle.importer(token.NewFileSet()).Import("net"); err == nil || !strings.Contains(err.Error(), "absent from the closed export bundle") {
		t.Fatalf("missing standard package must be rejected by the closed lookup, got %v", err)
	}
}

func TestTypeExportBundleTargetContextAndIdentityMismatchesFailBothScopes(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", `package fixture
import "net"
func dialer() net.Dialer { return net.Dialer{} }
`)
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"No runtime authority is declared."}`)
	bundleDir := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundleDir, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	manifestPath := filepath.Join(bundleDir, typeExportManifestName)
	originalBytes, err := os.ReadFile(manifestPath)
	if err != nil {
		t.Fatal(err)
	}
	var original typeExportManifest
	if err := json.Unmarshal(originalBytes, &original); err != nil {
		t.Fatal(err)
	}
	cases := []struct {
		name   string
		mutate func(*typeExportManifest)
		want   string
	}{
		{"module identity", func(m *typeExportManifest) { m.Module += ".foreign"; m.SelfImport = m.Module }, "package or module identity"},
		{"runtime context", func(m *typeExportManifest) { m.Context.GoVersion = "go1.26.0" }, "build context does not match"},
		{"architecture feature", func(m *typeExportManifest) { m.Context.ArchFeature = "other-feature" }, "architecture feature does not match"},
		{"language version", func(m *typeExportManifest) { m.Context.LanguageVersion = "go0.0" }, "language version does not match"},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			mutated := original
			test.mutate(&mutated)
			encoded, err := json.Marshal(mutated)
			if err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(manifestPath, encoded, 0o600); err != nil {
				t.Fatal(err)
			}
			result, err := AnalyzeScopesWithTypeExports(root, bundleDir)
			if err != nil {
				t.Fatalf("well-formed but mismatched bundle is a scoped failure, not a loader error: %v", err)
			}
			if result.Passed() || !containsSubstring(result.Production.Errors, test.want) || !containsSubstring(result.Tests.Errors, test.want) {
				t.Fatalf("both scopes must reject %s; got production=%+v tests=%+v", test.name, result.Production, result.Tests)
			}
			if err := os.WriteFile(manifestPath, originalBytes, 0o600); err != nil {
				t.Fatal(err)
			}
		})
	}
}

func TestTypeExportManifestRejectsMalformedInventories(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", `package fixture
import "net"
var _ net.Conn
`)
	bundleDir := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundleDir, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	encoded, err := os.ReadFile(filepath.Join(bundleDir, typeExportManifestName))
	if err != nil {
		t.Fatal(err)
	}
	var valid typeExportManifest
	if err := json.Unmarshal(encoded, &valid); err != nil {
		t.Fatal(err)
	}
	cases := []struct {
		name   string
		mutate func(*typeExportManifest)
		want   string
	}{
		{"duplicate closure", func(m *typeExportManifest) { m.ImportClosure = append(m.ImportClosure, m.ImportClosure[0]) }, "duplicate import closure"},
		{"traversal import", func(m *typeExportManifest) { m.ImportClosure = append(m.ImportClosure, "../outside") }, "non-standard import"},
		{"root outside closure", func(m *typeExportManifest) { m.ImportClosure = nil }, "absent from closure"},
		{"duplicate archive", func(m *typeExportManifest) { m.Archives = append(m.Archives, m.Archives[0]) }, "archive entry is invalid"},
		{"malformed archive digest", func(m *typeExportManifest) { m.Archives[0].SHA256 = "not-a-digest" }, "archive entry is invalid"},
		{"unsorted build tags", func(m *typeExportManifest) { m.Context.BuildTags = []string{"z-last", "a-first"} }, "build tags are not canonical"},
		{"source traversal", func(m *typeExportManifest) { m.Sources[0].Path = "../outside.go" }, "invalid standard-library source digest"},
		{"duplicate source", func(m *typeExportManifest) { m.Sources = append(m.Sources, m.Sources[0]) }, "duplicate standard-library source"},
		{"incomplete source inventory", func(m *typeExportManifest) { m.Context.GOROOTDigests = nil }, "source digest inventory is incomplete"},
		{"missing compiler digest", func(m *typeExportManifest) { m.Context.ToolDigests = nil }, "Go toolchain digest is missing"},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			mutated := valid
			mutated.Archives = append([]exportArchiveEntry(nil), valid.Archives...)
			mutated.Sources = append([]exportSourceEntry(nil), valid.Sources...)
			mutated.ImportClosure = append([]string(nil), valid.ImportClosure...)
			mutated.DirectRoots = append([]string(nil), valid.DirectRoots...)
			mutated.Context.BuildTags = append([]string(nil), valid.Context.BuildTags...)
			mutated.Context.ToolDigests = append([]string(nil), valid.Context.ToolDigests...)
			mutated.Context.GOROOTDigests = append([]string(nil), valid.Context.GOROOTDigests...)
			test.mutate(&mutated)
			if err := validateTypeExportManifest(mutated); err == nil || !strings.Contains(err.Error(), test.want) {
				t.Fatalf("malformed inventory error = %v, want message containing %q", err, test.want)
			}
		})
	}
}

func TestTypeExportBundleLoaderRejectsUnknownTrailingAndUnsafePaths(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", "package fixture\nimport \"net\"\nvar _ net.Conn\n")
	bundleDir := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundleDir, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	manifestPath := filepath.Join(bundleDir, typeExportManifestName)
	original, err := os.ReadFile(manifestPath)
	if err != nil {
		t.Fatal(err)
	}
	var manifest typeExportManifest
	if err := json.Unmarshal(original, &manifest); err != nil {
		t.Fatal(err)
	}
	writeManifest := func(data []byte) {
		t.Helper()
		if err := os.WriteFile(manifestPath, data, 0o600); err != nil {
			t.Fatal(err)
		}
	}
	var top map[string]any
	if err := json.Unmarshal(original, &top); err != nil {
		t.Fatal(err)
	}
	top["unexpected"] = true
	unknown, err := json.Marshal(top)
	if err != nil {
		t.Fatal(err)
	}
	writeManifest(unknown)
	if _, err := loadTypeExportBundle(bundleDir); err == nil || !strings.Contains(err.Error(), "invalid type export bundle manifest") {
		t.Fatalf("unknown bundle property accepted: %v", err)
	}
	var exactTop map[string]json.RawMessage
	if err := json.Unmarshal(original, &exactTop); err != nil {
		t.Fatal(err)
	}
	exactTop["Version"] = exactTop["version"]
	caseFolded, err := json.Marshal(exactTop)
	if err != nil {
		t.Fatal(err)
	}
	writeManifest(caseFolded)
	if _, err := loadTypeExportBundle(bundleDir); err == nil {
		t.Fatal("case-folded top-level bundle key accepted")
	}
	if err := json.Unmarshal(original, &exactTop); err != nil {
		t.Fatal(err)
	}
	var contextFields map[string]json.RawMessage
	if err := json.Unmarshal(exactTop["context"], &contextFields); err != nil {
		t.Fatal(err)
	}
	contextFields["Go_version"] = contextFields["go_version"]
	exactTop["context"], err = json.Marshal(contextFields)
	if err != nil {
		t.Fatal(err)
	}
	caseFolded, err = json.Marshal(exactTop)
	if err != nil {
		t.Fatal(err)
	}
	writeManifest(caseFolded)
	if _, err := loadTypeExportBundle(bundleDir); err == nil {
		t.Fatal("case-folded nested bundle key accepted")
	}
	writeManifest(original)
	writeManifest(append(append([]byte(nil), original...), []byte(" {}")...))
	if _, err := loadTypeExportBundle(bundleDir); err == nil || !strings.Contains(err.Error(), "invalid type export bundle manifest") {
		t.Fatalf("trailing bundle JSON accepted: %v", err)
	}
	manifest.Archives[0].Path = "../outside.a"
	unsafe, err := json.Marshal(manifest)
	if err != nil {
		t.Fatal(err)
	}
	writeManifest(unsafe)
	if _, err := loadTypeExportBundle(bundleDir); err == nil || !strings.Contains(err.Error(), "archive path is not canonical and relative") {
		t.Fatalf("traversing archive path accepted: %v", err)
	}
	writeManifest(original)
	alias := filepath.Join(physicalTestDir(t), "exports-link")
	if err := os.Symlink(bundleDir, alias); err != nil {
		t.Skipf("directory symlinks unavailable: %v", err)
	}
	if _, err := loadTypeExportBundle(alias); err == nil {
		t.Fatal("bundle root symlink was accepted")
	}
}

func TestNetTypeOnlyReferenceDoesNotRequireAuthority(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "types.go", `package fixture
import "net"
type Connection net.Conn
func closed(err error) bool { return err == net.ErrClosed }
func address() string { return net.JoinHostPort("::1", "443") }
`)
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"This package only names a network interface type."}`)
	result, err := AnalyzeScopes(root)
	if err != nil {
		t.Fatal(err)
	}
	if !result.Production.Passed() || len(result.Production.Detected) != 0 {
		t.Fatalf("a pure net type reference must not create authority: %+v", result.Production)
	}
}

func TestCoarseNetFallbackRespectsAliasedDotAndBlankImports(t *testing.T) {
	cases := []struct {
		name, source string
		wantCoarse   bool
	}{
		{"aliased call", `package fixture
import socket "net"
func dial() { _, _ = socket.Dial("tcp", "example.test:443") }
`, true},
		{"dot call", `package fixture
import . "net"
func dial() { _, _ = Dial("tcp", "example.test:443") }
`, true},
		{"dot-imported interface function value", `package fixture
import . "net"
var interfaces = Interfaces
`, true},
		{"dot-imported uncommon function value", `package fixture
import . "net"
var dialTCP = DialTCP
`, true},
		{"dot-imported type alone", `package fixture
import . "net"
var _ Conn
`, false},
		{"blank import without use", `package fixture
import _ "net"
const answer = 42
`, false},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			root := physicalTestDir(t)
			writeExportFixture(t, root)
			writeFixture(t, root, "client.go", test.source)
			writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"This package has no declared authority."}`)
			result, err := AnalyzeScopes(root)
			if err != nil {
				t.Fatal(err)
			}
			got := hasDetection(result.Production.Detected, "net:*:*")
			if got != test.wantCoarse {
				t.Fatalf("coarse network fallback = %v, want %v; detections=%+v", got, test.wantCoarse, result.Production.Detected)
			}
		})
	}
}

func TestDynamicNetworkLikeMethodInSiblingFileRemainsCoarse(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "network_types.go", `package fixture
import "net"
type Connection net.Conn
`)
	writeFixture(t, root, "dynamic.go", `package fixture
import (
    "context"
    "net"
)
type Dialer interface { DialContext() }
func call(d Dialer) { d.DialContext() }
func unix(d net.Dialer) { _, _ = d.DialContext(context.Background(), "unix", "/tmp/socket") }
var lookupHost = net.LookupHost
`)
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"connect","target":"*:*","justification":"The package may dial a configured peer."}],"justification":"The package may dial a configured peer."}`)
	result, err := AnalyzeScopes(root)
	if err != nil {
		t.Fatal(err)
	}
	if result.Production.Passed() || !hasDetection(result.Production.Detected, "net:*:*") {
		t.Fatalf("unresolved network-like method must remain coarse across package files: %+v", result.Production)
	}
	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	typed, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatal(err)
	}
	if typed.Production.Passed() || !hasDetection(typed.Production.Detected, "net:*:*") {
		t.Fatalf("resolved but non-net interface method must remain coarse: %+v", typed.Production)
	}
}

func TestNetworkHandleEscapeRemainsCoarseAfterResolvedDial(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", `package fixture
import "net"
func retain(any) {}
func escaped() {
    conn, err := net.Dial("tcp", "127.0.0.1:443")
    if err == nil { retain(conn); _ = conn.Close() }
}

`)
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"connect","target":"127.0.0.1:443","justification":"Connect to the fixed loopback endpoint."}],"justification":"Connect to the fixed loopback endpoint."}`)
	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatal(err)
	}
	if result.Production.Passed() || !hasDetection(result.Production.Detected, "net:connect:127.0.0.1:443") || !hasDetection(result.Production.Detected, "net:*:*") {
		t.Fatalf("a handle passed to an unclassified function must retain the connect and coarse escape findings: %+v", result.Production)
	}
}

func TestTypedNetClassifierHandlesDotValuesUnknownIOAndNonIdentifierEscapes(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	source := `package fixture
import (
	. "net"
	"context"
	"io"
)
var extractedDial = Dial
var extractedInterfaces = Interfaces
var extractedDialTCP = DialTCP
type Holder struct { Conn Conn }
var packageConn Conn
func retain(...any) {}
func doubleEscape(a, b Conn) { retain(a, b) }
func directDial() { _, _ = Dial("tcp", "example.test:443") }
func unknownIO(conn Conn) { _, _ = io.Copy(io.Discard, conn) }
func escapedField(holder Holder) { retain((holder.Conn)) }
func callerProvidedConnection(conn Conn) {
	_ = conn.LocalAddr()
	conn, _ = Dial("tcp", "peer.example:443")
	_ = conn.LocalAddr()
}
func acquirePackageConnection() { packageConn, _ = Dial("tcp", "package.example:443") }
func usePackageConnection() { _ = packageConn.LocalAddr() }
func addressTakenConnection() {
	conn, _ := Dial("tcp", "address.example:443")
	ptr := &((conn))
	_ = ptr
	_ = conn.LocalAddr()
}
func copiedConnection() {
	conn, _ := Dial("tcp", "copy.example:443")
	copy := conn
	_ = copy.LocalAddr()
}
func rangeSuppliedConnection(connections <-chan Conn) {
	conn, _ := Dial("tcp", "range.example:443")
	for conn = range connections {
		_ = conn.LocalAddr()
	}
}
func resolverMethodExpression(r *Resolver) {
	_, _ = (*Resolver).LookupIP(r, context.Background(), "ip", "lookup.example")
}
`
	writeFixture(t, root, "client.go", source)
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"connect","target":"*:*","justification":"The package may connect to configured peers."}],"justification":"The package may connect to configured peers."}`)
	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatal(err)
	}
	if !hasDetection(result.Production.Detected, "net:connect:example.test:443") {
		t.Fatalf("direct dot-import call was not classified: %+v", result.Production.Detected)
	}
	coarseEvidence := map[string]bool{}
	interfaceValueLine := 0
	callerLocalAddrLines := map[int]bool{}
	untrustedHandleLines := map[int]bool{}
	rangeSuppliedHandleLines := map[int]bool{}
	provenLocalCopyLines := map[int]bool{}
	inCallerProvidedFunction := false
	inAddressTakenFunction := false
	inRangeSuppliedFunction := false
	for line, text := range strings.Split(source, "\n") {
		if strings.HasPrefix(text, "func callerProvidedConnection") {
			inCallerProvidedFunction = true
		}
		if strings.HasPrefix(text, "func addressTakenConnection") {
			inAddressTakenFunction = true
		}
		if strings.HasPrefix(text, "func rangeSuppliedConnection") {
			inRangeSuppliedFunction = true
		}
		if strings.Contains(text, "var extractedInterfaces = Interfaces") {
			interfaceValueLine = line + 1
		}
		if inCallerProvidedFunction && strings.Contains(text, "conn.LocalAddr()") {
			callerLocalAddrLines[line+1] = true
		}
		if strings.Contains(text, "packageConn.LocalAddr()") || (inAddressTakenFunction && strings.Contains(text, "conn.LocalAddr()")) {
			untrustedHandleLines[line+1] = true
		}
		if inAddressTakenFunction && strings.TrimSpace(text) == "}" {
			inAddressTakenFunction = false
		}
		if inRangeSuppliedFunction && strings.TrimSpace(text) == "}" {
			inRangeSuppliedFunction = false
		}
		if strings.Contains(text, "copy.LocalAddr()") {
			provenLocalCopyLines[line+1] = true
		}
		if strings.Contains(text, "conn.LocalAddr()") && inRangeSuppliedFunction {
			rangeSuppliedHandleLines[line+1] = true
		}
		if inCallerProvidedFunction && strings.TrimSpace(text) == "}" {
			inCallerProvidedFunction = false
		}
	}
	callerParameterCoarse := map[int]bool{}
	untrustedHandleCoarse := map[int]bool{}
	provenLocalCopyCoarse := map[int]bool{}
	rangeSuppliedCoarse := map[int]bool{}
	for _, detection := range result.Production.Detected {
		if detection.Capability == "net:*:*" {
			coarseEvidence[detection.Evidence] = true
			if detection.Evidence == "network handle has unresolved origin or operation" && callerLocalAddrLines[detection.Line] {
				callerParameterCoarse[detection.Line] = true
			}
			if detection.Evidence == "network handle has unresolved origin or operation" && untrustedHandleLines[detection.Line] {
				untrustedHandleCoarse[detection.Line] = true
			}
			if detection.Evidence == "network handle has unresolved origin or operation" && provenLocalCopyLines[detection.Line] {
				provenLocalCopyCoarse[detection.Line] = true
			}
			if detection.Evidence == "network handle has unresolved origin or operation" && rangeSuppliedHandleLines[detection.Line] {
				rangeSuppliedCoarse[detection.Line] = true
			}
		}
	}
	for _, evidence := range []string{
		"net operation used as a function value",
		"network handle escapes to an unclassified call",
		"net method expression has an explicit receiver and remains coarse",
	} {
		if !coarseEvidence[evidence] {
			t.Fatalf("expected fail-closed %q finding, got %+v", evidence, result.Production.Detected)
		}
	}
	if len(callerParameterCoarse) != 2 {
		t.Fatalf("caller-provided Conn methods before and after an assignment must stay coarse, got %+v", result.Production.Detected)
	}
	if len(untrustedHandleCoarse) != 2 {
		t.Fatalf("package-scope and address-taken Conn values must remain coarse: %+v", result.Production.Detected)
	}
	if len(provenLocalCopyCoarse) != 0 {
		t.Fatalf("a single unescaped local copy of an acquired Conn should retain its origin: %+v", result.Production.Detected)
	}
	if len(rangeSuppliedCoarse) != 1 {
		t.Fatalf("a range-assigned Conn destination must lose origin precision: %+v", result.Production.Detected)
	}
	interfaceValueCoarse := false
	for _, detection := range result.Production.Detected {
		if detection.Line == interfaceValueLine && detection.Capability == "net:*:*" && detection.Evidence == "net operation used as a function value" {
			interfaceValueCoarse = true
		}
	}
	if !interfaceValueCoarse {
		t.Fatalf("dot-imported Interfaces value must have a coarse finding at line %d: %+v", interfaceValueLine, result.Production.Detected)
	}
	doubleEscapeLine := 0
	for line, text := range strings.Split(source, "\n") {
		if strings.HasPrefix(text, "func doubleEscape(") {
			doubleEscapeLine = line + 1
		}
	}
	var doubleEscapeFindings []DetectedCapability
	for _, finding := range result.Production.Detected {
		if finding.Line == doubleEscapeLine && finding.Evidence == "network handle escapes to an unclassified call" {
			doubleEscapeFindings = append(doubleEscapeFindings, finding)
		}
	}
	if len(doubleEscapeFindings) != 2 || doubleEscapeFindings[0].source.offset >= doubleEscapeFindings[1].source.offset || doubleEscapeFindings[0].orderOrdinal != 0 || doubleEscapeFindings[1].orderOrdinal != 1 {
		t.Fatalf("two argument uses must remain distinct and ordered: %+v", doubleEscapeFindings)
	}
	var cliOut, cliErr strings.Builder
	if code := runWithTypeExports(root, bundle, true, &cliOut, &cliErr); code != 1 {
		t.Fatalf("typed CLI exit = %d, want 1; stderr=%q", code, cliErr.String())
	}
	if got := strings.Count(cliOut.String(), "client.go:"+strconv.Itoa(doubleEscapeLine)+": net:*:* (network handle escapes to an unclassified call)"); got != 2 {
		t.Fatalf("typed CLI lost same-call argument findings: count=%d output=%q", got, cliOut.String())
	}
	if hasDetection(result.Production.Detected, "net:dns:ip") {
		t.Fatalf("method-expression receiver shifted the resolver host argument: %+v", result.Production.Detected)
	}
}

func TestListenPacketWriteToDoesNotInheritListenerTarget(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", `package fixture
import "net"
func sendPacket() {
	conn, err := net.ListenPacket("udp", "127.0.0.1:9000")
	if err == nil {
		_, _ = conn.WriteTo([]byte("x"), &net.UDPAddr{IP: net.ParseIP("198.51.100.8"), Port: 53})
	}
}
`)
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"listen","target":"127.0.0.1:9000","justification":"Receive datagrams on this local endpoint."}],"justification":"The package listens on its local endpoint."}`)
	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatal(err)
	}
	if !hasDetection(result.Production.Detected, "net:listen:127.0.0.1:9000") || !hasDetection(result.Production.Detected, "net:*:*") || result.Production.Passed() {
		t.Fatalf("WriteTo destination must remain coarse beyond listener authority: %+v", result.Production)
	}
}

func TestGeneratedCapabilitySourceRemainsTypeContextButHasNoAnalyzerFindings(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", "package fixture\nconst value = 1\n")
	writeFixture(t, root, "gen_capabilities.go", `package fixture
import (
	"net"
	"plugin"
)
func generatedRawCalls() {
	_, _ = net.LookupHost("generated.example")
	_, _ = plugin.Open("generated.so")
}
`)
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"The ordinary package source is pure."}`)
	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatal(err)
	}
	if !result.Production.Passed() || len(result.Production.Detected) != 0 || len(result.Production.Banned) != 0 {
		t.Fatalf("the exact generated basename must remain exempt from analyzer findings: %+v", result.Production)
	}
}

func TestBundleDirectRootsMustExactlyMatchAdmittedSourceImports(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", "package fixture\nimport \"net\"\nvar _ net.Conn\n")
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"This package only names a network type."}`)
	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	manifestPath := filepath.Join(bundle, typeExportManifestName)
	data, err := os.ReadFile(manifestPath)
	if err != nil {
		t.Fatal(err)
	}
	var manifest typeExportManifest
	if err := json.Unmarshal(data, &manifest); err != nil {
		t.Fatal(err)
	}
	manifest.DirectRoots = []string{}
	changed, err := json.Marshal(manifest)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(manifestPath, changed, 0o600); err != nil {
		t.Fatal(err)
	}
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatal(err)
	}
	if result.Production.Passed() || !containsSubstring(result.Production.Errors, "direct import roots do not match admitted source") {
		t.Fatalf("empty direct roots must not hide the source import: %+v", result.Production)
	}
}

func TestExplicitBundleTypeChecksPurePackageWithoutNetImports(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", "package fixture\nvar value int = \"wrong type\"\n")
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"This package is intended to be pure."}`)
	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatal(err)
	}
	if result.Production.Passed() || !containsSubstring(result.Production.Errors, "cannot use") {
		t.Fatalf("an explicit bundle must type-check even a pure package with no net import: %+v", result.Production)
	}
}

func TestCrossScopeNetTypesStillClassifyTestEffects(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", `package fixture
import "net"
type Dialer = net.Dialer
`)
	writeFixture(t, root, "external_test.go", fmt.Sprintf(`package fixture_test
import (
    "context"
    fixture %q
    "testing"
)
func TestAliasDial(t *testing.T) {
    var dialer fixture.Dialer
    _, _ = dialer.DialContext(context.Background(), "tcp", "test.example:443")
}
`, exportTestModule))
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"Production only exports a network type."}`)
	writeFixture(t, root, testManifestName, `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"connect","target":"*:*","justification":"A test exercises the network client using a fake transport."}],"justification":"Tests exercise network client behavior."}`)
	untyped, err := AnalyzeScopes(root)
	if err != nil {
		t.Fatal(err)
	}
	if !untyped.Production.Passed() || untyped.Tests.Passed() || !hasDetection(untyped.Tests.Detected, "net:*:*") {
		t.Fatalf("without exports, the cross-scope method must stay coarse in tests: production=%+v tests=%+v", untyped.Production, untyped.Tests)
	}
	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	typed, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatal(err)
	}
	if !typed.Production.Passed() || !typed.Tests.Passed() || len(typed.Production.Detected) != 0 || !hasDetection(typed.Tests.Detected, "net:connect:test.example:443") {
		t.Fatalf("with exports, the cross-scope method must be precise and test-local: production=%+v tests=%+v", typed.Production, typed.Tests)
	}
}

func TestProductionTypeCheckFailureBlocksBothScopes(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", `package fixture
import "net"
var invalid net.Conn = 42
`)
	writeFixture(t, root, "client_test.go", `package fixture
import "testing"
func TestNoop(t *testing.T) {}
`)
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"No operating system authority is declared."}`)
	writeFixture(t, root, testManifestName, `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"Tests require no operating system authority."}`)
	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatal(err)
	}
	if result.Production.Passed() || result.Tests.Passed() || len(result.Production.Errors) == 0 || !containsSubstring(result.Tests.Errors, "production type resolution failed") {
		t.Fatalf("production type errors must fail its scope and dependent test typing: production=%+v tests=%+v", result.Production, result.Tests)
	}
}

func TestExternalTestsCannotResolveUnexportedProductionNames(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", `package fixture
func privateName() int { return 42 }
type Public struct { private int }
func (Public) privateMethod() {}
type PublicAlias = Public
type hiddenInner struct { hidden int }
type WithEmbedded struct { hiddenInner }
`)
	writeFixture(t, root, "external_test.go", fmt.Sprintf(`package fixture_test
import (
    fixture %q
    "net"
    "testing"
)
var _ net.Conn
func TestPrivate(t *testing.T) {
    _ = fixture.privateName()
    p := fixture.PublicAlias{}
    _ = p.private
    p.privateMethod()
    var embedded fixture.WithEmbedded
    _ = embedded.hidden
}
`, exportTestModule))
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"This package requires no operating system authority."}`)
	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatal(err)
	}
	if !result.Production.Passed() || result.Tests.Passed() ||
		!containsSubstring(result.Tests.Errors, "privateName") ||
		!containsSubstring(result.Tests.Errors, "p.private") ||
		!containsSubstring(result.Tests.Errors, "p.privateMethod") ||
		!containsSubstring(result.Tests.Errors, "embedded.hidden") {
		t.Fatalf("external tests must see only production exports; got production=%+v tests=%+v", result.Production, result.Tests)
	}
}

func TestLookupPortRemainsNonAuthorizableCoarseFinding(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "port.go", `package fixture
import "net"
func port() { _, _ = net.LookupPort("tcp", "https") }
`)
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"dns","target":"*","justification":"Permit explicit host discovery."}],"justification":"The package permits explicit host discovery."}`)
	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatal(err)
	}
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatal(err)
	}
	if result.Production.Passed() || !hasDetection(result.Production.Detected, "net:*:*") {
		t.Fatalf("local service-port lookup must remain coarse and ungrantable: %+v", result.Production)
	}
}

func TestNetGrantComparisonPreservesTargets(t *testing.T) {
	tests := []struct {
		name     string
		grant    CapabilityString
		observed CapabilityString
		want     bool
	}{
		{"universal", "net:connect:*:*", "net:connect:198.51.100.7:443", true},
		{"loopback port wildcard", "net:listen:127.0.0.1:*", "net:listen:127.0.0.1:49152", true},
		{"foreign host", "net:listen:127.0.0.1:*", "net:listen:198.51.100.7:49152", false},
		{"unknown host", "net:listen:127.0.0.1:443", "net:listen:*:443", false},
		{"equivalent bracketed IPv6", "net:connect:[2001:0db8::1]:443", "net:connect:[2001:db8::1]:443", true},
		{"DNS wildcard", "net:dns:*", "net:dns:unknown.example", true},
		{"DNS restricted does not cover unknown", "net:dns:allowed.example", "net:dns:*", false},
		{"malformed observed target", "net:connect:*:*", "net:connect:unbracketed:ipv6:443", false},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			manifest := &ManifestData{Declared: map[CapabilityString]bool{}, NetGrants: []CapabilityString{test.grant}}
			if got := capabilityAuthorized(manifest, test.observed); got != test.want {
				t.Fatalf("grant %q vs observed %q = %t, want %t", test.grant, test.observed, got, test.want)
			}
		})
	}
	manifest := &ManifestData{Declared: map[CapabilityString]bool{"fs:read:fixture.txt": true}}
	if !capabilityAuthorized(manifest, "fs:read:fixture.txt") || capabilityAuthorized(manifest, "fs:read:other.txt") {
		t.Fatal("non-network declarations must retain exact existing lookup semantics")
	}
}

func TestNetworkHostCanonicalizationAndGoArchFeatureContract(t *testing.T) {
	hostCases := []struct{ input, want string }{
		{"", ""},
		{"*", "*"},
		{"127.0.0.1", "127.0.0.1"},
		{"2001:0db8::1", "2001:db8::1"},
		{"fe80::1%eth0", "fe80::1%eth0"},
		{"service.example", "service.example"},
		{"not-an-ip%zone", "not-an-ip%zone"},
	}
	for _, test := range hostCases {
		if got := canonicalNetHost(test.input); got != test.want {
			t.Errorf("canonicalNetHost(%q) = %q, want %q", test.input, got, test.want)
		}
	}
	archCases := map[string]string{
		"amd64": "v1", "arm64": "v8.0", "arm": "7", "386": "sse2",
		"mips": "softfloat", "mipsle": "softfloat", "mips64": "hardfloat", "mips64le": "hardfloat",
		"wasm": "default",
	}
	for arch, want := range archCases {
		if got := defaultArchFeature(arch); got != want {
			t.Errorf("defaultArchFeature(%q) = %q, want %q", arch, got, want)
		}
	}
}

func TestEmptyTestManifestPresenceChangesPackageDigest(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "plain.go", "package fixture\n")
	prod, tests, err := readSourceScopes(root, exportTestModule, buildContextForTest())
	if err != nil {
		t.Fatal(err)
	}
	moduleBytes, err := readStableRegularFile(filepath.Join(root, "go.mod"), 1<<20)
	if err != nil {
		t.Fatal(err)
	}
	prod.manifestData, prod.manifestPresent, prod.manifestErr = readScopeManifestSnapshot(root, "required_capabilities.json")
	tests.manifestData, tests.manifestPresent, tests.manifestErr = readScopeManifestSnapshot(root, testManifestName)
	without, err := packageSourceDigest(moduleBytes, prod, tests)
	if err != nil {
		t.Fatal(err)
	}
	writeFixture(t, root, testManifestName, `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"An explicit empty test declaration set."}`)
	prod, tests, err = readSourceScopes(root, exportTestModule, buildContextForTest())
	if err != nil {
		t.Fatal(err)
	}
	prod.manifestData, prod.manifestPresent, prod.manifestErr = readScopeManifestSnapshot(root, "required_capabilities.json")
	tests.manifestData, tests.manifestPresent, tests.manifestErr = readScopeManifestSnapshot(root, testManifestName)
	moduleBytes, err = readStableRegularFile(filepath.Join(root, "go.mod"), 1<<20)
	if err != nil {
		t.Fatal(err)
	}
	with, err := packageSourceDigest(moduleBytes, prod, tests)
	if err != nil {
		t.Fatal(err)
	}
	if with == without {
		t.Fatal("creating an empty test manifest must invalidate a prior export bundle")
	}
}

func TestProducerRejectsForeignSameBasenameImport(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "plain.go", "package fixture\n")
	writeFixture(t, root, "external_test.go", `package fixture_test
import _ "example.com/foreign/export-fixture"
`)
	bundle := filepath.Join(privateTestDir(t), "exports")
	err := typeexports.Prepare(root, bundle, hostGoTool(), nil)
	if err == nil || !strings.Contains(err.Error(), "non-standard or noncanonical") {
		t.Fatalf("foreign package with matching basename should be rejected before Go invocation: %v", err)
	}
}

func TestProducerRefusesPreexistingOutputAndSourceSymlink(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("symlink creation requires platform-specific privileges on Windows")
	}
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "plain.go", "package fixture\n")
	preexisting := filepath.Join(privateTestDir(t), "exports")
	if err := os.Mkdir(preexisting, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := typeexports.Prepare(root, preexisting, hostGoTool(), nil); err == nil || !strings.Contains(err.Error(), "already exists") {
		t.Fatalf("preexisting output was not refused: %v", err)
	}

	external := filepath.Join(physicalTestDir(t), "outside.go")
	writeFixture(t, filepath.Dir(external), filepath.Base(external), "package fixture\n")
	if err := os.Symlink(external, filepath.Join(root, "linked.go")); err != nil {
		t.Fatal(err)
	}
	result, err := AnalyzeScopes(root)
	if err != nil {
		t.Fatal(err)
	}
	if result.Production.Passed() || len(result.Production.ParseErrors) == 0 {
		t.Fatalf("analyzer followed a source symlink: %+v", result.Production)
	}
	if err := typeexports.Prepare(root, filepath.Join(privateTestDir(t), "exports"), hostGoTool(), nil); err == nil || !strings.Contains(err.Error(), "bounded regular file") {
		t.Fatalf("producer followed a source symlink: %v", err)
	}
}

func TestProductionAndTestDeclarationsDoNotUnion(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "prod.go", `package fixture
import "os"
func read() { _, _ = os.ReadFile("input") }
`)
	writeFixture(t, root, "prod_test.go", `package fixture
import "os"
import "testing"
func TestRead(t *testing.T) { _, _ = os.ReadFile("input") }
`)
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"Production declares no filesystem access."}`)
	writeFixture(t, root, testManifestName, `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"fs","action":"read","target":"*","justification":"Tests read a local test input."}],"justification":"Test code reads its local fixture input."}`)
	result, err := AnalyzeScopes(root)
	if err != nil {
		t.Fatal(err)
	}
	if result.Production.Passed() || !result.Tests.Passed() {
		t.Fatalf("test grant leaked into production or test did not pass: production=%+v tests=%+v", result.Production, result.Tests)
	}
	var stdout, stderr strings.Builder
	if code := run(root, false, &stdout, &stderr); code != 1 || !strings.Contains(stdout.String(), "production:") {
		t.Fatalf("all-scope CLI must fail on production while honoring test scope: exit=%d stdout=%q stderr=%q", code, stdout.String(), stderr.String())
	}
}

func TestScopeManifestValidationFailsClosed(t *testing.T) {
	cases := []struct {
		name     string
		manifest string
	}{
		{"unknown property", `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"A valid base manifest.","unexpected":true}`},
		{"wrong version", `{"version":2,"package":"go/export-fixture","capabilities":[],"justification":"A valid base manifest."}`},
		{"missing capabilities", `{"version":1,"package":"go/export-fixture","justification":"A valid base manifest."}`},
		{"wrong package", `{"version":1,"package":"go/another-package","capabilities":[],"justification":"A valid base manifest."}`},
		{"null capabilities", `{"version":1,"package":"go/export-fixture","capabilities":null,"justification":"A valid base manifest."}`},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			root := physicalTestDir(t)
			writeExportFixture(t, root)
			writeFixture(t, root, "plain.go", "package fixture\n")
			writeFixture(t, root, "required_capabilities.json", test.manifest)
			result, err := AnalyzeScopes(root)
			if err != nil {
				t.Fatal(err)
			}
			if result.Production.Passed() || len(result.Production.Errors) == 0 {
				t.Fatalf("malformed manifest must fail production scope: %+v", result.Production)
			}
		})
	}
}

func TestFFIExceptionAndGrantAreScopeLocal(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "prod.go", `package fixture
import "plugin"
func openPlugin(path string) { _, _ = plugin.Open(path) }
`)
	writeFixture(t, root, "prod_test.go", `package fixture
import "plugin"
import "testing"
func TestOpenPlugin(t *testing.T) { _, _ = plugin.Open("fixture.so") }
`)
	production := `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"ffi","action":"load","target":"*","justification":"Load the reviewed fixture plugin."}],"justification":"Production loads one reviewed plugin.","banned_construct_exceptions":[{"construct":"plugin.Open","language":"go","justification":"Load the reviewed fixture plugin."}]}`
	testGrantOnly := `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"ffi","action":"load","target":"*","justification":"Load the reviewed fixture plugin."}],"justification":"Tests load one reviewed plugin."}`
	writeFixture(t, root, "required_capabilities.json", production)
	writeFixture(t, root, testManifestName, testGrantOnly)
	result, err := AnalyzeScopes(root)
	if err != nil {
		t.Fatal(err)
	}
	if !result.Production.Passed() || result.Tests.Passed() {
		t.Fatalf("production exception must not authorize test scope: production=%+v tests=%+v", result.Production, result.Tests)
	}
	testBoth := `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"ffi","action":"load","target":"*","justification":"Load the reviewed fixture plugin."}],"justification":"Tests load one reviewed plugin.","banned_construct_exceptions":[{"construct":"plugin.Open","language":"go","justification":"Load the reviewed fixture plugin."}]}`
	writeFixture(t, root, testManifestName, testBoth)
	result, err = AnalyzeScopes(root)
	if err != nil {
		t.Fatal(err)
	}
	if !result.Passed() {
		t.Fatalf("same-scope exception plus FFI grant should pass: production=%+v tests=%+v", result.Production, result.Tests)
	}
}

func buildContextForTest() build.Context { return build.Default }

func writeExportFixture(t *testing.T, root string) {
	t.Helper()
	writeFixture(t, root, "go.mod", "module "+exportTestModule+"\n\ngo 1.23\n")
}

func writeFixture(t *testing.T, root, name, text string) {
	t.Helper()
	if err := os.WriteFile(filepath.Join(root, name), []byte(text), 0o600); err != nil {
		t.Fatal(err)
	}
}

func hostGoTool() string {
	return filepath.Join(runtime.GOROOT(), "bin", hostExecutableName("go"))
}

// hostExecutableName spells a program name the way the host can execute it.
//
// `go build -o <path>` writes exactly the path it is given, and on Windows
// os/exec only starts an extensionless path by trying the PATHEXT suffixes
// (".exe", ".com", ...) — none of which exist beside a binary named "tool".
// Starting such a binary fails before the program runs, which the CLI tests
// would observe as exit -1 with empty output rather than as a missing file.
//
//	host     base                     result
//	linux    ca-capability-analyzer   ca-capability-analyzer
//	darwin   ca-capability-analyzer   ca-capability-analyzer
//	windows  ca-capability-analyzer   ca-capability-analyzer.exe
//
// Every test that builds a binary and then executes it names it through here.
func hostExecutableName(base string) string {
	if runtime.GOOS == "windows" {
		return base + ".exe"
	}
	return base
}

func hasDetection(detections []DetectedCapability, want string) bool {
	for _, detection := range detections {
		if string(detection.Capability) == want {
			return true
		}
	}
	return false
}

func countDetection(detections []DetectedCapability, prefix string) int {
	count := 0
	for _, detection := range detections {
		if strings.HasPrefix(string(detection.Capability), prefix) {
			count++
		}
	}
	return count
}

func containsSubstring(values []string, wanted string) bool {
	for _, value := range values {
		if strings.Contains(value, wanted) {
			return true
		}
	}
	return false
}

func privateTestDir(t *testing.T) string {
	t.Helper()
	dir := physicalTestDir(t)
	if runtime.GOOS != "windows" {
		if err := os.Chmod(dir, 0o700); err != nil {
			t.Fatal(err)
		}
	}
	info, err := os.Stat(dir)
	if err != nil || runtime.GOOS != "windows" && info.Mode().Perm() != 0o700 {
		t.Fatalf("test bundle parent is not private: mode=%v err=%v", info.Mode().Perm(), err)
	}
	return dir
}
