package fixture

type Stage uint8
func Jump(tag Stage) Stage {
    switch tag {
    case Stage(1): goto Done
    default: return Stage(0)
    }
Done:
    return Stage(1)
}
