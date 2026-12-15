package nativecapture

import "math"

const maxIdentityArgvBytes = 16 << 20

// PlanIdentity returns the identity of the complete canonical KILN11 plan.
func PlanIdentity(plan Plan) (Identity, error) {
	if err := PreflightPlan(plan); err != nil {
		return Identity{}, err
	}
	size, err := measure(MaxPreimageBytes, func(w *jsonBytes) { writePlan(w, plan) })
	if err != nil {
		return Identity{}, err
	}
	data, err := emit(size, func(w *jsonBytes) { writePlan(w, plan) })
	if err != nil {
		return Identity{}, err
	}
	return IdentityOf(data), nil
}

// EffectiveArgvIdentity validates borrowed operands and hashes their canonical array.
func EffectiveArgvIdentity(name string, operands []string) (Identity, error) {
	if !identifier(name, 64) {
		return Identity{}, reject("argv_identity", "name")
	}
	if len(operands) == math.MaxInt {
		return Identity{}, reject("argv_identity", "overflow")
	}
	if len(operands)+1 > 65536 {
		return Identity{}, reject("argv_identity", "count")
	}
	for _, arg := range operands {
		if !text(arg, 1<<20, true) {
			return Identity{}, reject("argv_identity", "text")
		}
	}
	step := PlanStep{Name: name, Argv: operands}
	size, err := measure(maxIdentityArgvBytes, func(w *jsonBytes) { writeEffectiveArgv(w, step) })
	if err != nil {
		return Identity{}, reject("argv_identity", "byte_limit")
	}
	data, err := emit(size, func(w *jsonBytes) { writeEffectiveArgv(w, step) })
	if err != nil {
		return Identity{}, reject("argv_identity", "byte_limit")
	}
	return IdentityOf(data), nil
}
