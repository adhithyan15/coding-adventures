# frozen_string_literal: true

require "coding_adventures_test_bootstrap"
require "coding_adventures_actor"

module CodingAdventures
  module ActorTests
    TestBootstrap = CodingAdventures::TestBootstrap
    Matchers = TestBootstrap::Matchers

    def self.suite
      @suite ||= TestBootstrap::Harness::Suite.new
    end
  end
end
