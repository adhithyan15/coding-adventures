# A session that stops answering cannot hang the program.
function hangs(script, label,    before, after) {
    check(open_fake(script, 2), "open " label)
    check(!bvm_ping(), label)
    is(BVM_ERROR_KIND, "watchdog", label " kind")
    check(!bvm_ping(), label " then closed")
    check(bvm_close(), label " close")
    check(tmp_is_empty(), label " tidy")
}

BEGIN {
    hangs(banner() "\n@hang", "silence")
    hangs(banner() "\n@stubborn", "ignores TERM")
    check(!open_fake("@hang", 2), "silent start"); is(BVM_ERROR_KIND, "watchdog", "start kind")
    check(tmp_is_empty(), "tidy")
    # Hangs instead of saying goodbye.
    check(open_fake(banner() "\n@hang", 2), "open")
    check(!bvm_close(), "hang on quit"); is(BVM_ERROR_KIND, "watchdog", "quit kind")
    check(tmp_is_empty(), "tidy")
    # Says goodbye and stays.
    path = work "/stays.sh"
    print "#!/bin/sh\necho '" banner() "'\nread q\necho 'ok quit'\nexec sleep 30" > path
    close(path)
    system("chmod +x " bvm__quote(path))
    config["command"] = path
    config["tmpdir"] = tmp
    config["watchdog_s"] = 2
    check(bvm_open(config), "open stays")
    check(!bvm_close(), "stays after quit"); is(BVM_ERROR_KIND, "watchdog", "stays kind")
    check(tmp_is_empty(), "tidy")
    done()
}
