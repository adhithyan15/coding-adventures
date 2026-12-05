# frozen_string_literal: true

module CodingAdventures
  module TestBootstrap
    # Typed TFV v1 value AST, canonical IEEE-754 bit equality, and deep
    # equality (TF01 sections 2.2 and 3.1).
    #
    # Eight value kinds form a closed tagged domain:
    #
    #   :null     N                 nil
    #   :bool     T / F             true / false
    #   :int      I<int>            arbitrary-precision Integer, <= 1000 digits
    #   :f64      D<16 hex>         exact 64-bit IEEE-754 bit pattern (0..2^64-1)
    #   :bytes    X<hex>            Encoding::BINARY String (never equals :text)
    #   :text     S<hex>            valid Encoding::UTF_8 String (never :bytes)
    #   :list     L<n> ...          ordered Array of Value
    #   :map      M<n> ...          ordered Array of [key_Value, val_Value] pairs
    #
    # Why store :f64 as raw 64-bit IEEE-754 integers?
    #   Ruby's Float `==` treats `-0.0 == 0.0` as true and `NaN == NaN` as false.
    #   TF01 section 3.1 requires the exact opposite: `-0.0` and `+0.0` differ,
    #   while every NaN payload equals every other NaN payload.  Packing a Float
    #   as big-endian IEEE-754 (`[x].pack("G").unpack1("Q>")`) preserves every
    #   bit pattern portably regardless of host endianness.
    module Tfv
      HEADER = "tfv 1"
      MAX_DEPTH = 64
      MAX_INT_DIGITS = 1000
      MAX_INPUT = 1 << 20
      NAN_CANON_BITS = 0x7FF8_0000_0000_0000
      MASK64 = 0xFFFF_FFFF_FFFF_FFFF
      F64_EXPONENT_MASK = 0x7FF
      F64_MANTISSA_MASK = (1 << 52) - 1

      class InvalidTfvError < StandardError
        def initialize(message)
          super("invalid TFV: #{message}")
        end
      end

      # Immutable tagged value in the TFV v1 AST.
      class Value
        attr_reader :kind, :value

        def initialize(kind, value)
          @kind = kind
          @value = value
          freeze
        end

        def null? = @kind == :null

        def bool? = @kind == :bool

        def int? = @kind == :int

        def f64? = @kind == :f64

        def bytes? = @kind == :bytes

        def text? = @kind == :text

        def list? = @kind == :list

        def map? = @kind == :map

        def ==(other)
          other.is_a?(Value) && Tfv.values_equal?(self, other)
        end

        def eql?(other)
          other.is_a?(Value) && Tfv.canonical_key(self) == Tfv.canonical_key(other)
        end

        def hash
          Tfv.canonical_key(self).hash
        end

        def to_s
          Tfv.encode(self)
        end

        def inspect
          "#<Tfv::Value #{Tfv.encode(self)}>"
        end
      end

      # A single decoded TFV v1 record: `<id> R<n> K<field> <value> ...`.
      class Record
        attr_reader :id, :fields

        def initialize(id, fields)
          @id = id.freeze
          @fields = fields.map { |name, val| [name.freeze, val].freeze }.freeze
          freeze
        end

        def [](field_name)
          pair = @fields.find { |name, _| name == field_name }
          pair&.last
        end

        def field?(field_name)
          @fields.any? { |name, _| name == field_name }
        end

        def field_names
          @fields.map(&:first)
        end

        def to_h
          @fields.to_h
        end

        def ==(other)
          other.is_a?(Record) && @id == other.id && @fields == other.fields
        end

        def inspect
          "#<Tfv::Record #{@id} (#{@fields.size} fields)>"
        end
      end

      NULL_VAL = Value.new(:null, nil)
      TRUE_VAL = Value.new(:bool, true)
      FALSE_VAL = Value.new(:bool, false)

      def self.null = NULL_VAL

      def self.bool(value)
        return TRUE_VAL if value.equal?(true)
        return FALSE_VAL if value.equal?(false)

        raise TypeError, "tfv bool expects true or false, not #{value.class}"
      end

      def self.int(value)
        raise TypeError, "tfv int expects Integer, not #{value.class}" unless value.is_a?(Integer)

        digits = value.abs.to_s
        raise InvalidTfvError, "integer of #{digits.length} digits exceeds #{MAX_INT_DIGITS}" if digits.length > MAX_INT_DIGITS

        Value.new(:int, value)
      end

      def self.f64(bits)
        raise TypeError, "tfv f64 expects Integer bit pattern, not #{bits.class}" unless bits.is_a?(Integer)
        raise RangeError, "f64 bits out of 64-bit range: #{bits}" if bits.negative? || bits > MASK64

        Value.new(:f64, bits)
      end

      def self.f64_from_float(value)
        raise TypeError, "tfv f64_from_float expects Float, not #{value.class}" unless value.is_a?(Float)

        Value.new(:f64, float_to_bits(value))
      end

      def self.bytes(value)
        raise TypeError, "tfv bytes expects String, not #{value.class}" unless value.is_a?(String)

        Value.new(:bytes, value.b.freeze)
      end

      def self.text(value)
        raise TypeError, "tfv text expects String, not #{value.class}" unless value.is_a?(String)

        utf8 = value.encode(Encoding::UTF_8)
        raise InvalidTfvError, "text is not valid UTF-8" unless utf8.valid_encoding?

        Value.new(:text, utf8.freeze)
      end

      def self.list(items)
        raise TypeError, "tfv list expects Array, not #{items.class}" unless items.is_a?(Array)

        frozen = items.map do |item|
          raise TypeError, "tfv list element must be Tfv::Value, not #{item.class}" unless item.is_a?(Value)

          item
        end.freeze
        Value.new(:list, frozen)
      end

      def self.map(pairs)
        raise TypeError, "tfv map expects Array of [key, value] pairs, not #{pairs.class}" unless pairs.is_a?(Array)

        seen = {}
        frozen = pairs.map do |pair|
          raise TypeError, "tfv map entry must be a 2-element Array" unless pair.is_a?(Array) && pair.size == 2

          key, val = pair
          raise TypeError, "tfv map key must be Tfv::Value, not #{key.class}" unless key.is_a?(Value)
          raise TypeError, "tfv map value must be Tfv::Value, not #{val.class}" unless val.is_a?(Value)

          canon = canonical_key(key)
          raise InvalidTfvError, "duplicate map key" if seen.key?(canon)

          seen[canon] = true
          [key, val].freeze
        end.freeze
        Value.new(:map, frozen)
      end

      # Big-endian IEEE-754 float64 bits (`[x].pack("G").unpack1("Q>")`),
      # independent of host endianness.
      def self.float_to_bits(value)
        raise TypeError, "float_to_bits expects Float, not #{value.class}" unless value.is_a?(Float)

        [value].pack("G").unpack1("Q>")
      end

      def self.bits_to_float(bits)
        raise TypeError, "bits_to_float expects Integer, not #{bits.class}" unless bits.is_a?(Integer)
        raise RangeError, "f64 bits out of 64-bit range: #{bits}" if bits.negative? || bits > MASK64

        [bits].pack("Q>").unpack1("G")
      end

      # Every NaN payload maps to NAN_CANON_BITS; -0.0 and +0.0 stay distinct.
      def self.canonical_f64_bits(bits)
        exponent = (bits >> 52) & F64_EXPONENT_MASK
        mantissa = bits & F64_MANTISSA_MASK
        (exponent == F64_EXPONENT_MASK && mantissa != 0) ? NAN_CANON_BITS : bits
      end

      def self.f64_bits_equal?(bits_a, bits_b)
        canonical_f64_bits(bits_a) == canonical_f64_bits(bits_b)
      end

      def self.float_equal?(left, right)
        f64_bits_equal?(float_to_bits(left), float_to_bits(right))
      end

      # Deep equality per TF01 section 3.1:
      # - null, bool: same value
      # - int: same mathematical integer
      # - f64: canonical IEEE-754 bits (NaN == NaN, -0 != +0)
      # - bytes, text: same kind and identical byte sequence
      # - list: same length and pairwise values_equal?
      # - map: same size, order-independent key/value bijection
      def self.values_equal?(actual, expected)
        raise TypeError, "values_equal? expects Tfv::Value" unless actual.is_a?(Value) && expected.is_a?(Value)
        return false unless actual.kind == expected.kind

        case actual.kind
        when :null then true
        when :bool, :int, :bytes, :text then actual.value == expected.value
        when :f64 then f64_bits_equal?(actual.value, expected.value)
        when :list
          a_items = actual.value
          e_items = expected.value
          return false unless a_items.size == e_items.size

          a_items.each_with_index.all? { |item, i| values_equal?(item, e_items[i]) }
        when :map
          a_pairs = actual.value
          e_pairs = expected.value
          return false unless a_pairs.size == e_pairs.size

          a_pairs.all? do |ka, va|
            e_pairs.any? { |kb, vb| values_equal?(ka, kb) && values_equal?(va, vb) }
          end
        end
      end

      # Canonical equivalence key: `canonical_key(a) == canonical_key(b)` iff
      # `values_equal?(a, b)`.  Allows O(n log n) duplicate-key detection and
      # order-independent hashing without quadratic map comparisons.
      def self.canonical_key(val)
        case val.kind
        when :null then "N"
        when :bool then val.value ? "T" : "F"
        when :int then "I#{val.value}"
        when :f64 then format("D%016x", canonical_f64_bits(val.value))
        when :bytes then "X#{val.value.unpack1("H*")}"
        when :text then "S#{val.value.b.unpack1("H*")}"
        when :list
          items = val.value.map { |item| canonical_key(item) }
          "L#{items.size}[#{items.join(",")}]"
        when :map
          entries = val.value.map { |k, v| "#{canonical_key(k)}=>#{canonical_key(v)}" }.sort
          "M#{entries.size}{#{entries.join(",")}}"
        end
      end
    end
  end
end
