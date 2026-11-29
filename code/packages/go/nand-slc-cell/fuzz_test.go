package nandslccell

import "testing"

// FuzzCellAgainstIntegerModel generates configurations and command histories.
// Its oracle uses integer comparisons and a separate two-state variable; it
// never calls the transistor model to decide an expected bit.
func FuzzCellAgainstIntegerModel(f *testing.F) {
	f.Add([]byte{0, 44, 99, 127, 211, 3, 7, 0}, []byte{0, 1, 2, 3})
	f.Add([]byte{1, 44, 99, 127, 211, 3, 7, 0}, []byte{1, 2, 3, 0})
	f.Add([]byte{2, 44, 99, 127, 211, 3, 7, 0}, []byte{})
	f.Add([]byte{3, 44, 99, 127, 211, 3, 7, 0}, []byte{2, 2})
	f.Add([]byte{4, 44, 99, 127, 211, 3, 7, 0}, []byte{0, 1, 2})
	f.Add([]byte{5, 44, 99, 127, 211, 3, 7, 0}, []byte{0, 2, 3})
	f.Add([]byte{6, 44, 99, 127, 211, 3, 7, 0}, []byte{0, 1, 3})
	f.Fuzz(func(t *testing.T, fields, commands []byte) {
		if len(fields) < 8 || len(fields) > 64 || len(commands) > 128 {
			return
		}
		config := generatedConfig(fields)
		wantErr := integerConfigError(config)
		cell, gotErr := New(config)
		if gotErr != wantErr {
			t.Fatalf("New(%+v) error=%v, integer oracle=%v", config, gotErr, wantErr)
		}
		if wantErr != nil {
			if cell != (Cell{}) {
				t.Fatalf("refused config returned %#v", cell)
			}
			return
		}

		state := Erased
		for index, command := range commands {
			switch command % 5 {
			case 0:
				got, err := cell.State()
				if err != nil || got != state {
					t.Fatalf("command %d state=(%d,%v), model=%d", index, got, err, state)
				}
			case 1:
				threshold := config.ErasedThresholdMilliVolts
				if state == Programmed {
					threshold += config.ProgramChargeShiftMilliVolts
				}
				want := byte(0)
				if config.ReadGateMilliVolts >= threshold {
					want = 1
				}
				got, err := cell.ReadBit()
				if err != nil || got != want {
					t.Fatalf("command %d read=(%d,%v), integer model=%d", index, got, err, want)
				}
			case 2:
				want := config.ErasedThresholdMilliVolts
				if state == Programmed {
					want += config.ProgramChargeShiftMilliVolts
				}
				got, err := cell.ThresholdMilliVolts()
				if err != nil || got != want {
					t.Fatalf("command %d threshold=(%d,%v), model=%d", index, got, err, want)
				}
			case 3:
				next, err := cell.Program()
				if state == Programmed {
					if err != ErrAlreadyProgrammed || next != cell {
						t.Fatalf("command %d repeat Program=(%#v,%v)", index, next, err)
					}
				} else {
					if err != nil {
						t.Fatalf("command %d Program: %v", index, err)
					}
					cell = next
					state = Programmed
				}
			case 4:
				next, err := cell.Erase()
				if err != nil {
					t.Fatalf("command %d Erase: %v", index, err)
				}
				cell = next
				state = Erased
			}
		}
	})
}

// generatedConfig keeps most random inputs near useful voltage combinations,
// while the mode byte deliberately selects each invalid-precedence branch.
func generatedConfig(fields []byte) Config {
	erasedThreshold := int64(1500) + int64(fields[1])%501
	config := Config{
		ErasedBand:                   ThresholdBand{MinMilliVolts: 1500, MaxMilliVolts: 2000},
		ProgrammedBand:               ThresholdBand{MinMilliVolts: 3000, MaxMilliVolts: 3500},
		ErasedThresholdMilliVolts:    erasedThreshold,
		ProgramChargeShiftMilliVolts: 3000 - erasedThreshold + int64(fields[2])%501,
		ReadGateMilliVolts:           2001 + int64(fields[3])%999,
	}
	switch fields[0] % 7 {
	case 1:
		config.ReadGateMilliVolts = config.ErasedBand.MaxMilliVolts
	case 2:
		config.ErasedBand.MinMilliVolts = 2001
	case 3:
		config.ProgramChargeShiftMilliVolts = 5001
	case 4:
		config.ErasedThresholdMilliVolts = config.ErasedBand.MaxMilliVolts + 1
	case 5:
		config.ProgramChargeShiftMilliVolts = 0
	case 6:
		config.ProgramChargeShiftMilliVolts = 200
	}
	return config
}

// integerConfigError is deliberately expressed as a direct, ordered oracle
// rather than by reusing New's validation helpers.
func integerConfigError(config Config) error {
	values := [...]int64{
		config.ErasedBand.MinMilliVolts,
		config.ErasedBand.MaxMilliVolts,
		config.ProgrammedBand.MinMilliVolts,
		config.ProgrammedBand.MaxMilliVolts,
		config.ErasedThresholdMilliVolts,
		config.ProgramChargeShiftMilliVolts,
		config.ReadGateMilliVolts,
	}
	for _, value := range values {
		if value < 0 || value > 5000 {
			return ErrVoltageRange
		}
	}
	if config.ErasedBand.MinMilliVolts > config.ErasedBand.MaxMilliVolts ||
		config.ProgrammedBand.MinMilliVolts > config.ProgrammedBand.MaxMilliVolts {
		return ErrBandOrder
	}
	if config.ReadGateMilliVolts <= config.ErasedBand.MaxMilliVolts ||
		config.ReadGateMilliVolts >= config.ProgrammedBand.MinMilliVolts {
		return ErrReadSeparation
	}
	if config.ErasedThresholdMilliVolts < config.ErasedBand.MinMilliVolts ||
		config.ErasedThresholdMilliVolts > config.ErasedBand.MaxMilliVolts {
		return ErrErasedThreshold
	}
	if config.ProgramChargeShiftMilliVolts == 0 {
		return ErrChargeShift
	}
	programmed := config.ErasedThresholdMilliVolts + config.ProgramChargeShiftMilliVolts
	if programmed < config.ProgrammedBand.MinMilliVolts || programmed > config.ProgrammedBand.MaxMilliVolts {
		return ErrProgrammedThreshold
	}
	return nil
}
