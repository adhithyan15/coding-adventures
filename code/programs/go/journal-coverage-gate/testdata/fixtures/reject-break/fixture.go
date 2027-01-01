package fixture
func RejectBreak(values []byte) {
    for _, value := range values {
        _ = value
        break
    }
}
