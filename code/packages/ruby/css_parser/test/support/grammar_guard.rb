# frozen_string_literal: true

require "json"
require "open3"
require "rbconfig"

# Loads the compiled grammar in a fresh Ruby process, under Coverage, and
# reports what happened. `GT` is a global constant, so only a new process can
# choose whether it already exists when the file is loaded.
module GrammarGuard
  MODES = %w[fresh predefined].freeze
  PROBE = File.expand_path("grammar_guard_probe.rb", __dir__)

  # One file's Coverage data as "line ..." and "branch ..." counters that can
  # be added up across processes. Ruby's per-process branch ids are dropped.
  def self.flatten(data)
    counters = {}
    data[:lines].each_with_index do |count, index|
      counters["line #{index + 1}"] = count unless count.nil?
    end
    data[:branches].each do |condition, arms|
      arms.each do |arm, count|
        counters["branch #{condition.values_at(0, 2, 3).join(":")} #{arm.values_at(0, 2, 3).join(":")}"] = count
      end
    end
    counters
  end

  def self.run(mode)
    load_path = $LOAD_PATH.flat_map { |directory| ["-I", directory.to_s] }
    output, errors, status = Open3.capture3(RbConfig.ruby, "-W", *load_path, PROBE, mode)
    raise "grammar guard probe failed: #{errors}" unless status.success?

    JSON.parse(output).merge("warnings" => errors)
  end
end
