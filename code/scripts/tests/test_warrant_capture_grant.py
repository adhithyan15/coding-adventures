"""Isolated literal controls for committed VER04v section 7.

The frozen oracle was reviewed before this source was authored (240 cases).
These tests make no host calls. Malformed frozen values are prepared only on
fresh self-owned instances, then stay stable for the call. They do not model
ordinary constructor behavior or qualify a byte-capture provider.
"""

import unittest

import warrant_negctl as negctl


# These subclass fixtures never replace a shared class or imported symbol.
class _GrantProbeInt(int):
    pass


class _GrantProbeFloat(float):
    pass


class _GrantProbeStr(str):
    pass


class _GrantProbeTuple(tuple):
    pass


class _GrantProbeRequest(negctl.CaptureRequest):
    pass


class _GrantProbeGrant(negctl._CaptureGrant):
    pass


_REQUEST_FIELDS = [
    "role",
    "argv",
    "cwd",
    "env",
    "stdout_resource_id",
    "stderr_resource_id",
    "max_stdout_bytes",
    "max_stderr_bytes",
    "max_total_bytes",
    "timeout_seconds",
]
_GRANT_FIELDS = [
    "request",
    "executable_sha256",
    "source_sha256",
    "tool_sha256",
    "input_sha256",
    "profile_sha256",
    "delegated_root_sha256",
    "ownership_policy",
    "reap_policy",
    "output_directory",
    "output_count",
    "max_output_file_bytes",
    "max_output_total_bytes",
    "cleanup_grace_seconds",
]


def _request_fields():
    return {
        "role": negctl.CaptureRole.ORACLE_VERIFY_V2,
        "argv": ('/fixture/bin/subject',),
        "cwd": '/fixture/work',
        "env": (('A', 'x'),),
        "stdout_resource_id": 'out',
        "stderr_resource_id": 'err',
        "max_stdout_bytes": 1024,
        "max_stderr_bytes": 1024,
        "max_total_bytes": 1024,
        "timeout_seconds": 5,
    }


def _new_request():
    return negctl.CaptureRequest(**_request_fields())


def _grant_fields(request):
    return {
        "request": request,
        "executable_sha256": '0' * 64,
        "source_sha256": '1' * 64,
        "tool_sha256": '2' * 64,
        "input_sha256": '3' * 64,
        "profile_sha256": '4' * 64,
        "delegated_root_sha256": '5' * 64,
        "ownership_policy": 'guardian-owned-child',
        "reap_policy": 'root-and-adopted-reap',
        "output_directory": '/fixture/output',
        "output_count": 2,
        "max_output_file_bytes": 100,
        "max_output_total_bytes": 100,
        "cleanup_grace_seconds": 5,
    }


def _new_grant():
    return negctl._CaptureGrant(**_grant_fields(_new_request()))


def _values():
    # Explicit finite factories, not eval/exec of oracle source descriptions.
    # Each invocation owns every constructed object used by that subcase.
    return {
        "none": None,
        "object": object(),
        "bool_true": True,
        "int_sub_5": _GrantProbeInt(5),
        "float_sub_5": _GrantProbeFloat(5.0),
        "str_sub_path": _GrantProbeStr('/fixture/work'),
        "str_sub_digest": _GrantProbeStr('0' * 64),
        "str_sub_id": _GrantProbeStr('out'),
        "str_sub_policy": _GrantProbeStr('guardian-owned-child'),
        "str_sub_reap": _GrantProbeStr('root-and-adopted-reap'),
        "int0": 0,
        "int_neg1": -1,
        "int1": 1,
        "int5": 5,
        "float5": 5.0,
        "float_zero": 0.0,
        "float_negzero": -0.0,
        "float_nan": float('nan'),
        "float_inf": float('inf'),
        "float_neginf": float('-inf'),
        "float_tiny": 1e-300,
        "float_large": 1e308,
        "int_timeout_max": 86400,
        "float_timeout_max": 86400.0,
        "int_timeout_over": 86401,
        "huge4096": 1 << 4096,
        "huge8192": 1 << 8192,
        "cap_max": 67108864,
        "cap_over": 67108865,
        "cap_total_over": 2049,
        "int512": 512,
        "int50": 50,
        "int3": 3,
        "int200": 200,
        "int201": 201,
        "text5": '5',
        "digest_alt": 'f' * 64,
        "digest_upper": 'A' * 64,
        "digest_short": 'a' * 63,
        "digest_long": 'a' * 65,
        "digest_nonhex": 'g' * 64,
        "digest_nul": 'a' * 63 + '\0',
        "digest_unicode": 'a' * 63 + '\u00e9',
        "empty_text": '',
        "role_rust": negctl.CaptureRole.RUST_MANIFEST_BUILD,
        "role_text": 'oracle_verify_v2',
        "request_none": None,
        "request_sub": _GrantProbeRequest(**_request_fields()),
        "grant_sub": _GrantProbeGrant(**_grant_fields(_new_request())),
        "argv_alt": ('/fixture/bin/subject', '--other'),
        "argv_list": ['/fixture/bin/subject'],
        "argv_tuple_sub": _GrantProbeTuple(('/fixture/bin/subject',)),
        "argv_empty": (),
        "argv_empty_arg": ('/fixture/bin/subject', ''),
        "argv_bytes": ('/fixture/bin/subject', b'x'),
        "argv_str_sub": ('/fixture/bin/subject', _GrantProbeStr('x')),
        "argv_nul": ('/fixture/bin/subject', 'x\0'),
        "argv_surrogate": ('/fixture/bin/subject', '\ud800'),
        "argv_relative": ('relative',),
        "argv_double": ('//fixture/bin/subject',),
        "argv_dot": ('/fixture/bin/../subject',),
        "argv_trailing": ('/fixture/bin/subject/',),
        "argv_unicode": ('/fixture/bin/caf\u00e9', '\u03b2'),
        "argv_controls": ('/fixture/bin/subject', '\n'),
        "argv_wide": ('/fixture/' + 'a' * 2048,),
        "argv65": ('/fixture/bin/subject',) + ('x',) * 64,
        "path_alt": '/fixture/other',
        "path_relative": 'relative',
        "path_double": '//fixture/work',
        "path_dot": '/fixture/a/../work',
        "path_trailing": '/fixture/work/',
        "path_nul": '/fixture/wo\0rk',
        "path_surrogate": '/fixture/\ud800',
        "path_root": '/',
        "path_unicode": '/fixture/caf\u00e9',
        "env_empty": (),
        "env_empty_value": (('A', ''),),
        "env_unicode": (('A', ''), ('\u00df', 'caf\u00e9')),
        "env_alt": (('B', 'value'),),
        "env_list": [('A', 'x')],
        "env_tuple_sub": _GrantProbeTuple((('A', 'x'),)),
        "env_pair_list": (['A', 'x'],),
        "env_pair_arity": (('A', 'x', 'extra'),),
        "env_pair_sub": (_GrantProbeTuple(('A', 'x')),),
        "env_key_empty": (('', 'x'),),
        "env_key_bytes": ((b'A', 'x'),),
        "env_key_sub": ((_GrantProbeStr('A'), 'x'),),
        "env_key_equal": (('A=B', 'x'),),
        "env_key_nul": (('A\0', 'x'),),
        "env_key_surrogate": (('\ud800', 'x'),),
        "env_value_bytes": (('A', b'x'),),
        "env_value_sub": (('A', _GrantProbeStr('x')),),
        "env_value_nul": (('A', 'x\0'),),
        "env_value_surrogate": (('A', '\ud800'),),
        "env_duplicate": (('A', 'x'), ('a', 'y')),
        "env_unsorted": (('B', 'x'), ('A', 'y')),
        "env33": tuple((f'E{i:02d}', 'x') for i in range(33)),
        "env_wide": (('A', 'x' * 8192),),
        "id_alt_out": 'other-out',
        "id_alt_err": 'other-err',
        "id_same_out": 'out',
        "id_one_A": 'A',
        "id_one_B": 'B',
        "id_max_A": 'A' + 'a' * 254,
        "id_max_B": 'B' + 'b' * 254,
        "id_long": 'a' * 256,
        "id_space": 'a b',
        "id_unicode": 'a\u00e9',
        "policy_wrong": 'other-child',
        "reap_wrong": 'leader-only',
    }


def _set_owned(grant, field, value):
    owner = grant
    name = field
    if field.startswith("request."):
        owner = grant.request
        name = field[len("request."):]
    object.__setattr__(owner, name, value)


def _delete_owned(grant, field):
    owner = grant
    name = field
    if field.startswith("request."):
        owner = grant.request
        name = field[len("request."):]
    object.__delattr__(owner, name)


def _edit_owned(grant, edits, values):
    for field, reference in edits:
        if reference == "ABSENT":
            _delete_owned(grant, field)
        else:
            _set_owned(grant, field, values[reference])


def _value_view(value):
    # Preserve identities, plus contents of the malformed list fixtures.
    # Avoid comparing NaN by value when checking nonmutation.
    if type(value) in (list, tuple):
        return (id(value), type(value), tuple(_value_view(x) for x in value))
    return (id(value), type(value))


def _owned_view(value):
    if isinstance(value, (negctl._CaptureGrant, negctl.CaptureRequest)):
        attrs = tuple(
            (key, _value_view(item)) for key, item in sorted(vars(value).items())
        )
        request = vars(value).get("request")
        inner = (
            tuple((key, _value_view(item))
                  for key, item in sorted(vars(request).items()))
            if isinstance(request, negctl.CaptureRequest) else None
        )
        return attrs, inner
    return _value_view(value)


_POSITIVES = [
    ["baseline", []],
    [
        "float_times",
        [["request.timeout_seconds", "float5"], ["cleanup_grace_seconds", "float5"]],
    ],
    ["timeout_upper_int", [["request.timeout_seconds", "int_timeout_max"]]],
    ["timeout_upper_float", [["request.timeout_seconds", "float_timeout_max"]]],
    [
        "tiny_positive_times",
        [
            ["request.timeout_seconds", "float_tiny"],
            ["cleanup_grace_seconds", "float_tiny"],
        ],
    ],
    ["huge_cleanup_integer", [["cleanup_grace_seconds", "huge4096"]]],
    [
        "huge_output_product",
        [
            ["output_count", "huge4096"],
            ["max_output_file_bytes", "huge4096"],
            ["max_output_total_bytes", "huge8192"],
        ],
    ],
    ["large_finite_cleanup_float", [["cleanup_grace_seconds", "float_large"]]],
    ["empty_environment", [["request.env", "env_empty"]]],
    ["empty_environment_value", [["request.env", "env_empty_value"]]],
    [
        "unicode_text",
        [
            ["request.argv", "argv_unicode"],
            ["request.cwd", "path_unicode"],
            ["request.env", "env_unicode"],
        ],
    ],
    [
        "minimum_caps",
        [
            ["request.stdout_resource_id", "id_one_A"],
            ["request.stderr_resource_id", "id_one_B"],
            ["request.max_stdout_bytes", "int1"],
            ["request.max_stderr_bytes", "int1"],
            ["request.max_total_bytes", "int1"],
        ],
    ],
    [
        "maximum_caps",
        [
            ["request.max_stdout_bytes", "cap_max"],
            ["request.max_stderr_bytes", "cap_max"],
            ["request.max_total_bytes", "cap_max"],
        ],
    ],
    [
        "max_resource_identifiers",
        [
            ["request.stdout_resource_id", "id_max_A"],
            ["request.stderr_resource_id", "id_max_B"],
        ],
    ],
    [
        "root_paths_nonNUL_controls",
        [
            ["request.argv", "argv_controls"],
            ["request.cwd", "path_root"],
            ["output_directory", "path_root"],
        ],
    ],
    [
        "no_section8_practical_caps",
        [
            ["request.argv", "argv65"],
            ["request.env", "env33"],
            ["output_count", "int_timeout_over"],
            ["cleanup_grace_seconds", "int_timeout_over"],
        ],
    ],
    [
        "wide_text_no_section8_cap",
        [["request.argv", "argv_wide"], ["request.env", "env_wide"]],
    ],
    ["same_owned_grant_identity", []],
]
_INVALID = [
    ["role_other", "request.role", "role_rust", "candidate.request.role"],
    ["role_string", "request.role", "role_text", "candidate.request.role"],
    ["argv_list", "request.argv", "argv_list", "candidate.request.argv"],
    ["argv_subclass", "request.argv", "argv_tuple_sub", "candidate.request.argv"],
    ["argv_empty", "request.argv", "argv_empty", "candidate.request.argv"],
    [
        "argv_empty_element",
        "request.argv",
        "argv_empty_arg",
        "candidate.request.argv[1]",
    ],
    ["argv_bytes", "request.argv", "argv_bytes", "candidate.request.argv[1]"],
    ["argv_str_subclass", "request.argv", "argv_str_sub", "candidate.request.argv[1]"],
    ["argv_NUL", "request.argv", "argv_nul", "candidate.request.argv[1]"],
    ["argv_surrogate", "request.argv", "argv_surrogate", "candidate.request.argv[1]"],
    [
        "argv_relative_executable",
        "request.argv",
        "argv_relative",
        "candidate.request.argv[0]",
    ],
    ["argv_double_slash", "request.argv", "argv_double", "candidate.request.argv[0]"],
    ["argv_dotdot", "request.argv", "argv_dot", "candidate.request.argv[0]"],
    [
        "argv_trailing_slash",
        "request.argv",
        "argv_trailing",
        "candidate.request.argv[0]",
    ],
    ["cwd_subclass", "request.cwd", "str_sub_path", "candidate.request.cwd"],
    ["cwd_relative", "request.cwd", "path_relative", "candidate.request.cwd"],
    ["cwd_double", "request.cwd", "path_double", "candidate.request.cwd"],
    ["cwd_dot", "request.cwd", "path_dot", "candidate.request.cwd"],
    ["cwd_trailing", "request.cwd", "path_trailing", "candidate.request.cwd"],
    ["cwd_NUL", "request.cwd", "path_nul", "candidate.request.cwd"],
    ["cwd_surrogate", "request.cwd", "path_surrogate", "candidate.request.cwd"],
    ["env_list", "request.env", "env_list", "candidate.request.env"],
    ["env_subclass", "request.env", "env_tuple_sub", "candidate.request.env"],
    ["env_pair_list", "request.env", "env_pair_list", "candidate.request.env[0]"],
    ["env_pair_arity", "request.env", "env_pair_arity", "candidate.request.env[0]"],
    ["env_pair_subclass", "request.env", "env_pair_sub", "candidate.request.env[0]"],
    ["env_empty_key", "request.env", "env_key_empty", "candidate.request.env[0].key"],
    ["env_key_bytes", "request.env", "env_key_bytes", "candidate.request.env[0].key"],
    ["env_key_subclass", "request.env", "env_key_sub", "candidate.request.env[0].key"],
    ["env_key_equals", "request.env", "env_key_equal", "candidate.request.env[0].key"],
    ["env_key_NUL", "request.env", "env_key_nul", "candidate.request.env[0].key"],
    [
        "env_key_surrogate",
        "request.env",
        "env_key_surrogate",
        "candidate.request.env[0].key",
    ],
    [
        "env_value_bytes",
        "request.env",
        "env_value_bytes",
        "candidate.request.env[0].value",
    ],
    [
        "env_value_subclass",
        "request.env",
        "env_value_sub",
        "candidate.request.env[0].value",
    ],
    ["env_value_NUL", "request.env", "env_value_nul", "candidate.request.env[0].value"],
    [
        "env_value_surrogate",
        "request.env",
        "env_value_surrogate",
        "candidate.request.env[0].value",
    ],
    [
        "env_duplicate_casefold",
        "request.env",
        "env_duplicate",
        "candidate.request.env[1].key",
    ],
    [
        "env_unsorted_casefold",
        "request.env",
        "env_unsorted",
        "candidate.request.env[1].key",
    ],
    [
        "stdout_empty",
        "request.stdout_resource_id",
        "empty_text",
        "candidate.request.stdout_resource_id",
    ],
    [
        "stdout_space",
        "request.stdout_resource_id",
        "id_space",
        "candidate.request.stdout_resource_id",
    ],
    [
        "stdout_unicode",
        "request.stdout_resource_id",
        "id_unicode",
        "candidate.request.stdout_resource_id",
    ],
    [
        "stdout_long",
        "request.stdout_resource_id",
        "id_long",
        "candidate.request.stdout_resource_id",
    ],
    [
        "stdout_subclass",
        "request.stdout_resource_id",
        "str_sub_id",
        "candidate.request.stdout_resource_id",
    ],
    [
        "stderr_same_identifier",
        "request.stderr_resource_id",
        "id_same_out",
        "candidate.request.resource_ids",
    ],
    [
        "max_stdout_bytes_bool",
        "request.max_stdout_bytes",
        "bool_true",
        "candidate.request.max_stdout_bytes",
    ],
    [
        "max_stdout_bytes_subclass",
        "request.max_stdout_bytes",
        "int_sub_5",
        "candidate.request.max_stdout_bytes",
    ],
    [
        "max_stdout_bytes_zero",
        "request.max_stdout_bytes",
        "int0",
        "candidate.request.max_stdout_bytes",
    ],
    [
        "max_stdout_bytes_negative",
        "request.max_stdout_bytes",
        "int_neg1",
        "candidate.request.max_stdout_bytes",
    ],
    [
        "max_stdout_bytes_too_large",
        "request.max_stdout_bytes",
        "cap_over",
        "candidate.request.max_stdout_bytes",
    ],
    [
        "max_stderr_bytes_bool",
        "request.max_stderr_bytes",
        "bool_true",
        "candidate.request.max_stderr_bytes",
    ],
    [
        "max_stderr_bytes_subclass",
        "request.max_stderr_bytes",
        "int_sub_5",
        "candidate.request.max_stderr_bytes",
    ],
    [
        "max_stderr_bytes_zero",
        "request.max_stderr_bytes",
        "int0",
        "candidate.request.max_stderr_bytes",
    ],
    [
        "max_stderr_bytes_negative",
        "request.max_stderr_bytes",
        "int_neg1",
        "candidate.request.max_stderr_bytes",
    ],
    [
        "max_stderr_bytes_too_large",
        "request.max_stderr_bytes",
        "cap_over",
        "candidate.request.max_stderr_bytes",
    ],
    [
        "max_total_bytes_bool",
        "request.max_total_bytes",
        "bool_true",
        "candidate.request.max_total_bytes",
    ],
    [
        "max_total_bytes_subclass",
        "request.max_total_bytes",
        "int_sub_5",
        "candidate.request.max_total_bytes",
    ],
    [
        "max_total_bytes_zero",
        "request.max_total_bytes",
        "int0",
        "candidate.request.max_total_bytes",
    ],
    [
        "max_total_bytes_negative",
        "request.max_total_bytes",
        "int_neg1",
        "candidate.request.max_total_bytes",
    ],
    [
        "max_total_bytes_too_large",
        "request.max_total_bytes",
        "cap_over",
        "candidate.request.max_total_bytes",
        [
            ["request.max_stdout_bytes", "cap_max"],
            ["request.max_stderr_bytes", "cap_max"],
        ],
    ],
    [
        "total_above_sum",
        "request.max_total_bytes",
        "cap_total_over",
        "candidate.request.max_total_bytes",
    ],
    [
        "timeout_text5",
        "request.timeout_seconds",
        "text5",
        "candidate.request.timeout_seconds",
    ],
    [
        "timeout_bool_true",
        "request.timeout_seconds",
        "bool_true",
        "candidate.request.timeout_seconds",
    ],
    [
        "timeout_int_sub_5",
        "request.timeout_seconds",
        "int_sub_5",
        "candidate.request.timeout_seconds",
    ],
    [
        "timeout_float_sub_5",
        "request.timeout_seconds",
        "float_sub_5",
        "candidate.request.timeout_seconds",
    ],
    [
        "timeout_int0",
        "request.timeout_seconds",
        "int0",
        "candidate.request.timeout_seconds",
    ],
    [
        "timeout_int_neg1",
        "request.timeout_seconds",
        "int_neg1",
        "candidate.request.timeout_seconds",
    ],
    [
        "timeout_float_negzero",
        "request.timeout_seconds",
        "float_negzero",
        "candidate.request.timeout_seconds",
    ],
    [
        "timeout_float_nan",
        "request.timeout_seconds",
        "float_nan",
        "candidate.request.timeout_seconds",
    ],
    [
        "timeout_float_inf",
        "request.timeout_seconds",
        "float_inf",
        "candidate.request.timeout_seconds",
    ],
    [
        "timeout_float_neginf",
        "request.timeout_seconds",
        "float_neginf",
        "candidate.request.timeout_seconds",
    ],
    [
        "timeout_int_timeout_over",
        "request.timeout_seconds",
        "int_timeout_over",
        "candidate.request.timeout_seconds",
    ],
    [
        "timeout_huge4096",
        "request.timeout_seconds",
        "huge4096",
        "candidate.request.timeout_seconds",
    ],
    [
        "executable_sha256_uppercase",
        "executable_sha256",
        "digest_upper",
        "candidate.executable_sha256",
    ],
    [
        "source_sha256_uppercase",
        "source_sha256",
        "digest_upper",
        "candidate.source_sha256",
    ],
    ["tool_sha256_uppercase", "tool_sha256", "digest_upper", "candidate.tool_sha256"],
    [
        "input_sha256_uppercase",
        "input_sha256",
        "digest_upper",
        "candidate.input_sha256",
    ],
    [
        "profile_sha256_uppercase",
        "profile_sha256",
        "digest_upper",
        "candidate.profile_sha256",
    ],
    [
        "delegated_root_sha256_uppercase",
        "delegated_root_sha256",
        "digest_upper",
        "candidate.delegated_root_sha256",
    ],
    [
        "digest_bool_true",
        "executable_sha256",
        "bool_true",
        "candidate.executable_sha256",
    ],
    [
        "digest_str_sub_digest",
        "executable_sha256",
        "str_sub_digest",
        "candidate.executable_sha256",
    ],
    [
        "digest_empty_text",
        "executable_sha256",
        "empty_text",
        "candidate.executable_sha256",
    ],
    [
        "digest_digest_short",
        "executable_sha256",
        "digest_short",
        "candidate.executable_sha256",
    ],
    [
        "digest_digest_long",
        "executable_sha256",
        "digest_long",
        "candidate.executable_sha256",
    ],
    [
        "digest_digest_nonhex",
        "executable_sha256",
        "digest_nonhex",
        "candidate.executable_sha256",
    ],
    [
        "digest_digest_nul",
        "executable_sha256",
        "digest_nul",
        "candidate.executable_sha256",
    ],
    [
        "digest_digest_unicode",
        "executable_sha256",
        "digest_unicode",
        "candidate.executable_sha256",
    ],
    [
        "ownership_value",
        "ownership_policy",
        "policy_wrong",
        "candidate.ownership_policy",
    ],
    [
        "ownership_subclass",
        "ownership_policy",
        "str_sub_policy",
        "candidate.ownership_policy",
    ],
    ["reap_value", "reap_policy", "reap_wrong", "candidate.reap_policy"],
    ["reap_subclass", "reap_policy", "str_sub_reap", "candidate.reap_policy"],
    [
        "outputdir_path_relative",
        "output_directory",
        "path_relative",
        "candidate.output_directory",
    ],
    [
        "outputdir_path_double",
        "output_directory",
        "path_double",
        "candidate.output_directory",
    ],
    [
        "outputdir_path_dot",
        "output_directory",
        "path_dot",
        "candidate.output_directory",
    ],
    [
        "outputdir_path_trailing",
        "output_directory",
        "path_trailing",
        "candidate.output_directory",
    ],
    [
        "outputdir_str_sub_path",
        "output_directory",
        "str_sub_path",
        "candidate.output_directory",
    ],
    [
        "outputdir_path_nul",
        "output_directory",
        "path_nul",
        "candidate.output_directory",
    ],
    [
        "outputdir_path_surrogate",
        "output_directory",
        "path_surrogate",
        "candidate.output_directory",
    ],
    ["output_count_bool_true", "output_count", "bool_true", "candidate.output_count"],
    ["output_count_int_sub_5", "output_count", "int_sub_5", "candidate.output_count"],
    ["output_count_int0", "output_count", "int0", "candidate.output_count"],
    ["output_count_int_neg1", "output_count", "int_neg1", "candidate.output_count"],
    [
        "max_output_file_bytes_bool_true",
        "max_output_file_bytes",
        "bool_true",
        "candidate.max_output_file_bytes",
    ],
    [
        "max_output_file_bytes_int_sub_5",
        "max_output_file_bytes",
        "int_sub_5",
        "candidate.max_output_file_bytes",
    ],
    [
        "max_output_file_bytes_int0",
        "max_output_file_bytes",
        "int0",
        "candidate.max_output_file_bytes",
    ],
    [
        "max_output_file_bytes_int_neg1",
        "max_output_file_bytes",
        "int_neg1",
        "candidate.max_output_file_bytes",
    ],
    [
        "max_output_total_bytes_bool_true",
        "max_output_total_bytes",
        "bool_true",
        "candidate.max_output_total_bytes",
    ],
    [
        "max_output_total_bytes_int_sub_5",
        "max_output_total_bytes",
        "int_sub_5",
        "candidate.max_output_total_bytes",
    ],
    [
        "max_output_total_bytes_int0",
        "max_output_total_bytes",
        "int0",
        "candidate.max_output_total_bytes",
    ],
    [
        "max_output_total_bytes_int_neg1",
        "max_output_total_bytes",
        "int_neg1",
        "candidate.max_output_total_bytes",
    ],
    [
        "output_total_product",
        "max_output_total_bytes",
        "int201",
        "candidate.max_output_total_bytes",
    ],
    [
        "cleanup_text5",
        "cleanup_grace_seconds",
        "text5",
        "candidate.cleanup_grace_seconds",
    ],
    [
        "cleanup_bool_true",
        "cleanup_grace_seconds",
        "bool_true",
        "candidate.cleanup_grace_seconds",
    ],
    [
        "cleanup_int_sub_5",
        "cleanup_grace_seconds",
        "int_sub_5",
        "candidate.cleanup_grace_seconds",
    ],
    [
        "cleanup_float_sub_5",
        "cleanup_grace_seconds",
        "float_sub_5",
        "candidate.cleanup_grace_seconds",
    ],
    [
        "cleanup_int0",
        "cleanup_grace_seconds",
        "int0",
        "candidate.cleanup_grace_seconds",
    ],
    [
        "cleanup_int_neg1",
        "cleanup_grace_seconds",
        "int_neg1",
        "candidate.cleanup_grace_seconds",
    ],
    [
        "cleanup_float_negzero",
        "cleanup_grace_seconds",
        "float_negzero",
        "candidate.cleanup_grace_seconds",
    ],
    [
        "cleanup_float_nan",
        "cleanup_grace_seconds",
        "float_nan",
        "candidate.cleanup_grace_seconds",
    ],
    [
        "cleanup_float_inf",
        "cleanup_grace_seconds",
        "float_inf",
        "candidate.cleanup_grace_seconds",
    ],
    [
        "cleanup_float_neginf",
        "cleanup_grace_seconds",
        "float_neginf",
        "candidate.cleanup_grace_seconds",
    ],
    [
        "max_stdout_bytes_float",
        "request.max_stdout_bytes",
        "float5",
        "candidate.request.max_stdout_bytes",
    ],
    [
        "max_stderr_bytes_float",
        "request.max_stderr_bytes",
        "float5",
        "candidate.request.max_stderr_bytes",
    ],
    [
        "max_total_bytes_float",
        "request.max_total_bytes",
        "float5",
        "candidate.request.max_total_bytes",
    ],
    ["output_count_float", "output_count", "float5", "candidate.output_count"],
    [
        "max_output_file_bytes_float",
        "max_output_file_bytes",
        "float5",
        "candidate.max_output_file_bytes",
        [["max_output_total_bytes", "int1"]],
    ],
    [
        "max_output_total_bytes_float",
        "max_output_total_bytes",
        "float5",
        "candidate.max_output_total_bytes",
    ],
]
_WRONG_OUTER = [
    ["expected", "none", "expected"],
    ["expected", "object", "expected"],
    ["expected", "grant_sub", "expected"],
    ["candidate", "none", "candidate"],
    ["candidate", "object", "candidate"],
    ["candidate", "grant_sub", "candidate"],
]
_WRONG_REQUEST = [
    ["expected", "request_none", "expected.request"],
    ["expected", "object", "expected.request"],
    ["expected", "request_sub", "expected.request"],
    ["candidate", "request_none", "candidate.request"],
    ["candidate", "object", "candidate.request"],
    ["candidate", "request_sub", "candidate.request"],
]
_MISSING_GRANT = [
    ["expected", "request", "expected.request"],
    ["candidate", "request", "candidate.request"],
    ["expected", "executable_sha256", "expected.executable_sha256"],
    ["candidate", "executable_sha256", "candidate.executable_sha256"],
    ["expected", "source_sha256", "expected.source_sha256"],
    ["candidate", "source_sha256", "candidate.source_sha256"],
    ["expected", "tool_sha256", "expected.tool_sha256"],
    ["candidate", "tool_sha256", "candidate.tool_sha256"],
    ["expected", "input_sha256", "expected.input_sha256"],
    ["candidate", "input_sha256", "candidate.input_sha256"],
    ["expected", "profile_sha256", "expected.profile_sha256"],
    ["candidate", "profile_sha256", "candidate.profile_sha256"],
    ["expected", "delegated_root_sha256", "expected.delegated_root_sha256"],
    ["candidate", "delegated_root_sha256", "candidate.delegated_root_sha256"],
    ["expected", "ownership_policy", "expected.ownership_policy"],
    ["candidate", "ownership_policy", "candidate.ownership_policy"],
    ["expected", "reap_policy", "expected.reap_policy"],
    ["candidate", "reap_policy", "candidate.reap_policy"],
    ["expected", "output_directory", "expected.output_directory"],
    ["candidate", "output_directory", "candidate.output_directory"],
    ["expected", "output_count", "expected.output_count"],
    ["candidate", "output_count", "candidate.output_count"],
    ["expected", "max_output_file_bytes", "expected.max_output_file_bytes"],
    ["candidate", "max_output_file_bytes", "candidate.max_output_file_bytes"],
    ["expected", "max_output_total_bytes", "expected.max_output_total_bytes"],
    ["candidate", "max_output_total_bytes", "candidate.max_output_total_bytes"],
    ["expected", "cleanup_grace_seconds", "expected.cleanup_grace_seconds"],
    ["candidate", "cleanup_grace_seconds", "candidate.cleanup_grace_seconds"],
]
_MISSING_REQUEST = [
    ["expected", "request.role", "expected.request.role"],
    ["candidate", "request.role", "candidate.request.role"],
    ["expected", "request.argv", "expected.request.argv"],
    ["candidate", "request.argv", "candidate.request.argv"],
    ["expected", "request.cwd", "expected.request.cwd"],
    ["candidate", "request.cwd", "candidate.request.cwd"],
    ["expected", "request.env", "expected.request.env"],
    ["candidate", "request.env", "candidate.request.env"],
    ["expected", "request.stdout_resource_id", "expected.request.stdout_resource_id"],
    ["candidate", "request.stdout_resource_id", "candidate.request.stdout_resource_id"],
    ["expected", "request.stderr_resource_id", "expected.request.stderr_resource_id"],
    ["candidate", "request.stderr_resource_id", "candidate.request.stderr_resource_id"],
    ["expected", "request.max_stdout_bytes", "expected.request.max_stdout_bytes"],
    ["candidate", "request.max_stdout_bytes", "candidate.request.max_stdout_bytes"],
    ["expected", "request.max_stderr_bytes", "expected.request.max_stderr_bytes"],
    ["candidate", "request.max_stderr_bytes", "candidate.request.max_stderr_bytes"],
    ["expected", "request.max_total_bytes", "expected.request.max_total_bytes"],
    ["candidate", "request.max_total_bytes", "candidate.request.max_total_bytes"],
    ["expected", "request.timeout_seconds", "expected.request.timeout_seconds"],
    ["candidate", "request.timeout_seconds", "candidate.request.timeout_seconds"],
]
_DRIFT = [
    ["argv", "request.argv", "argv_alt", "request.argv"],
    ["cwd", "request.cwd", "path_alt", "request.cwd"],
    ["env", "request.env", "env_alt", "request.env"],
    [
        "stdout_id",
        "request.stdout_resource_id",
        "id_alt_out",
        "request.stdout_resource_id",
    ],
    [
        "stderr_id",
        "request.stderr_resource_id",
        "id_alt_err",
        "request.stderr_resource_id",
    ],
    ["stdout_cap", "request.max_stdout_bytes", "int512", "request.max_stdout_bytes"],
    ["stderr_cap", "request.max_stderr_bytes", "int512", "request.max_stderr_bytes"],
    ["total_cap", "request.max_total_bytes", "int512", "request.max_total_bytes"],
    ["timeout_value", "request.timeout_seconds", "int1", "request.timeout_seconds"],
    ["timeout_type", "request.timeout_seconds", "float5", "request.timeout_seconds"],
    ["executable_digest", "executable_sha256", "digest_alt", "executable_sha256"],
    ["source_digest", "source_sha256", "digest_alt", "source_sha256"],
    ["tool_digest", "tool_sha256", "digest_alt", "tool_sha256"],
    ["input_digest", "input_sha256", "digest_alt", "input_sha256"],
    ["profile_digest", "profile_sha256", "digest_alt", "profile_sha256"],
    ["root_digest", "delegated_root_sha256", "digest_alt", "delegated_root_sha256"],
    ["outputdir", "output_directory", "path_alt", "output_directory"],
    ["output_count", "output_count", "int3", "output_count"],
    ["output_file", "max_output_file_bytes", "int200", "max_output_file_bytes"],
    ["output_total", "max_output_total_bytes", "int50", "max_output_total_bytes"],
    ["cleanup_value", "cleanup_grace_seconds", "int1", "cleanup_grace_seconds"],
    ["cleanup_type", "cleanup_grace_seconds", "float5", "cleanup_grace_seconds"],
]
_ORDER = [
    {
        "id": "expected_complete_before_candidate_type",
        "edits": [["expected", "cleanup_grace_seconds", "float_nan"]],
        "candidate_outer": "none",
        "field": "expected.cleanup_grace_seconds",
    },
    {
        "id": "expected_bad_role_missing_timeout",
        "edits": [
                     ["expected", "request.role", "role_rust"],
                     ["expected", "request.timeout_seconds", "ABSENT"],
                 ],
        "field": "expected.request.role",
    },
    {
        "id": "candidate_bad_role_missing_timeout",
        "edits": [
                     ["candidate", "request.role", "role_rust"],
                     ["candidate", "request.timeout_seconds", "ABSENT"],
                 ],
        "field": "candidate.request.role",
    },
    {
        "id": "expected_valid_role_missing_timeout",
        "edits": [["expected", "request.timeout_seconds", "ABSENT"]],
        "field": "expected.request.timeout_seconds",
    },
    {
        "id": "candidate_valid_role_missing_timeout",
        "edits": [["candidate", "request.timeout_seconds", "ABSENT"]],
        "field": "candidate.request.timeout_seconds",
    },
    {
        "id": "expected_outer_missing_before_bad_role",
        "edits": [
                     ["expected", "cleanup_grace_seconds", "ABSENT"],
                     ["expected", "request.role", "role_rust"],
                 ],
        "field": "expected.cleanup_grace_seconds",
    },
    {
        "id": "candidate_outer_missing_before_bad_role",
        "edits": [
                     ["candidate", "cleanup_grace_seconds", "ABSENT"],
                     ["candidate", "request.role", "role_rust"],
                 ],
        "field": "candidate.cleanup_grace_seconds",
    },
    {
        "id": "expected_outer_missing_before_request_type",
        "edits": [
                     ["expected", "cleanup_grace_seconds", "ABSENT"],
                     ["expected", "request", "request_none"],
                 ],
        "field": "expected.cleanup_grace_seconds",
    },
    {
        "id": "candidate_outer_missing_before_request_type",
        "edits": [
                     ["candidate", "cleanup_grace_seconds", "ABSENT"],
                     ["candidate", "request", "request_none"],
                 ],
        "field": "candidate.cleanup_grace_seconds",
    },
    {
        "id": "candidate_invalid_cleanup_before_argv_drift",
        "edits": [
                     ["candidate", "request.argv", "argv_alt"],
                     ["candidate", "cleanup_grace_seconds", "int0"],
                 ],
        "field": "candidate.cleanup_grace_seconds",
    },
    {
        "id": "candidate_invalid_source_before_argv_drift",
        "edits": [
                     ["candidate", "request.argv", "argv_alt"],
                     ["candidate", "source_sha256", "digest_upper"],
                 ],
        "field": "candidate.source_sha256",
    },
    {
        "id": "expected_invalid_argv_before_missing_env",
        "edits": [
                     ["expected", "request.argv", "argv_empty"],
                     ["expected", "request.env", "ABSENT"],
                 ],
        "field": "expected.request.argv",
    },
    {
        "id": "candidate_invalid_argv_before_missing_env",
        "edits": [
                     ["candidate", "request.argv", "argv_empty"],
                     ["candidate", "request.env", "ABSENT"],
                 ],
        "field": "candidate.request.argv",
    },
    {
        "id": "candidate_invalid_cleanup_before_numeric_type_drift",
        "edits": [
                     ["candidate", "request.timeout_seconds", "float5"],
                     ["candidate", "cleanup_grace_seconds", "float_nan"],
                 ],
        "field": "candidate.cleanup_grace_seconds",
    },
]


class CaptureGrantPreflightTests(unittest.TestCase):
    def _assert_denial(self, expected, candidate, field, message=None):
        before = _owned_view(expected), _owned_view(candidate)
        with self.assertRaises(negctl._GrantDenied, msg=message) as raised:
            negctl._preflight_capture_grant(expected, candidate)
        self.assertIs(type(raised.exception), negctl._GrantDenied)
        self.assertIsInstance(raised.exception, negctl.CaptureDenied)
        self.assertEqual(raised.exception.field, field)
        self.assertEqual((_owned_view(expected), _owned_view(candidate)), before)

    def _assert_success(self, expected, candidate):
        before = _owned_view(expected), _owned_view(candidate)
        result = negctl._preflight_capture_grant(expected, candidate)
        self.assertIs(type(result), negctl._CaptureGrant)
        self.assertIs(type(result.request), negctl.CaptureRequest)
        self.assertIsNot(result, expected)
        self.assertIsNot(result, candidate)
        self.assertIsNot(result.request, expected.request)
        self.assertIsNot(result.request, candidate.request)
        for field in _REQUEST_FIELDS:
            actual = getattr(result.request, field)
            wanted = getattr(expected.request, field)
            self.assertIs(type(actual), type(wanted))
            self.assertEqual(actual, wanted)
        for field in _GRANT_FIELDS[1:]:
            actual, wanted = getattr(result, field), getattr(expected, field)
            self.assertIs(type(actual), type(wanted))
            self.assertEqual(actual, wanted)
        self.assertEqual((_owned_view(expected), _owned_view(candidate)), before)

    def test_valid_literal_pairs_reconstruct(self):
        for case_id, edits in _POSITIVES:
            with self.subTest(case=case_id):
                values = _values()
                expected, candidate = _new_grant(), _new_grant()
                _edit_owned(expected, edits, values)
                _edit_owned(candidate, edits, values)
                if case_id == "same_owned_grant_identity":
                    candidate = expected
                self._assert_success(expected, candidate)

    def test_invalid_candidate_literals(self):
        for row in _INVALID:
            case_id, field, reference, denial = row[:4]
            with self.subTest(case=case_id):
                values = _values()
                expected, candidate = _new_grant(), _new_grant()
                if len(row) == 5:
                    _edit_owned(expected, row[4], values)
                    _edit_owned(candidate, row[4], values)
                _set_owned(candidate, field, values[reference])
                self._assert_denial(expected, candidate, denial)

    def test_exact_outer_types(self):
        for side, reference, denial in _WRONG_OUTER:
            with self.subTest(side=side, value=reference):
                values = _values()
                expected, candidate = _new_grant(), _new_grant()
                if side == "expected":
                    expected = values[reference]
                else:
                    candidate = values[reference]
                self._assert_denial(expected, candidate, denial)

    def test_exact_request_types(self):
        for side, reference, denial in _WRONG_REQUEST:
            with self.subTest(side=side, value=reference):
                values = _values()
                expected, candidate = _new_grant(), _new_grant()
                owner = expected if side == "expected" else candidate
                _set_owned(owner, "request", values[reference])
                self._assert_denial(expected, candidate, denial)

    def test_all_grant_field_presence(self):
        for side, field, denial in _MISSING_GRANT:
            with self.subTest(side=side, field=field):
                expected, candidate = _new_grant(), _new_grant()
                owner = expected if side == "expected" else candidate
                _delete_owned(owner, field)
                self._assert_denial(expected, candidate, denial)

    def test_paired_request_field_presence(self):
        for side, field, denial in _MISSING_REQUEST:
            with self.subTest(side=side, field=field):
                expected, candidate = _new_grant(), _new_grant()
                owner = expected if side == "expected" else candidate
                _delete_owned(owner, field)
                self._assert_denial(expected, candidate, denial)

    def test_valid_drift_has_unprefixed_field(self):
        for case_id, field, reference, denial in _DRIFT:
            with self.subTest(case=case_id):
                values = _values()
                expected, candidate = _new_grant(), _new_grant()
                _set_owned(candidate, field, values[reference])
                message = (
                    "NUMERIC_TYPE_DISCRIMINATOR_cleanup_grace_seconds"
                    if case_id == "cleanup_type" else None
                )
                self._assert_denial(expected, candidate, denial, message)

    def test_literal_precedence(self):
        for row in _ORDER:
            with self.subTest(case=row["id"]):
                values = _values()
                expected, candidate = _new_grant(), _new_grant()
                for side, field, reference in row["edits"]:
                    owner = expected if side == "expected" else candidate
                    _edit_owned(owner, [(field, reference)], values)
                if "candidate_outer" in row:
                    candidate = values[row["candidate_outer"]]
                self._assert_denial(expected, candidate, row["field"])


if __name__ == "__main__":
    unittest.main()
