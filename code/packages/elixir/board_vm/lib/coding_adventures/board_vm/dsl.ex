defmodule CodingAdventures.BoardVm.Dsl do
  @moduledoc """
  Write Board VM programs in Elixir syntax; get BVM1 bytes at compile time.

      defmodule Blink do
        use CodingAdventures.BoardVm.Dsl, target: :esp32

        program :blink do
          led = gpio_open(2, :output)
          loop 10 do
            gpio_write(led, true)
            sleep_ms(250)
            gpio_write(led, false)
            sleep_ms(250)
          end
          gpio_close(led)
        end
      end

      Blink.blink()        #=> <<"BVM1", 1, 0, 2, 0, ...>>
      Blink.__programs__() #=> [:blink]

  `program` is a macro. The block you write is handed to it as a syntax tree
  and *lowered* to bytecode by `Dsl.Lowering` while your module compiles; it
  is never run as Elixir. So the board's rules apply, not Elixir's: there are
  eight local variables, integers are `u8`/`u16`/`u32`, and only capabilities
  the target advertises exist. Breaking a rule is a `CompileError` at the
  offending line:

      program do
        gpio_wirte(led, true)
      end
      # ** (CompileError) blink.ex:4: Board VM: unknown Board VM operation
      #    gpio_wirte/2; did you mean gpio_write/2?

  ## Forms

  `program name, opts do ... end` defines `name/0`; `program do ... end`
  defines `program/0`. Options: `max_stack:` (declare a larger stack than
  the computed need), `forever: true` (set the may-run-forever flag),
  `target:` (override the module's target for this program).

  See `CodingAdventures.BoardVm.Dsl.Lowering` for the language: assignment,
  `loop`, `while`, `if`/`else`, `return`, `halt()`, arithmetic and bitwise
  operators (`&&&`, `|||`, `<<<`, `>>>`, and `bxor/2` with the other
  `Bitwise` function names — `^^^` is deprecated in Elixir), comparisons, `not`/`and`/`or`, width wrappers `u8/1`, `u16/1`,
  `u32/1`, `i16/1`, `to_u32/1`, `@attribute` constants, and one function per
  capability (`gpio_open/2`, `gpio_write/2`, `gpio_read/1`, `gpio_close/1`,
  `sleep_ms/1`, `now_ms/0`, `pwm_write/2`, `adc_read/1`, ...).

  ## At run time

  `compile_ast/3` lowers a quoted block at run time — useful when a program
  is generated from data, like BVM20's iteration-latency edits:

      ast = quote do: (led = gpio_open(2, :output); gpio_close(led))
      CodingAdventures.BoardVm.Dsl.compile_ast(ast, :esp32)
  """

  alias CodingAdventures.BoardVm.Dsl.Lowering

  defmacro __using__(opts) do
    target = Keyword.get(opts, :target, :any)

    quote do
      import CodingAdventures.BoardVm.Dsl, only: [program: 1, program: 2, program: 3]
      Module.register_attribute(__MODULE__, :board_vm_programs, accumulate: true)
      @board_vm_target unquote(target)
      @before_compile CodingAdventures.BoardVm.Dsl
    end
  end

  defmacro __before_compile__(env) do
    programs = env.module |> Module.get_attribute(:board_vm_programs) |> Enum.reverse()

    quote do
      @doc "The programs this module defines, in source order."
      def __programs__, do: unquote(programs)
    end
  end

  @doc "Define `program/0`."
  defmacro program(do: body), do: define(:program, [], body, __CALLER__)

  @doc "Define `name/0`."
  defmacro program(name, do: body), do: define(name, [], body, __CALLER__)

  @doc "Define `name/0` with options."
  defmacro program(name, opts, do: body), do: define(name, opts, body, __CALLER__)

  # The block is lowered when the module *body runs*, not when the macro
  # expands: module attributes such as `@led 2` only have values at that
  # point. The macro therefore emits a call to `Lowering.compile!/6` and an
  # unquote fragment that defines `name/0` returning the resulting binary.
  defp define(name, opts, body, caller) do
    unless is_atom(name) do
      raise CompileError,
        file: caller.file,
        line: caller.line,
        description: "Board VM: a program name must be an atom, got #{Macro.to_string(name)}"
    end

    quote bind_quoted: [
            name: name,
            opts: opts,
            body: Macro.escape(body),
            line: caller.line,
            file: caller.file
          ] do
      board_vm_binary =
        CodingAdventures.BoardVm.Dsl.Lowering.compile!(
          body,
          Keyword.get(opts, :target, @board_vm_target),
          opts,
          &CodingAdventures.BoardVm.Dsl.attribute!(__MODULE__, &1, file, line),
          file,
          line
        )

      @board_vm_programs name
      @doc "Board VM program `#{name}`: a BVM1 module built at compile time."
      def unquote(name)(), do: unquote(board_vm_binary)
    end
  end

  @doc false
  def attribute!(module, name, file, line) do
    case Module.get_attribute(module, name) do
      nil ->
        raise CompileError, file: file, line: line, description: "Board VM: @#{name} is not set"

      value ->
        value
    end
  end

  @doc """
  Lower a quoted program body at run time. Returns the module binary or
  raises `CompileError`. `@attr` references are looked up in `attrs`.
  """
  @spec compile_ast(Macro.t(), atom() | keyword(), keyword()) :: binary()
  def compile_ast(body, target, opts \\ []) do
    {attrs, opts} = Keyword.pop(opts, :attrs, %{})

    attr = fn name ->
      Map.get_lazy(attrs, name, fn -> raise ArgumentError, "@#{name} is not set" end)
    end

    Lowering.compile!(body, target, opts, attr, "nofile", 0)
  end
end
