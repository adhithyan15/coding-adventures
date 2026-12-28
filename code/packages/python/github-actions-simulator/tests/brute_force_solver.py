"""A stand-in solver for tests only: try the free variables, not too many.

Every other variable is a gate output, so unit propagation settles it.  This
is exhaustive search with early pruning, not a solver to ship.
"""

from coding_adventures_github_actions_simulator.sat import Cnf, Sat, Unsat

LIMIT = 64


def propagate(clauses, values):
    """Apply forced assignments; False on a falsified clause."""
    changed = True
    while changed:
        changed = False
        for clause in clauses:
            open_literal, open_count = 0, 0
            for literal in clause:
                value = values.get(abs(literal))
                if value is None:
                    open_literal, open_count = literal, open_count + 1
                elif value == (literal > 0):
                    break
            else:
                if open_count == 0:
                    return False
                if open_count == 1:
                    values[abs(open_literal)] = open_literal > 0
                    changed = True
    return True


class BruteForceSolver:
    def solve(self, cnf: Cnf) -> Sat | Unsat:
        if len(cnf.inputs) > LIMIT:
            raise ValueError("too many free variables for the test solver")

        def search(values):
            if not propagate(cnf.clauses, values):
                return None
            free = next((v for _, v in cnf.inputs if v not in values), None)
            if free is None:
                return values
            for choice in (False, True):
                found = search({**values, free: choice})
                if found is not None:
                    return found
            return None

        model = search({})
        return Unsat() if model is None else Sat(model)
