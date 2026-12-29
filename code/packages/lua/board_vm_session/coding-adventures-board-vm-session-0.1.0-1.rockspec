package = "coding-adventures-board-vm-session"
version = "0.1.0-1"
source = {
    url = "git://github.com/adhithyan15/coding-adventures.git",
}
description = {
    summary = "Board VM from pure Lua, by driving the board-vm-session program over pipes",
    license = "MIT",
}
dependencies = {
    "lua >= 5.4",
}
build = {
    type = "builtin",
    modules = {
        ["coding_adventures.board_vm_session"] = "src/coding_adventures/board_vm_session/init.lua",
        ["coding_adventures.board_vm_session.builder"] = "src/coding_adventures/board_vm_session/builder.lua",
        ["coding_adventures.board_vm_session.client"] = "src/coding_adventures/board_vm_session/client.lua",
        ["coding_adventures.board_vm_session.errors"] = "src/coding_adventures/board_vm_session/errors.lua",
        ["coding_adventures.board_vm_session.posix"] = "src/coding_adventures/board_vm_session/posix.lua",
        ["coding_adventures.board_vm_session.protocol"] = "src/coding_adventures/board_vm_session/protocol.lua",
    },
}
