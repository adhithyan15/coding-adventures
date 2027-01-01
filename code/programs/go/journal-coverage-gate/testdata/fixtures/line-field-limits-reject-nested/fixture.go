package fixture

type Limits struct {
    MaxEvents uint64
    MaxOperations uint64
}
type sessionState struct { limits Limits }

func build(state sessionState, step func() uint64) Limits {
    return decode(Limits{
        MaxEvents: state.limits.MaxEvents, MaxOperations: step(),
    })
}

func decode(value Limits) Limits {
    return value
}
