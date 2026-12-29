# A session that stops answering cannot hang the program.
#
# The watchdog times the start-up line too, from the moment the shell that
# starts the session is launched.  A case that needs `open` to succeed before
# the session hangs must therefore allow for a slow start: with 2 seconds, a
# loaded machine fails the open (#24250 runs saw it at load 40).  LIMIT is that
# allowance; a case that expects the start itself to hang can use less.  What
# the fake sleeps is several times longer, so only the watchdog can end it.
function hangs(script, label,    before, after) {
    check(open_fake(script, LIMIT), "open " label)
    check(!bvm_ping(), label)
    is(BVM_ERROR_KIND, "watchdog", label " kind")
    check(!bvm_ping(), label " then closed")
    check(bvm_close(), label " close")
    check(tmp_is_empty(), label " tidy")
}

BEGIN {
    LIMIT = 10
    hangs(banner() "\n@hang", "silence")
    hangs(banner() "\n@stubborn", "ignores TERM")
    check(!open_fake("@hang", 2), "silent start"); is(BVM_ERROR_KIND, "watchdog", "start kind")
    check(tmp_is_empty(), "tidy")
    # Hangs instead of saying goodbye.
    check(open_fake(banner() "\n@hang", LIMIT), "open")
    check(!bvm_close(), "hang on quit"); is(BVM_ERROR_KIND, "watchdog", "quit kind")
    check(tmp_is_empty(), "tidy")
    # Says goodbye and stays.
    path = work "/stays.sh"
    print "#!/bin/sh\necho '" banner() "'\nread q\necho 'ok quit'\nexec sleep 60" > path
    close(path)
    system("chmod +x " bvm__quote(path))
    config["command"] = path
    config["tmpdir"] = tmp
    config["watchdog_s"] = LIMIT
    check(bvm_open(config), "open stays")
    check(!bvm_close(), "stays after quit"); is(BVM_ERROR_KIND, "watchdog", "stays kind")
    check(tmp_is_empty(), "tidy")
    done()
}
