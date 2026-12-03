# frozen_string_literal: true

require "securerandom"
require "tmpdir"
require_relative "test_helper"

# ═══════════════════════════════════════════════════════════════
# ActorSystem Integration Tests
# ═══════════════════════════════════════════════════════════════
#
# These tests exercise the full ActorSystem with multiple actors
# communicating, dynamic actor creation, channel-based messaging,
# and persistence round-trips.
#
module CodingAdventures
  module ActorTests
    module ActorSystemTests
      extend Matchers

      Message = CodingAdventures::Actor::Message
      ActorResult = CodingAdventures::Actor::ActorResult
      ActorSpec = CodingAdventures::Actor::ActorSpec
      ActorSystem = CodingAdventures::Actor::ActorSystem
      Channel = CodingAdventures::Actor::Channel
      suite = ActorTests.suite

      # ─── Test 50: Ping-pong ────────────────────────────────────
      #
      # Two actors send messages back and forth. Each one replies
      # to every message it receives, up to a maximum count.
      suite.add("actor_system/ping_pong") do |_ctx|
        Matchers.verify do
          ping_behavior = ->(state, _msg) {
            count = state + 1
            if count <= 10
              reply = Message.text(sender_id: "pinger", payload: "ping_#{count}")
              ActorResult.new(
                new_state: count,
                messages_to_send: [["ponger", reply]]
              )
            else
              ActorResult.new(new_state: count)
            end
          }

          pong_behavior = ->(state, _msg) {
            count = state + 1
            if count <= 10
              reply = Message.text(sender_id: "ponger", payload: "pong_#{count}")
              ActorResult.new(
                new_state: count,
                messages_to_send: [["pinger", reply]]
              )
            else
              ActorResult.new(new_state: count)
            end
          }

          system = ActorSystem.new
          system.create_actor("pinger", 0, ping_behavior)
          system.create_actor("ponger", 0, pong_behavior)

          system.send_message("pinger", Message.text(sender_id: "ponger", payload: "start"))
          stats = system.run_until_done

          expect(stats[:messages_processed]).to_be_greater_than(0)
          expect(system.mailbox_size("pinger")).to_equal(0)
          expect(system.mailbox_size("ponger")).to_equal(0)
        end
      end

      # ─── Test 51: Pipeline ─────────────────────────────────────
      #
      # Three actors in a chain: A -> B -> C. A sends a message,
      # B transforms it and forwards to C.
      suite.add("actor_system/pipeline") do |_ctx|
        Matchers.verify do
          received_by_c = []

          transform_behavior = ->(state, msg) {
            transformed = Message.text(
              sender_id: "transformer",
              payload: msg.payload_text.upcase
            )
            ActorResult.new(
              new_state: state,
              messages_to_send: [["consumer", transformed]]
            )
          }

          consumer_behavior = ->(state, msg) {
            received_by_c << msg.payload_text
            ActorResult.new(new_state: state)
          }

          system = ActorSystem.new
          system.create_actor("transformer", nil, transform_behavior)
          system.create_actor("consumer", nil, consumer_behavior)

          system.send_message("transformer", Message.text(sender_id: "producer", payload: "hello world"))
          system.run_until_done

          expect(received_by_c).to_equal(["HELLO WORLD"])
        end
      end

      # ─── Test 52: Channel-based pipeline ────────────────────────
      suite.add("actor_system/channel_based_pipeline") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          channel = system.create_channel("ch_001", "pipeline")

          3.times do |i|
            channel.append(Message.text(sender_id: "producer", payload: "item_#{i}"))
          end

          batch = channel.read(offset: 0, limit: 10)

          expect(batch).to_have_length(3)
          batch.each_with_index do |msg, i|
            expect(msg.payload_text).to_equal("item_#{i}")
          end
        end
      end

      # ─── Test 53: Fan-out ──────────────────────────────────────
      #
      # One actor sends the same message to 5 different actors.
      suite.add("actor_system/fan_out") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new

          5.times do |i|
            actor_id = "receiver_#{i}"
            receiver_behavior = ->(state, _msg) {
              ActorResult.new(new_state: state + 1)
            }
            system.create_actor(actor_id, 0, receiver_behavior)
          end

          fanout_behavior = ->(state, _msg) {
            messages = 5.times.map do |i|
              ["receiver_#{i}", Message.text(sender_id: "fanout", payload: "broadcast")]
            end
            ActorResult.new(new_state: state, messages_to_send: messages)
          }

          system.create_actor("fanout", nil, fanout_behavior)
          system.send_message("fanout", Message.text(sender_id: "trigger", payload: "go"))
          system.run_until_done

          5.times do |i|
            expect(system.mailbox_size("receiver_#{i}")).to_equal(0)
          end
        end
      end

      # ─── Test 54: Dynamic topology ─────────────────────────────
      #
      # Actor A spawns Actor B, sends B a message, B responds.
      suite.add("actor_system/dynamic_topology") do |_ctx|
        Matchers.verify do
          response_received = []

          spawner_behavior = ->(state, msg) {
            if msg.payload_text == "create_worker"
              worker_behavior = ->(wstate, wmsg) {
                reply = Message.text(sender_id: "worker", payload: "done: #{wmsg.payload_text}")
                ActorResult.new(
                  new_state: wstate,
                  messages_to_send: [["collector", reply]]
                )
              }

              ActorResult.new(
                new_state: state,
                actors_to_create: [
                  ActorSpec.new(actor_id: "worker", initial_state: nil, behavior: worker_behavior)
                ],
                messages_to_send: [
                  ["worker", Message.text(sender_id: "spawner", payload: "task_1")]
                ]
              )
            else
              ActorResult.new(new_state: state)
            end
          }

          collector_behavior = ->(state, msg) {
            response_received << msg.payload_text
            ActorResult.new(new_state: state)
          }

          system = ActorSystem.new
          system.create_actor("spawner", nil, spawner_behavior)
          system.create_actor("collector", nil, collector_behavior)

          system.send_message("spawner", Message.text(sender_id: "main", payload: "create_worker"))
          system.run_until_done

          expect(system.actor_ids).to_contain("worker")
          expect(response_received).to_equal(["done: task_1"])
        end
      end

      # ─── Test 55: Run until idle ────────────────────────────────
      #
      # Create a network of 5 actors with interconnected messaging.
      # run_until_idle should process everything.
      suite.add("actor_system/run_until_idle") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new

          5.times do |i|
            next_id = "actor_#{(i + 1) % 5}"
            actor_id = "actor_#{i}"

            behavior = ->(state, _msg) {
              count = state + 1
              if count <= 2
                fwd = Message.text(sender_id: actor_id, payload: "hop_#{count}")
                ActorResult.new(
                  new_state: count,
                  messages_to_send: [[next_id, fwd]]
                )
              else
                ActorResult.new(new_state: count)
              end
            }

            system.create_actor(actor_id, 0, behavior)
          end

          system.send_message("actor_0", Message.text(sender_id: "trigger", payload: "start"))
          stats = system.run_until_idle

          expect(stats[:messages_processed]).to_be_greater_than(0)
          5.times do |i|
            expect(system.mailbox_size("actor_#{i}")).to_equal(0)
          end
        end
      end

      # ─── Test 56: Persistence round-trip ────────────────────────
      suite.add("actor_system/persistence_round_trip") do |_ctx|
        Matchers.verify do
          Dir.mktmpdir do |dir|
            system1 = ActorSystem.new
            channel = system1.create_channel("ch_persist", "persist-test")

            channel.append(Message.text(sender_id: "a", payload: "text message"))
            channel.append(Message.json(sender_id: "b", payload: {"result" => 42}))
            channel.append(Message.binary(
              sender_id: "c",
              content_type: "image/png",
              payload: "\x89PNG\r\n\x1a\n".b
            ))

            channel.persist(dir)

            recovered = Channel.recover(dir, "persist-test")
            expect(recovered.length).to_equal(3)

            msgs = recovered.read(offset: 0, limit: 3)
            expect(msgs[0].payload_text).to_equal("text message")
            expect(msgs[1].payload_json).to_equal({"result" => 42})
            expect(msgs[2].payload).to_equal("\x89PNG\r\n\x1a\n".b)
          end
        end
      end

      # ─── Test 57: Large-scale ──────────────────────────────────
      #
      # Create 100 actors, send 1000 messages randomly, run until done.
      # Verify no messages are lost (all delivered or in dead letters).
      suite.add("actor_system/large_scale") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new

          100.times do |i|
            behavior = ->(state, _msg) {
              ActorResult.new(new_state: state + 1)
            }
            system.create_actor("actor_#{i}", 0, behavior)
          end

          rng = Random.new(42)
          1000.times do |i|
            target = "actor_#{rng.rand(100)}"
            msg = Message.text(sender_id: "dispatcher", payload: "msg_#{i}")
            system.send_message(target, msg)
          end

          stats = system.run_until_done

          expect(stats[:messages_processed]).to_equal(1000)
          expect(system.dead_letters).to_have_length(0)

          100.times do |i|
            expect(system.mailbox_size("actor_#{i}")).to_equal(0)
          end
        end
      end

      # ─── Test 58: Binary message pipeline ──────────────────────
      #
      # Actor A sends a PNG image to Actor B via a channel.
      # Actor B receives and verifies the bytes are identical.
      suite.add("actor_system/binary_message_pipeline") do |_ctx|
        Matchers.verify do
          png_data = "\x89PNG\r\n\x1a\n".b + SecureRandom.random_bytes(256)

          system = ActorSystem.new
          channel = system.create_channel("ch_images", "images")

          img_msg = Message.binary(
            sender_id: "camera",
            content_type: "image/png",
            payload: png_data
          )
          channel.append(img_msg)

          received = channel.read(offset: 0, limit: 1)
          expect(received).to_have_length(1)
          expect(received[0].content_type).to_equal("image/png")
          expect(received[0].payload).to_equal(png_data)
          expect(received[0].payload.bytesize).to_equal(png_data.bytesize)
        end
      end

      # ─── Additional: Shutdown ──────────────────────────────────
      suite.add("actor_system/shutdown") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new

          3.times do |i|
            behavior = ->(state, _msg) { ActorResult.new(new_state: state) }
            system.create_actor("actor_#{i}", nil, behavior)
            system.send_message("actor_#{i}", Message.text(sender_id: "s", payload: "pending"))
          end

          system.shutdown

          3.times do |i|
            expect(system.get_actor_status("actor_#{i}")).to_equal("stopped")
          end

          expect(system.dead_letters).to_have_length(3)
        end
      end

      # ─── Additional: Get channel ───────────────────────────────
      suite.add("actor_system/get_channel") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          system.create_channel("ch_1", "test-channel")

          channel = system.get_channel("ch_1")
          expect(channel.id).to_equal("ch_1")
          expect(channel.name).to_equal("test-channel")
        end
      end

      # ─── Additional: Get nonexistent channel raises ────────────
      suite.add("actor_system/get_nonexistent_channel") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new

          expect(-> { system.get_channel("nonexistent") }).to_raise(ArgumentError)
        end
      end

      # ─── Additional: Get nonexistent actor status raises ────────
      suite.add("actor_system/get_nonexistent_actor_status") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new

          expect(-> { system.get_actor_status("nonexistent") }).to_raise(ArgumentError)
        end
      end

      # ─── Additional: Process next on empty mailbox ─────────────
      suite.add("actor_system/process_next_empty_mailbox") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          behavior = ->(state, _msg) { ActorResult.new(new_state: state) }
          system.create_actor("empty", nil, behavior)

          expect(system.process_next("empty")).to_be_falsy
        end
      end

      # ─── Additional: Process next on nonexistent actor ──────────
      suite.add("actor_system/process_next_nonexistent") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          expect(system.process_next("ghost")).to_be_falsy
        end
      end

      # ─── Additional: Mailbox size for nonexistent actor ─────────
      suite.add("actor_system/mailbox_size_nonexistent") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          expect(system.mailbox_size("ghost")).to_equal(0)
        end
      end
    end
  end
end

exit(CodingAdventures::TestBootstrap::Harness.run_main(CodingAdventures::ActorTests.suite, ARGV)) if __FILE__ == $PROGRAM_NAME
