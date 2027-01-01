package fixture

func First(values []byte) int {
    for _, value := range values {
        return int(value)
    }
    return -1
}
