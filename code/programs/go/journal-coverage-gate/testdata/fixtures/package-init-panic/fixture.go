package fixture

var (
    initialized = panicBeforeTestMain()
)

func panicBeforeTestMain() int {
    panic("package initialization sentinel")
}
