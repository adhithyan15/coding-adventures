// Package nativecapture admits and encodes KILN11's producer assertions.
//
// These are bounded values, not observations or authority. Only the native
// application can associate them with its held inputs and actual handoff. No
// path is opened, no child is started, and no action/cache key is computed here.
package nativecapture

import (
	"crypto/sha256"
	"encoding/hex"
)

const (
	SnapshotSchema     = "kiln.native-snapshot.v1"
	Profile            = "linux-amd64-static-owned-snapshot/1"
	ReceiptSchema      = "kiln.native-run.v2"
	MaxSnapshotBytes   = 192 << 10
	MaxReceiptBytes    = 256 << 10
	MaxPreimageBytes   = 16 << 20
	maxSources         = 4096
	maxSourceBytes     = int64(16 << 20)
	maxSourceTotal     = int64(256 << 20)
	maxTools           = 32
	maxExecutableBytes = int64(64 << 20)
	maxExecutableTotal = int64(256 << 20)
	maxSteps           = 256
	maxOutputs         = 256
	maxOutputBytes     = int64(16 << 20)
	maxOutputTotal     = int64(64 << 20)
	maxConfigBytes     = 16 << 20
	maxArgBytes        = 1 << 20
	maxArgStrings      = 65536
)

// Plan is deliberately closed rather than a reflection-based projection of a
// native application struct. Array order is protocol data, not sorted here.
type Plan struct {
	Schema                  int
	Status, Package, Target string
	Inputs, Outputs, Tools  []string
	Phases                  []PlanPhase
}
type PlanPhase struct {
	Name                       string
	DependsOn, Inputs, Outputs []string
	Steps                      []PlanStep
}
type PlanStep struct {
	Kind, Name string
	Argv       []string
}

type Identity struct {
	Size   int64  `json:"size"`
	SHA256 string `json:"sha256"`
}

// IdentityOf is ordinary content SHA-256, including any caller-supplied LF.
// Role-specific size admission still happens in Prepare or Complete.
func IdentityOf(data []byte) Identity {
	sum := sha256.Sum256(data)
	return Identity{Size: int64(len(data)), SHA256: hex.EncodeToString(sum[:])}
}

type SourceFile struct {
	Path string `json:"path"`
	Identity
}
type Executable struct {
	Identity
	Mode int `json:"mode"`
}
type Tool struct {
	Name string `json:"name"`
	Identity
	Mode int `json:"mode"`
}
type SourceInput struct {
	Path string `json:"path"`
	Mode int    `json:"mode"`
}
type ProductInput struct {
	Path string `json:"path"`
	Identity
	Mode int `json:"mode"`
}

// Configuration retains no host handle. Its redundant expected digest must
// match these exact bytes, and its byte slice is discarded after preparation.
type Configuration struct {
	Bytes  []byte
	SHA256 string
}
type StepCapture struct {
	Index         int
	Kind, Name    string
	Argv          []string // Effective argv: name first, then the plan's operands.
	Cwd, Action   string
	Configuration *Configuration
}
type PhaseCapture struct {
	Name         string
	SourceInputs []SourceInput
	Steps        []StepCapture
}
type PreparedFacts struct {
	FrozenBuild Identity
	SourceFiles []SourceFile
	Runner      Executable
	Tools       []Tool
	Phases      []PhaseCapture
}

type Platform struct {
	OS   string `json:"os"`
	Arch string `json:"arch"`
}
type Step struct {
	Index         int       `json:"index"`
	Kind          string    `json:"kind"`
	Name          string    `json:"name"`
	Argv          Identity  `json:"argv"`
	Cwd           Identity  `json:"cwd"`
	Action        string    `json:"action,omitempty"`
	Configuration *Identity `json:"configuration,omitempty"`
}
type Phase struct {
	Name          string         `json:"name"`
	SourceInputs  []SourceInput  `json:"source_inputs"`
	ProductInputs []ProductInput `json:"product_inputs"`
	Steps         []Step         `json:"steps"`
}
type Snapshot struct {
	Schema       string       `json:"schema"`
	Profile      string       `json:"profile"`
	Platform     Platform     `json:"platform"`
	Package      string       `json:"package"`
	Target       string       `json:"target"`
	FrozenBuild  Identity     `json:"frozen_build"`
	ExpandedPlan Identity     `json:"expanded_plan"`
	SourceFiles  []SourceFile `json:"source_files"`
	Runner       Executable   `json:"runner"`
	Tools        []Tool       `json:"tools"`
	Phases       []Phase      `json:"phases"`
}

// Prepared keeps only a private bounded value snapshot, not caller-owned
// containers, raw argv, cwd or configuration bytes. Complete may be repeated;
// it copies its product rows and never exposes this private template.
type Prepared struct {
	snapshot Snapshot
	outputs  []string
}

type Error struct{ Field, Kind string }

func (e *Error) Error() string        { return "native capture rejected: " + e.Field + ": " + e.Kind }
func reject(field, kind string) error { return &Error{Field: field, Kind: kind} }
