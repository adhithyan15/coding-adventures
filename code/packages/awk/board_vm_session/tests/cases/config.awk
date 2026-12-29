# Options are checked, and starting failures are reported.
function refused(label, kind) {
    check(!bvm_open(config), label)
    is(BVM_ERROR_KIND, kind, label " kind")
    check(tmp_is_empty(), label " tidy")
    split("", config)
    config["command"] = fake
    config["tmpdir"] = tmp
}

BEGIN {
    config["command"] = fake; config["tmpdir"] = tmp
    config["tmp_dir"] = tmp; refused("misspelled option", "usage")
    config["board"] = "a\nb"; refused("line break", "usage")
    delete config["command"]; refused("no command", "usage")
    delete config["tmpdir"]; refused("no tmpdir", "usage")
    config["watchdog_s"] = "soon"; refused("watchdog", "usage")
    config["tmpdir"] = work "/absent"; refused("absent tmpdir", "closed")
    config["command"] = work "/no-such-program"; refused("no program", "closed")
    is(BVM_EXIT_STATUS, 127, "shell's status for a missing program")

    # A relative temp directory, even one that looks like an option.
    system("cd " bvm__quote(work) " && mkdir -p ./-rel")
    config["tmpdir"] = "-rel"
    check(!bvm_open(config), "relative from another directory")
    split("", config)

    # bvm_check passes a success through.
    is(bvm_check("7"), "7", "check passes values")
    done()
}
