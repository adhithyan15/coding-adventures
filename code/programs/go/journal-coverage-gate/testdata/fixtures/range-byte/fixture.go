package fixture

func Sum(values []byte, add bool) int {
    total := 0
    for _, value := range values {
        total += int(value)
        if add {
            total++
        }
    }
    return total
}
