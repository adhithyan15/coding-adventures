package fixture

type Count uint64
type Pair struct {
    First Count
    Second Count
}

func combine(a, b Count) Count {
    return a + b
}

func Build(first, second func() Count) *Pair {
    result := &Pair{
        First:
            combine(
                first(),
                7,
            ),
        Second:
            combine(
                second(),
                8,
            ),
    }
    return result
}
