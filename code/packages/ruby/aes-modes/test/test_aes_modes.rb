# frozen_string_literal: true

require "coding_adventures_test_bootstrap"
require "coding_adventures_aes_modes"

# =============================================================================
# Tests for AES modes of operation --- ECB, CBC, CTR, GCM.
#
# Uses NIST SP 800-38A test vectors for ECB, CBC, CTR, and NIST GCM
# specification test vectors for GCM.
# =============================================================================

module CodingAdventures
  module AesModesTests
    extend CodingAdventures::TestBootstrap::Matchers

    TestBootstrap = CodingAdventures::TestBootstrap
    Matchers = TestBootstrap::Matchers
    M = CodingAdventures::AesModes

    # NIST SP 800-38A test vectors
    NIST_KEY = ["2b7e151628aed2a6abf7158809cf4f3c"].pack("H*")

    NIST_PT_BLOCKS = [
      "6bc1bee22e409f96e93d7e117393172a",
      "ae2d8a571e03ac9c9eb76fac45af8e51",
      "30c81c46a35ce411e5fbc1191a0a52ef",
      "f69f2445df4f9b17ad2b417be66c3710"
    ].map { |h| [h].pack("H*") }

    ECB_CT_BLOCKS = [
      "3ad77bb40d7a3660a89ecaf32466ef97",
      "f5d3d58503b9699de785895a96fdbaaf",
      "43b1cd7f598ece23881b00e3ed030688",
      "7b0c785e27e8ad3f8223207104725dd4"
    ].map { |h| [h].pack("H*") }

    CBC_IV = ["000102030405060708090a0b0c0d0e0f"].pack("H*")

    CBC_CT_BLOCKS = [
      "7649abac8119b246cee98e9b12e9197d",
      "5086cb9b507219ee95db113a917678b2",
      "73bed6b8e3c1743b7116e69e22229516",
      "3ff1caa1681fac09120eca307586e1a7"
    ].map { |h| [h].pack("H*") }

    GCM_KEY = ["feffe9928665731c6d6a8f9467308308"].pack("H*")
    GCM_IV = ["cafebabefacedbaddecaf888"].pack("H*")

    GCM_PT = [
      "d9313225f88406e5a55909c5aff5269a",
      "86a7a9531534f7da2e4c303d8a318a72",
      "1c3c0c95956809532fcf0e2449a6b525",
      "b16aedf5aa0de657ba637b391aafd255"
    ].map { |h| [h].pack("H*") }.join

    GCM_CT = [
      "42831ec2217774244b7221b784d0d49c",
      "e3aa212f2c02a4e035c17e2329aca12e",
      "21d514b25466931c7d8f6a5aac84aa05",
      "1ba30b396a0aac973d58e091473f5985"
    ].map { |h| [h].pack("H*") }.join

    GCM_TAG = ["4d5c2af327cd64a62cf35abd2ba6fab4"].pack("H*")

    # Test Case 4
    GCM_AAD_TC4 = ["feedfacedeadbeeffeedfacedeadbeefabaddad2"].pack("H*")
    GCM_PT_TC4 = [
      "d9313225f88406e5a55909c5aff5269a",
      "86a7a9531534f7da2e4c303d8a318a72",
      "1c3c0c95956809532fcf0e2449a6b525",
      "b16aedf5aa0de657ba637b39"
    ].map { |h| [h].pack("H*") }.join

    GCM_CT_TC4 = [
      "42831ec2217774244b7221b784d0d49c",
      "e3aa212f2c02a4e035c17e2329aca12e",
      "21d514b25466931c7d8f6a5aac84aa05",
      "1ba30b396a0aac973d58e091"
    ].map { |h| [h].pack("H*") }.join

    GCM_TAG_TC4 = ["5bc94fbc3221a5db94fae95ae7121a47"].pack("H*")

    def self.build_suite
      suite = TestBootstrap::Harness::Suite.new

      # =======================================================================
      # PKCS#7 Padding
      # =======================================================================

      suite.add("pkcs7/pad_short") do |_ctx|
        Matchers.verify do
          result = M.pkcs7_pad("hello".b)
          expect(result.bytesize).to_equal(16)
          expect(result.bytes[5..]).to_equal([11] * 11)
        end
      end

      suite.add("pkcs7/pad_aligned") do |_ctx|
        Matchers.verify do
          result = M.pkcs7_pad("0123456789abcdef".b)
          expect(result.bytesize).to_equal(32)
          expect(result.bytes[16..]).to_equal([16] * 16)
        end
      end

      suite.add("pkcs7/roundtrip") do |_ctx|
        Matchers.verify do
          (0..33).each do |length|
            data = (0...length).map { |i| i % 256 }.pack("C*")
            expect(M.pkcs7_unpad(M.pkcs7_pad(data))).to_equal(data)
          end
        end
      end

      suite.add("pkcs7/unpad_invalid") do |_ctx|
        Matchers.verify do
          expect(-> { M.pkcs7_unpad("".b) }).to_raise(ArgumentError)
          expect(-> { M.pkcs7_unpad("hello".b) }).to_raise(ArgumentError)
        end
      end

      # =======================================================================
      # ECB Mode
      # =======================================================================

      suite.add("ecb/single_block") do |_ctx|
        Matchers.verify do
          ct = M.ecb_encrypt(NIST_PT_BLOCKS[0], NIST_KEY)
          expect(ct.byteslice(0, 16)).to_equal(ECB_CT_BLOCKS[0])
        end
      end

      suite.add("ecb/roundtrip") do |_ctx|
        Matchers.verify do
          pt = NIST_PT_BLOCKS.join
          ct = M.ecb_encrypt(pt, NIST_KEY)
          expect(M.ecb_decrypt(ct, NIST_KEY)).to_equal(pt)
        end
      end

      suite.add("ecb/identical_blocks") do |_ctx|
        Matchers.verify do
          block = "A".b * 16
          ct = M.ecb_encrypt(block * 3, NIST_KEY)
          expect(ct.byteslice(16, 16)).to_equal(ct.byteslice(0, 16))
          expect(ct.byteslice(32, 16)).to_equal(ct.byteslice(16, 16))
        end
      end

      suite.add("ecb/empty") do |_ctx|
        Matchers.verify do
          ct = M.ecb_encrypt("".b, NIST_KEY)
          expect(M.ecb_decrypt(ct, NIST_KEY)).to_equal("".b)
        end
      end

      suite.add("ecb/various_lengths") do |_ctx|
        Matchers.verify do
          [1, 15, 16, 17, 31, 32, 48, 100].each do |length|
            pt = (0...length).map { |i| i % 256 }.pack("C*")
            ct = M.ecb_encrypt(pt, NIST_KEY)
            expect(M.ecb_decrypt(ct, NIST_KEY)).to_equal(pt)
          end
        end
      end

      # =======================================================================
      # CBC Mode
      # =======================================================================

      suite.add("cbc/single_block") do |_ctx|
        Matchers.verify do
          ct = M.cbc_encrypt(NIST_PT_BLOCKS[0], NIST_KEY, CBC_IV)
          expect(ct.byteslice(0, 16)).to_equal(CBC_CT_BLOCKS[0])
        end
      end

      suite.add("cbc/all_nist_blocks") do |_ctx|
        Matchers.verify do
          pt = NIST_PT_BLOCKS.join
          ct = M.cbc_encrypt(pt, NIST_KEY, CBC_IV)
          CBC_CT_BLOCKS.each_with_index do |expected, i|
            expect(ct.byteslice(i * 16, 16)).to_equal(expected)
          end
        end
      end

      suite.add("cbc/roundtrip") do |_ctx|
        Matchers.verify do
          pt = NIST_PT_BLOCKS.join
          ct = M.cbc_encrypt(pt, NIST_KEY, CBC_IV)
          expect(M.cbc_decrypt(ct, NIST_KEY, CBC_IV)).to_equal(pt)
        end
      end

      suite.add("cbc/different_iv") do |_ctx|
        Matchers.verify do
          pt = "A".b * 16
          iv1 = "\x00".b * 16
          iv2 = "\x01".b * 16
          expect(M.cbc_encrypt(pt, NIST_KEY, iv1)).not.to_equal(M.cbc_encrypt(pt, NIST_KEY, iv2))
        end
      end

      suite.add("cbc/invalid_iv") do |_ctx|
        Matchers.verify do
          expect(-> { M.cbc_encrypt("test".b, NIST_KEY, "short".b) }).to_raise(ArgumentError)
          expect(-> { M.cbc_decrypt("\x00".b * 16, NIST_KEY, "short".b) }).to_raise(ArgumentError)
        end
      end

      suite.add("cbc/empty") do |_ctx|
        Matchers.verify do
          iv = "\x00".b * 16
          ct = M.cbc_encrypt("".b, NIST_KEY, iv)
          expect(M.cbc_decrypt(ct, NIST_KEY, iv)).to_equal("".b)
        end
      end

      suite.add("cbc/various_lengths") do |_ctx|
        Matchers.verify do
          iv = "\x00".b * 16
          [1, 15, 16, 17, 31, 32, 48, 100].each do |length|
            pt = (0...length).map { |i| i % 256 }.pack("C*")
            ct = M.cbc_encrypt(pt, NIST_KEY, iv)
            expect(M.cbc_decrypt(ct, NIST_KEY, iv)).to_equal(pt)
          end
        end
      end

      # =======================================================================
      # CTR Mode
      # =======================================================================

      suite.add("ctr/roundtrip") do |_ctx|
        Matchers.verify do
          nonce = "\x00".b * 12
          pt = "Hello, CTR mode! This is a test of counter mode encryption.".b
          ct = M.ctr_encrypt(pt, NIST_KEY, nonce)
          expect(M.ctr_decrypt(ct, NIST_KEY, nonce)).to_equal(pt)
        end
      end

      suite.add("ctr/same_length") do |_ctx|
        Matchers.verify do
          nonce = "\x00".b * 12
          [1, 5, 15, 16, 17, 31, 32, 100].each do |length|
            pt = "A".b * length
            ct = M.ctr_encrypt(pt, NIST_KEY, nonce)
            expect(ct.bytesize).to_equal(length)
          end
        end
      end

      suite.add("ctr/nonce_reuse_attack") do |_ctx|
        Matchers.verify do
          nonce = "\x00".b * 12
          p1 = "Attack at dawn!!".b
          p2 = "Attack at dusk!!".b
          c1 = M.ctr_encrypt(p1, NIST_KEY, nonce)
          c2 = M.ctr_encrypt(p2, NIST_KEY, nonce)

          ct_xor = M.xor_bytes(c1, c2)
          pt_xor = M.xor_bytes(p1, p2)
          expect(ct_xor).to_equal(pt_xor)
        end
      end

      suite.add("ctr/invalid_nonce") do |_ctx|
        Matchers.verify do
          expect(-> { M.ctr_encrypt("test".b, NIST_KEY, "short".b) }).to_raise(ArgumentError)
        end
      end

      suite.add("ctr/empty") do |_ctx|
        Matchers.verify do
          nonce = "\x00".b * 12
          ct = M.ctr_encrypt("".b, NIST_KEY, nonce)
          expect(ct).to_equal("".b)
        end
      end

      suite.add("ctr/decrypt_is_encrypt") do |_ctx|
        Matchers.verify do
          nonce = "\x00".b * 12
          pt = "Symmetric!".b
          ct = M.ctr_encrypt(pt, NIST_KEY, nonce)
          expect(M.ctr_encrypt(ct, NIST_KEY, nonce)).to_equal(pt)
        end
      end

      # =======================================================================
      # GCM Mode
      # =======================================================================

      suite.add("gcm/encrypt_nist_tc3") do |_ctx|
        Matchers.verify do
          ct, tag = M.gcm_encrypt(GCM_PT, GCM_KEY, GCM_IV)
          expect(ct).to_equal(GCM_CT)
          expect(tag).to_equal(GCM_TAG)
        end
      end

      suite.add("gcm/decrypt_nist_tc3") do |_ctx|
        Matchers.verify do
          pt = M.gcm_decrypt(GCM_CT, GCM_KEY, GCM_IV, "".b, GCM_TAG)
          expect(pt).to_equal(GCM_PT)
        end
      end

      suite.add("gcm/encrypt_nist_tc4") do |_ctx|
        Matchers.verify do
          ct, tag = M.gcm_encrypt(GCM_PT_TC4, GCM_KEY, GCM_IV, GCM_AAD_TC4)
          expect(ct).to_equal(GCM_CT_TC4)
          expect(tag).to_equal(GCM_TAG_TC4)
        end
      end

      suite.add("gcm/decrypt_nist_tc4") do |_ctx|
        Matchers.verify do
          pt = M.gcm_decrypt(GCM_CT_TC4, GCM_KEY, GCM_IV, GCM_AAD_TC4, GCM_TAG_TC4)
          expect(pt).to_equal(GCM_PT_TC4)
        end
      end

      suite.add("gcm/roundtrip") do |_ctx|
        Matchers.verify do
          pt = "Hello, GCM! This is authenticated encryption.".b
          aad = "additional data".b
          ct, tag = M.gcm_encrypt(pt, GCM_KEY, GCM_IV, aad)
          expect(M.gcm_decrypt(ct, GCM_KEY, GCM_IV, aad, tag)).to_equal(pt)
        end
      end

      suite.add("gcm/tampered_ciphertext") do |_ctx|
        Matchers.verify do
          pt = "Secret message!".b
          ct, tag = M.gcm_encrypt(pt, GCM_KEY, GCM_IV)
          tampered = ct.dup
          tampered.setbyte(0, tampered.getbyte(0) ^ 1)
          expect(-> { M.gcm_decrypt(tampered, GCM_KEY, GCM_IV, "".b, tag) }).to_raise(ArgumentError)
        end
      end

      suite.add("gcm/tampered_aad") do |_ctx|
        Matchers.verify do
          pt = "Secret message!".b
          aad = "metadata".b
          ct, tag = M.gcm_encrypt(pt, GCM_KEY, GCM_IV, aad)
          expect(-> { M.gcm_decrypt(ct, GCM_KEY, GCM_IV, "wrong".b, tag) }).to_raise(ArgumentError)
        end
      end

      suite.add("gcm/tampered_tag") do |_ctx|
        Matchers.verify do
          pt = "Secret message!".b
          ct, tag = M.gcm_encrypt(pt, GCM_KEY, GCM_IV)
          bad_tag = tag.dup
          bad_tag.setbyte(0, bad_tag.getbyte(0) ^ 1)
          expect(-> { M.gcm_decrypt(ct, GCM_KEY, GCM_IV, "".b, bad_tag) }).to_raise(ArgumentError)
        end
      end

      suite.add("gcm/empty_plaintext") do |_ctx|
        Matchers.verify do
          aad = "authenticate only".b
          ct, tag = M.gcm_encrypt("".b, GCM_KEY, GCM_IV, aad)
          expect(ct).to_equal("".b)
          expect(tag.bytesize).to_equal(16)
          expect(M.gcm_decrypt(ct, GCM_KEY, GCM_IV, aad, tag)).to_equal("".b)
        end
      end

      suite.add("gcm/invalid_iv") do |_ctx|
        Matchers.verify do
          expect(-> { M.gcm_encrypt("test".b, GCM_KEY, "short".b) }).to_raise(ArgumentError)
        end
      end

      suite.add("gcm/invalid_tag") do |_ctx|
        Matchers.verify do
          expect(-> { M.gcm_decrypt("test".b, GCM_KEY, GCM_IV, "".b, "short".b) }).to_raise(ArgumentError)
        end
      end

      suite
    end
  end
end

exit(CodingAdventures::TestBootstrap::Harness.run_main(CodingAdventures::AesModesTests.build_suite, ARGV))
