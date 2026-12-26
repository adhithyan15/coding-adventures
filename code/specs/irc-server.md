# irc-server — IRC State Machine

## Overview

`irc-server` is the IRC state machine. It tracks connected clients, registered nicks, channels,
and channel membership. It receives `Message` values from the network layer (via `irc-proto`)
and returns lists of `(ConnId, Message)` pairs describing what to send to which connection.

This package has **no I/O**. It does not know what sockets are. It does not read or write bytes.
It is a pure state machine that transforms events into responses. The `ircd` program is
responsible for driving it: reading from the network, calling the server methods, and writing the
returned messages back to the appropriate connections.

`irc-server` depends only on `irc-proto` (for the `Message` type). No other dependencies.

---

## Layer Position

```
ircd (program)    ← drives the event loop; calls server methods, sends responses
     ↓
irc-server        ← THIS PACKAGE: IRC state machine
     ↓
irc-proto         ← Message type; parse() and serialize()
```

The `ircd` program sits above `irc-server` in the call stack: it calls `on_connect`,
`on_message`, and `on_disconnect`, then takes the returned messages and hands them to the
network layer to write. `irc-server` never calls out to anything.

---

## Concepts

### Connection Lifecycle

A TCP connection goes through these phases:

```
TCP connect → on_connect() called
    → client must send NICK then USER (in any order)
    → once both received: registration complete → welcome sequence sent
    → normal operation: JOIN, PART, PRIVMSG, etc.
TCP close  → on_disconnect() called → server cleans up client state
```

Clients that send any command other than `NICK`, `USER`, `CAP`, or `QUIT` before completing
registration receive `451 ERR_NOTREGISTERED`.

### Nick Registration Handshake

```
Client → NICK alice
Client → USER alice 0 * :Alice Smith
Server → :irc.local 001 alice :Welcome to the IRC Network, alice!
Server → :irc.local 002 alice :Your host is irc.local, running version 1.0
Server → :irc.local 003 alice :This server was created today
Server → :irc.local 004 alice irc.local 1.0 o o
Server → :irc.local 375 alice :- irc.local Message of the Day -
Server → :irc.local 372 alice :- Welcome to this IRC server.
Server → :irc.local 376 alice :End of /MOTD command.
```

NICK and USER can arrive in either order. Registration completes when both have been received.

### Channel Lifecycle

- A channel is created implicitly when the first user JOINs it.
- The first user to join a channel becomes a channel operator (`@` prefix in NAMES).
- A channel is destroyed when its last member PARTs or QUITs.
- Channel names must start with `#` or `&` (`&` is for local channels; `#` is the
  standard). Every command treats the two alike. A name may not contain a
  space, a comma or BEL (`0x07`) (RFC 2811 §2.1).

### Casemapping

Nicks, channel names and ban masks are compared after Unicode lowercasing
(Rust `to_lowercase`), applied the same way everywhere. This is a **deliberate
deviation** from RFC 1459 / RFC 2812 §2.2 casemapping, which also treats
`{}|^` as the lower case of `[]\~`: here those are different characters.

### Unregistered connections

A connection that has not completed `NICK` + `USER` holds its nick (nobody else
can take it) but is nobody yet: `PRIVMSG`, `WHOIS` and `INVITE` answer
`401 ERR_NOSUCHNICK` for it, and a `NOTICE` to it is dropped.

### Operator Model

- The first user to join a channel is granted operator status (`mode +o`).
- Operators can KICK users and set channel MODE. Any member can use INVITE,
  except on an invite-only (`+i`) channel, where only operators can.
- Server operators (OPER command) have global privileges.

---

## State Model

```python
from __future__ import annotations

from dataclasses import dataclass, field
from typing import NewType

ConnId = NewType('ConnId', int)


@dataclass
class Client:
    """Represents a connected client, registered or not."""
    id: ConnId
    nick: str | None = None          # None until NICK received
    username: str | None = None      # None until USER received
    realname: str | None = None      # None until USER received
    hostname: str = "unknown"        # set from peer address at connect time
    registered: bool = False         # True after both NICK and USER received
    channels: set[str] = field(default_factory=set)   # channel names (lowercase)
    away_message: str | None = None  # set by AWAY, cleared by AWAY with no args
    is_oper: bool = False            # set by OPER command


@dataclass
class ChannelMember:
    """A client's membership in a channel, including their mode flags."""
    client: Client
    is_operator: bool = False        # +o
    has_voice: bool = False          # +v


@dataclass
class Channel:
    """A named chat room."""
    name: str                        # always lowercase; includes '#'
    topic: str = ""
    members: dict[ConnId, ChannelMember] = field(default_factory=dict)
    modes: set[str] = field(default_factory=set)   # channel mode flags (e.g. 'n', 't', 'm')
    key: str | None = None                          # +k
    limit: int | None = None                        # +l
    invite_list: set[str] = field(default_factory=set)  # lowercase nicks invited by an operator
    ban_list: list[str] = field(default_factory=list)   # ban masks


@dataclass
class ServerState:
    """The complete mutable state of an IRC server."""
    server_name: str
    version: str
    motd: list[str]
    clients: dict[ConnId, Client] = field(default_factory=dict)
    nicks: dict[str, ConnId] = field(default_factory=dict)     # lowercase nick → ConnId
    channels: dict[str, Channel] = field(default_factory=dict) # lowercase name → Channel
    oper_password: str = ""
```

---

## Public API

```python
from __future__ import annotations

from typing import Protocol
from irc_proto import Message


Response = tuple[ConnId, Message]


class Handler(Protocol):
    """The interface that irc-server exposes to the ircd program.

    Each method returns a list of (ConnId, Message) pairs.
    The ircd program serializes each Message and sends it to the corresponding ConnId.
    """

    def on_connect(self, conn_id: ConnId, host: str) -> list[Response]:
        """Called when a new TCP connection is established.

        host is the peer's IP address string (used to populate the client's hostname).
        Returns an empty list — no messages are sent until registration completes.
        """
        ...

    def on_message(self, conn_id: ConnId, msg: Message) -> list[Response]:
        """Called when a complete IRC message arrives from a client.

        Returns zero or more (ConnId, Message) pairs.
        Some commands (PRIVMSG to a channel) fan out to many ConnIds.
        Some commands (PING) return a single response to the sender.
        Some commands (QUIT) return messages to other clients and none to the sender.
        """
        ...

    def on_disconnect(self, conn_id: ConnId) -> list[Response]:
        """Called when a TCP connection closes (gracefully or not).

        Removes the client from all channels, notifies channel members,
        and cleans up the nick table. Returns QUIT notifications for channel members.
        """
        ...


class IRCServer:
    """Concrete IRC state machine. Implements Handler.

    Thread safety: IRCServer is NOT thread-safe. If the network layer uses multiple
    threads, access to IRCServer must be serialized with a lock in the ircd program.
    """

    def __init__(
        self,
        server_name: str,
        version: str = "1.0",
        motd: list[str] | None = None,
        oper_password: str = "",
    ) -> None: ...

    def on_connect(self, conn_id: ConnId, host: str) -> list[Response]: ...
    def on_message(self, conn_id: ConnId, msg: Message) -> list[Response]: ...
    def on_disconnect(self, conn_id: ConnId) -> list[Response]: ...
```

---

## Command Reference (Full RFC 1459 Set)

### Registration Commands

| Command | Params | Before Registration | Behaviour |
|---|---|---|---|
| `NICK` | `<nickname>` | Allowed | Set/change nickname. Fails with 433 if nick in use, 432 if invalid characters |
| `USER` | `<user> <mode> <unused> :<realname>` | Allowed | Set username and realname. Ignored after registration (462). |
| `PASS` | `<password>` | Allowed | Server password. Must come before NICK/USER. Not implemented in basic server. |
| `CAP` | subcommand | Allowed | Capability negotiation (IRCv3). Basic server replies `CAP * ACK :` or ignores. |
| `QUIT` | `[:<message>]` | Allowed | Disconnect. Broadcasts QUIT to all shared channels. |

### Messaging Commands

| Command | Params | Behaviour |
|---|---|---|
| `PRIVMSG` | `<target> :<text>` | Send to nick or channel. Target must exist (401/403 if not). |
| `NOTICE` | `<target> :<text>` | Like PRIVMSG but never generates a reply of any kind, errors included. |

### Channel Commands

| Command | Params | Behaviour |
|---|---|---|
| `JOIN` | `<channel>[,<channel>]` | Join one or more channels. Creates channel if new. Sends JOIN to all members. Follows with 353 NAMES and 366 ENDOFNAMES. |
| `PART` | `<channel>[,<channel>] [:<message>]` | Leave channel(s). Sends PART to all members. Destroys channel if empty. |
| `NAMES` | `[<channel>]` | List nicks in a channel (or all channels if no arg). 353 + 366. |
| `LIST` | `[<channel>]` | List channels with member counts and topics. 321 + 322 rows + 323. |
| `TOPIC` | `<channel> [:<topic>]` | Get or set channel topic. Get: 332 (topic) or 331 (no topic). Set: requires operator if +t mode. See [MODE and TOPIC](#mode-and-topic-detail). |
| `INVITE` | `<nick> <channel>` | Invite nick to channel. See [INVITE](#invite-detail). |
| `KICK` | `<channel> <nick> [:<reason>]` | Remove nick from channel. Requires operator status. Sends KICK to all. |
| `MODE` | `<target> [<modestring> [params]]` | Get or set channel/user modes. See mode table below and [MODE and TOPIC](#mode-and-topic-detail). |

### Server Commands

| Command | Params | Behaviour |
|---|---|---|
| `PING` | `:<server>` | Server or client keepalive. Server replies `PONG :<server>`. |
| `PONG` | `:<server>` | Response to PING. Clients send this; server resets their ping timer. |
| `AWAY` | `[:<message>]` | Set away message (with text) or return from away (no text). 306/305. |
| `WHO` | `[<mask>]` | List users matching mask. 352 rows + 315. |
| `WHOIS` | `<nick>` | Detail about a user. 311, 312, 319, 301 (if away), 318. |
| `OPER` | `<name> <password>` | Gain IRC operator status. 381 on success, 464 on failure. |
| `KILL` | `<nick> :<reason>` | (Oper only) Disconnect a user. |
| `WALLOPS` | `:<message>` | (Oper only) Broadcast to all opers. |

### Channel Modes

| Mode | Symbol | Meaning |
|---|---|---|
| No external messages | `+n` | Only channel members can send PRIVMSG to the channel |
| Topic protection | `+t` | Only operators can change the topic |
| Moderated | `+m` | Only voiced users (+v) and operators can speak |
| Invite only | `+i` | Only invited users can join |
| Key (password) | `+k <key>` | Joining requires the correct key |
| Limit | `+l <count>` | Maximum member count |
| Operator | `+o <nick>` | Grant/revoke operator status |
| Voice | `+v <nick>` | Grant/revoke voice in moderated channels |
| Ban | `+b <mask>` | Ban mask (nick!user@host glob) |

### User Modes

| Mode | Symbol | Meaning |
|---|---|---|
| Invisible | `+i` | User not shown in WHO unless in shared channel |
| Oper | `+o` | IRC operator (set by OPER command) |
| Wallops | `+w` | Receive WALLOPS messages |
| Away | `+a` | User is away (set implicitly by AWAY command) |

---

## Registration Flow (Detail)

```
TCP connect
    server: [internal] creates Client(id=conn_id, registered=False)
    server: [no response]

Client: NICK alice
    server: validates nick (no spaces, starts with letter or _)
    server: checks nick not in use
    server: stores client.nick = "alice"
    server: [no response yet — waiting for USER]

Client: USER alice 0 * :Alice Smith
    server: stores client.username = "alice", client.realname = "Alice Smith"
    server: client.registered = True
    server: registers nick in nicks table
    server: sends welcome sequence:
        :server 001 alice :Welcome to the IRC Network, alice!
        :server 002 alice :Your host is irc.local, running version 1.0
        :server 003 alice :This server was created <date>
        :server 004 alice irc.local 1.0 o o
        :server 251 alice :There are N users on 1 server
        :server 375 alice :- irc.local Message of the Day -
        :server 372 alice :- <motd line> -
        :server 376 alice :End of /MOTD command.
```

---

## Channel JOIN Flow (Detail)

```
Client: JOIN #general
    server: channel name must start with # or &, else 403 ERR_NOSUCHCHANNEL
    server: if channel doesn't exist:
        create Channel(name="#general")
        add client as member with is_operator=True
    server: if channel exists:
        check ban list — if matched: 474 ERR_BANNEDFROMCHAN
        check invite-only mode — if +i and not invited: 473 ERR_INVITEONLYCHAN
        check key mode — if +k and wrong key: 475 ERR_BADCHANNELKEY
        check limit mode — if +l and at limit: 471 ERR_CHANNELISFULL
        add client as member
    server: broadcasts JOIN to ALL channel members (including the joiner):
        :alice!alice@host JOIN #general    (sent to all members)
    server: sends topic (if set):
        :server 332 alice #general :Topic text    (if topic exists)
        :server 331 alice #general :No topic set  (if no topic)
    server: sends NAMES list:
        :server 353 alice = #general :@bob alice carol
        :server 366 alice #general :End of /NAMES list.
```

---

## JOIN and sending (detail)

These follow RFC 2812 §3.2.1 and §3.3 and RFC 2811 §4.

### JOIN

`JOIN <channel>[,<channel>] [<key>[,<key>]]`. Keys pair with channels by their
position in the lists. A name is refused with `403` unless it starts with `#` or
`&` and is otherwise a valid channel name.

An existing channel is checked in this order, and the first failure is the reply
for that channel:

| Check | Reply |
|---|---|
| no ban mask matches the joiner's `nick!user@host`, or the nick has an invitation | `474 ERR_BANNEDFROMCHAN` |
| `+i`: the nick has an invitation | `473 ERR_INVITEONLYCHAN` |
| `+k`: the key given equals the channel key, byte for byte | `475 ERR_BADCHANNELKEY` |
| `+l`: the channel has fewer members than the limit | `471 ERR_CHANNELISFULL` |

An invitation lifts `+i`, and also `+b`: RFC 2811 §4.3.1 lets a banned user
who carries an invitation sent by a channel operator join. (Checked against a
machine-extracted copy of the RFC, `tex2e/rfc-translater`.) Only operators'
invitations are recorded, so another member's lifts nothing. The ban itself
stays: the user who joins this way still cannot send to the channel unless
voiced or made an operator. An invitation does **not** lift `+k` or `+l`. A
refused `JOIN` keeps the invitation.

A newer ban beats an older invitation: when `MODE +b` adds a mask, the
channel's recorded invitations for nicks whose current `nick!user@host` matches
it are dropped. An operator's invitation sent after the ban lifts it as above.

### Ban masks

A mask is matched against the whole `nick!user@host`, ignoring letter case.
`*` stands for any run of characters, including none, and `?` for exactly one.
There is no escape character. Matching takes time linear in the length of the
mask plus the subject, whatever the pattern (CWE-1333).

A ban is checked on `JOIN` and again on every message to the channel (see
below). A member who is banned after joining is not removed.

### PRIVMSG and NOTICE to a channel

| Channel mode | Who is refused |
|---|---|
| `+n` | anyone who is not a member |
| `+m` | anyone who is neither a channel operator nor voiced |
| a ban mask matching the sender | anyone who is neither a channel operator nor voiced |

The ban rule (RFC 2812 `404`) covers non-members too, so that leaving the
channel does not lift it.

`PRIVMSG` gets `404 ERR_CANNOTSENDTOCHAN`.

### NOTICE never replies

A `NOTICE` must never cause an automatic reply (RFC 2812 §3.3.2). The server
sends the sender **no numeric and no server message** for any `NOTICE` it
refuses: no recipient, no text, unknown nick or channel, `+n`, `+m`, a ban, a
relayed line over 512 bytes, forbidden bytes, or a sender who has not
registered. It is dropped.

---

## INVITE (detail)

This follows RFC 2812 §3.2.7. `INVITE <nick> <channel>` is checked in this
order, and the first failure is the only reply:

| Check | Reply on failure |
|---|---|
| the inviter is registered | `451 ERR_NOTREGISTERED` |
| both params are present | `461 ERR_NEEDMOREPARAMS` |
| the channel name is valid | `403 ERR_NOSUCHCHANNEL` |
| if the channel exists, the inviter is a member | `442 ERR_NOTONCHANNEL` |
| if the channel is `+i`, the inviter is a channel operator | `482 ERR_CHANOPRIVSNEEDED` |
| the target is a registered nick (a connection still registering does not count) | `401 ERR_NOSUCHNICK` |
| the target is not already on the channel | `443 ERR_USERONCHANNEL` |
| if the invitation has to be recorded, the invite list has room | `478 ERR_BANLISTFULL` |

On success the inviter gets `341 RPL_INVITING` and the target gets the
`INVITE`. Both carry the target's nick as registered, not as typed. The channel
need not exist (RFC 2812 §3.2.7); inviting to a missing channel creates and
records nothing.

### The invite list

- An invitation is recorded only when the inviter is an operator of the
  channel. A member who is not can still send `INVITE` on a channel that is not
  `+i`, but that must not let the target in if an operator sets `+i` later.
- A recorded nick may `JOIN` the channel while it is `+i`, or while a ban mask
  matches it. Any other `JOIN` to a `+i` channel is refused with
  `473 ERR_INVITEONLYCHAN`.
- A successful `JOIN` uses the invitation up, whether or not the channel is
  `+i` at the time.
- An invitation belongs to the client that received it. It is dropped when
  that client quits, disconnects or changes to a different nick (a change of
  letter case is the same nick), so that whoever takes the nick next cannot use
  it. It is also dropped with the channel.
- A channel holds at most 50 invitations (CWE-770). When it is full a new one
  is refused with `478` and nothing is sent to the target. No entry is evicted.
  Inviting a nick already on the list succeeds. RFC 2812 has no numeric for a
  full invite list; `478` is its "channel list is full" reply.

---

## MODE and TOPIC (detail)

These follow RFC 2812 §3.2.3 and §3.2.4 and RFC 2811 §4.

### TOPIC

The channel must exist (`403`) and the sender must be a member (`442`), both to
read and to set the topic. Any member may read it. Any member may set it unless
the channel is `+t`, when only a channel operator may (`482`).

### MODE on a channel

An unknown channel gets `403`. `MODE <channel>` with nothing else is a query:
any registered client may ask, member or not, and gets `324`.

Anything further is a change. The sender must be a member (`442`) and a channel
operator (`482`), or nothing happens. The server operator status granted by
`OPER` does not stand in for either.

The form is `MODE <channel> <modestring> [<param>...]`. The mode string is read
left to right; `+` and `-` set the direction for the letters after them, and
letters before the first sign are read as `+`. Later params are used in order by
the letters that take one:

| Letter | Takes a param | Effect |
|---|---|---|
| `n`, `m`, `t`, `i` | never | set or clear the flag |
| `o` | always (a nick) | grant or revoke operator status of that member |
| `v` | always (a nick) | grant or revoke voice of that member |
| `k` | always | `+k <key>` sets or replaces the key; `-k <anything>` removes it |
| `l` | only with `+` | `+l <limit>` sets or replaces the member limit; `-l` removes it |
| `b` | always (a mask) | add the mask to, or remove it from, the ban list |

Parameter rules:

- A **key** is 1 to 23 printable ASCII characters (RFC 2812 §2.3.1) with no
  space or comma and no leading `:`.
- A **limit** is a decimal integer from 1 to 10000.
- A **ban mask** is completed to `nick!user@host` form (`bob` becomes
  `bob!*@*`, `u@h` becomes `*!u@h`, `n!u` becomes `n!u@*`), stored in lower
  case, and is then at most 127 bytes and a valid middle param. A channel holds
  at most 50 (CWE-770). Adding one that is already there, or removing one that
  is not, changes nothing.

Replies. The first of these refuses the **whole** command: no change in it is
made.

| Problem | Reply |
|---|---|
| a letter that is not in the table above | `472 ERR_UNKNOWNMODE` |
| a letter is missing its param, or the mode string is empty | `461 ERR_NEEDMOREPARAMS` |
| a key, limit or mask breaks its rule | `696 ERR_INVALIDMODEPARAM` |
| `o` or `v` does not name a member of the channel | `441 ERR_USERNOTINCHANNEL` |
| the ban list would pass 50 | `478 ERR_BANLISTFULL`; nothing is evicted |
| the `MODE` line to send would exceed 512 bytes | `417` |

`696` is not in the RFCs; it is the numeric IRC servers commonly use for this.
### The ban list

`MODE <channel> +b` (or `b`) with nothing after it is a query, not a change. A
member gets one `367 RPL_BANLIST` (`<channel> <mask>`) per mask, oldest first,
then `368 RPL_ENDOFBANLIST`; anyone else gets `442`. Operator status is not
needed. There are at most 50 lines before the `368`. `-b` with no mask, and a
`b` with no param inside a longer mode string, get `461`.

At most **3** changes that take a param are made per command (RFC 2811 / RFC
2812 §3.2.3, CWE-770). Changes past the third are **ignored without a reply**,
as is conventional; their params are not checked.

The members are sent one `MODE` line holding the changes that were made, with
nicks as registered and masks as stored. A removed key is shown as `*`. It is
not an echo of the input. If nothing was changed, nothing is sent.

The `324` query reply lists the mode letters only, so it never reveals the key
to a non-member. Bans are not a letter in it.

---

## Nick Validation Rules

A valid nickname:
- Length: 1–9 characters (RFC 1459 limit; some servers allow up to 30)
- First character: letter (`A-Z`, `a-z`) or special (`_`, `[`, `]`, `\`, `` ` ``, `^`, `{`, `}`, `|`)
- Remaining characters: any of the above, plus digits (`0-9`) and `-`
- Must not conflict with an existing nick (case-insensitive comparison)

Invalid nick → `432 ERR_ERRONEUSNICKNAME`. Nick in use → `433 ERR_NICKNAMEINUSE`.

---

## Test Strategy

Tests live in `tests/`. Coverage target: 95%+.

### Registration

- NICK then USER → welcome sequence sent; client marked registered
- USER then NICK → same result (order should not matter)
- Duplicate NICK → 433 returned; original nick unchanged
- Invalid nick characters → 432 returned
- Command before registration → 451 ERR_NOTREGISTERED
- QUIT before registration → connection cleaned up, no crash

### Channel Operations

- JOIN creates channel, sender becomes operator
- Second JOIN: sender added as non-operator; all existing members notified
- JOIN sends correct NAMES list with `@` prefix for operators
- PART removes member; remaining members notified
- PART of last member destroys channel
- PRIVMSG to channel: delivered to all members except sender
- PRIVMSG to nick: delivered to target; 401 if no such nick

### NICK Change

- Registered client changes nick: 433 if in use, else nick updated
- NICK change while in channels: all channel members receive `:old!u@h NICK new`
- Nick table updated atomically (old nick freed, new nick registered)

### Error Conditions

- PRIVMSG with no params → 411 ERR_NORECIPIENT
- PRIVMSG with no text → 412 ERR_NOTEXTTOSEND
- PRIVMSG to non-existent channel → 403 ERR_NOSUCHCHANNEL
- JOIN invalid channel name (no `#`) → 403 ERR_NOSUCHCHANNEL
- INVITE: every reply in the [INVITE](#invite-detail) table, and JOIN to a `+i`
  channel with and without an invitation (473)
- KICK non-member → 441 ERR_USERNOTINCHANNEL
- KICK without operator → 482 ERR_CHANOPRIVSNEEDED
- MODE without operator → 482 ERR_CHANOPRIVSNEEDED
- MODE change by a non-member → 442; MODE query by a non-member → 324
- MODE +o/-o/+v/-v on a member and a non-member (441); at most 3 per command
- MODE unknown letter (472), missing param (461), bad param (696), full ban list (478)
- JOIN against +b (474), +k (475), +l (471); invitation does not lift them
- PRIVMSG and NOTICE against +n, +m and a ban (404; NOTICE silent)
- MODE +b with no mask: 367/368 for members, 442 otherwise
- every NOTICE error path sends nothing
- TOPIC set on a `+t` channel without operator → 482

### Disconnect Cleanup

- Client in 3 channels disconnects → QUIT sent to all unique channel members
- Nick freed in nick table
- Client removed from all channel member lists
- Empty channels destroyed

### AWAY

- AWAY :Gone → client.away_message set; 306 RPL_NOWAWAY
- AWAY (no text) → away cleared; 305 RPL_UNAWAY
- WHOIS on away user → includes 301 RPL_AWAY with message

---

## Future Extensions

- **Server linking**: multiple servers connected as a network (RFC 2813). Requires server-to-server
  protocol and global nick/channel state propagation. Out of scope for v1.
- **IRCv3 capabilities**: SASL authentication, message tags, account tracking. Can be layered
  on top of the existing command dispatch without restructuring the state machine.
- **Persistence**: channels and their topics currently vanish when the server restarts. A future
  extension could serialize `ServerState` to disk on shutdown.
- **Rate limiting**: per-client message rate limiting to prevent flood attacks. The `Client` struct
  would gain a token bucket or sliding window counter.

---

## Amendment: engine input limits (issue #22884)

These rules apply to the Rust engine (`irc-server`, `irc-net-reactor`,
`node-bridge`), and so to every language binding built on it. Lengths are in
UTF-8 bytes.

### Configuration

`validate_settings` rejects, and the reactor's `bind` returns an invalid-input
error for:

| Setting | Limit |
|---|---|
| `server_name` | 1 to 63 bytes (RFC 2812 hostname limit), no space, CR, LF or NUL, no leading `:` |
| `motd` | at most 1000 lines; no CR, LF or NUL; each resulting `372` line fits 512 bytes for a 9-character nick |
| `oper_password` | at most 512 bytes; no CR, LF or NUL |

### Client input

Nothing is stripped or truncated. A refused message changes no server state and
the sender is told why, except for `NOTICE`, which is dropped in silence.

| Input | Limit | Reply |
|---|---|---|
| any command or param containing CR or NUL (the framer already splits on LF) | none allowed | server `NOTICE` |
| username (`USER`) | 1 to 64 bytes, usable as a middle param | `NOTICE` |
| real name (`USER`) | at most 128 bytes | `417` |
| channel name (`JOIN`, `INVITE`) | 1 to 50 bytes, starting `#` or `&`, usable as a middle param, no BEL | `403` |
| names in one `JOIN` | empty ones are skipped; the first 10 are acted on (CWE-400) | one `407` for the rest |
| topic, away text, part, kick and quit reasons | at most 300 bytes | `417` |
| `PRIVMSG`, `NOTICE`, `PING`, `MODE` whose relayed line would exceed 512 bytes | 512 with CRLF | `417` |
| `MODE` changes that take a param, in one command | 3 (CWE-770) | later ones ignored |
| channel key / limit / ban masks | 23 bytes / 10000 / 50 masks of 127 bytes | `696`, `478` |

The connecting host is not client input but is part of the client's prefix: it
is kept if it is a valid middle param of at most 63 bytes, else recorded as
`unknown`.

`417` is `ERR_INPUTTOOLONG`. An error reply that would echo a value which is not
a valid middle param of at most 50 bytes echoes `*` instead.

Replies that list many items (`353`, `319`) are split across several lines.
A connecting address that starts with `:` (for example `::1`) is written with a
leading `0` so that it is a valid middle param.

### Every legal reply fits

With every value at its limit (server name 63, nick 9, username 64, host 63,
channel 50, free text 300) the longest replies are:

| Line | Bytes |
|---|---|
| `KICK` relay | 509 |
| `TOPIC` relay | 500 |
| `PART` relay | 499 |
| `352` WHOREPLY | 468 |
| `322` LIST | 454 |
| `QUIT` relay | 448 |
| `332` | 433 |

All others are under 400. `352` sets the real name limit: it carries the server
name twice, and with a 200-byte real name it reached 540. The real name was
lowered rather than truncated in `352` (which would report a name the user did
not give) or the server name shortened (63 is the RFC hostname limit). `KICK`
names the victim as registered, not as typed, because a three-byte U+212A
lower-cases to `k` and would add 18 bytes. Relayed `PRIVMSG`, `NOTICE`, `MODE`
and `PONG` carry text with no fixed limit and are checked line by line.

### Last line of defence

A transport that gets an error from `serialize` sends nothing for that response
and records it (the reactor counts them in `rejected_responses`).

### Language bridge arrays

`node-bridge` accepts JavaScript arrays of at most 1,048,576 elements
(CWE-770). The length is checked before anything is allocated, the initial
reservation is at most 4096 elements, later growth uses fallible reservation,
and every failure is a JavaScript error. It never aborts the process. A host
may apply a smaller cap: the IRC addon accepts at most 1000 MOTD lines, and
rejects a port or connection count that is not an integer in range instead of
converting it.
