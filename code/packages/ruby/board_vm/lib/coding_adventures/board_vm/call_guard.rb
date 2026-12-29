# frozen_string_literal: true

module CodingAdventures
  module BoardVM
    # Checks a user's call *before* any of it happens.
    #
    # Why a separate layer?  A call such as
    #
    #   session.gpio_write(pin: -1, value: :high, handshake: true)
    #
    # is several exchanges with the board: HELLO, CAPS_QUERY, three upload
    # frames and a RUN.  The pin is only looked at by the third one, so without
    # an up-front check the board has already been talked to by the time the
    # mistake is noticed.  Worse, a bad `budget:` would surface after the new
    # program was uploaded.  The guard runs every argument check first:
    #
    #   user call -> closed? -> block? -> arity/keywords -> values
    #             -> capability -> the real method (first byte leaves here)
    #
    # `wrap` prepends a module onto a class that this package itself owns.  No
    # `method_missing` is involved, so a typo such as `gpio.wirte` stays an
    # ordinary NoMethodError and `respond_to?` stays truthful.
    module CallGuard
      INTEGER_RANGES = {
        pin: 0..0xFF,
        cs_pin: 0..0xFFFF,
        bus: 0..0xFF,
        address: 0..0xFFFF,
        byte: 0..0xFF,
        duty: 0..0xFFFF,
        sample: 0..0x0FFF,
        program_id: 0..0xFFFF,
        slot: 0..0xFF,
        region: 0..0xFF,
        offset: 0..0xFFFF,
        length: 0..0xFF,
        read_length: 0..0xFF,
        max_stack: 0..0xFF,
        duration_ms: 0..0xFFFF,
        high_ms: 0..0xFFFF,
        low_ms: 0..0xFFFF,
        budget: 0..0xFFFF_FFFF,
        instruction_budget: 0..0xFFFF_FFFF,
        time_budget_ms: 0..0xFFFF_FFFF,
        epoch_seconds: 0..0xFFFF_FFFF,
        host_nonce: 0..0xFFFF_FFFF
      }.freeze
      # Keywords whose default is nil, so passing nil explicitly is fine.
      OPTIONAL = %i[instruction_budget].freeze
      BOOLEANS = %i[
        handshake query_caps reset_vm keep_handles background allow_timeout allow_run_timeout
      ].freeze
      STRINGS = %i[host_name code const_pool module_bytes].freeze

      module_function

      # Wrap every public method defined directly on `klass`, except those in
      # `except` (plain readers and the close/closed? pair).
      def wrap(klass, except: [])
        names = klass.public_instance_methods(false) - except
        guard = Module.new do
          names.each do |name|
            parameters = klass.instance_method(name).parameters
            label = "#{klass.name.split("::").last}##{name}"
            define_method(name) do |*args, **kwargs, &block|
              CallGuard.check_shape!(label, parameters, args, kwargs, block)
              guard_call!(name, label, args, kwargs)
              kwargs.empty? ? super(*args, &block) : super(*args, **kwargs, &block)
            end
          end
        end
        klass.prepend(guard)
      end

      def check_shape!(label, parameters, args, kwargs, block)
        if block && parameters.none? { |kind, _| kind == :block }
          raise ArgumentError, "#{label} does not take a block"
        end

        required = parameters.count { |kind, _| kind == :req }
        most = required + parameters.count { |kind, _| kind == :opt }
        rest = parameters.any? { |kind, _| kind == :rest }
        if args.length < required || (!rest && args.length > most)
          raise ArgumentError, "#{label}: wrong number of arguments (given #{args.length}, expected #{required})"
        end

        missing = parameters.select { |kind, key| kind == :keyreq && !kwargs.key?(key) }.map(&:last)
        unless missing.empty?
          raise ArgumentError, "#{label}: missing keyword: #{missing.map(&:inspect).join(", ")}"
        end
        return if parameters.any? { |kind, _| kind == :keyrest }

        known = parameters.select { |kind, _| kind == :key || kind == :keyreq }.map(&:last)
        unknown = kwargs.keys - known
        return if unknown.empty?

        raise ArgumentError, "#{label}: unknown keyword: #{unknown.map(&:inspect).join(", ")}"
      end

      def check_integer!(label, key, value, range)
        unless value.is_a?(Integer)
          raise ArgumentError, "#{label}: #{key} must be an Integer, got #{value.inspect}"
        end
        return if range.cover?(value)

        raise ArgumentError, "#{label}: #{key} must be in #{range.first}..#{range.last}, got #{value}"
      end

      def check_values!(label, kwargs)
        kwargs.each do |key, value|
          if INTEGER_RANGES.key?(key)
            next if value.nil? && OPTIONAL.include?(key)

            check_integer!(label, key, value, INTEGER_RANGES.fetch(key))
          elsif BOOLEANS.include?(key)
            unless value == true || value == false
              raise ArgumentError, "#{label}: #{key} must be true or false, got #{value.inspect}"
            end
          elsif STRINGS.include?(key)
            unless value.is_a?(String)
              raise ArgumentError, "#{label}: #{key} must be a String, got #{value.inspect}"
            end
          elsif key == :bytes || key == :write_bytes
            check_bytes!(label, key, value)
          end
        end
      end

      def check_bytes!(label, key, value)
        case value
        when String then nil
        when Array then value.each { |byte| check_integer!(label, key, byte, 0..0xFF) }
        else check_integer!(label, key, value, 0..0xFF)
        end
      end

      # Host-side waiting time: nil means "use the default".
      def check_host_timeout!(label, key, value)
        return if value.nil? || (value.is_a?(Numeric) && value.real? && value.positive? && value.to_f.finite?)

        raise ArgumentError, "#{label}: #{key} must be a positive number of milliseconds, got #{value.inspect}"
      end
    end
  end
end
