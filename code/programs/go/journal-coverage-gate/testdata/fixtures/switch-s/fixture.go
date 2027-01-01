package fixture

type Stage uint8
type Lower struct { Stage Stage }

func Choose(lower Lower, first, second, third func() Stage, stop bool) Stage {
    result := Stage(0)
    switch lower.Stage {
    case first(), second():
        local := Stage(10)
        if stop {
            break
        }
        result = local
    case third():
        local := Stage(30)
        result = local
    default:
        result = Stage(0)
    }
    return result
}
