package fixture

type Stage uint8
func SelectTag(ch <-chan int) int {
    select {
    case value := <-ch: return value
    default: return 0
    }
}
