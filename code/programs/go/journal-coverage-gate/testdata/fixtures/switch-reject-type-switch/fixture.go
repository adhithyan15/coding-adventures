package fixture

type Stage uint8
func TypeTag(value any) int {
    switch value.(type) {
    case int: return 1
    default: return 0
    }
}
