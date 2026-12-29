# frozen_string_literal: true

# Line and branch coverage of lib/, from Ruby's own Coverage library.
#
#   bundle exec rake coverage
#
# The compiled grammar starts with `GT = ... unless defined?(GT)`. Which arm
# runs is decided once per process, and reloading a file resets its counts, so
# no single process can report both. The tests run here, then each arm runs in
# a process of its own (test/support/grammar_guard.rb), and the counts of all
# three are added together. Exits non-zero below 95% of lines or branches.

require "coverage"
Coverage.start(lines: true, branches: true)

ROOT = File.expand_path("..", __dir__)
$LOAD_PATH.unshift(File.join(ROOT, "lib"), File.join(ROOT, "test"))

require "minitest/autorun"
require "support/grammar_guard"

Dir[File.join(ROOT, "test", "test_*.rb")].sort.each { |file| require file }

Minitest.after_run do
  counts = Hash.new { |files, path| files[path] = Hash.new(0) }
  add = lambda do |path, key, count|
    counts[path][key] += count if path.start_with?(File.join(ROOT, "lib"))
  end

  Coverage.result.each do |path, data|
    GrammarGuard.flatten(data).each { |key, count| add.call(path, key, count) }
  end
  GrammarGuard::MODES.each do |mode|
    report = GrammarGuard.run(mode)
    report["coverage"].each { |key, count| add.call(report["path"], key, count) }
  end

  totals = {"line" => [0, 0], "branch" => [0, 0]}
  counts.sort.each do |path, keys|
    summary = totals.keys.map do |kind|
      found = keys.select { |key, _| key.start_with?("#{kind} ") }
      hit = found.count { |_, count| count.positive? }
      totals[kind][0] += hit
      totals[kind][1] += found.size
      "#{kind} #{hit}/#{found.size}"
    end
    puts "#{path.delete_prefix("#{ROOT}/")}: #{summary.join(", ")}"
  end

  percentages = totals.transform_values { |hit, all| all.zero? ? 100.0 : (100.0 * hit / all) }
  puts percentages.map { |kind, value| format("total %s coverage %.1f%%", kind, value) }
  exit(1) if percentages.values.any? { |value| value < 95 }
end
