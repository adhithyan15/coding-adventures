# frozen_string_literal: true

require "minitest/autorun"
require "coding_adventures_chief_of_staff_channel_epoch_activation"

# Sequence-scoped abandon. Recovery must give back only the reservation the
# caller made. These tests pin the three states a caller can find, and the race
# between finding one and writing it.
class TestAbandonAt < Minitest::Test
  Epoch = CodingAdventures::ChiefOfStaffChannelEpochActivation
  Crypto = CodingAdventures::ChiefOfStaffChannelCrypto
  Store = CodingAdventures::ChiefOfStaffChannelStore

  CHANNEL_ID = ["018f47a09b6c7def923456789abcdef0"].pack("H*")
  MESSAGE_ID = ["018f47a09b6c7def923456789abcdef1"].pack("H*")

  # An injected backend where, once a rival is armed, it runs just before the
  # next put reaches storage. The caller's compare-and-swap then carries a
  # stale revision and loses for real.
  class RivalBackend
    attr_accessor :rival

    def initialize(inner)
      @inner = inner
      @rival = nil
    end

    def initialize_backend = @inner.initialize_backend

    def get(namespace, key) = @inner.get(namespace, key)

    def put(value)
      rival = @rival
      @rival = nil
      rival&.call
      @inner.put(value)
    end

    def list(namespace, **options) = @inner.list(namespace, **options)
  end

  def setup
    @signer = Crypto::OriginatorSigningKey.from_seed("\x11".b * 32)
    receiver_key = Crypto::ReceiverKeyPair.from_private_key("\x41".b * 32)
    @definition = Store::ChannelDefinition.new(
      channel_id: CHANNEL_ID,
      originator: Store::OriginatorIdentity.new(agent_id: "originator", public_key: @signer.public_key),
      receivers: [Store::ReceiverIdentity.new(agent_id: "receiver-a", public_key: receiver_key.public_key)],
      created_at_ns: 1_725_000_000_000_000_000,
      key_epoch: 0
    )
    receiver_key.destroy
    @backend = Store::MemoryChannelStorage.new
    @custody = Epoch::InMemoryKeyCustody.new
    @store = Epoch::EpochActivationStore.open_for_testing(@backend, @custody, CHANNEL_ID)
    @store.create_epoch_channel(@definition, Crypto::ChannelMasterKey.from_bytes("\x22".b * 32))
  end

  def teardown
    @signer.destroy
  end

  # Make one publish reservation and return its sequence.
  def reserve
    request = Epoch::ActiveEpochAppendRequest.new(
      message_id: MESSAGE_ID, timestamp_ns: 1, originator_id: "originator",
      content_type: "application/octet-stream"
    )
    @store.reserve_publish_using_active_epoch(@definition, request, "payload").header.sequence
  end

  def assert_position(pending, next_sequence)
    state = @store.state
    actual = state.pending_header&.sequence
    pending.nil? ? assert_nil(actual) : assert_equal(pending, actual)
    assert_equal next_sequence, state.next_sequence
  end

  def test_clears_the_reservation_at_that_sequence
    sequence = reserve

    assert_equal true, @store.abandon_pending_at(sequence)
    assert_position(nil, 1)
  end

  def test_leaves_a_newer_reservation_when_the_sequence_is_stale
    stale = reserve
    assert_equal true, @store.abandon_pending_at(stale)
    newer = reserve

    assert_equal false, @store.abandon_pending_at(stale)
    assert_position(newer, 2)
  end

  def test_returns_false_when_nothing_is_pending
    assert_equal false, @store.abandon_pending_at(0)
    assert_position(nil, 0)
  end

  def test_rechecks_the_sequence_after_losing_the_race
    sequence = reserve
    backend = RivalBackend.new(@backend)
    store = Epoch::EpochActivationStore.open_for_testing(backend, @custody, CHANNEL_ID)
    backend.rival = lambda do
      refute_nil @store.abandon_pending
      reserve
    end

    assert_equal false, store.abandon_pending_at(sequence)
    assert_nil backend.rival, "the rival never ran"
    assert_position(sequence + 1, 2)
  end

  def test_refuses_a_sequence_that_is_not_a_u64
    sequence = reserve

    [-1, 1 << 64, 0.0, nil, "0"].each do |invalid|
      error = assert_raises(Epoch::EpochActivationError) { @store.abandon_pending_at(invalid) }
      assert_equal "corrupt_record", error.code
    end
    assert_position(sequence, 1)
  end
end
