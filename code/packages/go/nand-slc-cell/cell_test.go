package nandslccell

import (
	"errors"
	"testing"

	nandflash "github.com/adhithyan15/coding-adventures/code/packages/go/nand-flash"
	"github.com/adhithyan15/coding-adventures/code/packages/go/transistors"
)

func validConfig() Config {
	return Config{
		ErasedBand:                   ThresholdBand{MinMilliVolts: 1500, MaxMilliVolts: 2000},
		ProgrammedBand:               ThresholdBand{MinMilliVolts: 3000, MaxMilliVolts: 3500},
		ErasedThresholdMilliVolts:    1800,
		ProgramChargeShiftMilliVolts: 1400,
		ReadGateMilliVolts:           2500,
	}
}

func requireCellError(t *testing.T, got, want error) {
	t.Helper()
	if got != want {
		t.Fatalf("error=%v, want exact sentinel %v", got, want)
	}
}

func TestConfigurationPrecedenceAndBoundaryRefusals(t *testing.T) {
	base := validConfig()
	cases := []struct {
		name string
		edit func(*Config)
		want error
	}{
		{"every voltage range precedes other faults", func(c *Config) {
			c.ErasedBand = ThresholdBand{MinMilliVolts: -1, MaxMilliVolts: -2}
		}, ErrVoltageRange},
		{"reversed erased band", func(c *Config) {
			c.ErasedBand = ThresholdBand{MinMilliVolts: 2001, MaxMilliVolts: 2000}
		}, ErrBandOrder},
		{"reversed programmed band", func(c *Config) {
			c.ProgrammedBand = ThresholdBand{MinMilliVolts: 3501, MaxMilliVolts: 3500}
		}, ErrBandOrder},
		{"read touches erased band", func(c *Config) {
			c.ReadGateMilliVolts = c.ErasedBand.MaxMilliVolts
			c.ErasedThresholdMilliVolts = c.ErasedBand.MinMilliVolts - 1
		}, ErrReadSeparation},
		{"read touches programmed band", func(c *Config) {
			c.ReadGateMilliVolts = c.ProgrammedBand.MinMilliVolts
			c.ErasedThresholdMilliVolts = c.ErasedBand.MaxMilliVolts + 1
		}, ErrReadSeparation},
		{"erased setpoint outside band precedes zero shift", func(c *Config) {
			c.ErasedThresholdMilliVolts = c.ErasedBand.MaxMilliVolts + 1
			c.ProgramChargeShiftMilliVolts = 0
		}, ErrErasedThreshold},
		{"zero charge shift", func(c *Config) {
			c.ProgramChargeShiftMilliVolts = 0
		}, ErrChargeShift},
		{"shifted threshold below programmed band", func(c *Config) {
			c.ProgramChargeShiftMilliVolts = 100
		}, ErrProgrammedThreshold},
		{"shifted threshold above programmed band", func(c *Config) {
			c.ProgramChargeShiftMilliVolts = 4000
		}, ErrProgrammedThreshold},
		{"shift itself above range", func(c *Config) {
			c.ProgramChargeShiftMilliVolts = 5001
		}, ErrVoltageRange},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			config := base
			test.edit(&config)
			cell, err := New(config)
			requireCellError(t, err, test.want)
			if cell != (Cell{}) {
				t.Fatalf("refusal returned nonzero cell: %#v", cell)
			}
		})
	}
}

func TestEveryVoltageFieldHasClosedBounds(t *testing.T) {
	fields := []struct {
		name string
		set  func(*Config, int64)
	}{
		{"erased minimum", func(c *Config, v int64) { c.ErasedBand.MinMilliVolts = v }},
		{"erased maximum", func(c *Config, v int64) { c.ErasedBand.MaxMilliVolts = v }},
		{"programmed minimum", func(c *Config, v int64) { c.ProgrammedBand.MinMilliVolts = v }},
		{"programmed maximum", func(c *Config, v int64) { c.ProgrammedBand.MaxMilliVolts = v }},
		{"erased setpoint", func(c *Config, v int64) { c.ErasedThresholdMilliVolts = v }},
		{"charge shift", func(c *Config, v int64) { c.ProgramChargeShiftMilliVolts = v }},
		{"read gate", func(c *Config, v int64) { c.ReadGateMilliVolts = v }},
	}
	for _, field := range fields {
		for _, value := range []int64{-1, 5001} {
			t.Run(field.name, func(t *testing.T) {
				config := validConfig()
				field.set(&config, value)
				cell, err := New(config)
				requireCellError(t, err, ErrVoltageRange)
				if cell != (Cell{}) {
					t.Fatal("range refusal returned a configured cell")
				}
			})
		}
	}
}

func TestAdmittedBandEndpointsAndReadNeighbors(t *testing.T) {
	for _, test := range []struct {
		name              string
		erasedThreshold   int64
		chargeShift       int64
		wantProgrammedVth int64
	}{
		{"low band endpoints", 1500, 1500, 3000},
		{"high band endpoints", 2000, 1500, 3500},
	} {
		t.Run(test.name, func(t *testing.T) {
			config := validConfig()
			config.ErasedThresholdMilliVolts = test.erasedThreshold
			config.ProgramChargeShiftMilliVolts = test.chargeShift
			cell, err := New(config)
			if err != nil {
				t.Fatal(err)
			}
			threshold, err := cell.ThresholdMilliVolts()
			if err != nil || threshold != test.erasedThreshold {
				t.Fatalf("erased threshold=%d err=%v", threshold, err)
			}
			if bit, err := cell.ReadBit(); err != nil || bit != 1 {
				t.Fatalf("erased read bit=%d err=%v, want 1", bit, err)
			}
			programmed, err := cell.Program()
			if err != nil {
				t.Fatal(err)
			}
			threshold, err = programmed.ThresholdMilliVolts()
			if err != nil || threshold != test.wantProgrammedVth {
				t.Fatalf("programmed threshold=%d err=%v", threshold, err)
			}
			if bit, err := programmed.ReadBit(); err != nil || bit != 0 {
				t.Fatalf("programmed read bit=%d err=%v, want 0", bit, err)
			}
		})
	}

	for _, read := range []int64{2001, 2499, 2500, 2999} {
		config := validConfig()
		config.ReadGateMilliVolts = read
		cell, err := New(config)
		if err != nil {
			t.Fatalf("read gate %d should be admitted: %v", read, err)
		}
		got, err := cell.ReadBit()
		if err != nil || got != 1 {
			t.Fatalf("erased cell at read %d = %d, %v; want 1", read, got, err)
		}
		programmed, err := cell.Program()
		if err != nil {
			t.Fatal(err)
		}
		got, err = programmed.ReadBit()
		if err != nil || got != 0 {
			t.Fatalf("programmed cell at read %d = %d, %v; want 0", read, got, err)
		}
	}
}

func TestTransistorPredicateBelowEqualAboveMillivolts(t *testing.T) {
	const thresholdMilliVolts = int64(1700)
	transistor := transistors.NewNMOS(&transistors.MOSFETParams{
		Vth: float64(thresholdMilliVolts) / 1000.0,
	})
	cases := []struct {
		name string
		gate int64
		want bool
	}{
		{"below", thresholdMilliVolts - 1, false},
		{"equal", thresholdMilliVolts, true},
		{"above", thresholdMilliVolts + 1, true},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			got := transistor.IsConducting(float64(test.gate) / 1000.0)
			if got != test.want {
				t.Fatalf("IsConducting(%dmV, threshold=%dmV)=%t, want %t", test.gate, thresholdMilliVolts, got, test.want)
			}
		})
	}
}

func TestSensePolarity(t *testing.T) {
	cell, err := New(validConfig())
	if err != nil {
		t.Fatal(err)
	}
	got, err := cell.ReadBit()
	if err != nil || got != 1 {
		t.Fatalf("erased cell bit=%d, want 1 (err=%v)", got, err)
	}
	programmed, err := cell.Program()
	if err != nil {
		t.Fatal(err)
	}
	got, err = programmed.ReadBit()
	if err != nil || got != 0 {
		t.Fatalf("programmed cell bit=%d, want 0 (err=%v)", got, err)
	}
}

func TestCellTransitionsAreValueOriented(t *testing.T) {
	original, err := New(validConfig())
	if err != nil {
		t.Fatal(err)
	}
	programmed, err := original.Program()
	if err != nil {
		t.Fatal(err)
	}
	state, _ := original.State()
	if state != Erased {
		t.Fatalf("program changed original state to %d", state)
	}
	state, _ = programmed.State()
	if state != Programmed {
		t.Fatalf("programmed state=%d", state)
	}
	threshold, _ := programmed.ThresholdMilliVolts()
	if threshold != 3200 {
		t.Fatalf("programmed threshold=%d, want 3200", threshold)
	}
	if next, err := programmed.Program(); err != ErrAlreadyProgrammed || next != programmed {
		t.Fatalf("repeat program returned %#v, %v; want unchanged input and sentinel", next, err)
	}
	if bit, err := programmed.ReadBit(); err != nil || bit != 0 {
		t.Fatalf("programmed read bit=%d err=%v", bit, err)
	}

	erased, err := programmed.Erase()
	if err != nil {
		t.Fatal(err)
	}
	if erased == programmed {
		t.Fatal("erase did not clear retained charge")
	}
	if threshold, err := erased.ThresholdMilliVolts(); err != nil || threshold != 1800 {
		t.Fatalf("threshold after erase=%d err=%v, want 1800", threshold, err)
	}
	if bit, err := erased.ReadBit(); err != nil || bit != 1 {
		t.Fatalf("read after erase=%d err=%v, want 1", bit, err)
	}
	erasedAgain, err := erased.Erase()
	if err != nil || erasedAgain != erased {
		t.Fatalf("erasing erased value=%#v err=%v, want idempotent value", erasedAgain, err)
	}
}

func TestShortOperationHistoriesExhaustively(t *testing.T) {
	const maxDepth = 4
	for length := 0; length <= maxDepth; length++ {
		historyCount := 1
		for range length {
			historyCount *= 5
		}
		for encoded := 0; encoded < historyCount; encoded++ {
			cell, err := New(validConfig())
			if err != nil {
				t.Fatal(err)
			}
			state := Erased
			remaining := encoded
			for step := 0; step < length; step++ {
				action := remaining % 5
				remaining /= 5
				switch action {
				case 0:
					got, err := cell.State()
					if err != nil || got != state {
						t.Fatalf("history=%d/%d step=%d State=(%d,%v) model=%d", length, encoded, step, got, err, state)
					}
				case 1:
					want := validConfig().ErasedThresholdMilliVolts
					if state == Programmed {
						want += validConfig().ProgramChargeShiftMilliVolts
					}
					got, err := cell.ThresholdMilliVolts()
					if err != nil || got != want {
						t.Fatalf("history=%d/%d step=%d threshold=(%d,%v) model=%d", length, encoded, step, got, err, want)
					}
				case 2:
					want := byte(1)
					if state == Programmed {
						want = 0
					}
					got, err := cell.ReadBit()
					if err != nil || got != want {
						t.Fatalf("history=%d/%d step=%d ReadBit=(%d,%v) model=%d", length, encoded, step, got, err, want)
					}
				case 3:
					next, err := cell.Program()
					if state == Programmed {
						if err != ErrAlreadyProgrammed || next != cell {
							t.Fatalf("history=%d/%d step=%d repeated Program=(%#v,%v)", length, encoded, step, next, err)
						}
					} else {
						if err != nil {
							t.Fatalf("history=%d/%d step=%d Program: %v", length, encoded, step, err)
						}
						cell = next
						state = Programmed
					}
				case 4:
					next, err := cell.Erase()
					if err != nil {
						t.Fatalf("history=%d/%d step=%d Erase: %v", length, encoded, step, err)
					}
					cell = next
					state = Erased
				}
			}
		}
	}
}

func TestZeroCellReturnsZeroAndUnconfiguredForEveryMethod(t *testing.T) {
	var cell Cell
	if state, err := cell.State(); state != 0 || err != ErrUnconfigured {
		t.Fatalf("State()=(%d,%v)", state, err)
	}
	if threshold, err := cell.ThresholdMilliVolts(); threshold != 0 || err != ErrUnconfigured {
		t.Fatalf("ThresholdMilliVolts()=(%d,%v)", threshold, err)
	}
	if bit, err := cell.ReadBit(); bit != 0 || err != ErrUnconfigured {
		t.Fatalf("ReadBit()=(%d,%v)", bit, err)
	}
	if next, err := cell.Program(); next != (Cell{}) || err != ErrUnconfigured {
		t.Fatalf("Program()=(%#v,%v)", next, err)
	}
	if next, err := cell.Erase(); next != (Cell{}) || err != ErrUnconfigured {
		t.Fatalf("Erase()=(%#v,%v)", next, err)
	}
}

func TestEraseResetsCharge(t *testing.T) {
	cell, err := New(validConfig())
	if err != nil {
		t.Fatal(err)
	}
	programmed, err := cell.Program()
	if err != nil {
		t.Fatal(err)
	}
	erased, err := programmed.Erase()
	if err != nil {
		t.Fatal(err)
	}
	threshold, err := erased.ThresholdMilliVolts()
	if err != nil || threshold != validConfig().ErasedThresholdMilliVolts {
		t.Fatalf("threshold after erase=%d, want 1800 (err=%v)", threshold, err)
	}
	bit, err := erased.ReadBit()
	if err != nil || bit != 1 {
		t.Fatalf("bit after erase=%d, want 1 (err=%v)", bit, err)
	}
}

func TestEveryByteBridgesEightCellsAndDB01(t *testing.T) {
	config := validConfig()
	for value := 0; value <= 0xff; value++ {
		var cells [8]Cell
		var packed byte
		for bit := range cells {
			cell, err := New(config)
			if err != nil {
				t.Fatal(err)
			}
			if byte(value)&(1<<bit) == 0 {
				cell, err = cell.Program()
				if err != nil {
					t.Fatal(err)
				}
			}
			cells[bit] = cell
			read, err := cell.ReadBit()
			if err != nil {
				t.Fatal(err)
			}
			packed |= read << bit
		}
		if packed != byte(value) {
			t.Fatalf("byte 0x%02x packed as 0x%02x", value, packed)
		}

		device, err := nandflash.New(nandflash.Config{
			Geometry: nandflash.Geometry{Blocks: 1, PagesPerBlock: 1, PageSizeBytes: 1},
		})
		if err != nil {
			t.Fatal(err)
		}
		if err := device.Program(0, 0, []byte{byte(value)}); err != nil {
			t.Fatal(err)
		}
		page, err := device.Read(0, 0)
		if err != nil || len(page) != 1 || page[0] != packed {
			t.Fatalf("DB01 pattern 0x%02x read=%x err=%v, packed=0x%02x", value, page, err, packed)
		}
		marked, err := device.IsProgrammed(0, 0)
		if err != nil || !marked {
			t.Fatalf("DB01 pattern 0x%02x marker=%t err=%v", value, marked, err)
		}
		if err := device.Program(0, 0, []byte{byte(value)}); !errors.Is(err, nandflash.ErrProgrammed) {
			t.Fatalf("DB01 second program error=%v", err)
		}

		if err := device.EraseBlock(0); err != nil {
			t.Fatal(err)
		}
		after, err := device.Read(0, 0)
		if err != nil || after[0] != 0xff {
			t.Fatalf("DB01 erase after 0x%02x = %x, err=%v", value, after, err)
		}
		var erasedByte byte
		for bit := range cells {
			cells[bit], err = cells[bit].Erase()
			if err != nil {
				t.Fatal(err)
			}
			read, err := cells[bit].ReadBit()
			if err != nil {
				t.Fatal(err)
			}
			erasedByte |= read << bit
		}
		if erasedByte != 0xff {
			t.Fatalf("cell erase after 0x%02x packed as 0x%02x", value, erasedByte)
		}
	}
}

func TestConsumedAllFFMarkerDiffersFromErasedPage(t *testing.T) {
	device, err := nandflash.New(nandflash.Config{
		Geometry: nandflash.Geometry{Blocks: 1, PagesPerBlock: 1, PageSizeBytes: 1},
	})
	if err != nil {
		t.Fatal(err)
	}
	before, err := device.Read(0, 0)
	if err != nil || before[0] != 0xff {
		t.Fatalf("new page=%x err=%v", before, err)
	}
	marked, err := device.IsProgrammed(0, 0)
	if err != nil || marked {
		t.Fatalf("new page marker=%t err=%v", marked, err)
	}
	if err := device.Program(0, 0, []byte{0xff}); err != nil {
		t.Fatal(err)
	}
	after, err := device.Read(0, 0)
	if err != nil || after[0] != 0xff {
		t.Fatalf("programmed 0xff bytes=%x err=%v", after, err)
	}
	marked, err = device.IsProgrammed(0, 0)
	if err != nil || !marked {
		t.Fatalf("programmed 0xff marker=%t err=%v", marked, err)
	}
	if err := device.Program(0, 0, []byte{0xff}); !errors.Is(err, nandflash.ErrProgrammed) {
		t.Fatalf("second 0xff program error=%v", err)
	}
	if err := device.EraseBlock(0); err != nil {
		t.Fatal(err)
	}
	reset, err := device.Read(0, 0)
	if err != nil || reset[0] != 0xff {
		t.Fatalf("after erase bytes=%x err=%v", reset, err)
	}
	marked, err = device.IsProgrammed(0, 0)
	if err != nil || marked {
		t.Fatalf("after erase marker=%t err=%v", marked, err)
	}
	count, err := device.EraseCount(0)
	if err != nil || count != 1 {
		t.Fatalf("erase count=%d err=%v", count, err)
	}
}

func TestReadGateAtEitherBandBoundaryIsRefused(t *testing.T) {
	for _, boundary := range []struct {
		name string
		set  func(*Config)
	}{
		{"erased edge", func(c *Config) { c.ReadGateMilliVolts = c.ErasedBand.MaxMilliVolts }},
		{"programmed edge", func(c *Config) { c.ReadGateMilliVolts = c.ProgrammedBand.MinMilliVolts }},
	} {
		t.Run(boundary.name, func(t *testing.T) {
			config := validConfig()
			boundary.set(&config)
			cell, err := New(config)
			if err != ErrReadSeparation || cell != (Cell{}) {
				t.Fatalf("band-boundary config returned cell=%#v err=%v; want zero and ErrReadSeparation", cell, err)
			}
		})
	}
}
