using System.Text;
using System.Text.Json.Nodes;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.JsonRpc.Tests;

public static class JsonRpcTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        suite.Add("ParsesRequestsNotificationsAndResponses", _ => { ParsesRequestsNotificationsAndResponses(); return Verdict.Pass; });
        suite.Add("ParsesErrorResponsesAndReportsInvalidMessages", _ => { ParsesErrorResponsesAndReportsInvalidMessages(); return Verdict.Pass; });
        suite.Add("ConvertsMessagesToWireObjects", _ => { ConvertsMessagesToWireObjects(); return Verdict.Pass; });
        suite.Add("ReaderHandlesFramingAndEof", _ => { ReaderHandlesFramingAndEof(); return Verdict.Pass; });
        suite.Add("ReaderReportsMalformedFrames", _ => { ReaderReportsMalformedFrames(); return Verdict.Pass; });
        suite.Add("WriterProducesContentLengthFrames", _ => { WriterProducesContentLengthFrames(); return Verdict.Pass; });
        suite.Add("RoundTripsMessagesThroughWriterAndReader", _ => { RoundTripsMessagesThroughWriterAndReader(); return Verdict.Pass; });
        suite.Add("ServerDispatchesRequestsAndNotifications", _ => { ServerDispatchesRequestsAndNotifications(); return Verdict.Pass; });
        suite.Add("ServerHandlesErrors", _ => { ServerHandlesErrors(); return Verdict.Pass; });
        suite.Add("ServerSendsParseErrorsAndIgnoresResponses", _ => { ServerSendsParseErrorsAndIgnoresResponses(); return Verdict.Pass; });
        return RunMain.Run(suite, args);
    }

    private static void ParsesRequestsNotificationsAndResponses()
    {
        var request = ExpectType<Request>(JsonRpc.ParseMessage("""{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"x":1}}"""));
        Expect(request.Id!.GetValue<int>()).ToBe(1);
        Expect(request.Method).ToBe("initialize");
        Expect(request.Params!["x"]!.GetValue<int>()).ToBe(1);

        var notification = ExpectType<Notification>(JsonRpc.ParseMessage("""{"jsonrpc":"2.0","method":"exit"}"""));
        Expect(notification.Method).ToBe("exit");
        Expect(notification.Params).ToBeNull();

        var response = ExpectType<Response>(JsonRpc.ParseMessage("""{"jsonrpc":"2.0","id":"abc","result":{"ok":true}}"""));
        Expect(response.Id!.GetValue<string>()).ToBe("abc");
        Expect(response.Result!["ok"]!.GetValue<bool>()).ToBeTrue();
    }

    private static void ParsesErrorResponsesAndReportsInvalidMessages()
    {
        var response = ExpectType<Response>(JsonRpc.ParseMessage("""{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"Method not found","data":"hover"}}"""));
        Expect(response.Error).ToNotBeNull();
        Expect(response.Error!.Code).ToBe(JsonRpc.MethodNotFound);
        Expect(response.Error.Data!.GetValue<string>()).ToBe("hover");

        ExpectRpcError(JsonRpc.ParseError, () => JsonRpc.ParseMessage("{not json}"));
        ExpectRpcError(JsonRpc.InvalidRequest, () => JsonRpc.ParseMessage("""[{"jsonrpc":"2.0"}]"""));
        ExpectRpcError(JsonRpc.InvalidRequest, () => JsonRpc.ParseMessage("""{"jsonrpc":"1.0","method":"x"}"""));
        ExpectRpcError(JsonRpc.InvalidRequest, () => JsonRpc.ParseMessage("""{"jsonrpc":"2.0","id":null,"method":"x"}"""));
        ExpectRpcError(JsonRpc.InvalidRequest, () => JsonRpc.ParseMessage("""{"jsonrpc":"2.0","id":1,"error":"bad"}"""));
        ExpectRpcError(JsonRpc.InvalidRequest, () => JsonRpc.ParseMessage("""{"jsonrpc":"2.0","id":1,"error":{"code":"oops","message":"bad"}}"""));
    }

    private static void ConvertsMessagesToWireObjects()
    {
        var request = JsonRpc.MessageToNode(new Request(JsonValue.Create(1)!, "foo", new JsonObject { ["a"] = 1 }));
        Expect(request["jsonrpc"]!.GetValue<string>()).ToBe("2.0");
        Expect(request["method"]!.GetValue<string>()).ToBe("foo");
        Expect(request["params"]!["a"]!.GetValue<int>()).ToBe(1);

        var notification = JsonRpc.MessageToNode(new Notification("exit"));
        Expect(notification.ContainsKey("id")).ToBeFalse();
        Expect(notification.ContainsKey("params")).ToBeFalse();

        var error = JsonRpc.MessageToNode(new Response(JsonValue.Create("id")!, Error: new ResponseError(JsonRpc.InvalidParams, "Bad", JsonValue.Create("detail"))));
        Expect(error["error"]!["code"]!.GetValue<int>()).ToBe(JsonRpc.InvalidParams);
        Expect(error["error"]!["data"]!.GetValue<string>()).ToBe("detail");

        var success = JsonRpc.MessageToNode(new Response(JsonValue.Create(2)!, Result: null));
        Expect(success.ContainsKey("result")).ToBeTrue();
    }

    private static void ReaderHandlesFramingAndEof()
    {
        var raw1 = """{"jsonrpc":"2.0","id":1,"method":"foo"}""";
        var raw2 = """{"jsonrpc":"2.0","method":"bar"}""";
        using var stream = new MemoryStream(Frame(raw1).Concat(Frame(raw2)).ToArray());
        var reader = new MessageReader(stream);

        ExpectType<Request>(reader.ReadMessage());
        ExpectType<Notification>(reader.ReadMessage());
        Expect(reader.ReadMessage()).ToBeNull();

        using var rawStream = new MemoryStream(Frame(raw1, "Content-Type: application/vscode-jsonrpc; charset=utf-8\r\n"));
        Expect(new MessageReader(rawStream).ReadRaw()).ToBe(raw1);
    }

    private static void ReaderReportsMalformedFrames()
    {
        ExpectRpcError(JsonRpc.ParseError, () => new MessageReader(new MemoryStream(Encoding.ASCII.GetBytes("Content-Type: text/plain\r\n\r\nhello"))).ReadMessage());
        ExpectRpcError(JsonRpc.ParseError, () => new MessageReader(new MemoryStream(Encoding.ASCII.GetBytes("Content-Length: nope\r\n\r\n{}"))).ReadMessage());
        ExpectRpcError(JsonRpc.ParseError, () => new MessageReader(new MemoryStream(Encoding.ASCII.GetBytes("Content-Length: -1\r\n\r\n"))).ReadMessage());
        ExpectRpcError(JsonRpc.ParseError, () => new MessageReader(new MemoryStream(Encoding.ASCII.GetBytes("Content-Length: 10\r\n\r\nshort"))).ReadMessage());
        ExpectRpcError(JsonRpc.ParseError, () => new MessageReader(new MemoryStream(Encoding.ASCII.GetBytes("Content-Length: 1\r\n\r\n\xFF"))).ReadMessage());
    }

    private static void WriterProducesContentLengthFrames()
    {
        using var stream = new MemoryStream();
        var writer = new MessageWriter(stream);
        writer.WriteMessage(new Request(JsonValue.Create(1)!, "ping", new JsonObject { ["text"] = "日本語" }));

        var data = stream.ToArray();
        var separator = IndexOf(data, Encoding.ASCII.GetBytes("\r\n\r\n"));
        Expect(separator).ToBeGreaterThan(0);
        var header = Encoding.ASCII.GetString(data[..separator]);
        var payload = data[(separator + 4)..];
        var declared = int.Parse(header.Split(':')[1].Trim());

        Expect(payload.Length).ToBe(declared);
        Expect(Encoding.UTF8.GetString(payload)).ToContain("日本語");
    }

    private static void RoundTripsMessagesThroughWriterAndReader()
    {
        using var stream = new MemoryStream();
        var writer = new MessageWriter(stream);
        writer.WriteMessage(new Notification("initialized", new JsonObject { ["ok"] = true }));
        stream.Position = 0;

        var recovered = ExpectType<Notification>(new MessageReader(stream).ReadMessage());
        Expect(recovered.Method).ToBe("initialized");
        Expect(recovered.Params!["ok"]!.GetValue<bool>()).ToBeTrue();
    }

    private static void ServerDispatchesRequestsAndNotifications()
    {
        var input = Frame("""{"jsonrpc":"2.0","id":1,"method":"add","params":{"a":1,"b":2}}""")
            .Concat(Frame("""{"jsonrpc":"2.0","method":"ping","params":{"seen":true}}"""))
            .ToArray();
        using var inStream = new MemoryStream(input);
        using var outStream = new MemoryStream();
        var notified = false;

        new Server(inStream, outStream)
            .OnRequest("add", (_, p) => JsonValue.Create(p!["a"]!.GetValue<int>() + p["b"]!.GetValue<int>()))
            .OnNotification("ping", p => notified = p!["seen"]!.GetValue<bool>())
            .Serve();

        Expect(notified).ToBeTrue();
        outStream.Position = 0;
        var response = ExpectType<Response>(new MessageReader(outStream).ReadMessage());
        Expect(response.Result!.GetValue<int>()).ToBe(3);
    }

    private static void ServerHandlesErrors()
    {
        var input = Frame("""{"jsonrpc":"2.0","id":1,"method":"unknown"}""")
            .Concat(Frame("""{"jsonrpc":"2.0","id":2,"method":"bad"}"""))
            .Concat(Frame("""{"jsonrpc":"2.0","id":3,"method":"boom"}"""))
            .Concat(Frame("""{"jsonrpc":"2.0","method":"missing"}"""))
            .ToArray();
        using var inStream = new MemoryStream(input);
        using var outStream = new MemoryStream();

        new Server(inStream, outStream)
            .OnRequest("bad", (_, _) => new ResponseError(JsonRpc.InvalidParams, "Bad params"))
            .OnRequest("boom", (_, _) => throw new InvalidOperationException("boom"))
            .Serve();

        outStream.Position = 0;
        var reader = new MessageReader(outStream);
        Expect(ExpectType<Response>(reader.ReadMessage()).Error!.Code).ToBe(JsonRpc.MethodNotFound);
        Expect(ExpectType<Response>(reader.ReadMessage()).Error!.Code).ToBe(JsonRpc.InvalidParams);
        Expect(ExpectType<Response>(reader.ReadMessage()).Error!.Code).ToBe(JsonRpc.InternalError);
        Expect(reader.ReadMessage()).ToBeNull();
    }

    private static void ServerSendsParseErrorsAndIgnoresResponses()
    {
        var input = Frame("NOT JSON")
            .Concat(Frame("""{"jsonrpc":"2.0","id":1,"result":42}"""))
            .ToArray();
        using var inStream = new MemoryStream(input);
        using var outStream = new MemoryStream();

        new Server(inStream, outStream).Serve();

        outStream.Position = 0;
        var response = ExpectType<Response>(new MessageReader(outStream).ReadMessage());
        Expect(response.Error!.Code).ToBe(JsonRpc.ParseError);
        Expect(new MessageReader(outStream).ReadMessage()).ToBeNull();
    }

    private static T ExpectType<T>(object? value)
    {
        Expect(value).ToBeInstanceOf<T>();
        return (T)value!;
    }

    private static void ExpectRpcError(int code, Action action)
    {
        JsonRpcException? caught = null;
        try
        {
            action();
        }
        catch (JsonRpcException ex)
        {
            caught = ex;
        }

        Expect(caught).ToNotBeNull();
        Expect(caught!.Code).ToBe(code);
    }

    private static byte[] Frame(string json, string extraHeader = "")
    {
        var payload = Encoding.UTF8.GetBytes(json);
        return Encoding.ASCII.GetBytes($"Content-Length: {payload.Length}\r\n{extraHeader}\r\n")
            .Concat(payload)
            .ToArray();
    }

    private static int IndexOf(byte[] haystack, byte[] needle)
    {
        for (var i = 0; i <= haystack.Length - needle.Length; i++)
        {
            if (haystack.AsSpan(i, needle.Length).SequenceEqual(needle))
            {
                return i;
            }
        }

        return -1;
    }
}
