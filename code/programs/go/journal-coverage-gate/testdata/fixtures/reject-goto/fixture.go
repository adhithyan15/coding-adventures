package fixture
func RejectGoto(values []byte) {
    for _, value := range values {
        _ = value
        goto done
    }
done:
    return
}
