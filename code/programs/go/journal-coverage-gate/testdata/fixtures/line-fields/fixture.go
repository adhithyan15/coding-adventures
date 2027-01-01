package fixture

type limits struct {
    MaxBytes uint64
    MaxEvents uint64
    MaxOperations uint64
    MaxSentinel uint64
    MaxRemaining uint64
}

const frameLimit uint64 = 1 << 40

func build(step func() uint64, source *limits, max, used uint64) limits {
    return decode(limits{
        MaxBytes: frameLimit, MaxEvents: 1, MaxOperations: step(),
        MaxSentinel: source.MaxSentinel,
        MaxRemaining: max - used,
    })
}

func decode(value limits) limits { return value }
