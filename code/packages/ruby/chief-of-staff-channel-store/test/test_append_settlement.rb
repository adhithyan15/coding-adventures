# frozen_string_literal: true

require "minitest/autorun"
require "coding_adventures_chief_of_staff_channel_store"

# A failed commit inside +ChannelStore#append+ (D18P, "One-call append").
#
# +append+ owns its reservation: the caller never sees the header. So the only
# way to test what it does when storage misbehaves is to make storage
# misbehave. +FaultyBackend+ below is the real in-memory backend, injected
# through the ordinary storage interface, except that chosen calls fail.
class TestAppendSettlement < Minitest::Test
  Store = CodingAdventures::ChiefOfStaffChannelStore
  Crypto = CodingAdventures::ChiefOfStaffChannelCrypto

  CHANNEL_ID = [1, 2, 3, 4, 5, 6, 0x70, 8, 0x80, 10, 11, 12, 13, 14, 15, 16].pack("C*").freeze
  MASTER_KEY = ([7].pack("C") * 32).b.freeze
  _, SIGNING_SECRET_KEY = CodingAdventures::Ed25519.generate_keypair(([9].pack("C") * 32).b)
  RECEIVER_ID = "receiver".b.freeze
  STATE = "/state/next-sequence"
  MESSAGE = "/messages/"

  # One planned failure. It names a call by operation and key, lets +skip+
  # matching calls through, and then fires once. Effects:
  #
  #   :refuse            fail without touching storage
  #   :land_then_refuse  perform the write, then report failure (lost reply)
  #   :supersede         another writer takes over the channel first (ours is
  #                      abandoned, theirs reserved), then this call fails
  #   :race              another writer takes over, then this write proceeds
  #                      and so loses its compare-and-swap
  #   :malformed         a read returns a broken record, whose raw error is
  #                      not a ChannelProfileError
  Fault = Struct.new(:call, :key, :skip, :effect)

  class MalformedRecord
    def content_type = raise(TypeError, "secret record text")
  end

  class FaultyBackend
    attr_reader :faults

    def initialize(rival)
      @inner = Store::MemoryChannelStorage.new
      @faults = []
      @rival = rival
    end

    def initialize_backend = @inner.initialize_backend

    def get(namespace, key)
      case due(:get, key)
      when nil then @inner.get(namespace, key)
      when :malformed then MalformedRecord.new
      else raise IOError, "injected fault"
      end
    end

    def put(value)
      case due(:put, value.key)
      when nil then return @inner.put(value)
      when :land_then_refuse then @inner.put(value)
      when :supersede then @rival.call(@inner)
      when :race
        @rival.call(@inner)
        return @inner.put(value)
      end
      raise IOError, "injected fault"
    end

    def list(namespace, **options) = @inner.list(namespace, **options)

    private

    def due(call, key)
      index = @faults.index { |fault| fault.call == call && key.include?(fault.key) }
      return nil if index.nil?

      fault = @faults[index]
      if fault.skip.positive?
        fault.skip -= 1
        return nil
      end
      @faults.delete_at(index).effect
    end
  end

  def setup
    rival = lambda do |backend|
      other = Store::ChannelStore.new(backend, CHANNEL_ID)
      other.abandon_pending
      other.reserve_append(request(99), "rival".b)
    end
    @backend = FaultyBackend.new(rival)
    @store = Store::ChannelStore.new(@backend, CHANNEL_ID)
    @store.initialize_store
  end

  def test_a_failed_message_write_gives_the_reservation_back
    arm(:put, MESSAGE, 0, :refuse)
    error = append_error(1)
    assert_instance_of Store::ChannelProfileError, error
    assert_equal "storage_error", error.code
    assert_nil pending_sequence
    assert_empty stored
    # The failed sequence stays consumed.
    assert_next_append(1)
  end

  def test_a_commit_that_cannot_read_the_state_gives_the_reservation_back
    # Read 0 is the reservation's; read 1 is the commit's.
    arm(:get, STATE, 1, :refuse)
    assert_equal "storage_error", append_error(1).code
    assert_next_append(1)
  end

  def test_a_stored_message_is_finished_when_clearing_the_mark_is_refused
    assert_finished_after_failed_clear(:refuse)
  end

  def test_a_stored_message_is_finished_when_clearing_lands_but_reports_failure
    assert_finished_after_failed_clear(:land_then_refuse)
  end

  def test_a_message_write_that_lands_but_reports_failure_is_finished
    arm(:put, MESSAGE, 0, :land_then_refuse)
    message = append(1)
    assert_equal [bytes_of(message)], stored.map { |item| bytes_of(item) }
    assert_next_append(1)
  end

  def test_a_different_pending_header_on_retry_means_success
    arm(:put, STATE, 1, :supersede)
    message = append(1)
    assert_equal [bytes_of(message)], stored.map { |item| bytes_of(item) }
    assert_equal uuid7(99), @store.state.pending_header.message_id
  end

  def test_a_stored_message_that_cannot_be_finished_stays_readable_and_pending
    arm(:put, STATE, 1, :refuse)
    arm(:put, STATE, 0, :refuse)
    error = append_error(1)
    assert_instance_of Store::ReservationNotReleasedError, error
    assert_equal 0, error.sequence
    assert_equal 0, pending_sequence
    assert_equal 1, stored.length
    # Recovery: clearing the mark loses nothing.
    refute_nil @store.abandon_pending
    assert_equal 1, stored.length
    assert_next_append(1)
  end

  def test_another_writers_reservation_is_left_alone
    arm(:put, MESSAGE, 0, :supersede)
    error = append_error(1)
    assert_instance_of Store::ChannelProfileError, error
    assert_equal "storage_error", error.code
    rival = @store.state.pending_header
    assert_equal uuid7(99), rival.message_id
    # And an append that never got a reservation touches nothing.
    assert_equal "pending_append", append_error(3).code
    assert_equal rival, @store.state.pending_header
  end

  def test_abandonment_rechecks_the_header_after_losing_a_race
    arm(:put, MESSAGE, 0, :refuse)
    arm(:put, STATE, 1, :race)
    error = append_error(1)
    assert_instance_of Store::ChannelProfileError, error
    assert_equal uuid7(99), @store.state.pending_header.message_id
  end

  def test_a_refused_abandon_reports_both_failures_and_can_be_recovered
    arm(:put, MESSAGE, 0, :refuse)
    arm(:put, STATE, 1, :refuse)
    error = append_error(1)
    assert_instance_of Store::ReservationNotReleasedError, error
    assert_equal "storage_error", error.code
    assert_equal "storage_error; the reservation at sequence 0 was not released (storage_error)", error.message
    assert_instance_of Store::ChannelProfileError, error.cause
    assert_instance_of Store::ChannelProfileError, error.release
    refute_same error.cause, error.release
    assert_equal 0, pending_sequence
    refute_nil @store.abandon_pending
    assert_next_append(1)
  end

  def test_the_report_carries_no_text_from_a_raw_cause
    # The commit reads a broken state record, then the abandon is refused.
    arm(:get, STATE, 1, :malformed)
    arm(:put, STATE, 1, :refuse)
    error = assert_raises(Store::ReservationNotReleasedError) { append(1) }
    assert_equal "storage_error; the reservation at sequence 0 was not released (storage_error)", error.message
    assert_instance_of TypeError, error.cause
    assert_equal "secret record text", error.cause.message
  end

  def test_an_unreadable_message_slot_is_not_abandoned
    arm(:put, MESSAGE, 0, :land_then_refuse)
    arm(:get, MESSAGE, 0, :refuse)
    assert_instance_of Store::ReservationNotReleasedError, append_error(1)
    assert_equal 0, pending_sequence
    assert_equal 1, stored.length
  end

  def test_a_slot_holding_other_bytes_is_not_abandoned
    occupy_slot_zero(Store::MESSAGE_CONTENT_TYPE, "someone else's".b)
    assert_slot_conflict
  end

  def test_a_slot_holding_our_bytes_under_another_content_type_is_not_abandoned
    # Encryption is deterministic, so a twin channel yields our exact bytes.
    twin = Store::ChannelStore.new(Store::MemoryChannelStorage.new, CHANNEL_ID)
    twin.initialize_store
    ours = twin.append(request(1), [1].pack("C"), MASTER_KEY, SIGNING_SECRET_KEY)
    occupy_slot_zero("application/octet-stream", bytes_of(ours))
    assert_slot_conflict
  end

  # +abandon_pending_at+ is the recovery step for a reservation that was not
  # released. Sequence numbers are never reused, so naming one names exactly
  # one reservation: the caller's own, or nothing.

  def test_abandoning_at_the_pending_sequence_clears_it
    assert_equal 0, reserve(1)
    assert_equal true, @store.abandon_pending_at(0)
    assert_nil pending_sequence
    assert_equal 1, @store.state.next_sequence
    assert_next_append(1)
  end

  def test_abandoning_at_a_stale_sequence_leaves_the_newer_reservation
    assert_equal 0, reserve(1)
    assert_equal true, @store.abandon_pending_at(0)
    assert_equal 1, reserve(3)
    newer = @store.state.pending_header
    assert_equal false, @store.abandon_pending_at(0)
    assert_equal newer, @store.state.pending_header
    assert_equal 2, @store.state.next_sequence
  end

  def test_abandoning_when_nothing_is_pending_does_nothing
    assert_equal false, @store.abandon_pending_at(0)
    assert_equal 0, @store.state.next_sequence
  end

  def test_a_lost_abandon_race_leaves_the_rivals_reservation
    assert_equal 0, reserve(1)
    arm(:put, STATE, 0, :race)
    assert_equal false, @store.abandon_pending_at(0)
    assert_empty @backend.faults # the race really happened
    rival = @store.state.pending_header
    assert_equal uuid7(99), rival.message_id
    assert_equal 1, rival.sequence
    assert_equal 2, @store.state.next_sequence
  end

  def test_abandoning_at_something_that_is_not_a_sequence_is_refused
    assert_equal 0, reserve(1)
    [nil, "0", 0.0, -1, 2**64].each do |value|
      error = assert_raises(Store::ChannelProfileError) { @store.abandon_pending_at(value) }
      assert_equal "corrupt_record", error.code
    end
    assert_equal 0, pending_sequence
  end

  private

  def reserve(value) = @store.reserve_append(request(value), [value].pack("C")).sequence

  def arm(call, key, skip, effect) = @backend.faults << Fault.new(call, key, skip, effect)

  def occupy_slot_zero(content_type, body)
    @backend.put(Store::StoragePut.new(
      namespace: Store::STORAGE_NAMESPACE, key: Store::ChannelProfile.message_key(CHANNEL_ID, 0),
      content_type: content_type, body: body, if_absent: true
    ))
  end

  def assert_slot_conflict
    error = append_error(1)
    assert_instance_of Store::ReservationNotReleasedError, error
    assert_equal "conflicting_record", error.code
    assert_equal "conflicting_record", error.release.code
    assert_equal 0, pending_sequence
  end

  def assert_finished_after_failed_clear(effect)
    # Put 0 reserves; put 1 clears the pending header.
    arm(:put, STATE, 1, effect)
    message = append(1)
    assert_equal [bytes_of(message)], stored.map { |item| bytes_of(item) }
    assert_nil pending_sequence
    assert_equal 1, @store.acknowledge(RECEIVER_ID, 0)
    assert_next_append(1)
  end

  # The channel is free: the next append takes +sequence+ and commits.
  def assert_next_append(sequence)
    assert_equal sequence, append(2).sequence
    assert_nil @store.state.pending_header
  end

  def append(value)
    @store.append(request(value), [value].pack("C"), MASTER_KEY, SIGNING_SECRET_KEY)
  end

  def append_error(value) = assert_raises(Store::ChannelProfileError) { append(value) }

  def bytes_of(message) = Crypto.message_serialize(message)
  def stored = @store.read_messages(0, 10).messages
  def pending_sequence = @store.state.pending_header&.sequence

  def request(value)
    Store::AppendRequest.new(message_id: uuid7(value), timestamp_ns: value, originator_id: "originator".b, key_epoch: 0, content_type: "text/plain")
  end

  def uuid7(value)
    result = ([value].pack("C") * 16).b
    result.setbyte(6, 0x70 | value & 0x0f)
    result.setbyte(8, 0x80 | value & 0x3f)
    result
  end
end
