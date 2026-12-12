# frozen_string_literal: true

require "coding_adventures_test_bootstrap"
require "coding_adventures_arm1_gatelevel"

# ===========================================================================
# ARM1 Gate-Level Simulator Tests
# ===========================================================================
#
# These tests validate:
#   1. Bit conversion helpers (int_to_bits / bits_to_int)
#   2. Gate-level ALU (all operations via ripple-carry adders and gate trees)
#   3. Gate-level barrel shifter (mux tree implementation)
#   4. Cross-validation against the behavioral simulator
#
# The cross-validation tests are the ultimate correctness guarantee: we run
# the same program on both simulators and verify they produce identical
# register and flag state after every instruction.

module CodingAdventures
  module Arm1GatelevelTests
    extend CodingAdventures::TestBootstrap::Matchers

    TestBootstrap = CodingAdventures::TestBootstrap
    Matchers = TestBootstrap::Matchers
    AG = CodingAdventures::Arm1Gatelevel
    Sim = AG::Sim
    ARM1GateLevel = AG::ARM1GateLevel

    def self.load_program_words(cpu, instructions)
      code = instructions.flat_map do |inst|
        [inst & 0xFF, (inst >> 8) & 0xFF, (inst >> 16) & 0xFF, (inst >> 24) & 0xFF]
      end
      cpu.load_program(code, 0)
    end

    def self.cross_validate(_name, instructions)
      behavioral = Sim::ARM1.new(4096)
      gate_level = ARM1GateLevel.new(4096)

      load_program_words(behavioral, instructions)
      load_program_words(gate_level, instructions)

      b_traces = behavioral.run(200)
      g_traces = gate_level.run(200)

      expect(g_traces).to_have_length(b_traces.length)

      b_traces.each_with_index do |bt, i|
        gt = g_traces[i]
        expect(gt.address).to_equal(bt.address)
        expect(gt.condition_met).to_equal(bt.condition_met)

        16.times do |r|
          expect(gt.regs_after[r]).to_equal(bt.regs_after[r])
        end

        expect(gt.flags_after).to_equal(bt.flags_after)
      end
    end

    def self.build_suite
      suite = TestBootstrap::Harness::Suite.new

      # =====================================================================
      # Bit Conversion
      # =====================================================================

      suite.add("bit_conversion/int_to_bits_basic") do |_ctx|
        Matchers.verify do
          bits = AG.int_to_bits(5, 32)
          expect(bits[0]).to_equal(1)
          expect(bits[1]).to_equal(0)
          expect(bits[2]).to_equal(1)
          expect(AG.bits_to_int(bits)).to_equal(5)
        end
      end

      suite.add("bit_conversion/roundtrip") do |_ctx|
        Matchers.verify do
          [0, 1, 42, 0xFF, 0xDEADBEEF, 0xFFFFFFFF].each do |v|
            bits = AG.int_to_bits(v, 32)
            expect(AG.bits_to_int(bits)).to_equal(v)
          end
        end
      end

      # =====================================================================
      # Gate-level ALU
      # =====================================================================

      suite.add("gate_alu/add") do |_ctx|
        Matchers.verify do
          a = AG.int_to_bits(1, 32)
          b = AG.int_to_bits(2, 32)
          r = AG.gate_alu_execute(Sim::OP_ADD, a, b, 0, 0, 0)
          expect(AG.bits_to_int(r.result)).to_equal(3)
          expect(r.n).to_equal(0)
          expect(r.z).to_equal(0)
          expect(r.c).to_equal(0)
          expect(r.v).to_equal(0)
        end
      end

      suite.add("gate_alu/sub_zero") do |_ctx|
        Matchers.verify do
          a = AG.int_to_bits(5, 32)
          b = AG.int_to_bits(5, 32)
          r = AG.gate_alu_execute(Sim::OP_SUB, a, b, 0, 0, 0)
          expect(AG.bits_to_int(r.result)).to_equal(0)
          expect(r.z).to_equal(1)
          expect(r.c).to_equal(1)
        end
      end

      suite.add("gate_alu/logical_and") do |_ctx|
        Matchers.verify do
          a = AG.int_to_bits(0xFF00FF00, 32)
          b = AG.int_to_bits(0x0FF00FF0, 32)
          r = AG.gate_alu_execute(Sim::OP_AND, a, b, 0, 0, 0)
          expect(AG.bits_to_int(r.result)).to_equal(0x0F000F00)
        end
      end

      suite.add("gate_alu/logical_eor") do |_ctx|
        Matchers.verify do
          a = AG.int_to_bits(0xFF00FF00, 32)
          b = AG.int_to_bits(0x0FF00FF0, 32)
          r = AG.gate_alu_execute(Sim::OP_EOR, a, b, 0, 0, 0)
          expect(AG.bits_to_int(r.result)).to_equal(0xF0F0F0F0)
        end
      end

      suite.add("gate_alu/logical_orr") do |_ctx|
        Matchers.verify do
          a = AG.int_to_bits(0xFF00FF00, 32)
          b = AG.int_to_bits(0x0FF00FF0, 32)
          r = AG.gate_alu_execute(Sim::OP_ORR, a, b, 0, 0, 0)
          expect(AG.bits_to_int(r.result)).to_equal(0xFFF0FFF0)
        end
      end

      suite.add("gate_alu/mov") do |_ctx|
        Matchers.verify do
          b = AG.int_to_bits(42, 32)
          r = AG.gate_alu_execute(Sim::OP_MOV, Array.new(32, 0), b, 0, 0, 0)
          expect(AG.bits_to_int(r.result)).to_equal(42)
        end
      end

      suite.add("gate_alu/mvn") do |_ctx|
        Matchers.verify do
          b = AG.int_to_bits(0, 32)
          r = AG.gate_alu_execute(Sim::OP_MVN, Array.new(32, 0), b, 0, 0, 0)
          expect(AG.bits_to_int(r.result)).to_equal(0xFFFFFFFF)
        end
      end

      suite.add("gate_alu/bic") do |_ctx|
        Matchers.verify do
          a = AG.int_to_bits(0xFFFFFFFF, 32)
          b = AG.int_to_bits(0x0000FF00, 32)
          r = AG.gate_alu_execute(Sim::OP_BIC, a, b, 0, 0, 0)
          expect(AG.bits_to_int(r.result)).to_equal(0xFFFF00FF)
        end
      end

      # =====================================================================
      # Gate-level Barrel Shifter
      # =====================================================================

      suite.add("barrel_shifter/lsl_4") do |_ctx|
        Matchers.verify do
          value = AG.int_to_bits(0xFF, 32)
          result, _ = AG.gate_barrel_shift(value, 0, 4, 0, false)
          expect(AG.bits_to_int(result)).to_equal(0xFF0)
        end
      end

      suite.add("barrel_shifter/lsr_8") do |_ctx|
        Matchers.verify do
          value = AG.int_to_bits(0xFF00, 32)
          result, _ = AG.gate_barrel_shift(value, 1, 8, 0, false)
          expect(AG.bits_to_int(result)).to_equal(0xFF)
        end
      end

      suite.add("barrel_shifter/ror_4") do |_ctx|
        Matchers.verify do
          value = AG.int_to_bits(0x0000000F, 32)
          result, _ = AG.gate_barrel_shift(value, 3, 4, 0, false)
          expect(AG.bits_to_int(result)).to_equal(0xF0000000)
        end
      end

      suite.add("barrel_shifter/rrx") do |_ctx|
        Matchers.verify do
          value = AG.int_to_bits(0x00000001, 32)
          result, carry = AG.gate_barrel_shift(value, 3, 0, 1, false)
          expect(AG.bits_to_int(result)).to_equal(0x80000000)
          expect(carry).to_equal(1)
        end
      end

      suite.add("barrel_shifter/asr_negative") do |_ctx|
        Matchers.verify do
          value = AG.int_to_bits(0x80000000, 32)
          result, _ = AG.gate_barrel_shift(value, 2, 1, 0, false)
          expect(AG.bits_to_int(result)).to_equal(0xC0000000)
        end
      end

      # =====================================================================
      # Gate-level CPU basics
      # =====================================================================

      suite.add("gate_cpu/new_and_reset") do |_ctx|
        Matchers.verify do
          cpu = ARM1GateLevel.new(1024)
          expect(cpu.mode).to_equal(Sim::MODE_SVC)
          expect(cpu.pc).to_equal(0)
        end
      end

      suite.add("gate_cpu/halt") do |_ctx|
        Matchers.verify do
          cpu = ARM1GateLevel.new(1024)
          load_program_words(cpu, [Sim.encode_halt])
          traces = cpu.run(10)
          expect(cpu.halted?).to_be_truthy
          expect(traces).to_have_length(1)
        end
      end

      suite.add("gate_cpu/gate_ops_tracking") do |_ctx|
        Matchers.verify do
          cpu = ARM1GateLevel.new(1024)
          load_program_words(cpu, [
            Sim.encode_mov_imm(Sim::COND_AL, 0, 42),
            Sim.encode_halt
          ])
          cpu.run(10)
          expect(cpu.gate_ops).to_be_greater_than(0)
        end
      end

      # =====================================================================
      # Cross-validation: Gate-level vs Behavioral
      # =====================================================================

      suite.add("cross_validation/one_plus_two") do |_ctx|
        Matchers.verify do
          cross_validate("1+2", [
            Sim.encode_mov_imm(Sim::COND_AL, 0, 1),
            Sim.encode_mov_imm(Sim::COND_AL, 1, 2),
            Sim.encode_alu_reg(Sim::COND_AL, Sim::OP_ADD, 0, 2, 0, 1),
            Sim.encode_halt
          ])
        end
      end

      suite.add("cross_validation/subs_with_flags") do |_ctx|
        Matchers.verify do
          cross_validate("SUBS", [
            Sim.encode_mov_imm(Sim::COND_AL, 0, 5),
            Sim.encode_mov_imm(Sim::COND_AL, 1, 5),
            Sim.encode_alu_reg(Sim::COND_AL, Sim::OP_SUB, 1, 2, 0, 1),
            Sim.encode_halt
          ])
        end
      end

      suite.add("cross_validation/conditional") do |_ctx|
        Matchers.verify do
          cross_validate("conditional", [
            Sim.encode_mov_imm(Sim::COND_AL, 0, 5),
            Sim.encode_mov_imm(Sim::COND_AL, 1, 5),
            Sim.encode_alu_reg(Sim::COND_AL, Sim::OP_SUB, 1, 2, 0, 1),
            Sim.encode_mov_imm(Sim::COND_NE, 3, 99),
            Sim.encode_mov_imm(Sim::COND_EQ, 4, 42),
            Sim.encode_halt
          ])
        end
      end

      suite.add("cross_validation/barrel_shifter") do |_ctx|
        Matchers.verify do
          add_with_shift = (Sim::COND_AL << 28) |
            (Sim::OP_ADD << 21) |
            (0 << 16) | (1 << 12) | (2 << 7) |
            (Sim::SHIFT_LSL << 5) | 0

          cross_validate("barrel_shifter", [
            Sim.encode_mov_imm(Sim::COND_AL, 0, 7),
            add_with_shift,
            Sim.encode_halt
          ])
        end
      end

      suite.add("cross_validation/loop") do |_ctx|
        Matchers.verify do
          cross_validate("loop_sum_1_to_10", [
            Sim.encode_mov_imm(Sim::COND_AL, 0, 0),
            Sim.encode_mov_imm(Sim::COND_AL, 1, 10),
            Sim.encode_alu_reg(Sim::COND_AL, Sim::OP_ADD, 0, 0, 0, 1),
            Sim.encode_data_processing(Sim::COND_AL, Sim::OP_SUB, 1, 1, 1, (1 << 25) | 1),
            Sim.encode_branch(Sim::COND_NE, false, -16),
            Sim.encode_halt
          ])
        end
      end

      suite.add("cross_validation/ldr_str") do |_ctx|
        Matchers.verify do
          cross_validate("ldr_str", [
            Sim.encode_mov_imm(Sim::COND_AL, 0, 42),
            Sim.encode_data_processing(Sim::COND_AL, Sim::OP_MOV, 0, 0, 1, (1 << 25) | (12 << 8) | 1),
            Sim.encode_str(Sim::COND_AL, 0, 1, 0, true),
            Sim.encode_mov_imm(Sim::COND_AL, 0, 0),
            Sim.encode_ldr(Sim::COND_AL, 0, 1, 0, true),
            Sim.encode_halt
          ])
        end
      end

      suite.add("cross_validation/stm_ldm") do |_ctx|
        Matchers.verify do
          cross_validate("stm_ldm", [
            Sim.encode_mov_imm(Sim::COND_AL, 0, 10),
            Sim.encode_mov_imm(Sim::COND_AL, 1, 20),
            Sim.encode_mov_imm(Sim::COND_AL, 2, 30),
            Sim.encode_mov_imm(Sim::COND_AL, 3, 40),
            Sim.encode_data_processing(Sim::COND_AL, Sim::OP_MOV, 0, 0, 5, (1 << 25) | (12 << 8) | 1),
            Sim.encode_stm(Sim::COND_AL, 5, 0x000F, true, "IA"),
            Sim.encode_mov_imm(Sim::COND_AL, 0, 0),
            Sim.encode_mov_imm(Sim::COND_AL, 1, 0),
            Sim.encode_mov_imm(Sim::COND_AL, 2, 0),
            Sim.encode_mov_imm(Sim::COND_AL, 3, 0),
            Sim.encode_data_processing(Sim::COND_AL, Sim::OP_MOV, 0, 0, 5, (1 << 25) | (12 << 8) | 1),
            Sim.encode_ldm(Sim::COND_AL, 5, 0x000F, true, "IA"),
            Sim.encode_halt
          ])
        end
      end

      suite.add("cross_validation/branch_and_link") do |_ctx|
        Matchers.verify do
          cross_validate("branch_and_link", [
            Sim.encode_mov_imm(Sim::COND_AL, 0, 7),
            Sim.encode_branch(Sim::COND_AL, true, 4),
            Sim.encode_halt,
            0,
            Sim.encode_alu_reg(Sim::COND_AL, Sim::OP_ADD, 0, 0, 0, 0),
            Sim.encode_data_processing(Sim::COND_AL, Sim::OP_MOV, 1, 0, 15, 14)
          ])
        end
      end

      suite
    end
  end
end

exit(CodingAdventures::TestBootstrap::Harness.run_main(CodingAdventures::Arm1GatelevelTests.build_suite, ARGV))
