package fixture

type Event struct { Weight int }
type Captured struct { Read func() int; Address *Event }
func Capture(events []Event) []Captured {
    out := []Captured{}
    for _, event := range events {
        event := event
        out = append(out, Captured{Address: &event, Read: func() int {
            return event.Weight
        }})
    }
    return out
}
