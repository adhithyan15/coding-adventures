package fixture

type _covSwitchTag0 uint8
func Choose(tag _covSwitchTag0) bool {
    switch tag {
    case 1:
        return true
    default:
        return false
    }
}
