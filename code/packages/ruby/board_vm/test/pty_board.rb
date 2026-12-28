# frozen_string_literal: true

require "io/console"
require "pty"
require_relative "fake_board"

# The fake board on the far side of a pseudo-terminal, so the real native
# transport opens, synchronises, times out and closes against it.
#
#   SDK -> Rust link -> /dev/ttys0NN (slave) <-> master <- this thread
#
# Each fault is a name queued with `inject`; it is used by the next request of
# the given type (default: any request after start-up).
class PtyBoard
  HELLO = 0x01
  PING = 0x14
  PONG = 0x15

  attr_reader :path, :types

  def initialize
    @master, @slave = PTY.open
    @slave.raw!
    @master.binmode
    @path = @slave.path
    @board = FakeBoard.new
    @faults = []
    @types = []
    @previous = nil
    @mute = false
    @thread = Thread.new { serve }
  end

  def inject(fault, type: nil)
    @faults << [fault, type]
  end

  # The board stops answering anything, HELLO included.
  def mute!
    @mute = true
  end

  # The cable is pulled: the master side goes away.
  def unplug
    @thread.kill.join
    @master.close
  end

  def close
    @thread.kill.join
    @master.close unless @master.closed?
    @slave.close
  end

  private

  def serve
    pending = "".b
    loop do
      pending << @master.readpartial(4096)
      while (cut = pending.index("\x00".b))
        handle(pending.slice!(0..cut))
      end
    end
  rescue IOError, SystemCallError
    # The test closed the line.
  end

  def handle(wire)
    return if wire.bytesize == 1 || @mute

    type, request_id, payload = FakeWire.parse(wire)
    @types << type
    fault = take_fault(type)
    case fault
    when :silent then return
    when :stale then return send_bytes(@previous)
    when :flood then return send_bytes("#BVMTRACE x\x00".b * 40)
    when :garbage then return send_bytes("\x05\x01\x02\x00".b)
    end

    answer = answer_to(wire, type, request_id, payload)
    send_bytes(dirt) if fault == :dirty
    send_bytes("#BVMTRACE ok\x00".b * 3) if fault == :chatter
    send_bytes(answer)
    @previous = answer
  end

  # What a serial line holds after an aborted session: an answer to somebody
  # else's HELLO, the tail of a console chunk, and half a frame.
  def dirt
    old = hello_ack(0xB000, 0x1111_1111)
    old + "511927\n#SUM 125247427\n\x00".b + old.byteslice(0, 7) + "\x00".b
  end

  def answer_to(wire, type, request_id, payload)
    case type
    when HELLO
      # min version, max version, host name (length byte), nonce
      hello_ack(request_id, payload.byteslice(3 + payload.getbyte(2), 4).unpack1("V"))
    when PING
      FakeWire.frame(type: PONG, request_id: request_id, payload: "".b)
    else
      @board.reply(wire)
    end
  end

  def hello_ack(request_id, nonce)
    body = [1].pack("C") + FakeWire.string("fake") + FakeWire.string("fake-vm") + [nonce, 2, 512].pack("VVv")
    FakeWire.frame(type: 0x02, request_id: request_id, payload: body)
  end

  def take_fault(type)
    index = @faults.index { |_, wanted| wanted ? wanted == type : type != HELLO }
    index && @faults.delete_at(index).first
  end

  def send_bytes(bytes)
    @master.write(bytes)
    @master.flush
  end
end
