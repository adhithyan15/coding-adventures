defmodule CodingAdventures.ChiefOfStaffChannelEpochActivation.AbandonAtTest do
  @moduledoc """
  Sequence-scoped abandon. Recovery must give back only the reservation the
  caller made. These tests pin the three states a caller can find, and the race
  between finding one and writing it.
  """

  use ExUnit.Case, async: true

  alias CodingAdventures.ChiefOfStaffChannelCrypto.KeyGrantProfile, as: Grants
  alias CodingAdventures.ChiefOfStaffChannelStore, as: Profile
  alias CodingAdventures.ChiefOfStaffChannelStore.MemoryChannelStorage
  alias CodingAdventures.ChiefOfStaffChannelEpochActivation.ActivationError
  alias CodingAdventures.ChiefOfStaffChannelEpochActivation.ActiveEpochAppendRequest
  alias CodingAdventures.ChiefOfStaffChannelEpochActivation.Custody.InMemory
  alias CodingAdventures.ChiefOfStaffChannelEpochActivation.Store, as: EpochStore

  @channel_id Base.decode16!("018f47a09b6c7def923456789abcdef0", case: :lower)
  @message_id Base.decode16!("018f47a09b6c7def923456789abcdef1", case: :lower)

  defmodule RivalBackend do
    @moduledoc """
    An injected backend where, once a rival is armed, it runs just before the
    next put reaches storage. The caller's compare-and-swap then carries a
    stale revision and loses for real.
    """
    alias CodingAdventures.ChiefOfStaffChannelStore.MemoryChannelStorage

    @enforce_keys [:inner, :rival]
    defstruct @enforce_keys

    def initialize(%__MODULE__{inner: inner}), do: MemoryChannelStorage.initialize(inner)

    def get(%__MODULE__{inner: inner}, namespace, key),
      do: MemoryChannelStorage.get(inner, namespace, key)

    def put(%__MODULE__{inner: inner, rival: rival}, value) do
      case Agent.get_and_update(rival, fn armed -> {armed, nil} end) do
        nil -> :ok
        operation -> operation.()
      end

      MemoryChannelStorage.put(inner, value)
    end

    def list(%__MODULE__{inner: inner}, namespace, options),
      do: MemoryChannelStorage.list(inner, namespace, options)
  end

  setup do
    signer = Grants.originator_signing_key_from_seed(:binary.copy(<<0x11>>, 32))
    receiver_key = Grants.receiver_key_pair_from_private_key(:binary.copy(<<0x41>>, 32))
    receiver = Profile.new_receiver!("receiver-a", Grants.receiver_public_key(receiver_key))

    definition =
      Profile.new_definition!(
        @channel_id,
        Profile.new_originator!("originator", Grants.originator_public_key(signer)),
        [receiver],
        1_725_000_000_000_000_000,
        0
      )

    backend = MemoryChannelStorage.new!()
    custody = InMemory.new!()
    store = EpochStore.open_for_testing(backend, custody, @channel_id)
    cmk = Grants.channel_master_key_from_bytes(:binary.copy(<<0x22>>, 32))
    EpochStore.create_epoch_channel(store, definition, cmk)

    %{definition: definition, backend: backend, custody: custody, store: store}
  end

  # Make one publish reservation and return its sequence.
  defp reserve(context) do
    request = %ActiveEpochAppendRequest{
      message_id: @message_id,
      timestamp_ns: 1,
      originator_id: "originator",
      content_type: "application/octet-stream"
    }

    reservation =
      EpochStore.reserve_publish_using_active_epoch(
        context.store,
        context.definition,
        request,
        "payload"
      )

    reservation.header.sequence
  end

  # The pending sequence (or nil) and the next sequence.
  defp position(context) do
    state = EpochStore.state(context.store)
    {state.pending_header && state.pending_header.sequence, state.next_sequence}
  end

  test "clears the reservation at that sequence", context do
    sequence = reserve(context)

    assert EpochStore.abandon_pending_at(context.store, sequence) == true
    assert position(context) == {nil, 1}
  end

  test "leaves a newer reservation when the sequence is stale", context do
    stale = reserve(context)
    assert EpochStore.abandon_pending_at(context.store, stale) == true
    newer = reserve(context)

    assert EpochStore.abandon_pending_at(context.store, stale) == false
    assert position(context) == {newer, 2}
  end

  test "returns false when nothing is pending", context do
    assert EpochStore.abandon_pending_at(context.store, 0) == false
    assert position(context) == {nil, 0}
  end

  test "rechecks the sequence after losing the race", context do
    sequence = reserve(context)
    {:ok, rival} = Agent.start_link(fn -> nil end)
    backend = %RivalBackend{inner: context.backend, rival: rival}
    store = EpochStore.open_for_testing(backend, context.custody, @channel_id)

    Agent.update(rival, fn _ ->
      fn ->
        assert EpochStore.abandon_pending(context.store) != nil
        reserve(context)
      end
    end)

    assert EpochStore.abandon_pending_at(store, sequence) == false
    assert Agent.get(rival, & &1) == nil, "the rival never ran"
    assert position(context) == {sequence + 1, 2}
  end

  test "refuses a sequence that is not a u64", context do
    sequence = reserve(context)

    for invalid <- [-1, Bitwise.bsl(1, 64), 0.0, nil, "0"] do
      error =
        assert_raise ActivationError, fn ->
          EpochStore.abandon_pending_at(context.store, invalid)
        end

      assert error.code == "corrupt_record"
    end

    assert position(context) == {sequence, 1}
  end
end
