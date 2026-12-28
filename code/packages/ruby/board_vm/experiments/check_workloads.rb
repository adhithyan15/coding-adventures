# frozen_string_literal: true

# Are the Ruby programs the Rust bench host's programs, byte for byte?
#
#   ruby -Ilib experiments/check_workloads.rb <scratch-dir>
#
# Builds `bvm-bench` (the bench's own host program) into <scratch-dir>, has it
# emit mix, toggle, pulse and edit0..edit9, and compares each module with the
# one built here.  Exits 1 on any difference.

require "coding_adventures_board_vm"

scratch = ARGV.fetch(0) { abort "usage: check_workloads.rb <scratch-dir>" }
bench = File.expand_path("../../../../fixtures/board-vm/esp32-bench/host/Cargo.toml", __dir__)
modules = File.join(scratch, "modules")
target = File.join(scratch, "bench-target")
names = %w[mix toggle pulse] + (0..9).map { |edit| "edit#{edit}" }

system("cargo", "build", "--locked", "-q", "--manifest-path", bench, "--target-dir", target) ||
  abort("cannot build bvm-bench")
system(File.join(target, "debug", "bvm-bench"), "emit", modules, *names, out: File::NULL) ||
  abort("bvm-bench emit failed")

workloads = CodingAdventures::BoardVM::Workloads
different = 0
names.each do |name|
  program = if name.start_with?("edit")
    workloads.toggle(workloads.edit_count(Integer(name.delete_prefix("edit"))))
  else
    workloads.public_send(name)
  end
  ours = program.to_module
  theirs = File.binread(File.join(modules, "#{name}.bvm"))
  same = ours == theirs
  different += 1 unless same
  puts "#{name}: #{ours.bytesize} bytes, Rust #{theirs.bytesize} bytes: #{same ? "identical" : "DIFFERENT"}"
end
puts "#{names.length - different} of #{names.length} modules identical"
exit(different.zero? ? 0 : 1)
