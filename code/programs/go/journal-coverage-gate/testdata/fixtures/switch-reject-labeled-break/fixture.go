package fixture

type Stage uint8
func LabeledBreak(tag Stage) Stage {
Outer:
    switch tag {
    case Stage(1): break Outer
    default: return Stage(0)
    }
    return Stage(1)
}
