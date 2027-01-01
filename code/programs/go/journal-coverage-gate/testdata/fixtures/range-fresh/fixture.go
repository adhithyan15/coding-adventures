package fixture

type Event struct { Weight int }
type Captured struct { Read func() int; Address *Event }
func CaptureFresh(events []Event) []Captured {
    out := []Captured{}
    for _, event := range events {
        out = append(out, Captured{Address: &event, Read: func() int {
            return event.Weight
        }})
    }
    return out
}
