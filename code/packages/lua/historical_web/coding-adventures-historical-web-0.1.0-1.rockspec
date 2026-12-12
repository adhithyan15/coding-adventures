package = "coding-adventures-historical-web"
version = "0.1.0-1"
source = {
    url = "git+https://github.com/adhithyan15/coding-adventures.git",
    branch = "main",
    dir = "coding-adventures/code/packages/lua/historical_web",
}
description = {
    summary = "CERN 1991 HTTP/0.9 and archived 1992 HTML Tags profiles",
    license = "MIT",
}
dependencies = {
    "lua >= 5.4",
}
build = {
    type = "builtin",
    modules = {
        ["coding_adventures.historical_web"] = "src/coding_adventures/historical_web/init.lua",
    },
}
