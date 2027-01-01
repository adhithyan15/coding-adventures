package fixture

type Event struct { Weight int }
func SumEvents(events []Event, add bool) int {
    total := 0
    for _, event := range events {
        total += event.Weight
        if add {
            total++
        }
    }
    return total
}
