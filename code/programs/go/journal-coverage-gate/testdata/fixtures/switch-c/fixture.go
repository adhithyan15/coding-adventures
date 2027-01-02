package fixture

type Stage int8
func Matches(tag Stage) bool {
    switch tag {
    case 7, 9:
        return true
    default:
        return false
    }
}
