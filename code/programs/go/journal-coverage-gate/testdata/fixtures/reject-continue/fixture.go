package fixture
func RejectContinue(values []byte) {
    for _, value := range values {
        _ = value
        continue
    }
}
