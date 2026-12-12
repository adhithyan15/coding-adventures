from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from _harness import register_module_tests  # noqa: E402
from cil_bytecode_builder import CILBytecodeBuilder  # noqa: E402
from clr_bytecode_disassembler import disassemble_clr_method  # noqa: E402
from clr_pe_file import decode_clr_pe_file  # noqa: E402
from coding_adventures_test_bootstrap import Suite, expect, run_main  # noqa: E402
from compiler_ir import (  # noqa: E402
    IrDataDecl,
    IrImmediate,
    IrInstruction,
    IrLabel,
    IrOp,
    IrProgram,
    IrRegister,
)
from ir_to_cil_bytecode import (  # noqa: E402
    CILBackendConfig,
    CILHelper,
    CILMethodArtifact,
    CILProgramArtifact,
    CILTypeArtifact,
    SequentialCILTokenProvider,
    lower_ir_to_cil_bytecode,
)

from cli_assembly_writer import (  # noqa: E402
    CLIAssemblyConfig,
    CLIAssemblyWriterError,
    write_cli_assembly,
)


def test_write_tiny_entry_method_decodes_as_clr_pe() -> None:
    builder = CILBytecodeBuilder()
    builder.emit_ldc_i4(7).emit_ret()
    artifact = _artifact(
        CILMethodArtifact(
            "Main",
            builder.assemble(),
            max_stack=8,
            local_types=(),
            return_type="int32",
        )
    )

    assembly_artifact = write_cli_assembly(
        artifact,
        CLIAssemblyConfig(
            assembly_name="TinyDemo",
            module_name="TinyDemo.dll",
            type_name="DemoProgram",
        ),
    )
    assembly = decode_clr_pe_file(assembly_artifact.assembly_bytes)
    entry = assembly.get_entry_point_method()

    assert assembly.metadata_version == "v4.0.30319"
    assert assembly.entry_point_token == 0x06000001
    assert entry.name == "Main"
    assert entry.declaring_type == "DemoProgram"
    assert entry.signature.return_type == "int32"
    assert entry.header.format == "tiny"
    assert entry.il_bytes == bytes([0x1D, 0x2A])
    assert assembly_artifact.method_tokens == {"Main": 0x06000001}


def test_write_ir_lowered_fat_method_with_locals_and_internal_call() -> None:
    program = IrProgram(entry_label="_start")
    program.add_instruction(IrInstruction(IrOp.LABEL, [IrLabel("_start")]))
    program.add_instruction(IrInstruction(IrOp.CALL, [IrLabel("callee")]))
    program.add_instruction(IrInstruction(IrOp.RET))
    program.add_instruction(IrInstruction(IrOp.LABEL, [IrLabel("callee")]))
    program.add_instruction(
        IrInstruction(IrOp.LOAD_IMM, [IrRegister(1), IrImmediate(42)])
    )
    program.add_instruction(IrInstruction(IrOp.RET))
    cil = lower_ir_to_cil_bytecode(program, CILBackendConfig(syscall_arg_reg=1))

    assembly = decode_clr_pe_file(write_cli_assembly(cil).assembly_bytes)
    entry = assembly.get_entry_point_method()
    callee = assembly.resolve_method_definition(0x06000002)
    body = disassemble_clr_method(assembly, entry)

    # CLR01: TypeDef row 0 is the ECMA-335 ``<Module>`` pseudo-type
    # (no methods); the user TypeDef is now at row 1 and owns every
    # MethodDef.
    assert assembly.type_definitions[0].full_name == "<Module>"
    assert assembly.type_definitions[0].method_tokens == ()
    assert assembly.type_definitions[1].method_tokens == (0x06000001, 0x06000002)
    assert entry.header.format == "fat"
    assert entry.local_count == 2
    assert callee.name == "callee"
    assert [instruction.opcode for instruction in body.instructions] == [
        "call",
        "stloc.1",
        "ldloc.1",
        "ret",
    ]
    assert body.instructions[0].operand.name == "callee"


def test_write_ir_lowered_helper_member_refs() -> None:
    program = IrProgram(entry_label="_start")
    program.add_data(IrDataDecl("tape", 16, 0))
    program.add_instruction(IrInstruction(IrOp.LABEL, [IrLabel("_start")]))
    program.add_instruction(
        IrInstruction(IrOp.LOAD_ADDR, [IrRegister(0), IrLabel("tape")])
    )
    program.add_instruction(
        IrInstruction(
            IrOp.LOAD_BYTE,
            [IrRegister(1), IrRegister(0), IrRegister(1)],
        )
    )
    program.add_instruction(IrInstruction(IrOp.RET))
    cil = lower_ir_to_cil_bytecode(program, CILBackendConfig(syscall_arg_reg=1))
    assembly_artifact = write_cli_assembly(
        cil,
        CLIAssemblyConfig(helper_type_name="Generated.Runtime"),
    )
    assembly = decode_clr_pe_file(assembly_artifact.assembly_bytes)
    helper = assembly.resolve_member_reference(0x0A000001)

    assert assembly_artifact.helper_tokens[CILHelper.MEM_LOAD_BYTE] == 0x0A000001
    assert helper.declaring_type == "Generated.Runtime"
    assert helper.name == "__ca_mem_load_byte"
    assert helper.signature.parameter_types == ("int32",)
    assert helper.signature.return_type == "int32"


def test_signature_supports_string_array_parameter() -> None:
    method = CILMethodArtifact(
        "Main",
        bytes([0x2A]),
        max_stack=8,
        local_types=(),
        return_type="void",
        parameter_types=("string[]",),
    )
    assembly = decode_clr_pe_file(write_cli_assembly(_artifact(method)).assembly_bytes)

    assert assembly.get_entry_point_method().signature.parameter_types == ("string[]",)


def test_validation_errors_are_deterministic() -> None:
    expect(
        lambda: write_cli_assembly(
            CILProgramArtifact(
                entry_label="Main",
                methods=(),
                data_offsets={},
                data_size=0,
                helper_specs=(),
                token_provider=SequentialCILTokenProvider(()),
            )
        )
    ).to_raise(CLIAssemblyWriterError, "program must contain")

    method = CILMethodArtifact("Main", bytes([0x2A]), 8, ())
    expect(lambda: write_cli_assembly(_artifact(method, method))).to_raise(
        CLIAssemblyWriterError, "method names must be unique"
    )

    expect(
        lambda: write_cli_assembly(_artifact(method), CLIAssemblyConfig(type_name=""))
    ).to_raise(CLIAssemblyWriterError, "type_name must not be empty")

    bad_type = CILMethodArtifact("Main", bytes([0x2A]), 8, (), return_type="nativeint")
    expect(lambda: write_cli_assembly(_artifact(bad_type))).to_raise(
        CLIAssemblyWriterError, "Unsupported CLI signature"
    )


def _artifact(*methods: CILMethodArtifact) -> CILProgramArtifact:
    return CILProgramArtifact(
        entry_label=methods[0].name,
        methods=methods,
        data_offsets={},
        data_size=0,
        helper_specs=(),
        token_provider=SequentialCILTokenProvider(
            tuple(method.name for method in methods)
        ),
    )


# ──────────────────────────────────────────────────────────────────────────
# CLR02 Phase 2b — multi-TypeDef metadata structural tests
# ──────────────────────────────────────────────────────────────────────────


def _main_42() -> CILMethodArtifact:
    """Trivial ``Main`` returning 42 — used as the entry point for
    multi-TypeDef tests that focus on the extra-type plumbing."""
    return CILMethodArtifact(
        "Main",
        bytes([0x1F, 42, 0x2A]),  # ldc.i4.s 42; ret
        max_stack=8,
        local_types=(),
    )


def _program_with(extra_types: tuple[CILTypeArtifact, ...]) -> CILProgramArtifact:
    main = _main_42()
    return CILProgramArtifact(
        entry_label="Main",
        methods=(main,),
        data_offsets={},
        data_size=0,
        helper_specs=(),
        token_provider=SequentialCILTokenProvider(("Main",)),
        extra_types=extra_types,
    )


def test_extra_interface_appears_in_typedef_table() -> None:
    """An ``is_interface=True`` extra type lands as a third TypeDef
    row in the assembly metadata.

    Method-less interface keeps the test independent of the
    ``clr-pe-file`` decoder's handling of abstract-method RVA=0 —
    the structural check we want here is that the TypeDef row
    itself is emitted.  Real ``dotnet`` exercise of an abstract
    interface lives in ``test_real_dotnet.py``.
    """
    iclosure = CILTypeArtifact(
        name="IClosure",
        namespace="CodingAdventures",
        is_interface=True,
        extends=None,
    )
    asm = decode_clr_pe_file(
        write_cli_assembly(_program_with((iclosure,))).assembly_bytes
    )
    typedef_names = [t.full_name for t in asm.type_definitions]
    assert "CodingAdventures.IClosure" in typedef_names


def test_extra_class_method_appears_in_method_definitions() -> None:
    """A concrete extra type's methods land in the MethodDef stream
    after the main type's methods, in declaration order."""
    placeholder = CILBytecodeBuilder()
    placeholder.emit_ldc_i4(0).emit_ret()
    closure = CILTypeArtifact(
        name="Closure_X",
        namespace="CodingAdventures",
        extends="System.Object",
        methods=(
            CILMethodArtifact(
                name="MarkerMethod",
                body=placeholder.assemble(),
                max_stack=8,
                local_types=(),
            ),
        ),
    )
    asm = decode_clr_pe_file(
        write_cli_assembly(_program_with((closure,))).assembly_bytes
    )
    method_names = [m.name for m in asm.method_definitions]
    assert "Main" in method_names
    assert "MarkerMethod" in method_names


def test_implements_unresolved_interface_rejected() -> None:
    closure = CILTypeArtifact(
        name="Closure_X",
        namespace="CodingAdventures",
        implements=("CodingAdventures.NotDeclared",),
    )
    expect(lambda: write_cli_assembly(_program_with((closure,)))).to_raise(
        CLIAssemblyWriterError, "not declared in this assembly"
    )


def test_extends_unresolved_class_rejected() -> None:
    weird = CILTypeArtifact(
        name="Weird",
        namespace="CodingAdventures",
        extends="Some.External.Base",
    )
    expect(lambda: write_cli_assembly(_program_with((weird,)))).to_raise(
        CLIAssemblyWriterError, "unsupported ``extends``"
    )


def register_tests(suite: Suite) -> None:
    """Register all writer tests into ``suite``."""
    register_module_tests(suite, "writer", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
