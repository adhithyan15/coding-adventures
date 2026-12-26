//! # CWE suite for `irc-server` (issue #22884)
//!
//! Every test drives the state machine as a hostile client or a bad
//! configuration would, then checks that **everything** the server produced can
//! be written to the wire and that nothing unsafe was relayed.

use irc_proto::{serialize, Message, MAX_LINE_BYTES};
use irc_server::*;

fn msg(command: &str, params: &[&str]) -> Message {
    Message {
        prefix: None,
        command: command.to_string(),
        params: params.iter().map(|p| p.to_string()).collect(),
    }
}

/// Send one message and return `(connection, wire line)` for every response,
/// failing if any response could not be written.
fn say(server: &mut IRCServer, id: u64, command: &str, params: &[&str]) -> Vec<(u64, String)> {
    server
        .on_message(ConnId(id), &msg(command, params))
        .into_iter()
        .map(|r| {
            let wire = serialize(&r.msg).unwrap_or_else(|e| panic!("{e}: {:?}", r.msg));
            assert!(wire.len() <= MAX_LINE_BYTES);
            (r.conn_id.0, String::from_utf8(wire).unwrap())
        })
        .collect()
}

fn server() -> IRCServer {
    IRCServer::new("irc.test", vec!["hello".into()], "secret")
}

fn join(server: &mut IRCServer, id: u64, nick: &str) {
    server.on_connect(ConnId(id), "10.0.0.1");
    say(server, id, "NICK", &[nick]);
    say(server, id, "USER", &[nick, "0", "*", "Real Name"]);
}

/// Alice (1) and Bob (2), both in `#c`; Alice is the operator.
fn two_in_a_channel() -> IRCServer {
    let mut s = server();
    join(&mut s, 1, "alice");
    join(&mut s, 2, "bob");
    say(&mut s, 1, "JOIN", &["#c"]);
    say(&mut s, 2, "JOIN", &["#c"]);
    s
}

fn has(lines: &[(u64, String)], conn: u64, needle: &str) -> bool {
    lines.iter().any(|(c, l)| *c == conn && l.contains(needle))
}

#[test]
fn cwe93_injected_bytes_in_client_input_are_refused_and_never_relayed() {
    for bad in ["a\rERROR :injected", "a\nb", "a\r\nb", "a\0b"] {
        for (command, params) in [
            ("PRIVMSG", vec!["#c", bad]),
            ("TOPIC", vec!["#c", bad]),
            ("PART", vec!["#c", bad]),
            ("KICK", vec!["#c", "bob", bad]),
            ("QUIT", vec![bad]),
            ("AWAY", vec![bad]),
            ("PING", vec![bad]),
            ("MODE", vec!["#c", bad]),
            ("JOIN", vec![bad]),
            ("PRIVMSG", vec![bad, "x"]),
            (bad, vec![]),
        ] {
            let mut s = two_in_a_channel();
            let out = say(&mut s, 1, command, &params);
            assert_eq!(out.len(), 1, "{command:?} {params:?}");
            assert_eq!(out[0].0, 1, "nothing may reach another client");
            assert!(out[0].1.contains("NOTICE alice :Message refused"));
            // Nothing changed: the channel still has both members and no topic.
            let names = say(&mut s, 1, "NAMES", &["#c"]);
            assert!(names.iter().any(|(_, l)| l.contains("alice") && l.contains("bob")));
            assert!(has(&say(&mut s, 1, "TOPIC", &["#c"]), 1, " 331 "));
        }
    }
}

#[test]
fn cwe93_unicode_line_separators_are_ordinary_text() {
    let mut s = two_in_a_channel();
    for sep in ["\u{2028}", "\u{85}"] {
        let text = format!("a{sep}b");
        assert!(has(&say(&mut s, 1, "PRIVMSG", &["#c", &text]), 2, &text));
    }
}

#[test]
fn cwe93_configuration_with_injected_bytes_is_refused() {
    let ok = |s: &str, m: &[&str], p: &str| {
        let motd: Vec<String> = m.iter().map(|l| l.to_string()).collect();
        validate_settings(s, &motd, p)
    };
    assert_eq!(ok("irc.local", &["Welcome.", ""], ""), Ok(()));
    for bad in ["\r", "\n", "\r\n", "\0"] {
        let text = format!("hi{bad}ERROR :injected");
        assert_eq!(ok(&text, &[], ""), Err(ConfigError::ServerName));
        assert_eq!(ok("s", &["fine", &text], ""), Err(ConfigError::MotdLine(1)));
        assert_eq!(ok("s", &[], &text), Err(ConfigError::OperPassword));
    }
    // Allowed: these are not IRC line breaks.
    assert_eq!(ok("s", &["a\u{2028}b\u{85}c"], ""), Ok(()));
}

#[test]
fn cwe20_cwe400_configuration_limits() {
    let none: [String; 0] = [];
    let long = "s".repeat(MAX_SERVER_NAME_BYTES);
    assert_eq!(validate_settings(&long, &none, ""), Ok(()));
    for name in ["", "a b", ":x", &format!("{long}s")] {
        assert_eq!(validate_settings(name, &none, ""), Err(ConfigError::ServerName));
    }
    let lines = vec![String::new(); MAX_MOTD_LINES];
    assert_eq!(validate_settings("s", &lines, ""), Ok(()));
    let lines = vec![String::new(); MAX_MOTD_LINES + 1];
    assert_eq!(validate_settings("s", &lines, ""), Err(ConfigError::MotdTooManyLines));
    // ":s 372 nnnnnnnnn :- L -\r\n" is 23 bytes around the server name and line.
    let fit = vec!["m".repeat(MAX_LINE_BYTES - 23 - 1)];
    assert_eq!(validate_settings("s", &fit, ""), Ok(()));
    let over = vec![format!("{}m", fit[0])];
    assert_eq!(validate_settings("s", &over, ""), Err(ConfigError::MotdLine(0)));
    let password = "p".repeat(MAX_OPER_PASSWORD_BYTES);
    assert_eq!(validate_settings("s", &none, &password), Ok(()));
    assert_eq!(
        validate_settings("s", &none, &format!("{password}p")),
        Err(ConfigError::OperPassword)
    );
    for error in [
        ConfigError::ServerName,
        ConfigError::MotdTooManyLines,
        ConfigError::MotdLine(3),
        ConfigError::OperPassword,
    ] {
        let error: Box<dyn std::error::Error> = Box::new(error);
        assert!(!error.to_string().is_empty());
    }
}

#[test]
fn cwe400_over_long_relays_get_417_and_change_nothing() {
    let long = "x".repeat(490);
    let text = "t".repeat(MAX_TEXT_BYTES + 1);
    let target = "n".repeat(600);
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("PRIVMSG", vec!["#c", &long]),
        ("PRIVMSG", vec!["bob", &long]),
        ("TOPIC", vec!["#c", &text]),
        ("PART", vec!["#c", &text]),
        ("KICK", vec!["#c", "bob", &text]),
        ("QUIT", vec![&text]),
        ("AWAY", vec![&text]),
        ("PING", vec![&target]),
        ("MODE", vec!["#c", &long]),
        ("MODE", vec!["alice", &long]),
    ];
    for (command, params) in cases {
        let mut s = two_in_a_channel();
        let out = say(&mut s, 1, command, &params);
        assert_eq!(out.len(), 1, "{command} {}", out.len());
        assert!(out[0].1.contains(" 417 alice "), "{command}: {}", out[0].1);
        let names = say(&mut s, 1, "NAMES", &["#c"]);
        assert!(names.iter().any(|(_, l)| l.contains("alice") && l.contains("bob")));
    }
}

#[test]
fn cwe400_text_at_the_limit_is_accepted_and_every_reply_still_fits() {
    let mut s = two_in_a_channel();
    let text = "t".repeat(MAX_TEXT_BYTES);
    assert!(has(&say(&mut s, 1, "TOPIC", &["#c", &text]), 2, &text));
    say(&mut s, 2, "AWAY", &[&text]);
    assert!(has(&say(&mut s, 1, "TOPIC", &["#c"]), 1, &text));
    assert!(has(&say(&mut s, 1, "LIST", &[]), 1, &text));
    assert!(has(&say(&mut s, 1, "WHOIS", &["bob"]), 1, &text));
    assert!(has(&say(&mut s, 1, "PRIVMSG", &["bob", "hi"]), 1, &text));
    assert!(has(&say(&mut s, 2, "PART", &["#c", &text]), 1, &text));
    assert!(has(&say(&mut s, 1, "QUIT", &[&text]), 1, "Closing Link"));

    worst_case_replies_fit();
}

/// Every limit at once: the longest server name, host, nick, username, real
/// name, channel name and free text.  `say` panics if any reply is refused.
fn worst_case_replies_fit() {
    let server_name = "s".repeat(MAX_SERVER_NAME_BYTES);
    let channel = format!("#{}", "c".repeat(MAX_CHANNEL_NAME_BYTES - 1));
    let text = "t".repeat(MAX_TEXT_BYTES);
    let user = "u".repeat(64);
    let real = "r".repeat(MAX_REALNAME_BYTES);
    // A full IPv6 address, and the longest host name a transport could pass.
    for host in ["ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff".to_string(), "h".repeat(63)] {
        let mut s = IRCServer::new(&server_name, vec![], "");
        // `k` nicks: U+212A KELVIN SIGN lower-cases to `k`, so a lookup by it
        // succeeds although it is three bytes long.
        for (id, nick) in [(1, "aaaaaaaaa"), (2, "kkkkkkkkk")] {
            s.on_connect(ConnId(id), &host);
            say(&mut s, id, "NICK", &[nick]);
            assert!(has(&say(&mut s, id, "USER", &[&user, "0", "*", &real]), id, " 001 "));
            say(&mut s, id, "JOIN", &[&channel]);
        }
        say(&mut s, 1, "TOPIC", &[&channel, &text]);
        say(&mut s, 2, "AWAY", &[&text]);
        for (command, params, numeric) in [
            ("WHO", vec![channel.as_str()], " 352 "),
            ("WHO", vec![], " 352 "),
            ("WHOIS", vec!["kkkkkkkkk"], " 311 "),
            ("LIST", vec![], " 322 "),
            ("TOPIC", vec![channel.as_str()], " 332 "),
            ("NAMES", vec![channel.as_str()], " 353 "),
            ("PRIVMSG", vec!["kkkkkkkkk", "hi"], " 301 "),
        ] {
            let out = say(&mut s, 1, command, &params);
            assert!(has(&out, 1, numeric), "{command}: {out:?}");
        }
        let kelvin = "\u{212A}".repeat(9);
        assert!(has(&say(&mut s, 1, "KICK", &[&channel, &kelvin, &text]), 2, " KICK "));
        say(&mut s, 2, "JOIN", &[&channel]);
        assert!(has(&say(&mut s, 2, "PART", &[&channel, &text]), 1, " PART "));
        say(&mut s, 2, "JOIN", &[&channel]);
        assert!(has(&say(&mut s, 2, "QUIT", &[&text]), 1, " QUIT "));
    }
}

/// One `JOIN` line cannot be turned into hundreds of replies.
#[test]
fn cwe400_join_replies_are_bounded() {
    let commas = ",".repeat(500);
    let invalid = vec!["a b"; 120].join(",");
    let many: Vec<String> = (0..120).map(|i| format!("#{i}")).collect();
    let many = many.join(",");
    let mut s = two_in_a_channel();
    for (list, most) in [(&commas, 1), (&invalid, 11), (&many, 41)] {
        let out = say(&mut s, 1, "JOIN", &[list]);
        assert!(!out.is_empty() && out.len() <= most, "{} replies", out.len());
    }
    // The first ten were joined, the rest refused with one `407`.
    assert!(has(&say(&mut s, 1, "NAMES", &["#9"]), 1, " 353 "));
    assert!(!has(&say(&mut s, 1, "NAMES", &["#10"]), 1, " 353 "));
    // Empty names are skipped, not answered.
    let out = say(&mut s, 2, "JOIN", &[",,#solo,,"]);
    assert!(out.iter().all(|(_, l)| !l.contains(" 403 ")), "{out:?}");
}

/// `INVITE` of a registered nick produces two lines: `341 RPL_INVITING` to
/// the inviter and the `INVITE` itself to the target, and nothing to anyone
/// else.  Both names are matched case-insensitively; the channel is relayed
/// lower-cased and the nick as registered.
#[test]
fn cwe20_invite_of_a_registered_nick_reaches_only_the_two_parties() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    let out = say(&mut s, 1, "INVITE", &["CAROL", "#C"]);
    assert_eq!(
        out,
        vec![
            (1, ":irc.test 341 alice #c carol\r\n".to_string()),
            (3, ":alice!alice@10.0.0.1 INVITE carol #c\r\n".to_string()),
        ]
    );
    // An invitation is only a notification: carol has not joined.
    let names = say(&mut s, 1, "NAMES", &["#c"]);
    assert!(names.iter().all(|(_, l)| !l.contains("carol")), "{names:?}");
}

// ── INVITE authorisation (CWE-862; irc-server.md "INVITE (detail)") ─────────

/// Assert that `INVITE` was refused: one reply, to the sender, and nothing to
/// anyone else.
fn refused(s: &mut IRCServer, id: u64, params: &[&str], needle: &str) {
    let out = say(s, id, "INVITE", params);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].0, id, "{out:?}");
    assert!(out[0].1.contains(needle), "{out:?}");
}

/// Whether `JOIN` let the client in (`366` ends the names list).
fn joins(s: &mut IRCServer, id: u64, channel: &str) -> bool {
    let out = say(s, id, "JOIN", &[channel]);
    let refused = has(&out, id, " 473 ");
    assert_eq!(refused, !has(&out, id, " 366 "), "{out:?}");
    !refused
}

/// `#c` made `+i` by alice; carol and dave are registered and outside.
fn invite_only() -> IRCServer {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    join(&mut s, 4, "dave");
    say(&mut s, 1, "MODE", &["#c", "+i"]);
    s
}

#[test]
fn cwe862_an_unregistered_client_cannot_invite() {
    let mut s = two_in_a_channel();
    s.on_connect(ConnId(9), "10.0.0.9");
    say(&mut s, 9, "NICK", &["ghost"]);
    refused(&mut s, 9, &["bob", "#new"], " 451 ");
}

#[test]
fn cwe20_invite_needs_two_params_and_a_valid_channel_name() {
    let mut s = two_in_a_channel();
    refused(&mut s, 1, &["bob"], " 461 alice INVITE ");
    refused(&mut s, 1, &["bob", "two words"], " 403 alice * ");
}

#[test]
fn cwe862_only_a_member_can_invite_to_an_existing_channel() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    join(&mut s, 4, "dave");
    refused(&mut s, 3, &["dave", "#c"], " 442 carol #c ");
    // Refused before the target is looked up: no probing for nicks from here.
    refused(&mut s, 3, &["nobody", "#c"], " 442 carol #c ");
}

#[test]
fn cwe862_an_invite_only_channel_needs_an_operator() {
    let mut s = invite_only();
    refused(&mut s, 2, &["carol", "#c"], " 482 bob #c ");
    assert!(!joins(&mut s, 3, "#c"), "a refused invite records nothing");
}

#[test]
fn cwe862_any_member_can_invite_while_the_channel_is_open_but_nothing_is_kept() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    assert_eq!(say(&mut s, 2, "INVITE", &["carol", "#c"]).len(), 2);
    say(&mut s, 1, "MODE", &["#c", "+i"]);
    assert!(!joins(&mut s, 3, "#c"));
}

#[test]
fn cwe862_the_target_must_be_registered() {
    let mut s = two_in_a_channel();
    refused(&mut s, 1, &["nobody", "#c"], " 401 alice nobody ");
    s.on_connect(ConnId(9), "10.0.0.9");
    say(&mut s, 9, "NICK", &["ghost"]);
    refused(&mut s, 1, &["ghost", "#c"], " 401 alice ghost ");
    refused(&mut s, 1, &["ghost", "#elsewhere"], " 401 alice ghost ");
}

#[test]
fn cwe20_a_member_cannot_be_invited_again() {
    let mut s = two_in_a_channel();
    refused(&mut s, 1, &["BOB", "#c"], " 443 alice bob #c ");
}

#[test]
fn cwe20_inviting_to_a_missing_channel_creates_nothing() {
    let mut s = two_in_a_channel();
    assert_eq!(say(&mut s, 1, "INVITE", &["bob", "#new"]).len(), 2);
    let list = say(&mut s, 1, "LIST", &[]);
    assert!(list.iter().all(|(_, l)| !l.contains("#new")), "{list:?}");
}

#[test]
fn cwe862_invite_only_admits_the_invited_once_and_no_one_else() {
    let mut s = invite_only();
    assert!(!joins(&mut s, 3, "#c"));
    let names = say(&mut s, 1, "NAMES", &["#c"]);
    assert!(names.iter().all(|(_, l)| !l.contains("carol")), "{names:?}");

    assert_eq!(say(&mut s, 1, "INVITE", &["Carol", "#c"]).len(), 2);
    assert!(!joins(&mut s, 4, "#c"));
    assert!(joins(&mut s, 3, "#C"));
    say(&mut s, 3, "PART", &["#c"]);
    assert!(!joins(&mut s, 3, "#c"), "the invitation is used up");
}

#[test]
fn cwe862_an_invitation_does_not_pass_to_the_next_owner_of_the_nick() {
    for leave in [("NICK", "carla"), ("QUIT", "bye"), ("", "")] {
        let mut s = invite_only();
        say(&mut s, 1, "INVITE", &["carol", "#c"]);
        if leave.0.is_empty() {
            s.on_disconnect(ConnId(3));
        } else {
            say(&mut s, 3, leave.0, &[leave.1]);
        }
        join(&mut s, 5, "carol");
        assert!(!joins(&mut s, 5, "#c"), "after {leave:?}");
    }
    // Changing only the case keeps the same nick, so the invitation stays.
    let mut s = invite_only();
    say(&mut s, 1, "INVITE", &["carol", "#c"]);
    say(&mut s, 3, "NICK", &["CAROL"]);
    assert!(joins(&mut s, 3, "#c"));
}

#[test]
fn cwe770_the_invite_list_is_bounded_and_evicts_nothing() {
    let mut s = invite_only();
    let guests = MAX_CHANNEL_INVITES as u64;
    for i in 0..guests {
        join(&mut s, 100 + i, &format!("g{i}"));
        assert_eq!(say(&mut s, 1, "INVITE", &[&format!("g{i}"), "#c"]).len(), 2);
    }
    refused(&mut s, 1, &["carol", "#c"], " 478 alice #c ");
    assert!(!joins(&mut s, 3, "#c"));
    // Someone already listed can be invited again, and is still admitted.
    assert_eq!(say(&mut s, 1, "INVITE", &["g0", "#c"]).len(), 2);
    assert!(joins(&mut s, 100, "#c"));
    // That freed one place.
    assert_eq!(say(&mut s, 1, "INVITE", &["carol", "#c"]).len(), 2);
    refused(&mut s, 1, &["dave", "#c"], " 478 ");
}

// ── MODE and TOPIC authorisation (CWE-862; irc-server.md) ──────────────────

/// Assert that the command got one reply, to the sender, containing `needle`.
fn only_to(s: &mut IRCServer, id: u64, command: &str, params: &[&str], needle: &str) {
    let out = say(s, id, command, params);
    assert_eq!(out.len(), 1, "{command} {params:?}: {out:?}");
    assert_eq!(out[0].0, id, "{out:?}");
    assert!(out[0].1.contains(needle), "{command} {params:?}: {out:?}");
}

/// The mode letters of `#c`, as `324` reports them.
fn modes(s: &mut IRCServer) -> String {
    let out = say(s, 1, "MODE", &["#c"]);
    out[0].1.trim_end().rsplit(' ').next().unwrap().to_string()
}

/// Whether `353` shows `entry` (a nick with its `@` or `+`) in `#c`.
fn listed(s: &mut IRCServer, entry: &str) -> bool {
    let out = say(s, 1, "NAMES", &["#c"]);
    let names = out[0].1.trim_end().rsplit(':').next().unwrap();
    names.split(' ').any(|name| name == entry)
}

#[test]
fn cwe862_only_a_channel_operator_can_change_modes() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    say(&mut s, 1, "MODE", &["#c", "+i"]);
    for change in ["-i", "+o", "+nt"] {
        only_to(&mut s, 3, "MODE", &["#c", change, "carol"], " 442 carol #c ");
        only_to(&mut s, 2, "MODE", &["#c", change, "bob"], " 482 bob #c ");
    }
    assert_eq!(modes(&mut s), "+i");
    assert!(listed(&mut s, "bob"));
    only_to(&mut s, 3, "JOIN", &["#c"], " 473 ");
    // Server OPER is not channel operator status.
    say(&mut s, 2, "OPER", &["bob", "secret"]);
    only_to(&mut s, 2, "MODE", &["#c", "-i"], " 482 ");
}

#[test]
fn cwe20_anyone_may_query_modes_and_an_unknown_channel_is_403() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    only_to(&mut s, 3, "MODE", &["#c"], " 324 carol #c ");
    only_to(&mut s, 2, "MODE", &["#c"], " 324 bob #c ");
    only_to(&mut s, 1, "MODE", &["#none"], " 403 alice #none ");
    only_to(&mut s, 1, "MODE", &["#none", "+i"], " 403 alice #none ");
}

#[test]
fn cwe862_plus_o_grants_and_minus_o_revokes_operator_status() {
    let mut s = two_in_a_channel();
    let out = say(&mut s, 1, "MODE", &["#c", "+o", "BOB"]);
    assert_eq!(out.len(), 2);
    for (_, line) in &out {
        assert_eq!(line, ":alice!alice@10.0.0.1 MODE #c +o bob\r\n");
    }
    assert!(listed(&mut s, "@bob"));
    assert_eq!(modes(&mut s), "+", "`o` is not a channel flag");
    assert_eq!(say(&mut s, 2, "MODE", &["#c", "-o", "alice"]).len(), 2);
    assert!(listed(&mut s, "alice"));
    only_to(&mut s, 1, "KICK", &["#c", "bob"], " 482 ");
    only_to(&mut s, 1, "MODE", &["#c", "+o", "alice"], " 482 ");
}

#[test]
fn cwe862_plus_v_grants_and_minus_v_revokes_voice() {
    let mut s = two_in_a_channel();
    assert_eq!(say(&mut s, 1, "MODE", &["#c", "+v", "bob"]).len(), 2);
    assert!(listed(&mut s, "+bob"));
    only_to(&mut s, 2, "MODE", &["#c", "+i"], " 482 ");
    assert_eq!(say(&mut s, 1, "MODE", &["#c", "-v", "bob"]).len(), 2);
    assert!(listed(&mut s, "bob"));
}

#[test]
fn cwe20_a_target_outside_the_channel_refuses_the_whole_command() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    for target in ["carol", "nobody"] {
        let needle = format!(" 441 alice {target} #c ");
        only_to(&mut s, 1, "MODE", &["#c", "+ioo", "bob", target], &needle);
        only_to(&mut s, 1, "MODE", &["#c", "+v", target], &needle);
    }
    assert_eq!(modes(&mut s), "+");
    assert!(listed(&mut s, "bob"));
}

#[test]
fn cwe770_at_most_three_param_changes_are_made() {
    let mut s = two_in_a_channel();
    for (id, nick) in [(3, "carol"), (4, "dave"), (5, "erin")] {
        join(&mut s, id, nick);
        say(&mut s, id, "JOIN", &["#c"]);
    }
    // The fourth target does not get `+o`, and is not even looked up.
    for fourth in ["erin", "nobody"] {
        let out = say(&mut s, 1, "MODE", &["#c", "+ooooo", "bob", "carol", "dave", fourth, "x"]);
        assert_eq!(out.len(), 5);
        assert!(out[0].1.ends_with(" MODE #c +ooo bob carol dave\r\n"), "{out:?}");
    }
    assert!(listed(&mut s, "@dave"));
    assert!(listed(&mut s, "erin"));
    // Flags need no param and are not limited; repeats are one change.
    let flags = "+".to_string() + &"nt".repeat(100);
    let out = say(&mut s, 1, "MODE", &["#c", &flags]);
    assert!(out[0].1.ends_with(" MODE #c +nt\r\n"), "{out:?}");
}

#[test]
fn cwe20_mode_params_are_read_in_order_and_only_changes_are_announced() {
    let mut s = two_in_a_channel();
    let out = say(&mut s, 1, "MODE", &["#c", "+kl-l+o", "sesame", "0010", "bob"]);
    assert!(out[0].1.ends_with(" MODE #c +kl-l+o sesame 10 bob\r\n"), "{out:?}");
    assert_eq!(modes(&mut s), "+k");
    assert!(listed(&mut s, "@bob"));
    // Letters before any sign are `+`; only the last word on a flag counts.
    let out = say(&mut s, 1, "MODE", &["#c", "t+i-i+i"]);
    assert!(out[0].1.ends_with(" MODE #c +ti\r\n"), "{out:?}");
    assert_eq!(modes(&mut s), "+ikt");
    // Nothing to change: nothing said.
    for params in [vec!["#c", "+"], vec!["#c", "-b", "never"]] {
        assert!(say(&mut s, 1, "MODE", &params).is_empty(), "{params:?}");
    }
    // Too long to announce: nothing changes.
    let request = "-".to_string() + &"t".repeat(490);
    only_to(&mut s, 1, "MODE", &["#c", &request], " 417 ");
    assert_eq!(modes(&mut s), "+ikt");
}

/// A short request can still make a line that does not fit, once our prefix is
/// on it and its masks are completed.
#[test]
fn cwe400_a_mode_change_too_long_to_announce_changes_nothing() {
    let mut s = server();
    s.on_connect(ConnId(1), &"h".repeat(MAX_HOST_BYTES));
    say(&mut s, 1, "NICK", &["alice"]);
    say(&mut s, 1, "USER", &[&"u".repeat(MAX_USERNAME_BYTES), "0", "*", "r"]);
    say(&mut s, 1, "JOIN", &["#c"]);
    let masks: Vec<String> = (0..3).map(|i| i.to_string().repeat(120)).collect();
    let params = ["#c", "+tbbb", &masks[0], &masks[1], &masks[2]];
    only_to(&mut s, 1, "MODE", &params, " 417 ");
    assert_eq!(modes(&mut s), "+");
    // Neither mask was stored: removing one announces nothing.
    assert!(say(&mut s, 1, "MODE", &["#c", "-b", &masks[0]]).is_empty());
}

#[test]
fn cwe20_an_unknown_mode_letter_is_472_and_changes_nothing() {
    let mut s = two_in_a_channel();
    for (request, letter) in [("+tx", "x"), ("+t1", "1"), ("x", "x"), ("+t x", "*"), ("-:", "*"),
                              ("+t\u{e9}", "\u{e9}")] {
        let needle = format!(" 472 alice {letter} :is unknown mode char to me for #c");
        only_to(&mut s, 1, "MODE", &["#c", request], &needle);
    }
    assert_eq!(modes(&mut s), "+");
}

#[test]
fn cwe20_a_missing_mode_param_is_461_and_changes_nothing() {
    let mut s = two_in_a_channel();
    for params in [vec!["#c", ""], vec!["#c", "+to"], vec!["#c", "+tv"], vec!["#c", "+tk"],
                   vec!["#c", "-k"], vec!["#c", "+tl"], vec!["#c", "+tb"], vec!["#c", "-b"],
                   vec!["#c", "+ob", "bob"]] {
        only_to(&mut s, 1, "MODE", &params, " 461 alice MODE ");
    }
    assert_eq!(modes(&mut s), "+");
}

#[test]
fn cwe20_bad_keys_limits_and_masks_are_696_and_change_nothing() {
    let mut s = two_in_a_channel();
    let long_key = "k".repeat(MAX_CHANNEL_KEY_BYTES + 1);
    let over = (MAX_CHANNEL_LIMIT + 1).to_string();
    let long_mask = "m".repeat(MAX_BAN_MASK_BYTES);
    for (letter, arg) in [
        ("k", "two words"), ("k", "a,b"), ("k", ":x"), ("k", ""), ("k", "\u{e9}"), ("k", "a\tb"),
        ("k", long_key.as_str()), ("l", "0"), ("l", "-1"), ("l", "+5"), ("l", "ten"), ("l", ""),
        ("l", "99999999999999999999999"), ("l", over.as_str()), ("b", "two words"),
        ("b", long_mask.as_str()),
    ] {
        let request = format!("+t{letter}");
        only_to(&mut s, 1, "MODE", &["#c", &request, arg], &format!(" 696 alice #c {letter} "));
    }
    assert_eq!(modes(&mut s), "+");
    // At each bound it is accepted.
    let key = "k".repeat(MAX_CHANNEL_KEY_BYTES);
    let max = MAX_CHANNEL_LIMIT.to_string();
    let mask = "m".repeat(MAX_BAN_MASK_BYTES - "!*@*".len());
    assert_eq!(say(&mut s, 1, "MODE", &["#c", "+klb", &key, &max, &mask]).len(), 2);
}

#[test]
fn cwe770_the_ban_list_is_bounded_and_evicts_nothing() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    for i in 0..MAX_CHANNEL_BANS {
        assert_eq!(say(&mut s, 1, "MODE", &["#c", "+b", &format!("u{i}")]).len(), 2);
    }
    only_to(&mut s, 1, "MODE", &["#c", "+tb", "carol"], " 478 alice #c b ");
    assert_eq!(modes(&mut s), "+", "the whole command is refused");
    assert!(joins(&mut s, 3, "#c"));
    // A mask already there is no new entry; removing one makes room.
    assert!(say(&mut s, 1, "MODE", &["#c", "+b", "U0!*@*"]).is_empty());
    let out = say(&mut s, 1, "MODE", &["#c", "-b+b", "u0", "dave"]);
    assert!(out[0].1.ends_with(" MODE #c -b+b u0!*@* dave!*@*\r\n"), "{out:?}");
}

#[test]
fn cwe863_a_banned_client_cannot_join() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    // Matched ignoring case, against `nick!user@host`.
    let out = say(&mut s, 1, "MODE", &["#c", "+b", "*!CAR?L@10.0.*"]);
    assert!(out[0].1.ends_with(" MODE #c +b *!car?l@10.0.*\r\n"), "{out:?}");
    only_to(&mut s, 3, "JOIN", &["#C"], " 474 carol #c ");
    assert_eq!(modes(&mut s), "+", "`b` is not a channel flag");
    say(&mut s, 1, "MODE", &["#c", "-b", "*!car?l@10.0.*"]);
    assert!(joins(&mut s, 3, "#c"));
}

/// RFC 2811 §4.3.1: an operator's invitation gets a banned user in, and no
/// further.
#[test]
fn cwe863_an_operators_invite_lifts_a_ban_on_join_but_not_on_speech() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    say(&mut s, 1, "MODE", &["#c", "+b", "carol"]);
    only_to(&mut s, 3, "JOIN", &["#c"], " 474 ");
    say(&mut s, 1, "INVITE", &["carol", "#c"]);
    assert!(joins(&mut s, 3, "#c"));
    cannot_send(&mut s, 3, "#c");
    say(&mut s, 1, "MODE", &["#c", "+v", "carol"]);
    assert_eq!(say(&mut s, 3, "PRIVMSG", &["#c", "hi"]).len(), 2);
    // The invitation is used up: the ban holds again after leaving.
    say(&mut s, 3, "PART", &["#c"]);
    only_to(&mut s, 3, "JOIN", &["#c"], " 474 ");
}

#[test]
fn cwe863_a_newer_ban_drops_the_invitations_it_matches() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    join(&mut s, 4, "dave");
    say(&mut s, 1, "MODE", &["#c", "+i"]);
    say(&mut s, 1, "INVITE", &["carol", "#c"]);
    say(&mut s, 1, "INVITE", &["dave", "#c"]);
    say(&mut s, 1, "MODE", &["#c", "+b", "CAR*!*@10.0.*"]);
    only_to(&mut s, 3, "JOIN", &["#c"], " 474 ");
    // The guest the ban does not match keeps the invitation.
    assert!(joins(&mut s, 4, "#c"));
    // A fresh invitation, issued after the ban, lifts it.
    say(&mut s, 1, "INVITE", &["carol", "#c"]);
    assert!(joins(&mut s, 3, "#c"));
}

#[test]
fn cwe20_a_channel_name_cannot_hold_a_comma() {
    let mut s = two_in_a_channel();
    only_to(&mut s, 1, "INVITE", &["bob", "#a,b"], " 403 alice #a,b ");
}

#[test]
fn cwe862_a_members_invite_does_not_lift_a_ban() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    say(&mut s, 1, "MODE", &["#c", "+b", "carol"]);
    assert_eq!(say(&mut s, 2, "INVITE", &["carol", "#c"]).len(), 2);
    only_to(&mut s, 3, "JOIN", &["#c"], " 474 ");
}

#[test]
fn cwe20_an_unregistered_connection_is_no_such_nick() {
    let mut s = two_in_a_channel();
    s.on_connect(ConnId(9), "10.0.0.9");
    say(&mut s, 9, "NICK", &["ghost"]);
    only_to(&mut s, 1, "PRIVMSG", &["GHOST", "hi"], " 401 alice GHOST ");
    only_to(&mut s, 1, "WHOIS", &["ghost"], " 401 alice ghost ");
    assert!(say(&mut s, 1, "NOTICE", &["ghost", "hi"]).is_empty());
    // The nick is still taken, and works once registration finishes.
    only_to(&mut s, 2, "NICK", &["ghost"], " 433 ");
    say(&mut s, 9, "USER", &["g", "0", "*", "G"]);
    assert_eq!(say(&mut s, 1, "PRIVMSG", &["ghost", "hi"]).len(), 1);
    assert!(has(&say(&mut s, 1, "WHOIS", &["ghost"]), 1, " 311 "));
}

#[test]
fn cwe20_a_channel_name_cannot_hold_bel() {
    let mut s = two_in_a_channel();
    only_to(&mut s, 1, "JOIN", &["#a\x07b"], " 403 ");
    only_to(&mut s, 1, "INVITE", &["bob", "#a\x07b"], " 403 ");
    let list = say(&mut s, 1, "LIST", &[]);
    assert!(list.iter().all(|(_, l)| !l.contains('\x07')), "{list:?}");
}

#[test]
fn cwe863_a_keyed_channel_needs_the_key() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    say(&mut s, 1, "MODE", &["#c", "+k", "Sesame"]);
    let query = say(&mut s, 3, "MODE", &["#c"]);
    assert!(query[0].1.ends_with(" 324 carol #c +k\r\n"), "the key is not shown");
    for params in [vec!["#c"], vec!["#c", "sesame"], vec!["#c", ""]] {
        only_to(&mut s, 3, "JOIN", &params, " 475 carol #c ");
    }
    say(&mut s, 1, "INVITE", &["carol", "#c"]);
    only_to(&mut s, 3, "JOIN", &["#c"], " 475 ");
    let out = say(&mut s, 3, "JOIN", &["#c", "Sesame"]);
    assert!(has(&out, 3, " 366 "), "{out:?}");
    // `-k` hides the word that was typed.
    let out = say(&mut s, 1, "MODE", &["#c", "-k", "Sesame"]);
    assert!(out[0].1.ends_with(" MODE #c -k *\r\n"), "{out:?}");
    join(&mut s, 4, "dave");
    assert!(joins(&mut s, 4, "#c"));
}

#[test]
fn cwe20_join_keys_pair_with_channels_by_position() {
    let mut s = two_in_a_channel();
    say(&mut s, 1, "MODE", &["#c", "+k", "one"]);
    say(&mut s, 1, "JOIN", &["#d"]);
    say(&mut s, 1, "MODE", &["#d", "+k", "two"]);
    join(&mut s, 3, "carol");
    let out = say(&mut s, 3, "JOIN", &["#d,,#c", "two,junk,one"]);
    assert_eq!(out.iter().filter(|(_, l)| l.contains(" 366 ")).count(), 2, "{out:?}");
}

#[test]
fn cwe863_a_full_channel_refuses_join() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    say(&mut s, 1, "MODE", &["#c", "+l", "2"]);
    only_to(&mut s, 3, "JOIN", &["#c"], " 471 carol #c ");
    say(&mut s, 1, "INVITE", &["carol", "#c"]);
    only_to(&mut s, 3, "JOIN", &["#c"], " 471 ");
    say(&mut s, 1, "MODE", &["#c", "+l", "3"]);
    assert!(joins(&mut s, 3, "#c"));
    say(&mut s, 1, "MODE", &["#c", "-l"]);
    join(&mut s, 4, "dave");
    assert!(joins(&mut s, 4, "#c"));
}

/// `PRIVMSG` gets `404` and `NOTICE` nothing; neither reaches the channel.
fn cannot_send(s: &mut IRCServer, id: u64, channel: &str) {
    only_to(s, id, "PRIVMSG", &[channel, "hi"], " 404 ");
    assert!(say(s, id, "NOTICE", &[channel, "hi"]).is_empty());
}

#[test]
fn cwe863_a_banned_user_cannot_speak_unless_voiced_or_operator() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    say(&mut s, 1, "MODE", &["#c", "+bbb", "bob", "carol", "alice"]);
    // A banned member, and a banned outsider on a channel without `+n`.
    cannot_send(&mut s, 2, "#c");
    cannot_send(&mut s, 3, "#C");
    // The operator is exempt, though banned.
    assert_eq!(say(&mut s, 1, "PRIVMSG", &["#c", "hi"]).len(), 1);
    // Leaving does not lift it.
    say(&mut s, 2, "PART", &["#c"]);
    cannot_send(&mut s, 2, "#c");
    say(&mut s, 1, "MODE", &["#c", "-b", "bob"]);
    assert_eq!(say(&mut s, 2, "PRIVMSG", &["#c", "hi"]).len(), 1);
    // Voice exempts too.
    assert!(joins(&mut s, 2, "#c"));
    say(&mut s, 1, "MODE", &["#c", "+b", "bob"]);
    cannot_send(&mut s, 2, "#c");
    say(&mut s, 1, "MODE", &["#c", "+v", "bob"]);
    assert_eq!(say(&mut s, 2, "PRIVMSG", &["#c", "hi"]).len(), 1);
    assert_eq!(say(&mut s, 2, "NOTICE", &["#c", "hi"]).len(), 1);
}

#[test]
fn cwe862_members_can_list_the_bans_and_others_cannot() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    let end = ":irc.test 368 bob #c :End of channel ban list\r\n";
    assert_eq!(say(&mut s, 2, "MODE", &["#c", "+b"]), vec![(2, end.to_string())]);
    say(&mut s, 1, "MODE", &["#c", "+bb", "Eve", "*!*@evil"]);
    for query in ["+b", "b"] {
        assert_eq!(
            say(&mut s, 2, "MODE", &["#C", query]),
            vec![
                (2, ":irc.test 367 bob #c eve!*@*\r\n".to_string()),
                (2, ":irc.test 367 bob #c *!*@evil\r\n".to_string()),
                (2, end.to_string()),
            ]
        );
    }
    only_to(&mut s, 3, "MODE", &["#c", "+b"], " 442 carol #c ");
    only_to(&mut s, 3, "MODE", &["#none", "+b"], " 403 carol #none ");
    // Without operator status it is only a query.
    only_to(&mut s, 2, "MODE", &["#c", "+b", "x"], " 482 ");
}

#[test]
fn cwe770_the_ban_list_reply_is_bounded_and_every_line_fits() {
    let mut s = two_in_a_channel();
    for i in 0..MAX_CHANNEL_BANS + 5 {
        let mask = format!("{i:0>width$}", width = MAX_BAN_MASK_BYTES - "!*@*".len());
        say(&mut s, 1, "MODE", &["#c", "+b", &mask]);
    }
    let out = say(&mut s, 2, "MODE", &["#c", "+b"]);
    assert_eq!(out.len(), MAX_CHANNEL_BANS + 1);
}

/// Every way a `NOTICE` can be refused: the sender hears nothing and nothing
/// is relayed.
#[test]
fn cwe406_a_notice_is_never_answered() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    say(&mut s, 1, "JOIN", &["#n"]);
    say(&mut s, 1, "JOIN", &["#m"]);
    say(&mut s, 1, "JOIN", &["#b"]);
    say(&mut s, 1, "MODE", &["#n", "+n"]);
    say(&mut s, 1, "MODE", &["#m", "+m"]);
    say(&mut s, 1, "MODE", &["#b", "+b", "carol"]);
    let long = "x".repeat(490);
    let cases: Vec<Vec<&str>> = vec![
        vec![],                    // no recipient
        vec!["bob"],               // no text
        vec!["bob", ""],           // empty text
        vec!["#c"],                // no text to a channel
        vec!["nobody", "hi"],      // no such nick
        vec!["two words", "hi"],   // unusable nick
        vec!["#none", "hi"],       // no such channel
        vec!["&none", "hi"],
        vec!["bob", &long],        // too long to relay
        vec!["#c", &long],
        vec!["#n", "hi"],          // +n
        vec!["#m", "hi"],          // +m
        vec!["#b", "hi"],          // banned
        vec!["bob", "a\rb"],       // forbidden bytes
        vec!["bob", "a\nb"],
        vec!["bo\0b", "hi"],
    ];
    for params in cases {
        let out = say(&mut s, 3, "NOTICE", &params);
        assert!(out.is_empty(), "{params:?}: {out:?}");
    }
    // A sender that has not registered.
    s.on_connect(ConnId(9), "10.0.0.9");
    assert!(say(&mut s, 9, "NOTICE", &["bob", "hi"]).is_empty());
    // A good one still arrives, and an away target does not answer it.
    say(&mut s, 2, "AWAY", &["gone"]);
    assert_eq!(
        say(&mut s, 3, "NOTICE", &["bob", "hi"]),
        vec![(2, ":carol!carol@10.0.0.1 NOTICE bob hi\r\n".to_string())]
    );
}

#[test]
fn cwe863_no_external_messages_blocks_non_members() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    assert_eq!(say(&mut s, 3, "PRIVMSG", &["#c", "hi"]).len(), 2);
    say(&mut s, 1, "MODE", &["#c", "+n"]);
    cannot_send(&mut s, 3, "#C");
    assert_eq!(say(&mut s, 2, "PRIVMSG", &["#c", "hi"]).len(), 1);
    assert_eq!(say(&mut s, 2, "NOTICE", &["#c", "hi"]).len(), 1);
}

#[test]
fn cwe863_a_moderated_channel_needs_voice_or_operator() {
    let mut s = two_in_a_channel();
    join(&mut s, 3, "carol");
    say(&mut s, 1, "MODE", &["#c", "+m"]);
    cannot_send(&mut s, 2, "#c");
    cannot_send(&mut s, 3, "#c");
    assert_eq!(say(&mut s, 1, "PRIVMSG", &["#c", "hi"]).len(), 1);
    say(&mut s, 1, "MODE", &["#c", "+v", "bob"]);
    assert_eq!(say(&mut s, 2, "PRIVMSG", &["#c", "hi"]).len(), 1);
}

#[test]
fn cwe20_channel_names_need_a_prefix_and_both_prefixes_are_channels() {
    let mut s = two_in_a_channel();
    for name in ["c", "0", "+c", "!c"] {
        only_to(&mut s, 1, "JOIN", &[name], " 403 ");
        only_to(&mut s, 1, "INVITE", &["bob", name], " 403 ");
    }
    say(&mut s, 1, "JOIN", &["&loc"]);
    only_to(&mut s, 2, "MODE", &["&loc", "+i"], " 442 bob &loc ");
    say(&mut s, 1, "MODE", &["&LOC", "+int"]);
    only_to(&mut s, 2, "JOIN", &["&loc"], " 473 bob &loc ");
    cannot_send(&mut s, 2, "&loc");
    let who = say(&mut s, 1, "WHO", &["&loc"]);
    assert!(has(&who, 1, " 352 alice &loc "), "{who:?}");
}

#[test]
fn cwe862_on_a_topic_protected_channel_only_an_operator_sets_it() {
    let mut s = two_in_a_channel();
    // Without `+t` any member may.
    assert_eq!(say(&mut s, 2, "TOPIC", &["#c", "from bob"]).len(), 2);
    say(&mut s, 1, "MODE", &["#c", "+t"]);
    only_to(&mut s, 2, "TOPIC", &["#c", "again"], " 482 bob #c ");
    only_to(&mut s, 2, "TOPIC", &["#c", ""], " 482 bob #c ");
    only_to(&mut s, 2, "TOPIC", &["#c"], "from bob");
    assert_eq!(say(&mut s, 1, "TOPIC", &["#c", "from alice"]).len(), 2);
    say(&mut s, 1, "MODE", &["#c", "+o", "bob"]);
    assert_eq!(say(&mut s, 2, "TOPIC", &["#c", "again"]).len(), 2);
    join(&mut s, 3, "carol");
    only_to(&mut s, 3, "TOPIC", &["#c", "x"], " 442 ");
}

/// A leading colon is part of the value, not something to strip.
#[test]
fn cwe20_leading_colons_in_trailing_text_are_preserved() {
    let mut s = two_in_a_channel();
    say(&mut s, 1, "TOPIC", &["#c", ":smile:"]);
    assert!(has(&say(&mut s, 2, "TOPIC", &["#c"]), 2, " #c ::smile:"));
}

#[test]
fn cwe20_invalid_names_get_an_error_numeric_that_can_be_written() {
    let long = "z".repeat(600);
    for bad in ["two words", ":colon", "", long.as_str()] {
        let mut s = two_in_a_channel();
        for (command, params, numeric) in [
            ("NICK", vec![bad], " 432 "),
            ("JOIN", vec![bad], " 403 "),
            ("INVITE", vec!["bob", bad], " 403 "),
            ("INVITE", vec![bad, "#c"], " 401 "),
            ("WHOIS", vec![bad], " 401 "),
            ("PRIVMSG", vec![bad, "x"], " 401 "),
            ("PART", vec![bad], " 442 "),
            ("TOPIC", vec![bad], " 403 "),
            ("KICK", vec![bad, "bob"], " 403 "),
            ("KICK", vec!["#c", bad], " 441 "),
            ("NAMES", vec![bad], " 366 "),
            ("WHO", vec![bad], " 315 "),
        ] {
            let out = say(&mut s, 1, command, &params);
            assert!(
                out.iter().any(|(c, l)| *c == 1 && l.contains(numeric)),
                "{command} {bad:?}: {out:?}"
            );
        }
        say(&mut s, 1, bad, &[]);
        say(&mut s, 1, "MODE", &[bad, "+i"]);
    }
    let mut s = two_in_a_channel();
    assert!(has(&say(&mut s, 1, "PRIVMSG", &["#none", "x"]), 1, " 403 "));
    assert!(has(&say(&mut s, 1, "MODE", &["a b", "+i"]), 1, " 401 "));
}

#[test]
fn cwe20_username_and_realname_limits() {
    for username in ["", "a b", ":x", &"u".repeat(MAX_USERNAME_BYTES + 1)] {
        let mut s = server();
        s.on_connect(ConnId(1), "h");
        say(&mut s, 1, "NICK", &["alice"]);
        let out = say(&mut s, 1, "USER", &[username, "0", "*", "r"]);
        assert!(out[0].1.contains("Registration refused"), "{out:?}");
        assert!(has(&say(&mut s, 1, "JOIN", &["#c"]), 1, " 451 "));
    }
    let mut s = server();
    s.on_connect(ConnId(1), "h");
    say(&mut s, 1, "NICK", &["alice"]);
    let real = "r".repeat(MAX_REALNAME_BYTES + 1);
    assert!(has(&say(&mut s, 1, "USER", &["u", "0", "*", &real]), 1, " 417 "));
    let welcome = say(&mut s, 1, "USER", &["u", "0", "*", &real[1..]]);
    assert!(has(&welcome, 1, " 001 "));
}

#[test]
fn cwe20_ipv6_hosts_do_not_break_replies() {
    let mut s = server();
    s.on_connect(ConnId(1), "::1");
    say(&mut s, 1, "NICK", &["alice"]);
    say(&mut s, 1, "USER", &["a", "0", "*", "A"]);
    assert!(has(&say(&mut s, 1, "WHOIS", &["alice"]), 1, " 0::1 "));
    assert!(has(&say(&mut s, 1, "WHO", &[]), 1, " 0::1 "));
}

#[test]
fn cwe20_a_host_that_cannot_be_written_is_recorded_as_unknown() {
    for host in ["", "a b", "a\r\nb", &"h".repeat(MAX_HOST_BYTES + 1)] {
        let mut s = server();
        s.on_connect(ConnId(1), host);
        say(&mut s, 1, "NICK", &["alice"]);
        say(&mut s, 1, "USER", &["a", "0", "*", "A"]);
        assert!(has(&say(&mut s, 1, "WHOIS", &["alice"]), 1, " unknown "), "{host:?}");
    }
}

#[test]
fn cwe400_long_member_and_channel_lists_are_split_not_dropped() {
    let mut s = server();
    let nicks: Vec<String> = (0..80).map(|i| format!("user{i:05}")).collect();
    for (i, nick) in nicks.iter().enumerate() {
        join(&mut s, i as u64 + 1, nick);
        say(&mut s, i as u64 + 1, "JOIN", &["#big"]);
    }
    let names = say(&mut s, 1, "NAMES", &["#big"]);
    let listed: String = names.iter().filter(|(_, l)| l.contains(" 353 ")).map(|(_, l)| l.as_str()).collect();
    assert!(names.len() > 2);
    assert!(nicks.iter().all(|n| listed.contains(n.as_str())));

    let channels: Vec<String> = (0..30).map(|i| format!("#{i:040}")).collect();
    for channel in &channels {
        say(&mut s, 1, "JOIN", &[channel]);
    }
    let whois = say(&mut s, 2, "WHOIS", &[&nicks[0]]);
    let listed: String = whois.iter().filter(|(_, l)| l.contains(" 319 ")).map(|(_, l)| l.as_str()).collect();
    assert!(channels.iter().all(|c| listed.contains(c.as_str())));
}

#[test]
fn cwe400_mode_letters_stay_bounded() {
    let mut s = two_in_a_channel();
    // Every letter there is, over and over: the reply holds only the flags.
    for _ in 0..3 {
        say(&mut s, 1, "MODE", &["#c", &"+nmti".repeat(90)]);
    }
    assert!(has(&say(&mut s, 1, "MODE", &["#c"]), 1, "+imnt\r\n"));
}

// ── Fuzz-style property ──────────────────────────────────────────────────────

/// Random hostile traffic: whatever arrives, every response can be written.
#[test]
fn cwe93_property_every_response_to_random_input_is_writable() {
    let long = "L".repeat(480);
    let atoms = [
        "alice", "bob", "#c", "#d,#e", "a b", ":x", "", "a\rb", "x\0", "+nt", "-n", "\u{2028}",
        long.as_str(), "secret", "+i", "+o", "-o+v", "+oookl", "+k", "+b", "-b", "+l", "2", "&d",
        "+mn", "*!*@*",
    ];
    let commands = [
        "NICK", "USER", "CAP", "PASS", "JOIN", "PART", "PRIVMSG", "NOTICE", "NAMES", "LIST",
        "TOPIC", "KICK", "INVITE", "MODE", "PING", "PONG", "AWAY", "WHOIS", "WHO", "OPER",
        "BOGUS", "QUIT",
    ];
    let mut seed = 0x22884_u64;
    let mut next = move |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % bound as u64) as usize
    };
    let mut s = two_in_a_channel();
    for _ in 0..40_000 {
        let id = 1 + next(3) as u64;
        // QUIT and disconnects are rare so that state accumulates.
        let rare = usize::from(next(20) != 0);
        let command = commands[next(commands.len() - rare)];
        let params: Vec<&str> = (0..next(5)).map(|_| atoms[next(atoms.len())]).collect();
        say(&mut s, id, command, &params);
        if next(200) == 0 {
            for response in s.on_disconnect(ConnId(id)) {
                assert!(serialize(&response.msg).is_ok());
            }
        }
        if next(50) == 0 {
            join(&mut s, id, ["alice", "bob", "carol"][id as usize - 1]);
        }
    }
}
