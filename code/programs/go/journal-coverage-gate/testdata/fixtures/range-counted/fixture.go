package fixture

func countedRange(values []byte, calls *int) []byte {
    *calls = *calls + 1
    return values
}
func SumCounted(values []byte, calls *int) int {
    total := 0
    for index, value := range countedRange(values, calls) {
        total += index + int(value)
    }
    return total
}
