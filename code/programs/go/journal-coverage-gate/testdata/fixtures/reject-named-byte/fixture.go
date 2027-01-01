package fixture

type NamedByte uint8

func Count(values []NamedByte) int {
 total := 0
 for _, value := range values {
  total += int(value)
 }
 return total
}
