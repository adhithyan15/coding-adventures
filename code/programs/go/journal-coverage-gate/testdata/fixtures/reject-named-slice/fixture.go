package fixture

type ByteValues []byte

func Count(values ByteValues) int {
 total := 0
 for _, value := range values {
  total += int(value)
 }
 return total
}
