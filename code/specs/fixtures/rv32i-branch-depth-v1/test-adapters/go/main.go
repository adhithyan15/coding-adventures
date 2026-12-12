// Command main replays the branch-depth input against the native Go Core.
// This fixture driver is deliberately outside package roots; the simulator
// itself receives only program bytes and modeled initial state.
package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"reflect"

	"github.com/adhithyan15/coding-adventures/code/packages/go/core"
	cpupipeline "github.com/adhithyan15/coding-adventures/code/packages/go/cpu-pipeline"
	rv "github.com/adhithyan15/coding-adventures/code/packages/go/riscv-simulator"
)

const canonicalSHA256 = "906996eeaf16415e924e6cc3c19811f7d53d10c2f0ae33455b4a234e8a58b372"

type input struct {
	Schema     string `json:"schema"`
	ID         string `json:"id"`
	EntryPC    int    `json:"entry_pc"`
	Width      int    `json:"execution_width"`
	Predictor  string `json:"branch_predictor"`
	Hazards    bool   `json:"hazard_detection"`
	Forwarding bool   `json:"forwarding"`
	RAMBytes   int    `json:"ram_bytes"`
	MaxCycles  int    `json:"max_cycles"`
	Program    struct {
		Encoding  string `json:"instruction_word_encoding"`
		ByteOrder string `json:"byte_order"`
		BytesHex  string `json:"program_bytes_hex"`
		Words     []struct {
			PC       int    `json:"pc"`
			WordHex  string `json:"word_hex"`
			Mnemonic string `json:"mnemonic"`
			Role     string `json:"role"`
		} `json:"words"`
	} `json:"program"`
	InitialRegisters []uint32 `json:"initial_registers"`
	InitialRAMHex    string   `json:"initial_ram_hex"`
	Marker           struct {
		Address   int    `json:"address"`
		WordHex   string `json:"word_hex"`
		ByteOrder string `json:"byte_order"`
	} `json:"initial_ram_marker"`
	Expected struct {
		RetiredPCs []int    `json:"retired_pcs"`
		HaltPC     int      `json:"halt_pc"`
		HaltReason string   `json:"halt_reason"`
		Registers  []uint32 `json:"registers"`
		RAMHex     string   `json:"final_ram_hex"`
		Receipts   []any    `json:"architectural_store_receipts"`
	} `json:"expected_architecture"`
	Topologies []topology `json:"topologies"`
}

type topology struct {
	ID            string        `json:"id"`
	Stages        []stageConfig `json:"stages"`
	EXIndex       int           `json:"execute_stage_index"`
	FlushCount    int           `json:"flush_stage_count"`
	FetchPCs      []int         `json:"expected_if_fetch_pcs"`
	IFBUFPCs      []any         `json:"expected_ifbuf_forwarded_pcs"`
	WrongFetched  []int         `json:"wrong_path_pcs_fetched_before_resolution"`
	WrongFlushed  []int         `json:"wrong_path_pcs_flushed"`
	RetireCycles  []int         `json:"retirement_cycles"`
	TotalCycles   int           `json:"total_cycles"`
	FlushCycles   int           `json:"flush_cycles"`
	StallCycles   int           `json:"stall_cycles"`
	BranchCycle   int           `json:"branch_execute_cycle"`
	FlushCycle    int           `json:"flush_arbitration_cycle"`
	RedirectCycle int           `json:"redirect_target_fetch_cycle"`
}

type stageConfig struct {
	Name     string `json:"name"`
	Category string `json:"category"`
}

func main() {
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
	path := filepath.Join(root, "code/specs/fixtures/rv32i-branch-depth-v1/input.json")
	data, err := os.ReadFile(path)
	if err != nil {
		return fmt.Errorf("read fixture: %w", err)
	}
	if got := fmt.Sprintf("%x", sha256.Sum256(data)); got != canonicalSHA256 {
		return fmt.Errorf("fixture SHA-256 %s differs from canonical %s", got, canonicalSHA256)
	}
	var in input
	decoder := json.NewDecoder(bytes.NewReader(data))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(&in); err != nil {
		return fmt.Errorf("decode fixture: %w", err)
	}
	if err := decoder.Decode(new(any)); err != io.EOF {
		return fmt.Errorf("fixture has trailing JSON data")
	}
	program, err := hex.DecodeString(in.Program.BytesHex)
	if err != nil {
		return fmt.Errorf("decode program: %w", err)
	}
	initialRAM, err := hex.DecodeString(in.InitialRAMHex)
	if err != nil {
		return fmt.Errorf("decode initial RAM: %w", err)
	}
	expectedRAM, err := hex.DecodeString(in.Expected.RAMHex)
	if err != nil {
		return fmt.Errorf("decode expected RAM: %w", err)
	}
	if err := validate(in, program, initialRAM, expectedRAM); err != nil {
		return err
	}
	for _, topo := range in.Topologies {
		if err := runTopology(in, topo, program, initialRAM, expectedRAM); err != nil {
			return fmt.Errorf("%s: %w", topo.ID, err)
		}
		fmt.Printf("PASS %s: cycles=%d fetch=%v retire=%v\n", topo.ID, topo.TotalCycles, topo.FetchPCs, in.Expected.RetiredPCs)
	}
	if err := checkOlderPrefix(); err != nil {
		return fmt.Errorf("older-prefix control: %w", err)
	}
	fmt.Println("PASS older-prefix preservation: older WB and target survive deep branch recovery")
	return nil
}

func validate(in input, program, initialRAM, expectedRAM []byte) error {
	if in.Schema != "rv32i-branch-depth-input-v1" || in.ID != "taken-branch-depth-six-slot-recovery" ||
		in.EntryPC != 0 || in.Width != 1 || in.Predictor != "static-not-taken" || !in.Hazards || in.Forwarding ||
		in.Program.Encoding != "8 lowercase hex digits; RV32I 32-bit word" || in.Program.ByteOrder != "little-endian" ||
		in.RAMBytes != 256 || in.MaxCycles != 32 || len(in.InitialRegisters) != 32 || len(in.Expected.Registers) != 32 ||
		len(in.Topologies) != 2 || len(program) != 44 || len(initialRAM) != in.RAMBytes || len(expectedRAM) != in.RAMBytes ||
		len(in.Program.Words) != 11 || in.Marker.Address != 64 || in.Marker.WordHex != "11223344" ||
		in.Expected.HaltPC != 20 || in.Expected.HaltReason != "ecall" || !reflect.DeepEqual(in.Expected.RetiredPCs, []int{0, 16, 20}) || len(in.Expected.Receipts) != 0 {
		return fmt.Errorf("fixture is outside the bounded D08 replay contract")
	}
	for i, value := range in.InitialRegisters {
		if value != 0 {
			return fmt.Errorf("initial register x%d is nonzero", i)
		}
	}
	for i, word := range in.Program.Words {
		wordBytes, err := hex.DecodeString(word.WordHex)
		if err != nil || len(wordBytes) != 4 || word.PC != i*4 || binary.BigEndian.Uint32(wordBytes) != binary.LittleEndian.Uint32(program[i*4:i*4+4]) {
			return fmt.Errorf("program word %d does not match encoded bytes", i)
		}
	}
	if !bytes.Equal(initialRAM[:len(program)], program) || !bytes.Equal(expectedRAM, initialRAM) {
		return fmt.Errorf("fixture must describe an unchanged complete RAM image containing the guest")
	}
	marker, _ := hex.DecodeString(in.Marker.WordHex)
	if len(marker) != 4 || binary.LittleEndian.Uint32(initialRAM[in.Marker.Address:in.Marker.Address+4]) != binary.BigEndian.Uint32(marker) ||
		in.Program.Words[10].PC != 40 || in.Program.Words[10].WordHex != "00000013" {
		return fmt.Errorf("marker or terminal PC-40 NOP differs from the canonical program")
	}
	return nil
}

func runTopology(in input, topo topology, program, initialRAM, expectedRAM []byte) error {
	if len(topo.Stages) < 5 || topo.EXIndex < 0 || topo.EXIndex >= len(topo.Stages) || topo.Stages[topo.EXIndex].Category != "execute" || topo.FlushCount != topo.EXIndex {
		return fmt.Errorf("fixture EX/flush depth is inconsistent")
	}
	if topo.BranchCycle != topo.EXIndex+1 || topo.FlushCycle != topo.BranchCycle+1 || topo.RedirectCycle != topo.FlushCycle ||
		len(topo.WrongFetched) != topo.EXIndex || !reflect.DeepEqual(topo.WrongFetched, topo.WrongFlushed) {
		return fmt.Errorf("branch resolution/flush metadata is inconsistent with configured front-end depth")
	}
	config := core.SimpleConfig()
	config.HazardDetection = in.Hazards
	config.Forwarding = in.Forwarding
	stages := make([]cpupipeline.PipelineStage, len(topo.Stages))
	for i, stage := range topo.Stages {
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
	config.Pipeline = cpupipeline.PipelineConfig{Stages: stages, ExecutionWidth: in.Width}
	staged, err := rv.NewRiscVCore(config, in.RAMBytes)
	if err != nil {
		return fmt.Errorf("construct Core: %w", err)
	}
	staged.LoadProgram(program, in.EntryPC)
	staged.MemoryController().LoadProgram(initialRAM, 0)

	fetches := make([]int, 0, topo.TotalCycles)
	var ifbuf []any
	hasIFBUF := false
	for _, stage := range topo.Stages {
		hasIFBUF = hasIFBUF || stage.Name == "IFBUF"
	}
	if hasIFBUF {
		ifbuf = make([]any, 0, topo.TotalCycles)
	}
	retired := make([]int, 0, len(in.Expected.RetiredPCs))
	retireCycles := make([]int, 0, len(in.Expected.RetiredPCs))
	var flushCycle int
	var branchCycle int
	redirectCycle := 0
	for cycle := 0; cycle < in.MaxCycles && !staged.IsHalted(); cycle++ {
		snapshot := staged.Step()
		if token := snapshot.Stages["IF"]; token != nil && !token.IsBubble {
			fetches = append(fetches, token.PC)
			if token.PC == 16 && redirectCycle == 0 {
				redirectCycle = snapshot.Cycle
			}
		}
		if hasIFBUF {
			if token := snapshot.Stages["IFBUF"]; token != nil && !token.IsBubble {
				ifbuf = append(ifbuf, token.PC)
			} else {
				ifbuf = append(ifbuf, nil)
			}
		}
		if snapshot.Flushing {
			if flushCycle != 0 {
				return fmt.Errorf("multiple branch flushes, latest cycle %d", snapshot.Cycle)
			}
			flushCycle = snapshot.Cycle
		}
		if token := snapshot.Stages["EX"]; token != nil && !token.IsBubble && token.PC == 0 {
			branchCycle = snapshot.Cycle
		}
		if token := snapshot.Stages["WB"]; token != nil && !token.IsBubble {
			retired = append(retired, token.PC)
			retireCycles = append(retireCycles, snapshot.Cycle)
		}
	}
	if !staged.IsHalted() {
		return fmt.Errorf("did not halt within %d cycles", in.MaxCycles)
	}
	stats := staged.Stats()
	if stats.TotalCycles != topo.TotalCycles || !reflect.DeepEqual(fetches, topo.FetchPCs) ||
		!reflect.DeepEqual(ifbuf, normalizedIFBUF(topo.IFBUFPCs)) || !reflect.DeepEqual(retired, in.Expected.RetiredPCs) ||
		!reflect.DeepEqual(retireCycles, topo.RetireCycles) || flushCycle != topo.FlushCycle ||
		redirectCycle != topo.RedirectCycle || branchCycle != topo.BranchCycle ||
		stats.FlushCount != topo.FlushCycles || stats.StallCount != topo.StallCycles {
		return fmt.Errorf("cycles/fetch/IFBUF/retirement/branch/flush evidence differs: stats=%+v fetch=%v IFBUF=%v retired=%v at=%v branch=%d flush=%d redirect=%d",
			stats, fetches, ifbuf, retired, retireCycles, branchCycle, flushCycle, redirectCycle)
	}
	targetIndex := -1
	for index, pc := range fetches {
		if pc == 16 {
			targetIndex = index
			break
		}
	}
	if targetIndex < 1 || !reflect.DeepEqual(fetches[1:targetIndex], topo.WrongFetched) {
		return fmt.Errorf("observed wrong-path fetches before redirect %v, want %v", fetches[1:targetIndex], topo.WrongFetched)
	}
	if stats.CacheStats["L1D"] == nil || stats.CacheStats["L1D"].Reads != 0 || stats.CacheStats["L1D"].Writes != 0 {
		return fmt.Errorf("wrong-path store caused an L1D data-memory effect: %#v", stats.CacheStats["L1D"])
	}
	registers := make([]uint32, 32)
	for i := range registers {
		registers[i] = uint32(staged.ReadRegister(i))
	}
	if !reflect.DeepEqual(registers, in.Expected.Registers) {
		return fmt.Errorf("registers %v differ from fixture %v", registers, in.Expected.Registers)
	}
	ram := make([]byte, in.RAMBytes)
	for address := 0; address < len(ram); address += 4 {
		word := uint32(staged.MemoryController().ReadWord(address))
		for offset := 0; offset < 4; offset++ {
			ram[address+offset] = byte(word >> (8 * offset))
		}
	}
	if !bytes.Equal(ram, expectedRAM) || !bytes.Equal(ram, initialRAM) {
		return fmt.Errorf("full final RAM differs from initial/expected image")
	}
	return nil
}

// checkOlderPrefix makes sure branch recovery drops younger slots but keeps
// an older instruction that is already ahead of the branch in the pipeline.
func checkOlderPrefix() error {
	program := rv.Assemble([]uint32{
		rv.EncodeAddi(4, 0, 9), // older instruction must still retire
		rv.EncodeBeq(0, 0, 16), // resolve at EX and redirect to PC 20
		rv.EncodeSw(0, 0, 64),  // wrong-path store must be discarded
		rv.EncodeAddi(5, 0, 99),
		rv.EncodeAddi(6, 0, 88),
		rv.EncodeAddi(3, 0, 7), // target
		rv.EncodeEcall(),
	})
	config := core.SimpleConfig()
	config.Forwarding = false
	config.Pipeline = cpupipeline.PipelineConfig{
		ExecutionWidth: 1,
		Stages: []cpupipeline.PipelineStage{
			{Name: "IF", Category: cpupipeline.StageFetch},
			{Name: "IFBUF", Category: cpupipeline.StageFetch},
			{Name: "ID", Category: cpupipeline.StageDecode},
			{Name: "EX", Category: cpupipeline.StageExecute},
			{Name: "MEM", Category: cpupipeline.StageMemory},
			{Name: "WB", Category: cpupipeline.StageWriteback},
		},
	}
	staged, err := rv.NewRiscVCore(config, 256)
	if err != nil {
		return err
	}
	staged.LoadProgram(program, 0)
	staged.MemoryController().WriteWord(64, 0x11223344)
	staged.Run(32)
	if !staged.IsHalted() || staged.Stats().FlushCount != 1 || staged.Stats().InstructionsCompleted != 4 {
		return fmt.Errorf("did not complete the older-prefix branch path: halted=%v stats=%+v", staged.IsHalted(), staged.Stats())
	}
	if staged.ReadRegister(4) != 9 || staged.ReadRegister(3) != 7 || staged.ReadRegister(5) != 0 || staged.ReadRegister(6) != 0 {
		return fmt.Errorf("older or target register state is wrong: x3=%d x4=%d x5=%d x6=%d", staged.ReadRegister(3), staged.ReadRegister(4), staged.ReadRegister(5), staged.ReadRegister(6))
	}
	if uint32(staged.MemoryController().ReadWord(64)) != 0x11223344 || staged.Stats().CacheStats["L1D"].Writes != 0 {
		return fmt.Errorf("wrong-path SW changed RAM or caused a data-cache write")
	}
	return nil
}

func normalizedIFBUF(values []any) []any {
	if values == nil {
		return nil
	}
	result := make([]any, len(values))
	for i, value := range values {
		if value == nil {
			continue
		}
		number, ok := value.(float64)
		if !ok || number != float64(int(number)) {
			return nil
		}
		result[i] = int(number)
	}
	return result
}

func fatalf(format string, args ...any) {
	fmt.Fprintf(os.Stderr, "D08 Go fixture replay: "+format+"\n", args...)
	os.Exit(1)
}
