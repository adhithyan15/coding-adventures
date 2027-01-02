package fixture

type Stage uint8
func Matches(tag Stage, expected func() Stage) bool {
    switch tag {
    case expected():
        return true
    }
    return false
}
