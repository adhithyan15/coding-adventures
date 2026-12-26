"""DIMACS reader and writer."""

from __future__ import annotations

import pytest

from coding_adventures_sat_solver import (
    CnfFormula,
    DimacsError,
    parse_dimacs,
    write_dimacs,
)


def test_parse_comments_spanning_crlf_tabs_and_terminator() -> None:
    text = "c hi é\r\n\r\np cnf 3 3\r\n1\r\n-2 0\t3 0\r\n-0\r\n %\r\nrubbish"
    assert parse_dimacs(text) == CnfFormula(3, ((0, 3), (4,), ()))


def test_write_is_canonical() -> None:
    formula = CnfFormula(2, ((0, 3), ()))
    assert write_dimacs(formula) == "p cnf 2 2\n1 -2 0\n 0"
    assert parse_dimacs(write_dimacs(formula)) == formula


def test_tabs_and_runs_of_blanks_separate_words() -> None:
    text = "p\t cnf  2\t1 \n\t1   \t-2  0"
    assert parse_dimacs(text) == CnfFormula(2, ((0, 3),))


@pytest.mark.parametrize(
    "text",
    [
        "",
        "c only a comment\n",
        "1 0\n",
        "p cnf 1\n",
        "p cnf 1 1 9\n1 0",
        "p sat 1 1\n1 0",
        "q cnf 1 1\n1 0",
        "p cnf x 1\n1 0",
        "p cnf 1 -1\n",
        "p cnf ١ 1\n1 0",  # Arabic-Indic digit: int() would accept it
        "p cnf 1 1\n١ 0",
        "p cnf 1 1\n1\x1c0",
        "p cnf 1 1\n+1 0",
        "p cnf 1 1\n1_0 0",
        "p cnf 1 1\n- 0",
        "p cnf 1 1\n2 0",
        "p cnf 1 1\n1",
        "p cnf 1 1\n",
        "p cnf 1 0\n1 0",
        "p cnf 1 1\n1 0\np cnf 1 1\n",
        "p cnf 1 1\n" + "1" * 5000 + " 0",
        "p cnf " + "9" * 5000 + " 0",
    ],
)
def test_malformed_input_is_a_typed_error(text: str) -> None:
    with pytest.raises(DimacsError):
        parse_dimacs(text)


@pytest.mark.parametrize(
    "formula",
    [
        CnfFormula(-1, ()),
        CnfFormula(True, ()),
        CnfFormula((1 << 30) + 1, ()),
        CnfFormula(1, ((2,),)),
        CnfFormula(1, ((-1,),)),
        CnfFormula(1, ((False,),)),
    ],
)
def test_writer_refuses_invalid_formulas(formula: CnfFormula) -> None:
    with pytest.raises(DimacsError):
        write_dimacs(formula)
