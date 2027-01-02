package fixture

func UnhandledAssignment(a, b bool) bool {
	x := a && b
	return x
}
