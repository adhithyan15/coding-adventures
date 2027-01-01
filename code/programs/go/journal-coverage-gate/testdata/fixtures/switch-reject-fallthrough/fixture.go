package fixture

type Stage uint8
func Fallthrough(tag Stage) Stage {
    switch tag {
    case Stage(1): fallthrough
    default: return Stage(0)
    }
    return Stage(1)
}
