# frozen_string_literal: true

# Ten sessions on a real board, each running mix, toggle and pulse in the
# foreground and checking every report.
#
#   ruby -Ilib experiments/run_workloads.rb <board> <port> <baud> [sessions]
#
# `board` is esp32_devkit_v1, raspberry_pi_pico or uno_r4_wifi.  Exits 1 if
# any session is wrong.  Nothing is retried.

require "coding_adventures_board_vm"

BoardVM = CodingAdventures::BoardVM
Workloads = BoardVM::Workloads

board, port, baud = ARGV.fetch(0).to_sym, ARGV.fetch(1), Integer(ARGV.fetch(2))
sessions = Integer(ARGV.fetch(3, "10"))
$stdout.sync = true

programs = {mix: Workloads.mix, toggle: Workloads.toggle, pulse: Workloads.pulse}
# Instructions a halted run executes, from the Rust VM (the first session's
# report must match, and every later one must match the first).
expected_instructions = {toggle: 9 + 14 * Workloads::TOGGLE_WRITES}
expected_returns = {mix: [991_168_396], toggle: [], pulse: []}

correct = 0
1.upto(sessions) do |number|
  transport = BoardVM::SerialTransport.new(
    port: port, baud_rate: baud, timeout_ms: 5_000, console_prefix: "#BVM"
  )
  begin
    connection = BoardVM.connect(board: board, port: port, baud_rate: baud,
      timeout_ms: 5_000, transport: transport)
    session = connection.session
    hello = session.hello.payload
    descriptor = session.capabilities.board_descriptor
    if number == 1
      puts "hello: #{hello["board_name"]} / #{hello["runtime_name"]}"
      puts "caps: #{descriptor.capability_names.join(" ")}"
    end
    wrong = 0
    programs.each do |name, program|
      bytes = program.to_module
      session.upload(module_bytes: bytes)
      started = Process.clock_gettime(Process::CLOCK_MONOTONIC)
      report = session.run(background: false, budget: 10_000_000, timeout_ms: 5_000).payload
      host_ms = ((Process.clock_gettime(Process::CLOCK_MONOTONIC) - started) * 1000).round
      transport.ping
      returns = report["returns"].map { |value| value["value"] }
      expected_instructions[name] ||= report["instructions_executed"]
      ok = report["status"] == "halted" && returns == expected_returns.fetch(name) &&
        report["instructions_executed"] == expected_instructions[name] &&
        report["stack_depth"] == returns.length && report["open_handles"] == 0
      wrong += 1 unless ok
      puts "session #{number} #{name}: bytes=#{bytes.bytesize} status=#{report["status"]} " \
        "returns=#{returns} instructions=#{report["instructions_executed"]} " \
        "stack=#{report["stack_depth"]} handles=#{report["open_handles"]} " \
        "board_ms=#{report["elapsed_ms"]} host_ms=#{host_ms} ok=#{ok}"
    end
    correct += 1 if wrong.zero?
  rescue BoardVM::TransportError, BoardVM::BoardError => e
    puts "session #{number}: FAILED #{e.class.name.split("::").last}: #{e.message}"
  ensure
    transport.close
  end
end
puts "sessions correct: #{correct}/#{sessions}"
exit((correct == sessions) ? 0 : 1)
