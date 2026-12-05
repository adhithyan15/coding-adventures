# frozen_string_literal: true

module CodingAdventures
  module TestBootstrap
    module Tfv
      # Canonical TFV v1 encoder and native Ruby <-> Tfv::Value conversions.
      #
      # Encoding a parsed Tfv::Record reproduces the input line byte for byte:
      #
      #   Tfv.encode(Tfv.int(-42))             # => "I-42"
      #   Tfv.encode(Tfv.f64_from_float(-0.0)) # => "D80000000000000000"
      #   Tfv.encode(Tfv.bytes("\x00\xff".b))  # => "X00ff"
      #   Tfv.encode(Tfv.text("a"))            # => "S61"
      def self.encode_tokens(val, out = [])
        raise TypeError, "encode expects Tfv::Value, not #{val.class}" unless val.is_a?(Value)

        case val.kind
        when :null then out << "N"
        when :bool then out << (val.value ? "T" : "F")
        when :int then out << "I#{val.value}"
        when :f64 then out << format("D%016x", val.value)
        when :bytes then out << "X#{val.value.unpack1("H*")}"
        when :text then out << "S#{val.value.b.unpack1("H*")}"
        when :list
          out << "L#{val.value.size}"
          val.value.each { |item| encode_tokens(item, out) }
        when :map
          out << "M#{val.value.size}"
          val.value.each do |k, v|
            encode_tokens(k, out)
            encode_tokens(v, out)
          end
        end
        out
      end

      def self.encode(val)
        encode_tokens(val).join(" ")
      end

      def self.encode_record(id_or_record, fields = nil)
        if id_or_record.is_a?(Record) && fields.nil?
          id = id_or_record.id
          pairs = id_or_record.fields
        else
          id = id_or_record
          pairs = fields
        end
        raise InvalidTfvError, "bad record id #{q(id.to_s)}" unless id.is_a?(String) && valid_id?(id)
        raise TypeError, "fields must be an Array" unless pairs.is_a?(Array)

        seen = {}
        tokens = [id, "R#{pairs.size}"]
        pairs.each do |name, val|
          raise InvalidTfvError, "bad field key #{q("K#{name}")}" unless name.is_a?(String) && valid_field_name?(name)
          raise InvalidTfvError, "duplicate field #{q(name)}" if seen.key?(name)

          seen[name] = true
          tokens << "K#{name}"
          encode_tokens(val, tokens)
        end
        tokens.join(" ")
      end

      def self.encode_file(records)
        raise TypeError, "records must be an Array" unless records.is_a?(Array)

        seen = {}
        lines = [HEADER]
        records.each do |rec|
          raise TypeError, "each record must be a Tfv::Record" unless rec.is_a?(Record)
          raise InvalidTfvError, "duplicate record id #{q(rec.id)}" if seen.key?(rec.id)

          seen[rec.id] = true
          lines << encode_record(rec)
        end
        "#{lines.join("\n")}\n"
      end

      # Converts native Ruby values into Tfv::Value for Level 1 matchers and
      # tests.  Binary Strings become :bytes; UTF-8 Strings become :text;
      # Integers become :int; Floats become :f64; Arrays become :list; Hashes
      # become :map.  Already-wrapped Tfv::Values are returned as-is.
      def self.from_ruby(obj, depth = 0)
        case obj
        when Value then obj
        when nil then null
        when true, false then bool(obj)
        when Integer then int(obj)
        when Float then f64_from_float(obj)
        when String
          (obj.encoding == Encoding::BINARY) ? bytes(obj) : text(obj)
        when Array
          raise InvalidTfvError, "nesting deeper than #{MAX_DEPTH}" if depth + 1 > MAX_DEPTH

          list(obj.map { |item| from_ruby(item, depth + 1) })
        when Hash
          raise InvalidTfvError, "nesting deeper than #{MAX_DEPTH}" if depth + 1 > MAX_DEPTH

          map(obj.map { |k, v| [from_ruby(k, depth + 1), from_ruby(v, depth + 1)] })
        else
          raise TypeError, "cannot convert #{obj.class} to Tfv::Value"
        end
      end

      # Converts a Tfv::Value back to native Ruby primitives.  Note that Ruby's
      # native Hash collapses `+0.0` and `-0.0` keys and treats `NaN` keys by
      # object identity; use Tfv::Value directly when exact TF01 map key
      # semantics are required.
      def self.to_ruby(val)
        raise TypeError, "to_ruby expects Tfv::Value, not #{val.class}" unless val.is_a?(Value)

        case val.kind
        when :null then nil
        when :bool, :int, :bytes, :text then val.value
        when :f64 then bits_to_float(val.value)
        when :list then val.value.map { |item| to_ruby(item) }
        when :map then val.value.to_h { |k, v| [to_ruby(k), to_ruby(v)] }
        end
      end
    end
  end
end
