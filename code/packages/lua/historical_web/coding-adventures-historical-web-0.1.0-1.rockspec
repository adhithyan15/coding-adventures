package = "coding-adventures-historical-web"
version = "0.1.0-1"
source = {
    url = "git+https://github.com/adhithyan15/coding-adventures.git",
    tag = "17cb43d07ec1a9548e96c59a0f1d03e36140e63b",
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
