package fixture

func failRange() []byte {
    panic("range")
}
func PanicRange() {
    for _, value := range failRange() {
        _ = value
    }
}
