package fixture

type limits struct { A uint64; B uint64 }

func run(first, second uint64) limits {
    return limits{
        first,
        second,
    }
}
