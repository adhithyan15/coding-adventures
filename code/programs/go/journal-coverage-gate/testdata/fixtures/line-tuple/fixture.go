package fixture

type Count uint64

func pair() (Count, Count) {
    return 1, 2
}

func sum(a, b Count) Count {
    return a + b
}

func Use() Count {
    return sum(
        pair(),
    )
}
