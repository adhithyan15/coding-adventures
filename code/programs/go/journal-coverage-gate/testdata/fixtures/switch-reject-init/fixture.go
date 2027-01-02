package fixture

type Stage uint8
func Initializer(tag Stage) Stage {
    switch value := tag; value {
    case Stage(1): return value
    default: return Stage(0)
    }
}
