-- Tests for coding_adventures.network_stack
-- Coverage target: 95%+

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local NS = require("coding_adventures.network_stack")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Expect = tb.Expect
local Verdict = tb.Verdict
local expect = Expect.expect

-- Helper: string to byte list
local function str_to_bytes(s)
  local b = {}
  for i = 1, #s do b[i] = string.byte(s, i) end
  return b
end

local MAC1 = { 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x01 }
local MAC2 = { 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x02 }
local IP1  = { 192, 168, 1, 10 }
local IP2  = { 192, 168, 1, 20 }

local suite = Harness.Suite.new()

local function add_test(id, fn)
  suite:add(id, function(ctx)
    local ok, err = pcall(fn, ctx)
    if ok then
      return Verdict.pass()
    end
    if type(err) == "table" and getmetatable(err) == Expect.AssertionError then
      return Verdict.fail("not-deep-equal", tostring(err))
    end
    error(err, 0)
  end)
end

-- ============================================================================
-- Constants
-- ============================================================================

add_test("constants/protocol_numbers", function()
  expect(NS.PROTO_TCP).to_be(6)
  expect(NS.PROTO_UDP).to_be(17)
end)

add_test("constants/ether_types", function()
  expect(NS.ETHERTYPE_IPV4).to_be(0x0800)
  expect(NS.ETHERTYPE_ARP).to_be(0x0806)
end)

add_test("constants/tcp_flags", function()
  expect(NS.TCP_FLAG_FIN).to_be(0x01)
  expect(NS.TCP_FLAG_SYN).to_be(0x02)
  expect(NS.TCP_FLAG_RST).to_be(0x04)
  expect(NS.TCP_FLAG_PSH).to_be(0x08)
  expect(NS.TCP_FLAG_ACK).to_be(0x10)
  expect(NS.TCP_FLAG_URG).to_be(0x20)
end)

add_test("constants/broadcast_mac_is_all_ff", function()
  expect(NS.MAC_BROADCAST).to_equal({ 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF })
end)

-- ============================================================================
-- EthernetFrame tests
-- ============================================================================

add_test("EthernetFrame/new_creates_frame_with_fields", function()
  local f = NS.EthernetFrame.new(MAC2, MAC1, NS.ETHERTYPE_IPV4, { 1, 2, 3 })
  expect(f.dest_mac).to_equal(MAC2)
  expect(f.src_mac).to_equal(MAC1)
  expect(f.ether_type).to_be(NS.ETHERTYPE_IPV4)
  expect(f.payload).to_equal({ 1, 2, 3 })
end)

add_test("EthernetFrame/serialize_produces_correct_byte_layout", function()
  local payload = { 0x08, 0x00 }
  local f = NS.EthernetFrame.new(MAC2, MAC1, 0x0800, payload)
  local b = f:serialize()
  -- first 6 bytes = dest_mac
  expect(b[1]).to_be(0xAA)
  expect(b[6]).to_be(0x02)
  -- next 6 = src_mac
  expect(b[7]).to_be(0xAA)
  expect(b[12]).to_be(0x01)
  -- ether_type (2 bytes, big-endian)
  expect(b[13]).to_be(0x08)
  expect(b[14]).to_be(0x00)
  -- payload
  expect(b[15]).to_be(0x08)
  expect(b[16]).to_be(0x00)
end)

add_test("EthernetFrame/deserialize_round_trips_serialize", function()
  local payload = { 10, 20, 30 }
  local f1 = NS.EthernetFrame.new(MAC2, MAC1, NS.ETHERTYPE_ARP, payload)
  local b  = f1:serialize()
  local f2 = NS.EthernetFrame.deserialize(b)
  expect(f2.dest_mac).to_equal(MAC2)
  expect(f2.src_mac).to_equal(MAC1)
  expect(f2.ether_type).to_be(NS.ETHERTYPE_ARP)
  expect(f2.payload).to_equal(payload)
end)

add_test("EthernetFrame/empty_payload", function()
  local f = NS.EthernetFrame.new(MAC1, MAC2, 0x0800, {})
  local b = f:serialize()
  expect(#b).to_be(14)  -- 6+6+2 = 14 bytes header only
  local f2 = NS.EthernetFrame.deserialize(b)
  expect(f2.payload).to_equal({})
end)

-- ============================================================================
-- ARPTable tests
-- ============================================================================

add_test("ARPTable/new_creates_empty_table", function()
  local t = NS.ARPTable.new()
  expect(t:size()).to_be(0)
  expect(t:lookup("192.168.1.1")).to_be_nil()
end)

add_test("ARPTable/insert_and_lookup", function()
  local t = NS.ARPTable.new()
  local t2 = t:insert("192.168.1.5", MAC1)
  expect(t2:lookup("192.168.1.5")).to_equal(MAC1)
  expect(t2:size()).to_be(1)
end)

add_test("ARPTable/insert_is_immutable", function()
  local t = NS.ARPTable.new()
  t:insert("10.0.0.1", MAC1)
  expect(t:size()).to_be(0)
end)

add_test("ARPTable/multiple_entries", function()
  local t = NS.ARPTable.new()
  local t2 = t:insert("192.168.1.1", MAC1)
  local t3 = t2:insert("192.168.1.2", MAC2)
  expect(t3:size()).to_be(2)
  expect(t3:lookup("192.168.1.1")).to_equal(MAC1)
  expect(t3:lookup("192.168.1.2")).to_equal(MAC2)
end)

add_test("ARPTable/update_existing_entry", function()
  local t = NS.ARPTable.new()
  local t2 = t:insert("10.0.0.1", MAC1)
  local t3 = t2:insert("10.0.0.1", MAC2)
  expect(t3:lookup("10.0.0.1")).to_equal(MAC2)
end)

-- ============================================================================
-- IPv4Header tests
-- ============================================================================

add_test("IPv4Header/new_creates_header_with_defaults", function()
  local h = NS.IPv4Header.new(IP1, IP2, NS.PROTO_TCP, 60)
  expect(h.version).to_be(4)
  expect(h.ihl).to_be(5)
  expect(h.ttl).to_be(64)
  expect(h.protocol).to_be(NS.PROTO_TCP)
  expect(h.total_length).to_be(60)
  expect(h.src_ip).to_equal(IP1)
  expect(h.dst_ip).to_equal(IP2)
end)

add_test("IPv4Header/new_with_custom_ttl", function()
  local h = NS.IPv4Header.new(IP1, IP2, NS.PROTO_UDP, 28, 128)
  expect(h.ttl).to_be(128)
end)

add_test("IPv4Header/serialize_produces_20_bytes", function()
  local h = NS.IPv4Header.new(IP1, IP2, NS.PROTO_TCP, 60)
  local b = h:serialize()
  expect(#b).to_be(20)
end)

add_test("IPv4Header/serialize_first_byte_is_version_ihl_0x45", function()
  local h = NS.IPv4Header.new(IP1, IP2, NS.PROTO_TCP, 60)
  local b = h:serialize()
  expect(b[1]).to_be(0x45)
end)

add_test("IPv4Header/deserialize_round_trips_serialize", function()
  local h1 = NS.IPv4Header.new(IP1, IP2, NS.PROTO_UDP, 28)
  h1.header_checksum = h1:compute_checksum()
  local b  = h1:serialize()
  local h2 = NS.IPv4Header.deserialize(b)
  expect(h2.version).to_be(4)
  expect(h2.protocol).to_be(NS.PROTO_UDP)
  expect(h2.total_length).to_be(28)
  expect(h2.ttl).to_be(64)
  expect(h2.src_ip).to_equal(IP1)
  expect(h2.dst_ip).to_equal(IP2)
end)

add_test("IPv4Header/compute_checksum_is_non_zero", function()
  local h = NS.IPv4Header.new(IP1, IP2, NS.PROTO_TCP, 60)
  local cs = h:compute_checksum()
  expect(cs ~= 0).to_be(true)
  expect(cs).to_be_less_than_or_equal(0xFFFF)
end)

add_test("IPv4Header/verify_checksum_passes_for_correct_checksum", function()
  local h = NS.IPv4Header.new(IP1, IP2, NS.PROTO_TCP, 60)
  h.header_checksum = h:compute_checksum()
  expect(h:verify_checksum()).to_be(true)
end)

add_test("IPv4Header/verify_checksum_fails_for_corrupted_checksum", function()
  local h = NS.IPv4Header.new(IP1, IP2, NS.PROTO_TCP, 60)
  h.header_checksum = 0xDEAD  -- wrong
  expect(h:verify_checksum()).to_be(false)
end)

-- ============================================================================
-- RoutingTable tests
-- ============================================================================

local DEFAULT_NETWORK = { 0, 0, 0, 0 }
local DEFAULT_MASK    = { 0, 0, 0, 0 }
local SUBNET_NETWORK  = { 192, 168, 1, 0 }
local SUBNET_MASK     = { 255, 255, 255, 0 }
local GW              = { 192, 168, 1, 1 }
local ZERO            = { 0, 0, 0, 0 }

add_test("RoutingTable/new_creates_empty_table", function()
  local t = NS.RoutingTable.new()
  expect(t:lookup(IP1)).to_be_nil()
end)

add_test("RoutingTable/add_route_and_lookup_match", function()
  local t = NS.RoutingTable.new()
  local t2 = t:add_route(SUBNET_NETWORK, SUBNET_MASK, ZERO, "eth0")
  local route = t2:lookup(IP1)  -- 192.168.1.10 matches 192.168.1.0/24
  expect(route).to_be_defined()
  expect(route.iface).to_be("eth0")
end)

add_test("RoutingTable/lookup_returns_nil_for_no_match", function()
  local t = NS.RoutingTable.new()
  local t2 = t:add_route(SUBNET_NETWORK, SUBNET_MASK, ZERO, "eth0")
  expect(t2:lookup({ 10, 0, 0, 1 })).to_be_nil()
end)

add_test("RoutingTable/default_route_matches_anything", function()
  local t = NS.RoutingTable.new()
  local t2 = t:add_route(DEFAULT_NETWORK, DEFAULT_MASK, GW, "eth0")
  local route = t2:lookup({ 8, 8, 8, 8 })
  expect(route).to_be_defined()
end)

add_test("RoutingTable/longest_prefix_match_selects_more_specific_route", function()
  local t = NS.RoutingTable.new()
  local t2 = t:add_route(DEFAULT_NETWORK, DEFAULT_MASK, GW, "eth0")
  local t3 = t2:add_route(SUBNET_NETWORK, SUBNET_MASK, ZERO, "eth1")
  local route = t3:lookup(IP1)  -- matches both; /24 wins over /0
  expect(route.iface).to_be("eth1")
end)

add_test("RoutingTable/add_route_is_immutable", function()
  local t = NS.RoutingTable.new()
  t:add_route(DEFAULT_NETWORK, DEFAULT_MASK, GW, "eth0")
  expect(t:lookup(IP1)).to_be_nil()
end)

add_test("RoutingTable/multiple_routes_all_match_correctly", function()
  local t = NS.RoutingTable.new()
  local t2 = t:add_route({ 10, 0, 0, 0 }, { 255, 0, 0, 0 }, GW, "eth0")
  local t3 = t2:add_route({ 10, 1, 0, 0 }, { 255, 255, 0, 0 }, GW, "eth1")
  -- 10.1.5.1 should match /16 (more specific) over /8
  local route = t3:lookup({ 10, 1, 5, 1 })
  expect(route.iface).to_be("eth1")
end)

-- ============================================================================
-- IPLayer tests
-- ============================================================================

add_test("IPLayer/new_creates_layer", function()
  local layer = NS.IPLayer.new(IP1)
  expect(layer.local_ip).to_equal(IP1)
end)

add_test("IPLayer/create_packet_produces_ip_bytes_with_correct_header", function()
  local layer = NS.IPLayer.new(IP1)
  local payload = { 1, 2, 3, 4 }
  local bytes = layer:create_packet(IP2, NS.PROTO_UDP, payload)
  expect(#bytes).to_be(24)  -- 20 header + 4 payload
  -- First byte should be 0x45
  expect(bytes[1]).to_be(0x45)
end)

add_test("IPLayer/create_packet_has_valid_checksum", function()
  local layer = NS.IPLayer.new(IP1)
  local bytes = layer:create_packet(IP2, NS.PROTO_TCP, { 10, 20 })
  local header = NS.IPv4Header.deserialize(bytes)
  expect(header:verify_checksum()).to_be(true)
end)

add_test("IPLayer/parse_packet_round_trips_create_packet", function()
  local layer = NS.IPLayer.new(IP1)
  local payload = { 7, 8, 9 }
  local bytes = layer:create_packet(IP2, NS.PROTO_UDP, payload)
  local status, src_ip, protocol, got_payload = NS.IPLayer.parse_packet(bytes)
  expect(status).to_be("ok")
  expect(src_ip).to_equal(IP1)
  expect(protocol).to_be(NS.PROTO_UDP)
  expect(got_payload).to_equal(payload)
end)

add_test("IPLayer/parse_packet_returns_bad_checksum_for_corrupted_packet", function()
  local layer = NS.IPLayer.new(IP1)
  local bytes = layer:create_packet(IP2, NS.PROTO_UDP, { 1, 2, 3 })
  bytes[12] = bytes[12] ~ 0xFF  -- corrupt checksum byte
  local status = NS.IPLayer.parse_packet(bytes)
  expect(status).to_be("bad_checksum")
end)

-- ============================================================================
-- TCPSegment tests
-- ============================================================================

add_test("TCPSegment/new_creates_segment_with_defaults", function()
  local seg = NS.TCPSegment.new(12345, 80, 1000, 0, NS.TCP_FLAG_SYN, 65535, {})
  expect(seg.src_port).to_be(12345)
  expect(seg.dst_port).to_be(80)
  expect(seg.seq_num).to_be(1000)
  expect(seg.flags).to_be(NS.TCP_FLAG_SYN)
end)

add_test("TCPSegment/has_flag_works", function()
  local seg = NS.TCPSegment.new(1, 2, 0, 0, NS.TCP_FLAG_SYN | NS.TCP_FLAG_ACK, 65535, {})
  expect(seg:has_flag(NS.TCP_FLAG_SYN)).to_be(true)
  expect(seg:has_flag(NS.TCP_FLAG_ACK)).to_be(true)
  expect(seg:has_flag(NS.TCP_FLAG_FIN)).to_be(false)
end)

add_test("TCPSegment/serialize_produces_at_least_20_bytes", function()
  local seg = NS.TCPSegment.new(1024, 80, 0, 0, 0, 65535, {})
  local b = seg:serialize()
  expect(#b).to_be_greater_than_or_equal(20)
end)

add_test("TCPSegment/deserialize_round_trips_serialize", function()
  local payload = { 72, 101, 108, 108, 111 }  -- "Hello"
  local seg1 = NS.TCPSegment.new(54321, 443, 999, 1000, NS.TCP_FLAG_ACK | NS.TCP_FLAG_PSH, 8192, payload)
  local b    = seg1:serialize()
  local seg2 = NS.TCPSegment.deserialize(b)
  expect(seg2.src_port).to_be(54321)
  expect(seg2.dst_port).to_be(443)
  expect(seg2.seq_num).to_be(999)
  expect(seg2.ack_num).to_be(1000)
  expect(seg2:has_flag(NS.TCP_FLAG_ACK)).to_be(true)
  expect(seg2:has_flag(NS.TCP_FLAG_PSH)).to_be(true)
  expect(seg2.payload).to_equal(payload)
end)

add_test("TCPSegment/syn_packet_construction", function()
  local seg = NS.TCPSegment.new(60000, 80, 100, 0, NS.TCP_FLAG_SYN, 65535, {})
  local b = seg:serialize()
  local s2 = NS.TCPSegment.deserialize(b)
  expect(s2:has_flag(NS.TCP_FLAG_SYN)).to_be(true)
  expect(s2:has_flag(NS.TCP_FLAG_ACK)).to_be(false)
end)

add_test("TCPSegment/fin_ack_packet", function()
  local seg = NS.TCPSegment.new(1, 2, 0, 0, NS.TCP_FLAG_FIN | NS.TCP_FLAG_ACK, 65535, {})
  expect(seg:has_flag(NS.TCP_FLAG_FIN)).to_be(true)
  expect(seg:has_flag(NS.TCP_FLAG_ACK)).to_be(true)
end)

-- ============================================================================
-- UDPDatagram tests
-- ============================================================================

add_test("UDPDatagram/new_creates_datagram", function()
  local dg = NS.UDPDatagram.new(12345, 53, { 1, 2, 3 })
  expect(dg.src_port).to_be(12345)
  expect(dg.dst_port).to_be(53)
  expect(dg.length).to_be(11)  -- 8 header + 3 payload
  expect(dg.payload).to_equal({ 1, 2, 3 })
end)

add_test("UDPDatagram/serialize_produces_at_least_8_bytes", function()
  local dg = NS.UDPDatagram.new(1000, 2000, {})
  local b = dg:serialize()
  expect(#b).to_be(8)
end)

add_test("UDPDatagram/deserialize_round_trips_serialize", function()
  local payload = { 100, 200 }
  local dg1 = NS.UDPDatagram.new(5000, 6000, payload)
  local b   = dg1:serialize()
  local dg2 = NS.UDPDatagram.deserialize(b)
  expect(dg2.src_port).to_be(5000)
  expect(dg2.dst_port).to_be(6000)
  expect(dg2.payload).to_equal(payload)
end)

add_test("UDPDatagram/empty_payload_udp_datagram", function()
  local dg = NS.UDPDatagram.new(0, 0, {})
  local b  = dg:serialize()
  local d2 = NS.UDPDatagram.deserialize(b)
  expect(d2.payload).to_equal({})
end)

-- ============================================================================
-- NetworkStack integration tests
-- ============================================================================

add_test("NetworkStack/new_creates_stack", function()
  local stack = NS.NetworkStack.new(IP1, MAC1)
  expect(stack.local_ip).to_equal(IP1)
  expect(stack.local_mac).to_equal(MAC1)
end)

add_test("NetworkStack/send_udp_and_receive_round_trip", function()
  local stack1 = NS.NetworkStack.new(IP1, MAC1)
  local stack2 = NS.NetworkStack.new(IP2, MAC2)

  -- Stack1 sends UDP to Stack2
  local payload = str_to_bytes("hello")
  local wire = stack1:send_udp(IP2, MAC2, 5000, 9000, payload)

  -- Wire bytes should be non-trivial
  expect(#wire).to_be_greater_than(14 + 20 + 8 + #payload)

  -- Stack2 receives
  local status, proto, src_ip, src_port, dst_port, got_payload = stack2:receive(wire)
  expect(status).to_be("ok")
  expect(proto).to_be("udp")
  expect(src_ip).to_equal(IP1)
  expect(src_port).to_be(5000)
  expect(dst_port).to_be(9000)
  expect(got_payload).to_equal(payload)
end)

add_test("NetworkStack/send_tcp_and_receive_round_trip", function()
  local stack1 = NS.NetworkStack.new(IP1, MAC1)
  local stack2 = NS.NetworkStack.new(IP2, MAC2)

  local payload = str_to_bytes("world")
  local wire = stack1:send_tcp(IP2, MAC2, 6000, 443, 1000, 2000,
                               NS.TCP_FLAG_ACK | NS.TCP_FLAG_PSH, payload)

  local status, proto, src_ip, src_port, dst_port, got_payload = stack2:receive(wire)
  expect(status).to_be("ok")
  expect(proto).to_be("tcp")
  expect(src_ip).to_equal(IP1)
  expect(src_port).to_be(6000)
  expect(dst_port).to_be(443)
  expect(got_payload).to_equal(payload)
end)

add_test("NetworkStack/receive_returns_error_for_too_short_frame", function()
  local stack = NS.NetworkStack.new(IP1, MAC1)
  local status, reason = stack:receive({ 1, 2, 3 })
  expect(status).to_be("error")
  expect(reason).to_be("too_short")
end)

add_test("NetworkStack/receive_returns_error_for_non_ipv4_ether_type", function()
  local stack = NS.NetworkStack.new(IP1, MAC1)
  local frame = NS.EthernetFrame.new(MAC1, MAC2, NS.ETHERTYPE_ARP, { 1, 2, 3, 4 })
  local wire = frame:serialize()
  local status, reason = stack:receive(wire)
  expect(status).to_be("error")
  expect(reason).to_be("not_ipv4")
end)

add_test("NetworkStack/add_route_and_add_arp_are_immutable", function()
  local stack = NS.NetworkStack.new(IP1, MAC1)
  stack:add_route({ 0, 0, 0, 0 }, { 0, 0, 0, 0 }, IP2, "eth0")
  stack:add_arp("192.168.1.20", MAC2)
  -- Original is unchanged
  expect(stack.routing_table:lookup(IP2)).to_be_nil()
  expect(stack.arp_table:lookup("192.168.1.20")).to_be_nil()
end)

add_test("NetworkStack/stack_with_routing_and_arp_entries", function()
  local stack = NS.NetworkStack.new(IP1, MAC1)
  local s2 = stack:add_route({ 192, 168, 1, 0 }, { 255, 255, 255, 0 }, { 0, 0, 0, 0 }, "eth0")
  local s3 = s2:add_arp("192.168.1.20", MAC2)
  local route = s3.routing_table:lookup(IP2)
  expect(route).to_be_defined()
  local mac = s3.arp_table:lookup("192.168.1.20")
  expect(mac).to_equal(MAC2)
end)

add_test("NetworkStack/send_and_receive_multiple_packets_in_sequence", function()
  local sender   = NS.NetworkStack.new(IP1, MAC1)
  local receiver = NS.NetworkStack.new(IP2, MAC2)
  for i = 1, 5 do
    local wire = sender:send_udp(IP2, MAC2, 1000 + i, 2000, { i })
    local st, proto, _, sp, _, pl = receiver:receive(wire)
    expect(st).to_be("ok")
    expect(proto).to_be("udp")
    expect(sp).to_be(1000 + i)
    expect(pl).to_equal({ i })
  end
end)

os.exit(Harness.run_main(suite), true)
