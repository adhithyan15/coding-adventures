package fixture
func RejectAssign(values []byte) {
    var value byte
    for _, value = range values {
        _ = value
    }
}
