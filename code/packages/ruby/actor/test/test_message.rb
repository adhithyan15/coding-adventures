# frozen_string_literal: true

require "json"
require "securerandom"
require "stringio"
require_relative "test_helper"

# ═══════════════════════════════════════════════════════════════
# Message Tests
# ═══════════════════════════════════════════════════════════════
#
# These tests verify that Message:
#   - Creates correctly with all fields
#   - Is immutable (frozen after creation)
#   - Generates unique IDs and monotonically increasing timestamps
#   - Serializes/deserializes via the binary wire format
#   - Handles text, JSON, and binary payloads
#   - Rejects invalid/future wire format versions
#
module CodingAdventures
  module ActorTests
    module MessageTests
      extend Matchers

      Message = CodingAdventures::Actor::Message
      VersionError = CodingAdventures::Actor::VersionError
      InvalidFormatError = CodingAdventures::Actor::InvalidFormatError
      suite = ActorTests.suite

      # ─── Test 1: Create message with all fields ─────────────────
      #
      # Verify that all properties return the values set at creation time.
      suite.add("message/create_message") do |_ctx|
        Matchers.verify do
          msg = Message.new(
            sender_id: "actor_1",
            content_type: "text/plain",
            payload: "hello world",
            metadata: {"key" => "value"}
          )

          expect(msg.id).to_be_a(String)
          expect(msg.id.empty?).to_be_falsy
          expect(msg.timestamp).to_be_a(Integer)
          expect(msg.sender_id).to_equal("actor_1")
          expect(msg.content_type).to_equal("text/plain")
          expect(msg.payload).to_equal("hello world".b)
          expect(msg.metadata).to_equal({"key" => "value"})
        end
      end

      # ─── Test 2: Immutability ───────────────────────────────────
      #
      # Messages are frozen after creation. Any attempt to modify
      # them should raise a FrozenError (or RuntimeError on older Ruby).
      suite.add("message/immutability") do |_ctx|
        Matchers.verify do
          msg = Message.text(sender_id: "a", payload: "hello")

          expect(msg.frozen?).to_be_truthy
          expect(-> { msg.instance_variable_set(:@sender_id, "b") }).to_raise(FrozenError)
        end
      end

      # ─── Test 3: Unique IDs ────────────────────────────────────
      #
      # Every message gets a unique UUID. Creating 1000 messages
      # should produce 1000 distinct IDs.
      suite.add("message/unique_ids") do |_ctx|
        Matchers.verify do
          ids = 1000.times.map do
            Message.text(sender_id: "a", payload: "x").id
          end

          expect(ids.uniq).to_have_length(1000)
        end
      end

      # ─── Test 4: Timestamp ordering ─────────────────────────────
      #
      # Messages created sequentially should have monotonically
      # non-decreasing timestamps (monotonic clock guarantee).
      suite.add("message/timestamp_ordering") do |_ctx|
        Matchers.verify do
          messages = 10.times.map do
            Message.text(sender_id: "a", payload: "x")
          end

          messages.each_cons(2) do |earlier, later|
            expect(later.timestamp).to_be_greater_than_or_equal(earlier.timestamp)
          end
        end
      end

      # ─── Test 5: Wire format round-trip (text) ──────────────────
      #
      # Serialize a text message to bytes, deserialize it back,
      # verify all fields are identical.
      suite.add("message/wire_format_round_trip_text") do |_ctx|
        Matchers.verify do
          original = Message.text(
            sender_id: "agent_1",
            payload: "hello world",
            metadata: {"trace" => "abc123"}
          )

          bytes = original.to_bytes
          restored = Message.from_bytes(bytes)

          expect(restored.id).to_equal(original.id)
          expect(restored.timestamp).to_equal(original.timestamp)
          expect(restored.sender_id).to_equal(original.sender_id)
          expect(restored.content_type).to_equal(original.content_type)
          expect(restored.payload).to_equal(original.payload)
          expect(restored.metadata).to_equal(original.metadata)
        end
      end

      # ─── Test 6: Wire format round-trip (binary) ────────────────
      #
      # A PNG file starts with an 8-byte magic signature. Verify
      # that binary data survives serialization without corruption.
      suite.add("message/wire_format_round_trip_binary") do |_ctx|
        Matchers.verify do
          png_header = [137, 80, 78, 71, 13, 10, 26, 10].pack("C*")

          original = Message.binary(
            sender_id: "camera",
            content_type: "image/png",
            payload: png_header
          )

          bytes = original.to_bytes
          restored = Message.from_bytes(bytes)

          expect(restored.payload).to_equal(original.payload)
          expect(restored.content_type).to_equal("image/png")
        end
      end

      # ─── Test 7: Metadata passthrough ──────────────────────────
      #
      # Metadata key-value pairs must survive serialization intact.
      suite.add("message/metadata_passthrough") do |_ctx|
        Matchers.verify do
          meta = {
            "correlation_id" => "req_abc123",
            "priority" => "high",
            "width" => "1920"
          }

          original = Message.text(sender_id: "a", payload: "test", metadata: meta)
          restored = Message.from_bytes(original.to_bytes)

          expect(restored.metadata).to_equal(meta)
        end
      end

      # ─── Test 8: Empty payload ─────────────────────────────────
      #
      # A message with zero bytes of payload should work correctly.
      suite.add("message/empty_payload") do |_ctx|
        Matchers.verify do
          msg = Message.new(
            sender_id: "a",
            content_type: "text/plain",
            payload: ""
          )

          expect(msg.payload.bytesize).to_equal(0)

          restored = Message.from_bytes(msg.to_bytes)
          expect(restored.payload.bytesize).to_equal(0)
        end
      end

      # ─── Test 9: Large payload ─────────────────────────────────
      #
      # A 1MB binary payload should serialize and deserialize correctly.
      suite.add("message/large_payload") do |_ctx|
        Matchers.verify do
          large_data = SecureRandom.random_bytes(1_048_576)

          msg = Message.binary(
            sender_id: "uploader",
            content_type: "application/octet-stream",
            payload: large_data
          )

          restored = Message.from_bytes(msg.to_bytes)
          expect(restored.payload).to_equal(large_data)
          expect(restored.payload.bytesize).to_equal(1_048_576)
        end
      end

      # ─── Test 10: Content type preserved ────────────────────────
      suite.add("message/content_type_preserved") do |_ctx|
        Matchers.verify do
          msg = Message.new(
            sender_id: "a",
            content_type: "video/mp4",
            payload: "fake_video_data"
          )

          restored = Message.from_bytes(msg.to_bytes)
          expect(restored.content_type).to_equal("video/mp4")
        end
      end

      # ─── Test 11: Convenience constructors ──────────────────────
      #
      # Message.text, Message.json, and Message.binary should produce
      # messages with the correct content_type and payload encoding.
      suite.add("message/convenience_constructors") do |_ctx|
        Matchers.verify do
          text_msg = Message.text(sender_id: "a", payload: "hello")
          expect(text_msg.content_type).to_equal("text/plain")
          expect(text_msg.payload_text).to_equal("hello")

          json_msg = Message.json(sender_id: "a", payload: {"key" => "value"})
          expect(json_msg.content_type).to_equal("application/json")
          expect(json_msg.payload_json).to_equal({"key" => "value"})

          bin_msg = Message.binary(
            sender_id: "a",
            content_type: "image/jpeg",
            payload: "\xFF\xD8\xFF".b
          )
          expect(bin_msg.content_type).to_equal("image/jpeg")
          expect(bin_msg.payload).to_equal("\xFF\xD8\xFF".b)
        end
      end

      # ─── Test 12: payload_text ──────────────────────────────────
      suite.add("message/payload_text") do |_ctx|
        Matchers.verify do
          msg = Message.text(sender_id: "a", payload: "hello world")
          expect(msg.payload_text).to_equal("hello world")
          expect(msg.payload_text.encoding).to_equal(Encoding::UTF_8)
        end
      end

      # ─── Test 13: payload_json ──────────────────────────────────
      suite.add("message/payload_json") do |_ctx|
        Matchers.verify do
          data = {"users" => [1, 2, 3], "active" => true}
          msg = Message.json(sender_id: "a", payload: data)
          expect(msg.payload_json).to_equal(data)
        end
      end

      # ─── Test 14: Envelope-only serialization ───────────────────
      #
      # envelope_to_json produces JSON without the payload, useful
      # for indexing or logging without touching large binary data.
      suite.add("message/envelope_to_json") do |_ctx|
        Matchers.verify do
          msg = Message.text(sender_id: "a", payload: "big data here")
          json_str = msg.envelope_to_json
          parsed = JSON.parse(json_str)

          expect(parsed["id"]).to_equal(msg.id)
          expect(parsed["timestamp"]).to_equal(msg.timestamp)
          expect(parsed["sender_id"]).to_equal("a")
          expect(parsed["content_type"]).to_equal("text/plain")
          expect(parsed).not.to_contain("payload")
        end
      end

      # ─── Test 15: Wire format magic ─────────────────────────────
      #
      # The first 4 bytes of serialized data should be "ACTM".
      suite.add("message/wire_format_magic") do |_ctx|
        Matchers.verify do
          msg = Message.text(sender_id: "a", payload: "test")
          bytes = msg.to_bytes

          expect(bytes[0, 4]).to_equal("ACTM".b)
        end
      end

      # ─── Test 16: Wire format version ──────────────────────────
      #
      # The 5th byte should be the WIRE_VERSION (currently 1).
      suite.add("message/wire_format_version") do |_ctx|
        Matchers.verify do
          msg = Message.text(sender_id: "a", payload: "test")
          bytes = msg.to_bytes

          expect(bytes[4].unpack1("C")).to_equal(Message::WIRE_VERSION)
        end
      end

      # ─── Test 17: Future version rejection ──────────────────────
      #
      # If we receive data with a version higher than what we support,
      # we must raise VersionError — not crash with a confusing error.
      suite.add("message/future_version_rejection") do |_ctx|
        Matchers.verify do
          msg = Message.text(sender_id: "a", payload: "test")
          bytes = msg.to_bytes.dup
          bytes[4] = [99].pack("C")

          expect(-> { Message.from_bytes(bytes) }).to_raise(VersionError, message: /99/)
        end
      end

      # ─── Test 18: Corrupt magic rejection ──────────────────────
      #
      # Data that doesn't start with "ACTM" is not an actor message.
      suite.add("message/corrupt_magic_rejection") do |_ctx|
        Matchers.verify do
          bad_data = "XXXX" + ("\x00" * 13) + "some data"

          expect(-> { Message.from_bytes(bad_data) }).to_raise(InvalidFormatError)
        end
      end

      # ─── Test 19: Stream reading ────────────────────────────────
      #
      # from_io reads exactly one message from a stream and leaves
      # the stream positioned at the start of the next message.
      suite.add("message/stream_reading") do |_ctx|
        Matchers.verify do
          msg1 = Message.text(sender_id: "a", payload: "first")
          msg2 = Message.text(sender_id: "b", payload: "second")

          combined = msg1.to_bytes + msg2.to_bytes
          io = StringIO.new(combined)

          restored1 = Message.from_io(io)
          expect(restored1.id).to_equal(msg1.id)
          expect(restored1.payload_text).to_equal("first")

          restored2 = Message.from_io(io)
          expect(restored2.id).to_equal(msg2.id)
          expect(restored2.payload_text).to_equal("second")

          expect(Message.from_io(io)).to_be_nil
        end
      end
    end
  end
end

exit(CodingAdventures::TestBootstrap::Harness.run_main(CodingAdventures::ActorTests.suite, ARGV)) if __FILE__ == $PROGRAM_NAME
