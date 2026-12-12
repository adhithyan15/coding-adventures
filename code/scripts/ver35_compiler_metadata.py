"""Read-only caller-pinned compiler development metadata snapshots (VER35ab).

This host adapter handles opaque bytes, never loads Rust/native metadata or
executes a compiler. Pins are external application policy, not candidate claims.
An exact digest and compiler-version string do not authenticate source origins.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_validator_support as support
from ver35_candidate import CandidateError, _read_identity

PIN_SCHEMA = "ver35-compiler-metadata-pins-v1"
SCHEMA = "ver35-compiler-metadata-v1"
COMPILER_COMMIT = "0ef1bc386059596dada8fb65b50425aab2ea637a"
TARGET = "x86_64-unknown-linux-gnu"
MAX_PINS = 128 * 1024
MAX_FILE = 64 * 1024 * 1024
MAX_TOTAL = 320 * 1024 * 1024
SUPPORT_PIN_SCHEMA = "ver35-compiler-support-pins-v1"
SUPPORT_SCHEMA = "ver35-compiler-support-v1"
MAX_SUPPORT_PINS = 32 * 1024
MAX_SUPPORT_FILE = 32 * 1024 * 1024
MAX_SUPPORT_TOTAL = 192 * 1024 * 1024
SUPPORT_FILENAMES = frozenset((
    "libdarling_macro-4d00e1c6d8e6ea5c.so", "libderive_setters-fde64f3a833b358b.so",
    "libderive_where-858f5ce2cabce2d8.so", "libdisplaydoc-12ca402e1273ef13.so",
    "libproc_macro_hack-ee2b1e1b62f19971.so", "libref_cast_impl-a2b6ff7f0f8c0130.so",
    "librustc_index_macros-552eec374422d500.so", "librustc_macros-0ee615a19ab6af5e.so",
    "librustc_public-514c78562f08b531.rlib", "librustc_public_bridge-29e588f992323394.rlib",
    "librustc_type_ir_macros-6bd2103ef185e01d.so", "libschemars_derive-1b1530b8b0ec6a2c.so",
    "libserde_derive-e37d98552e838128.so", "libthiserror_impl-2f0fcd9d0263754f.so",
    "libtikv_jemalloc_sys-cfdac7d9b1b2f567.rlib", "libtracing_attributes-e228b4a2dd10389d.so",
    "libunic_langid_macros_impl-7bd119a5086f41c0.so", "libyoke_derive-f58bf83760511dc7.so",
    "libzerofrom_derive-9095969815645d7d.so", "libzerovec_derive-bead2699cc690dcb.so",
))

# Conservative metadata-only distribution set, not a minimal semantic closure.
# Copied from the official matching Rust1.100 component (2026-11-12); same-crate
# versions retain distinct full basenames. No runtime glob chooses authority.
# ROLE_TABLE_START
FILENAMES = frozenset((
    'libadler2-4364ce428ffd17a1.rmeta',
    'libaho_corasick-7f51bda9079ab118.rmeta',
    'liballocator_api2-420f1bfe5721c59d.rmeta',
    'libannotate_snippets-f8da61b970620ea2.rmeta',
    'libanstream-3afdcbec89a5a06b.rmeta',
    'libanstyle-3046a18cbddb768f.rmeta',
    'libanstyle_parse-a52f848dc808ce69.rmeta',
    'libanstyle_query-a44a7f7d553b6413.rmeta',
    'libar_archive_writer-eeae7eaac6161a63.rmeta',
    'libarrayref-cf228fadf22e7bf5.rmeta',
    'libarrayvec-76a3bcd21446f5b4.rmeta',
    'libbitflags-0607c1d64ea78531.rmeta',
    'libblake3-7a1295e789661fa4.rmeta',
    'libblock_buffer-da4583a7ff1c02da.rmeta',
    'libbstr-2762486373a8fe69.rmeta',
    'libcfg_if-222aaa5d0c55ed12.rmeta',
    'libcolorchoice-5030feea7b8879b4.rmeta',
    'libconstant_time_eq-09f5a3aded070e43.rmeta',
    'libcpufeatures-2315474fcc50db1d.rmeta',
    'libcrc32fast-c95a9d2ed4779c03.rmeta',
    'libcrossbeam_deque-a62f8c71fb37383a.rmeta',
    'libcrossbeam_epoch-1f31abf6dbd58ba4.rmeta',
    'libcrossbeam_utils-799f3dc2e7ed8269.rmeta',
    'libcrypto_common-2d2919c3e7fabf4a.rmeta',
    'libctrlc-23f62bad68213e03.rmeta',
    'libdatafrog-441f19755f91d758.rmeta',
    'libdigest-a0b876351d5e72e9.rmeta',
    'libdyn_clone-4de017b011d3c628.rmeta',
    'libeither-feb091cf04a950d0.rmeta',
    'libelsa-2bc8ddd9a8cfaa89.rmeta',
    'libena-37d8b478e0437473.rmeta',
    'libequivalent-380dd1dc4d282b4c.rmeta',
    'libfastrand-d79f54b8abf2102f.rmeta',
    'libfind_msvc_tools-000d24fff945f5a0.rmeta',
    'libflate2-8121e2ed78b2e34e.rmeta',
    'libfluent_bundle-38ceb882cadba4c0.rmeta',
    'libfluent_langneg-97f1ee378afa4734.rmeta',
    'libfluent_syntax-0c53bdfaaae80622.rmeta',
    'libfnv-a21b6c8864d55f95.rmeta',
    'libfoldhash-82ce3d39ddbd3e6d.rmeta',
    'libgeneric_array-793ffc0845510b25.rmeta',
    'libgetopts-6e52660d56251944.rmeta',
    'libgetrandom-c5b4b5040a7acedf.rmeta',
    'libgimli-e6cfc5bbcd4ff2a0.rmeta',
    'libgsgdt-df98c8abf3607a1d.rmeta',
    'libhashbrown-5951d4c027971d57.rmeta',
    'libicu_list-05a77782ae5f969e.rmeta',
    'libicu_locale_core-3212a05fdb63042f.rmeta',
    'libicu_locale_fallback-67467eb0941873c9.rmeta',
    'libicu_locale_fallback_data-492c6f2b20536dba.rmeta',
    'libicu_provider-a1da72aceca58a43.rmeta',
    'libindexmap-f0f3744f0d02f96c.rmeta',
    'libintl_memoizer-891dba32d558aa12.rmeta',
    'libintl_pluralrules-b93e877362c1d9e9.rmeta',
    'libis_terminal_polyfill-dcfe831f1d3ed79f.rmeta',
    'libitertools-2aa131f07b55e378.rmeta',
    'libitoa-a4656c4b15192905.rmeta',
    'libjiff-03872dae48d90473.rmeta',
    'libjobserver-be6b937cfb34277d.rmeta',
    'liblazy_static-14e1f3632228a352.rmeta',
    'libleb128fmt-58964875ea85f9f8.rmeta',
    'liblibc-41815fec459be3ab.rmeta',
    'liblibloading-066d1a6e322f9297.rmeta',
    'liblinux_raw_sys-727f68e9959e7e9f.rmeta',
    'liblitemap-16f9b13c261e2b89.rmeta',
    'liblock_api-4ed2069e316b0683.rmeta',
    'liblog-5aeaaeaa51d5baa6.rmeta',
    'libmatchers-c5b59224d50f554f.rmeta',
    'libmd5-4ad47abe8d7c76ba.rmeta',
    'libmeasureme-3158effddfcacd86.rmeta',
    'libmemchr-303e289cafcc9fd0.rmeta',
    'libmemmap2-cf04363cd12472e7.rmeta',
    'libminiz_oxide-ae6f20faf425aa6e.rmeta',
    'libnix-f679abedec730045.rmeta',
    'libnu_ansi_term-4a412f67eb3a5edb.rmeta',
    'libobject-5a7e866a59c65103.rmeta',
    'libodht-9dae6b78ef5257ab.rmeta',
    'libonce_cell-33d85a788cf83d67.rmeta',
    'libparking_lot-4befb3be2459e69e.rmeta',
    'libparking_lot_core-f460b925a352444f.rmeta',
    'libpathdiff-9a81b49fd40b196f.rmeta',
    'libperf_event_open_sys-0c39ed403517ccac.rmeta',
    'libpin_project_lite-31e3b25faea1f09c.rmeta',
    'libpolonius_engine-7c2193c4d29d4a08.rmeta',
    'libpotential_utf-267f91721f0b16c0.rmeta',
    'libppv_lite86-248ff1a209812e51.rmeta',
    'libpulldown_cmark-fd6433f05160ca8e.rmeta',
    'libpulldown_cmark_escape-5801f335e4a09b3c.rmeta',
    'libpunycode-5d3a3b521045316a.rmeta',
    'librand-50dfdabd00d56f88.rmeta',
    'librand_chacha-b8f1dbe35794e441.rmeta',
    'librand_core-3f911c8e778f02a5.rmeta',
    'librand_xoshiro-276e72003d0e371c.rmeta',
    'libref_cast-f5897649892ee504.rmeta',
    'libregex-8236425bc6c94fed.rmeta',
    'libregex_automata-f82c78a704c3867a.rmeta',
    'libregex_syntax-6400ef3a6f8cf044.rmeta',
    'librustc_abi-1c08b42cab962df1.rmeta',
    'librustc_apfloat-0b8b1c10d518735c.rmeta',
    'librustc_arena-502f890a834cfe57.rmeta',
    'librustc_ast-3a0cd5865394e403.rmeta',
    'librustc_ast_ir-60023a3c845e161a.rmeta',
    'librustc_ast_lowering-445803196fde69bb.rmeta',
    'librustc_ast_passes-63dca627e2c14b83.rmeta',
    'librustc_ast_pretty-426ddbd37e1ca2aa.rmeta',
    'librustc_attr_ir-81a20c8c1db1aedd.rmeta',
    'librustc_attr_parsing-cd5133c158bc6d15.rmeta',
    'librustc_baked_icu_data-250fb97e97d6caf8.rmeta',
    'librustc_borrowck-7d08211db29c2848.rmeta',
    'librustc_builtin_macros-0946a2385ecf9b53.rmeta',
    'librustc_codegen_llvm-12915114ce230719.rmeta',
    'librustc_codegen_ssa-286bf8b586abe1ca.rmeta',
    'librustc_const_eval-23c7c371e9400afd.rmeta',
    'librustc_crate_store-5babff38529ab14e.rmeta',
    'librustc_data_structures-1d80137008c8af41.rmeta',
    'librustc_demangle-678ff76def2fdea8.rmeta',
    'librustc_driver-62d0ff9ea62999cc.rmeta',
    'librustc_driver_impl-42427bea3c2fef32.rmeta',
    'librustc_error_codes-6f2a0e3d5ce0c8e5.rmeta',
    'librustc_error_messages-76bde75974307a13.rmeta',
    'librustc_errors-7c3b247339e0be01.rmeta',
    'librustc_expand-d83bb7a06fa206a0.rmeta',
    'librustc_expand_queries-361fa80888684b9e.rmeta',
    'librustc_feature-905fc28bb049b7ef.rmeta',
    'librustc_fs_util-910c7b3cd92f5eb1.rmeta',
    'librustc_graphviz-6e34109eac335168.rmeta',
    'librustc_hash-12985c708f2bbd42.rmeta',
    'librustc_hash-f8cb84edd0eee133.rmeta',
    'librustc_hashes-d932bc890e7c73bb.rmeta',
    'librustc_hir-37dd0a62db566859.rmeta',
    'librustc_hir_analysis-3b2788c99bfbf919.rmeta',
    'librustc_hir_id-1757151a088a43c1.rmeta',
    'librustc_hir_pretty-861f379799c900ad.rmeta',
    'librustc_hir_typeck-d178505a5c322102.rmeta',
    'librustc_incremental-38553ccf576476c6.rmeta',
    'librustc_index-ef63833fd165dd3d.rmeta',
    'librustc_infer-aacc1164325afc5b.rmeta',
    'librustc_interface-2ff20d798a9abd6d.rmeta',
    'librustc_lexer-7fe80c3aa4ddf775.rmeta',
    'librustc_lint-ae7a6da0439a993a.rmeta',
    'librustc_lint_defs-37af52475485244a.rmeta',
    'librustc_literal_escaper-b9df3697e63afe74.rmeta',
    'librustc_llvm-f8fd960a4ea24941.rmeta',
    'librustc_log-be7ce5e8c912bd16.rmeta',
    'librustc_metadata-00450ddf4718c790.rmeta',
    'librustc_middle-5f5f01726ed1ac24.rmeta',
    'librustc_mir_build-732636d9517cde45.rmeta',
    'librustc_mir_dataflow-d6001a00dd623912.rmeta',
    'librustc_mir_transform-c6d58f7d954dbf9e.rmeta',
    'librustc_monomorphize-fd9ef081a1c4c02e.rmeta',
    'librustc_next_trait_solver-3173dacfd175fb75.rmeta',
    'librustc_parse-6090b636d1a6a660.rmeta',
    'librustc_parse_format-47c4d737dd8454e3.rmeta',
    'librustc_passes-357df081c2fa9a5d.rmeta',
    'librustc_pattern_analysis-851c8e916424d121.rmeta',
    'librustc_privacy-e53bb1e6fa6758af.rmeta',
    'librustc_proc_macro-a4c77355ff7982a1.rmeta',
    'librustc_public-514c78562f08b531.rmeta',
    'librustc_public_bridge-29e588f992323394.rmeta',
    'librustc_query_impl-9c3ad765e28cf139.rmeta',
    'librustc_resolve-e390418cb2d55e9c.rmeta',
    'librustc_sanitizers-f76c44f9533648dc.rmeta',
    'librustc_serialize-56d6bfb664656a16.rmeta',
    'librustc_session-998bf1a7682b2d64.rmeta',
    'librustc_span-7b86c51b47708074.rmeta',
    'librustc_stable_hash-5468a8a67a7417ac.rmeta',
    'librustc_structures-459fbcc76147bb7b.rmeta',
    'librustc_symbol_mangling-97c1bcb19bf6969d.rmeta',
    'librustc_target-c3a1a8f4929eff15.rmeta',
    'librustc_thread_pool-0c9b125e4f7fc97b.rmeta',
    'librustc_trait_selection-2da9915e45e3ab74.rmeta',
    'librustc_traits-c13567316023575a.rmeta',
    'librustc_transmute-fbe3325aa8b2cedf.rmeta',
    'librustc_ty_utils-9a4bf8feb98d7ab1.rmeta',
    'librustc_ty_walk-5b3d3b199a667eb2.rmeta',
    'librustc_type_ir-6db587320d04942f.rmeta',
    'librustix-447676d2cec4b2de.rmeta',
    'libruzstd-16bfdd619ff81eee.rmeta',
    'libryu-8402a77c7df43bc4.rmeta',
    'libschemars-a0c05fb8f3c874ca.rmeta',
    'libscoped_tls-380ba54610567f6e.rmeta',
    'libscopeguard-b5d577446da4ffd3.rmeta',
    'libself_cell-64aaea03d081ccbf.rmeta',
    'libserde-39e573f5f4ee6819.rmeta',
    'libserde_core-b3c7d5ad77be225d.rmeta',
    'libserde_json-956226bac95eb9b6.rmeta',
    'libserde_path_to_error-4c81d665700cd118.rmeta',
    'libsha1-a75ce156c0324ca9.rmeta',
    'libsha2-5c890fb833bc3f44.rmeta',
    'libsharded_slab-9e904965d43b52cb.rmeta',
    'libshlex-02ea9f55c5b04051.rmeta',
    'libsimd_adler32-775be9bedec3c0da.rmeta',
    'libsmallvec-6ea63abd82d2503f.rmeta',
    'libstable_deref_trait-b04ee2c2e72c84e7.rmeta',
    'libstatic_assertions-4e7bc1f71b648637.rmeta',
    'libtempfile-3980a95e5b8f8e6c.rmeta',
    'libtermize-3ee9348b90d94eb8.rmeta',
    'libthin_vec-9ce95f911723779b.rmeta',
    'libthiserror-f0520974453ad331.rmeta',
    'libthorin-198e125a238baa5a.rmeta',
    'libthread_local-a242714dc265ce67.rmeta',
    'libtikv_jemalloc_sys-cfdac7d9b1b2f567.rmeta',
    'libtinystr-21f904ad3cc765f8.rmeta',
    'libtinyvec-a95333f9bc6f1014.rmeta',
    'libtinyvec_macros-fe46c03a924bdf23.rmeta',
    'libtracing-2b79bd076af687a8.rmeta',
    'libtracing_core-6777809e6fccab5d.rmeta',
    'libtracing_log-61f3bd3fe232cfef.rmeta',
    'libtracing_serde-7ac7b854c9447356.rmeta',
    'libtracing_subscriber-7d0ed8ec353c3bc0.rmeta',
    'libtracing_tree-6b505c16f222d246.rmeta',
    'libtwox_hash-0a1570914754e803.rmeta',
    'libtwox_hash-d08aa4055dc38125.rmeta',
    'libtype_map-612975825ba3bf19.rmeta',
    'libtypenum-0df59b065ef1de41.rmeta',
    'libunic_langid-d5d5e19c3e0a2baf.rmeta',
    'libunic_langid_impl-0241468a4e637638.rmeta',
    'libunic_langid_macros-20f094b871fb8a22.rmeta',
    'libunicase-77c9a7fa07b0cf01.rmeta',
    'libunicode_ident-6ea54eff541f3697.rmeta',
    'libunicode_normalization-4940a91b98393cd3.rmeta',
    'libunicode_properties-9dee71d1f0ce6a99.rmeta',
    'libunicode_script-805aa129ce622298.rmeta',
    'libunicode_security-75683b3c66edf499.rmeta',
    'libunicode_width-24ef9908d6fb079a.rmeta',
    'libutf8parse-45187078bfb87cde.rmeta',
    'libwasm_encoder-e4d99c47f2aac686.rmeta',
    'libwasmparser-01dcdc5b2a8d74db.rmeta',
    'libwriteable-d9d6da5777d16c5a.rmeta',
    'libyoke-6cf6258e4717d9ab.rmeta',
    'libzerocopy-643ca6578374b6ae.rmeta',
    'libzerofrom-dea471c1a71fec4a.rmeta',
    'libzerotrie-5476a41313149ff5.rmeta',
    'libzerovec-f532003d5093c9ea.rmeta',
))
# ROLE_TABLE_END


class MetadataError(Exception):
    """Fixed refusal without input payloads or host paths."""


@dataclass(frozen=True)
class _Profile:
    pin_schema: str
    schema: str
    filenames: frozenset[str]
    max_pins: int
    max_file: int
    max_total: int
    trust: str


def _profile(support_profile):
    if type(support_profile) is not bool:
        raise MetadataError("compiler input snapshot profile is unsupported")
    if support_profile:
        return _Profile(SUPPORT_PIN_SCHEMA, SUPPORT_SCHEMA, SUPPORT_FILENAMES,
                        MAX_SUPPORT_PINS, MAX_SUPPORT_FILE, MAX_SUPPORT_TOTAL,
                        "caller-pinned-prebuilt-compiler-support")
    return _Profile(PIN_SCHEMA, SCHEMA, FILENAMES, MAX_PINS, MAX_FILE, MAX_TOTAL,
                    "caller-pinned-prebuilt-metadata")


def _catalog(payload, *, support_profile=False):
    profile = _profile(support_profile)
    try:
        value = json.loads(payload.decode("utf-8"), object_pairs_hook=support._pairs,
                           parse_constant=support._constant, parse_float=support._constant)
        if (type(value) is not dict or set(value) != {
                "schema", "rust_version", "compiler_commit", "target", "artifact_root", "metadata"
            } or value["schema"] != profile.pin_schema or value["rust_version"] != "1.100.0"
                or value["compiler_commit"] != COMPILER_COMMIT or value["target"] != TARGET):
            raise MetadataError("compiler metadata pin profile is unsupported")
        root = value["artifact_root"]
        if (type(root) is not str or len(root) > 4096 or any(ord(char) < 32 or ord(char) == 127 for char in root)
                or not Path(root).is_absolute() or root.startswith("//") or str(Path(root)) != root
                or ".." in Path(root).parts or not Path(root).is_dir()):
            raise MetadataError("trusted compiler metadata root is unavailable")
        pins = value["metadata"]
        if type(pins) is not dict or set(pins) != profile.filenames:
            raise MetadataError("compiler metadata filename set is incomplete or unsupported")
        total = 0
        for pin in pins.values():
            if type(pin) is not dict or set(pin) != {"sha256", "length"}:
                raise MetadataError("compiler metadata pin fields are unsupported")
            support._sha(pin["sha256"])
            length = pin["length"]
            if type(length) is not int or not 0 < length <= profile.max_file:
                raise MetadataError("compiler metadata pin length is invalid")
            total += length
            if total > profile.max_total:
                raise MetadataError("compiler metadata declared total exceeds limit")
        return value
    except (UnicodeError, ValueError, RecursionError, support.SupportError):
        raise MetadataError("compiler metadata pins are not bounded strict policy") from None


@dataclass(frozen=True)
class MetadataAsset:
    filename: str
    payload: bytes


@dataclass(frozen=True)
class MetadataSnapshot:
    assets: tuple[MetadataAsset, ...]
    catalog: bytes
    schema: str = SCHEMA
    trust: str = "caller-pinned-prebuilt-metadata"

    def describe(self):
        return {"schema": self.schema, "eligibility": "not-evaluated", "capability_verdict": "not-evaluated",
                "source_binding": "not-established", "compiler_binding": "not-established",
                "trust": self.trust,
                "identity": {"sha256": hashlib.sha256(self.catalog).hexdigest(), "length": len(self.catalog)},
                "catalog": json.loads(self.catalog)}


def _snapshot(pins, *, support_profile):
    profile = _profile(support_profile)
    try:
        _, payload = _read_identity(Path(pins), profile.max_pins, collect=True)
        value = _catalog(payload, support_profile=support_profile)
        assets, records, total = [], [], 0
        for filename, pin in sorted(value["metadata"].items()):
            # Only reviewed fixed leaf names are joined to the trusted root.
            # The shared reader pins every ancestor by descriptor and refuses
            # aliases/changes. Immutable multi-file staging is still a premise.
            identity, source = _read_identity(
                Path(value["artifact_root"]) / filename,
                min(profile.max_file, pin["length"], profile.max_total - total), collect=True
            )
            if identity != pin or not source:
                raise MetadataError("compiler metadata byte identity differs")
            total += identity["length"]
            assets.append(MetadataAsset(filename, source))
            records.append({"file": filename, **identity})
    except (CandidateError, OSError, ValueError, TypeError):
        raise MetadataError("trusted compiler metadata snapshot refused") from None
    catalog = support._canonical({"schema": profile.schema, "rust_version": "1.100.0",
                                  "compiler_commit": COMPILER_COMMIT, "target": TARGET, "metadata": records})
    return MetadataSnapshot(tuple(assets), catalog, profile.schema, profile.trust)


def snapshot_compiler_metadata(pins):
    return _snapshot(pins, support_profile=False)


def snapshot_compiler_support(pins):
    return _snapshot(pins, support_profile=True)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pins", required=True, help="caller-trusted expected metadata pin record")
    parser.add_argument("--support", action="store_true", help="select the separate trusted build-support profile")
    args = parser.parse_args(argv)
    try:
        reader = snapshot_compiler_support if args.support else snapshot_compiler_metadata
        result = reader(args.pins).describe()
    except MetadataError as error:
        print(json.dumps({"schema": SUPPORT_SCHEMA if args.support else SCHEMA,
                          "eligibility": "not-evaluated", "capability_verdict": "not-evaluated",
                          "compiler_binding": "not-established", "source_binding": "not-established",
                          "status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
