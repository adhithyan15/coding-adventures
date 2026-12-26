# chief-of-staff-skill-runtime

Provider-neutral runtime wrapper for D18 Level 1 `SKILL.md` agents. It sends
the parsed skill instructions and each verified channel message through the
repository `LlmClient`, publishes the text response, and acknowledges the input
only after publication succeeds.

`respond_with_tools` constructs one provider-neutral tool-aware model turn from
an exact offered catalog and the complete prior call/result transcript. It
returns either final text with the existing provider audit fields or one
structured tool call. The runtime never executes the call itself, leaving
authorization, execution, replay bounds, and publication to the host.

`LevelOneSkillRuntime::from_verified_package` binds the exact instructions
retained by sealed-package verification. Loading rejects non-Skill runtimes and
packages whose signed manifest differs from the policy derived from the signed
`SKILL.md`. It also refuses, with `LevelOneRuntimeError::Admission`, a package
whose signed manifest claims a `privilege_tier` above its signing key's ceiling
(D18V V-D2a), since it binds instructions to a model without a launch plan.

`LevelOneLaunchPlan::from_verified_package` additionally requires the exact set
and read/write direction of pipeline-authorized channel names to match that
signed policy. It retains only their canonical UUIDs and converts the bounded
authenticated model binding into the existing provider-neutral runtime config.

The package performs no operating-system or tool access. Channel endpoints and
the LLM provider are injected, so tests remain deterministic and deployments can
swap storage, transport, crypto, and model implementations independently.

## Validation

```sh
sh chief-of-staff-skill-runtime/BUILD
```
