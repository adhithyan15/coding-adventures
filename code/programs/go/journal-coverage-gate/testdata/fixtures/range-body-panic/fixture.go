package fixture

func panicValue(value byte) {
    panic(value)
}
func PanicBody(values []byte) {
    for _, value := range values {
        panicValue(value)
    }
}
