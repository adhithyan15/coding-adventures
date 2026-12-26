import { existsSync, readFileSync } from "node:fs";
import { messageSerialize } from "@coding-adventures/chief-of-staff-channel-crypto";
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  CHANNEL_ACK_CONTENT_TYPE,
  CHANNEL_DEFINITION_CONTENT_TYPE,
  CHANNEL_ERROR_CODES,
  CHANNEL_GRANT_CONTENT_TYPE,
  CHANNEL_MESSAGE_CONTENT_TYPE,
  CHANNEL_STATE_CONTENT_TYPE,
  CHANNEL_STORAGE_NAMESPACE,
  ChannelDefinition,
  ChannelDefinitionStore,
  ChannelProfileError,
  type ChannelStorageBackend,
  ChannelStore,
  DurableOriginator,
  DurableReceiver,
  MAX_CHANNEL_CAS_ATTEMPTS,
  MAX_CHANNEL_RECEIVERS,
  MAX_DEFINITION_CAS_ATTEMPTS,
  MAX_PENDING_HEADER_BYTES,
  MemoryChannelStorage,
  MessageHeader,
  type MessageMetadata,
  type ReceiverEpochKeyProvider,
  ReservationNotReleasedError,
  type StorageListOptions,
  type StoragePage,
  type StoragePut,
  type StorageRecord,
  channelDefinitionDeserialize,
  channelDefinitionRecordKey,
  channelDefinitionSerialize,
  channelStateDeserialize,
  channelStateSerialize,
  keyGrantRecordKey,
  messageRecordKey,
  messageRecordPrefix,
  receiverAckRecordKey,
  receiverCursorDeserialize,
  receiverCursorSerialize,
  sequenceStateRecordKey,
} from "../src/index.js";

interface Fixture {
  fixture_format: string;
  generator_blob_sha1: string;
  constants: {
    storage_namespace: string;
    content_types: Record<string, string>;
    max_receivers: string;
    max_pending_header_bytes: string;
    max_store_cas_attempts: string;
    max_definition_cas_attempts: string;
  };
  test_keys: Record<string, string>;
  definition_cases: Array<{ name: string; lifecycle: "active" | "destroyed"; d18c_b64: string; canonical_receiver_ids_b64?: string[] }>;
  state_cases: Array<{ name: string; next_sequence: string; pending: boolean; d18h_b64?: string; d18s_b64: string }>;
  cursor_cases: Array<{ first_unread_sequence: string; d18a_b64: string }>;
  storage_key_cases: Array<{ name: string; expected_key: string }>;
  operation_cases: Array<Record<string, unknown> & { name: string }>;
  codec_negative_cases: Array<{ name: string; kind: "definition" | "state" | "cursor"; record_b64: string; expected_error: string }>;
  operation_negative_cases: Array<{ name: string; operation: string; expected_error: string }>;
  oversize_recipes: Array<{ field: string; declared_length: string; expected_error: string }>;
  stable_error_codes: string[];
}

const primaryFixtureUrl = new URL(
  "../../../../fixtures/chief-of-staff-channel/v1/manifest.json",
  import.meta.url,
);
const compiledFixtureUrl = new URL(
  "../../../../../fixtures/chief-of-staff-channel/v1/manifest.json",
  import.meta.url,
);
const fixture = JSON.parse(readFileSync(
  existsSync(primaryFixtureUrl) ? primaryFixtureUrl : compiledFixtureUrl,
  "utf8",
)) as Fixture;
const activeBytes = fromBase64(fixture.definition_cases[0]!.d18c_b64);
const activeDefinition = channelDefinitionDeserialize(activeBytes);
const channelId = activeDefinition.channelId;
const originatorId = activeDefinition.originator.agentId;
const binaryReceiverId = fromBase64(fixture.definition_cases[0]!.canonical_receiver_ids_b64![0]!);
const textReceiverId = fromBase64(fixture.definition_cases[0]!.canonical_receiver_ids_b64![1]!);
const signingSecretKey = concat(
  fromHex(fixture.test_keys.originator_signing_seed_hex!),
  fromHex(fixture.test_keys.originator_public_key_hex!),
);
const channelMasterKey = fromHex(fixture.test_keys.channel_master_key_hex!);
const EXPECTED_OPERATION_ERRORS = {
  "conflicting-definition": "conflicting_definition",
  "session-delivery-enforcement": "unknown_message_id",
  "unauthorized-originator": "unauthorized_originator",
  "unauthorized-receiver": "unauthorized_receiver",
  "receiver-public-key-mismatch": "public_key_mismatch",
  "channel-destroyed": "channel_destroyed",
  "missing-key-grant": "missing_key_grant",
  "pending-append": "pending_append",
  "acknowledgement-pending": "acknowledgement_pending",
  "pending-header-mismatch": "pending_header_mismatch",
  "no-pending-append": "no_pending_append",
  "invalid-page-size": "invalid_page_size",
  "invalid-receiver-id": "invalid_receiver_id",
  "acknowledgement-ahead": "acknowledgement_ahead",
  "acknowledgement-regression": "acknowledgement_regression",
  "message-key-body-mismatch": "corrupt_record",
  "message-content-type-mismatch": "corrupt_record",
} as const;

describe("D18P shared codec fixture", () => {
  it("locks provenance, constants, and the closed error roster", () => {
    expect(fixture.fixture_format).toBe("D18P-durable-channel-fixtures-v1");
    expect(/^[0-9a-f]{40}$/.test(fixture.generator_blob_sha1)).toBe(true);
    expect(fixture.constants).toEqual({
      storage_namespace: CHANNEL_STORAGE_NAMESPACE,
      content_types: {
        definition: CHANNEL_DEFINITION_CONTENT_TYPE,
        state: CHANNEL_STATE_CONTENT_TYPE,
        message: CHANNEL_MESSAGE_CONTENT_TYPE,
        grant: CHANNEL_GRANT_CONTENT_TYPE,
        ack: CHANNEL_ACK_CONTENT_TYPE,
      },
      max_receivers: String(MAX_CHANNEL_RECEIVERS),
      max_pending_header_bytes: String(MAX_PENDING_HEADER_BYTES),
      max_store_cas_attempts: String(MAX_CHANNEL_CAS_ATTEMPTS),
      max_definition_cas_attempts: String(MAX_DEFINITION_CAS_ATTEMPTS),
    });
    expect([...CHANNEL_ERROR_CODES]).toEqual(fixture.stable_error_codes);
    expect(fixture.codec_negative_cases).toHaveLength(19);
    expect(Object.fromEntries(
      fixture.operation_negative_cases.map((testCase) => [testCase.name, testCase.expected_error]),
    )).toEqual(EXPECTED_OPERATION_ERRORS);
  });

  it("round-trips canonical active/destroyed definitions and owns inputs", () => {
    for (const testCase of fixture.definition_cases) {
      const bytes = fromBase64(testCase.d18c_b64);
      const definition = channelDefinitionDeserialize(bytes);
      expect(definition.lifecycle).toBe(testCase.lifecycle);
      expect(channelDefinitionSerialize(definition)).toEqual(bytes);
    }
    expect(activeDefinition.receivers.map((receiver) => toBase64(receiver.agentId)))
      .toEqual(fixture.definition_cases[0]!.canonical_receiver_ids_b64);
    const mutable = activeDefinition.channelId;
    mutable.fill(0);
    expect(channelDefinitionSerialize(activeDefinition)).toEqual(activeBytes);
    expect(Object.isFrozen(activeDefinition)).toBe(true);
  });

  it("round-trips initial/pending state and every cursor byte-identically", () => {
    for (const testCase of fixture.state_cases) {
      const bytes = fromBase64(testCase.d18s_b64);
      const state = channelStateDeserialize(bytes, channelId);
      expect(state.nextSequence).toBe(BigInt(testCase.next_sequence));
      expect(state.pendingHeader !== undefined).toBe(testCase.pending);
      expect(channelStateSerialize(state)).toEqual(bytes);
      if (testCase.d18h_b64 !== undefined) {
        expect(state.pendingHeader).toBeDefined();
        expect(channelStateSerialize(state).slice(18)).toEqual(fromBase64(testCase.d18h_b64));
      }
    }
    for (const testCase of fixture.cursor_cases) {
      const bytes = fromBase64(testCase.d18a_b64);
      const cursor = receiverCursorDeserialize(bytes);
      expect(cursor).toBe(BigInt(testCase.first_unread_sequence));
      expect(receiverCursorSerialize(cursor)).toEqual(bytes);
    }
  });

  it("reproduces every deterministic key including binary receiver hashes", () => {
    const actual: Record<string, string> = {
      definition: channelDefinitionRecordKey(channelId),
      state: sequenceStateRecordKey(channelId),
      "message-zero": messageRecordKey(channelId, 0n),
      "message-max": messageRecordKey(channelId, (1n << 64n) - 1n),
      "message-prefix": messageRecordPrefix(channelId),
      grant: keyGrantRecordKey(channelId, 7n, binaryReceiverId),
      "ack-binary-receiver": receiverAckRecordKey(channelId, binaryReceiverId),
    };
    for (const testCase of fixture.storage_key_cases) {
      expect(actual[testCase.name]).toBe(testCase.expected_key);
    }
  });

  it("maps every malformed codec record to its declared stable error", () => {
    for (const testCase of fixture.codec_negative_cases) {
      expectCode(() => {
        const bytes = fromBase64(testCase.record_b64);
        if (testCase.kind === "definition") channelDefinitionDeserialize(bytes);
        else if (testCase.kind === "state") channelStateDeserialize(bytes, channelId);
        else receiverCursorDeserialize(bytes);
      }, testCase.expected_error, testCase.name);
    }
  });

  it("materializes all compact oversize recipes", () => {
    const tooLargeId = new Uint8Array(Number(fixture.oversize_recipes[0]!.declared_length));
    expectCode(() => new ChannelDefinition({
      channelId,
      originator: { agentId: tooLargeId, publicKey: activeDefinition.originator.publicKey },
      receivers: activeDefinition.receivers,
      createdAtNs: 0n,
      keyEpoch: 0n,
    }), "invalid_definition", "agent-id");
    expectCode(() => new ChannelDefinition({
      channelId,
      originator: activeDefinition.originator,
      receivers: Array.from({ length: Number(fixture.oversize_recipes[1]!.declared_length) }, (_, index) => ({
        agentId: Uint8Array.of(index >>> 8, index & 0xff),
        publicKey: new Uint8Array(32),
      })),
      createdAtNs: 0n,
      keyEpoch: 0n,
    }), "invalid_definition", "receiver-count");
    const oversizedState = Uint8Array.of(68, 49, 56, 83, 1, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 0, 64, 1);
    expectCode(() => channelStateDeserialize(oversizedState, channelId), "corrupt_record", "pending-header");
  });
});

describe("D18P durable transitions", () => {
  it("creates definitions idempotently and rejects conflicting content", async () => {
    const expected = operation("definition-create-idempotent");
    const backend = new MemoryChannelStorage();
    const definitions = new ChannelDefinitionStore(backend);
    const first = await definitions.create(activeDefinition);
    const second = await definitions.create(activeDefinition);
    expect(first.equals(second)).toBe(expected.definitions_equal);
    expect(String((await new ChannelStore(backend, channelId).state()).nextSequence))
      .toBe(expected.initial_next_sequence);
    const conflict = new ChannelDefinition({
      channelId,
      originator: activeDefinition.originator,
      receivers: activeDefinition.receivers,
      createdAtNs: activeDefinition.createdAtNs + 1n,
      keyEpoch: activeDefinition.keyEpoch,
    });
    await expectCodeAsync(() => definitions.create(conflict), "conflicting_definition");
  });

  it("replays recovery, exact D18M retry, abandonment gaps, paging, and random access", async () => {
    const backend = new MemoryChannelStorage();
    const store = new ChannelStore(backend, channelId);
    await store.initialize();
    const header = await store.reserveAppend(request(20, 20_000_000_020n), utf8("recoverable"));
    const recovered = new ChannelStore(backend, channelId);
    const expected = operation("reserve-recover-complete-retry-abandon-gap");
    expect((await recovered.initialize()).pendingHeader?.equals(header)).toBe(expected.recovered_pending_equal);
    await expectCodeAsync(
      () => store.reserveAppend(request(21, 20_000_000_021n), utf8("pending")),
      "pending_append",
    );
    await expectCodeAsync(() => store.acknowledge(binaryReceiverId, 0n), "acknowledgement_pending");
    const mismatch = new MessageHeader({ ...request(22, 20_000_000_022n), channelId, sequence: 0n, plaintextHash: header.plaintextHash });
    await expectCodeAsync(
      () => recovered.commitReserved(mismatch, utf8("recoverable"), channelMasterKey, signingSecretKey),
      "pending_header_mismatch",
    );
    const first = await recovered.commitReserved(header, utf8("recoverable"), channelMasterKey, signingSecretKey);
    const retry = await recovered.commitReserved(header, utf8("recoverable"), channelMasterKey, signingSecretKey);
    expect(messageSerialize(first)).toEqual(fromBase64(expected.first_d18m_b64 as string));
    expect(bytesAreEqual(messageSerialize(retry), messageSerialize(first))).toBe(expected.commit_retry_equal);

    const abandoned = await recovered.reserveAppend(request(23, 20_000_000_023n), utf8("abandoned"));
    expect(String((await recovered.abandonPending())?.sequence)).toBe(expected.abandoned_sequence);
    await expectCodeAsync(
      () => recovered.commitReserved(abandoned, utf8("abandoned"), channelMasterKey, signingSecretKey),
      "no_pending_append",
    );
    const afterGap = await recovered.append(
      request(24, 20_000_000_024n), utf8("after gap"), channelMasterKey, signingSecretKey,
    );
    expect(String(afterGap.sequence)).toBe(expected.after_gap_sequence);
    expect((await recovered.readMessages(0n, 10)).messages.map((message) => String(message.sequence)))
      .toEqual(expected.read_sequences);
    const firstPage = await recovered.readMessages(0n, 1);
    expect(firstPage.messages.map((message) => String(message.sequence))).toEqual(expected.first_page_sequences);
    expect(String(firstPage.nextStart)).toBe(expected.first_page_next_start);
    expect((await recovered.readMessages(firstPage.nextStart!, 1)).messages.map((message) => String(message.sequence)))
      .toEqual(expected.second_page_sequences);
    expect((await recovered.readMessages(2n, 10)).messages.map((message) => String(message.sequence)))
      .toEqual(expected.random_access_sequences);
    expect((await recovered.readMessages(3n, 10)).messages.length === 0).toBe(expected.empty_continuation);
    await expectCodeAsync(() => recovered.readMessages(0n, 0), "invalid_page_size");
    await expectCodeAsync(() => recovered.acknowledge(binaryReceiverId, 3n), "acknowledgement_ahead");
    expect(await recovered.acknowledge(binaryReceiverId, 0n)).toBe(1n);
    expect(await recovered.acknowledge(binaryReceiverId, 2n)).toBe(3n);
    await expectCodeAsync(() => recovered.acknowledge(binaryReceiverId, 0n), "acknowledgement_regression");
    await expectCodeAsync(() => recovered.receiverCursor(new Uint8Array()), "invalid_receiver_id");
  });

  it("round-trips encrypted endpoints with independent cursors and session-bound acks", async () => {
    const expected = operation("encrypted-endpoint-round-trip-independent-cursors");
    const backend = new MemoryChannelStorage();
    const definitions = new ChannelDefinitionStore(backend);
    await definitions.create(activeDefinition);
    const metadata = metadataSource([
      { messageId: uuidV7(1), timestampNs: 10_000_000_001n },
      { messageId: uuidV7(2), timestampNs: 10_000_000_002n },
      { messageId: uuidV7(3), timestampNs: 10_000_000_003n },
    ]);
    const originator = await DurableOriginator.open(
      backend, channelId, originatorId, signingSecretKey, channelMasterKey, metadata,
    );
    await originator.saveReceiverGrant(binaryReceiverId, Uint8Array.of(1));
    await originator.saveReceiverGrant(textReceiverId, Uint8Array.of(2));
    const first = await originator.publish(utf8("message zero"), "text/plain");
    const second = await originator.publish(utf8("message one"), "application/octet-stream");
    expect([String(first.sequence), String(second.sequence)])
      .toEqual(expected.published_sequences);

    const binary = await DurableReceiver.open(
      backend, channelId, binaryReceiverId, providerFor(binaryReceiverId),
    );
    const binaryZero = await binary.receive(1);
    expect(binaryZero.map((message) => String(message.sequence))).toEqual(
      (expected.binary_receiver_delivered_sequences as string[]).slice(0, 1),
    );
    expect(String(await binary.acknowledge(binaryZero[0]!.messageId)))
      .toBe(expected.binary_first_unread_after_zero);
    const binaryOne = await binary.receive(10);
    expect([...binaryZero, ...binaryOne].map((message) => String(message.sequence)))
      .toEqual(expected.binary_receiver_delivered_sequences);
    expect(String(await binary.acknowledge(binaryOne[0]!.messageId)))
      .toBe(expected.binary_first_unread_after_one);
    expect(String(await binary.acknowledge(binaryOne[0]!.messageId)))
      .toBe(expected.binary_first_unread_after_retry);
    expect((await binary.receive(10)).length === 0).toBe(expected.binary_empty_continuation);

    const text = await DurableReceiver.open(backend, channelId, textReceiverId, providerFor(textReceiverId));
    const textMessages = await text.receive(10);
    expect(textMessages.map((message) => String(message.sequence)))
      .toEqual(expected.text_receiver_delivered_sequences);
    expect(String(await text.acknowledge(textMessages[0]!.messageId)))
      .toBe(expected.text_first_unread_after_zero);
    expect(String(await new ChannelStore(backend, channelId).receiverCursor(binaryReceiverId)))
      .toBe(expected.binary_first_unread_after_retry);
    expect(String(await new ChannelStore(backend, channelId).receiverCursor(textReceiverId)))
      .toBe(expected.text_first_unread_after_zero);

    const failingKeyProvider = await DurableReceiver.open(backend, channelId, textReceiverId, {
      publicKey: activeDefinition.receiver(textReceiverId)!.publicKey,
      openGrant: () => { throw new Error("provider details must not escape"); },
    });
    await expectCodeAsync(() => failingKeyProvider.receive(1), "crypto_error");

    const fresh = await DurableReceiver.open(backend, channelId, binaryReceiverId, providerFor(binaryReceiverId));
    await expectCodeAsync(() => fresh.acknowledge(first.messageId), "unknown_message_id");
    await expectCodeAsync(
      () => DurableOriginator.open(backend, channelId, utf8("intruder"), signingSecretKey, channelMasterKey, metadata),
      "unauthorized_originator",
    );
    await expectCodeAsync(
      () => DurableReceiver.open(backend, channelId, utf8("intruder"), providerFor(binaryReceiverId)),
      "unauthorized_receiver",
    );
    await expectCodeAsync(
      () => DurableReceiver.open(backend, channelId, binaryReceiverId, { publicKey: new Uint8Array(32), openGrant: () => channelMasterKey }),
      "public_key_mismatch",
    );

    const firstDestroyed = await definitions.destroy(channelId);
    const retriedDestroyed = await definitions.destroy(channelId);
    const destroyed = operation("destroy-idempotent-history-preserved");
    expect(firstDestroyed.equals(retriedDestroyed)).toBe(destroyed.definitions_equal);
    expect(String((await new ChannelStore(backend, channelId).readMessages(0n, 10)).messages.length))
      .toBe(destroyed.history_count);
    await expectCodeAsync(() => originator.publish(utf8("denied"), "text/plain"), "channel_destroyed");
  });

  it("fails closed on missing grants and corrupt message envelopes", async () => {
    const missingBackend = new MemoryChannelStorage();
    await new ChannelDefinitionStore(missingBackend).create(activeDefinition);
    const originator = await DurableOriginator.open(
      missingBackend, channelId, originatorId, signingSecretKey, channelMasterKey,
      metadataSource([{ messageId: uuidV7(9), timestampNs: 10_000_000_009n }]),
    );
    await originator.publish(utf8("no grant"), "text/plain");
    const receiver = await DurableReceiver.open(
      missingBackend, channelId, binaryReceiverId, providerFor(binaryReceiverId),
    );
    await expectCodeAsync(() => receiver.receive(1), "missing_key_grant");

    const keyMismatchBackend = await backendWithOneMessage();
    const original = await keyMismatchBackend.get(CHANNEL_STORAGE_NAMESPACE, messageRecordKey(channelId, 0n));
    keyMismatchBackend.corrupt({ ...original!, key: messageRecordKey(channelId, 1n) });
    await expectCodeAsync(
      () => new ChannelStore(keyMismatchBackend, channelId).readMessages(0n, 10),
      "corrupt_record",
    );

    const typeBackend = await backendWithOneMessage();
    const typed = await typeBackend.get(CHANNEL_STORAGE_NAMESPACE, messageRecordKey(channelId, 0n));
    typeBackend.corrupt({ ...typed!, contentType: "application/octet-stream" });
    await expectCodeAsync(
      () => new ChannelStore(typeBackend, channelId).readMessages(0n, 10),
      "corrupt_record",
    );
  });
});

// ---------------------------------------------------------------------------
// A failed commit inside `append` (D18P, "One-call append").
//
// `append` owns its reservation: the caller never sees the header. The backend
// below is the real in-memory one, injected behind the storage interface,
// except that chosen calls fail. Each fault names a call by its operation and
// key, lets `skip` matching calls through, and then fires once.
//
// Effects:
//   "refuse"           fail without touching storage
//   "land_then_refuse" perform the write, then report failure (lost reply)
//   "supersede"        another writer takes over the channel first: ours is
//                      abandoned and theirs reserved. Then this call fails.
//   "race"             another writer takes over, then our call goes through to
//                      storage, which refuses its now-stale revision
// ---------------------------------------------------------------------------

const STATE = "/state/next-sequence";
const MESSAGE = "/messages/";

interface Fault {
  call: "get" | "put";
  key: string;
  skip: number;
  effect: "refuse" | "land_then_refuse" | "supersede" | "race";
}

class FaultyBackend implements ChannelStorageBackend {
  readonly inner = new MemoryChannelStorage();
  faults: Fault[] = [];

  #due(call: Fault["call"], key: string): Fault["effect"] | undefined {
    const index = this.faults.findIndex((fault) => fault.call === call && key.includes(fault.key));
    if (index < 0) return undefined;
    const fault = this.faults[index]!;
    if (fault.skip > 0) {
      fault.skip -= 1;
      return undefined;
    }
    this.faults.splice(index, 1);
    return fault.effect;
  }

  initialize(): Promise<void> { return this.inner.initialize(); }

  async get(namespace: string, key: string): Promise<StorageRecord | undefined> {
    if (this.#due("get", key) !== undefined) throw new Error("injected fault");
    return this.inner.get(namespace, key);
  }

  async put(input: StoragePut): Promise<StorageRecord> {
    const effect = this.#due("put", input.key);
    if (effect === undefined) return this.inner.put(input);
    if (effect === "land_then_refuse") await this.inner.put(input);
    if (effect === "supersede" || effect === "race") await this.#takeOver();
    if (effect === "race") return this.inner.put(input);
    throw new Error("injected fault");
  }

  /** A rival writer abandons the pending reservation and makes its own. */
  async #takeOver(): Promise<void> {
    const rival = new ChannelStore(this.inner, channelId);
    await rival.abandonPending();
    await rival.reserveAppend(request(99, 99n), utf8("rival"));
  }

  list(namespace: string, options: StorageListOptions): Promise<StoragePage> {
    return this.inner.list(namespace, options);
  }
}

function fault(
  call: Fault["call"], key: string, skip: number, effect: Fault["effect"],
): Fault {
  return { call, key, skip, effect };
}

async function faulty(): Promise<{ backend: FaultyBackend; store: ChannelStore }> {
  const backend = new FaultyBackend();
  const store = new ChannelStore(backend, channelId);
  await store.initialize();
  return { backend, store };
}

function appendByte(store: ChannelStore, byte: number) {
  return store.append(
    request(byte, BigInt(byte)), Uint8Array.of(byte), channelMasterKey, signingSecretKey,
  );
}

async function appendError(store: ChannelStore, byte: number): Promise<ChannelProfileError> {
  try { await appendByte(store, byte); }
  catch (error) {
    expect(error instanceof ChannelProfileError).toBe(true);
    return error as ChannelProfileError;
  }
  throw new Error("expected the append to fail");
}

/** The channel is free: the next append takes `sequence` and commits. */
async function expectNextAppend(store: ChannelStore, sequence: bigint): Promise<void> {
  expect((await appendByte(store, 2)).sequence).toBe(sequence);
  expect((await store.state()).pendingHeader).toBeUndefined();
}

async function pendingSequence(store: ChannelStore): Promise<bigint | undefined> {
  return (await store.state()).pendingHeader?.sequence;
}

async function storedCount(store: ChannelStore): Promise<number> {
  return (await store.readMessages(0n, 10)).messages.length;
}

describe("D18P one-call append settlement", () => {
  it("gives the reservation back when the message write fails", async () => {
    const { backend, store } = await faulty();
    backend.faults.push(fault("put", MESSAGE, 0, "refuse"));
    const error = await appendError(store, 1);
    expect(error instanceof ReservationNotReleasedError).toBe(false);
    expect(error.code).toBe("storage_error");
    expect(await pendingSequence(store)).toBeUndefined();
    expect(await storedCount(store)).toBe(0);
    // The failed sequence stays consumed.
    await expectNextAppend(store, 1n);
  });

  it("gives the reservation back when the commit cannot read the state", async () => {
    const { backend, store } = await faulty();
    // Read 0 is the reservation's; read 1 is the commit's.
    backend.faults.push(fault("get", STATE, 1, "refuse"));
    expect((await appendError(store, 1)).code).toBe("storage_error");
    await expectNextAppend(store, 1n);
  });

  it("re-checks the reservation after losing a CAS race while abandoning", async () => {
    const { backend, store } = await faulty();
    backend.faults.push(
      fault("put", MESSAGE, 0, "refuse"),
      // Put 1 is the abandon: a rival gets in between its read and its write.
      fault("put", STATE, 1, "race"),
    );
    const error = await appendError(store, 1);
    expect(error instanceof ReservationNotReleasedError).toBe(false);
    expect(error.code).toBe("storage_error");
    expect(backend.faults).toHaveLength(0);
    // The retry saw the rival's header and left it pending.
    expect((await store.state()).pendingHeader?.messageId).toEqual(uuidV7(99));
  });

  it("finishes a stored message instead of abandoning it when clearing fails", async () => {
    for (const effect of ["refuse", "land_then_refuse"] as const) {
      const { backend, store } = await faulty();
      // Put 0 reserves; put 1 clears the pending header.
      backend.faults.push(fault("put", STATE, 1, effect));
      const message = await appendByte(store, 1);
      const stored = (await store.readMessages(0n, 10)).messages;
      expect(stored.map(messageSerialize)).toEqual([messageSerialize(message)]);
      expect(await pendingSequence(store)).toBeUndefined();
      await store.acknowledge(binaryReceiverId, 0n);
      await expectNextAppend(store, 1n);
    }
  });

  it("finishes a message write that lands but reports failure", async () => {
    const { backend, store } = await faulty();
    backend.faults.push(fault("put", MESSAGE, 0, "land_then_refuse"));
    const message = await appendByte(store, 1);
    const stored = (await store.readMessages(0n, 10)).messages;
    expect(stored.map(messageSerialize)).toEqual([messageSerialize(message)]);
    await expectNextAppend(store, 1n);
  });

  it("treats a different pending header on the retry as success", async () => {
    const { backend, store } = await faulty();
    backend.faults.push(fault("put", STATE, 1, "supersede"));
    await appendByte(store, 1);
    expect(await storedCount(store)).toBe(1);
    expect((await store.state()).pendingHeader?.messageId).toEqual(uuidV7(99));
  });

  it("keeps a stored message readable and pending when it cannot be finished", async () => {
    const { backend, store } = await faulty();
    backend.faults.push(fault("put", STATE, 1, "refuse"), fault("put", STATE, 0, "refuse"));
    const error = await appendError(store, 1);
    expect(error instanceof ReservationNotReleasedError).toBe(true);
    expect((error as ReservationNotReleasedError).sequence).toBe(0n);
    expect(await pendingSequence(store)).toBe(0n);
    expect(await storedCount(store)).toBe(1);
    // Recovery: clearing the marker loses nothing.
    expect((await store.abandonPending())?.sequence).toBe(0n);
    expect(await storedCount(store)).toBe(1);
    await expectNextAppend(store, 1n);
  });

  it("leaves another writer's reservation alone", async () => {
    const { backend, store } = await faulty();
    backend.faults.push(fault("put", MESSAGE, 0, "supersede"));
    const error = await appendError(store, 1);
    expect(error instanceof ReservationNotReleasedError).toBe(false);
    expect(error.code).toBe("storage_error");
    const rival = (await store.state()).pendingHeader;
    expect(rival?.messageId).toEqual(uuidV7(99));
    // And an append that never got a reservation touches nothing.
    expect((await appendError(store, 3)).code).toBe("pending_append");
    expect((await store.state()).pendingHeader?.equals(rival!)).toBe(true);
  });

  it("reports both failures when the abandon is refused, and recovers", async () => {
    const { backend, store } = await faulty();
    backend.faults.push(fault("put", MESSAGE, 0, "refuse"), fault("put", STATE, 1, "refuse"));
    const error = await appendError(store, 1) as ReservationNotReleasedError;
    expect(error instanceof ReservationNotReleasedError).toBe(true);
    expect(error.code).toBe("storage_error");
    expect(error.message).toBe(
      "storage_error; the reservation at sequence 0 was not released: storage_error",
    );
    expect(error.cause instanceof ChannelProfileError).toBe(true);
    expect(error.release instanceof ChannelProfileError).toBe(true);
    expect(error.cause === error.release).toBe(false);
    expect(await pendingSequence(store)).toBe(0n);
    expect((await store.abandonPending())?.sequence).toBe(0n);
    await expectNextAppend(store, 1n);
  });

  it("does not abandon when the message slot cannot be read", async () => {
    const { backend, store } = await faulty();
    backend.faults.push(
      fault("put", MESSAGE, 0, "land_then_refuse"),
      fault("get", MESSAGE, 0, "refuse"),
    );
    expect(await appendError(store, 1) instanceof ReservationNotReleasedError).toBe(true);
    expect(await pendingSequence(store)).toBe(0n);
    expect(await storedCount(store)).toBe(1);
  });

  it("does not abandon or overwrite a slot holding something else", async () => {
    const other = utf8("someone else's");
    // Other bytes, under the message content type and under a different one.
    for (const contentType of [CHANNEL_MESSAGE_CONTENT_TYPE, "application/octet-stream"]) {
      const { backend, store } = await faulty();
      const key = messageRecordKey(channelId, 0n);
      await backend.put({
        namespace: CHANNEL_STORAGE_NAMESPACE,
        key,
        contentType,
        metadata: {},
        body: other,
        ifAbsent: true,
      });
      const error = await appendError(store, 1) as ReservationNotReleasedError;
      expect(error instanceof ReservationNotReleasedError).toBe(true);
      expect(error.code).toBe("conflicting_record");
      expect(error.release.code).toBe("conflicting_record");
      expect(await pendingSequence(store)).toBe(0n);
      expect((await backend.get(CHANNEL_STORAGE_NAMESPACE, key))?.body).toEqual(other);
    }
  });

  it("does not accept this message's bytes under the wrong content type", async () => {
    // A second store on its own backend produces the exact bytes this call will.
    const twin = new ChannelStore(new MemoryChannelStorage(), channelId);
    await twin.initialize();
    const body = messageSerialize(await appendByte(twin, 1));
    const { backend, store } = await faulty();
    const key = messageRecordKey(channelId, 0n);
    await backend.put({
      namespace: CHANNEL_STORAGE_NAMESPACE,
      key,
      contentType: "application/octet-stream",
      metadata: {},
      body,
      ifAbsent: true,
    });
    const error = await appendError(store, 1) as ReservationNotReleasedError;
    expect(error instanceof ReservationNotReleasedError).toBe(true);
    expect(error.code).toBe("conflicting_record");
    expect(error.release.code).toBe("conflicting_record");
    expect(await pendingSequence(store)).toBe(0n);
  });
});

describe("D18P sequence-scoped abandon", () => {
  /** Reserve the next sequence and leave it pending. */
  function reserve(store: ChannelStore, byte: number) {
    return store.reserveAppend(request(byte, BigInt(byte)), Uint8Array.of(byte));
  }

  it("abandons the reservation at the pending sequence and consumes it", async () => {
    const { store } = await faulty();
    await reserve(store, 1);
    expect(await store.abandonPendingAt(0n)).toBe(true);
    const state = await store.state();
    expect(state.pendingHeader).toBeUndefined();
    expect(state.nextSequence).toBe(1n);
    await expectNextAppend(store, 1n);
  });

  it("leaves a newer reservation pending when the sequence is stale", async () => {
    const { store } = await faulty();
    await reserve(store, 1);
    expect(await store.abandonPendingAt(0n)).toBe(true);
    const newer = await reserve(store, 3);
    expect(newer.sequence).toBe(1n);
    expect(await store.abandonPendingAt(0n)).toBe(false);
    expect((await store.state()).pendingHeader?.equals(newer)).toBe(true);
    expect((await store.state()).nextSequence).toBe(2n);
  });

  it("reports that nothing was abandoned when nothing is pending", async () => {
    const { store } = await faulty();
    expect(await store.abandonPendingAt(0n)).toBe(false);
    expect((await store.state()).nextSequence).toBe(0n);
  });

  it("re-checks the sequence after losing a CAS race", async () => {
    const { backend, store } = await faulty();
    await reserve(store, 1);
    // A rival gets in between the abandon's read and its write.
    backend.faults.push(fault("put", STATE, 0, "race"));
    expect(await store.abandonPendingAt(0n)).toBe(false);
    expect(backend.faults).toHaveLength(0);
    const state = await store.state();
    expect(state.pendingHeader?.messageId).toEqual(uuidV7(99));
    expect(state.pendingHeader?.sequence).toBe(1n);
  });
});

async function backendWithOneMessage(): Promise<MemoryChannelStorage> {
  const backend = new MemoryChannelStorage();
  const store = new ChannelStore(backend, channelId);
  await store.initialize();
  await store.append(request(30, 30n), utf8("record"), channelMasterKey, signingSecretKey);
  return backend;
}

function request(byte: number, timestampNs: bigint) {
  return {
    messageId: uuidV7(byte), timestampNs, originatorId, keyEpoch: 0n, contentType: "text/plain",
  };
}

function uuidV7(byte: number): Uint8Array {
  const value = new Uint8Array(16).fill(byte);
  value[6] = 0x70 | (byte & 0x0f);
  value[8] = 0x80 | (byte & 0x3f);
  return value;
}

function metadataSource(values: MessageMetadata[]) {
  const queue = [...values];
  return { next: () => {
    const value = queue.shift();
    if (value === undefined) throw new Error("metadata exhausted");
    return value;
  } };
}

function providerFor(receiverId: Uint8Array): ReceiverEpochKeyProvider {
  const receiver = activeDefinition.receiver(receiverId)!;
  return {
    publicKey: receiver.publicKey,
    openGrant: (_epoch, _grant) => channelMasterKey,
  };
}

function operation(name: string): Record<string, unknown> {
  return fixture.operation_cases.find((testCase) => testCase.name === name)!;
}

function expectCode(operation: () => unknown, code: string, name?: string): void {
  try { operation(); }
  catch (error) {
    expect(error instanceof ChannelProfileError).toBe(true);
    expect((error as ChannelProfileError).code).toBe(code);
    return;
  }
  throw new Error(`${name ?? code}: expected ${code}`);
}

async function expectCodeAsync(operation: () => Promise<unknown>, code: string): Promise<void> {
  try { await operation(); }
  catch (error) {
    expect(error instanceof ChannelProfileError).toBe(true);
    expect((error as ChannelProfileError).code).toBe(code);
    return;
  }
  throw new Error(`expected ${code}`);
}

function fromBase64(value: string): Uint8Array { return new Uint8Array(Buffer.from(value, "base64")); }
function toBase64(value: Uint8Array): string { return Buffer.from(value).toString("base64"); }
function fromHex(value: string): Uint8Array { return new Uint8Array(Buffer.from(value, "hex")); }
function concat(...values: Uint8Array[]): Uint8Array {
  const output = new Uint8Array(values.reduce((sum, value) => sum + value.length, 0));
  let offset = 0;
  for (const value of values) { output.set(value, offset); offset += value.length; }
  return output;
}
function bytesAreEqual(left: Uint8Array, right: Uint8Array): boolean {
  return left.length === right.length && left.every((byte, index) => byte === right[index]);
}
function utf8(value: string): Uint8Array { return new TextEncoder().encode(value); }
