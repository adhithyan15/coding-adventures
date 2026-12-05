# frozen_string_literal: true

require_relative "test_helper"
require_relative "test_message"
require_relative "test_channel"
require_relative "test_actor"
require_relative "test_actor_system"

exit(CodingAdventures::TestBootstrap::Harness.run_main(CodingAdventures::ActorTests.suite, ARGV))
