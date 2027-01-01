defmodule CodingAdventures.BoardVm.DslTest do
  # The DSL from above: what programs mean (lowered, then run on the
  # simulated board) and what programs are refused at compile time. Every
  # refusal is a CompileError that names the file and line and says what to
  # do instead; none of them is a crash on the board.
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm
  alias CodingAdventures.BoardVm.{Asm, Dsl}

  defp run(ast, target \\ :esp32, opts \\ []) do
    ast |> Dsl.compile_ast(target, opts) |> BoardVm.simulate()
  end

  defp returns(ast, target \\ :esp32), do: run(ast, target).returns

  defp refuse(ast, pattern, target \\ :esp32, opts \\ []) do
    error = assert_raise CompileError, fn -> Dsl.compile_ast(ast, target, opts) end
    assert error.description =~ pattern
    assert String.starts_with?(error.description, "Board VM: ")
  end

  describe "meaning" do
    test "arithmetic wraps at 32 bits" do
      assert returns(quote(do: return(u32(0xFFFF_FFFF) + 2))) == [u32: 1]
      assert returns(quote(do: return(3 - 5))) == [u32: 0xFFFF_FFFE]
      assert returns(quote(do: return(6 * 7))) == [u32: 42]
    end

    test "bitwise operators and their function names" do
      assert returns(quote(do: return(0b1100 &&& 0b1010))) == [u32: 0b1000]
      assert returns(quote(do: return(0b1100 ||| 0b1010))) == [u32: 0b1110]
      assert returns(quote(do: return(bxor(0b1100, 0b1010)))) == [u32: 0b0110]

      assert returns(quote(do: return(band(6, 3) + bor(4, 1) + bsl(1, 4) + bsr(32, 1)))) ==
               [u32: 2 + 5 + 16 + 16]

      assert returns(quote(do: return((1 <<< 31) >>> 30))) == [u32: 2]
    end

    test "comparisons and boolean logic" do
      assert returns(quote(do: return(2 == 2))) == [bool: true]
      assert returns(quote(do: return(2 < 3))) == [bool: true]
      assert returns(quote(do: return(2 > 3))) == [bool: false]
      assert returns(quote(do: return(3 >= 3))) == [bool: true]
      assert returns(quote(do: return(4 <= 3))) == [bool: false]
      assert returns(quote(do: return(5 != 0))) == [bool: true]
      assert returns(quote(do: return(5 != 5))) == [bool: false]
      assert returns(quote(do: return(not (1 == 2)))) == [bool: true]
      assert returns(quote(do: return(1 == 1 and 2 == 3))) == [bool: false]
      assert returns(quote(do: return(1 == 2 or 2 == 2))) == [bool: true]
    end

    test "literal widths and wrappers" do
      assert returns(quote(do: return(200))) == [u8: 200]
      assert returns(quote(do: return(300))) == [u16: 300]
      assert returns(quote(do: return(70_000))) == [u32: 70_000]
      assert returns(quote(do: return(u16(1)))) == [u16: 1]
      assert returns(quote(do: return(u8(1)))) == [u8: 1]
      assert returns(quote(do: return(i16(-5)))) == [i16: -5]
      assert returns(quote(do: return(to_u32(true)))) == [u32: 1]
      assert returns(quote(do: return(true))) == [bool: true]
    end

    test "if/else picks a branch" do
      ast =
        quote do
          x = 7

          if x > 5 do
            y = 1
          else
            y = 2
          end

          return y
        end

      assert returns(ast) == [u8: 1]
    end

    test "if without else, and while" do
      ast =
        quote do
          n = u32(0)

          while n < 10 do
            n = n + 3
          end

          if n == 12 do
            n = n + 100
          end

          return n
        end

      assert returns(ast) == [u32: 112]
    end

    test "loop with a counter runs count times, counting down" do
      ast =
        quote do
          sum = u32(0)

          loop k = 4 do
            sum = sum + k
          end

          return sum
        end

      assert returns(ast) == [u32: 4 + 3 + 2 + 1]
    end

    test "halt(), nop() and an implicit halt" do
      assert run(quote(do: halt())).status == :halted
      assert run(quote(do: nop())).status == :halted

      assert run(
               quote(
                 do:
                   (
                     x = 1
                     x
                   )
               )
             ).returns == []
    end

    test "constant byte literals go to the const pool" do
      bytes = Dsl.compile_ast(quote(do: storage_write(1, 0, <<1, 2, "ab">>)), :any)
      assert {:ok, %{const_pool: <<1, 2, "ab">>, code: ops}} = Asm.disassemble(bytes)
      assert {:push_bytes, 0, 4} in ops
      assert {:call_u8, 0x38} in ops
    end

    test "@attributes come from attrs: at run time" do
      ast = quote do: return(@n + 1)

      assert Dsl.compile_ast(ast, :esp32, attrs: %{n: 41})
             |> BoardVm.simulate()
             |> Map.get(:returns) ==
               [u32: 42]

      assert_raise ArgumentError, ~r/@n is not set/, fn -> Dsl.compile_ast(ast, :esp32) end
    end

    test "forever: sets the may-run-forever flag; max_stack: raises the declared need" do
      bytes = Dsl.compile_ast(quote(do: halt()), :esp32, forever: true, max_stack: 9)
      assert {:ok, %{flags: 1, max_stack: 9}} = Asm.disassemble(bytes)
    end

    test "targets given as keyword lists" do
      target = [capabilities: [:gpio_digital], max_stack: 4]
      assert is_binary(Dsl.compile_ast(quote(do: gpio_close(gpio_open(1, :output))), target))
      refuse(quote(do: sleep_ms(1)), ~r/does not advertise capability time.sleep_ms/, target)
    end
  end

  describe "more meaning" do
    test "false, boolean and binary attributes, and u32 capability arguments" do
      assert returns(quote(do: return(false))) == [bool: false]

      assert Dsl.compile_ast(quote(do: return(@flag)), :esp32, attrs: %{flag: true})
             |> BoardVm.simulate()
             |> Map.get(:returns) == [bool: true]

      bytes = Dsl.compile_ast(quote(do: storage_write(1, 0, @blob)), :any, attrs: %{blob: "hi"})
      assert {:ok, %{const_pool: "hi"}} = Asm.disassemble(bytes)

      bytes = Dsl.compile_ast(quote(do: rtc_set(5)), :any)
      assert {:ok, %{code: [{:push_u32, 5} | _]}} = Asm.disassemble(bytes)
    end

    test "the nameless program form" do
      [{mod, _}] =
        Code.compile_string("""
        defmodule DslFixture.Nameless do
          use CodingAdventures.BoardVm.Dsl, target: :esp32
          program do
            return 3
          end
        end
        """)

      assert BoardVm.simulate(mod.program()).returns == [u8: 3]
    end
  end

  describe "refusals" do
    test "a typo is an unknown operation with a suggestion" do
      refuse(
        quote(do: gpio_wirte(gpio_open(2, :output), true)),
        ~r/unknown Board VM operation gpio_wirte\/2; did you mean gpio_write\/2/
      )

      refuse(quote(do: zzz()), ~r/unknown Board VM operation zzz\/0$/)
    end

    test "a capability the target lacks" do
      refuse(quote(do: pwm_write(1, 2)), ~r/target :esp32 does not advertise capability pwm/)
    end

    test "wrong arity and wrong argument types" do
      refuse(quote(do: sleep_ms()), ~r/sleep_ms takes 1 argument\(s\), got 0/)
      refuse(quote(do: gpio_open(2, 9)), ~r/GPIO mode must be 0..3/)
      refuse(quote(do: gpio_write(1, true)), ~r/expected a handle, got the integer 1/)
      refuse(quote(do: sleep_ms(true)), ~r/expects/)
      refuse(quote(do: sleep_ms(70_000)), ~r/does not fit u16/)
    end

    test "undefined and maybe-undefined variables" do
      refuse(quote(do: return(x)), ~r/undefined variable x/)

      refuse(
        quote do
          if 1 == 1 do
            y = 1
          end

          return y
        end,
        ~r/y may be undefined here/
      )
    end

    test "mixing kinds in one variable" do
      refuse(
        quote do
          x = 1
          x = true
          return x
        end,
        ~r/x is assigned both/
      )
    end

    test "loop rules" do
      refuse(quote(do: loop(0, do: nop())), ~r/constant count of at least 1/)

      refuse(
        quote do
          loop k = 3 do
            k = 1
          end
        end,
        ~r/k is a loop counter and cannot be assigned/
      )

      refuse(
        quote do
          k = 1

          loop k = 3 do
            nop()
          end
        end,
        ~r/reuses an existing variable name/
      )

      refuse(quote(do: loop(3)), ~r/loop expects a condition or count and a do-block/)
    end

    test "the board's resource limits" do
      nine =
        for i <- 1..9 do
          {:=, [], [Macro.var(:"v#{i}", nil), i]}
        end

      refuse({:__block__, [], nine}, ~r/needs local slot 9, but a Board VM run has only 8/)

      long = for _ <- 1..140, do: quote(do: nop())

      refuse(
        quote do
          loop 2 do
            (unquote_splicing(long))
          end
        end,
        ~r/BVM1 branches reach only/
      )

      refuse(
        quote(do: return(<<0::size(33)-unit(8)>>)),
        ~r/byte literals must be constant|at most 32 bytes/,
        :any
      )

      refuse(quote(do: halt()), ~r/max_stack: 99 must be between/, :esp32, max_stack: 99)
    end

    test "what cannot be lowered at all" do
      refuse(quote(do: return(IO.puts("x"))), ~r/cannot lower|unknown Board VM operation/)
      refuse(quote(do: return(u16(:a))), ~r/u16\/1 takes a constant integer/)
      refuse(quote(do: %{a: 1} = 2), ~r/only plain variables can be assigned/)

      refuse(
        quote do
          led = gpio_open(2, :output)
          x = gpio_close(led)
        end,
        ~r/needs a value, but the expression returns nothing/
      )
    end

    test "attributes, literals and builtins out of range" do
      refuse(quote(do: return(@x)), ~r/@x is :atom; only integers, booleans and binaries/, :esp32,
        attrs: %{x: :atom}
      )

      long = :binary.copy(<<1>>, 33)

      refuse(quote(do: storage_write(1, 0, @blob)), ~r/at most 32 bytes, got 33/, :any,
        attrs: %{blob: long}
      )

      refuse(quote(do: return(u32(1, 2))), ~r/u32 takes 1 argument\(s\), got 2/)
    end

    test "a program deeper than the target's stack" do
      deep =
        Enum.reduce(1..20, quote(do: u32(1)), fn _, acc -> quote(do: u32(1) + unquote(acc)) end)

      refuse(
        quote(do: return(unquote(deep))),
        ~r/needs a stack of \d+, but target :uno_r4_wifi allows 16/,
        :uno_r4_wifi
      )
    end

    test "unknown targets" do
      assert_raise ArgumentError, ~r/unknown Board VM target :mars/, fn ->
        Dsl.compile_ast(quote(do: halt()), :mars)
      end

      assert_raise ArgumentError, ~r/unknown capability/, fn ->
        Dsl.compile_ast(quote(do: halt()), capabilities: [:warp], max_stack: 4)
      end
    end
  end

  describe "the program macro" do
    defp compile_module(source) do
      Code.compile_string(source, "dsl_fixture.ex")
    end

    test "a module of programs compiles to functions returning bytes" do
      [{mod, _}] =
        compile_module("""
        defmodule DslFixture.Ok do
          use CodingAdventures.BoardVm.Dsl, target: :uno_r4_wifi
          @pin 13

          program :blink do
            led = gpio_open(@pin, :output)
            gpio_write(led, true)
            gpio_close(led)
          end

          program :program, target: :pico do
            return 1
          end
        end
        """)

      assert mod.__programs__() |> Enum.sort() == [:blink, :program]
      assert %{status: :halted} = BoardVm.simulate(mod.blink())
      assert BoardVm.simulate(mod.program()).returns == [u8: 1]
    end

    test "a typo inside a module is a CompileError at its line" do
      error =
        assert_raise CompileError, fn ->
          compile_module("""
          defmodule DslFixture.Typo do
            use CodingAdventures.BoardVm.Dsl, target: :esp32

            program :bad do
              led = gpio_open(2, :output)
              gpio_wirte(led, true)
            end
          end
          """)
        end

      assert error.file =~ "dsl_fixture.ex"
      assert error.description =~ "did you mean gpio_write/2"
    end

    test "an unset attribute and a non-atom name" do
      assert_raise CompileError, ~r/@nope is not set/, fn ->
        compile_module("""
        defmodule DslFixture.Attr do
          use CodingAdventures.BoardVm.Dsl, target: :esp32
          program :p do
            return @nope
          end
        end
        """)
      end

      assert_raise CompileError, ~r/program name must be an atom/, fn ->
        compile_module("""
        defmodule DslFixture.Name do
          use CodingAdventures.BoardVm.Dsl, target: :esp32
          program "p" do
            halt()
          end
        end
        """)
      end
    end
  end

  describe "ordinary Elixir inside a program" do
    test "a pipe passes its left side as the first argument" do
      piped =
        quote do
          led = 2 |> gpio_open(:output)
          led |> gpio_write(true)
          led |> gpio_close()
        end

      plain =
        quote do
          led = gpio_open(2, :output)
          gpio_write(led, true)
          gpio_close(led)
        end

      assert Dsl.compile_ast(piped, :esp32) == Dsl.compile_ast(plain, :esp32)
    end

    test "for over 1..n and n..1//-1 are the VM's counted loops" do
      assert Dsl.compile_ast(quote(do: for(_ <- 1..3, do: sleep_ms(1))), :esp32) ==
               Dsl.compile_ast(quote(do: loop(3, do: sleep_ms(1))), :esp32)

      assert Dsl.compile_ast(quote(do: for(_k <- 3..1//-1, do: sleep_ms(1))), :esp32) ==
               Dsl.compile_ast(quote(do: loop(3, do: sleep_ms(1))), :esp32)

      counted =
        quote do
          total = 0

          for k <- 4..1//-1 do
            total = total + k
          end

          return total
        end

      assert returns(counted) == [u32: 10]
    end

    test "any other for is refused with the forms that work" do
      for ast <- [
            quote(do: for(k <- 1..3, do: sleep_ms(k))),
            quote(do: for(_ <- 0..3, do: sleep_ms(1))),
            quote(do: for(k <- [1, 2], do: sleep_ms(k))),
            quote(do: for(x <- 1..3, y <- 1..3, do: sleep_ms(1)))
          ] do
        refuse(ast, ~r/for _ <- 1\.\.n do.*counts down/)
      end
    end

    test "simulate names what the program did" do
      run =
        BoardVm.simulate(
          Dsl.compile_ast(
            quote do
              led = gpio_open(2, :output)
              input = gpio_open(4, :input_pullup)
              gpio_write(led, gpio_read(input))
              sleep_ms(5)
              gpio_close(led)
            end,
            :esp32
          )
        )

      assert run.events == [
               {:gpio_open, 2, :output},
               {:gpio_open, 4, :input_pullup},
               {:gpio_read, 4, true},
               {:gpio_write, 2, true},
               {:sleep_ms, 5},
               {:gpio_close, 2},
               # The run ended with pin 4 open: the board releases it (BVM22).
               {:gpio_close, 4}
             ]

      assert_raise ArgumentError, ~r/not a BVM1 module the board would load/, fn ->
        BoardVm.simulate("nope")
      end

      assert_raise ArgumentError, ~r/expected a binary/, fn -> BoardVm.simulate(:nope) end
    end
  end
end
