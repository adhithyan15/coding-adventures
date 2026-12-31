package fixture

type Limits struct {
    MaxEvents uint64
    MaxOperations uint64
}

func build(limits Limits, step func() uint64) Limits {
    return decode(Limits{
        MaxEvents: limits.MaxEvents, MaxOperations: step(),
    })
}

func decode(value Limits) Limits {
    return value
}
