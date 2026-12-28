# BVM17 — Replaceable transport and durable program delivery

Status: proposed. The bench prototype uses three modeled transport bindings and a local SQLite queue.

## Message boundary

Language SDKs submit a validated BVM1 module to the deployment service. The durable delivery service asks an injected session to load that module on a specific device. The session uses `BoardVmClient` and the existing `RawFrameTransport` request/reply port. Its inputs and outputs are complete logical BVM01 frames. BVM01 defines commands, payloads and request correlation, which are shared by every provider.

Each provider owns discovery and link establishment, physical addressing, transfer limits, and the mapping between logical frames and its wire. An ordered USB CDC or UART stream can use BVM01 COBS and a delimiter. The existing `BoardBleGattTransport` uses COBS over GATT writes and reassembles notifications. A packet provider can preserve message boundaries directly or define its own envelope. The device-side counterpart feeds the same raw-frame handler after reassembly. Version and test each wire mapping independently. Report size, timeout and delivery outcomes through the port. Keep USB descriptors, serial settings, GATT characteristics, MTU, and packet format inside the provider and the host composition layer.

Device capabilities such as GPIO and program-controlled Wi-Fi belong to the board descriptor and HAL. Transport connectivity and permission to upload are separate from those capabilities. Firmware bootloaders and flash tools stay behind the existing installer contract. Adding a provider requires its host and device bindings and conformance evidence. It requires no source compiler, queue schema, bytecode, protocol-command or HAL changes for the same capabilities.

## Host OS portability

Target macOS, Windows and Linux first, including ARM64 Linux hosts such as Raspberry Pi 5. Give each host platform separately injected discovery, USB/serial, BLE, TCP, installer, clock and durable storage providers. Keep the VM, BVM1 artifacts, BVM01 session, language SDK contracts and outbox behavior portable. Use the existing native CoreBluetooth provider and the shared serial provider as the starting point. Linux BlueZ and Windows Bluetooth discovery in the current repository do not establish their native GATT session support.

Extend the same provider contracts to mobile, browsers, BSD and other hosts. A host may have permission or hardware limits that require a gateway or different transport. The user still sees the same session and typed outcomes. Track OS and version, architecture, provider, permissions, reconnect behavior and verified physical operations independently. Each implementation must pass the common fake-provider conformance suite before claiming hardware support. Record which provider operations are unavailable as structured capability results. No upper layer should have to branch on the OS name.

Run portable unit suites against host-service doubles. Model platform endpoint names, permission changes, disappearing or renamed devices, radio state, interrupted I/O, clocks, limited disk and failed installer processes without invoking the target OS, hardware, storage service or tools. At the provider layer, put the platform API behind an injectable interface so the same fake can drive platform-specific adapter logic. Use native OS jobs for driver installation, permission prompts, actual enumeration and reopen, radio links, and storage durability under that OS. Those jobs qualify the integration boundary separately.

## Durable queue contract

Accept immutable module bytes and a caller-supplied job ID. Persist them with their digest, the intended unit and target profile, program ID, enqueue order and retry state before returning success. Repeating the same enqueue is idempotent. Reusing a job ID with different input fails. A route, port name or network address is configuration, outside the job. The provider must bind a live session to the intended identity and authorize the load before sending. Model name, transient connection metadata and boot nonce alone are insufficient unit identity.

| Outcome | Queue behavior |
| --- | --- |
| Device unavailable before load | Keep the bytes and schedule another attempt. A different provider may serve the same unit on reconnect |
| Wrong unit or incompatible target | Hold the job for review without sending program bytes |
| Authorized session ready | Commit a sending record before the first mutating request. Process jobs in order for this unit |
| Checked upload receipt | Record delivery to VM RAM after the complete upload exchange succeeds |
| Lost reply, response mismatch or worker crash after send may have begun | Preserve evidence and hold the job. A new worker may not implicitly repeat the mutation or skip to the next job for that unit |

`PROGRAM_BEGIN` may replace existing RAM state. An adapter may retry its own link handshake, but it must preserve an uncertain command outcome. Automatic recovery of such a job requires a future verified read-back or a device-side idempotent transaction and receipt scoped to the authenticated unit and artifact. The current upload receipt records acceptance into RAM at the time of the exchange. Execution, durable installation, cold boot and native ejection each have separate contracts and evidence.

## Verification

Use test doubles behind the transport and deployment-session ports. Drive the same production client and raw device handler through a stream provider, the existing GATT provider with injected characteristic I/O, and a packet provider with a different envelope. Assert the same logical commands, accepted bytes and effects. Inject disconnected links before dispatch, incomplete writes, bad reassembly, stale or lost replies and target identity mismatches. Reopen a persistent queue after an offline deferral and a crash during send. Deliver after a provider change and verify that an uncertain job is never automatically replayed. Exercise provider-specific limits and physical behavior separately under [BVM14](BVM14-board-port-contract-and-qualification.md) and record the verified boundary under [BVM15](BVM15-board-vm-portable-development-and-shipping.md).
