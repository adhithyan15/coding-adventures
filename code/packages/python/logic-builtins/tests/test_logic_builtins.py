"""Tests for Prolog-inspired control and term builtins."""

from __future__ import annotations

import inspect
import io
import os
import re
import tempfile
from collections.abc import Callable, Iterator
from contextlib import contextmanager, redirect_stderr, redirect_stdout
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main
from logic_builtins import (
    PrologEvaluationError,
    PrologInstantiationError,
    PrologThrown,
    PrologTypeError,
    __version__,
    abolisho,
    absolute_file_nameo,
    access_fileo,
    acyclic_termo,
    add,
    all_differento,
    argo,
    assertao,
    assertzo,
    at_end_of_current_streamo,
    at_end_of_streamo,
    atom_charso,
    atom_codeso,
    atom_concato,
    atom_lengtho,
    atom_numbero,
    atomic_list_concato,
    atomic_list_concato_with_separator,
    atomico,
    atomo,
    bagofo,
    betweeno,
    call_cleanupo,
    callableo,
    callo,
    calltermo,
    catcho,
    char_codeo,
    clauseo,
    closeo,
    compare_termo,
    compound_name_argumentso,
    compound_name_arityo,
    compoundo,
    convlisto,
    copy_fileo,
    copytermo,
    current_atomo,
    current_functoro,
    current_inputo,
    current_outputo,
    current_predicateo,
    current_prolog_flago,
    current_streamo,
    cuto,
    cyclic_termo,
    delete_directory_and_contentso,
    delete_directoryo,
    delete_fileo,
    difo,
    directory_file_patho,
    directory_fileso,
    div,
    dynamico,
    excludeo,
    exists_directoryo,
    exists_fileo,
    expand_file_nameo,
    failo,
    falseo,
    fd_addo,
    fd_bool_ando,
    fd_bool_implieso,
    fd_bool_noto,
    fd_bool_oro,
    fd_elemento,
    fd_eqo,
    fd_geqo,
    fd_gto,
    fd_ino,
    fd_leqo,
    fd_lto,
    fd_mulo,
    fd_neqo,
    fd_reify_relationo,
    fd_scalar_product_relationo,
    fd_scalar_producto,
    fd_subo,
    fd_sum_relationo,
    fd_sumo,
    file_base_nameo,
    file_directory_nameo,
    file_name_extensiono,
    findallo,
    floordiv,
    flush_current_outputo,
    flush_outputo,
    foldlo,
    forallo,
    functoro,
    geqo,
    get_byteo,
    get_charo,
    get_codeo,
    get_current_byteo,
    get_current_charo,
    get_current_codeo,
    groundo,
    gto,
    ifthenelseo,
    iftheno,
    ignoreo,
    includeo,
    integero,
    iso,
    labeling_optionso,
    labelingo,
    leqo,
    lto,
    make_directory_patho,
    make_directoryo,
    maplisto,
    mod,
    mul,
    neg,
    nl_currento,
    nlo,
    nonvaro,
    not_same_termo,
    not_variant_termo,
    noto,
    number_charso,
    number_codeso,
    number_stringo,
    numbero,
    numbervarso,
    numeqo,
    numneqo,
    onceo,
    open_optionso,
    openo,
    partitiono,
    peek_byteo,
    peek_charo,
    peek_codeo,
    peek_current_byteo,
    peek_current_charo,
    peek_current_codeo,
    predicate_propertyo,
    prolog_iso,
    prolog_lto,
    prolog_numeqo,
    put_byteo,
    put_charo,
    put_codeo,
    put_current_byteo,
    put_current_charo,
    put_current_codeo,
    read_current_line_to_stringo,
    read_current_stringo,
    read_file_to_codeso,
    read_file_to_stringo,
    read_line_to_stringo,
    read_stringo,
    rename_fileo,
    repeato,
    retractallo,
    retracto,
    same_fileo,
    same_termo,
    scanlo,
    seeko,
    set_inputo,
    set_outputo,
    set_prolog_flago,
    set_stream_positiono,
    setofo,
    setup_call_cleanupo,
    size_fileo,
    stream_propertyo,
    string_charso,
    string_codeso,
    string_lengtho,
    stringo,
    sub,
    sub_atomo,
    sub_stringo,
    subsumes_termo,
    succo,
    term_hash_boundedo,
    term_hasho,
    term_variableso,
    termo_geqo,
    termo_gto,
    termo_leqo,
    termo_lto,
    throwo,
    time_fileo,
    trueo,
    unifiableo,
    unify_with_occurs_checko,
    univo,
    variant_termo,
    varo,
    working_directoryo,
    write_currento,
    writeo,
)
from logic_engine import (
    Compound,
    LogicVar,
    Number,
    atom,
    conj,
    disj,
    eq,
    fact,
    fail,
    fresh,
    logic_list,
    num,
    program,
    relation,
    rule,
    solve_all,
    solve_n,
    string,
    term,
    var,
)


class TestVersion:
    """Verify the package is importable and versioned."""

    def test_version_exists(self) -> None:
        assert __version__ == "0.15.0"


class TestFileTextBuiltins:
    """Bounded file-text helpers should stay deterministic and UTF-8 only."""

    def test_exists_fileo_succeeds_for_regular_files(self, tmp_path: Path) -> None:
        source_path = tmp_path / "data.txt"
        source_path.write_text("tea", encoding="utf-8")

        assert solve_all(
            program(),
            "ok",
            conj(eq("ok", "ok"), exists_fileo(string(str(source_path)))),
        ) == [atom("ok")]
        assert solve_all(
            program(),
            "ok",
            conj(eq("ok", "ok"), exists_fileo(string(str(tmp_path / "missing.txt")))),
        ) == []

    def test_read_file_to_stringo_reads_utf8_text(self, tmp_path: Path) -> None:
        source_path = tmp_path / "data.txt"
        source_path.write_text("tea\ncake", encoding="utf-8", newline="")
        contents = var("Contents")

        assert solve_all(
            program(),
            contents,
            read_file_to_stringo(atom(str(source_path)), contents),
        ) == [string("tea\ncake")]

    def test_read_file_to_codeso_reads_code_points(self, tmp_path: Path) -> None:
        source_path = tmp_path / "data.txt"
        source_path.write_text("A\n", encoding="utf-8", newline="")
        codes = var("Codes")

        assert solve_all(
            program(),
            codes,
            read_file_to_codeso(string(str(source_path)), codes),
        ) == [logic_list([num(65), num(10)])]

    def test_file_path_metadata_facade(self, tmp_path: Path) -> None:
        directory = tmp_path / "nested"
        directory.mkdir()
        source_path = directory / "story.pl"
        source_path.write_text("fact(a).\n", encoding="utf-8", newline="")
        symlink_path = tmp_path / "story-link.pl"
        try:
            symlink_path.symlink_to(source_path)
        except OSError:
            symlink_path = source_path

        directory_answer = var("Directory")
        base_answer = var("Base")
        joined_answer = var("Joined")
        name_answer = var("Name")
        extension_answer = var("Extension")
        absolute_answer = var("Absolute")
        size_answer = var("Size")
        time_answer = var("Time")
        result = var("Result")

        answers = solve_all(
            program(),
            result,
            conj(
                exists_directoryo(atom(str(directory))),
                access_fileo(atom(str(source_path)), atom("read")),
                absolute_file_nameo(atom(str(source_path)), absolute_answer),
                file_directory_nameo(atom(str(source_path)), directory_answer),
                file_base_nameo(atom(str(source_path)), base_answer),
                directory_file_patho(directory_answer, base_answer, joined_answer),
                file_name_extensiono(name_answer, extension_answer, base_answer),
                same_fileo(atom(str(source_path)), atom(str(symlink_path))),
                size_fileo(atom(str(source_path)), size_answer),
                time_fileo(atom(str(source_path)), time_answer),
                eq(
                    result,
                    term(
                        "file_metadata",
                        directory_answer,
                        base_answer,
                        joined_answer,
                        name_answer,
                        extension_answer,
                        absolute_answer,
                        size_answer,
                        time_answer,
                    ),
                ),
            ),
        )

        assert len(answers) == 1
        [answer] = answers
        assert isinstance(answer, Compound)
        assert answer.functor.name == "file_metadata"
        (
            directory_term,
            base_term,
            joined_term,
            name_term,
            extension_term,
            absolute_term,
            size_term,
            time_term,
        ) = answer.args
        assert directory_term == atom(str(directory))
        assert base_term == atom("story.pl")
        assert joined_term == atom(str(source_path))
        assert name_term == atom("story")
        assert extension_term == atom("pl")
        assert absolute_term == atom(str(source_path.resolve(strict=False)))
        assert size_term == num(len("fact(a).\n"))
        assert isinstance(time_term, Number)
        assert isinstance(time_term.value, int | float)

    def test_file_operation_facade_mutates_bounded_paths(self, tmp_path: Path) -> None:
        source_path = tmp_path / "draft.txt"
        renamed_path = tmp_path / "final.txt"
        created_directory = tmp_path / "created"
        source_path.write_text("draft\n", encoding="utf-8", newline="")
        old_cwd = Path.cwd()

        entries = var("Entries")
        old_directory = var("OldDirectory")
        cwd_entries = var("CwdEntries")
        result = var("Result")

        try:
            answers = solve_all(
                program(),
                result,
                conj(
                    make_directoryo(atom(str(created_directory))),
                    rename_fileo(atom(str(source_path)), atom(str(renamed_path))),
                    directory_fileso(atom(str(tmp_path)), entries),
                    delete_fileo(atom(str(renamed_path))),
                    delete_directoryo(atom(str(created_directory))),
                    working_directoryo(old_directory, atom(str(tmp_path))),
                    directory_fileso(atom("."), cwd_entries),
                    eq(
                        result,
                        term(
                            "file_operations",
                            entries,
                            old_directory,
                            cwd_entries,
                        ),
                    ),
                ),
            )
        finally:
            os.chdir(old_cwd)

        assert answers == [
            term(
                "file_operations",
                logic_list(["created", "final.txt"]),
                atom(str(old_cwd)),
                logic_list([]),
            ),
        ]
        assert not source_path.exists()
        assert not renamed_path.exists()
        assert not created_directory.exists()

    def test_recursive_file_operation_facade_uses_bounded_paths(
        self,
        tmp_path: Path,
    ) -> None:
        nested_directory = tmp_path / "nested" / "deep"
        source_path = nested_directory / "alpha.txt"
        copied_path = nested_directory / "alpha-copy.txt"

        matches = var("Matches")
        copied_contents = var("CopiedContents")
        result = var("Result")
        pattern = str(tmp_path / "**" / "*.txt")

        assert solve_all(
            program(),
            atom("ok"),
            conj(
                make_directory_patho(atom(str(nested_directory))),
                eq(atom("ok"), atom("ok")),
            ),
        ) == [atom("ok")]
        source_path.write_text("alpha\n", encoding="utf-8", newline="")

        answers = solve_all(
            program(),
            result,
            conj(
                copy_fileo(atom(str(source_path)), atom(str(copied_path))),
                expand_file_nameo(atom(pattern), matches),
                read_file_to_stringo(atom(str(copied_path)), copied_contents),
                delete_directory_and_contentso(atom(str(tmp_path / "nested"))),
                eq(result, term("recursive_file_ops", matches, copied_contents)),
            ),
        )

        assert answers == [
            term(
                "recursive_file_ops",
                logic_list([str(copied_path), str(source_path)]),
                string("alpha\n"),
            ),
        ]
        assert not nested_directory.exists()

    def test_file_stream_read_facade_tracks_cursor(self, tmp_path: Path) -> None:
        source_path = tmp_path / "stream.txt"
        source_path.write_text("first\nsecond", encoding="utf-8", newline="")
        stream = var("Stream")
        first_line = var("FirstLine")
        first_char = var("FirstChar")
        tail = var("Tail")
        result = var("Result")

        assert solve_all(
            program(),
            result,
            conj(
                openo(string(str(source_path)), "read", stream),
                read_line_to_stringo(stream, first_line),
                get_charo(stream, first_char),
                read_stringo(stream, num(5), tail),
                at_end_of_streamo(stream),
                closeo(stream),
                eq(result, term("stream_result", first_line, first_char, tail)),
            ),
        ) == [term("stream_result", string("first"), atom("s"), string("econd"))]

    def test_file_stream_write_facade_flushes_text(self, tmp_path: Path) -> None:
        output_path = tmp_path / "out.txt"
        stream = var("Stream")

        assert solve_all(
            program(),
            "ok",
            conj(
                openo(atom(str(output_path)), "write", stream),
                writeo(stream, string("tea")),
                nlo(stream),
                writeo(stream, atom("cake")),
                closeo(stream),
                eq("ok", "ok"),
            ),
        ) == [atom("ok")]
        assert output_path.read_text(encoding="utf-8") == "tea\ncake"

    def test_file_stream_alias_options_and_properties(self, tmp_path: Path) -> None:
        output_path = tmp_path / "aliased.txt"
        stream = var("Stream")
        alias_value = var("Alias")
        current_path = var("CurrentPath")
        current_mode = var("CurrentMode")
        result = var("Result")

        answers = solve_all(
            program(),
            result,
            conj(
                open_optionso(
                    atom(str(output_path)),
                    "write",
                    stream,
                    logic_list([
                        term("alias", atom("story_output")),
                        term("encoding", atom("utf8")),
                        term("type", atom("text")),
                    ]),
                ),
                writeo(atom("story_output"), string("tea")),
                flush_outputo(atom("story_output")),
                stream_propertyo(atom("story_output"), term("alias", alias_value)),
                current_streamo(current_path, current_mode, stream),
                closeo(atom("story_output")),
                eq(result, term("seen", current_path, current_mode, alias_value)),
            ),
        )

        assert answers == [term(
            "seen",
            atom(str(output_path)),
            atom("write"),
            atom("story_output"),
        )]
        assert output_path.read_text(encoding="utf-8") == "tea"

    def test_file_stream_positioning_rewinds_and_seeks(self, tmp_path: Path) -> None:
        source_path = tmp_path / "positioned.txt"
        source_path.write_text("abcdef", encoding="utf-8")
        stream = var("Stream")
        prefix = var("Prefix")
        saved_position = var("SavedPosition")
        replay = var("Replay")
        seek_position = var("SeekPosition")
        current_position = var("CurrentPosition")
        suffix = var("Suffix")
        result = var("Result")

        assert solve_all(
            program(),
            result,
            conj(
                open_optionso(
                    atom(str(source_path)),
                    "read",
                    stream,
                    logic_list([term("alias", atom("positioned_stream"))]),
                ),
                read_stringo(stream, num(2), prefix),
                stream_propertyo(stream, term("position", saved_position)),
                set_stream_positiono(atom("positioned_stream"), num(0)),
                read_stringo(stream, num(2), replay),
                seeko(stream, num(-1), atom("eof"), seek_position),
                stream_propertyo(stream, term("position", current_position)),
                read_stringo(stream, num(1), suffix),
                at_end_of_streamo(stream),
                closeo(stream),
                eq(
                    result,
                    term(
                        "positions",
                        prefix,
                        saved_position,
                        replay,
                        seek_position,
                        current_position,
                        suffix,
                    ),
                ),
            ),
        ) == [term(
            "positions",
            string("ab"),
            num(2),
            string("ab"),
            num(5),
            num(5),
            string("f"),
        )]

    def test_file_stream_positioning_rejects_out_of_bounds(
        self,
        tmp_path: Path,
    ) -> None:
        source_path = tmp_path / "positioned.txt"
        source_path.write_text("abc", encoding="utf-8")
        stream = var("Stream")

        [opened_stream] = solve_all(
            program(),
            stream,
            openo(atom(str(source_path)), "read", stream),
        )
        assert solve_all(
            program(),
            "ok",
            conj(set_stream_positiono(opened_stream, num(4)), eq("ok", "ok")),
        ) == []
        assert solve_all(
            program(),
            "ok",
            conj(closeo(opened_stream), eq("ok", "ok")),
        ) == [atom("ok")]

    def test_file_stream_character_and_code_io(self, tmp_path: Path) -> None:
        input_path = tmp_path / "chars-input.txt"
        output_path = tmp_path / "chars-output.txt"
        input_path.write_text("Az\n", encoding="utf-8", newline="")
        input_stream = var("InputStream")
        output_stream = var("OutputStream")
        peeked = var("Peeked")
        first_code = var("FirstCode")
        peeked_code = var("PeekedCode")
        second_char = var("SecondChar")
        newline_code = var("NewlineCode")
        eof_code = var("EofCode")
        current_peek = var("CurrentPeek")
        current_first = var("CurrentFirst")
        current_next_code = var("CurrentNextCode")
        result = var("Result")

        answers = solve_all(
            program(),
            result,
            conj(
                open_optionso(
                    atom(str(input_path)),
                    "read",
                    input_stream,
                    logic_list([term("alias", atom("char_input"))]),
                ),
                peek_charo(input_stream, peeked),
                get_codeo(input_stream, first_code),
                peek_codeo(input_stream, peeked_code),
                get_charo(input_stream, second_char),
                get_codeo(input_stream, newline_code),
                get_codeo(input_stream, eof_code),
                set_stream_positiono(atom("char_input"), num(0)),
                set_inputo(input_stream),
                peek_current_charo(current_peek),
                get_current_charo(current_first),
                peek_current_codeo(current_next_code),
                get_current_codeo(current_next_code),
                closeo(input_stream),
                open_optionso(
                    atom(str(output_path)),
                    "write",
                    output_stream,
                    logic_list([term("alias", atom("char_output"))]),
                ),
                put_charo(output_stream, atom("h")),
                put_codeo(output_stream, num(ord("i"))),
                set_outputo(atom("char_output")),
                put_current_charo(atom("!")),
                put_current_codeo(num(10)),
                closeo(output_stream),
                eq(
                    result,
                    term(
                        "chars",
                        peeked,
                        first_code,
                        peeked_code,
                        second_char,
                        newline_code,
                        eof_code,
                        current_peek,
                        current_first,
                        current_next_code,
                    ),
                ),
            ),
        )

        assert answers == [
            term(
                "chars",
                atom("A"),
                num(ord("A")),
                num(ord("z")),
                atom("z"),
                num(10),
                num(-1),
                atom("A"),
                atom("A"),
                num(ord("z")),
            ),
        ]
        assert output_path.read_text(encoding="utf-8") == "hi!\n"

    def test_binary_file_stream_byte_io(self, tmp_path: Path) -> None:
        input_path = tmp_path / "bytes-input.bin"
        output_path = tmp_path / "bytes-output.bin"
        input_path.write_bytes(bytes([65, 0, 255]))
        input_stream = var("InputStream")
        output_stream = var("OutputStream")
        peeked = var("Peeked")
        first = var("First")
        zero = var("Zero")
        high = var("High")
        eof = var("Eof")
        current_peek = var("CurrentPeek")
        current_first = var("CurrentFirst")
        type_property = var("TypeProperty")
        position = var("Position")
        result = var("Result")

        answers = solve_all(
            program(),
            result,
            conj(
                open_optionso(
                    atom(str(input_path)),
                    "read",
                    input_stream,
                    logic_list([
                        term("alias", atom("byte_input")),
                        term("type", atom("binary")),
                    ]),
                ),
                stream_propertyo(input_stream, type_property),
                eq(type_property, term("type", atom("binary"))),
                peek_byteo(input_stream, peeked),
                get_byteo(input_stream, first),
                get_byteo(input_stream, zero),
                stream_propertyo(input_stream, term("position", position)),
                peek_byteo(input_stream, high),
                get_byteo(input_stream, high),
                get_byteo(input_stream, eof),
                at_end_of_streamo(input_stream),
                set_stream_positiono(atom("byte_input"), num(1)),
                set_inputo(input_stream),
                peek_current_byteo(current_peek),
                get_current_byteo(current_first),
                closeo(input_stream),
                open_optionso(
                    atom(str(output_path)),
                    "write",
                    output_stream,
                    logic_list([
                        term("alias", atom("byte_output")),
                        term("type", atom("binary")),
                    ]),
                ),
                put_byteo(output_stream, num(65)),
                put_byteo(output_stream, num(0)),
                set_outputo(atom("byte_output")),
                put_current_byteo(num(255)),
                closeo(output_stream),
                eq(
                    result,
                    term(
                        "bytes",
                        peeked,
                        first,
                        zero,
                        position,
                        high,
                        eof,
                        current_peek,
                        current_first,
                    ),
                ),
            ),
        )

        assert answers == [
            term(
                "bytes",
                num(65),
                num(65),
                num(0),
                num(2),
                num(255),
                num(-1),
                num(0),
                num(0),
            ),
        ]
        assert output_path.read_bytes() == bytes([65, 0, 255])

    def test_current_stream_facade_reads_and_writes_selected_streams(
        self,
        tmp_path: Path,
    ) -> None:
        input_path = tmp_path / "current-input.txt"
        output_path = tmp_path / "current-output.txt"
        input_path.write_text("abcdef", encoding="utf-8")
        input_stream = var("InputStream")
        output_stream = var("OutputStream")
        current_input = var("CurrentInput")
        current_output = var("CurrentOutput")
        first_char = var("FirstChar")
        chunk = var("Chunk")
        line = var("Line")
        input_property = var("InputProperty")
        output_property = var("OutputProperty")
        result = var("Result")

        answers = solve_all(
            program(),
            result,
            conj(
                open_optionso(
                    atom(str(input_path)),
                    "read",
                    input_stream,
                    logic_list([term("alias", atom("selected_input"))]),
                ),
                open_optionso(
                    atom(str(output_path)),
                    "write",
                    output_stream,
                    logic_list([term("alias", atom("selected_output"))]),
                ),
                set_inputo(atom("selected_input")),
                set_outputo(atom("selected_output")),
                current_inputo(current_input),
                current_outputo(current_output),
                get_current_charo(first_char),
                read_current_stringo(num(2), chunk),
                read_current_line_to_stringo(line),
                at_end_of_current_streamo(),
                write_currento(string("tea")),
                nl_currento(),
                write_currento(term("cake", atom("slice"))),
                flush_current_outputo(),
                stream_propertyo(input_stream, input_property),
                eq(input_property, atom("current_input")),
                stream_propertyo(output_stream, output_property),
                eq(output_property, atom("current_output")),
                closeo(input_stream),
                closeo(output_stream),
                eq(
                    result,
                    term(
                        "current_streams",
                        current_input,
                        current_output,
                        first_char,
                        chunk,
                        line,
                    ),
                ),
            ),
        )
        assert len(answers) == 1
        [answer] = answers
        assert isinstance(answer, Compound)
        assert answer.functor.name == "current_streams"
        (
            current_input_answer,
            current_output_answer,
            first,
            chunk_answer,
            line_answer,
        ) = answer.args
        assert current_input_answer != current_output_answer
        assert first == atom("a")
        assert chunk_answer == string("bc")
        assert line_answer == string("def")
        assert output_path.read_text(encoding="utf-8") == "tea\ncake(slice)"

    def test_standard_streams_are_available_by_default(
        self,
        capsys: _CaptureFixture,
    ) -> None:
        current_input = var("CurrentInput")
        current_output = var("CurrentOutput")
        path = var("Path")
        mode = var("Mode")
        handle = var("Handle")
        result = var("Result")

        answers = solve_all(
            program(),
            result,
            conj(
                set_inputo(atom("user_input")),
                set_outputo(atom("user_output")),
                current_inputo(current_input),
                current_outputo(current_output),
                at_end_of_current_streamo(),
                write_currento(string("stdout")),
                nl_currento(),
                writeo(atom("user_error"), string("stderr")),
                flush_current_outputo(),
                flush_outputo(atom("user_error")),
                stream_propertyo(atom("user_input"), term("alias", atom("user_input"))),
                stream_propertyo(
                    atom("user_output"),
                    term("alias", atom("user_output")),
                ),
                current_streamo(path, mode, handle),
                eq(path, atom("user_error")),
                eq(mode, atom("append")),
                eq(handle, atom("$stream_user_error")),
                eq(result, term("standard_streams", current_input, current_output)),
            ),
        )

        captured = capsys.readouterr()
        assert answers == [
            term(
                "standard_streams",
                atom("$stream_user_input"),
                atom("$stream_user_output"),
            ),
        ]
        assert captured.out == "stdout\n"
        assert captured.err == "stderr"


class TestAdvancedControlBuiltins:
    """Advanced control should stay honest about committed search behavior."""

    def test_trueo_succeeds_once_and_preserves_state(self) -> None:
        item = var("Item")

        assert solve_all(program(), item, conj(eq(item, "tea"), trueo())) == [
            atom("tea"),
        ]

    def test_failo_fails_without_successor_states(self) -> None:
        item = var("Item")

        assert solve_all(program(), item, conj(eq(item, "tea"), failo())) == []

    def test_iftheno_commits_to_first_condition_proof(self) -> None:
        guard = var("Guard")
        result = var("Result")

        assert solve_all(
            program(),
            result,
            iftheno(
                disj(eq(guard, "first"), eq(guard, "second")),
                eq(result, guard),
            ),
        ) == [atom("first")]

    def test_iftheno_keeps_then_branch_backtracking(self) -> None:
        guard = var("Guard")
        result = var("Result")

        assert solve_all(
            program(),
            result,
            iftheno(
                disj(eq(guard, "first"), eq(guard, "second")),
                disj(
                    eq(result, term("choice", guard, "a")),
                    eq(result, term("choice", guard, "b")),
                ),
            ),
        ) == [
            term("choice", "first", "a"),
            term("choice", "first", "b"),
        ]

    def test_iftheno_fails_when_condition_fails(self) -> None:
        result = var("Result")

        assert solve_all(program(), result, iftheno(fail(), eq(result, "then"))) == []

    def test_ifthenelseo_chooses_then_branch_when_condition_succeeds(self) -> None:
        guard = var("Guard")
        result = var("Result")

        assert solve_all(
            program(),
            result,
            ifthenelseo(
                disj(eq(guard, "first"), eq(guard, "second")),
                eq(result, term("then", guard)),
                eq(result, "else"),
            ),
        ) == [term("then", "first")]

    def test_ifthenelseo_chooses_else_from_original_state(self) -> None:
        item = var("Item")

        assert solve_all(
            program(),
            item,
            ifthenelseo(
                conj(eq(item, "condition-binding"), fail()),
                eq(item, "then"),
                eq(item, "else"),
            ),
        ) == [atom("else")]

    def test_ifthenelseo_freshens_rule_local_variables(self) -> None:
        candidate = relation("candidate", 1)
        chosen = relation("chosen", 1)
        choice = var("Choice")
        result = var("Result")
        output = var("Output")

        prog = program(
            fact(candidate("first")),
            fact(candidate("second")),
            rule(
                chosen(result),
                ifthenelseo(
                    candidate(choice),
                    eq(result, choice),
                    eq(result, "none"),
                ),
            ),
        )

        assert solve_all(prog, output, chosen(output)) == [atom("first")]

    def test_forallo_succeeds_when_every_generated_proof_passes(self) -> None:
        marker = var("Marker")
        item = var("Item")

        assert solve_all(
            program(),
            marker,
            conj(
                eq(marker, "ok"),
                forallo(disj(eq(item, 1), eq(item, 2)), lto(item, 3)),
            ),
        ) == [atom("ok")]

    def test_forallo_fails_when_any_generated_proof_fails_test(self) -> None:
        marker = var("Marker")
        item = var("Item")

        assert solve_all(
            program(),
            marker,
            conj(
                eq(marker, "ok"),
                forallo(disj(eq(item, 1), eq(item, 4)), lto(item, 3)),
            ),
        ) == []

    def test_forallo_succeeds_vacuously_and_does_not_leak_bindings(self) -> None:
        item = var("Item")

        assert solve_all(program(), item, forallo(fail(), fail())) == [item]
        assert solve_all(
            program(),
            item,
            forallo(disj(eq(item, 1), eq(item, 2)), numbero(item)),
        ) == [item]

    def test_control_goal_terms_preserve_rule_local_freshening(self) -> None:
        item = var("Item")
        probe_result = var("Probe")
        output = var("Output")
        inner = var("Inner")
        item_rel = relation("item", 1)
        blocked = relation("blocked", 1)
        allowed = relation("allowed", 1)
        probe = relation("probe", 1)
        first_probe = relation("first_probe", 1)
        all_small = relation("all_small", 0)
        visible = relation("visible", 2)

        prog = program(
            fact(item_rel("tea")),
            fact(item_rel("cake")),
            fact(blocked("cake")),
            fact(probe("first")),
            fact(probe("second")),
            rule(allowed(item), conj(item_rel(item), noto(blocked(item)))),
            rule(first_probe(probe_result), onceo(probe(probe_result))),
            rule(
                all_small(),
                forallo(disj(eq(inner, 1), eq(inner, 2)), lto(inner, 3)),
            ),
            rule(
                visible(item, probe_result),
                conj(allowed(item), first_probe(probe_result), all_small()),
            ),
        )

        assert solve_all(prog, output, visible(output, probe_result)) == [atom("tea")]
        assert solve_all(prog, probe_result, visible(output, probe_result)) == [
            atom("first"),
        ]

    def test_advanced_control_rejects_non_goals(self) -> None:
        with _raises(TypeError):
            iftheno(object(), trueo())
        with _raises(TypeError):
            iftheno(trueo(), object())
        with _raises(TypeError):
            ifthenelseo(object(), trueo(), failo())
        with _raises(TypeError):
            ifthenelseo(trueo(), object(), failo())
        with _raises(TypeError):
            ifthenelseo(trueo(), failo(), object())
        with _raises(TypeError):
            forallo(object(), trueo())
        with _raises(TypeError):
            forallo(trueo(), object())


class TestCollectionBuiltins:
    """Collection helpers should turn streams of proofs into logic lists."""

    def test_findallo_collects_answers_in_proof_order(self) -> None:
        item = var("Item")
        results = var("Results")

        assert solve_all(
            program(),
            results,
            findallo(item, disj(eq(item, "tea"), eq(item, "cake")), results),
        ) == [logic_list(["tea", "cake"])]

    def test_findallo_preserves_duplicates(self) -> None:
        item = var("Item")
        results = var("Results")

        assert solve_all(
            program(),
            results,
            findallo(item, disj(eq(item, "tea"), eq(item, "tea")), results),
        ) == [logic_list(["tea", "tea"])]

    def test_findallo_succeeds_with_empty_list_when_goal_fails(self) -> None:
        item = var("Item")
        results = var("Results")

        assert solve_all(program(), results, findallo(item, fail(), results)) == [
            logic_list([]),
        ]

    def test_findallo_does_not_leak_inner_bindings_outside_results(self) -> None:
        item = var("Item")
        results = var("Results")

        assert solve_all(
            program(),
            (item, results),
            findallo(item, disj(eq(item, "tea"), eq(item, "cake")), results),
        ) == [(item, logic_list(["tea", "cake"]))]

    def test_bagofo_preserves_duplicates_and_fails_when_empty(self) -> None:
        item = var("Item")
        results = var("Results")

        assert solve_all(
            program(),
            results,
            bagofo(item, disj(eq(item, "tea"), eq(item, "tea")), results),
        ) == [logic_list(["tea", "tea"])]
        assert solve_all(program(), results, bagofo(item, fail(), results)) == []

    def test_bagofo_groups_by_free_goal_variables(self) -> None:
        parent = relation("parent", 2)
        parent_name = var("Parent")
        child = var("Child")
        children = var("Children")
        family = program(
            fact(parent("homer", "bart")),
            fact(parent("homer", "lisa")),
            fact(parent("marge", "maggie")),
        )

        assert solve_all(
            family,
            (parent_name, children),
            bagofo(child, parent(parent_name, child), children),
        ) == [
            (atom("homer"), logic_list(["bart", "lisa"])),
            (atom("marge"), logic_list(["maggie"])),
        ]

    def test_setofo_removes_duplicates_and_sorts_terms(self) -> None:
        item = var("Item")
        results = var("Results")

        assert solve_all(
            program(),
            results,
            setofo(
                item,
                disj(
                    eq(item, "pear"),
                    eq(item, 2),
                    eq(item, "apple"),
                    eq(item, "pear"),
                ),
                results,
            ),
        ) == [logic_list([2, "apple", "pear"])]
        assert solve_all(program(), results, setofo(item, fail(), results)) == []

    def test_setofo_groups_and_sorts_each_group(self) -> None:
        score = relation("score", 2)
        player = var("Player")
        value = var("Value")
        scores = var("Scores")
        scoreboard = program(
            fact(score("homer", 2)),
            fact(score("homer", 1)),
            fact(score("homer", 2)),
            fact(score("marge", 3)),
        )

        assert solve_all(
            scoreboard,
            (player, scores),
            setofo(value, score(player, value), scores),
        ) == [
            (atom("homer"), logic_list([1, 2])),
            (atom("marge"), logic_list([3])),
        ]

    def test_collectors_compose_with_arithmetic_predicates(self) -> None:
        raw = var("Raw")
        adjusted = var("Adjusted")
        results = var("Results")

        assert solve_all(
            program(),
            results,
            findallo(
                adjusted,
                conj(
                    disj(eq(raw, 2), eq(raw, 5)),
                    iso(adjusted, add(raw, 10)),
                ),
                results,
            ),
        ) == [logic_list([12, 15])]

    def test_collectors_compose_with_relation_search(self) -> None:
        parent = relation("parent", 2)
        child = var("Child")
        results = var("Results")
        family = program(
            fact(parent("homer", "bart")),
            fact(parent("homer", "lisa")),
            fact(parent("marge", "maggie")),
        )

        assert solve_all(
            family,
            results,
            findallo(child, parent("homer", child), results),
        ) == [logic_list(["bart", "lisa"])]

    def test_collectors_preserve_rule_local_freshening(self) -> None:
        item = var("Item")
        output = var("Output")
        results = var("Results")
        item_rel = relation("item", 1)
        duplicate = relation("duplicate", 1)
        all_items = relation("all_items", 1)
        bagged_items = relation("bagged_items", 1)
        unique_items = relation("unique_items", 1)

        prog = program(
            fact(item_rel("tea")),
            fact(item_rel("cake")),
            fact(duplicate("cake")),
            fact(duplicate("tea")),
            fact(duplicate("cake")),
            rule(all_items(results), findallo(item, item_rel(item), results)),
            rule(bagged_items(results), bagofo(item, item_rel(item), results)),
            rule(unique_items(results), setofo(item, duplicate(item), results)),
        )

        assert solve_all(prog, output, all_items(output)) == [
            logic_list(["tea", "cake"]),
        ]
        assert solve_all(prog, output, bagged_items(output)) == [
            logic_list(["tea", "cake"]),
        ]
        assert solve_all(prog, output, unique_items(output)) == [
            logic_list(["cake", "tea"]),
        ]

    def test_collectors_reject_non_goals(self) -> None:
        results = var("Results")

        with _raises(TypeError):
            findallo("x", object(), results)
        with _raises(TypeError):
            bagofo("x", object(), results)
        with _raises(TypeError):
            setofo("x", object(), results)


class TestArithmeticBuiltins:
    """Arithmetic helpers should evaluate expressions without becoming syntax."""

    def test_arithmetic_constructors_return_ordinary_compound_terms(self) -> None:
        assert add(1, 2) == term("+", 1, 2)
        assert sub(4, 2) == term("-", 4, 2)
        assert mul(3, 5) == term("*", 3, 5)
        assert div(7, 2) == term("/", 7, 2)
        assert floordiv(7, 2) == term("//", 7, 2)
        assert mod(7, 2) == term("mod", 7, 2)
        assert neg(4) == term("-", 4)

    def test_iso_evaluates_integer_and_float_expressions(self) -> None:
        result = var("Result")

        assert solve_all(program(), result, iso(result, add(1, mul(2, 3)))) == [
            num(7),
        ]
        assert solve_all(program(), result, iso(result, div(7, 2))) == [num(3.5)]
        assert solve_all(program(), result, iso(result, floordiv(7, 2))) == [num(3)]
        assert solve_all(program(), result, iso(result, mod(7, 2))) == [num(1)]
        assert solve_all(program(), result, iso(result, neg(4))) == [num(-4)]

    def test_iso_uses_current_logic_variable_bindings(self) -> None:
        base = var("Base")
        doubled = var("Doubled")

        assert solve_all(
            program(),
            doubled,
            conj(eq(base, 4), iso(doubled, mul(base, 2))),
        ) == [num(8)]

    def test_iso_fails_when_expression_is_not_instantiated_enough(self) -> None:
        base = var("Base")
        result = var("Result")

        assert solve_all(program(), result, iso(result, add(base, 1))) == []

    def test_iso_fails_for_non_numeric_terms_and_division_by_zero(self) -> None:
        result = var("Result")

        assert solve_all(program(), result, iso(result, add("tea", 1))) == []
        assert solve_all(program(), result, iso(result, term("pow", 2, 3))) == []
        assert solve_all(program(), result, iso(result, div(7, 0))) == []
        assert solve_all(program(), result, iso(result, floordiv(7, 0))) == []
        assert solve_all(program(), result, iso(result, mod(7, 0))) == []

    def test_numeric_comparisons_evaluate_both_sides(self) -> None:
        marker = var("Marker")

        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), numeqo(add(1, 2), 3)),
        ) == [atom("ok")]
        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), numneqo(add(1, 2), 4)),
        ) == [atom("ok")]
        assert solve_all(program(), marker, conj(eq(marker, "ok"), lto(2, 3))) == [
            atom("ok"),
        ]
        assert solve_all(program(), marker, conj(eq(marker, "ok"), leqo(3, 3))) == [
            atom("ok"),
        ]
        assert solve_all(program(), marker, conj(eq(marker, "ok"), gto(4, 3))) == [
            atom("ok"),
        ]
        assert solve_all(program(), marker, conj(eq(marker, "ok"), geqo(4, 4))) == [
            atom("ok"),
        ]

    def test_numeric_comparisons_fail_for_false_or_open_expressions(self) -> None:
        marker = var("Marker")
        open_value = var("Open")

        assert solve_all(program(), marker, conj(eq(marker, "ok"), numeqo(1, 2))) == []
        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), lto(add(open_value, 1), 3)),
        ) == []

    def test_prolog_strict_arithmetic_raises_source_level_errors(self) -> None:
        result = var("Result")
        open_value = var("Open")

        assert solve_all(program(), result, prolog_iso(result, add(1, 2))) == [
            num(3),
        ]
        assert solve_all(program(), result, prolog_numeqo(add(1, 2), 3)) == [
            result,
        ]

        with _raises(PrologInstantiationError) as instantiation:
            solve_all(program(), result, prolog_iso(result, add(open_value, 1)))
        assert instantiation.value.kind == "instantiation_error"

        with _raises(PrologTypeError) as type_error:
            solve_all(program(), result, prolog_iso(result, add("tea", 1)))
        assert type_error.value.kind == "type_error"
        assert type_error.value.expected == "evaluable"

        with _raises(PrologEvaluationError) as evaluation:
            solve_all(program(), result, prolog_iso(result, div(7, 0)))
        assert evaluation.value.kind == "evaluation_error"
        assert evaluation.value.evaluation_error == "zero_divisor"

        with _raises(PrologInstantiationError):
            solve_all(program(), result, prolog_lto(open_value, 3))
        with _raises(PrologTypeError):
            solve_all(program(), result, prolog_lto("tea", 3))

    def test_betweeno_enumerates_inclusive_integer_ranges(self) -> None:
        value = var("Value")

        assert solve_all(program(), value, betweeno(2, 5, value)) == [
            num(2),
            num(3),
            num(4),
            num(5),
        ]

    def test_betweeno_validates_bound_values(self) -> None:
        marker = var("Marker")

        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), betweeno(2, 5, 4)),
        ) == [atom("ok")]
        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), betweeno(2, 5, 8)),
        ) == []

    def test_betweeno_rejects_non_integer_and_descending_ranges(self) -> None:
        value = var("Value")

        assert solve_all(program(), value, betweeno(5, 2, value)) == []
        assert solve_all(program(), value, betweeno(1.5, 3, value)) == []
        assert solve_all(program(), value, betweeno(1, 3, "tea")) == []

    def test_integero_accepts_integer_numbers_only(self) -> None:
        marker = var("Marker")

        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), integero(3)),
        ) == [atom("ok")]
        assert solve_all(program(), marker, conj(eq(marker, "ok"), integero(3.5))) == []
        assert solve_all(program(), marker, conj(eq(marker, "ok"), integero("3"))) == []

    def test_succo_validates_and_generates_successors(self) -> None:
        value = var("Value")
        predecessor = var("Predecessor")

        assert solve_all(program(), value, succo(2, value)) == [num(3)]
        assert solve_all(program(), predecessor, succo(predecessor, 3)) == [num(2)]
        assert solve_all(
            program(),
            value,
            conj(eq(value, "ok"), succo(2, 3)),
        ) == [atom("ok")]

    def test_succo_rejects_negative_non_integer_and_too_open_cases(self) -> None:
        left = var("Left")
        right = var("Right")
        marker = var("Marker")

        assert solve_all(program(), marker, conj(eq(marker, "ok"), succo(-1, 0))) == []
        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), succo(1.5, 2.5)),
        ) == []
        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), succo(left, right)),
        ) == []

    def test_arithmetic_goals_compose_with_relation_search(self) -> None:
        score = relation("score", 2)
        person = var("Person")
        raw_score = var("RawScore")
        adjusted_score = var("AdjustedScore")
        scores = program(
            fact(score("alice", 7)),
            fact(score("bob", 3)),
        )

        assert solve_all(
            scores,
            (person, adjusted_score),
            conj(
                score(person, raw_score),
                geqo(raw_score, 5),
                iso(adjusted_score, add(raw_score, 10)),
            ),
        ) == [(atom("alice"), num(17))]

    def test_arithmetic_goals_compose_with_control_builtins(self) -> None:
        value = var("Value")
        marker = var("Marker")

        assert solve_all(
            program(),
            value,
            onceo(disj(iso(value, add(1, 1)), iso(value, add(2, 2)))),
        ) == [num(2)]
        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), noto(lto(add(2, 2), 3))),
        ) == [atom("ok")]


class TestFiniteDomainBuiltins:
    """Finite-domain constraints should narrow first and label explicitly."""

    def test_fd_ino_and_labelingo_enumerate_domains_in_order(self) -> None:
        value = var("Value")

        assert solve_all(
            program(),
            value,
            conj(fd_ino(value, range(1, 4)), labelingo([value])),
        ) == [num(1), num(2), num(3)]

    def test_fd_domains_can_be_logic_lists_or_inclusive_range_terms(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(
            program(),
            (left, right),
            conj(
                fd_ino(left, logic_list([2, 4])),
                fd_ino(right, term("..", 3, 4)),
                labelingo([left, right]),
            ),
        ) == [(num(2), num(3)), (num(2), num(4)), (num(4), num(3)), (num(4), num(4))]

    def test_fd_constraints_narrow_before_labeling(self) -> None:
        value = var("Value")

        assert solve_all(
            program(),
            value,
            conj(fd_ino(value, range(1, 6)), fd_lto(value, 3), labelingo([value])),
        ) == [num(1), num(2)]

    def test_fd_constraints_are_order_independent(self) -> None:
        value = var("Value")

        assert solve_all(
            program(),
            value,
            conj(fd_lto(value, 3), fd_ino(value, range(1, 6)), labelingo([value])),
        ) == [num(1), num(2)]

    def test_fd_equality_intersects_aliased_domains(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(
            program(),
            (left, right),
            conj(
                fd_ino(left, [1, 2]),
                fd_ino(right, [2, 3]),
                fd_eqo(left, right),
                labelingo([left, right]),
            ),
        ) == [(num(2), num(2))]

    def test_fd_neq_and_comparisons_prune_binary_domains(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(
            program(),
            (left, right),
            conj(
                fd_ino(left, range(1, 4)),
                fd_ino(right, range(1, 4)),
                fd_neqo(left, right),
                fd_leqo(left, right),
                labelingo([left, right]),
            ),
        ) == [(num(1), num(2)), (num(1), num(3)), (num(2), num(3))]

    def test_fd_greater_comparisons_check_concrete_terms(self) -> None:
        marker = var("Marker")

        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), fd_gto(4, 3), fd_geqo(4, 4)),
        ) == [atom("ok")]
        assert solve_all(program(), marker, conj(eq(marker, "ok"), fd_gto(3, 4))) == []

    def test_fd_reify_relationo_enumerates_truth_values(self) -> None:
        left = var("Left")
        right = var("Right")
        truth = var("Truth")

        assert solve_all(
            program(),
            (left, right, truth),
            conj(
                fd_ino(left, range(1, 3)),
                fd_ino(right, range(1, 3)),
                fd_reify_relationo(left, "lt", right, truth),
                labelingo([left, right, truth]),
            ),
        ) == [
            (num(1), num(1), num(0)),
            (num(1), num(2), num(1)),
            (num(2), num(1), num(0)),
            (num(2), num(2), num(0)),
        ]

    def test_fd_reify_relationo_truth_can_force_relation(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(
            program(),
            (left, right),
            conj(
                fd_ino(left, range(1, 4)),
                fd_ino(right, range(1, 4)),
                fd_reify_relationo(left, "lt", right, 1),
                labelingo([left, right]),
            ),
        ) == [(num(1), num(2)), (num(1), num(3)), (num(2), num(3))]

    def test_fd_boolean_connectives_enumerate_truth_tables(self) -> None:
        left = var("Left")
        right = var("Right")
        both = var("Both")
        either = var("Either")
        not_both = var("NotBoth")
        implies = var("Implies")

        assert solve_all(
            program(),
            (left, right, both, either, not_both, implies),
            conj(
                fd_bool_ando(left, right, both),
                fd_bool_oro(left, right, either),
                fd_bool_noto(both, not_both),
                fd_bool_implieso(left, right, implies),
                labelingo([left, right, both, either, not_both, implies]),
            ),
        ) == [
            (num(0), num(0), num(0), num(0), num(1), num(1)),
            (num(0), num(1), num(0), num(1), num(1), num(1)),
            (num(1), num(0), num(0), num(1), num(1), num(0)),
            (num(1), num(1), num(1), num(1), num(0), num(1)),
        ]

    def test_labelingo_accepts_logic_list_of_variables(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(
            program(),
            (left, right),
            conj(
                fd_ino(left, [1]),
                fd_ino(right, [2]),
                labelingo(logic_list([left, right])),
            ),
        ) == [(num(1), num(2))]

    def test_fd_store_rolls_back_across_disjunction_branches(self) -> None:
        value = var("Value")

        assert solve_all(
            program(),
            value,
            disj(
                conj(fd_ino(value, [1]), labelingo([value])),
                labelingo([value]),
            ),
        ) == [num(1)]

    def test_fd_ino_without_labeling_preserves_open_variables(self) -> None:
        value = var("Value")

        assert solve_all(program(), value, fd_ino(value, [1, 2])) == [value]

    def test_fd_domain_validation_is_eager(self) -> None:
        value = var("Value")

        with _raises(TypeError):
            fd_ino(value, [1, 2.5])
        with _raises(ValueError):
            fd_ino(value, range(0, 10_001))

    def test_fd_addo_prunes_addend_domains_before_labeling(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(
            program(),
            (left, right),
            conj(
                fd_ino(left, range(1, 6)),
                fd_ino(right, range(1, 6)),
                fd_addo(left, right, 6),
                fd_lto(left, right),
                labelingo([left, right]),
            ),
        ) == [(num(1), num(5)), (num(2), num(4))]

    def test_fd_arithmetic_constraints_are_order_independent(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(
            program(),
            (left, right),
            conj(
                fd_addo(left, right, 4),
                fd_ino(left, range(1, 5)),
                fd_ino(right, range(1, 5)),
                fd_lto(left, right),
                labelingo([left, right]),
            ),
        ) == [(num(1), num(3))]

    def test_fd_subo_solves_difference_constraints(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(
            program(),
            (left, right),
            conj(
                fd_ino(left, range(1, 6)),
                fd_ino(right, range(1, 6)),
                fd_subo(left, right, 2),
                labelingo([left, right]),
            ),
        ) == [(num(3), num(1)), (num(4), num(2)), (num(5), num(3))]

    def test_fd_mulo_solves_product_constraints(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(
            program(),
            (left, right),
            conj(
                fd_ino(left, range(1, 7)),
                fd_ino(right, range(1, 7)),
                fd_mulo(left, right, 12),
                fd_leqo(left, right),
                labelingo([left, right]),
            ),
        ) == [(num(2), num(6)), (num(3), num(4))]

    def test_fd_sumo_solves_n_ary_sum_constraints(self) -> None:
        left = var("Left")
        middle = var("Middle")
        right = var("Right")
        values = (left, middle, right)

        assert solve_all(
            program(),
            values,
            conj(
                *(fd_ino(value, range(1, 5)) for value in values),
                fd_sumo(values, 6),
                all_differento(values),
                labelingo(values),
            ),
        ) == [
            (num(1), num(2), num(3)),
            (num(1), num(3), num(2)),
            (num(2), num(1), num(3)),
            (num(2), num(3), num(1)),
            (num(3), num(1), num(2)),
            (num(3), num(2), num(1)),
        ]

    def test_fd_sumo_accepts_logic_lists_and_result_variables(self) -> None:
        left = var("Left")
        right = var("Right")
        total = var("Total")

        assert solve_all(
            program(),
            (left, right, total),
            conj(
                fd_ino(left, range(1, 4)),
                fd_ino(right, range(1, 4)),
                fd_ino(total, [4]),
                fd_sumo(logic_list([left, right]), total),
                fd_lto(left, right),
                labelingo([left, right, total]),
            ),
        ) == [(num(1), num(3), num(4))]

    def test_fd_sumo_prunes_result_domain_before_labeling(self) -> None:
        total = var("Total")

        assert solve_all(
            program(),
            total,
            conj(
                fd_ino(total, range(0, 10)),
                fd_sumo([1, 2, 3], total),
                labelingo([total]),
            ),
        ) == [num(6)]

    def test_fd_sumo_handles_empty_sums(self) -> None:
        total = var("Total")
        marker = var("Marker")

        assert solve_all(
            program(),
            total,
            conj(fd_ino(total, range(0, 3)), fd_sumo([], total), labelingo([total])),
        ) == [num(0)]
        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), fd_sumo([], 1)),
        ) == []

    def test_fd_scalar_producto_solves_weighted_sum_constraints(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(
            program(),
            (left, right),
            conj(
                fd_ino(left, range(0, 5)),
                fd_ino(right, range(0, 5)),
                fd_scalar_producto([2, 3], [left, right], 12),
                fd_lto(left, right),
                labelingo([left, right]),
            ),
        ) == [(num(0), num(4))]

    def test_fd_scalar_producto_accepts_logic_lists_and_negative_coefficients(
        self,
    ) -> None:
        left = var("Left")
        right = var("Right")
        total = var("Total")

        assert solve_all(
            program(),
            (left, right, total),
            conj(
                fd_ino(left, range(0, 5)),
                fd_ino(right, range(0, 5)),
                fd_ino(total, range(-5, 6)),
                fd_scalar_producto(
                    logic_list([2, -1]),
                    logic_list([left, right]),
                    total,
                ),
                fd_eqo(total, 3),
                labelingo([left, right, total]),
            ),
        ) == [
            (num(2), num(1), num(3)),
            (num(3), num(3), num(3)),
        ]

    def test_fd_scalar_producto_rejects_length_mismatches(self) -> None:
        value = var("Value")

        assert solve_all(
            program(),
            value,
            conj(
                fd_ino(value, range(0, 5)),
                fd_scalar_producto([2, 3], [value], 4),
                labelingo([value]),
            ),
        ) == []

    def test_fd_sum_relationo_supports_comparison_modes(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(
            program(),
            (left, right),
            conj(
                fd_ino(left, range(1, 5)),
                fd_ino(right, range(1, 5)),
                fd_sum_relationo([left, right], "lt", 5),
                all_differento([left, right]),
                labelingo([left, right]),
            ),
        ) == [
            (num(1), num(2)),
            (num(1), num(3)),
            (num(2), num(1)),
            (num(3), num(1)),
        ]

    def test_fd_scalar_product_relationo_supports_comparison_modes(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(
            program(),
            (left, right),
            conj(
                fd_ino(left, range(0, 4)),
                fd_ino(right, range(0, 4)),
                fd_scalar_product_relationo([2, 3], [left, right], "ge", 7),
                fd_lto(left, right),
                labelingo([left, right]),
            ),
        ) == [
            (num(0), num(3)),
            (num(1), num(2)),
            (num(1), num(3)),
            (num(2), num(3)),
        ]

    def test_fd_elemento_solves_index_and_value_constraints(self) -> None:
        index = var("Index")
        value = var("Value")

        assert solve_all(
            program(),
            (index, value),
            conj(
                fd_ino(index, range(1, 4)),
                fd_ino(value, range(2, 5)),
                fd_elemento(index, [3, 1, 4], value),
                labelingo([index, value]),
            ),
        ) == [(num(1), num(3)), (num(3), num(4))]

    def test_fd_elemento_accepts_logic_lists_and_variable_items(self) -> None:
        index = var("Index")
        left = var("Left")
        right = var("Right")

        assert solve_all(
            program(),
            (index, left, right),
            conj(
                fd_ino(index, range(1, 3)),
                fd_ino(left, range(1, 4)),
                fd_ino(right, range(1, 4)),
                fd_elemento(index, logic_list([left, right]), 3),
                fd_lto(left, right),
                labelingo([index, left, right]),
            ),
        ) == [
            (num(2), num(1), num(3)),
            (num(2), num(2), num(3)),
        ]

    def test_all_differento_prunes_singleton_assignments(self) -> None:
        left = var("Left")
        middle = var("Middle")
        right = var("Right")

        assert solve_all(
            program(),
            (left, middle, right),
            conj(
                fd_ino(left, [1]),
                fd_ino(middle, range(1, 4)),
                fd_ino(right, range(1, 4)),
                all_differento([left, middle, right]),
                labelingo([left, middle, right]),
            ),
        ) == [(num(1), num(2), num(3)), (num(1), num(3), num(2))]

    def test_all_differento_rejects_duplicate_concrete_values(self) -> None:
        marker = var("Marker")

        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), all_differento([1, 1, marker])),
        ) == []

    def test_all_differento_solves_tiny_latin_square(self) -> None:
        top_left = var("TopLeft")
        top_right = var("TopRight")
        bottom_left = var("BottomLeft")
        bottom_right = var("BottomRight")
        cells = (top_left, top_right, bottom_left, bottom_right)

        assert solve_all(
            program(),
            cells,
            conj(
                *(fd_ino(cell, range(1, 3)) for cell in cells),
                all_differento([top_left, top_right]),
                all_differento([bottom_left, bottom_right]),
                all_differento(logic_list([top_left, bottom_left])),
                all_differento(logic_list([top_right, bottom_right])),
                labelingo(cells),
            ),
        ) == [
            (num(1), num(2), num(2), num(1)),
            (num(2), num(1), num(1), num(2)),
        ]

    def test_labelingo_uses_smallest_domain_first_with_stable_ties(self) -> None:
        wide = var("Wide")
        narrow = var("Narrow")

        assert solve_all(
            program(),
            (wide, narrow),
            conj(
                fd_ino(wide, range(1, 4)),
                fd_ino(narrow, [10, 20]),
                labelingo([wide, narrow]),
            ),
        ) == [
            (num(1), num(10)),
            (num(2), num(10)),
            (num(3), num(10)),
            (num(1), num(20)),
            (num(2), num(20)),
            (num(3), num(20)),
        ]

    def test_labeling_optionso_supports_leftmost_and_down(self) -> None:
        wide = var("Wide")
        narrow = var("Narrow")

        assert solve_all(
            program(),
            (wide, narrow),
            conj(
                fd_ino(wide, [1]),
                fd_ino(narrow, [10, 20]),
                labeling_optionso(["leftmost", "down"], [wide, narrow]),
            ),
        ) == [(num(1), num(20)), (num(1), num(10))]

    def test_labeling_optionso_supports_logic_list_options(self) -> None:
        value = var("Value")

        assert solve_all(
            program(),
            value,
            conj(
                fd_ino(value, range(1, 4)),
                labeling_optionso(logic_list(["down"]), logic_list([value])),
            ),
        ) == [num(3), num(2), num(1)]

    def test_fd_constraints_solve_australia_map_coloring(self) -> None:
        wa = var("WA")
        nt = var("NT")
        sa = var("SA")
        q = var("Q")
        nsw = var("NSW")
        v = var("V")
        t = var("T")
        regions = (wa, nt, sa, q, nsw, v, t)
        borders = (
            (wa, nt),
            (wa, sa),
            (nt, sa),
            (nt, q),
            (sa, q),
            (sa, nsw),
            (sa, v),
            (q, nsw),
            (nsw, v),
        )

        assert solve_n(
            program(),
            1,
            regions,
            conj(
                *(fd_ino(region, range(1, 4)) for region in regions),
                fd_ino(wa, [1]),
                *(fd_neqo(left, right) for left, right in borders),
                labelingo(regions),
            ),
        ) == [(num(1), num(2), num(3), num(1), num(2), num(1), num(1))]

    def test_fd_constraints_solve_four_by_four_latin_square(self) -> None:
        cells = tuple(var(f"Cell{index}") for index in range(16))
        rows = tuple(cells[index : index + 4] for index in range(0, 16, 4))
        columns = tuple(tuple(row[index] for row in rows) for index in range(4))
        givens = {
            cells[0]: 1,
            cells[1]: 2,
            cells[2]: 3,
            cells[3]: 4,
            cells[4]: 2,
            cells[8]: 3,
            cells[12]: 4,
        }

        answers = solve_n(
            program(),
            1,
            cells,
            conj(
                *(fd_ino(cell, range(1, 5)) for cell in cells),
                *(fd_ino(cell, [value]) for cell, value in givens.items()),
                *(all_differento(row) for row in rows),
                *(all_differento(column) for column in columns),
                labelingo(cells),
            ),
        )

        assert len(answers) == 1
        square = tuple(
            answers[0][index : index + 4]
            for index in range(0, len(answers[0]), 4)
        )
        latin_values = {num(1), num(2), num(3), num(4)}
        assert square[0] == (num(1), num(2), num(3), num(4))
        assert tuple(row[0] for row in square) == (num(1), num(2), num(3), num(4))
        assert all(set(row) == latin_values for row in square)
        assert all(
            {row[index] for row in square} == latin_values
            for index in range(4)
        )

    def test_fd_constraints_solve_simple_task_schedule(self) -> None:
        design = var("Design")
        build = var("Build")
        test = var("Test")
        design_done = var("DesignDone")
        build_done = var("BuildDone")
        starts = (design, build, test)
        all_times = (*starts, design_done, build_done)

        assert solve_n(
            program(),
            1,
            starts,
            conj(
                *(fd_ino(time, range(0, 7)) for time in all_times),
                fd_ino(test, range(0, 5)),
                fd_sumo([design, 1], design_done),
                fd_leqo(design_done, build),
                fd_sumo([build, 2], build_done),
                fd_leqo(build_done, test),
                labelingo(starts),
            ),
        ) == [(num(0), num(1), num(3))]

    def test_fd_sumo_models_resource_allocation(self) -> None:
        design_hours = var("DesignHours")
        build_hours = var("BuildHours")
        test_hours = var("TestHours")
        hours = (design_hours, build_hours, test_hours)

        assert solve_n(
            program(),
            3,
            hours,
            conj(
                fd_ino(design_hours, range(1, 4)),
                fd_ino(build_hours, range(2, 5)),
                fd_ino(test_hours, range(1, 3)),
                fd_sumo(hours, 7),
                fd_geqo(build_hours, design_hours),
                labelingo(hours),
            ),
        ) == [
            (num(2), num(4), num(1)),
            (num(3), num(3), num(1)),
            (num(1), num(4), num(2)),
        ]


class TestControlBuiltins:
    """Control helpers should compose with ordinary engine goals."""

    def test_callo_runs_a_supplied_goal(self) -> None:
        item = var("Item")

        assert solve_all(program(), item, callo(eq(item, "tea"))) == [atom("tea")]

    def test_onceo_keeps_only_the_first_solution(self) -> None:
        item = var("Item")

        answers = solve_all(
            program(),
            item,
            onceo(disj(eq(item, "first"), eq(item, "second"))),
        )

        assert answers == [atom("first")]

    def test_falseo_is_failure_alias(self) -> None:
        assert solve_all(program(), var("Item"), falseo()) == []

    def test_ignoreo_keeps_first_solution_or_succeeds_unchanged(self) -> None:
        item = var("Item")
        marker = var("Marker")

        assert solve_all(
            program(),
            item,
            ignoreo(disj(eq(item, "first"), eq(item, "second"))),
        ) == [atom("first")]
        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "kept"), ignoreo(falseo())),
        ) == [atom("kept")]

    def test_repeato_restarts_the_rest_of_the_search(self) -> None:
        item = var("Item")

        assert solve_n(
            program(),
            5,
            item,
            conj(repeato(), disj(eq(item, "tea"), eq(item, "cake"))),
        ) == [
            atom("tea"),
            atom("cake"),
            atom("tea"),
            atom("cake"),
            atom("tea"),
        ]

    def test_cuto_commits_surrounding_search(self) -> None:
        item = var("Item")

        assert solve_all(
            program(),
            item,
            conj(disj(eq(item, "first"), eq(item, "second")), cuto()),
        ) == [atom("first")]

    def test_cuto_is_not_onceo(self) -> None:
        outer = var("Outer")
        inner = var("Inner")

        assert solve_all(
            program(),
            (outer, inner),
            conj(
                disj(eq(outer, "left"), eq(outer, "right")),
                onceo(disj(eq(inner, "one"), eq(inner, "two"))),
            ),
        ) == [(atom("left"), atom("one")), (atom("right"), atom("one"))]
        assert solve_all(
            program(),
            outer,
            conj(disj(eq(outer, "left"), eq(outer, "right")), cuto()),
        ) == [atom("left")]

    def test_repeato_composes_with_cut_to_stop_search(self) -> None:
        item = var("Item")

        assert solve_n(
            program(),
            5,
            item,
            conj(repeato(), disj(eq(item, "tea"), eq(item, "cake")), cuto()),
        ) == [atom("tea")]

    def test_throwo_unwinds_to_matching_catcho(self) -> None:
        result = var("Result")

        assert solve_all(
            program(),
            result,
            catcho(throwo("boom"), "boom", eq(result, "caught")),
        ) == [atom("caught")]

    def test_catcho_preserves_throw_state_for_recovery(self) -> None:
        ball = var("Ball")
        flavor = var("Flavor")

        assert solve_all(
            program(),
            (ball, flavor),
            catcho(
                conj(eq(ball, term("failure", "tea")), throwo(ball)),
                term("failure", flavor),
                eq(flavor, "tea"),
            ),
        ) == [(term("failure", "tea"), atom("tea"))]

    def test_catcho_rethrows_non_matching_exceptions(self) -> None:
        marker = var("Marker")

        with _raises(PrologThrown) as thrown:
            solve_all(
                program(),
                marker,
                catcho(throwo("boom"), "other", eq(marker, "caught")),
            )

        assert thrown.value.term == atom("boom")

    def test_catcho_leaves_normal_goal_solutions_unchanged(self) -> None:
        result = var("Result")

        assert solve_all(
            program(),
            result,
            catcho(eq(result, "normal"), "boom", eq(result, "caught")),
        ) == [atom("normal")]

    def test_catcho_can_recover_from_runtime_errors(self) -> None:
        marker = var("Marker")
        context = var("Context")
        result = var("Result")
        open_value = var("Open")

        assert solve_all(
            program(),
            marker,
            catcho(
                prolog_iso(result, add(open_value, 1)),
                term("error", atom("instantiation_error"), context),
                eq(marker, "caught"),
            ),
        ) == [atom("caught")]

    def test_call_cleanupo_runs_cleanup_after_success(self) -> None:
        cleaned = relation("cleaned", 1)
        marker = var("Marker")

        assert solve_all(
            program(),
            marker,
            conj(
                dynamico("cleaned", 1),
                call_cleanupo(eq("ok", "ok"), assertzo(cleaned("done"))),
                cleaned(marker),
            ),
        ) == [atom("done")]

    def test_call_cleanupo_runs_cleanup_before_rethrowing(self) -> None:
        cleaned = relation("cleaned", 1)
        marker = var("Marker")

        assert solve_all(
            program(),
            marker,
            conj(
                dynamico("cleaned", 1),
                catcho(
                    call_cleanupo(
                        throwo("boom"),
                        assertzo(cleaned("after_throw")),
                    ),
                    "boom",
                    cleaned(marker),
                ),
            ),
        ) == [atom("after_throw")]

    def test_setup_call_cleanupo_runs_setup_goal_and_cleanup(self) -> None:
        resource = relation("resource", 1)
        cleaned = relation("cleaned", 1)
        marker = var("Marker")

        assert solve_all(
            program(),
            marker,
            conj(
                dynamico("resource", 1),
                dynamico("cleaned", 1),
                setup_call_cleanupo(
                    assertzo(resource("open")),
                    resource(marker),
                    assertzo(cleaned(marker)),
                ),
                cleaned(marker),
            ),
        ) == [atom("open")]

    def test_noto_succeeds_when_goal_fails_and_fails_when_goal_succeeds(self) -> None:
        marker = var("Marker")

        assert solve_all(program(), marker, noto(fail())) == [marker]
        assert solve_all(program(), marker, noto(eq("same", "same"))) == []

    def test_noto_respects_the_current_binding_state(self) -> None:
        item = var("Item")

        assert solve_all(
            program(),
            item,
            conj(eq(item, "tea"), noto(eq(item, "cake"))),
        ) == [atom("tea")]
        assert solve_all(
            program(),
            item,
            conj(eq(item, "tea"), noto(eq(item, "tea"))),
        ) == []

    def test_control_builtins_reject_non_goals(self) -> None:
        with _raises(TypeError):
            callo(object())
        with _raises(TypeError):
            onceo(object())
        with _raises(TypeError):
            noto(object())


class TestCallableTermBuiltins:
    """Callable term helpers should execute Prolog-shaped goal data."""

    def test_calltermo_executes_reified_relation_and_control_terms(self) -> None:
        parent = relation("parent", 2)
        child = var("Child")
        family = program(
            fact(parent("homer", "bart")),
            fact(parent("homer", "lisa")),
        )

        assert solve_all(
            family,
            child,
            calltermo(term("parent", "homer", child)),
        ) == [atom("bart"), atom("lisa")]
        assert solve_all(
            family,
            child,
            calltermo(
                term(
                    ",",
                    term("parent", "homer", child),
                    term("\\=", child, "lisa"),
                ),
            ),
        ) == [atom("bart")]

    def test_calltermo_executes_clauseo_body_round_trips(self) -> None:
        parent = relation("parent", 2)
        child = relation("child", 2)
        x = var("X")
        y = var("Y")
        body = var("Body")
        family = program(
            fact(parent("homer", "bart")),
            rule(child(x, y), parent(y, x)),
        )

        assert solve_all(
            family,
            body,
            conj(clauseo(child("bart", "homer"), body), calltermo(body)),
        ) == [term("parent", "homer", "bart")]

    def test_calltermo_appends_arguments_to_callable_terms(self) -> None:
        parent = relation("parent", 2)
        child = var("Child")
        family = program(
            fact(parent("homer", "bart")),
            fact(parent("homer", "lisa")),
        )

        assert solve_all(
            family,
            child,
            calltermo("parent", "homer", child),
        ) == [atom("bart"), atom("lisa")]
        assert solve_all(
            family,
            child,
            calltermo(term("parent", "homer"), child),
        ) == [atom("bart"), atom("lisa")]

    def test_calltermo_fails_for_open_or_non_callable_terms(self) -> None:
        goal = var("Goal")
        marker = var("Marker")

        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), calltermo(goal)),
        ) == []
        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), calltermo(string("nope"))),
        ) == []


class TestHigherOrderListBuiltins:
    """Higher-order list helpers should compose with callable terms."""

    def test_maplisto_applies_unary_and_binary_closures(self) -> None:
        small = relation("small", 1)
        increment = relation("increment", 2)
        join4 = relation("join4", 4)
        result = var("Result")
        combined = var("Combined")
        a = var("A")
        b = var("B")
        c = var("C")
        d = var("D")
        prog = program(
            fact(small(1)),
            fact(small(2)),
            fact(increment(1, 2)),
            fact(increment(2, 3)),
            fact(increment(3, 4)),
            rule(join4(a, b, c, d), eq(d, term("joined", a, b, c))),
        )

        assert solve_all(
            prog,
            (result, combined),
            conj(
                maplisto("small", logic_list([1, 2])),
                maplisto("increment", logic_list([1, 2, 3]), result),
                maplisto(
                    "join4",
                    logic_list(["a", "b"]),
                    logic_list(["x", "y"]),
                    logic_list([1, 2]),
                    combined,
                ),
            ),
        ) == [
            (
                logic_list([2, 3, 4]),
                logic_list([term("joined", "a", "x", 1), term("joined", "b", "y", 2)]),
            ),
        ]

    def test_partition_include_and_exclude_use_unary_closures(self) -> None:
        small = relation("small", 1)
        included = var("Included")
        excluded = var("Excluded")
        included_again = var("IncludedAgain")
        excluded_again = var("ExcludedAgain")
        prog = program(fact(small(1)), fact(small(2)))

        assert solve_all(
            prog,
            (included, excluded, included_again, excluded_again),
            conj(
                partitiono("small", logic_list([1, 3, 2]), included, excluded),
                includeo("small", logic_list([1, 3, 2]), included_again),
                excludeo("small", logic_list([1, 3, 2]), excluded_again),
            ),
        ) == [
            (
                logic_list([1, 2]),
                logic_list([3]),
                logic_list([1, 2]),
                logic_list([3]),
            ),
        ]

    def test_foldlo_accumulates_with_a_ternary_closure(self) -> None:
        push = relation("push", 3)
        pair_push = relation("pair_push", 4)
        item = var("Item")
        left = var("Left")
        right = var("Right")
        accumulator = var("Accumulator")
        next_accumulator = var("NextAccumulator")
        result = var("Result")
        pair_result = var("PairResult")
        prog = program(
            rule(
                push(item, accumulator, next_accumulator),
                eq(next_accumulator, term(".", item, accumulator)),
            ),
            rule(
                pair_push(left, right, accumulator, next_accumulator),
                eq(next_accumulator, term(".", term("pair", left, right), accumulator)),
            ),
        )

        assert solve_all(
            prog,
            (result, pair_result),
            conj(
                foldlo("push", logic_list(["a", "b", "c"]), logic_list([]), result),
                foldlo(
                    "pair_push",
                    logic_list(["a", "b"]),
                    logic_list(["x", "y"]),
                    logic_list([]),
                    pair_result,
                ),
            ),
        ) == [
            (
                logic_list(["c", "b", "a"]),
                logic_list([term("pair", "b", "y"), term("pair", "a", "x")]),
            ),
        ]

    def test_convlisto_maps_successful_binary_closure_results(self) -> None:
        convert = relation("convert", 2)
        result = var("Result")
        prog = program(
            fact(convert(1, "one")),
            fact(convert(3, "three")),
        )

        assert solve_all(
            prog,
            result,
            convlisto("convert", logic_list([1, 2, 3]), result),
        ) == [logic_list(["one", "three"])]

    def test_scanlo_collects_intermediate_accumulators(self) -> None:
        push = relation("push", 3)
        pair_push = relation("pair_push", 4)
        item = var("Item")
        left = var("Left")
        right = var("Right")
        accumulator = var("Accumulator")
        next_accumulator = var("NextAccumulator")
        result = var("Result")
        pair_result = var("PairResult")
        prog = program(
            rule(
                push(item, accumulator, next_accumulator),
                eq(next_accumulator, term(".", item, accumulator)),
            ),
            rule(
                pair_push(left, right, accumulator, next_accumulator),
                eq(next_accumulator, term(".", term("pair", left, right), accumulator)),
            ),
        )

        assert solve_all(
            prog,
            (result, pair_result),
            conj(
                scanlo("push", logic_list(["a", "b", "c"]), logic_list([]), result),
                scanlo(
                    "pair_push",
                    logic_list(["a", "b"]),
                    logic_list(["x", "y"]),
                    logic_list([]),
                    pair_result,
                ),
            ),
        ) == [
            (
                logic_list([
                    logic_list(["a"]),
                    logic_list(["b", "a"]),
                    logic_list(["c", "b", "a"]),
                ]),
                logic_list([
                    logic_list([term("pair", "a", "x")]),
                    logic_list([term("pair", "b", "y"), term("pair", "a", "x")]),
                ]),
            ),
        ]


class TestTermMetaprogrammingBuiltins:
    """Term metaprogramming should expose Prolog-style term-as-data tools."""

    def test_univo_decomposes_compounds_in_functor_first_order(self) -> None:
        parts = var("Parts")

        assert solve_all(
            program(),
            parts,
            univo(term("box", "tea", "cake"), parts),
        ) == [logic_list(["box", "tea", "cake"])]

    def test_univo_decomposes_atomic_terms_to_singleton_lists(self) -> None:
        parts = var("Parts")

        assert solve_all(program(), parts, univo("tea", parts)) == [
            logic_list(["tea"]),
        ]
        assert solve_all(program(), parts, univo(3, parts)) == [logic_list([3])]
        assert solve_all(program(), parts, univo(string("tea"), parts)) == [
            logic_list([string("tea")]),
        ]

    def test_univo_constructs_compounds_and_atomic_terms(self) -> None:
        value = var("Value")

        assert solve_all(
            program(),
            value,
            univo(value, logic_list(["box", "tea", "cake"])),
        ) == [term("box", "tea", "cake")]
        assert solve_all(program(), value, univo(value, logic_list([3]))) == [num(3)]

    def test_univo_fails_for_invalid_construction_parts(self) -> None:
        value = var("Value")

        assert solve_all(program(), value, univo(value, logic_list([]))) == []
        assert solve_all(program(), value, univo(value, logic_list([1, "tea"]))) == []
        assert solve_all(program(), value, univo(value, term(".", "box", "open"))) == []

    def test_functoro_inspects_compound_and_atomic_terms(self) -> None:
        name = var("Name")
        arity = var("Arity")

        assert solve_all(
            program(),
            (name, arity),
            functoro(term("box", "tea", "cake"), name, arity),
        ) == [(atom("box"), num(2))]
        assert solve_all(program(), (name, arity), functoro("tea", name, arity)) == [
            (atom("tea"), num(0)),
        ]
        assert solve_all(program(), (name, arity), functoro(3, name, arity)) == [
            (num(3), num(0)),
        ]

    def test_functoro_constructs_atoms_and_compounds(self) -> None:
        value = var("Value")

        assert solve_all(program(), value, functoro(value, "tea", 0)) == [atom("tea")]

        constructed = solve_all(program(), value, functoro(value, "box", 2))
        assert len(constructed) == 1
        [box] = constructed
        assert isinstance(box, Compound)
        assert box.functor == atom("box").symbol
        assert len(box.args) == 2
        assert all(isinstance(argument, LogicVar) for argument in box.args)
        assert box.args[0] != box.args[1]

    def test_functoro_fails_for_invalid_construction_inputs(self) -> None:
        value = var("Value")
        name = var("Name")

        assert solve_all(program(), value, functoro(value, name, 1)) == []
        assert solve_all(program(), value, functoro(value, "box", -1)) == []
        assert solve_all(program(), value, functoro(value, "box", 1.5)) == []
        assert solve_all(program(), value, functoro(value, 3, 1)) == []

    def test_compound_name_argumentso_inspects_and_constructs_compounds(self) -> None:
        name = var("Name")
        arguments = var("Arguments")
        constructed = var("Constructed")

        assert solve_all(
            program(),
            (name, arguments),
            compound_name_argumentso(term("box", "tea", "cake"), name, arguments),
        ) == [(atom("box"), logic_list(["tea", "cake"]))]
        assert solve_all(
            program(),
            constructed,
            compound_name_argumentso(constructed, "box", logic_list(["tea", "cake"])),
        ) == [term("box", "tea", "cake")]

    def test_compound_name_argumentso_rejects_non_compound_shapes(self) -> None:
        value = var("Value")
        name = var("Name")

        assert (
            solve_all(
                program(),
                name,
                compound_name_argumentso("tea", name, logic_list([])),
            )
            == []
        )
        assert (
            solve_all(
                program(),
                value,
                compound_name_argumentso(value, "box", logic_list([])),
            )
            == []
        )
        assert (
            solve_all(program(), value, compound_name_argumentso(value, "box", 3))
            == []
        )
        assert (
            solve_all(
                program(),
                value,
                compound_name_argumentso(value, 3, logic_list(["tea"])),
            )
            == []
        )

    def test_compound_name_arityo_inspects_and_constructs_compounds(self) -> None:
        name = var("Name")
        arity = var("Arity")
        constructed = var("Constructed")

        assert solve_all(
            program(),
            (name, arity),
            compound_name_arityo(term("box", "tea", "cake"), name, arity),
        ) == [(atom("box"), num(2))]

        answers = solve_all(
            program(),
            constructed,
            compound_name_arityo(constructed, "pair", 2),
        )
        assert len(answers) == 1
        [pair] = answers
        assert isinstance(pair, Compound)
        assert pair.functor == atom("pair").symbol
        assert len(pair.args) == 2
        assert all(isinstance(argument, LogicVar) for argument in pair.args)
        assert pair.args[0] != pair.args[1]

    def test_compound_name_arityo_rejects_atomic_and_invalid_construction(self) -> None:
        value = var("Value")
        name = var("Name")

        assert solve_all(program(), name, compound_name_arityo("tea", name, 0)) == []
        assert solve_all(program(), value, compound_name_arityo(value, "box", 0)) == []
        assert solve_all(program(), value, compound_name_arityo(value, "box", -1)) == []
        assert (
            solve_all(program(), value, compound_name_arityo(value, "box", 1.5))
            == []
        )
        assert solve_all(program(), value, compound_name_arityo(value, 3, 1)) == []

    def test_copytermo_copies_ground_terms_and_refreshes_variables(self) -> None:
        copy = var("Copy")
        original = var("Original")

        assert solve_all(program(), copy, copytermo(term("box", "tea"), copy)) == [
            term("box", "tea"),
        ]

        [copied] = solve_all(
            program(),
            copy,
            copytermo(term("pair", original, original), copy),
        )
        assert isinstance(copied, Compound)
        assert copied.functor == atom("pair").symbol
        assert copied.args[0] == copied.args[1]
        assert copied.args[0] != original

    def test_copytermo_respects_existing_bindings_before_copying(self) -> None:
        source = var("Source")
        inner = var("Inner")
        copy = var("Copy")

        assert solve_all(
            program(),
            copy,
            conj(
                eq(source, term("box", inner)),
                eq(inner, "tea"),
                copytermo(source, copy),
            ),
        ) == [term("box", "tea")]

    def test_term_variableso_collects_reified_unique_variables_in_order(self) -> None:
        source = var("Source")
        first = var("First")
        second = var("Second")
        variables = var("Variables")

        answers = solve_all(
            program(),
            variables,
            conj(
                eq(source, term("pair", first, term("box", second, first))),
                term_variableso(source, variables),
            ),
        )

        assert answers == [logic_list([first, second])]

    def test_term_variableso_ignores_ground_bindings(self) -> None:
        first = var("First")
        second = var("Second")
        variables = var("Variables")

        answers = solve_all(
            program(),
            variables,
            conj(
                eq(first, "tea"),
                term_variableso(term("pair", first, second), variables),
            ),
        )

        assert answers == [logic_list([second])]
        assert solve_all(
            program(),
            variables,
            term_variableso(term("box", 1), variables),
        ) == [logic_list([])]

    def test_numbervarso_numbers_open_variables_in_first_occurrence_order(self) -> None:
        first = var("First")
        second = var("Second")
        source = var("Source")
        end = var("End")

        answers = solve_all(
            program(),
            (source, end),
            conj(
                eq(source, term("pair", first, term("box", second, first))),
                numbervarso(source, 3, end),
            ),
        )

        assert answers == [
            (
                term(
                    "pair",
                    term("$VAR", 3),
                    term("box", term("$VAR", 4), term("$VAR", 3)),
                ),
                num(5),
            ),
        ]

    def test_numbervarso_skips_ground_terms_and_rejects_bad_indices(self) -> None:
        end = var("End")

        assert solve_all(program(), end, numbervarso(term("box", "tea"), 2, end)) == [
            num(2),
        ]
        assert (
            solve_all(program(), end, numbervarso(term("box", var("X")), -1, end))
            == []
        )
        assert (
            solve_all(program(), end, numbervarso(term("box", var("X")), 1.5, end))
            == []
        )

    def test_acyclic_and_cyclic_term_predicates_classify_finite_terms(self) -> None:
        value = var("Value")
        result = var("Result")

        assert solve_all(program(), result, acyclic_termo(term("box", value))) == [
            result,
        ]
        assert solve_all(
            program(),
            result,
            conj(eq(value, "tea"), acyclic_termo(term("pair", value, value))),
        ) == [result]
        assert solve_all(program(), result, cyclic_termo(term("box", value))) == []

    def test_unify_with_occurs_checko_rejects_self_referential_terms(self) -> None:
        value = var("Value")
        marker = var("Marker")

        assert solve_all(
            program(),
            value,
            unify_with_occurs_checko(value, term("box", "tea")),
        ) == [term("box", "tea")]
        assert (
            solve_all(
                program(),
                marker,
                unify_with_occurs_checko(value, term("box", value)),
            )
            == []
        )

    def test_unifiableo_reports_bindings_without_applying_them(self) -> None:
        left = var("Left")
        right = var("Right")
        unifier = var("Unifier")

        answers = solve_all(
            program(),
            (left, right, unifier),
            unifiableo(term("pair", left, left), term("pair", "tea", right), unifier),
        )

        assert answers == [
            (
                left,
                right,
                logic_list([
                    term("=", left, atom("tea")),
                    term("=", right, atom("tea")),
                ]),
            ),
        ]

    def test_unifiableo_fails_when_terms_cannot_unify(self) -> None:
        unifier = var("Unifier")

        assert (
            solve_all(
                program(),
                unifier,
                unifiableo(term("box", "tea"), term("box", "cake"), unifier),
            )
            == []
        )

    def test_term_hasho_hashes_variants_alike_but_preserves_variable_shape(
        self,
    ) -> None:
        first_hash = var("FirstHash")
        second_hash = var("SecondHash")
        third_hash = var("ThirdHash")
        x = var("X")
        y = var("Y")
        a = var("A")
        b = var("B")

        answers = solve_all(
            program(),
            (first_hash, second_hash, third_hash),
            conj(
                term_hasho(term("pair", x, x), first_hash),
                term_hasho(term("pair", y, y), second_hash),
                term_hasho(term("pair", a, b), third_hash),
            ),
        )

        assert len(answers) == 1
        first, second, third = answers[0]
        assert first == second
        assert first != third
        assert isinstance(first, Number)
        assert 0 <= first.value < 2_147_483_647

    def test_term_hasho_validates_existing_hash_values(self) -> None:
        hash_target = var("Hash")
        hash_value = solve_all(
            program(),
            hash_target,
            term_hasho(term("box", "tea"), hash_target),
        )[0]
        assert isinstance(hash_value, Number)

        result = var("Result")
        assert solve_all(
            program(),
            result,
            conj(
                term_hasho(term("box", "tea"), hash_value),
                eq(result, "ok"),
            ),
        ) == [atom("ok")]
        assert solve_all(
            program(),
            var("Result"),
            term_hasho(term("box", "tea"), hash_value.value + 1),
        ) == []

    def test_term_hash_boundedo_honors_depth_and_range(self) -> None:
        shallow_left = var("ShallowLeft")
        shallow_right = var("ShallowRight")
        deep_left = var("DeepLeft")
        deep_right = var("DeepRight")

        answers = solve_all(
            program(),
            (shallow_left, shallow_right, deep_left, deep_right),
            conj(
                term_hash_boundedo(term("box", "tea"), 1, 1_000_000, shallow_left),
                term_hash_boundedo(term("box", "cake"), 1, 1_000_000, shallow_right),
                term_hash_boundedo(term("box", "tea"), 2, 1_000_000, deep_left),
                term_hash_boundedo(term("box", "cake"), 2, 1_000_000, deep_right),
            ),
        )

        assert len(answers) == 1
        shallow_tea, shallow_cake, deep_tea, deep_cake = answers[0]
        assert shallow_tea == shallow_cake
        assert deep_tea != deep_cake
        assert isinstance(deep_tea, Number)
        assert 0 <= deep_tea.value < 1_000_000

    def test_term_hash_boundedo_rejects_invalid_bounds(self) -> None:
        hash_value = var("Hash")

        assert solve_all(
            program(),
            hash_value,
            term_hash_boundedo(term("box", "tea"), -1, 10, hash_value),
        ) == []
        assert solve_all(
            program(),
            hash_value,
            term_hash_boundedo(term("box", "tea"), 1, 0, hash_value),
        ) == []
        assert solve_all(
            program(),
            hash_value,
            term_hash_boundedo(term("box", "tea"), 1.5, 10, hash_value),
        ) == []

    def test_same_termo_checks_strict_identity_without_unifying(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(program(), left, same_termo(left, left)) == [left]
        assert solve_all(program(), (left, right), same_termo(left, right)) == []
        assert solve_all(
            program(),
            (left, right),
            conj(eq(left, right), same_termo(left, right)),
        ) == [(right, right)]

    def test_not_same_termo_checks_strict_non_identity_without_unifying(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(program(), (left, right), not_same_termo(left, right)) == [
            (left, right),
        ]
        assert solve_all(program(), left, not_same_termo(left, left)) == []
        assert (
            solve_all(
                program(),
                (left, right),
                conj(eq(left, right), not_same_termo(left, right)),
            )
            == []
        )
        assert (
            solve_all(
                program(),
                left,
                not_same_termo(term("box", "tea"), term("box", "tea")),
            )
            == []
        )
        assert solve_all(
            program(),
            left,
            not_same_termo(term("box", "tea"), term("box", "cake")),
        ) == [left]

    def test_variant_termo_accepts_alpha_equivalent_terms(self) -> None:
        left = var("Left")
        right = var("Right")
        other = var("Other")
        marker = var("Marker")

        assert solve_all(
            program(),
            marker,
            conj(
                eq(marker, "ok"),
                variant_termo(
                    term("pair", left, term("box", left)),
                    term("pair", right, term("box", right)),
                ),
            ),
        ) == [atom("ok")]
        assert solve_all(
            program(),
            marker,
            variant_termo(term("pair", left, left), term("pair", right, other)),
        ) == []

    def test_not_variant_termo_detects_non_variants_without_binding(self) -> None:
        left = var("Left")
        right = var("Right")
        other = var("Other")

        assert solve_all(
            program(),
            (left, right),
            not_variant_termo(term("pair", left, left), term("pair", right, other)),
        ) == [(left, right)]
        assert solve_all(
            program(),
            left,
            not_variant_termo(term("box", left), term("box", right)),
        ) == []

    def test_subsumes_termo_checks_instance_relationship_without_binding(self) -> None:
        general = var("General")
        specific = var("Specific")
        marker = var("Marker")

        assert solve_all(
            program(),
            marker,
            conj(
                eq(marker, "ok"),
                subsumes_termo(term("box", general), term("box", "tea")),
            ),
        ) == [atom("ok")]
        assert solve_all(
            program(),
            marker,
            subsumes_termo(term("box", "tea"), term("box", specific)),
        ) == []
        assert solve_all(
            program(),
            marker,
            subsumes_termo(
                term("pair", general, general),
                term("pair", "tea", "cake"),
            ),
        ) == []

    def test_difo_delays_disequality_until_later_bindings(self) -> None:
        left = var("Left")
        right = var("Right")

        assert solve_all(program(), left, difo(left, "tea")) == [left]
        assert (
            solve_all(program(), left, conj(difo(left, "tea"), eq(left, "tea")))
            == []
        )
        assert solve_all(
            program(),
            left,
            conj(difo(left, "tea"), eq(left, "cake")),
        ) == [atom("cake")]
        assert solve_all(
            program(),
            (left, right),
            conj(difo(left, right), eq(left, "tea"), eq(right, "cake")),
        ) == [(atom("tea"), atom("cake"))]

    def test_text_conversion_builtins_relate_atoms_strings_and_lists(self) -> None:
        value = var("Value")
        pieces = var("Pieces")

        assert solve_all(program(), pieces, atom_charso("tea", pieces)) == [
            logic_list(["t", "e", "a"]),
        ]
        assert solve_all(program(), value, atom_charso(value, logic_list(["t"]))) == [
            atom("t"),
        ]
        assert solve_all(program(), pieces, atom_codeso("tea", pieces)) == [
            logic_list([116, 101, 97]),
        ]
        assert solve_all(
            program(),
            value,
            atom_codeso(value, logic_list([116, 101, 97])),
        ) == [atom("tea")]
        assert solve_all(program(), pieces, string_charso(string("hi"), pieces)) == [
            logic_list(["h", "i"]),
        ]
        assert solve_all(program(), value, string_codeso(value, logic_list([104]))) == [
            string("h"),
        ]

    def test_number_conversion_builtins_parse_and_render_finite_modes(self) -> None:
        value = var("Value")
        pieces = var("Pieces")

        assert solve_all(program(), pieces, number_charso(42, pieces)) == [
            logic_list(["4", "2"]),
        ]
        assert solve_all(
            program(),
            value,
            number_charso(value, logic_list(["-", "7"])),
        ) == [num(-7)]
        assert solve_all(program(), pieces, number_codeso(3.5, pieces)) == [
            logic_list([51, 46, 53]),
        ]
        assert solve_all(
            program(),
            value,
            number_codeso(value, logic_list([51, 46, 50, 53])),
        ) == [num(3.25)]
        assert (
            solve_all(program(), value, number_charso(value, logic_list(["x"])))
            == []
        )

    def test_char_codeo_relates_one_character_atoms_to_codes(self) -> None:
        char = var("Char")
        code = var("Code")

        assert solve_all(program(), code, char_codeo("A", code)) == [num(65)]
        assert solve_all(program(), char, char_codeo(char, 90)) == [atom("Z")]
        assert solve_all(program(), code, char_codeo("tea", code)) == []
        assert solve_all(program(), char, char_codeo(char, -1)) == []

    def test_atom_composition_builtins_use_finite_concat_modes(self) -> None:
        left = var("Left")
        right = var("Right")
        combined = var("Combined")

        assert solve_all(program(), combined, atom_concato("tea", "cup", combined)) == [
            atom("teacup"),
        ]
        assert solve_all(program(), right, atom_concato("tea", right, "teacup")) == [
            atom("cup"),
        ]
        assert solve_all(program(), left, atom_concato(left, "cup", "teacup")) == [
            atom("tea"),
        ]
        assert solve_all(
            program(),
            (left, right),
            atom_concato(left, right, "ab"),
        ) == [
            (atom("a"), atom("b")),
        ]

    def test_atomic_list_concat_builtins_join_and_split_atoms(self) -> None:
        value = var("Value")
        parts = var("Parts")

        assert solve_all(
            program(),
            value,
            atomic_list_concato(logic_list(["tea", "cup"]), value),
        ) == [atom("teacup")]
        assert solve_all(
            program(),
            value,
            atomic_list_concato_with_separator(
                logic_list(["tea", 2, string("go")]),
                "-",
                value,
            ),
        ) == [atom("tea-2-go")]
        assert solve_all(
            program(),
            parts,
            atomic_list_concato_with_separator(parts, "-", "tea-cup-pot"),
        ) == [logic_list(["tea", "cup", "pot"])]
        assert solve_all(program(), parts, atomic_list_concato(parts, "tea")) == []

    def test_number_stringo_relates_numbers_to_string_terms(self) -> None:
        value = var("Value")
        text = var("Text")

        assert solve_all(program(), text, number_stringo(42, text)) == [string("42")]
        assert solve_all(program(), value, number_stringo(value, string("3.5"))) == [
            num(3.5),
        ]
        assert solve_all(program(), value, number_stringo(value, string("nope"))) == []

    def test_atom_numbero_relates_atoms_to_numbers(self) -> None:
        value = var("Value")
        text = var("Text")

        assert solve_all(program(), text, atom_numbero(text, 42)) == [atom("42")]
        assert solve_all(program(), value, atom_numbero("-3.5", value)) == [
            num(-3.5),
        ]
        assert solve_all(program(), value, atom_numbero("nope", value)) == []
        assert solve_all(program(), value, atom_numbero(string("3"), value)) == []

    def test_text_inspection_builtins_measure_atoms_and_strings(self) -> None:
        value = var("Value")

        assert solve_all(program(), value, atom_lengtho("teacup", value)) == [num(6)]
        assert solve_all(program(), value, string_lengtho(string("hi"), value)) == [
            num(2),
        ]
        assert solve_all(program(), value, atom_lengtho(value, 3)) == []

    def test_sub_atomo_enumerates_and_filters_finite_atom_slices(self) -> None:
        before = var("Before")
        length = var("Length")
        after = var("After")
        sub_atom = var("SubAtom")

        assert solve_all(
            program(),
            (before, length, after),
            sub_atomo("teacup", before, length, after, "cup"),
        ) == [(num(3), num(3), num(0))]
        assert solve_all(
            program(),
            sub_atom,
            sub_atomo("abc", 1, 1, 1, sub_atom),
        ) == [atom("b")]
        assert solve_all(
            program(),
            sub_atom,
            sub_atomo("abc", before, length, after, sub_atom),
        ) == [
            atom("a"),
            atom("ab"),
            atom("abc"),
            atom("b"),
            atom("bc"),
            atom("c"),
        ]

    def test_sub_stringo_enumerates_and_constructs_finite_string_slices(self) -> None:
        before = var("Before")
        length = var("Length")
        after = var("After")
        sub_text = var("SubText")
        text = var("Text")

        assert solve_all(
            program(),
            (before, length, after),
            sub_stringo(string("logic"), before, length, after, string("gi")),
        ) == [(num(2), num(2), num(1))]
        assert solve_all(
            program(),
            text,
            sub_stringo(text, 0, length, 0, string("logic")),
        ) == [string("logic")]
        assert (
            solve_all(program(), text, sub_stringo(text, 1, length, 0, sub_text))
            == []
        )

    def test_atomico_and_callableo_classify_reified_terms(self) -> None:
        value = var("Value")

        assert solve_all(program(), value, conj(eq(value, "tea"), atomico(value))) == [
            atom("tea"),
        ]
        assert solve_all(program(), value, conj(eq(value, 3), atomico(value))) == [
            num(3),
        ]
        assert solve_all(
            program(),
            value,
            conj(eq(value, term("box", "tea")), atomico(value)),
        ) == []
        assert solve_all(
            program(),
            value,
            conj(eq(value, term("box", "tea")), callableo(value)),
        ) == [term("box", "tea")]
        assert solve_all(
            program(),
            value,
            conj(eq(value, string("tea")), callableo(value)),
        ) == []

    def test_standard_term_order_predicates_compare_without_binding(self) -> None:
        order = var("Order")
        open_var = var("Open")
        marker = var("Marker")

        assert solve_all(program(), order, compare_termo(order, open_var, 7)) == [
            atom("<"),
        ]
        assert solve_all(
            program(),
            order,
            compare_termo(order, term("pair", "a"), term("pair", "a")),
        ) == [atom("=")]
        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), termo_lto(open_var, 7)),
        ) == [atom("ok")]
        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), termo_gto(term("box", "tea"), "z")),
        ) == [atom("ok")]

    def test_standard_term_order_respects_compound_arity_before_functor(self) -> None:
        marker = var("Marker")

        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), termo_lto(term("z"), term("a", "value"))),
        ) == [atom("ok")]
        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), termo_leqo(term("same"), term("same"))),
        ) == [atom("ok")]
        assert solve_all(
            program(),
            marker,
            conj(eq(marker, "ok"), termo_geqo("atom", 42)),
        ) == [atom("ok")]


class TestClauseIntrospectionBuiltins:
    """Program clauses should be queryable as Prolog-style data."""

    def test_clauseo_enumerates_facts_in_source_order(self) -> None:
        parent = relation("parent", 2)
        head = var("Head")
        body = var("Body")
        family = program(
            fact(parent("homer", "bart")),
            fact(parent("homer", "lisa")),
        )

        assert solve_all(family, (head, body), clauseo(head, body)) == [
            (term("parent", "homer", "bart"), atom("true")),
            (term("parent", "homer", "lisa"), atom("true")),
        ]

    def test_clauseo_returns_instantiated_rule_body_after_head_matching(self) -> None:
        parent = relation("parent", 2)
        child = relation("child", 2)
        x = var("X")
        y = var("Y")
        body = var("Body")
        family = program(rule(child(x, y), parent(y, x)))

        assert solve_all(family, body, clauseo(child("bart", "homer"), body)) == [
            term("parent", "homer", "bart"),
        ]

    def test_clauseo_filters_by_head_pattern(self) -> None:
        parent = relation("parent", 2)
        child = var("Child")
        family = program(
            fact(parent("homer", "bart")),
            fact(parent("homer", "lisa")),
            fact(parent("marge", "maggie")),
        )

        assert solve_all(
            family,
            child,
            clauseo(term("parent", "homer", child), atom("true")),
        ) == [atom("bart"), atom("lisa")]

    def test_clauseo_filters_by_body_pattern(self) -> None:
        parent = relation("parent", 2)
        child = relation("child", 2)
        x = var("X")
        y = var("Y")
        marker = var("Marker")
        family = program(rule(child(x, y), parent(y, x)))

        assert solve_all(
            family,
            marker,
            conj(
                eq(marker, "ok"),
                clauseo(child("bart", "homer"), term("parent", "homer", "bart")),
            ),
        ) == [atom("ok")]
        assert solve_all(
            family,
            marker,
            conj(
                eq(marker, "ok"),
                clauseo(child("bart", "homer"), term("parent", "marge", "bart")),
            ),
        ) == []

    def test_clauseo_standardizes_returned_variables_apart(self) -> None:
        parent = relation("parent", 2)
        child = relation("child", 2)
        source_x = var("X")
        source_y = var("Y")
        head = var("Head")
        body = var("Body")
        family = program(rule(child(source_x, source_y), parent(source_y, source_x)))

        [(observed_head, observed_body)] = solve_all(
            family,
            (head, body),
            clauseo(head, body),
        )

        assert isinstance(observed_head, Compound)
        assert isinstance(observed_body, Compound)
        observed_x, observed_y = observed_head.args
        assert isinstance(observed_x, LogicVar)
        assert isinstance(observed_y, LogicVar)
        assert observed_x != source_x
        assert observed_y != source_y
        assert observed_body.args == (observed_y, observed_x)

    def test_clauseo_skips_host_only_bodies(self) -> None:
        predicate = relation("p", 1)
        body = var("Body")
        facts_and_rules = program(
            rule(predicate("x"), fresh(1, lambda inner: eq(inner, "x"))),
            fact(predicate("y")),
        )

        assert solve_all(facts_and_rules, body, clauseo(predicate("x"), body)) == []
        assert solve_all(facts_and_rules, body, clauseo(predicate("y"), body)) == [
            atom("true"),
        ]


class TestPredicateMetadataBuiltins:
    """Predicate metadata should expose source and builtin predicates."""

    def test_current_prolog_flago_enumerates_read_only_runtime_flags(self) -> None:
        flag = var("Flag")
        value = var("Value")

        flags = solve_all(program(), (flag, value), current_prolog_flago(flag, value))

        assert (atom("bounded"), atom("false")) in flags
        assert (atom("double_quotes"), atom("string")) in flags
        assert (atom("unknown"), atom("fail")) in flags

    def test_current_prolog_flago_reads_known_flags(self) -> None:
        value = var("Value")

        assert solve_all(
            program(),
            value,
            current_prolog_flago("integer_rounding_function", value),
        ) == [atom("floor")]
        assert solve_all(
            program(),
            value,
            current_prolog_flago("missing_flag", value),
        ) == []

    def test_set_prolog_flago_updates_current_branch_flags(self) -> None:
        value = var("Value")

        assert solve_all(
            program(),
            value,
            conj(
                set_prolog_flago("unknown", "error"),
                current_prolog_flago("unknown", value),
            ),
        ) == [atom("error")]

    def test_set_prolog_flago_rolls_back_across_branches(self) -> None:
        value = var("Value")

        assert solve_all(
            program(),
            value,
            disj(
                conj(
                    set_prolog_flago("double_quotes", "atom"),
                    current_prolog_flago("double_quotes", value),
                ),
                current_prolog_flago("double_quotes", value),
            ),
        ) == [atom("atom"), atom("string")]

    def test_set_prolog_flago_rejects_read_only_or_invalid_flags(self) -> None:
        marker = var("Marker")

        assert solve_all(
            program(),
            marker,
            conj(set_prolog_flago("bounded", "true"), eq(marker, "changed")),
        ) == []
        assert solve_all(
            program(),
            marker,
            conj(set_prolog_flago("unknown", "silent"), eq(marker, "changed")),
        ) == []

    def test_set_prolog_flago_requires_instantiated_inputs(self) -> None:
        name = var("Name")
        value = var("Value")

        with _raises(PrologInstantiationError):
            solve_all(program(), value, set_prolog_flago(name, "fail"))
        with _raises(PrologInstantiationError):
            solve_all(program(), value, set_prolog_flago("unknown", value))

    def test_current_predicateo_enumerates_source_predicates(self) -> None:
        parent = relation("parent", 2)
        child = relation("child", 2)
        arity = var("Arity")
        family = program(
            fact(parent("homer", "bart")),
            fact(parent("homer", "lisa")),
            rule(child("bart", "homer"), parent("homer", "bart")),
        )

        assert solve_all(family, arity, current_predicateo("parent", arity)) == [
            num(2),
        ]
        assert solve_all(family, arity, current_predicateo("child", arity)) == [
            num(2),
        ]

    def test_current_predicateo_enumerates_builtin_predicates(self) -> None:
        arity = var("Arity")

        assert solve_all(program(), arity, current_predicateo("calltermo", arity)) == [
            num(1),
            num(2),
            num(3),
            num(4),
            num(5),
            num(6),
            num(7),
            num(8),
        ]

    def test_current_atomo_enumerates_source_dynamic_and_builtin_atoms(self) -> None:
        parent = relation("parent", 2)
        memo = relation("memo", 1)
        name = var("Name")
        family = program(
            fact(parent("homer", "bart")),
            rule(parent("marge", "lisa"), eq("family", "family")),
        )

        source_atoms = set(solve_all(family, name, current_atomo(name)))
        dynamic_atoms = set(
            solve_all(
                program(),
                name,
                conj(
                    dynamico("memo", 1),
                    assertzo(memo("cached")),
                    current_atomo(name),
                ),
            ),
        )

        assert atom("parent") in source_atoms
        assert atom("homer") in source_atoms
        assert atom("bart") in source_atoms
        assert atom("family") in source_atoms
        assert atom("current_atomo") in source_atoms
        assert atom("double_quotes") in source_atoms
        assert atom("cached") in dynamic_atoms

    def test_current_functoro_enumerates_source_dynamic_and_builtin_functors(
        self,
    ) -> None:
        parent = relation("parent", 2)
        memo = relation("memo", 1)
        arity = var("Arity")
        family = program(
            fact(parent("homer", term("child", "bart"))),
            rule(
                parent("marge", "lisa"),
                eq(term("marker", "ok"), term("marker", "ok")),
            ),
        )

        assert solve_all(family, arity, current_functoro("parent", arity)) == [
            num(2),
        ]
        assert solve_all(family, arity, current_functoro("child", arity)) == [
            num(1),
        ]
        assert solve_all(family, arity, current_functoro("bart", arity)) == [
            num(0),
        ]
        assert solve_all(program(), arity, current_functoro("calltermo", arity)) == [
            num(1),
            num(2),
            num(3),
            num(4),
            num(5),
            num(6),
            num(7),
            num(8),
        ]
        assert solve_all(
            program(),
            arity,
            conj(
                dynamico("memo", 1),
                assertzo(memo(term("cached", "value"))),
                current_functoro("cached", arity),
            ),
        ) == [num(1)]

    def test_predicate_propertyo_reports_source_properties(self) -> None:
        parent = relation("parent", 2)
        prop = var("Property")
        family = program(
            fact(parent("homer", "bart")),
            fact(parent("homer", "lisa")),
        )

        properties = set(
            solve_all(family, prop, predicate_propertyo("parent", 2, prop)),
        )

        assert atom("defined") in properties
        assert atom("static") in properties
        assert atom("built_in") not in properties
        assert term("number_of_clauses", 2) in properties

    def test_predicate_propertyo_reports_builtin_properties(self) -> None:
        prop = var("Property")

        properties = set(
            solve_all(program(), prop, predicate_propertyo("calltermo", 3, prop)),
        )

        assert atom("defined") in properties
        assert atom("built_in") in properties
        assert atom("static") not in properties
        assert term("number_of_clauses", 0) in properties


class TestDynamicRuntimeDatabaseBuiltins:
    """Runtime database builtins should be scoped to active proof branches."""

    def test_asserta_and_assertz_update_answer_order_in_branch(self) -> None:
        item = relation("item", 1)
        value = var("Value")

        assert solve_all(
            program(),
            value,
            conj(
                dynamico("item", 1),
                assertzo(item("last")),
                assertao(item("first")),
                item(value),
            ),
        ) == [atom("first"), atom("last")]

    def test_dynamic_database_rolls_back_across_disjunction_branches(self) -> None:
        seen = relation("seen", 1)
        value = var("Value")

        assert solve_all(
            program(),
            value,
            disj(
                conj(dynamico("seen", 1), assertzo(seen("left")), seen(value)),
                seen(value),
            ),
        ) == [atom("left")]

    def test_retracto_binds_pattern_and_removes_first_match(self) -> None:
        todo = relation("todo", 1)
        removed = var("Removed")
        remaining = var("Remaining")

        assert solve_all(
            program(),
            (removed, remaining),
            conj(
                dynamico("todo", 1),
                assertzo(todo("tea")),
                assertzo(todo("cake")),
                retracto(todo(removed)),
                todo(remaining),
            ),
        ) == [(atom("tea"), atom("cake"))]

    def test_retractallo_removes_all_matching_dynamic_heads(self) -> None:
        parent = relation("parent", 2)
        parent_name = var("Parent")
        child_name = var("Child")
        any_child = var("AnyChild")

        assert solve_all(
            program(),
            (parent_name, child_name),
            conj(
                dynamico("parent", 2),
                assertzo(parent("homer", "bart")),
                assertzo(parent("homer", "lisa")),
                assertzo(parent("marge", "bart")),
                retractallo(parent("homer", any_child)),
                parent(parent_name, child_name),
            ),
        ) == [(atom("marge"), atom("bart"))]

    def test_abolisho_removes_dynamic_predicate_for_later_goals(self) -> None:
        scratch = relation("scratch", 1)
        value = var("Value")

        assert solve_all(
            program(),
            value,
            conj(
                dynamico("scratch", 1),
                assertzo(scratch("temp")),
                abolisho("scratch", 1),
                scratch(value),
            ),
        ) == []

    def test_static_source_predicates_cannot_be_modified_by_runtime_builtins(
        self,
    ) -> None:
        parent = relation("parent", 2)
        child = var("Child")
        family = program(fact(parent("homer", "bart")))

        assert solve_all(
            family,
            child,
            conj(assertzo(parent("homer", "lisa")), parent("homer", child)),
        ) == []
        assert solve_all(
            family,
            child,
            conj(dynamico("parent", 2), parent("homer", child)),
        ) == []

    def test_program_dynamic_source_clauses_can_be_retracted(self) -> None:
        parent = relation("parent", 2)
        removed = var("Removed")
        remaining = var("Remaining")
        family = program(
            fact(parent("homer", "bart")),
            fact(parent("homer", "lisa")),
            dynamic_relations=(parent,),
        )

        assert solve_all(
            family,
            (removed, remaining),
            conj(retracto(parent("homer", removed)), parent("homer", remaining)),
        ) == [(atom("bart"), atom("lisa"))]

    def test_dynamic_predicates_are_visible_to_metadata_and_clauseo(self) -> None:
        memo = relation("memo", 1)
        prop = var("Property")
        body = var("Body")

        properties = solve_all(
            program(),
            prop,
            conj(
                dynamico("memo", 1),
                assertzo(memo("cached")),
                predicate_propertyo("memo", 1, prop),
            ),
        )

        assert atom("defined") in properties
        assert atom("dynamic") in properties
        assert atom("static") not in properties
        assert term("number_of_clauses", 1) in properties
        assert solve_all(
            program(),
            body,
            conj(
                dynamico("memo", 1),
                assertzo(memo("cached")),
                clauseo(memo("cached"), body),
            ),
        ) == [atom("true")]


class TestTermStateBuiltins:
    """Term predicates should observe the current substitution."""

    def test_groundo_distinguishes_ground_terms_from_open_terms(self) -> None:
        item = var("Item")
        open_item = var("Open")

        assert solve_all(
            program(),
            item,
            conj(eq(item, term("box", "tea")), groundo(item)),
        ) == [term("box", "tea")]
        assert solve_all(program(), open_item, groundo(term("box", open_item))) == []

    def test_varo_and_nonvaro_observe_bindings(self) -> None:
        item = var("Item")

        assert solve_all(program(), item, varo(item)) == [item]
        assert solve_all(program(), item, conj(eq(item, "tea"), varo(item))) == []
        assert solve_all(program(), item, conj(eq(item, "tea"), nonvaro(item))) == [
            atom("tea"),
        ]

    def test_type_checks_observe_reified_values(self) -> None:
        item = var("Item")

        assert solve_all(program(), item, conj(eq(item, "tea"), atomo(item))) == [
            atom("tea"),
        ]
        assert solve_all(program(), item, conj(eq(item, 3), numbero(item))) == [num(3)]
        assert solve_all(
            program(),
            item,
            conj(eq(item, string("tea")), stringo(item)),
        ) == [string("tea")]
        assert solve_all(
            program(),
            item,
            conj(eq(item, term("box", "tea")), compoundo(item)),
        ) == [term("box", "tea")]

        assert solve_all(program(), item, atomo(item)) == []
        assert solve_all(program(), item, numbero(atom("tea"))) == []

    def test_functoro_extracts_compound_functor_and_arity(self) -> None:
        name = var("Name")
        arity = var("Arity")

        assert solve_all(
            program(),
            (name, arity),
            functoro(term("box", "tea", "cake"), name, arity),
        ) == [(atom("box"), num(2))]

    def test_functoro_fails_for_unbound_terms_without_construction_inputs(
        self,
    ) -> None:
        target = var("Target")
        name = var("Name")
        arity = var("Arity")

        assert solve_all(program(), (name, arity), functoro(target, name, arity)) == []

    def test_argo_extracts_one_based_compound_arguments(self) -> None:
        value = var("Value")

        assert solve_all(
            program(),
            value,
            argo(2, term("box", "tea", "cake"), value),
        ) == [atom("cake")]

    def test_argo_fails_for_invalid_indexes_or_non_compounds(self) -> None:
        value = var("Value")

        assert solve_all(program(), value, argo(0, term("box", "tea"), value)) == []
        assert solve_all(program(), value, argo(2, term("box", "tea"), value)) == []
        assert solve_all(program(), value, argo(1, "tea", value)) == []

    def test_builtins_compose_with_relation_search(self) -> None:
        parent = relation("parent", 2)
        child = var("Child")
        family = program(fact(parent("homer", "bart")))

        assert solve_all(
            family,
            child,
            conj(parent("homer", child), groundo(child), noto(eq(child, "lisa"))),
        ) == [atom("bart")]

    def test_builtins_compose_with_structural_terms(self) -> None:
        value = var("Value")

        assert solve_n(
            program(),
            1,
            value,
            conj(
                eq(value, logic_list(["tea"])),
                compoundo(value),
                groundo(value),
            ),
        ) == [logic_list(["tea"])]


@dataclass
class _ExcInfo:
    value: Any = None


@contextmanager
def _raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[_ExcInfo]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    info = _ExcInfo()
    try:
        yield info
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        info.value = exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


@dataclass(frozen=True)
class _CapturedOutput:
    out: str
    err: str


class _CaptureFixture:
    """Minimal replacement for ``pytest.CaptureFixture[str]``."""

    def __init__(self, out_buf: io.StringIO, err_buf: io.StringIO) -> None:
        self._out = out_buf
        self._err = err_buf

    def readouterr(self) -> _CapturedOutput:
        """Return captured stdout/stderr since the previous read and reset."""
        out = self._out.getvalue()
        err = self._err.getvalue()
        self._out.seek(0)
        self._out.truncate(0)
        self._err.seek(0)
        self._err.truncate(0)
        return _CapturedOutput(out=out, err=err)


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test method to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all logic-builtins tests into one deterministic Suite."""
    suite = Suite()
    for attr_name, obj in list(globals().items()):
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == __name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):
                    params = tuple(inspect.signature(member).parameters)

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                        param_names: tuple[str, ...] = params,
                    ) -> None:
                        inst = cls()
                        method = getattr(inst, method_name)
                        if "tmp_path" in param_names:
                            with tempfile.TemporaryDirectory() as tmpdir:
                                method(Path(tmpdir))
                        elif "capsys" in param_names:
                            out_buf = io.StringIO()
                            err_buf = io.StringIO()
                            cap = _CaptureFixture(out_buf, err_buf)
                            with redirect_stdout(out_buf), redirect_stderr(err_buf):
                                method(cap)
                        else:
                            method()

                    suite.add(f"{obj.__name__}.{name}", _wrap(_call))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
