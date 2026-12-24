from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(SCRIPTS_DIR))

import typescript_tsconfig_portability as portability


def write_json(path: Path, value: object) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


class TypeScriptTsconfigPortabilityTests(unittest.TestCase):
    def make_project(
        self,
        root: Path,
        name: str,
        *,
        extends_shared: bool = True,
        compiler_options: dict[str, object] | None = None,
        config_fields: dict[str, object] | None = None,
        dev_dependencies: dict[str, str] | None = None,
        locked_dev_dependencies: dict[str, str] | None = None,
        locked_node_version: str | None = None,
        typescript_version: str = "5.7.3",
    ) -> Path:
        project = root / "code" / "packages" / "typescript" / name
        manifest: dict[str, object] = {
            "name": f"@coding-adventures/{name}",
            "scripts": {"build": "tsc"},
        }
        if dev_dependencies is not None:
            manifest["devDependencies"] = dev_dependencies
        write_json(
            project / "package.json",
            manifest,
        )
        config: dict[str, object] = {}
        if extends_shared:
            config["extends"] = "../tsconfig.base.json"
        if compiler_options is not None:
            config["compilerOptions"] = compiler_options
        if config_fields is not None:
            config.update(config_fields)
        write_json(project / "tsconfig.json", config)
        lock_root_dependencies = {"typescript": "^5.5.0"}
        if locked_dev_dependencies is not None:
            lock_root_dependencies.update(locked_dev_dependencies)
        elif dev_dependencies is not None:
            lock_root_dependencies.update(dev_dependencies)
        lock_packages: dict[str, object] = {
            "": {"devDependencies": lock_root_dependencies},
            "node_modules/typescript": {"version": typescript_version},
        }
        if locked_node_version is not None:
            lock_packages["node_modules/@types/node"] = {
                "version": locked_node_version
            }
        write_json(
            project / "package-lock.json",
            {"lockfileVersion": 3, "packages": lock_packages},
        )
        return project

    def make_shared_base(self, root: Path, root_dir: str, out_dir: str) -> None:
        write_json(
            root / "code" / "packages" / "typescript" / "tsconfig.base.json",
            {"compilerOptions": {"rootDir": root_dir, "outDir": out_dir}},
        )

    def test_rejects_relative_paths_in_extendable_base(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "src", "dist")
            self.make_project(root, "inherits-paths")

            summary = portability.audit_repository(root)

            self.assertEqual(
                [issue.code for issue in summary.issues],
                ["SHARED_PATH_NOT_PORTABLE", "SHARED_PATH_NOT_PORTABLE"],
            )
            with self.assertRaises(portability.PortabilityError):
                portability.validate_repository(root)

    def test_accepts_config_dir_templates_and_counts_inheritors(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "${configDir}/src", "${configDir}/dist")
            self.make_project(root, "inherits-paths")

            summary = portability.validate_repository(root)

            self.assertEqual(summary.total_projects, 1)
            self.assertEqual(summary.shared_projects, 1)
            self.assertEqual(summary.inherited_root_dir, 1)
            self.assertEqual(summary.inherited_out_dir, 1)
            self.assertEqual(summary.locked_compilers, 1)

    def test_explicit_child_paths_remain_authoritative(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "${configDir}/src", "${configDir}/dist")
            self.make_project(
                root,
                "local-layout",
                compiler_options={"rootDir": ".", "outDir": "artifacts"},
            )

            summary = portability.validate_repository(root)

            self.assertEqual(summary.shared_projects, 1)
            self.assertEqual(summary.inherited_root_dir, 0)
            self.assertEqual(summary.inherited_out_dir, 0)

    def test_rejects_checked_in_compiler_older_than_config_dir(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "${configDir}/src", "${configDir}/dist")
            self.make_project(root, "old-compiler", typescript_version="5.4.5")

            summary = portability.audit_repository(root)

            self.assertEqual(
                [issue.code for issue in summary.issues], ["TYPESCRIPT_TOO_OLD"]
            )

    def test_rejects_emit_capable_standalone_config_without_out_dir(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "${configDir}/src", "${configDir}/dist")
            self.make_project(root, "standalone", extends_shared=False)

            summary = portability.audit_repository(root)

            self.assertEqual(summary.total_projects, 1)
            self.assertEqual(summary.shared_projects, 0)
            self.assertEqual(summary.inherited_root_dir, 0)
            self.assertEqual(summary.inherited_out_dir, 0)
            self.assertEqual(summary.standalone_emit_projects, 1)
            self.assertEqual(summary.isolated_standalone_projects, 0)
            self.assertEqual(
                [(issue.code, issue.path) for issue in summary.issues],
                [
                    (
                        "STANDALONE_OUTPUT_NOT_ISOLATED",
                        "code/packages/typescript/standalone/tsconfig.json",
                    )
                ],
            )

    def test_accepts_type_check_only_standalone_config(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "${configDir}/src", "${configDir}/dist")
            self.make_project(
                root,
                "type-check-only",
                extends_shared=False,
                compiler_options={"noEmit": True},
            )

            summary = portability.validate_repository(root)

            self.assertEqual(summary.standalone_emit_projects, 0)
            self.assertEqual(summary.isolated_standalone_projects, 0)

    def test_accepts_isolated_standalone_output(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "${configDir}/src", "${configDir}/dist")
            self.make_project(
                root,
                "isolated-output",
                extends_shared=False,
                compiler_options={"outDir": "dist"},
            )

            summary = portability.validate_repository(root)

            self.assertEqual(summary.standalone_emit_projects, 1)
            self.assertEqual(summary.isolated_standalone_projects, 1)

    def test_rejects_default_inputs_outside_effective_root(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "${configDir}/src", "${configDir}/dist")
            project = self.make_project(root, "unbounded-inputs")
            (project / "src").mkdir()
            (project / "src" / "index.ts").write_text("export {};\n", encoding="utf-8")
            (project / "tests").mkdir()
            (project / "tests" / "index.test.ts").write_text(
                "export {};\n", encoding="utf-8"
            )

            summary = portability.audit_repository(root)

            self.assertEqual(
                [(issue.code, issue.path) for issue in summary.issues],
                [
                    (
                        "INPUT_BOUNDARY_MISSING",
                        "code/packages/typescript/unbounded-inputs/tsconfig.json",
                    )
                ],
            )
            self.assertEqual(summary.rooted_projects, 1)
            self.assertEqual(summary.bounded_root_projects, 0)
            self.assertEqual(summary.unbounded_root_projects, 1)
            self.assertEqual(summary.outside_root_inputs, 1)

    def test_accepts_source_include_with_tests_outside_root(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "${configDir}/src", "${configDir}/dist")
            project = self.make_project(
                root,
                "bounded-inputs",
                config_fields={"include": ["src"]},
            )
            (project / "src").mkdir()
            (project / "src" / "index.ts").write_text("export {};\n", encoding="utf-8")
            (project / "tests").mkdir()
            (project / "tests" / "index.test.ts").write_text(
                "export {};\n", encoding="utf-8"
            )

            summary = portability.validate_repository(root)

            self.assertEqual(summary.rooted_projects, 1)
            self.assertEqual(summary.bounded_root_projects, 1)
            self.assertEqual(summary.unbounded_root_projects, 0)
            self.assertEqual(summary.outside_root_inputs, 0)

    def test_rejects_node_apis_without_direct_dev_provider(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "${configDir}/src", "${configDir}/dist")
            project = self.make_project(root, "node-user")
            (project / "src").mkdir()
            (project / "src" / "index.ts").write_text(
                """
export { readFile } from "node:fs";
const path = await import("path");
const url = require("url");
process.cwd();
Buffer.from("value");
const env: NodeJS.ProcessEnv = process.env;
console.log(__dirname, __filename, path, url, env);
""".lstrip(),
                encoding="utf-8",
            )

            summary = portability.audit_repository(root)

            self.assertEqual(
                [(issue.code, issue.path) for issue in summary.issues],
                [
                    (
                        "NODE_TYPES_NOT_OWNED",
                        "code/packages/typescript/node-user/package.json",
                    )
                ],
            )
            self.assertEqual(summary.node_api_projects, 1)
            self.assertEqual(summary.node_provider_projects, 0)
            self.assertEqual(summary.missing_node_provider_projects, 1)

    def test_accepts_direct_node_provider_with_synchronized_lock(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "${configDir}/src", "${configDir}/dist")
            project = self.make_project(
                root,
                "owned-node-types",
                dev_dependencies={"@types/node": "^22.0.0"},
                locked_node_version="22.19.18",
            )
            (project / "src").mkdir()
            (project / "src" / "index.ts").write_text(
                'import { readFile } from "node:fs";\nexport { readFile };\n',
                encoding="utf-8",
            )

            summary = portability.validate_repository(root)

            self.assertEqual(summary.node_api_projects, 1)
            self.assertEqual(summary.node_provider_projects, 1)
            self.assertEqual(summary.missing_node_provider_projects, 0)
            self.assertEqual(summary.stale_node_provider_locks, 0)
            self.assertEqual(summary.node_lock_exemptions, 0)

    def test_accepts_the_reviewed_native_napi_lock_exception(self) -> None:
        # The repository's exception list is empty since matrix-rust-napi
        # started committing its lock, so the test supplies its own entry to
        # keep the mechanism itself covered.
        exceptions = {
            Path("code/packages/typescript/matrix-rust-napi"): "test fixture",
        }
        with mock.patch.object(portability, "NODE_LOCK_EXCEPTIONS", exceptions), \
                tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "${configDir}/src", "${configDir}/dist")
            project = self.make_project(
                root,
                "matrix-rust-napi",
                dev_dependencies={"@types/node": "^20.0.0"},
            )
            (project / "package-lock.json").unlink()
            (project / ".gitignore").write_text(
                "package-lock.json\n", encoding="utf-8"
            )
            (project / "src").mkdir()
            (project / "src" / "index.ts").write_text(
                'import { createRequire } from "node:module";\n'
                "export { createRequire };\n",
                encoding="utf-8",
            )

            summary = portability.validate_repository(root)

            self.assertEqual(summary.node_api_projects, 1)
            self.assertEqual(summary.node_provider_projects, 1)
            self.assertEqual(summary.stale_node_provider_locks, 0)
            self.assertEqual(summary.node_lock_exemptions, 1)

    def test_ignores_node_words_in_comments_strings_and_properties(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "${configDir}/src", "${configDir}/dist")
            project = self.make_project(root, "browser-only")
            (project / "src").mkdir()
            (project / "src" / "index.ts").write_text(
                """
// process.cwd(); import "node:fs";
const prose = 'require("path") and Buffer.from("value")';
const worker = { process() { return prose; }, Buffer: prose };
worker.process();
console.log(worker.Buffer);
""".lstrip(),
                encoding="utf-8",
            )

            summary = portability.validate_repository(root)

            self.assertEqual(summary.node_api_projects, 0)
            self.assertEqual(summary.missing_node_provider_projects, 0)

    def test_checks_template_expressions_but_ignores_template_prose(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "${configDir}/src", "${configDir}/dist")
            project = self.make_project(root, "template-node-user")
            (project / "src").mkdir()
            (project / "src" / "index.ts").write_text(
                """
const prose = `process.cwd() and require(\"node:fs\")`;
const nested = `outer ${{ path: `${process.cwd()}` }.path}`;
console.log(prose, nested);
""".lstrip(),
                encoding="utf-8",
            )

            summary = portability.audit_repository(root)

            self.assertEqual(summary.node_api_projects, 1)
            self.assertEqual(summary.missing_node_provider_projects, 1)

    def test_rejects_node_provider_with_stale_lock_metadata(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            self.make_shared_base(root, "${configDir}/src", "${configDir}/dist")
            project = self.make_project(
                root,
                "stale-node-lock",
                dev_dependencies={"@types/node": "^22.0.0"},
                locked_dev_dependencies={},
            )
            (project / "src").mkdir()
            (project / "src" / "index.ts").write_text(
                'import "node:fs";\n', encoding="utf-8"
            )

            summary = portability.audit_repository(root)

            self.assertEqual(
                [(issue.code, issue.path) for issue in summary.issues],
                [
                    (
                        "NODE_TYPES_LOCK_MISMATCH",
                        "code/packages/typescript/stale-node-lock/package-lock.json",
                    )
                ],
            )
            self.assertEqual(summary.node_api_projects, 1)
            self.assertEqual(summary.node_provider_projects, 1)
            self.assertEqual(summary.stale_node_provider_locks, 1)

    def test_repository_contract_is_portable(self) -> None:
        summary = portability.validate_repository(REPO_ROOT)

        # Project inventory: +1 for code/packages/typescript/script-ductus, the handwriting
        # modules extracted out of language-ladder so the book pipeline can
        # reach them. A new TypeScript project is a new row here by
        # construction; the count is the contract that says so out loud.
        # +1: path-raster, the scanline rasterizer P2D08 specifies.
        # +1: chief-of-staff-channel-crypto, the portable D18F message profile.
        # +1: chief-of-staff-channel-store, the durable D18P profile.
        # +1: chief-of-staff-channel-epoch-activation, the D18T coordinator.
        # +1: canonical-cbor, the native CBR01 encoder/decoder lane.
        # +1: forme-theme-classless, the reusable resolved Style IR theme.
        # +1: forme-resolve-asset-refs-fs, the source-safe asset reference lane.
        # +1: forme-load-assets-fs, the canonical-contained Asset IR loader.
        # +1: forme-cli, the shared-config headless project driver.
        # +1: forme-dev-server, the in-memory live-preview boundary.
        # +1: forme-deploy-runner-core, the capability-free deployment planner.
        # +1: der-tlv, the standalone portable DER framing lane.
        # +1: der-asn1, the portable typed ASN.1 DER value lane.
        # +1: x509-extension, the portable generic RFC 5280 Extension lane.
        # +1: forme-deploy-runner-fs-adapter, the atomic publication boundary.
        # +1: forme-deploy-runner-github-pages-adapter, the hosted publication
        # boundary over GitHub's Git Data API.
        # +1: forme-plugin-host, the FM02 subprocess wire and mediation boundary.
        # +1: forme-plugin-installer-core, the FM02 atomic install boundary.
        # +1: forme-plugin-runner-ts, the FM02 TypeScript SDK boundary.
        # +1: forme-plugin-runner-conformance, the reusable FM02 runner suite.
        # +4: forme-sandbox-core plus the Linux, macOS, and Windows native
        # launcher packages that close FM02's operating-system boundary.
        # +1: forme-interactivity-ir, the bounded FM05 data contract.
        # +1: forme-authoring-core, the durable FM09 project/session boundary.
        # +1: forme-authoring-editor, the accessible FM09 React editor boundary.
        # +1: forme-authoring-preview, the exact FM09 pipeline preview boundary.
        # +1: forme-authoring-publish, the exact FM09 reviewed publication boundary.
        # +1: forme-authoring-shell, the capability-free FM09 product composer.
        # +1: forme-shell-desktop, the native FM09 macOS product host.
        # -1: the standalone checklist-app was retired; checklists live in
        # Trestle (mosaic-pkg-checklist).
        # +1: neural-framework, the standalone no-emit NN37 training lane.
        # +1: test-bootstrap, the TF01a zero-dependency Level 0 harness and test runner.
        # +1: sat-solver, the VER09a zero-dependency Level 3 CDCL SAT solver package.
        # +1: warrant-compiler, the VER04g zero-dependency Level 1 Warrant compiler package.
        # +1: pbt, the VER05 zero-dependency Level 2 property-based testing package.
        # +1: fuzz, the VER06 zero-dependency Level 2 coverage-guided fuzz engine package.
        # +1: test-matchers, the VER01 zero-dependency Level 1 matchers and assertions package.
        # +1: hamurabi, the GAME01 isolated standalone simulation package.
        # +1: ca-capability-analyzer, the TS static capability & VER15 CWE analyzer package.
        # +4: dsp-complex, dsp-fft, dsp-dct, dsp-filters (DSP-W4-D1 standalone packages).
        # +1: oscillator, the OSC00 isolated standalone waveform & sampler package.
        # +3: dsp-conv, dsp-stft, dsp-wavelets (DSP-W4-D2 standalone packages).
        # +2: musical-instruments and percussion-kit (MUS-W3-B standalone packages).
        # +1: lunar-lander, the GAME02 isolated standalone simulation package.
        # +2: music-machine-web and music-machine-node (MUS-W3-C standalone packages).
        # +1: music-analysis (MUS-W5-B2 isolated standalone package).
        # +1: game-clock, the GAME10 TypeScript clock contract port.
        # +1: game-input-frame, a shared-config project with explicit src/dist
        # roots; Node APIs are confined to tests and do not enter shipped src.
        # +1: nand-flash, the DB01 logical SLC media leaf. It inherits the shared paths.
        # +1: hdd-simulator, the DB02 deterministic HDD leaf, with explicit src/dist roots.
        # +1: unix-history-simulator, the reusable First Edition Unix kernel model.
        # +1: unix-history-simulator browser program, which exercises shared
        # trace fixtures through the simulator's public API.
        # +2: rank-statistics and microbenchmark, the VER07c/VER07f TypeScript
        # packages with explicit src/dist roots.
        # -4 shared_projects: note-frequency, audio-device-sink, pcm-audio, and
        # web-audio-sink migrated from tsconfig.base.json to standalone configs
        # (TS-W7-A; total_projects unchanged because they already had build scripts).
        # -3 shared_projects: wave, analog-waveform, and discrete-waveform
        # migrated from tsconfig.base.json to standalone configs (PHY-W8-E).
        # +1: os-architecture-simulator is a standalone noEmit semantic package.
        # +1: rank-statistics is the deterministic MB02 TypeScript foundation.
        # Its shared compiler configuration adds one inherited rootDir and outDir.
        # +1: riscv-core-adapter is a bounded shared-config RV32I package.
        # +1: historical-web is the HWEB04 TypeScript profile package with
        # standalone TypeScript configuration and a pinned package lockfile.
        # +6: daw-envelope-lfo, daw-mixer, midi-core, daw-timeline,
        # daw-eq-dynamics, and daw-time-fx (PAR-W15-C DAW01-DAW06 standalone
        # packages with pinned lockfiles and isolated dist output).
        # +7: synth-subtractive, synth-fm-wavetable, synth-physical-granular,
        # indian-music-theory, indian-plucked-drone, indian-wind-bowed-reed,
        # and indian-percussion (PAR-W15-D standalone packages).
        # +1: loss-functions added a standalone TypeScript `build` script when
        # migrating off Jest onto @coding-adventures/test-bootstrap.
        # +1: TypeScript microbenchmark is a standalone package.
        # +1: document-ast-sanitizer added a shared TypeScript `build` script
        # and `tsconfig.json` extending `../tsconfig.base.json` when migrating
        # off Vitest onto @coding-adventures/test-bootstrap.
        # +1: aes-modes added a standalone TypeScript `build` script when
        # migrating off Vitest onto @coding-adventures/test-bootstrap.
        # +1: board-vm-client is a compiled package extending the shared config.
        client_manifest_path = REPO_ROOT / "code/packages/typescript/board-vm-client/package.json"
        client_manifest = json.loads(client_manifest_path.read_text(encoding="utf-8"))
        self.assertEqual(client_manifest["name"], "@coding-adventures/board-vm-client")
        self.assertIn("build", client_manifest["scripts"])
        self.assertTrue((client_manifest_path.parent / "tsconfig.json").is_file())
        # +1: mermaid-diagram-image is a compiled package extending the shared
        # config (it sets its own rootDir/outDir, so the inherited counts hold).
        # +1: forme-style-lattice (FM04 9.7) is another such package.
        # +1: daw-studio-web is a standalone DAW07 studio session & browser host package.
        # +1: capability-ts-generator owns a standalone, isolated compiler config.
        # +1: monotonic-time-source-contracts is a standalone compiled emitter
        # with its own compiler lock; its production source adds no Node API.
        # +3: audio-edit-core, audio-time-pitch, and audio-restoration (PAR-W20-C)
        # are standalone TypeScript audio packages.
        # +3: audio-spectral-editor, audio-mastering-fx, and audio-containers
        # (PAR-W20-D AUD04-AUD06 standalone packages).
        # +4: PAR-W20-F packages (audio-waveform-peaks, audio-routing-graph,
        # audio-midi-editing, audio-project-bundle) own standalone isolated configs.
        self.assertEqual(summary.total_projects, 561)
        self.assertEqual(summary.shared_projects, 313)
        self.assertEqual(summary.inherited_root_dir, 139)
        self.assertEqual(summary.inherited_out_dir, 142)
        adapter_config_path = (
            REPO_ROOT / "code/packages/typescript/riscv-core-adapter/tsconfig.json"
        )
        adapter_config = json.loads(adapter_config_path.read_text(encoding="utf-8"))
        self.assertTrue(
            portability._extends_shared_base(
                REPO_ROOT, adapter_config_path, adapter_config
            )
        )
        self.assertTrue(portability._has_input_boundary(adapter_config))
        self.assertEqual(
            portability._effective_root_dir(
                REPO_ROOT,
                adapter_config_path,
                adapter_config,
                portability._compiler_options(adapter_config),
            ),
            (adapter_config_path.parent / "src").resolve(),
        )
        # forme-authoring-core, forme-authoring-editor,
        # forme-authoring-preview, forme-authoring-publish, and
        # forme-authoring-shell are isolated standalone emitters, adding five
        # to both standalone inventories; hamurabi adds one more.
        # +1: ca-capability-analyzer is an isolated standalone emitter.
        # +4: dsp-complex, dsp-fft, dsp-dct, dsp-filters are isolated standalone emitters.
        # +1: oscillator is an isolated standalone emitter.
        # +3: dsp-conv, dsp-stft, dsp-wavelets are isolated standalone emitters.
        # +2: musical-instruments and percussion-kit are isolated standalone emitters.
        # +1: lunar-lander is an isolated standalone emitter.
        # +2: music-machine-web and music-machine-node are isolated standalone emitters.
        # +1: music-analysis is an isolated standalone emitter.
        # +4: note-frequency, audio-device-sink, pcm-audio, and web-audio-sink
        # are isolated standalone emitters (TS-W7-A).
        # +3: wave, analog-waveform, and discrete-waveform are isolated
        # standalone emitters (PHY-W8-E).
        # +1: TypeScript microbenchmark is a standalone emitter.
        # +1: historical-web has an isolated TypeScript output configuration.
        # +6: daw-envelope-lfo, daw-mixer, midi-core, daw-timeline,
        # daw-eq-dynamics, and daw-time-fx are isolated standalone emitters
        # (PAR-W15-C).
        # +7: PAR-W15-D packages (SYN01-SYN03, IND01-IND04) are isolated
        # standalone emitters.
        # +1: loss-functions is an isolated standalone emitter (`outDir: ./dist`).
        # +1: eniac is an isolated standalone emitter (`outDir: dist`) after
        # migrating off vitest onto @coding-adventures/test-bootstrap.
        # +1: TypeScript microbenchmark is an isolated standalone emitter.
        # +1: aes-modes is an isolated standalone emitter (`outDir: ./dist`).
        # +1: daw-studio-web is an isolated standalone emitter (`outDir: dist`).
        # +1: capability-ts-generator keeps all emitted source under dist/.
        # +3: audio-edit-core, audio-time-pitch, and audio-restoration are
        # isolated standalone emitters (`outDir: dist`, PAR-W20-C).
        # +3: audio-spectral-editor, audio-mastering-fx, and audio-containers
        # are isolated standalone emitters (PAR-W20-D).
        # +4: PAR-W20-F packages (audio-waveform-peaks, audio-routing-graph,
        # audio-midi-editing, audio-project-bundle) are isolated standalone emitters (`outDir: dist`).
        self.assertEqual(summary.standalone_emit_projects, 215)
        self.assertEqual(summary.isolated_standalone_projects, 215)
        self.assertEqual(summary.unbounded_root_projects, 0)
        self.assertEqual(summary.outside_root_inputs, 0)
        # 94: +1 for script-ductus. Nothing the package SHIPS touches a Node
        # API -- it takes fonts as an ArrayBuffer and returns plain objects --
        # but its tests read the shipped .ttf files off disk to check authored
        # pen paths against the real glyph outlines, which is the whole point
        # of the package. Tests are compiler input, so the classification is
        # correct and `@types/node` is owned directly rather than inherited.
        # +1: chief-of-staff-channel-store reads the shared fixture in tests.
        # -31: the runtime-grammar-loading fix removed every readFileSync +
        # fileURLToPath/dirname/join(fs/path/url) disk-path lookup from 31
        # lexer/parser packages (algol, brainfuck, csharp, css-parser,
        # dartmouth-basic, dot-parser, haskell, java, javascript, json,
        # lisp, nib, python, ruby, starlark, toml-lexer, typescript, xml).
        # They now import a pre-compiled `_grammar.ts` module instead, so
        # they no longer touch any Node builtin API at all.
        # +1: forme-resolve-asset-refs-fs resolves paths and reads identity
        # sidecars through the Node filesystem API.
        # +1: forme-load-assets-fs resolves canonical paths and reads bytes.
        # +1: forme-cli reads its declarative CLI specification from disk.
        # +1: forme-dev-server owns the Node HTTP listener.
        # -1: parser trace diagnostics now use a browser-safe console fallback
        # and access process only through globalThis, so the package no longer
        # requires ambient Node types in its compiler inputs.
        # +1: VisiCalc's interaction tests read the real WASM engine bundle.
        # +1: spice-netlist-parser owns its executable CLI and bundles it with
        # esbuild; the entrypoint reads a deck from stdin and writes canonical
        # JSON to stdout, so its direct Node types are part of the package's
        # portable compiler contract.
        # +1: forme-orchestrator resolves a null concurrency setting through
        # Node's availableParallelism API while retaining an explicit runtime
        # fallback for hosts that report no usable count.
        # +1: forme-deploy-runner-core hashes verified publication snapshots.
        # +1: forme-deploy-runner-fs-adapter owns its filesystem transaction.
        # +1: forme-deploy-runner-github-pages-adapter encodes verified bytes
        # and ownership manifests through the Node Buffer API.
        # +1: forme-plugin-host owns subprocess streams, bounded wire buffers,
        # cryptographic hashes, temporary directories, and discovery paths.
        # +1: forme-plugin-installer-core owns its atomic filesystem transaction.
        # +1: forme-plugin-runner-ts owns bounded Node stream and Buffer framing.
        # +1: forme-plugin-runner-conformance owns subprocess test fixtures.
        # +4: the sandbox core and OS packages own Node process, stream, path,
        # filesystem, platform, and native-build orchestration APIs.
        # +1: forme-interactivity-ir uses Node's non-trapping Proxy detector
        # before reflecting over hostile validation input.
        # +1: forme-render-static uses the same detector for hostile
        # interactivity composition and reviewed module-map config.
        # +1: forme-authoring-preview uses the same detector before bounded
        # enumeration of hostile pipeline output tables.
        # +1: forme-authoring-publish owns canonical manifest hashing.
        # +1: forme-shell-desktop uses Node APIs in its build and test inputs.
        # -1: the retired checklist-app (its Electron shell used Node APIs).
        # +1: neural-framework reads fixtures and checkpoint stdin in tests/CLI.
        # +1: ca-capability-analyzer reads TypeScript packages off disk via Node APIs.
        # +1: microbenchmark's shipped CLI/collector uses Node APIs in src.
        # +1: os-architecture-simulator uses node:test and node:assert in its inline tests; shipped src stays Node-API-free.
        # -1: chief-of-staff-channel-store moved tests/**/*.ts into tsconfig.test.json
        # so tsconfig.json emits dist/index.js from src/ only.
        # +1: unix-history-simulator reads its shared JSON fixture via Node fs/path/url APIs in tests; shipped src stays Node-API-free.
        # +1: board-vm-client's Node TCP adapter and node:test suite use Node APIs.
        # -1: sql-csv-source reads tables through an injected CsvTableReader
        # instead of node:fs, so neither src nor tests use Node APIs.
        # +1: test-bootstrap's never-pass mode imports node:async_hooks.
        self.assertEqual(summary.node_api_projects, 92)
        # +1: script-ductus owns `@types/node` directly, because its tests
        # read the shipped fonts off disk to verify the pen paths.
        # +1: chief-of-staff-channel-store owns the test-only Node provider.
        # -31: see node_api_projects -- a project can only be a node
        # provider if it's a node API project, so the same 31 packages drop
        # out of both counts together.
        # +1: forme-resolve-asset-refs-fs owns its Node provider directly.
        # +1: forme-load-assets-fs owns its Node provider directly.
        # +1: forme-cli owns its runtime and test Node provider directly.
        # +1: forme-dev-server owns its runtime and test Node provider.
        # -1: see node_api_projects -- parser no longer needs a Node provider.
        # +1: VisiCalc owns the Node types used by its interaction tests.
        # +1: spice-netlist-parser owns the Node types used by its CLI bundle.
        # +1: forme-orchestrator directly owns the Node types used by its
        # hardware-concurrency default.
        # +1: forme-deploy-runner-core owns the Node crypto type provider.
        # +1: forme-deploy-runner-fs-adapter owns its Node filesystem provider.
        # +1: forme-deploy-runner-github-pages-adapter owns its Node Buffer
        # provider for binary Git blob transport.
        # +1: forme-plugin-host owns its Node process, stream, crypto,
        # filesystem, path, OS, and test-fixture type provider.
        # +1: forme-plugin-installer-core owns its Node filesystem provider.
        # +1: forme-plugin-runner-ts owns its Node stream and Buffer provider.
        # +1: forme-plugin-runner-conformance owns its Node process provider.
        # +4: each sandbox package directly owns its Node type provider.
        # +1: forme-interactivity-ir owns the Node util type provider.
        # +1: forme-render-static owns the Node util type provider.
        # +1: forme-authoring-preview owns the Node util type provider.
        # +1: forme-authoring-publish owns the Node crypto type provider.
        # +1: forme-shell-desktop directly owns its Node test/build provider.
        # -1: the retired checklist-app (its Electron shell used Node APIs).
        # +1: neural-framework directly owns its test/CLI Node type provider.
        # +1: ca-capability-analyzer owns `@types/node` directly.
        # +1: microbenchmark directly owns its shipped CLI/collector Node types.
        # +1: os-architecture-simulator directly owns @types/node for those test compiler inputs.
        # -1: see node_api_projects -- chief-of-staff-channel-store moved tests/**/*.ts
        # into tsconfig.test.json (shipped src uses no Node APIs).
        # +1: unix-history-simulator directly owns @types/node for its test fixture reader.
        # +1: board-vm-client owns its Node compiler types for the TCP adapter.
        # -1: see node_api_projects -- sql-csv-source no longer uses Node APIs.
        # +1: test-bootstrap owns @types/node for that import.
        self.assertEqual(summary.node_provider_projects, 92)
        self.assertEqual(summary.missing_node_provider_projects, 0)
        self.assertEqual(summary.stale_node_provider_locks, 0)
        # 0: matrix-rust-napi's lock exemption is retired; it commits a lock.
        self.assertEqual(summary.node_lock_exemptions, 0)
        # +1: script-ductus owns `@types/node` directly, because its tests
        # read the shipped fonts off disk to verify the pen paths.
        # +1: path-raster, the scanline rasterizer P2D08 specifies.
        # +1: chief-of-staff-channel-crypto locks its standalone compiler.
        # +1: chief-of-staff-channel-store locks its standalone compiler.
        # +1: chief-of-staff-channel-epoch-activation locks its compiler.
        # +3: json-serializer, json-value, and starlark-ast-to-bytecode-
        # compiler (downstream consumers exercised while verifying the
        # runtime-grammar-loading fix) had no package-lock.json committed
        # before; running `npm install` to test them produced one.
        # +1: canonical-cbor locks the shared TypeScript compiler toolchain.
        # +1: forme-theme-classless locks its standalone compiler toolchain.
        # +1: forme-resolve-asset-refs-fs locks its compiler toolchain.
        # +1: forme-load-assets-fs locks its compiler toolchain.
        # +1: forme-cli locks its compiler and shared CLI Builder graph.
        # +1: forme-dev-server locks its compiler and test runner.
        # +1: the TypeScript build tool locks the compiler that now gates its
        # generic BUILD front before coverage.
        # +3: hkdf, ed25519, and x25519 lock the TypeScript prerequisites
        # shared by the D18 conformance lanes.
        # +1: VisiCalc now commits its compiler and test dependency lockfile.
        # +1: forme-deploy-runner-core commits its compiler and test lockfile.
        # +1: der-tlv commits its compiler and test dependency lockfile.
        # +1: der-asn1 commits its compiler and test dependency lockfile.
        # +1: x509-extension commits its compiler and test dependency lockfile.
        # +1: forme-deploy-runner-fs-adapter locks its compiler and test graph.
        # +1: forme-deploy-runner-github-pages-adapter locks its compiler and
        # test graph.
        # +1: forme-plugin-host locks its compiler and cross-process test graph.
        # +1: forme-plugin-installer-core locks its compiler and test graph.
        # +1: forme-plugin-runner-ts locks its compiler and conformance graph.
        # +1: forme-plugin-runner-conformance locks its compiler and test graph.
        # +4: the sandbox core and OS packages lock their compiler/test graphs.
        # +1: forme-interactivity-ir locks its compiler and test graph.
        # +1: forme-authoring-core locks its compiler and test graph.
        # +1: forme-authoring-editor locks its React compiler and browser tests.
        # +1: forme-authoring-preview locks its compiler and lifecycle tests.
        # +1: forme-authoring-publish locks its compiler and lifecycle tests.
        # +1: forme-authoring-shell locks its React compiler and lifecycle tests.
        # +1: forme-shell-desktop locks its React, Tauri, and test toolchain.
        # -1: the retired checklist-app took its lockfile with it.
        # +1: neural-framework locks its standalone compiler and test graph.
        # +1: test-bootstrap locks its standalone compiler and test graph.
        # +1: sat-solver locks its standalone compiler.
        # +1: warrant-compiler locks its standalone compiler.
        # +1: pbt locks its standalone compiler.
        # +1: fuzz locks its standalone compiler.
        # +1: test-matchers locks its standalone compiler.
        # +1: warrant-corpus (WD-102) locks its standalone compiler and test
        # toolchain. It has no `build` script (it is TypeScript run by Node's
        # type stripping and checked with `tsc --noEmit`), so it is not one of
        # the compiled projects counted above, but its lock is.
        # +13: the dependency-pinning work committed locks for affine2d,
        # arc2d, bezier2d, deflate, matrix-rust-napi, point2d, progress-bar,
        # rpc, starlark-vm, tree-set, twig-vscode, hash-breaker and parrot.
        # +1: hamurabi locks its standalone compiler and test toolchain.
        # +1: ca-capability-analyzer locks its standalone compiler.
        # +4: dsp-complex, dsp-fft, dsp-dct, dsp-filters lock their standalone compiler.
        # +1: oscillator locks its standalone compiler.
        # +3: dsp-conv, dsp-stft, dsp-wavelets lock their standalone compiler.
        # +2: musical-instruments and percussion-kit lock their standalone compiler.
        # +1: lunar-lander locks its standalone compiler and test toolchain.
        # +2: music-machine-web and music-machine-node lock their standalone compiler.
        # +1: music-analysis locks its standalone compiler.
        # +1: game-clock locks its standalone compiler and test toolchain.
        # +1: game-input-frame locks its shared compiler and test toolchain.
        # +1: nand-flash locks its shared compiler and test toolchain.
        # +1: hdd-simulator locks its compiler, Node test types, and Vitest.
        # +1: unix-history-simulator locks its standalone compiler and test graph.
        # +1: the browser program locks its standalone compiler and test graph.
        # +2: TypeScript rank-statistics and microbenchmark lock their compiler
        # and test toolchains.
        # +1: os-architecture-simulator locks its standalone TypeScript compiler.
        # +1: rank-statistics locks its standalone compiler and test graph.
        # +1: historical-web locks its standalone compiler and local test harness.
        # +1: riscv-core-adapter locks its shared compiler and test toolchain.
        # +6: daw-envelope-lfo, daw-mixer, midi-core, daw-timeline,
        # daw-eq-dynamics, and daw-time-fx lock their standalone compilers
        # and test-bootstrap graphs (PAR-W15-C).
        # +7: PAR-W15-D packages (synth-subtractive, synth-fm-wavetable,
        # synth-physical-granular, indian-music-theory, indian-plucked-drone,
        # indian-wind-bowed-reed, indian-percussion) lock their standalone compilers.
        # +1: document-ast-sanitizer locks its shared compiler and test-bootstrap graph.
        # +1: scrypt locks its standalone compiler and test-bootstrap graph.
        # +1: board-vm-client locks its shared TypeScript compiler.
        # +1: mermaid-diagram-image locks its own TypeScript compiler.
        # +1: forme-style-lattice (FM04 9.7) locks its compiler and test graph.
        # +1: daw-studio-web locks its standalone compiler and test-bootstrap graph.
        # +1: capability-ts-generator pins its standalone compiler and test types.
        # +1: state-machine-test-cli locks its standalone compiler and test-bootstrap graph (P24).
        # +1: directed-graph-test-cli locks its standalone compiler and test-bootstrap graph (P24).
        # +1: cli-builder-test-cli locks its standalone compiler and test-bootstrap graph (P24).
        # +1: dom-port (BR04) locks its shared TypeScript compiler.
        # +1: disjoint-set locks its shared TypeScript compiler.
        # +1: monotonic-time-source-contracts locks its standalone compiler.
        # +3: audio-edit-core, audio-time-pitch, and audio-restoration pin their
        # standalone compilers and test-bootstrap graphs (PAR-W20-C).
        # +3: audio-spectral-editor, audio-mastering-fx, and audio-containers
        # lock their standalone compilers and test-bootstrap graphs (PAR-W20-D).
        # +4: PAR-W20-F packages (audio-waveform-peaks, audio-routing-graph,
        # audio-midi-editing, audio-project-bundle) lock their standalone compilers and test-bootstrap graphs.
        self.assertEqual(summary.locked_compilers, 576)


if __name__ == "__main__":
    unittest.main()
