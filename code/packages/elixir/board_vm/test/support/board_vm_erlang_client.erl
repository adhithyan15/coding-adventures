%% An Erlang caller of the Board VM SDK.
%%
%% The SDK is written in Elixir, but every public function is an ordinary
%% BEAM function: Erlang calls it by its full module atom,
%% 'Elixir.CodingAdventures.BoardVm.<Name>'. Instructions are atoms and
%% tuples, options are proplists or maps, and module binaries are binaries —
%% nothing here needs Elixir syntax, macros or structs.
%%
%% This module is compiled from test/support by Mix (`erlc_paths`) and driven
%% by test/erlang_interop_test.exs.
-module(board_vm_erlang_client).
-export([blink_module/0, run_on_fake_board/1, frame_roundtrip/0]).

-define(ASM, 'Elixir.CodingAdventures.BoardVm.Asm').
-define(BOARD, 'Elixir.CodingAdventures.BoardVm.Board').
-define(FAKE, 'Elixir.CodingAdventures.BoardVm.Transport.Fake').
-define(LINK, 'Elixir.CodingAdventures.BoardVm.Transport.Fake.Link').
-define(NATIVE, 'Elixir.CodingAdventures.BoardVm.Native').

%% Assemble "open pin 2, blink it three times, close it" with labels.
blink_module() ->
    Items = [
        {push_u8, 2}, {push_u8, 1}, {call_u8, 16#01}, {local_set, 0},
        {push_u8, 3}, {local_set, 1},
        {label, top},
        {local_get, 0}, push_true, {call_u8, 16#02},
        {local_get, 0}, push_false, {call_u8, 16#02},
        {local_get, 1}, {push_u8, 1}, sub_u32, dup, {local_set, 1},
        nez_u32, {jump_if_true, top},
        {local_get, 0}, {call_u8, 16#04},
        halt
    ],
    ?ASM:assemble(Items, [{max_stack, 3}]).

%% Start a board on a fake link, load and run a module, return the report.
run_on_fake_board(Module) ->
    {ok, Link} = ?LINK:start_link([]),
    {ok, Board} = ?BOARD:start([{transport, {?FAKE, [{link, Link}]}}]),
    ok = ?BOARD:ping(Board),
    Result = ?BOARD:load_and_run(Board, Module),
    gen_server:stop(Board),
    Result.

%% Frame a message and read it back. The bytes are the Rust core's
%% (board-vm-protocol through the NIF); Erlang calls the NIF module directly.
frame_roundtrip() ->
    {ok, Wire} = ?NATIVE:encode_frame(1, 16#14, 7, <<1, 2, 3, 4>>),
    {ok, #{request_id := 7, payload := <<1, 2, 3, 4>>, message_type := ping}} =
        ?NATIVE:decode_response(Wire),
    Wire.
