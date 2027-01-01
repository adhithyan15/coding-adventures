package fixture
func RejectLabel(values []byte) {
outer:
    for _, value := range values {
        _ = value
        break outer
    }
}
