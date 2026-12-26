defmodule CodingAdventures.ChiefOfStaffChannelStore.AppendSettleTest do
  @moduledoc """
  A failed commit inside `append!` (D18P, "One-call append"; issue 22547).

  `append!` owns its reservation: the caller never sees the header, so only
  that call can tidy up after it.

  `FaultyStorage` is the real in-memory backend, handed to the store like any
  other collaborator, except that chosen calls fail. Each fault names a call by
  its operation and key, lets `skip` matching calls through, then fires once.
  Nothing is patched.
  """
  use ExUnit.Case, async: true

  alias CodingAdventures.ChiefOfStaffChannelCrypto, as: Crypto
  alias CodingAdventures.ChiefOfStaffChannelStore, as: Profile

  alias CodingAdventures.ChiefOfStaffChannelStore.{
    AppendRequest,
    ChannelStore,
    MemoryChannelStorage,
    ProfileError,
    StoragePut
  }

  defmodule FaultyStorage do
    @moduledoc false
    defstruct [:inner, :faults]

    def new! do
      {:ok, faults} = Agent.start_link(fn -> [] end)
      %__MODULE__{inner: MemoryChannelStorage.new!(), faults: faults}
    end

    # A fault is {operation, key_part, skip, effect}.
    def arm(%__MODULE__{} = storage, faults), do: Agent.update(storage.faults, &(&1 ++ faults))

    def initialize(%__MODULE__{} = storage), do: MemoryChannelStorage.initialize(storage.inner)

    def get(%__MODULE__{} = storage, namespace, key) do
      run(storage, :get, key, fn -> MemoryChannelStorage.get(storage.inner, namespace, key) end)
    end

    def put(%__MODULE__{} = storage, value) do
      run(storage, :put, value.key, fn -> MemoryChannelStorage.put(storage.inner, value) end)
    end

    def list(%__MODULE__{} = storage, namespace, options),
      do: MemoryChannelStorage.list(storage.inner, namespace, options)

    defp run(storage, operation, key, call) do
      case Agent.get_and_update(storage.faults, &due(&1, operation, key, [])) do
        nil ->
          call.()

        # Fail without touching storage.
        :refuse ->
          raise "injected fault"

        # Perform the write, then report failure: a lost acknowledgement.
        :land_then_refuse ->
          call.()
          raise "injected fault"

        # Another writer acts first, then this call fails.
        {:act_then_refuse, rival} ->
          rival.()
          raise "injected fault"

        # Another writer acts first, then this call runs as asked.
        {:act_then_call, rival} ->
          rival.()
          call.()
      end
    end

    # Pops the effect owed to this call, if any.
    defp due([], _operation, _key, seen), do: {nil, Enum.reverse(seen)}

    defp due([{operation, part, skip, effect} = fault | rest], operation, key, seen) do
      cond do
        not String.contains?(key, part) -> due(rest, operation, key, [fault | seen])
        skip > 0 -> {nil, Enum.reverse(seen, [{operation, part, skip - 1, effect} | rest])}
        true -> {effect, Enum.reverse(seen, rest)}
      end
    end

    defp due([fault | rest], operation, key, seen),
      do: due(rest, operation, key, [fault | seen])
  end

  @fixture Path.expand("../../../../fixtures/chief-of-staff-channel/v1/manifest.json", __DIR__)
           |> File.read!()
           |> Jason.decode!()
  @definition_case hd(@fixture["definition_cases"])
  @definition @definition_case
              |> Map.fetch!("d18c_b64")
              |> Base.decode64!()
              |> Profile.definition_deserialize()
  @channel_id @definition.channel_id
  @originator_id @definition.originator.agent_id
  @receiver_id @definition_case
               |> Map.fetch!("canonical_receiver_ids_b64")
               |> hd()
               |> Base.decode64!()
  @signing_seed Base.decode16!(@fixture["test_keys"]["originator_signing_seed_hex"],
                  case: :lower
                )
  @signing_secret_key elem(CodingAdventures.Ed25519.generate_keypair(@signing_seed), 1)
  @master_key Base.decode16!(@fixture["test_keys"]["channel_master_key_hex"], case: :lower)

  @state_key "/state/next-sequence"
  @message_key "/messages/"

  setup do
    backend = FaultyStorage.new!()
    store = ChannelStore.new!(backend, @channel_id)
    ChannelStore.initialize!(store)
    %{backend: backend, store: store}
  end

  test "a failed message write gives the reservation back", %{backend: backend, store: store} do
    FaultyStorage.arm(backend, [{:put, @message_key, 0, :refuse}])
    assert_code("storage_error", fn -> append(store, 1) end)
    assert stored(store) == []
    # The failed sequence stays consumed.
    assert_next_append(store, 1)
  end

  test "an unreadable state during commit gives the reservation back",
       %{backend: backend, store: store} do
    # State read 0 is the reservation's; read 1 is the commit's.
    FaultyStorage.arm(backend, [{:get, @state_key, 1, :refuse}])
    assert_code("storage_error", fn -> append(store, 1) end)
    assert_next_append(store, 1)
  end

  # Row "holds exactly this message": the clear of the pending mark fails,
  # either before or after taking effect.
  for effect <- [:refuse, :land_then_refuse] do
    test "a stored message is finished, not abandoned, when clearing fails (#{effect})",
         %{backend: backend, store: store} do
      # State put 0 reserves; put 1 clears the pending header.
      FaultyStorage.arm(backend, [{:put, @state_key, 1, unquote(effect)}])
      message = append(store, 1)
      assert_stored(store, message)
      assert pending(store) == nil
      assert ChannelStore.acknowledge!(store, @receiver_id, 0) == 1
      assert_next_append(store, 1)
    end
  end

  test "a message write that lands but reports failure is finished",
       %{backend: backend, store: store} do
    FaultyStorage.arm(backend, [{:put, @message_key, 0, :land_then_refuse}])
    message = append(store, 1)
    assert_stored(store, message)
    assert_next_append(store, 1)
  end

  # The retry finds another writer's reservation: ours is already cleared, so
  # the stored message is still a success and theirs is left alone.
  test "a stored message succeeds when another header is pending",
       %{backend: backend, store: store} do
    FaultyStorage.arm(backend, [{:put, @state_key, 1, {:act_then_refuse, rival(backend)}}])
    message = append(store, 1)
    assert_stored(store, message)
    assert pending(store).message_id == uuid7(99)
  end

  test "a stored message that cannot be finished stays readable and pending",
       %{backend: backend, store: store} do
    FaultyStorage.arm(backend, [
      {:put, @state_key, 1, :refuse},
      {:put, @state_key, 0, :refuse}
    ])

    assert_not_released(0, "storage_error", "storage_error", fn -> append(store, 1) end)
    assert pending(store).sequence == 0
    assert length(stored(store)) == 1
    # Recovery: clearing the mark loses nothing.
    assert ChannelStore.abandon_pending!(store).sequence == 0
    assert length(stored(store)) == 1
    assert_next_append(store, 1)
  end

  test "another writer's reservation is left alone", %{backend: backend, store: store} do
    FaultyStorage.arm(backend, [{:put, @message_key, 0, {:act_then_refuse, rival(backend)}}])
    assert_code("storage_error", fn -> append(store, 1) end)
    theirs = pending(store)
    assert theirs.message_id == uuid7(99)
    # And an append that never got a reservation touches nothing.
    assert_code("pending_append", fn -> append(store, 3) end)
    assert pending(store) == theirs
  end

  # Our abandon loses its compare-and-swap to the rival. The retry must test
  # ownership again, or it would remove the rival's reservation.
  test "a lost abandon race rechecks whose reservation is pending",
       %{backend: backend, store: store} do
    FaultyStorage.arm(backend, [
      {:put, @message_key, 0, :refuse},
      {:put, @state_key, 1, {:act_then_call, rival(backend)}}
    ])

    assert_code("storage_error", fn -> append(store, 1) end)
    assert pending(store).message_id == uuid7(99)
  end

  test "a refused abandon reports both failures and can be recovered",
       %{backend: backend, store: store} do
    FaultyStorage.arm(backend, [
      {:put, @message_key, 0, :refuse},
      {:put, @state_key, 1, :refuse}
    ])

    error =
      assert_not_released(0, "storage_error", "storage_error", fn -> append(store, 1) end)

    assert Exception.message(error) ==
             "storage_error; the reservation at sequence 0 was not released: storage_error"

    assert pending(store).sequence == 0
    assert ChannelStore.abandon_pending!(store).sequence == 0
    assert_next_append(store, 1)
  end

  # Row "cannot be read". The message did land, but `append!` cannot know that.
  test "an unreadable message slot is not abandoned", %{backend: backend, store: store} do
    FaultyStorage.arm(backend, [
      {:put, @message_key, 0, :land_then_refuse},
      {:get, @message_key, 0, :refuse}
    ])

    assert_not_released(0, "storage_error", "storage_error", fn -> append(store, 1) end)
    assert pending(store).sequence == 0
    assert length(stored(store)) == 1
  end

  # Row "holds anything else".
  test "a slot holding other bytes is not abandoned", %{backend: backend, store: store} do
    occupy(backend, Profile.message_content_type(), "someone else's")
    assert_not_released(0, "conflicting_record", "conflicting_record", fn -> append(store, 1) end)
    assert pending(store).sequence == 0
  end

  # The content type is part of "exactly this message".
  test "our bytes under another content type are not this message",
       %{backend: backend, store: store} do
    scratch = ChannelStore.new!(MemoryChannelStorage.new!(), @channel_id)
    ChannelStore.initialize!(scratch)
    body = Crypto.message_serialize(append(scratch, 1))
    occupy(backend, "application/octet-stream", body)
    assert_not_released(0, "conflicting_record", "conflicting_record", fn -> append(store, 1) end)
    assert pending(store).sequence == 0
  end

  # A commit can also fail before writing anything, here on an unusable signing
  # key. The slot is empty, so the reservation is given back.
  test "failed encryption gives the reservation back", %{store: store} do
    assert_code("crypto_error", fn ->
      ChannelStore.append!(store, request(1), <<1>>, @master_key, <<1>>)
    end)

    assert pending(store) == nil
    assert_next_append(store, 1)
  end

  # `abandon_pending_at!` is the recovery call: it removes the reservation at the
  # named sequence and no other.
  describe "abandon_pending_at!" do
    test "clears the reservation at that sequence", %{store: store} do
      reserve(store, 1)
      assert ChannelStore.abandon_pending_at!(store, 0) == true
      assert pending(store) == nil
      # `next_sequence` is unchanged: 0 stays consumed.
      assert ChannelStore.state!(store).next_sequence == 1
      assert_next_append(store, 1)
    end

    test "leaves a newer reservation alone when the sequence is stale", %{store: store} do
      reserve(store, 1)
      assert ChannelStore.abandon_pending_at!(store, 0) == true
      newer = reserve(store, 3)
      assert newer.sequence == 1

      assert ChannelStore.abandon_pending_at!(store, 0) == false
      assert pending(store) == newer
    end

    test "returns false when nothing is pending", %{store: store} do
      assert ChannelStore.abandon_pending_at!(store, 0) == false
      assert ChannelStore.state!(store).next_sequence == 0
    end

    # The read sees our sequence, then the rival replaces the reservation, so the
    # compare-and-swap loses. The retry must look at the sequence again.
    test "a lost race rechecks which sequence is pending", %{backend: backend, store: store} do
      reserve(store, 1)
      FaultyStorage.arm(backend, [{:put, @state_key, 0, {:act_then_call, rival(backend)}}])

      assert ChannelStore.abandon_pending_at!(store, 0) == false
      assert pending(store).message_id == uuid7(99)
      assert pending(store).sequence == 1
    end
  end

  defp reserve(store, value),
    do: ChannelStore.reserve_append!(store, request(value), <<value>>)

  defp occupy(backend, content_type, body) do
    MemoryChannelStorage.put(backend.inner, %StoragePut{
      namespace: Profile.storage_namespace(),
      key: Profile.message_key(@channel_id, 0),
      content_type: content_type,
      body: body,
      if_absent: true
    })
  end

  # The rival abandons our reservation and takes one of its own. It writes to
  # the inner backend, so it consumes none of the armed faults.
  defp rival(backend) do
    fn ->
      store = ChannelStore.new!(backend.inner, @channel_id)
      ChannelStore.abandon_pending!(store)
      ChannelStore.reserve_append!(store, request(99), "rival")
    end
  end

  defp append(store, value) do
    ChannelStore.append!(store, request(value), <<value>>, @master_key, @signing_secret_key)
  end

  # The channel is free: the next append takes `sequence` and commits.
  defp assert_next_append(store, sequence) do
    assert append(store, 2).sequence == sequence
    assert pending(store) == nil
  end

  defp pending(store), do: ChannelStore.state!(store).pending_header
  defp stored(store), do: ChannelStore.read_messages!(store, 0, 10).messages

  # The only stored message is the one `append!` returned.
  defp assert_stored(store, message) do
    assert [only] = stored(store)
    assert Crypto.message_serialize(only) == Crypto.message_serialize(message)
  end

  defp assert_code(code, operation) do
    error = assert_raise ProfileError, operation
    assert error.code == code
    error
  end

  # The whole report: the sequence, both failures, and the portable code, which
  # is the commit's.
  defp assert_not_released(sequence, cause, release, operation) do
    error = assert_code(cause, operation)
    assert %{sequence: ^sequence, cause: %{code: ^cause}, release: %{code: ^release}} = error
    error
  end

  defp request(value) do
    %AppendRequest{
      message_id: uuid7(value),
      timestamp_ns: value,
      originator_id: @originator_id,
      key_epoch: 0,
      content_type: "text/plain"
    }
  end

  # A recognisable UUIDv7: every byte is `value`, with version and variant set.
  defp uuid7(value) do
    <<value, value, value, value, value, value, 0x70, value, 0x80, value, value, value, value,
      value, value, value>>
  end
end
