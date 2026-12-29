# Every reply shape against the scripted fake.
BEGIN {
    # The good path, one of each.
    check(open_fake(banner() "\n" \
        "ok hello board=b runtime=r protocol=1 max_frame_payload=256\n" \
        "ok caps board=b runtime=r max_program_bytes=512 max_stack=8 max_handles=8 store_program=false capabilities=\n" \
        "ok upload program_id=1 bytes=12 crc32=0011aabb\n" \
        run_line(1, "halted") "\n" \
        "ok stop program_id=1 status=stopped instructions=0 elapsed_ms=1 stack_depth=0 open_handles=0 returns= events=sleep:1\n" \
        "ok ping\nok reset\nok clock monotonic_us=42\n" \
        "ok upload program_id=2 bytes=1 crc32=ffffffff\n" run_line(2, "running"), ""), "open")
    is(BVM_SESSION["board"], "fake", "banner field")
    check(bvm_hello(), "hello"); is(bvm_field("protocol"), "1", "protocol field")
    check(bvm_caps(), "caps")
    check(bvm_upload_asm(1, "halt"), "upload"); is(bvm_field("crc32"), "0011aabb", "crc")
    check(bvm_run(1, 100, "foreground"), "run"); is(bvm_field("status"), "halted", "status")
    check(bvm_stop(), "stop"); is(bvm_field("events"), "sleep:1", "events")
    check(bvm_ping(), "ping"); check(bvm_reset(), "reset")
    is(bvm_clock(), "42", "clock")
    check(bvm_upload_hex(2, "00ff"), "hex")
    check(bvm_run(2, 5), "background run")
    is(bvm_field("nope"), "", "missing field is refused")
    is(BVM_ERROR_KIND, "usage", "missing field kind")
    log_of_first = FAKE_LOG
    check(!open_fake(banner()), "second open refused")
    FAKE_LOG = log_of_first
    check(bvm_close(), "close")
    is(BVM_EXIT_STATUS, 0, "exit status")
    is(fake_saw(), "hello|caps|upload 1 asm halt|run 1 100 foreground|stop|ping|reset|clock|upload 2 hex 00ff|run 2 5|quit", "requests")
    check(tmp_is_empty(), "no files left")
    check(bvm_close(), "close twice")
    check(!bvm_ping(), "after close"); is(BVM_ERROR_KIND, "closed", "after close kind")
    is(bvm_clock(), "", "no clock without a session")

    # Wrong calls send nothing.
    check(open_fake(banner()), "open")
    check(!bvm_upload_asm("x", "halt"), "bad id")
    check(!bvm_upload_hex(1, "zz"), "bad hex")
    check(!bvm_run("x", 1), "bad run id")
    check(!bvm_run(1, "lots"), "bad budget")
    check(!bvm_run(1, 1, "forground"), "misspelled mode")
    check(!bvm_request("quit"), "quit is close's")
    check(!bvm_request("upload", "1 asm halt\nreset"), "two lines in one")
    long = sprintf("%8200s", "")
    check(!bvm_request("upload", long), "too long")
    check(bvm_close(), "close")
    is(fake_saw(), "quit", "nothing else sent")

    # An `err` answer is reported and the session lives on. Kinds from BVM04h.
    n = split("usage connect empty_request line_too_long invalid_utf8 unknown_request bad_arguments " \
        "bad_number out_of_range bad_hex too_many_words unknown_op unknown_capability bad_label " \
        "duplicate_label unknown_label branch_out_of_range module_too_large invalid_module board " \
        "transport protocol", kinds, " ")
    script = banner()
    for (i = 1; i <= n; i++) {
        script = script "\nerr ping kind=" kinds[i] " code=512 message=bad%20thing%0A%ZZ%"
    }
    script = script "\nerr request kind=line_too_long message=x\nok ping"
    check(open_fake(script), "open")
    for (i = 1; i <= n; i++) {
        check(!bvm_ping(), "err " kinds[i])
        is(BVM_ERROR_KIND, kinds[i], "kind " kinds[i])
    }
    is(BVM_ERROR, "ping: bad thing?%ZZ%", "decoded message")
    is(bvm_field("code"), "512", "err fields are readable")
    check(!bvm_ping(), "unattributed err"); is(BVM_ERROR_KIND, "line_too_long", "unattributed kind")
    check(bvm_ping(), "still usable")
    check(bvm_close(), "close")

    # Lines that cannot be matched to the request end the session.
    n = 0
    bad[++n] = "ok pong"
    bad[++n] = "ok reset"
    bad[++n] = "ok request"
    bad[++n] = "!!! garbage"
    bad[++n] = "ok"
    bad[++n] = "@esc "
    bad[++n] = "err ping message=nokind"
    bad[++n] = "ok ping junk"
    bad[++n] = "ok ping =x"
    bad[++n] = "ok ping a=1 a=2"
    bad[++n] = "ok ping UPPER=1"
    for (i = 1; i <= n; i++) {
        check(open_fake(banner() "\n" bad[i] "\nok ping"), "open " bad[i])
        check(!bvm_ping(), "refused: " bad[i])
        is(BVM_ERROR_KIND, "bad_response", "kind for " bad[i])
        check(!bvm_ping(), "poisoned after " bad[i]); is(BVM_ERROR_KIND, "closed", "then closed")
        check(bvm_close(), "close after " bad[i])
        check(tmp_is_empty(), "tidy after " bad[i])
    }

    # Missing or damaged values, as a truncated line leaves them.
    n = 0
    up[++n] = "ok upload program_id=1 bytes=12"
    up[++n] = "ok upload program_id=1 bytes=12 crc32=00aa"
    up[++n] = "ok upload program_id=1 bytes=x crc32=0011aabb"
    up[++n] = "ok upload program_id=7 bytes=12 crc32=0011aabb"
    for (i = 1; i <= n; i++) {
        check(open_fake(banner() "\n" up[i]), "open " up[i])
        check(!bvm_upload_asm(1, "halt"), "refused: " up[i])
        is(BVM_ERROR_KIND, "bad_response", "kind for " up[i])
        bvm_close()
    }
    n = 0
    ran[++n] = "ok run program_id=1 status=hal"
    ran[++n] = "ok run program_id=1 status=halted instructions=3 elapsed_ms=0 stack_depth=0 open_handles=0"
    ran[++n] = run_line(9, "halted")
    for (i = 1; i <= n; i++) {
        check(open_fake(banner() "\n" ran[i]), "open " ran[i])
        check(!bvm_run(1, 10), "refused: " ran[i])
        is(BVM_ERROR_KIND, "bad_response", "kind for " ran[i])
        bvm_close()
    }

    # Cut off mid-line, then gone.
    check(open_fake(banner() "\n@cut ok run program_id=1 stat"), "open")
    check(!bvm_run(1, 10), "truncated line")
    is(BVM_ERROR_KIND, "bad_response", "truncated kind")
    bvm_close()

    # Gone without a word.
    check(open_fake(banner() "\n@exit 3"), "open")
    check(!bvm_ping(), "early exit"); is(BVM_ERROR_KIND, "closed", "early exit kind")
    check(bvm_close(), "close after exit"); is(BVM_EXIT_STATUS, 3, "status kept")
    check(tmp_is_empty(), "tidy after exit")

    # Writing to a session that has exited must not kill AWK (SIGPIPE).
    check(open_fake(banner() "\nok ping\n@exit 0"), "open")
    check(bvm_ping(), "ping")
    check(!bvm_ping(), "second"); check(!bvm_ping(), "third")
    bvm_close()

    # The same when it is certainly gone before the request is written.
    path = work "/gone.sh"
    print "#!/bin/sh\necho '" banner() "'" > path
    close(path)
    system("chmod +x " bvm__quote(path))
    config["command"] = path
    config["tmpdir"] = tmp
    check(bvm_open(config), "open gone")
    system("sleep 1")
    check(!bvm_ping(), "write after exit"); is(BVM_ERROR_KIND, "closed", "gone kind")
    bvm_close()
    check(tmp_is_empty(), "tidy")

    # Answers quit, then fails.
    check(open_fake(banner() "\nok quit"), "open")
    check(bvm_close(), "clean quit")
    check(open_fake(banner() "\n@exit 1"), "open")
    check(!bvm_close(), "no answer to quit"); is(BVM_ERROR_KIND, "closed", "kind")
    check(tmp_is_empty(), "tidy")

    # A non-zero exit after a proper goodbye is still a failure.
    path = work "/exit5.sh"
    print "#!/bin/sh\necho '" banner() "'\nread q\necho 'ok quit'\nexit 5" > path
    close(path)
    system("chmod +x " bvm__quote(path))
    config["command"] = path
    config["tmpdir"] = tmp
    check(bvm_open(config), "open exit5")
    check(!bvm_close(), "non-zero exit"); is(BVM_ERROR, "the session ended with status '5'", "message")

    # Its own request line coming back is not a reply.
    check(open_fake(banner() "\n@echo"), "open echo")
    check(!bvm_upload_asm(1, "halt"), "echoed upload refused")
    is(BVM_ERROR_KIND, "bad_response", "echo kind")
    bvm_close()

    # One reply too many: caught by the next verb, or at close.
    check(open_fake(banner() "\n@esc ok ping\\nok ping\nok reset"), "open")
    check(bvm_ping(), "first"); check(!bvm_reset(), "stale reply found")
    is(BVM_ERROR_KIND, "bad_response", "stale kind")
    bvm_close()
    check(open_fake(banner() "\n@esc ok ping\\nok ping"), "open")
    check(bvm_ping(), "looks fine")
    check(!bvm_close(), "extra reply at close"); is(BVM_ERROR_KIND, "bad_response", "extra kind")
    check(tmp_is_empty(), "tidy")

    # Lines after the goodbye are extra replies too.
    path = work "/chatty.sh"
    print "#!/bin/sh\necho '" banner() "'\nread q\necho 'ok quit'\necho 'ok ping'" > path
    close(path)
    system("chmod +x " bvm__quote(path))
    config["command"] = path
    check(bvm_open(config), "open chatty")
    check(!bvm_close(), "chatty goodbye")
    is(BVM_ERROR, "the session sent 1 lines nobody asked for", "chatty message")
    check(tmp_is_empty(), "tidy")

    # No start-up line, or an error instead of it.
    check(!open_fake("err session kind=connect message=no%20board\n"), "err banner")
    is(BVM_ERROR_KIND, "connect", "banner kind")
    check(tmp_is_empty(), "tidy")
    check(!open_fake("hello there"), "junk banner"); is(BVM_ERROR_KIND, "bad_response", "junk kind")
    check(!open_fake("ok session version=1"), "short banner")
    check(!open_fake("@exit 0"), "no banner"); is(BVM_ERROR_KIND, "closed", "kind")
    check(tmp_is_empty(), "tidy")
    done()
}
