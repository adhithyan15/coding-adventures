# chief-of-staff-host-runtime

`chief-of-staff-host-runtime` turns reviewed host and orchestrator profiles into
active D18D tool runtimes. Each host names its privilege ceiling, capability
surface, and exact tool ids. The orchestrator profile requires one owner per
tool and routes calls only to that host. Activation fails unless every
allowlisted tool has been registered and every definition fits those bounds.
Capability entries accept D18D colon-delimited service scopes such as
`vault:lease` while retaining existing single-segment labels.

This is the first production-shaped replacement for wiring an unrestricted
`InMemoryToolRuntime` directly inside each Chief job. Profiles can now activate
either that in-process runtime or a supervised external-host runtime. The
external path adapts the repo-owned `generic-job-runtime` stdio process pool,
requires exactly one process specification per profile host, routes each RPC to
the sole owner of its tool id, exposes worker health snapshots, applies bounded
restart policy after crashes, and supports orchestrator shutdown.

The child protocol is the versioned `generic-job-protocol` envelope carrying a
`HostRpcRequest` and `HostRpcResponse`. It is used in both directions: the
orchestrator can submit work to supervised external hosts, and a signed Deno
agent can originate `host.*` requests that the Rust host answers over the same
JSON-lines stdio channel. Neither direction introduces a second tool-routing
policy.

Supervised activation is now verified-only. `verify_agent_package` walks the
sealed package without following symlinks and hashes every signed file in sorted
path order. Deno packages require `manifest.json`, canonical `launch.sh`, and
`code/agent_runtime.ts`. Zero-code Level 1 packages instead contain exactly
`manifest.json` and `SKILL.md`; executable or auxiliary files are rejected.
Each path and payload is length-framed under the `chief-agent-package-v1` domain
before SHA-256, preventing concatenation ambiguity. `SIGNATURE` is 64 raw
Ed25519 bytes over that digest, while `PUBKEY_ID` selects a reviewed key from the
orchestrator keyring. Production, developer, and third-party keys carry explicit
privilege ceilings; developer keys are structurally capped at Tier 1.
Every file is opened first and must be a regular file on the opened handle
before it is read, so a FIFO or device in a package is refused
(`NotRegularFile`) and cannot block verification. Symlinks are refused.
The verified result retains the exact authenticated manifest bytes so discovery
does not re-read policy through a verify/read race. For Level 1 it also retains
the authenticated skill bytes for the same reason.

Every public function that admits or launches a verified package applies
`check_package_manifest` before it does anything else with it (D18V V-D2a): the
signed manifest must parse, derive a host profile (an empty tool catalogue is
allowed), and claim no `privilege_tier` above the signing key's ceiling. That
covers `spawn_verified`, `spawn_deno_verified`, `spawn_deno_from_package`,
`HostProcessSpec::deny_all_deno` and `run_deno_agent_verified`. The operator
profile's `max_tier` is checked against the same ceiling as well, so a low
profile cannot admit a package whose manifest asks for more than its key allows.

`spawn_deno_verified` closes the next launch boundary. It re-verifies the sealed
package immediately before creating processes, requires the signed
`code/agent_runtime.ts` entrypoint, and derives every worker command internally
with literal `--no-prompt`, `--deny-net`, `--deny-read`, `--deny-write`,
`--deny-env`, `--deny-sys`, `--deny-run`, and `--deny-ffi` flags. The Deno worker
receives no differentiated OS permissions; it communicates only through the
versioned stdio RPC envelope. The executable test proves all five observable OS
surfaces are denied and that post-signing code tampering prevents launch.

The trusted build and runtime paths now share `DenoLaunchPlan`. It emits the
literal `launch.sh` stored inside the signed package, verifies that exact script
before activation, and derives the child process arguments from the same fixed
flag list. A package cannot sign one command while the runtime executes another.

Subprocess-originated `HostRpcRequest` values can be handled by
`ActiveHostToolRuntime::handle_rpc` or routed across profile hosts with
`ActiveOrchestratorRuntime::handle_rpc`. The Rust host parses the untrusted JSON,
constructs the canonical D18D invocation context, and executes only the
allowlisted, capability-checked handler catalog. Unknown tools and malformed
arguments are rejected before any handler can run.

`ActiveHostToolRuntime::run_deno_agent_verified` closes the live agent side of
that boundary. It re-verifies the package, admits its signed manifest, checks
the profile tier against the signer's ceiling, launches the canonical
deny-all Deno command, decodes agent-originated requests, requires the envelope
id to match the D18D call id, and writes typed success or rejection responses
back to the child until it exits. The executable Deno test proves an allowed
call reaches a real Rust handler while a non-allowlisted call receives a terminal
host rejection and never invokes one.

Host profiles can install a centralized D18D policy before activation with
`set_policy` or `set_host_policy`. Active host and orchestrator runtimes expose
the matching approval-aware invocation path, so a scoped `ToolApprovalGrant`
travels through the same owner routing and policy engine as an ordinary call.
Approval tokens cannot bypass an unknown host, unowned tool, profile ceiling,
or capability check. Profiles may also require approval at a privilege
threshold. The host emits a canonical challenge for pending calls, rejects weak
or unbound assertions, requires biometric assurance for Tier 2 and a hardware
key for Tier 3, and records the accepted assurance in the execution journal.

An orchestrator profile has this shape:

```json
{
  "profile_id": "umbrella_today_v1",
  "hosts": [
    {
      "host_id": "weather_fetcher",
      "max_tier": "tier1",
      "allowed_tools": ["weather.fetch_current"],
      "capabilities": ["weather_api_read"]
    },
    {
      "host_id": "file_writer",
      "max_tier": "tier2",
      "allowed_tools": ["file.write_text"],
      "capabilities": ["filesystem_write"]
    }
  ]
}
```

The Weather Agent end-to-end crate loads an orchestrator profile containing
separate fetcher, classifier, and writer hosts. It registers each host catalog,
activates the orchestrator runtime, and only then executes the scheduled
pipeline. This preserves read/write separation instead of placing untrusted
network ingestion and filesystem actuation in one host.
