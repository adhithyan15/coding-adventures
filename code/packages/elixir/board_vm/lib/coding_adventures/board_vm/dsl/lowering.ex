defmodule CodingAdventures.BoardVm.Dsl.Lowering do
  @moduledoc """
  Turns a `program do ... end` block (Elixir syntax, never evaluated as
  Elixir) into a validated BVM1 module.

  The DSL borrows Elixir's *parser* and nothing else. `state = state * 3`
  arrives here as the tuple tree

      {:=, meta, [{:state, _, nil}, {:*, _, [{:state, _, nil}, 3]}]}

  and this module walks that tree, emitting stack-machine instructions in
  post-order (operands first, then the operator):

      LOCAL_GET 2     # state
      PUSH_U8 3       # 3
      MUL_U32         # *
      LOCAL_SET 2     # state =

  ## Why lowering happens at compile time

  Every check below runs while the user's module compiles, so a typo, a
  missing capability or a type error is a `CompileError` pointing at the
  offending line — the program never reaches a board. The module binary is
  computed once and embedded as a literal.

  ## Types

  Board VM's runtime is typed (`TypeMismatch` faults), so the DSL types
  every expression statically:

  * integer literals become the narrowest of `u8`/`u16`/`u32` — unless the
    capability argument they feed has a fixed width (`sleep_ms` takes a
    `u16`, so `sleep_ms(100)` is `PUSH_U16 100`, exactly as the Rust SDKs
    write it);
  * arithmetic accepts `u8`/`u16`/`u32` and yields `u32`; comparisons yield
    `bool`;
  * a variable's type is the *join* of every value assigned to it anywhere
    in the program (`u8 ⊔ u16 = u16`, any width ⊔ `u32` = `u32`; mixing
    kinds is an error). Because a loop can assign a variable *after* a read
    of it, this is computed as a fixpoint: lower the program, collect the
    assigned types, lower again with them, until nothing changes. Only the
    final pass reports type errors.

  A loop counter, for example, starts as the literal's type and becomes
  `u32` after its first decrement — so passing it to `sleep_ms/1` is
  refused, because on the second iteration the board would fault.
  """

  alias CodingAdventures.BoardVm.{Asm, Capability, Target}

  # BVM1 module flag bit 0, `FLAG_PROGRAM_MAY_RUN_FOREVER` in board-vm-ir.
  @flag_may_run_forever 0x01

  # board-vm-ir's MAX_BYTE_BUFFER_LEN. Rust's validator enforces it; the
  # DSL checks it first only to point at the offending literal.
  @max_byte_literal 32

  @max_locals 8

  @binary_ops %{
    +: :add_u32,
    -: :sub_u32,
    *: :mul_u32,
    &&&: :and_u32,
    |||: :or_u32,
    "^^^": :xor_u32,
    <<<: :shl_u32,
    >>>: :shr_u32
  }

  # The Bitwise function names, for code that avoids the deprecated ^^^.
  @bitwise_functions %{band: :and_u32, bor: :or_u32, bxor: :xor_u32, bsl: :shl_u32, bsr: :shr_u32}

  @modes %{input: 0, output: 1, input_pullup: 2, input_pulldown: 3}

  @int_types [:u8, :u16, :u32]

  # The DSL's own forms, for arity checks and "did you mean" suggestions.
  @builtins %{
    u8: 1,
    u16: 1,
    u32: 1,
    i16: 1,
    to_u32: 1,
    band: 2,
    bor: 2,
    bxor: 2,
    bsl: 2,
    bsr: 2,
    halt: 0,
    nop: 0,
    return: 1,
    loop: 2,
    while: 2,
    if: 2
  }

  @capabilities Capability.all()
                |> Enum.filter(& &1.args)
                |> Map.new(fn entry -> {Capability.dsl_name(entry), entry} end)

  @doc "The DSL operation names and arities, builtins and capabilities."
  def operations do
    caps = Map.new(@capabilities, fn {name, e} -> {name, length(e.args)} end)
    Map.merge(@builtins, caps)
  end

  defstruct target: nil,
            attr: nil,
            file: "nofile",
            line: 0,
            strict: false,
            types: %{},
            assigned: %{},
            slots: %{},
            next_slot: 0,
            defined: MapSet.new(),
            readonly: MapSet.new(),
            labels: 0,
            pool: <<>>

  @doc """
  Lower a program body to a module binary, raising `CompileError` on any
  problem.

  * `target` — a `Target` profile or keyword list;
  * `opts` — `:max_stack` (raise the declared stack need), `:forever`
    (set the may-run-forever flag);
  * `attr` — `fn name -> value` for `@name` references;
  * `file`, `line` — where errors point.
  """
  @spec compile!(Macro.t(), term(), keyword(), (atom() -> term()), String.t(), non_neg_integer()) ::
          binary()
  def compile!(body, target, opts, attr, file, line) do
    body = desugar(body)
    target = Target.resolve(target)
    base = %__MODULE__{target: target, attr: attr, file: file, line: line}
    types = fixpoint(body, base, %{}, 0)
    {items, ctx} = lower_body(body, %{base | types: types, strict: true})
    items = if terminated?(body), do: items, else: items ++ [:halt]

    need = max(max_depth(items), 1)
    max_stack = declared_stack!(ctx, opts, need)
    flags = if Keyword.get(opts, :forever, false), do: @flag_may_run_forever, else: 0

    # Rust lays the code out, writes the module and validates it against
    # the target, at compile time: the program a board receives is the
    # one the compiler checked.
    case Asm.assemble(items,
           max_stack: max_stack,
           flags: flags,
           const_pool: ctx.pool,
           capabilities: target.capabilities,
           board_max_stack: target.max_stack
         ) do
      {:ok, module} ->
        module

      {:error, {:branch_out_of_range, _ip, distance}} ->
        too_long!(ctx, distance)

      {:error, reason} ->
        fail!(ctx, line, "the lowered program fails validation: #{inspect(reason)}")
    end
  end

  defp fixpoint(body, base, types, round) when round < 16 do
    {_items, ctx} = lower_body(body, %{base | types: types})
    if ctx.assigned == types, do: types, else: fixpoint(body, base, ctx.assigned, round + 1)
  end

  # Types only widen (u8 < u16 < u32), so a real program settles in a few
  # rounds. This clause keeps a pathological generated AST from escaping as
  # a FunctionClauseError: it fails like every other refusal.
  defp fixpoint(_body, base, _types, _round),
    do: fail!(base, [], "variable types did not settle after 16 passes")

  defp too_long!(ctx, distance) do
    fail!(
      ctx,
      ctx.line,
      "a loop or branch spans #{abs(distance)} bytes, but BVM1 branches reach only " <>
        "-128..127 bytes; split the block into smaller loops"
    )
  end

  defp declared_stack!(ctx, opts, need) do
    case Keyword.get(opts, :max_stack) do
      nil when need > ctx.target.max_stack ->
        fail!(
          ctx,
          ctx.line,
          "the program needs a stack of #{need}, but target #{inspect(ctx.target.name)} allows #{ctx.target.max_stack}"
        )

      nil ->
        need

      n when is_integer(n) and n >= need and n <= ctx.target.max_stack ->
        n

      n ->
        fail!(
          ctx,
          ctx.line,
          "max_stack: #{inspect(n)} must be between the computed need (#{need}) and the target limit (#{ctx.target.max_stack})"
        )
    end
  end

  # The validator's linear stack walk, over assembler items, with each
  # item's effect from the Rust IR. It picks the stack size to declare;
  # Rust's validator then proves it.
  defp max_depth(items) do
    {_depth, max} =
      Enum.reduce(items, {0, 0}, fn item, {depth, max} ->
        {pops, pushes} = item_effect(item)
        depth = depth - pops + pushes
        {depth, max(max, depth)}
      end)

    max
  end

  defp item_effect({kind, _}) when kind in [:label, :jump, :jump_if_false, :jump_if_true],
    do: Asm.stack_effect({kind, 0})

  defp item_effect(op), do: Asm.stack_effect(op)

  defp terminated?(body) do
    case statements(body) |> List.last() do
      {:return, _, [_]} -> true
      {:halt, _, []} -> true
      _ -> false
    end
  end

  # ---------------------------------------------------------------------------
  # Statements
  # ---------------------------------------------------------------------------

  defp statements({:__block__, _, stmts}), do: stmts
  defp statements(nil), do: []
  defp statements(stmt), do: [stmt]

  defp lower_body(body, ctx) do
    Enum.reduce(statements(body), {[], ctx}, fn stmt, {acc, ctx} ->
      {items, ctx} = statement(stmt, ctx)
      {acc ++ items, ctx}
    end)
  end

  # x = expr
  defp statement({:=, meta, [lhs, rhs]}, ctx) do
    name = variable_name!(lhs, meta, ctx)

    if MapSet.member?(ctx.readonly, name),
      do: fail!(ctx, meta, "#{name} is a loop counter and cannot be assigned")

    {items, type, ctx} = expr(rhs, nil, ctx)
    no_value!(ctx, meta, type, "the value assigned to #{name}")
    {slot, ctx} = slot!(ctx, name, meta)
    ctx = assign(ctx, name, type, meta)
    {items ++ [{:local_set, slot}], %{ctx | defined: MapSet.put(ctx.defined, name)}}
  end

  defp statement({:return, meta, [value]}, ctx) do
    {items, type, ctx} = expr(value, nil, ctx)
    no_value!(ctx, meta, type, "return")
    {items ++ [:return_top], ctx}
  end

  defp statement({:halt, _meta, []}, ctx), do: {[:halt], ctx}
  defp statement({:nop, _meta, []}, ctx), do: {[:nop], ctx}

  defp statement({:if, meta, [cond_ast, clauses]}, ctx) when is_list(clauses) do
    {cond_items, ctx} = condition(cond_ast, meta, ctx)
    {else_label, ctx} = label(ctx)
    {end_label, ctx} = label(ctx)
    before = ctx.defined
    {then_items, then_ctx} = lower_body(Keyword.get(clauses, :do), ctx)

    case Keyword.fetch(clauses, :else) do
      :error ->
        ctx = %{then_ctx | defined: before}
        {cond_items ++ [{:jump_if_false, end_label}] ++ then_items ++ [{:label, end_label}], ctx}

      {:ok, else_body} ->
        {else_items, else_ctx} = lower_body(else_body, %{then_ctx | defined: before})
        both = MapSet.intersection(then_ctx.defined, else_ctx.defined)

        items =
          cond_items ++
            [{:jump_if_false, else_label}] ++
            then_items ++
            [{:jump, end_label}, {:label, else_label}] ++ else_items ++ [{:label, end_label}]

        {items, %{else_ctx | defined: both}}
    end
  end

  defp statement({:while, meta, [cond_ast, [do: body]]}, ctx) do
    {top, ctx} = label(ctx)
    {done, ctx} = label(ctx)
    before = ctx.defined
    {cond_items, ctx} = condition(cond_ast, meta, ctx)
    {body_items, ctx} = lower_body(body, ctx)

    items =
      [{:label, top}] ++
        cond_items ++ [{:jump_if_false, done}] ++ body_items ++ [{:jump, top}, {:label, done}]

    # The body may run zero times: nothing it defines is certain afterwards.
    {items, %{ctx | defined: before}}
  end

  # loop n do ... end, or loop x = n do ... end: a counted do-while.
  defp statement({:loop, meta, [count_ast, [do: body]]}, ctx) do
    {counter_name, count_ast} =
      case count_ast do
        {:=, m, [lhs, count]} -> {variable_name!(lhs, m, ctx), count}
        count -> {nil, count}
      end

    {count_items, count_type} = loop_count!(count_ast, meta, ctx)
    {slot, ctx} = counter_slot!(ctx, counter_name, meta)
    ctx = if counter_name, do: assign(ctx, counter_name, count_type, meta), else: ctx
    # After the first decrement the counter holds a u32.
    ctx = if counter_name, do: assign(ctx, counter_name, :u32, meta), else: ctx
    {top, ctx} = label(ctx)
    outer_readonly = ctx.readonly

    ctx =
      if counter_name,
        do: %{
          ctx
          | defined: MapSet.put(ctx.defined, counter_name),
            readonly: MapSet.put(ctx.readonly, counter_name)
        },
        else: ctx

    {body_items, ctx} = lower_body(body, ctx)

    count_down = [
      {:local_get, slot},
      {:push_u8, 1},
      :sub_u32,
      {:local_set, slot},
      {:local_get, slot},
      :nez_u32,
      {:jump_if_true, top}
    ]

    items = count_items ++ [{:local_set, slot}, {:label, top}] ++ body_items ++ count_down
    defined = if counter_name, do: MapSet.delete(ctx.defined, counter_name), else: ctx.defined
    {items, %{ctx | defined: defined, readonly: outer_readonly}}
  end

  defp statement({:for, meta, _}, ctx) do
    fail!(
      ctx,
      meta,
      "for in a Board VM program is a counted loop: write `for _ <- 1..n do` " <>
        "or `for k <- n..1//-1 do` (the VM's loop counts down to 1, and n must be a constant)"
    )
  end

  defp statement({form, meta, args}, ctx) when form in [:loop, :while, :if] do
    fail!(
      ctx,
      meta,
      "#{form} expects a condition or count and a do-block, got #{length(List.wrap(args))} argument(s)"
    )
  end

  # Any other statement is an expression whose value, if any, is dropped.
  defp statement(ast, ctx) do
    {items, type, ctx} = expr(ast, nil, ctx)
    {if(type == :unit, do: items, else: items ++ [:drop]), ctx}
  end

  defp condition(ast, meta, ctx) do
    {items, type, ctx} = expr(ast, :bool, ctx)
    expect!(ctx, meta, type, :bool, "a condition")
    {items, ctx}
  end

  defp loop_count!(ast, meta, ctx) do
    case constant(ast, ctx) do
      {:ok, n, width} when is_integer(n) and n >= 1 ->
        width = width || narrowest(n)
        {[push(width, n, meta, ctx)], width}

      _ ->
        fail!(
          ctx,
          meta,
          "loop needs a constant count of at least 1 (it is a do-while: the body always runs once)"
        )
    end
  end

  # A compile-time integer: a literal, @attr, or u8/u16/u32(...) of one.
  defp constant(n, _ctx) when is_integer(n), do: {:ok, n, nil}
  defp constant({:@, _, [{name, _, _}]}, ctx), do: {:ok, ctx.attr.(name), nil}

  defp constant({width, _, [inner]}, ctx) when width in @int_types do
    case constant(inner, ctx) do
      {:ok, n, _} -> {:ok, n, width}
      other -> other
    end
  end

  defp constant(_ast, _ctx), do: :error

  defp counter_slot!(ctx, nil, meta), do: alloc!(ctx, meta)

  defp counter_slot!(ctx, name, meta) do
    if Map.has_key?(ctx.slots, name),
      do: fail!(ctx, meta, "loop counter #{name} reuses an existing variable name"),
      else: slot!(ctx, name, meta)
  end

  # ---------------------------------------------------------------------------
  # Expressions: return {items, type, ctx}. `kind` is the capability argument
  # kind the value feeds (nil when there is none); it only changes how a
  # literal is pushed.
  # ---------------------------------------------------------------------------

  defp expr(true, _kind, ctx), do: {[:push_true], :bool, ctx}
  defp expr(false, _kind, ctx), do: {[:push_false], :bool, ctx}

  defp expr(n, kind, ctx) when is_integer(n), do: literal(n, kind, [], ctx)

  defp expr(bin, _kind, ctx) when is_binary(bin) do
    if byte_size(bin) > @max_byte_literal,
      do: fail!(ctx, [], "a byte literal holds at most 32 bytes, got #{byte_size(bin)}")

    offset = byte_size(ctx.pool)
    {[{:push_bytes, offset, byte_size(bin)}], :bytes, %{ctx | pool: ctx.pool <> bin}}
  end

  defp expr({:<<>>, meta, _} = ast, kind, ctx) do
    case attempt_binary(ast) do
      {:ok, bin} -> expr(bin, kind, ctx)
      :error -> fail!(ctx, meta, "byte literals must be constant, like <<1, 2, 3>>")
    end
  end

  defp expr({:@, meta, [{name, _, _}]}, kind, ctx) do
    case ctx.attr.(name) do
      n when is_integer(n) ->
        literal(n, kind, meta, ctx)

      b when is_boolean(b) ->
        expr(b, kind, ctx)

      bin when is_binary(bin) ->
        expr(bin, kind, ctx)

      other ->
        fail!(
          ctx,
          meta,
          "@#{name} is #{inspect(other)}; only integers, booleans and binaries can be used"
        )
    end
  end

  defp expr(mode, :mode, ctx) when is_atom(mode) and is_map_key(@modes, mode),
    do: {[{:push_u8, Map.fetch!(@modes, mode)}], :u8, ctx}

  defp expr({width, meta, [inner]}, _kind, ctx) when width in [:u8, :u16, :u32, :i16] do
    case constant(inner, ctx) do
      {:ok, n, _} when is_integer(n) -> {[push(width, n, meta, ctx)], width, ctx}
      _ -> negative(inner, width, meta, ctx)
    end
  end

  defp expr({:to_u32, meta, [inner]}, _kind, ctx) do
    {items, type, ctx} = expr(inner, :bool, ctx)
    expect!(ctx, meta, type, :bool, "to_u32/1")
    {items ++ [:bool_to_u32], :u32, ctx}
  end

  defp expr({:not, meta, [inner]}, _kind, ctx) do
    {items, ctx} = condition(inner, meta, ctx)
    {items ++ not_items(), :bool, ctx}
  end

  defp expr({op, meta, [a, b]}, _kind, ctx) when op in [:and, :or] do
    {ia, ctx} = condition(a, meta, ctx)
    {ib, ctx} = condition(b, meta, ctx)
    combine = if op == :and, do: :and_u32, else: :or_u32
    {ia ++ [:bool_to_u32] ++ ib ++ [:bool_to_u32, combine, :nez_u32], :bool, ctx}
  end

  defp expr({op, meta, [a, b]}, _kind, ctx) when is_map_key(@binary_ops, op) do
    {items, ctx} = operands(a, b, meta, ctx, to_string(op))
    {items ++ [Map.fetch!(@binary_ops, op)], :u32, ctx}
  end

  defp expr({fun, meta, [a, b]}, _kind, ctx) when is_map_key(@bitwise_functions, fun) do
    {items, ctx} = operands(a, b, meta, ctx, "#{fun}/2")
    {items ++ [Map.fetch!(@bitwise_functions, fun)], :u32, ctx}
  end

  defp expr({:==, meta, [a, b]}, _kind, ctx) do
    {items, ctx} = operands(a, b, meta, ctx, "==")
    {items ++ [:eq_u32], :bool, ctx}
  end

  defp expr({:<, meta, [a, b]}, _kind, ctx) do
    {items, ctx} = operands(a, b, meta, ctx, "<")
    {items ++ [:lt_u32], :bool, ctx}
  end

  # a > b is b < a; SWAP keeps left-to-right evaluation of a and b.
  defp expr({:>, meta, [a, b]}, _kind, ctx) do
    {items, ctx} = operands(a, b, meta, ctx, ">")
    {items ++ [:swap, :lt_u32], :bool, ctx}
  end

  defp expr({:>=, meta, [a, b]}, _kind, ctx) do
    {items, ctx} = operands(a, b, meta, ctx, ">=")
    {items ++ [:lt_u32] ++ not_items(), :bool, ctx}
  end

  defp expr({:<=, meta, [a, b]}, _kind, ctx) do
    {items, ctx} = operands(a, b, meta, ctx, "<=")
    {items ++ [:swap, :lt_u32] ++ not_items(), :bool, ctx}
  end

  # a != 0 is the dedicated NEZ_U32; a != b is (a - b) != 0 (wrapping).
  defp expr({:!=, meta, [a, 0]}, _kind, ctx) do
    {items, type, ctx} = expr(a, nil, ctx)
    expect!(ctx, meta, type, :int, "!=")
    {items ++ [:nez_u32], :bool, ctx}
  end

  defp expr({:!=, meta, [a, b]}, _kind, ctx) do
    {items, ctx} = operands(a, b, meta, ctx, "!=")
    {items ++ [:sub_u32, :nez_u32], :bool, ctx}
  end

  defp expr({name, meta, context} = ast, _kind, ctx) when is_atom(name) and is_atom(context) do
    var = variable_name!(ast, meta, ctx)

    unless MapSet.member?(ctx.defined, var) do
      if Map.has_key?(ctx.slots, var),
        do: fail!(ctx, meta, "#{var} may be undefined here (it is only assigned on some paths)"),
        else: fail!(ctx, meta, "undefined variable #{var}")
    end

    {[{:local_get, Map.fetch!(ctx.slots, var)}], Map.get(ctx.types, var, :unknown), ctx}
  end

  defp expr({name, meta, args}, _kind, ctx) when is_atom(name) and is_list(args) do
    case Map.fetch(@capabilities, name) do
      {:ok, entry} -> capability_call(entry, name, meta, args, ctx)
      :error -> unknown!(ctx, name, meta, args)
    end
  end

  defp expr(other, _kind, ctx),
    do: fail!(ctx, [], "cannot lower #{Macro.to_string(other)} to Board VM bytecode")

  defp not_items, do: [:bool_to_u32, {:push_u8, 0}, :eq_u32]

  defp operands(a, b, meta, ctx, op) do
    {ia, ta, ctx} = expr(a, nil, ctx)
    expect!(ctx, meta, ta, :int, op)
    {ib, tb, ctx} = expr(b, nil, ctx)
    expect!(ctx, meta, tb, :int, op)
    {ia ++ ib, ctx}
  end

  defp negative({:-, _, [n]}, :i16, meta, ctx) when is_integer(n),
    do: {[push(:i16, -n, meta, ctx)], :i16, ctx}

  defp negative(_inner, width, meta, ctx),
    do: fail!(ctx, meta, "#{width}/1 takes a constant integer")

  defp capability_call(entry, name, meta, args, ctx) do
    if length(args) != length(entry.args),
      do: fail!(ctx, meta, "#{name} takes #{length(entry.args)} argument(s), got #{length(args)}")

    unless MapSet.member?(ctx.target.capabilities, entry.id) do
      fail!(
        ctx,
        meta,
        "target #{inspect(ctx.target.name)} does not advertise capability #{entry.name} " <>
          "(0x#{Integer.to_string(entry.id, 16)}), so #{name}/#{length(args)} cannot be used"
      )
    end

    {items, ctx} =
      args
      |> Enum.zip(entry.args)
      |> Enum.with_index(1)
      |> Enum.reduce({[], ctx}, fn {{arg, kind}, i}, {acc, ctx} ->
        {items, type, ctx} = expr(arg, kind, ctx)
        expect!(ctx, meta, type, kind, "argument #{i} of #{name}")
        {acc ++ items, ctx}
      end)

    call = if entry.id < 256, do: {:call_u8, entry.id}, else: {:call_u16, entry.id}
    {items ++ [call], entry.returns, ctx}
  end

  # Two pieces of ordinary Elixir are rewritten into the DSL's own forms
  # before lowering, so every clause below sees only those forms:
  #
  #   led |> gpio_write(true)        gpio_write(led, true)
  #   for _ <- 1..n do ... end       loop n do ... end
  #   for k <- n..1//-1 do ... end   loop k = n do ... end
  #
  # The pipe means what it means in Elixir: the left side becomes the first
  # argument. The `for` forms are the two counted loops the VM runs cheaply,
  # a do-while whose counter counts down to 1. That is why an index must
  # count *down*, written `n..1//-1`. Any other `for` is left alone and
  # refused by `statement/2` with that explanation.
  defp desugar(ast) do
    Macro.prewalk(ast, fn
      {:|>, _meta, [left, {fun, call_meta, args}]} when is_atom(fun) and is_list(args) ->
        {fun, call_meta, [left | args]}

      {:for, meta, [{:<-, _, [var, {:.., _, [1, count]}]}, [do: body]]} = form ->
        if ignored_var?(var), do: {:loop, meta, [count, [do: body]]}, else: form

      # In quoted code `n..1//-1` keeps the minus as a call: `{:-, _, [1]}`.
      {:for, meta,
       [{:<-, _, [{name, _, c} = var, {:..//, _, [count, 1, {:-, _, [1]}]}]}, [do: body]]}
      when is_atom(name) and is_atom(c) ->
        if ignored_var?(var),
          do: {:loop, meta, [count, [do: body]]},
          else: {:loop, meta, [{:=, meta, [var, count]}, [do: body]]}

      other ->
        other
    end)
  end

  defp ignored_var?({name, _, context}) when is_atom(name) and is_atom(context),
    do: String.starts_with?(Atom.to_string(name), "_")

  defp ignored_var?(_), do: false

  defp unknown!(ctx, name, meta, args) do
    arity = length(args)
    ops = operations()

    message =
      case Map.fetch(ops, name) do
        {:ok, expected} ->
          "#{name} takes #{expected} argument(s), got #{arity}"

        :error ->
          suggestion =
            ops
            |> Map.keys()
            |> Enum.map(&{&1, String.jaro_distance(to_string(&1), to_string(name))})
            |> Enum.filter(fn {_, d} -> d >= 0.8 end)
            |> Enum.max_by(fn {_, d} -> d end, fn -> nil end)

          hint =
            case suggestion do
              {candidate, _} -> "; did you mean #{candidate}/#{Map.fetch!(ops, candidate)}?"
              nil -> ""
            end

          "unknown Board VM operation #{name}/#{arity}#{hint}"
      end

    fail!(ctx, meta, message)
  end

  # -- literals ------------------------------------------------------------

  defp literal(n, kind, meta, ctx) do
    width =
      case kind do
        :u16 ->
          :u16

        :u32 ->
          :u32

        k when k in [:u8, :mode] ->
          :u8

        k when k in [:bool, :handle, :bytes] ->
          fail!(ctx, meta, "expected a #{k}, got the integer #{n}")

        _ ->
          narrowest(n)
      end

    if kind == :mode and n not in 0..3, do: fail!(ctx, meta, "GPIO mode must be 0..3, got #{n}")
    {[push(width, n, meta, ctx)], width, ctx}
  end

  defp narrowest(n) when n in 0..0xFF, do: :u8
  defp narrowest(n) when n in 0..0xFFFF, do: :u16
  defp narrowest(_n), do: :u32

  defp push(width, n, meta, ctx) do
    {lo, hi} =
      case width do
        :u8 -> {0, 0xFF}
        :u16 -> {0, 0xFFFF}
        :u32 -> {0, 0xFFFF_FFFF}
        :i16 -> {-0x8000, 0x7FFF}
      end

    unless is_integer(n) and n >= lo and n <= hi,
      do: fail!(ctx, meta, "#{inspect(n)} does not fit #{width} (#{lo}..#{hi})")

    {push_op(width), n}
  end

  defp push_op(:u8), do: :push_u8
  defp push_op(:u16), do: :push_u16
  defp push_op(:u32), do: :push_u32
  defp push_op(:i16), do: :push_i16

  # <<1, 2, "ab">>: plain bytes and strings only. The literal is read from
  # the syntax tree, never evaluated.
  defp attempt_binary({:<<>>, _, parts}) do
    Enum.reduce_while(parts, {:ok, <<>>}, fn
      byte, {:ok, acc} when is_integer(byte) and byte in 0..255 -> {:cont, {:ok, acc <> <<byte>>}}
      str, {:ok, acc} when is_binary(str) -> {:cont, {:ok, acc <> str}}
      _other, _acc -> {:halt, :error}
    end)
  end

  # -- variables -----------------------------------------------------------

  defp variable_name!({name, _, context}, _meta, _ctx) when is_atom(name) and is_atom(context),
    do: name

  defp variable_name!(other, meta, ctx),
    do: fail!(ctx, meta, "only plain variables can be assigned, not #{Macro.to_string(other)}")

  defp slot!(ctx, name, meta) do
    case Map.fetch(ctx.slots, name) do
      {:ok, slot} ->
        {slot, ctx}

      :error ->
        {slot, ctx} = alloc!(ctx, meta, name)
        {slot, %{ctx | slots: Map.put(ctx.slots, name, slot)}}
    end
  end

  defp alloc!(ctx, meta, name \\ "a loop counter") do
    if ctx.next_slot >= @max_locals do
      fail!(
        ctx,
        meta,
        "#{name} needs local slot #{ctx.next_slot + 1}, but a Board VM run has only #{@max_locals}"
      )
    end

    {ctx.next_slot, %{ctx | next_slot: ctx.next_slot + 1}}
  end

  defp label(ctx), do: {{:l, ctx.labels}, %{ctx | labels: ctx.labels + 1}}

  # -- types ---------------------------------------------------------------

  defp assign(ctx, name, type, meta) do
    joined = join(Map.get(ctx.assigned, name), type)

    if joined == :conflict and ctx.strict,
      do:
        fail!(
          ctx,
          meta,
          "#{name} is assigned both #{describe(Map.get(ctx.types, name))} and #{describe(type)} values"
        )

    %{ctx | assigned: Map.put(ctx.assigned, name, joined)}
  end

  defp join(nil, t), do: t
  defp join(t, t), do: t
  defp join(:unknown, t), do: t
  defp join(t, :unknown), do: t
  defp join(a, b) when a in @int_types and b in @int_types, do: Enum.max_by([a, b], &width/1)
  defp join(_a, _b), do: :conflict

  defp width(:u8), do: 8
  defp width(:u16), do: 16
  defp width(:u32), do: 32

  defp describe(:conflict), do: "mixed"
  defp describe(t), do: to_string(t)

  defp accepts?(_kind, :unknown), do: true
  defp accepts?(nil, _type), do: true
  defp accepts?(kind, type) when kind in [:pin, :u16], do: type in [:u8, :u16]
  defp accepts?(kind, type) when kind in [:u8, :mode], do: type == :u8
  defp accepts?(kind, type) when kind in [:u32, :int], do: type in @int_types
  defp accepts?(kind, type), do: kind == type

  defp expect!(ctx, meta, type, kind, what) do
    cond do
      not ctx.strict -> :ok
      accepts?(kind, type) -> :ok
      true -> fail!(ctx, meta, "#{what} expects #{expected(kind)}, got #{describe_value(type)}")
    end
  end

  defp expected(:pin), do: "a u8 or u16 number"
  defp expected(:u16), do: "a u8 or u16 number (a u32 would fault on the board)"
  defp expected(:int), do: "an unsigned integer (u8, u16 or u32)"
  defp expected(:mode), do: "a GPIO mode (:input, :output, :input_pullup, :input_pulldown)"
  defp expected(k), do: "a #{k}"

  defp describe_value(:unit), do: "an operation that returns nothing"
  defp describe_value(t), do: "a #{describe(t)}"

  defp no_value!(ctx, meta, :unit, what),
    do: fail!(ctx, meta, "#{what} needs a value, but the expression returns nothing")

  defp no_value!(_ctx, _meta, _type, _what), do: :ok

  # -- errors --------------------------------------------------------------

  defp fail!(ctx, meta, message) do
    line = if is_list(meta), do: Keyword.get(meta, :line, ctx.line), else: meta
    raise CompileError, file: ctx.file, line: line, description: "Board VM: " <> message
  end
end
