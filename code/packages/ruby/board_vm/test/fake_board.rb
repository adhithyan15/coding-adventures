# frozen_string_literal: true

# A fake Board VM board for tests: it understands just enough of the wire
# protocol to answer every request the SDK sends, and can be told to misbehave.
#
#   wire frame = COBS(raw frame) + 0x00
#   raw frame  = version flags type request_id(u16) len(uleb128) payload crc16
#
# This is a deliberately independent implementation of the framing, so a bug in
# the Rust encoder is not silently mirrored by the test double.
module FakeWire
  REPLY_TYPES = {0x01 => 0x02, 0x03 => 0x04, 0x08 => 0x09, 0x0A => 0x09}.freeze
  IS_RESPONSE = 0x02
  IS_ERROR = 0x04

  module_function

  def crc16(bytes)
    bytes.each_byte.reduce(0xFFFF) do |crc, byte|
      crc ^= byte << 8
      8.times { crc = (((crc & 0x8000) != 0) ? (crc << 1) ^ 0x1021 : crc << 1) & 0xFFFF }
      crc
    end
  end

  def cobs_encode(bytes)
    out = "".b
    block = "".b
    bytes.each_byte do |byte|
      if byte == 0
        out << (block.bytesize + 1).chr << block
        block = "".b
      else
        block << byte.chr
        if block.bytesize == 254
          out << 255.chr << block
          block = "".b
        end
      end
    end
    out << (block.bytesize + 1).chr << block
  end

  def cobs_decode(bytes)
    out = "".b
    index = 0
    while index < bytes.bytesize
      code = bytes.getbyte(index)
      out << bytes.byteslice(index + 1, code - 1)
      index += code
      out << "\x00".b if code < 255 && index < bytes.bytesize
    end
    out
  end

  def uleb(value)
    out = "".b
    loop do
      byte = value & 0x7F
      value >>= 7
      out << (value.zero? ? byte : byte | 0x80).chr
      return out if value.zero?
    end
  end

  def string(text)
    uleb(text.bytesize) + text.b
  end

  def frame(type:, request_id:, payload:, flags: IS_RESPONSE)
    raw = [1, flags, type, request_id].pack("CCCv") + uleb(payload.bytesize) + payload
    cobs_encode(raw + [crc16(raw)].pack("v")) + "\x00".b
  end

  # [type, request_id, payload] of a request frame.
  def parse(wire)
    raw = cobs_decode(wire.byteslice(0, wire.bytesize - 1))
    _version, _flags, type, request_id = raw.unpack("CCCv")
    index = 5
    index += 1 while raw.getbyte(index) & 0x80 != 0
    index += 1
    [type, request_id, raw.byteslice(index, raw.bytesize - index - 2)]
  end
end

class FakeBoard
  ALL_CAPABILITIES = %w[
    gpio.open gpio.write gpio.read gpio.close time.sleep_ms time.now_ms pwm.write adc.read
    program.ram_exec program.store
  ].freeze

  attr_reader :frames

  def initialize(capabilities: ALL_CAPABILITIES, run_status: 0, reject: nil)
    @capabilities = capabilities
    @run_status = run_status
    @reject = reject # message type code that gets an error response
    @frames = []
  end

  def request_types
    @frames.map { |wire| FakeWire.parse(wire).first }
  end

  def reply(wire)
    @frames << wire
    type, request_id, payload = FakeWire.parse(wire)
    reply_type = FakeWire::REPLY_TYPES.fetch(type, type)
    if @reject == type
      error = [7, request_id, 0xFFFF, 0xFFFF_FFFF].pack("vvvV") + FakeWire.string("no thanks")
      return FakeWire.frame(type: 0x13, request_id: request_id, payload: error,
        flags: FakeWire::IS_RESPONSE | FakeWire::IS_ERROR)
    end

    FakeWire.frame(type: reply_type, request_id: request_id, payload: body(type, payload))
  end

  def transact(wire, timeout_ms:)
    reply(wire)
  end

  private

  def body(type, payload)
    case type
    when 0x01
      [1].pack("C") + FakeWire.string("fake") + FakeWire.string("fake-vm") + [1, 2, 512].pack("VVv")
    when 0x03
      header = FakeWire.string("fake") + FakeWire.string("fake-vm") + [1024, 8, 4, 1].pack("VCCC")
      items = @capabilities.map.with_index do |name, index|
        [index + 1, 1, 1].pack("vCv") + FakeWire.string(name)
      end
      header + FakeWire.uleb(@capabilities.length) + items.join
    when 0x08, 0x0A
      [1, @run_status, 3, 1, 0, 0].pack("vCVVCC") + FakeWire.uleb(0)
    else
      payload # PROGRAM_BEGIN/CHUNK/END and STORE_PROGRAM are echoed back.
    end
  end
end
