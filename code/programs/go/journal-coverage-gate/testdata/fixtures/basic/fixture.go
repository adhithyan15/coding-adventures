package fixture

type Flag bool

func Identity(value bool) bool { return value }

func Run(a, b bool) bool {
	if a && b {
		return true
	}
	return false
}

func Value(a, b bool) bool {
	return a && b
}

func LocalFunc(a, b bool) bool {
	fn := func() bool {
		if a && b {
			return true
		}
		return false
	}
	return fn()
}

func Negated(a bool) bool {
	if !a {
		return true
	}
	return false
}

func NegatedAnd(a, b bool) bool {
	if !a && b {
		return true
	}
	return false
}

func Named(a, b Flag) bool {
	return bool(a && b)
}

func Constant(a bool) bool { return Identity(a && true) }
