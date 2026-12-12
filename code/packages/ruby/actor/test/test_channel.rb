# frozen_string_literal: true

require_relative "test_helper"
require "tmpdir"

# ═══════════════════════════════════════════════════════════════
# Channel Tests
# ═══════════════════════════════════════════════════════════════
#
# These tests verify that Channel:
#   - Creates with correct id and name
#   - Appends messages and tracks sequence numbers
#   - Reads with offset and limit correctly
#   - Slices the log
#   - Persists to disk in binary format
#   - Recovers from disk files, including crash-truncated files
#
module CodingAdventures
  module ActorTests
    module ChannelTests
      extend Matchers

      Message = CodingAdventures::Actor::Message
      Channel = CodingAdventures::Actor::Channel
      suite = ActorTests.suite

      def self.make_msg(text, sender: "test")
        Message.text(sender_id: sender, payload: text)
      end

      # ─── Test 20: Create channel ────────────────────────────────
      suite.add("channel/create_channel") do |_ctx|
        Matchers.verify do
          ch = Channel.new(channel_id: "ch_001", name: "greetings")

          expect(ch.id).to_equal("ch_001")
          expect(ch.name).to_equal("greetings")
          expect(ch.created_at).to_be_a(Integer)
          expect(ch.length).to_equal(0)
        end
      end

      # ─── Test 21: Append and length ─────────────────────────────
      suite.add("channel/append_and_length") do |_ctx|
        Matchers.verify do
          ch = Channel.new(channel_id: "ch_001", name: "test")

          ch.append(make_msg("one"))
          ch.append(make_msg("two"))
          ch.append(make_msg("three"))

          expect(ch.length).to_equal(3)
        end
      end

      # ─── Test 22: Append returns sequence number ────────────────
      #
      # Sequence numbers are 0-indexed and monotonically increasing.
      suite.add("channel/append_returns_sequence_number") do |_ctx|
        Matchers.verify do
          ch = Channel.new(channel_id: "ch_001", name: "test")

          expect(ch.append(make_msg("first"))).to_equal(0)
          expect(ch.append(make_msg("second"))).to_equal(1)
          expect(ch.append(make_msg("third"))).to_equal(2)
        end
      end

      # ─── Test 23: Read from beginning ──────────────────────────
      suite.add("channel/read_from_beginning") do |_ctx|
        Matchers.verify do
          ch = Channel.new(channel_id: "ch_001", name: "test")
          5.times { |i| ch.append(make_msg("msg_#{i}")) }

          messages = ch.read(offset: 0, limit: 5)

          expect(messages).to_have_length(5)
          messages.each_with_index do |msg, i|
            expect(msg.payload_text).to_equal("msg_#{i}")
          end
        end
      end

      # ─── Test 24: Read with offset ──────────────────────────────
      suite.add("channel/read_with_offset") do |_ctx|
        Matchers.verify do
          ch = Channel.new(channel_id: "ch_001", name: "test")
          5.times { |i| ch.append(make_msg("msg_#{i}")) }

          messages = ch.read(offset: 2, limit: 3)

          expect(messages).to_have_length(3)
          expect(messages[0].payload_text).to_equal("msg_2")
          expect(messages[1].payload_text).to_equal("msg_3")
          expect(messages[2].payload_text).to_equal("msg_4")
        end
      end

      # ─── Test 25: Read past end ────────────────────────────────
      #
      # Reading past the end of the log returns an empty array —
      # the consumer is caught up.
      suite.add("channel/read_past_end") do |_ctx|
        Matchers.verify do
          ch = Channel.new(channel_id: "ch_001", name: "test")
          3.times { |i| ch.append(make_msg("msg_#{i}")) }

          messages = ch.read(offset: 5, limit: 10)
          expect(messages).to_equal([])
        end
      end

      # ─── Test 26: Read with limit ──────────────────────────────
      suite.add("channel/read_with_limit") do |_ctx|
        Matchers.verify do
          ch = Channel.new(channel_id: "ch_001", name: "test")
          10.times { |i| ch.append(make_msg("msg_#{i}")) }

          messages = ch.read(offset: 0, limit: 3)
          expect(messages).to_have_length(3)
        end
      end

      # ─── Test 27: Slice ─────────────────────────────────────────
      suite.add("channel/slice") do |_ctx|
        Matchers.verify do
          ch = Channel.new(channel_id: "ch_001", name: "test")
          5.times { |i| ch.append(make_msg("msg_#{i}")) }

          sliced = ch.slice(1, 4)

          expect(sliced).to_have_length(3)
          expect(sliced[0].payload_text).to_equal("msg_1")
          expect(sliced[1].payload_text).to_equal("msg_2")
          expect(sliced[2].payload_text).to_equal("msg_3")
        end
      end

      # ─── Test 28: Independent readers ──────────────────────────
      #
      # Two consumers reading the same channel at different offsets
      # get different views of the log.
      suite.add("channel/independent_readers") do |_ctx|
        Matchers.verify do
          ch = Channel.new(channel_id: "ch_001", name: "test")
          5.times { |i| ch.append(make_msg("msg_#{i}")) }

          batch_a = ch.read(offset: 3, limit: 10)
          expect(batch_a).to_have_length(2)
          expect(batch_a[0].payload_text).to_equal("msg_3")

          batch_b = ch.read(offset: 0, limit: 2)
          expect(batch_b).to_have_length(2)
          expect(batch_b[0].payload_text).to_equal("msg_0")
        end
      end

      # ─── Test 29: Append-only ──────────────────────────────────
      #
      # Verify there is no method to delete or modify messages.
      suite.add("channel/append_only") do |_ctx|
        Matchers.verify do
          ch = Channel.new(channel_id: "ch_001", name: "test")

          expect(ch.respond_to?(:delete)).to_be_falsy
          expect(ch.respond_to?(:remove)).to_be_falsy
          expect(ch.respond_to?(:update)).to_be_falsy
          expect(ch.respond_to?(:insert)).to_be_falsy
        end
      end

      # ─── Test 30: Binary persistence ───────────────────────────
      #
      # Persist a channel to disk, verify the file starts with "ACTM"
      # magic bytes.
      suite.add("channel/binary_persistence") do |_ctx|
        Matchers.verify do
          Dir.mktmpdir do |dir|
            ch = Channel.new(channel_id: "ch_001", name: "test-channel")
            ch.append(make_msg("hello"))
            ch.append(Message.binary(
              sender_id: "cam",
              content_type: "image/png",
              payload: "\x89PNG\r\n\x1a\n".b
            ))

            ch.persist(dir)

            path = File.join(dir, "test-channel.log")
            expect(File.exist?(path)).to_be_truthy

            data = File.binread(path)
            expect(data[0, 4]).to_equal("ACTM".b)
          end
        end
      end

      # ─── Test 31: Recovery ─────────────────────────────────────
      #
      # Persist a channel, recover it from disk, verify all messages
      # are restored.
      suite.add("channel/recovery") do |_ctx|
        Matchers.verify do
          Dir.mktmpdir do |dir|
            ch = Channel.new(channel_id: "ch_001", name: "recovery-test")
            ch.append(make_msg("first"))
            ch.append(make_msg("second"))
            ch.append(Message.binary(
              sender_id: "bin",
              content_type: "application/octet-stream",
              payload: "\x00\x01\x02\xFF".b
            ))

            ch.persist(dir)

            recovered = Channel.recover(dir, "recovery-test")
            expect(recovered.length).to_equal(3)
            expect(recovered.read[0].payload_text).to_equal("first")
            expect(recovered.read[1].payload_text).to_equal("second")
            expect(recovered.read[2].payload).to_equal("\x00\x01\x02\xFF".b)
          end
        end
      end

      # ─── Test 32: Recovery preserves order ──────────────────────
      suite.add("channel/recovery_preserves_order") do |_ctx|
        Matchers.verify do
          Dir.mktmpdir do |dir|
            ch = Channel.new(channel_id: "ch_001", name: "order-test")
            100.times { |i| ch.append(make_msg("msg_#{i}")) }

            ch.persist(dir)

            recovered = Channel.recover(dir, "order-test")
            expect(recovered.length).to_equal(100)

            recovered.read(offset: 0, limit: 100).each_with_index do |msg, i|
              expect(msg.payload_text).to_equal("msg_#{i}")
            end
          end
        end
      end

      # ─── Test 33: Empty channel recovery ────────────────────────
      #
      # Recovering from a non-existent file returns an empty channel.
      suite.add("channel/empty_channel_recovery") do |_ctx|
        Matchers.verify do
          Dir.mktmpdir do |dir|
            recovered = Channel.recover(dir, "nonexistent")
            expect(recovered.length).to_equal(0)
          end
        end
      end

      # ─── Test 34: Mixed content recovery ────────────────────────
      suite.add("channel/mixed_content_recovery") do |_ctx|
        Matchers.verify do
          Dir.mktmpdir do |dir|
            ch = Channel.new(channel_id: "ch_001", name: "mixed")

            ch.append(Message.text(sender_id: "a", payload: "hello"))
            ch.append(Message.json(sender_id: "b", payload: {"key" => "value"}))
            ch.append(Message.binary(
              sender_id: "c",
              content_type: "image/png",
              payload: "\x89PNG\r\n\x1a\n".b
            ))

            ch.persist(dir)

            recovered = Channel.recover(dir, "mixed")
            expect(recovered.length).to_equal(3)

            msgs = recovered.read(offset: 0, limit: 3)
            expect(msgs[0].content_type).to_equal("text/plain")
            expect(msgs[0].payload_text).to_equal("hello")

            expect(msgs[1].content_type).to_equal("application/json")
            expect(msgs[1].payload_json).to_equal({"key" => "value"})

            expect(msgs[2].content_type).to_equal("image/png")
            expect(msgs[2].payload).to_equal("\x89PNG\r\n\x1a\n".b)
          end
        end
      end

      # ─── Test 35: Truncated write recovery ─────────────────────
      #
      # Simulate a crash mid-write by truncating the file in the
      # middle of the last message. Recovery should restore all
      # complete messages and discard the partial one.
      suite.add("channel/truncated_write_recovery") do |_ctx|
        Matchers.verify do
          Dir.mktmpdir do |dir|
            ch = Channel.new(channel_id: "ch_001", name: "truncated")
            ch.append(make_msg("complete_1"))
            ch.append(make_msg("complete_2"))
            ch.append(make_msg("will_be_truncated"))

            ch.persist(dir)

            path = File.join(dir, "truncated.log")
            msg1_bytes = ch.read(offset: 0, limit: 1)[0].to_bytes
            msg2_bytes = ch.read(offset: 1, limit: 1)[0].to_bytes
            boundary = msg1_bytes.bytesize + msg2_bytes.bytesize

            File.truncate(path, boundary + 5)

            recovered = Channel.recover(dir, "truncated")
            expect(recovered.length).to_equal(2)
            expect(recovered.read[0].payload_text).to_equal("complete_1")
            expect(recovered.read[1].payload_text).to_equal("complete_2")
          end
        end
      end

      # ─── Test 36: Slice edge cases ─────────────────────────────
      #
      # Slicing past the end or with start >= length returns empty.
      suite.add("channel/slice_edge_cases") do |_ctx|
        Matchers.verify do
          ch = Channel.new(channel_id: "ch_001", name: "test")
          3.times { |i| ch.append(make_msg("msg_#{i}")) }

          expect(ch.slice(5, 10)).to_equal([])
          expect(ch.slice(0, 10)).to_have_length(3)
        end
      end
    end
  end
end

exit(CodingAdventures::TestBootstrap::Harness.run_main(CodingAdventures::ActorTests.suite, ARGV)) if __FILE__ == $PROGRAM_NAME
