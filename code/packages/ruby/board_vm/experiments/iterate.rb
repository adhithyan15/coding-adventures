# frozen_string_literal: true

# The BVM20 live iteration-latency run, driven from Ruby.
#
#   ruby -Ilib experiments/iterate.rb <board> <port> <baud> <out.csv> [edits]
#
# For edit e = 0..9: build `toggle` with 10 + 2e writes, upload it, run it in
# the foreground, check the report.  One CSV row per edit in the columns of the
# Rust host's iterate-live.csv:
#
#   assemble_us  the builder in Ruby plus the Rust assembler
#   upload_us    PROGRAM_BEGIN, PROGRAM_CHUNK, PROGRAM_END
#   run_us       RUN, then PING.  The benchmark firmware prints its trace after
#                the run report; the ping is answered only once that is out, so
#                the trace is received inside this edit, as the Rust host also
#                waits for it
#   total_us     from "the edit is saved" to the end of run_us
#
# trace_ok differs from the Rust host's: Ruby never sees the trace, so it means
# the run report is right.

require "coding_adventures_board_vm"

BoardVM = CodingAdventures::BoardVM
Workloads = BoardVM::Workloads

board, port, baud, out = ARGV.fetch(0).to_sym, ARGV.fetch(1), Integer(ARGV.fetch(2)), ARGV.fetch(3)
edits = Integer(ARGV.fetch(4, "10"))
# A result file is evidence: never write over one.
abort "#{out} already exists" if File.exist?(out)

def microseconds
  Process.clock_gettime(Process::CLOCK_MONOTONIC, :microsecond)
end

transport = BoardVM::SerialTransport.new(
  port: port, baud_rate: baud, timeout_ms: 5_000, console_prefix: "#BVM"
)
connection = BoardVM.connect(board: board, port: port, baud_rate: baud,
  timeout_ms: 5_000, transport: transport)
session = connection.session
wrong = 0
begin
  session.hello
  File.open(out, "wx") do |csv|
    csv.puts "edit,module_bytes,assemble_us,upload_us,run_us,total_us,trace_ok"
    edits.times do |edit|
      count = Workloads.edit_count(edit)
      t0 = microseconds
      bytes = Workloads.toggle(count).to_module
      t1 = microseconds
      session.upload(module_bytes: bytes)
      t2 = microseconds
      report = session.run(background: false, budget: 10_000_000).payload
      transport.ping
      t3 = microseconds
      ok = report["status"] == "halted" && report["instructions_executed"] == 9 + 14 * count &&
        report["stack_depth"] == 0 && report["open_handles"] == 0
      wrong += 1 unless ok
      csv.puts [edit, bytes.bytesize, t1 - t0, t2 - t1, t3 - t2, t3 - t0, ok].join(",")
      csv.flush
    end
  end
ensure
  transport.close
end
puts "iterate: #{edits} edits, #{wrong} wrong; wrote #{out}"
exit(wrong.zero? ? 0 : 1)
