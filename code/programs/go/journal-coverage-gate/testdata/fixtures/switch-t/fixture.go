package fixture

type Stage uint8
func Choose(tag func() Stage, expected func() Stage) Stage {
    switch tag() {
    case expected():
        return Stage(1)
    default:
        return Stage(0)
    }
}
