package fixture
func RejectMap(values map[int]byte) {
    for _, value := range values {
        _ = value
    }
}
