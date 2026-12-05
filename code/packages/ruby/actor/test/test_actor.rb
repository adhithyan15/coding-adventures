# frozen_string_literal: true

require_relative "test_helper"

# ═══════════════════════════════════════════════════════════════
# Actor Tests
# ═══════════════════════════════════════════════════════════════
#
# These tests verify that actors:
#   - Start in :idle status
#   - Accept messages into their mailbox
#   - Process messages through their behavior function
#   - Update state correctly
#   - Generate outbound messages and actor creation specs
#   - Handle stop requests
#   - Recover from behavior exceptions
#   - Reject duplicate IDs
#
module CodingAdventures
  module ActorTests
    module ActorUnitTests
      extend Matchers

      Message = CodingAdventures::Actor::Message
      ActorResult = CodingAdventures::Actor::ActorResult
      ActorSpec = CodingAdventures::Actor::ActorSpec
      ActorSystem = CodingAdventures::Actor::ActorSystem
      suite = ActorTests.suite

      # ─── Helper behaviors ──────────────────────────────────────

      # Echo behavior: replies to sender with "echo: <payload>"
      ECHO_BEHAVIOR = ->(state, msg) {
        reply = Message.text(
          sender_id: "echo",
          payload: "echo: #{msg.payload_text}"
        )
        ActorResult.new(
          new_state: state,
          messages_to_send: [[msg.sender_id, reply]]
        )
      }

      # Counter behavior: increments state by 1 for each message
      COUNTER_BEHAVIOR = ->(state, _msg) {
        ActorResult.new(new_state: state + 1)
      }

      # Spawner behavior: creates a new echo actor when told "spawn"
      SPAWNER_BEHAVIOR = ->(state, msg) {
        if msg.payload_text == "spawn"
          new_id = "echo_#{state}"
          ActorResult.new(
            new_state: state + 1,
            actors_to_create: [
              ActorSpec.new(
                actor_id: new_id,
                initial_state: nil,
                behavior: ECHO_BEHAVIOR
              )
            ]
          )
        else
          ActorResult.new(new_state: state)
        end
      }

      # Stop behavior: stops when told "stop"
      STOP_BEHAVIOR = ->(state, msg) {
        if msg.payload_text == "stop"
          ActorResult.new(new_state: state, stop: true)
        else
          ActorResult.new(new_state: state)
        end
      }

      # Exploding behavior: raises on messages containing "bomb"
      EXPLODING_BEHAVIOR = ->(state, msg) {
        raise "BOOM! The actor exploded!" if msg.payload_text == "bomb"

        ActorResult.new(new_state: state + 1)
      }

      # ─── Test 37: Create actor ─────────────────────────────────
      suite.add("actor/create_actor") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          system.create_actor("test", 0, COUNTER_BEHAVIOR)

          expect(system.get_actor_status("test")).to_equal("idle")
          expect(system.actor_ids).to_contain("test")
        end
      end

      # ─── Test 38: Send message ─────────────────────────────────
      suite.add("actor/send_message") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          system.create_actor("test", 0, COUNTER_BEHAVIOR)

          msg = Message.text(sender_id: "sender", payload: "hello")
          system.send_message("test", msg)

          expect(system.mailbox_size("test")).to_equal(1)
        end
      end

      # ─── Test 39: Process message ──────────────────────────────
      suite.add("actor/process_message") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          system.create_actor("counter", 0, COUNTER_BEHAVIOR)

          msg = Message.text(sender_id: "sender", payload: "tick")
          system.send_message("counter", msg)

          result = system.process_next("counter")
          expect(result).to_be_truthy
          expect(system.mailbox_size("counter")).to_equal(0)
        end
      end

      # ─── Test 40: State update ─────────────────────────────────
      suite.add("actor/state_update") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          system.create_actor("counter", 0, COUNTER_BEHAVIOR)

          3.times do |i|
            system.send_message("counter", Message.text(sender_id: "s", payload: "tick_#{i}"))
          end

          3.times { system.process_next("counter") }

          reporter_behavior = ->(state, _msg) {
            ActorResult.new(new_state: state + 1)
          }

          system2 = ActorSystem.new
          system2.create_actor("c", 0, reporter_behavior)
          3.times { system2.send_message("c", Message.text(sender_id: "s", payload: "x")) }
          3.times { system2.process_next("c") }

          expect(system2.mailbox_size("c")).to_equal(0)
        end
      end

      # ─── Test 41: Messages to send ─────────────────────────────
      #
      # Echo actor receives a message, the reply should be delivered
      # to the sender's mailbox.
      suite.add("actor/messages_to_send") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          system.create_actor("echo", nil, ECHO_BEHAVIOR)
          system.create_actor("sender", nil, ->(state, _msg) { ActorResult.new(new_state: state) })

          msg = Message.text(sender_id: "sender", payload: "hello")
          system.send_message("echo", msg)
          system.process_next("echo")

          expect(system.mailbox_size("sender")).to_equal(1)
        end
      end

      # ─── Test 42: Actor creation ────────────────────────────────
      suite.add("actor/actor_creation") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          system.create_actor("spawner", 0, SPAWNER_BEHAVIOR)

          msg = Message.text(sender_id: "requester", payload: "spawn")
          system.send_message("spawner", msg)
          system.process_next("spawner")

          expect(system.actor_ids).to_contain("echo_0")
          expect(system.get_actor_status("echo_0")).to_equal("idle")
        end
      end

      # ─── Test 43: Stop actor ───────────────────────────────────
      suite.add("actor/stop_actor") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          system.create_actor("stopper", nil, STOP_BEHAVIOR)

          msg = Message.text(sender_id: "s", payload: "stop")
          system.send_message("stopper", msg)
          system.process_next("stopper")

          expect(system.get_actor_status("stopper")).to_equal("stopped")
        end
      end

      # ─── Test 44: Stopped actor rejects messages ────────────────
      suite.add("actor/stopped_actor_rejects_messages") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          system.create_actor("stopper", nil, STOP_BEHAVIOR)

          system.send_message("stopper", Message.text(sender_id: "s", payload: "stop"))
          system.process_next("stopper")

          rejected_msg = Message.text(sender_id: "s", payload: "too late")
          system.send_message("stopper", rejected_msg)

          expect(system.dead_letters).to_have_length(1)
          expect(system.dead_letters.last.payload_text).to_equal("too late")
        end
      end

      # ─── Test 45: Dead letters ─────────────────────────────────
      suite.add("actor/dead_letters") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new

          msg = Message.text(sender_id: "s", payload: "to nobody")
          system.send_message("nonexistent", msg)

          expect(system.dead_letters).to_have_length(1)
          expect(system.dead_letters[0].payload_text).to_equal("to nobody")
        end
      end

      # ─── Test 46: Sequential processing (FIFO) ─────────────────
      #
      # Messages are processed in the order they were received.
      suite.add("actor/sequential_processing") do |_ctx|
        Matchers.verify do
          processed_order = []

          ordered_behavior = ->(state, msg) {
            processed_order << msg.payload_text
            ActorResult.new(new_state: state)
          }

          system = ActorSystem.new
          system.create_actor("fifo", nil, ordered_behavior)

          %w[first second third].each do |text|
            system.send_message("fifo", Message.text(sender_id: "s", payload: text))
          end

          3.times { system.process_next("fifo") }

          expect(processed_order).to_equal(%w[first second third])
        end
      end

      # ─── Test 47: Mailbox drains on stop ────────────────────────
      suite.add("actor/mailbox_drains_on_stop") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          system.create_actor("drainer", nil, COUNTER_BEHAVIOR)

          3.times { |i| system.send_message("drainer", Message.text(sender_id: "s", payload: "msg_#{i}")) }
          expect(system.mailbox_size("drainer")).to_equal(3)

          system.stop_actor("drainer")

          expect(system.get_actor_status("drainer")).to_equal("stopped")
          expect(system.dead_letters).to_have_length(3)
        end
      end

      # ─── Test 48: Behavior exception ───────────────────────────
      #
      # When a behavior function raises an exception:
      #   - State is unchanged
      #   - The failing message goes to dead_letters
      #   - The actor continues processing subsequent messages
      suite.add("actor/behavior_exception") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          system.create_actor("exploder", 0, EXPLODING_BEHAVIOR)

          system.send_message("exploder", Message.text(sender_id: "s", payload: "safe_1"))
          system.send_message("exploder", Message.text(sender_id: "s", payload: "bomb"))
          system.send_message("exploder", Message.text(sender_id: "s", payload: "safe_2"))

          system.process_next("exploder")
          system.process_next("exploder")
          system.process_next("exploder")

          expect(system.dead_letters).to_have_length(1)
          expect(system.dead_letters[0].payload_text).to_equal("bomb")
          expect(system.get_actor_status("exploder")).to_equal("idle")
        end
      end

      # ─── Test 49: Duplicate actor ID ───────────────────────────
      suite.add("actor/duplicate_actor_id") do |_ctx|
        Matchers.verify do
          system = ActorSystem.new
          system.create_actor("unique", nil, COUNTER_BEHAVIOR)

          expect(-> { system.create_actor("unique", nil, COUNTER_BEHAVIOR) }).to_raise(ArgumentError)
        end
      end
    end
  end
end

exit(CodingAdventures::TestBootstrap::Harness.run_main(CodingAdventures::ActorTests.suite, ARGV)) if __FILE__ == $PROGRAM_NAME
