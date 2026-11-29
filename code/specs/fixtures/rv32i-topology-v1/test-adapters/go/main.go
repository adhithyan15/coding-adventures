// Command main runs the topology fixture through the native configurable Core.
// It is intentionally outside package roots: the fixture is test input and
// this adapter needs no filesystem capability in the simulator package.
package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"reflect"

	"github.com/adhithyan15/coding-adventures/code/packages/go/core"
	cpupipeline "github.com/adhithyan15/coding-adventures/code/packages/go/cpu-pipeline"
	rv "github.com/adhithyan15/coding-adventures/code/packages/go/riscv-simulator"
)

const canonicalFixtureSHA256 = "b7505044a95610ebbd0f07482b9e4bb267f0c14f0bcf65a840963102cb3e6b22"
const canonicalFixtureBytes = 2414

type fixture struct {
	Schema                  string             `json:"schema"`
	ID                      string             `json:"id"`
	EntryPC                 int                `json:"entry_pc"`
	ProgramBytesHex         string             `json:"program_bytes_hex"`
	RegisterCount           int                `json:"register_count"`
	InitialRegisters        []uint32           `json:"initial_registers"`
	RAMBytes                int                `json:"ram_bytes"`
	InitialRAMFill          uint8              `json:"initial_ram_fill"`
	MaxCycles               int                `json:"max_cycles"`
	CoreConfiguration       *coreConfiguration `json:"core_configuration"`
	Topologies              []topology         `json:"topologies"`
	ExpectedRetiredPCs      []int              `json:"expected_retired_pcs"`
	ExpectedHaltPC          int                `json:"expected_halt_pc"`
	ExpectedRegisters       []uint32           `json:"expected_registers"`
	ExpectedMemoryBytesHex  string             `json:"expected_memory_bytes_hex"`
	ExpectedDataMemRequests int                `json:"expected_data_memory_requests"`
}

type coreConfiguration struct {
	HazardDetection bool `json:"hazard_detection"`
}

type topology struct {
	ID                       string        `json:"id"`
	ExecutionWidth           int           `json:"execution_width"`
	Stages                   []stageConfig `json:"stages"`
	ExpectedRetirementCycles []int         `json:"expected_retirement_cycles"`
	ExpectedTotalCycles      int           `json:"expected_total_cycles"`
	ExpectedStallCycles      int           `json:"expected_stall_cycles"`
	ExpectedFlushCycles      int           `json:"expected_flush_cycles"`
}

type stageConfig struct {
	Name     string `json:"name"`
	Category string `json:"category"`
}

func main() {
	if len(os.Args) == 2 && os.Args[1] == "--check-bounded-fixture-read" {
		if err := checkBoundedFixtureRead(); err != nil {
			fatalf("bounded fixture read check: %v", err)
		}
		fmt.Println("topology fixture read limit: exact, truncated, and oversized cases passed")
		return
	}
	root := "../../../.."
	if len(os.Args) == 3 && os.Args[1] == "-repo-root" {
		root = os.Args[2]
	} else if len(os.Args) != 1 {
		fatalf("usage: go run test-adapters/go/main.go [-repo-root PATH]")
	}
	if err := replay(root); err != nil {
		fatalf("%v", err)
	}
}

func replay(root string) error {
	path := filepath.Join(root, "code", "specs", "fixtures", "rv32i-topology-v1", "input.json")
	data, err := readCanonicalFixture(path)
	if err != nil {
		return fmt.Errorf("read topology fixture: %w", err)
	}
	fixtureDigest := sha256.Sum256(data)
	if hex.EncodeToString(fixtureDigest[:]) != canonicalFixtureSHA256 {
		return fmt.Errorf("topology fixture bytes do not match the reviewed canonical input SHA-256")
	}
	var in fixture
	if err := decodeStrict(data, &in); err != nil {
		return fmt.Errorf("decode topology fixture: %w", err)
	}
	program, err := hex.DecodeString(in.ProgramBytesHex)
	if err != nil {
		return fmt.Errorf("decode program bytes: %w", err)
	}
	expectedRAM, err := hex.DecodeString(in.ExpectedMemoryBytesHex)
	if err != nil {
		return fmt.Errorf("decode expected RAM image: %w", err)
	}
	if err := validateFixture(in, program, expectedRAM); err != nil {
		return err
	}

	sequential := rv.NewRiscVSimulator(in.RAMBytes)
	sequentialTrace := sequential.Run(program)
	sequentialPCs := make([]int, 0, len(sequentialTrace))
	for _, step := range sequentialTrace {
		sequentialPCs = append(sequentialPCs, step.Fetch.PC)
	}
	if !reflect.DeepEqual(sequentialPCs, in.ExpectedRetiredPCs) {
		return fmt.Errorf("sequential retired PCs %v, want fixture %v", sequentialPCs, in.ExpectedRetiredPCs)
	}
	sequentialRegisters := make([]uint32, in.RegisterCount)
	for i := range sequentialRegisters {
		sequentialRegisters[i] = sequential.CPU.Registers.Read(i)
	}
	if !reflect.DeepEqual(sequentialRegisters, in.ExpectedRegisters) {
		return fmt.Errorf("sequential registers %v differ from fixture %v", sequentialRegisters, in.ExpectedRegisters)
	}
	sequentialRAM, err := readSequentialImage(sequential, in.RAMBytes)
	if err != nil {
		return err
	}
	if !bytes.Equal(sequentialRAM, expectedRAM) {
		return fmt.Errorf("sequential final RAM image differs from fixture")
	}

	for _, topology := range in.Topologies {
		if err := runTopology(in, topology, program, sequentialRegisters, sequentialRAM); err != nil {
			return fmt.Errorf("topology %q: %w", topology.ID, err)
		}
		fmt.Printf("PASS %s: cycles=%d retired=%d PCs=%v\n", topology.ID,
			topology.ExpectedTotalCycles, len(in.ExpectedRetiredPCs), in.ExpectedRetiredPCs)
	}
	return nil
}

// readCanonicalFixture places a hard allocation bound before parsing or hashing.
// The byte count is part of the reviewed fixture identity and SHA-256 check.
func readCanonicalFixture(path string) ([]byte, error) {
	file, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer file.Close()
	data, err := io.ReadAll(io.LimitReader(file, canonicalFixtureBytes+1))
	if err != nil {
		return nil, err
	}
	if len(data) != canonicalFixtureBytes {
		return nil, fmt.Errorf("fixture byte length %d, want %d", len(data), canonicalFixtureBytes)
	}
	return data, nil
}

func checkBoundedFixtureRead() error {
	directory, err := os.MkdirTemp("", "rv32i-topology-read-limit-")
	if err != nil {
		return err
	}
	defer os.RemoveAll(directory)
	path := filepath.Join(directory, "input.json")
	for _, test := range []struct {
		name string
		size int
		want bool
	}{
		{name: "exact", size: canonicalFixtureBytes, want: true},
		{name: "truncated", size: canonicalFixtureBytes - 1},
		{name: "oversized", size: canonicalFixtureBytes + 1},
	} {
		if err := os.WriteFile(path, bytes.Repeat([]byte{'x'}, test.size), 0o600); err != nil {
			return fmt.Errorf("write %s sample: %w", test.name, err)
		}
		data, err := readCanonicalFixture(path)
		if test.want {
			if err != nil || len(data) != canonicalFixtureBytes {
				return fmt.Errorf("exact sample returned %d bytes, %v", len(data), err)
			}
		} else if err == nil {
			return fmt.Errorf("%s sample was accepted", test.name)
		}
	}
	return nil
}

func runTopology(in fixture, topology topology, program []byte, oracleRegisters []uint32, oracleRAM []byte) error {
	config := core.SimpleConfig()
	config.HazardDetection = in.CoreConfiguration.HazardDetection
	stages := make([]cpupipeline.PipelineStage, len(topology.Stages))
	for i, stage := range topology.Stages {
		category, ok := map[string]cpupipeline.StageCategory{
			"fetch": cpupipeline.StageFetch, "decode": cpupipeline.StageDecode,
			"execute": cpupipeline.StageExecute, "memory": cpupipeline.StageMemory,
			"writeback": cpupipeline.StageWriteback,
		}[stage.Category]
		if !ok {
			return fmt.Errorf("unknown stage category %q", stage.Category)
		}
		stages[i] = cpupipeline.PipelineStage{Name: stage.Name, Category: category}
	}
	config.Pipeline = cpupipeline.PipelineConfig{Stages: stages, ExecutionWidth: topology.ExecutionWidth}
	staged, err := rv.NewRiscVCore(config, in.RAMBytes)
	if err != nil {
		return fmt.Errorf("construct Core: %w", err)
	}
	staged.LoadProgram(program, in.EntryPC)

	retiredPCs := make([]int, 0, len(in.ExpectedRetiredPCs))
	retirementCycles := make([]int, 0, len(in.ExpectedRetiredPCs))
	dataMemoryTokens := 0
	for cycle := 0; cycle < in.MaxCycles && !staged.IsHalted(); cycle++ {
		snapshot := staged.Step()
		for _, token := range snapshot.Stages {
			if token != nil && !token.IsBubble && (token.MemRead || token.MemWrite) {
				dataMemoryTokens++
			}
		}
		if wb := snapshot.Stages["WB"]; wb != nil && !wb.IsBubble {
			retiredPCs = append(retiredPCs, wb.PC)
			retirementCycles = append(retirementCycles, snapshot.Cycle)
		}
	}
	if !staged.IsHalted() {
		return fmt.Errorf("did not halt within %d cycles", in.MaxCycles)
	}
	if got := staged.Pipeline().Stats().TotalCycles; got != topology.ExpectedTotalCycles {
		return fmt.Errorf("total cycles %d, want %d", got, topology.ExpectedTotalCycles)
	}
	if !reflect.DeepEqual(retiredPCs, in.ExpectedRetiredPCs) {
		return fmt.Errorf("retired PCs %v, want %v", retiredPCs, in.ExpectedRetiredPCs)
	}
	if len(retiredPCs) == 0 || retiredPCs[len(retiredPCs)-1] != in.ExpectedHaltPC {
		return fmt.Errorf("halt instruction PC differs from fixture value %d", in.ExpectedHaltPC)
	}
	if !reflect.DeepEqual(retirementCycles, topology.ExpectedRetirementCycles) {
		return fmt.Errorf("retirement cycles %v, want %v", retirementCycles, topology.ExpectedRetirementCycles)
	}
	stats := staged.Stats()
	if stats.StallCount != topology.ExpectedStallCycles || stats.FlushCount != topology.ExpectedFlushCycles {
		return fmt.Errorf("stall/flush counts %d/%d, want %d/%d", stats.StallCount, stats.FlushCount,
			topology.ExpectedStallCycles, topology.ExpectedFlushCycles)
	}
	if stats.InstructionsCompleted != len(in.ExpectedRetiredPCs) {
		return fmt.Errorf("completed instructions %d, want %d", stats.InstructionsCompleted, len(in.ExpectedRetiredPCs))
	}
	if dataMemoryTokens != 0 {
		return fmt.Errorf("observed %d decoded data-memory operations, want zero", dataMemoryTokens)
	}
	if dataStats := stats.CacheStats["L1D"]; dataStats == nil || dataStats.Reads != 0 || dataStats.Writes != 0 {
		return fmt.Errorf("L1D observed data-memory requests: %#v", dataStats)
	}
	registers := make([]uint32, in.RegisterCount)
	for i := range registers {
		registers[i] = uint32(staged.ReadRegister(i))
	}
	if !reflect.DeepEqual(registers, in.ExpectedRegisters) || !reflect.DeepEqual(registers, oracleRegisters) {
		return fmt.Errorf("registers %v differ from fixture/sequential oracle", registers)
	}
	ram, err := readCoreImage(staged, in.RAMBytes)
	if err != nil {
		return err
	}
	if !bytes.Equal(ram, oracleRAM) {
		return fmt.Errorf("final RAM image differs from sequential oracle")
	}
	return nil
}

func validateFixture(in fixture, program, expectedRAM []byte) error {
	if in.Schema != "rv32i-pipeline-topology-input-v1" || in.ID != "register-only-four-vs-classic-five" ||
		in.EntryPC != 0 || in.RegisterCount != 32 || len(in.InitialRegisters) != 32 ||
		len(in.ExpectedRegisters) != in.RegisterCount || in.RAMBytes != 64 ||
		in.InitialRAMFill != 0 || in.MaxCycles <= 0 || in.ExpectedDataMemRequests != 0 ||
		in.CoreConfiguration == nil || in.CoreConfiguration.HazardDetection {
		return fmt.Errorf("unsupported or invalid fixture metadata")
	}
	if len(program) == 0 || len(program)%4 != 0 || len(program) > in.RAMBytes || len(expectedRAM) != in.RAMBytes {
		return fmt.Errorf("invalid program or RAM image length")
	}
	if in.EntryPC < 0 || in.EntryPC > in.RAMBytes-len(program) {
		return fmt.Errorf("program is outside RAM")
	}
	for _, value := range in.InitialRegisters {
		if value != 0 {
			return fmt.Errorf("this adapter supports zero initial registers only")
		}
	}
	if !bytes.Equal(expectedRAM[in.EntryPC:in.EntryPC+len(program)], program) {
		return fmt.Errorf("expected final RAM image does not contain loaded program")
	}
	if len(in.Topologies) != 2 || len(in.ExpectedRetiredPCs) != 3 ||
		len(in.Topologies[0].ExpectedRetirementCycles) != len(in.ExpectedRetiredPCs) ||
		len(in.Topologies[1].ExpectedRetirementCycles) != len(in.ExpectedRetiredPCs) ||
		in.ExpectedHaltPC != 8 ||
		!reflect.DeepEqual(in.ExpectedRetiredPCs, []int{0, 4, 8}) ||
		!reflect.DeepEqual(in.ExpectedRegisters[:3], []uint32{0, 7, 11}) {
		return fmt.Errorf("fixture expectations outside bounded adapter contract")
	}
	for _, value := range in.ExpectedRegisters[3:] {
		if value != 0 {
			return fmt.Errorf("unexpected nonzero expected register")
		}
	}
	return nil
}

func readCoreImage(c *core.Core, size int) ([]byte, error) {
	image := make([]byte, size)
	for address := 0; address < size; address += 4 {
		word := uint32(c.MemoryController().ReadWord(address))
		image[address] = byte(word)
		image[address+1] = byte(word >> 8)
		image[address+2] = byte(word >> 16)
		image[address+3] = byte(word >> 24)
	}
	return image, nil
}

func readSequentialImage(sim *rv.RiscVSimulator, size int) ([]byte, error) {
	image := make([]byte, size)
	for address := 0; address < size; address += 4 {
		word := sim.CPU.Memory.ReadWord(address)
		image[address] = byte(word)
		image[address+1] = byte(word >> 8)
		image[address+2] = byte(word >> 16)
		image[address+3] = byte(word >> 24)
	}
	return image, nil
}

func decodeStrict(data []byte, destination any) error {
	decoder := json.NewDecoder(bytes.NewReader(data))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(destination); err != nil {
		return err
	}
	var trailing any
	if err := decoder.Decode(&trailing); !errors.Is(err, io.EOF) {
		if err == nil {
			return errors.New("multiple JSON values in fixture")
		}
		return err
	}
	return nil
}

func fatalf(format string, args ...any) {
	fmt.Fprintf(os.Stderr, format+"\n", args...)
	os.Exit(1)
}
