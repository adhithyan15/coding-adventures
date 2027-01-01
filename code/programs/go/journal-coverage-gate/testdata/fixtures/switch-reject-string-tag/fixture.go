package fixture

type Stage uint8
func StringTag(tag string) bool {
    switch tag {
    case "ready": return true
    default: return false
    }
}
