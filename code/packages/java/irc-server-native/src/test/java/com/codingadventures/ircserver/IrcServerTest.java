package com.codingadventures.ircserver;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.nio.charset.StandardCharsets;

/**
 * End-to-end tests: start the real Rust IRC engine on an ephemeral port and
 * drive live IRC clients over real TCP sockets.
 *
 * <p>The suite runs on test-bootstrap's L0 runner (no JUnit). The native
 * library is required: a missing cdylib makes every case fail rather than skip.
 */
public final class IrcServerTest {

    private IrcServerTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "reportsEphemeralBoundAddress", IrcServerTest::reportsEphemeralBoundAddress);
        add(suite, "registrationAndPing", IrcServerTest::registrationAndPing);
        add(suite, "privmsgBroadcastsBetweenClients", IrcServerTest::privmsgBroadcastsBetweenClients);
        add(suite, "runningFlipsAfterServe", IrcServerTest::runningFlipsAfterServe);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Throwable t) {
                return Verdict.fail(FailureIds.PANIC, t.toString());
            }
        });
    }

    private static Socket connect(int port) throws IOException {
        Socket sock = new Socket();
        sock.connect(new InetSocketAddress("127.0.0.1", port), 2000);
        sock.setSoTimeout(300);
        return sock;
    }

    private static String recvUntil(Socket sock, String needle) throws IOException {
        long deadline = System.currentTimeMillis() + 5000;
        StringBuilder buf = new StringBuilder();
        byte[] chunk = new byte[4096];
        InputStream in = sock.getInputStream();
        while (System.currentTimeMillis() < deadline) {
            try {
                int n = in.read(chunk);
                if (n < 0) {
                    break;
                }
                buf.append(new String(chunk, 0, n, StandardCharsets.UTF_8));
                if (buf.indexOf(needle) >= 0) {
                    break;
                }
            } catch (java.net.SocketTimeoutException e) {
                // keep polling until the deadline
            }
        }
        return buf.toString();
    }

    private static void send(Socket sock, String line) throws IOException {
        OutputStream out = sock.getOutputStream();
        out.write(line.getBytes(StandardCharsets.UTF_8));
        out.flush();
    }

    private static void register(Socket sock, String nick) throws IOException {
        send(sock, "NICK " + nick + "\r\nUSER " + nick + " 0 * :" + nick + "\r\n");
        String welcome = recvUntil(sock, "001");
        expect(welcome.contains("001")).toBeTrue();
    }

    static void reportsEphemeralBoundAddress() {
        try (IrcServer server = IrcServer.builder().port(0).build()) {
            expect(server.localHost()).toBe("127.0.0.1");
            expect(server.localPort()).toBeGreaterThan(0);
        }
    }

    static void registrationAndPing() throws IOException, InterruptedException {
        try (IrcServer server = IrcServer.builder().port(0).serverName("irc.test").build()) {
            server.serveBackground();
            Thread.sleep(100);
            try (Socket alice = connect(server.localPort())) {
                register(alice, "alice");
                send(alice, "PING :liveness\r\n");
                String pong = recvUntil(alice, "PONG");
                expect(pong.contains("PONG")).toBeTrue();
            }
            server.stop();
        }
    }

    static void privmsgBroadcastsBetweenClients() throws IOException, InterruptedException {
        try (IrcServer server = IrcServer.builder().port(0).serverName("irc.test").build()) {
            server.serveBackground();
            Thread.sleep(100);
            try (Socket alice = connect(server.localPort());
                 Socket bob = connect(server.localPort())) {
                register(alice, "alice");
                register(bob, "bob");
                send(alice, "JOIN #test\r\n");
                send(bob, "JOIN #test\r\n");
                recvUntil(alice, "JOIN");
                recvUntil(bob, "JOIN");

                // Alice speaks; Bob (a different connection) must receive it —
                // this exercises the Rust engine's in-process mailbox fan-out.
                send(alice, "PRIVMSG #test :hello bob\r\n");
                String received = recvUntil(bob, "hello bob");
                expect(received.contains("PRIVMSG") && received.contains("hello bob")).toBeTrue();
            }
            server.stop();
        }
    }

    static void runningFlipsAfterServe() throws InterruptedException {
        try (IrcServer server = IrcServer.builder().port(0).build()) {
            expect(server.running()).toBeFalse();
            server.serveBackground();
            long deadline = System.currentTimeMillis() + 5000;
            while (!server.running() && System.currentTimeMillis() < deadline) {
                Thread.sleep(10);
            }
            expect(server.running()).toBeTrue();
            server.stop();
        }
    }
}
