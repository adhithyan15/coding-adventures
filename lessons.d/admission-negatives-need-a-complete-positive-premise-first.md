---
category: Testing & coverage
---

# Admission negatives need a complete positive premise first

The one-context probe added independent checks of all four inherited MIR
fixture source identities. Its unit test reused an older mocked parent whose
MIR view omitted the `fixtures` identity map. The positive path failed before
tools, and other admission negatives could appear to pass for that unrelated
missing field rather than the field they intended to test.

Complete the inherited mock with identities for the exact immutable original
sources and prove the positive pipeline first. Then deep-copy and mutate one
source, native, role or catalog per negative. Do not remove the stronger
production check or accept incomplete parent data to accommodate an old mock.

The pinned-input refusal fixtures patched `os.open` without adding the wrapper
to `os.supports_dir_fd`. Platform/traversal negatives could then refuse at that
unrelated facility check before reaching their intended guard. Use the same
complete wrapper fixture as the positive path, preserve supported membership,
and fail if the forbidden open is reached. Coverage exposed the unexercised
traversal branch; fix the premise rather than removing the facility admission.

The instrumented-statement fixture assumed a full catalog's env key in an
inert one-tool catalog and invented lifecycle failure labels that its fake
never recognized. The catalog mutation raised KeyError, while the lifecycle
cases correctly remained successful because no fault was injected. Use the
fixture's declared TOOL identity (import it from its defining module rather
than assuming a neighboring fixture re-exports it) and the inherited fake's
exact failure selectors; prove the positive premise and actual injected fault before calling
a negative control meaningful. Production admission remains unchanged.

A two-source coverage test helper used None to request its default positive
packet, then passed None as an invalid-input control. That control silently
became the positive packet. Use a distinct private sentinel for omitted helper
arguments so explicit None reaches the production boundary unchanged.

A bundled-loader denial control first set budget_exceeded on a short journal.
The pure receiver correctly refuses that combination before the owner's
no-budget-plus-intended-denial predicate. Fill the journal to the actual1024
request boundary while preserving the intended denied request, independently
admit that packet, then test the owner's budget refusal. Coverage percentages
alone do not prove a short-circuit guard's intended premise was reached.

The sealed-loader profile fixture called a stream encoder through the ordinary
statement-probe fixture, which does not define it. That AttributeError prevented
native-output and empty-profile mutations from reaching admission. Import the
encoder from its actual statement-coverage fixture module; re-run both intended
negative controls with the unchanged positive premise and production guards.

The combined measurement fixture compared all arguments from two independently
owned temporary fixtures. Their metadata/support pin file locations correctly
differed, so that setup assertion blocked every test before admission. Compare
the original source digest and exact three source-member bytes in the fixture;
the positive owner then checks the full admitted native/build/tool identities.
Assert both mocked owners receive the one actual application's argument set.
Never weaken the production context comparison to equate unlike handoffs.

A callee peer fixture copied the extractor peer tests but retained the old
ExtractorDocker base-class name after switching its original fixture module.
Ruff cannot resolve arbitrary runtime module attributes, so discovery refused
before any test ran. Use the defining module's actual CalleeDocker class and
run focused discovery before treating copied controls as evidence or starting
live captures. The next discovery run also exposed an old exception class and
a catalog re-export assumed to exist on the new fixture module. Import RUNTIME/
TOOLS from their defining driver fixture and use the actual production error
class; audit all copied module attributes together, not one failing name at a
time. No production admission or old helper needs to change.

A changed-context peer control appended a function inventory row without a
body/unavailable partition entry. The pure MIR receiver correctly refused the
incomplete packet before finite correspondence. Mutate a bounded existing
statement count instead, then independently admit the combined packet, original
body/import obligations and its own policy before testing peer equality. This
exercises the intended guard without weakening the pure receiver or inventing
an unrelated incomplete function surface.

The JSON/LCOV aggregate-segment boundary fixture used pretty JSON, so8192 valid
segments exceeded the independent raw-byte cap before the intended aggregate
check. Encode the positive and +1 in compact JSON, prove each remains under the
unchanged byte/node limits, then exercise the segment guard. Do not raise limits.
Its direct summary-premise check also passed a pre-serialization Python float
where the real numeric decoder produces Decimal. Admit the fixture through the
actual bounded decoder before testing the private post-parser summary contract;
otherwise an unrelated numeric-type refusal can hide the intended disagreement.
