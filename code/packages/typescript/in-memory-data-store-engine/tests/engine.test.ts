import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { array, bulkString, errorValue, integer, simpleString } from "@coding-adventures/resp-protocol";
import {
  DataStoreEngine,
  Database,
  SortedSet,
  Store,
  createDataStoreEngine,
  entryValueType,
  isMutatingCommand,
  stringEntry,
} from "../src/index.js";

describe("in-memory-data-store-engine", () => {
  it("executes string commands", () => {
    const engine = new DataStoreEngine();
    expect(engine.execute(["PING"])).toEqual(simpleString("PONG"));
    expect(engine.execute(["PING", "hi"])).toEqual(bulkString("hi"));
    expect(engine.execute(["PING", "a", "b"]).kind).toBe("error");
    expect(engine.execute(["SET", "counter", "1"])).toEqual(simpleString("OK"));
    expect(engine.execute(["GET", "counter"])).toEqual(bulkString("1"));
    expect(engine.execute(["INCR", "counter"])).toEqual(integer(2));
    expect(engine.execute(["DECR", "counter"])).toEqual(integer(1));
    expect(engine.execute(["INCRBY", "counter", "4"])).toEqual(integer(5));
    expect(engine.execute(["DECRBY", "counter", "2"])).toEqual(integer(3));
    expect(engine.execute(["APPEND", "counter", "0"])).toEqual(integer(2));
    expect(engine.execute(["GET", "counter"])).toEqual(bulkString("30"));
  });

  it("handles SET options, DEL, EXISTS, TYPE, RENAME, and string errors", () => {
    const engine = new DataStoreEngine();
    expect(engine.execute(["SET", "k", "v1", "NX"])).toEqual(simpleString("OK"));
    expect(engine.execute(["SET", "k", "v2", "NX"])).toEqual(bulkString(null));
    expect(engine.execute(["SET", "k", "v2", "XX"])).toEqual(simpleString("OK"));
    expect(engine.execute(["SET", "missing", "v", "XX"])).toEqual(bulkString(null));
    expect(engine.execute(["SET", "k", "v", "EX", "10"])).toEqual(simpleString("OK"));
    expect(engine.execute(["SET", "k", "v", "PX", "5000"])).toEqual(simpleString("OK"));
    expect(engine.execute(["SET", "k", "v", "NX", "XX"]).kind).toBe("error");
    expect(engine.execute(["SET", "k", "v", "EX", "bad"]).kind).toBe("error");
    expect(engine.execute(["SET", "k", "v", "PX", "bad"]).kind).toBe("error");
    expect(engine.execute(["SET", "k", "v", "BOGUS"]).kind).toBe("error");
    expect(engine.execute(["SET", "onlykey"]).kind).toBe("error");

    expect(engine.execute(["TYPE", "k"])).toEqual(simpleString("string"));
    expect(engine.execute(["TYPE", "missing"])).toEqual(simpleString("none"));
    expect(engine.execute(["EXISTS", "k", "missing"])).toEqual(integer(1));
    expect(engine.execute(["RENAME", "k", "k2"])).toEqual(simpleString("OK"));
    expect(engine.execute(["GET", "k"])).toEqual(bulkString(null));
    expect(engine.execute(["GET", "k2"])).toEqual(bulkString("v"));
    expect(engine.execute(["RENAME", "nope", "dst"]).kind).toBe("error");
    expect(engine.execute(["DEL", "k2", "nope"])).toEqual(integer(1));

    expect(engine.execute(["SET", "text", "abc"])).toEqual(simpleString("OK"));
    expect(engine.execute(["INCR", "text"]).kind).toBe("error");
    expect(engine.execute(["INCRBY", "text", "bad"]).kind).toBe("error");
    expect(engine.execute(["DECRBY", "text", "bad"]).kind).toBe("error");
    expect(engine.execute(["SET", "max", String(Number.MAX_SAFE_INTEGER)])).toEqual(simpleString("OK"));
    expect(engine.execute(["INCR", "max"]).kind).toBe("error");

    expect(engine.execute(["GET"]).kind).toBe("error");
    expect(engine.execute(["DEL"]).kind).toBe("error");
    expect(engine.execute(["EXISTS"]).kind).toBe("error");
    expect(engine.execute(["TYPE"]).kind).toBe("error");
    expect(engine.execute(["RENAME", "a"]).kind).toBe("error");
    expect(engine.execute(["INCR"]).kind).toBe("error");
    expect(engine.execute(["DECR"]).kind).toBe("error");
    expect(engine.execute(["INCRBY", "a"]).kind).toBe("error");
    expect(engine.execute(["DECRBY", "a"]).kind).toBe("error");
    expect(engine.execute(["APPEND", "a"]).kind).toBe("error");
    expect(engine.execute(["APPEND", "newkey", "hi"])).toEqual(integer(2));
  });

  it("handles hash commands and error cases", () => {
    const engine = new DataStoreEngine();
    expect(engine.execute(["HGET", "h", "f"])).toEqual(bulkString(null));
    expect(engine.execute(["HGETALL", "h"])).toEqual(array([]));
    expect(engine.execute(["HLEN", "h"])).toEqual(integer(0));
    expect(engine.execute(["HEXISTS", "h", "f"])).toEqual(integer(0));
    expect(engine.execute(["HKEYS", "h"])).toEqual(array([]));
    expect(engine.execute(["HVALS", "h"])).toEqual(array([]));
    expect(engine.execute(["HDEL", "h", "f"])).toEqual(integer(0));

    expect(engine.execute(["HSET", "h", "b", "2", "a", "1"])).toEqual(integer(2));
    expect(engine.execute(["HSET", "h", "a", "10"])).toEqual(integer(0));
    expect(engine.execute(["HGET", "h", "a"])).toEqual(bulkString("10"));
    expect(engine.execute(["HLEN", "h"])).toEqual(integer(2));
    expect(engine.execute(["HEXISTS", "h", "a"])).toEqual(integer(1));
    expect(engine.execute(["HKEYS", "h"])).toEqual(array([bulkString("a"), bulkString("b")]));
    expect(engine.execute(["HVALS", "h"])).toEqual(array([bulkString("10"), bulkString("2")]));
    expect(engine.execute(["HGETALL", "h"])).toEqual(
      array([bulkString("a"), bulkString("10"), bulkString("b"), bulkString("2")]),
    );
    expect(engine.execute(["HDEL", "h", "a", "missing"])).toEqual(integer(1));
    expect(engine.execute(["HDEL", "h", "b"])).toEqual(integer(1));
    expect(engine.execute(["EXISTS", "h"])).toEqual(integer(0));

    engine.execute(["SET", "str", "val"]);
    expect(engine.execute(["HGET", "str", "f"]).kind).toBe("error");
    expect(engine.execute(["HDEL", "str", "f"]).kind).toBe("error");
    expect(engine.execute(["HGETALL", "str"]).kind).toBe("error");
    expect(engine.execute(["HLEN", "str"]).kind).toBe("error");
    expect(engine.execute(["HEXISTS", "str", "f"]).kind).toBe("error");
    expect(engine.execute(["HKEYS", "str"]).kind).toBe("error");
    expect(engine.execute(["HVALS", "str"]).kind).toBe("error");
    expect(engine.execute(["HSET", "h", "f"]).kind).toBe("error");
    expect(engine.execute(["HGET", "h"]).kind).toBe("error");
    expect(engine.execute(["HDEL", "h"]).kind).toBe("error");
    expect(engine.execute(["HGETALL"]).kind).toBe("error");
    expect(engine.execute(["HLEN"]).kind).toBe("error");
    expect(engine.execute(["HEXISTS", "h"]).kind).toBe("error");
    expect(engine.execute(["HKEYS"]).kind).toBe("error");
    expect(engine.execute(["HVALS"]).kind).toBe("error");
  });

  it("handles list commands and error cases", () => {
    const engine = new DataStoreEngine();
    expect(engine.execute(["LPOP", "l"])).toEqual(bulkString(null));
    expect(engine.execute(["RPOP", "l"])).toEqual(bulkString(null));
    expect(engine.execute(["LLEN", "l"])).toEqual(integer(0));
    expect(engine.execute(["LRANGE", "l", "0", "-1"])).toEqual(array([]));
    expect(engine.execute(["LINDEX", "l", "0"])).toEqual(bulkString(null));

    expect(engine.execute(["LPUSH", "l", "a", "b"])).toEqual(integer(2));
    expect(engine.execute(["RPUSH", "l", "c"])).toEqual(integer(3));
    expect(engine.execute(["LLEN", "l"])).toEqual(integer(3));
    expect(engine.execute(["LRANGE", "l", "0", "-1"])).toEqual(
      array([bulkString("b"), bulkString("a"), bulkString("c")]),
    );
    expect(engine.execute(["LRANGE", "l", "5", "10"])).toEqual(array([]));
    expect(engine.execute(["LINDEX", "l", "1"])).toEqual(bulkString("a"));
    expect(engine.execute(["LINDEX", "l", "-1"])).toEqual(bulkString("c"));
    expect(engine.execute(["LINDEX", "l", "99"])).toEqual(bulkString(null));
    expect(engine.execute(["LPOP", "l"])).toEqual(bulkString("b"));
    expect(engine.execute(["RPOP", "l"])).toEqual(bulkString("c"));
    expect(engine.execute(["RPOP", "l"])).toEqual(bulkString("a"));
    expect(engine.execute(["EXISTS", "l"])).toEqual(integer(0));

    engine.execute(["SET", "str", "val"]);
    expect(engine.execute(["LPOP", "str"]).kind).toBe("error");
    expect(engine.execute(["RPOP", "str"]).kind).toBe("error");
    expect(engine.execute(["LLEN", "str"]).kind).toBe("error");
    expect(engine.execute(["LRANGE", "str", "0", "1"]).kind).toBe("error");
    expect(engine.execute(["LINDEX", "str", "0"]).kind).toBe("error");
    expect(engine.execute(["LPUSH", "l"]).kind).toBe("error");
    expect(engine.execute(["RPUSH", "l"]).kind).toBe("error");
    expect(engine.execute(["LPOP"]).kind).toBe("error");
    expect(engine.execute(["RPOP"]).kind).toBe("error");
    expect(engine.execute(["LLEN"]).kind).toBe("error");
    expect(engine.execute(["LRANGE", "l", "0"]).kind).toBe("error");
    expect(engine.execute(["LRANGE", "l", "bad", "1"]).kind).toBe("error");
    expect(engine.execute(["LINDEX", "l"]).kind).toBe("error");
    expect(engine.execute(["LINDEX", "l", "bad"]).kind).toBe("error");
  });

  it("handles set commands and error cases", () => {
    const engine = new DataStoreEngine();
    expect(engine.execute(["SREM", "s1", "x"])).toEqual(integer(0));
    expect(engine.execute(["SISMEMBER", "s1", "x"])).toEqual(integer(0));
    expect(engine.execute(["SMEMBERS", "s1"])).toEqual(array([]));
    expect(engine.execute(["SCARD", "s1"])).toEqual(integer(0));

    expect(engine.execute(["SADD", "s1", "a", "b", "b"])).toEqual(integer(2));
    expect(engine.execute(["SADD", "s2", "b", "c"])).toEqual(integer(2));
    expect(engine.execute(["SISMEMBER", "s1", "a"])).toEqual(integer(1));
    expect(engine.execute(["SCARD", "s1"])).toEqual(integer(2));
    expect(engine.execute(["SMEMBERS", "s1"])).toEqual(array([bulkString("a"), bulkString("b")]));
    expect(engine.execute(["SUNION", "s1", "s2", "missing"])).toEqual(
      array([bulkString("a"), bulkString("b"), bulkString("c")]),
    );
    expect(engine.execute(["SINTER", "s1", "s2"])).toEqual(array([bulkString("b")]));
    expect(engine.execute(["SDIFF", "s1", "s2"])).toEqual(array([bulkString("a")]));
    expect(engine.execute(["SREM", "s1", "a"])).toEqual(integer(1));
    expect(engine.execute(["SREM", "s1", "b"])).toEqual(integer(1));
    expect(engine.execute(["EXISTS", "s1"])).toEqual(integer(0));

    engine.execute(["SET", "str", "val"]);
    expect(engine.execute(["SREM", "str", "a"]).kind).toBe("error");
    expect(engine.execute(["SISMEMBER", "str", "a"]).kind).toBe("error");
    expect(engine.execute(["SMEMBERS", "str"]).kind).toBe("error");
    expect(engine.execute(["SCARD", "str"]).kind).toBe("error");
    expect(engine.execute(["SUNION", "str"]).kind).toBe("error");
    expect(engine.execute(["SINTER", "str"]).kind).toBe("error");
    expect(engine.execute(["SDIFF", "str"]).kind).toBe("error");
    expect(engine.execute(["SADD", "s"]).kind).toBe("error");
    expect(engine.execute(["SREM", "s"]).kind).toBe("error");
    expect(engine.execute(["SISMEMBER", "s"]).kind).toBe("error");
    expect(engine.execute(["SMEMBERS"]).kind).toBe("error");
    expect(engine.execute(["SCARD"]).kind).toBe("error");
    expect(engine.execute(["SUNION"]).kind).toBe("error");
    expect(engine.execute(["SINTER"]).kind).toBe("error");
    expect(engine.execute(["SDIFF"]).kind).toBe("error");
  });

  it("handles sorted set and HLL commands", () => {
    const engine = new DataStoreEngine();
    expect(engine.execute(["ZRANGE", "z", "0", "-1"])).toEqual(array([]));
    expect(engine.execute(["ZRANGEBYSCORE", "z", "0", "10"])).toEqual(array([]));
    expect(engine.execute(["ZRANK", "z", "a"])).toEqual(bulkString(null));
    expect(engine.execute(["ZSCORE", "z", "a"])).toEqual(bulkString(null));
    expect(engine.execute(["ZCARD", "z"])).toEqual(integer(0));
    expect(engine.execute(["ZREM", "z", "a"])).toEqual(integer(0));

    expect(engine.execute(["ZADD", "z", "2", "bob", "1", "alice", "2", "cara"])).toEqual(integer(3));
    expect(engine.execute(["ZADD", "z", "3", "alice"])).toEqual(integer(0));
    expect(engine.execute(["ZCARD", "z"])).toEqual(integer(3));
    expect(engine.execute(["ZRANK", "z", "bob"])).toEqual(integer(0));
    expect(engine.execute(["ZRANK", "z", "missing"])).toEqual(bulkString(null));
    expect(engine.execute(["ZSCORE", "z", "alice"])).toEqual(bulkString("3"));
    expect(engine.execute(["ZSCORE", "z", "missing"])).toEqual(bulkString(null));
    expect(engine.execute(["ZRANGE", "z", "0", "-1", "WITHSCORES"])).toEqual(
      array([
        bulkString("bob"),
        bulkString("2"),
        bulkString("cara"),
        bulkString("2"),
        bulkString("alice"),
        bulkString("3"),
      ]),
    );
    expect(engine.execute(["ZRANGE", "z", "5", "9"])).toEqual(array([]));
    expect(engine.execute(["ZRANGEBYSCORE", "z", "2", "2", "WITHSCORES"])).toEqual(
      array([bulkString("bob"), bulkString("2"), bulkString("cara"), bulkString("2")]),
    );
    expect(engine.execute(["ZREM", "z", "bob", "cara", "alice"])).toEqual(integer(3));
    expect(engine.execute(["EXISTS", "z"])).toEqual(integer(0));

    const directZ = SortedSet.new();
    expect(directZ.rangeByIndex(0, 1)).toEqual([]);
    expect(() => directZ.insert(Number.NaN, "bad")).toThrow();
    expect(() => directZ.rangeByScore(Number.NaN, 1)).toThrow();
    expect(directZ.remove("absent")).toBe(false);

    expect(engine.execute(["PFADD", "h1", "a", "b"])).toEqual(integer(1));
    expect(engine.execute(["PFADD", "h1", "a"])).toEqual(integer(0));
    expect(engine.execute(["PFADD", "h2", "c"])).toEqual(integer(1));
    expect(engine.execute(["PFCOUNT", "h1", "h2", "missing"]).kind).toBe("integer");
    expect(engine.execute(["PFMERGE", "h3", "h1", "h2", "missing"])).toEqual(simpleString("OK"));
    expect(engine.execute(["PFCOUNT", "h3"]).kind).toBe("integer");

    engine.execute(["SET", "str", "val"]);
    expect(engine.execute(["ZADD", "z", "bad", "m"]).kind).toBe("error");
    expect(engine.execute(["ZRANGE", "str", "0", "1"]).kind).toBe("error");
    expect(engine.execute(["ZRANGEBYSCORE", "str", "0", "1"]).kind).toBe("error");
    expect(engine.execute(["ZRANK", "str", "a"]).kind).toBe("error");
    expect(engine.execute(["ZSCORE", "str", "a"]).kind).toBe("error");
    expect(engine.execute(["ZCARD", "str"]).kind).toBe("error");
    expect(engine.execute(["ZREM", "str", "a"]).kind).toBe("error");
    expect(engine.execute(["PFCOUNT", "str"]).kind).toBe("error");
    expect(engine.execute(["PFMERGE", "dst", "str"]).kind).toBe("error");
    expect(engine.execute(["ZADD", "z", "1"]).kind).toBe("error");
    expect(engine.execute(["ZRANGE", "z", "0"]).kind).toBe("error");
    expect(engine.execute(["ZRANGE", "z", "bad", "1"]).kind).toBe("error");
    expect(engine.execute(["ZRANGEBYSCORE", "z", "0"]).kind).toBe("error");
    expect(engine.execute(["ZRANGEBYSCORE", "z", "bad", "1"]).kind).toBe("error");
    expect(engine.execute(["ZRANK", "z"]).kind).toBe("error");
    expect(engine.execute(["ZSCORE", "z"]).kind).toBe("error");
    expect(engine.execute(["ZCARD"]).kind).toBe("error");
    expect(engine.execute(["ZREM", "z"]).kind).toBe("error");
    expect(engine.execute(["PFADD", "h"]).kind).toBe("error");
    expect(engine.execute(["PFCOUNT"]).kind).toBe("error");
    expect(engine.execute(["PFMERGE", "h"]).kind).toBe("error");
  });

  it("supports keyspace, expiry, DB selection, and store helpers", () => {
    const engine = createDataStoreEngine();
    engine.execute(["SET", "temp", "1"]);
    engine.execute(["SET", "perm", "2"]);
    expect(engine.execute(["TTL", "missing"])).toEqual(integer(-2));
    expect(engine.execute(["TTL", "perm"])).toEqual(integer(-1));
    expect(engine.execute(["EXPIRE", "temp", "10"])).toEqual(integer(1));
    expect(engine.execute(["EXPIRE", "missing", "10"])).toEqual(integer(0));
    expect(engine.execute(["TTL", "temp"]).kind).toBe("integer");
    expect(engine.execute(["PTTL", "temp"]).kind).toBe("integer");
    expect(engine.execute(["PERSIST", "temp"])).toEqual(integer(1));
    expect(engine.execute(["PERSIST", "temp"])).toEqual(integer(0));
    expect(engine.execute(["EXPIREAT", "temp", String(Math.floor(Date.now() / 1000) + 60)])).toEqual(integer(1));
    expect(engine.execute(["EXPIRE", "temp", "-1"])).toEqual(integer(1));
    expect(engine.execute(["EXISTS", "temp"])).toEqual(integer(0));

    expect(engine.execute(["KEYS", "p*m"])).toEqual(array([bulkString("perm")]));
    expect(engine.execute(["KEYS", "p?rm"])).toEqual(array([bulkString("perm")]));
    expect(engine.execute(["KEYS", "none"])).toEqual(array([]));
    expect(engine.execute(["INFO"]).kind).toBe("bulk-string");
    expect(engine.execute(["DBSIZE"])).toEqual(integer(1));
    expect(engine.execute(["SELECT", "1"])).toEqual(simpleString("OK"));
    expect(engine.execute(["DBSIZE"])).toEqual(integer(0));
    expect(engine.execute(["SELECT", "99"]).kind).toBe("error");
    expect(engine.execute(["SELECT", "bad"]).kind).toBe("error");
    expect(engine.execute(["SELECT"]).kind).toBe("error");
    expect(engine.execute(["FLUSHDB"])).toEqual(simpleString("OK"));
    expect(engine.execute(["FLUSHALL"])).toEqual(simpleString("OK"));

    expect(engine.execute(["EXPIRE", "a"]).kind).toBe("error");
    expect(engine.execute(["EXPIRE", "a", "bad"]).kind).toBe("error");
    expect(engine.execute(["EXPIREAT", "a"]).kind).toBe("error");
    expect(engine.execute(["EXPIREAT", "a", "bad"]).kind).toBe("error");
    expect(engine.execute(["TTL"]).kind).toBe("error");
    expect(engine.execute(["PTTL"]).kind).toBe("error");
    expect(engine.execute(["PERSIST"]).kind).toBe("error");
    expect(engine.execute(["FLUSHDB", "x"]).kind).toBe("error");
    expect(engine.execute(["FLUSHALL", "x"]).kind).toBe("error");
    expect(engine.execute(["DBSIZE", "x"]).kind).toBe("error");
    expect(engine.execute(["INFO", "x"]).kind).toBe("error");
    expect(engine.execute(["KEYS"]).kind).toBe("error");

    const expiredStore = Store.empty()
      .set("past", stringEntry("1", Date.now() - 1000))
      .set("future", stringEntry("2", Date.now() + 60_000));
    expect(expiredStore.activeExpire().exists("past")).toBe(false);
    expect(expiredStore.activeExpireAll().exists("future")).toBe(true);
    expect(expiredStore.expireLazy().exists("future")).toBe(true);
    expect(Database.empty().clear().dbsize()).toBe(0);
    expect(entryValueType({ kind: "string", value: "x" })).toBe("string");
  });

  it("supports modules, command objects, and mutating classification", () => {
    const engine = new DataStoreEngine(Store.empty());
    engine.registerModule({
      register(target) {
        target.registerCommand("CUSTOM", (store, args) => [store, simpleString(args[0] ?? "OK")]);
      },
    });
    expect(engine.executeCommand({ name: "CUSTOM", args: ["YES"] })).toEqual(simpleString("YES"));
    expect(engine.executeParts(["ECHO", "hello"])).toEqual(bulkString("hello"));
    expect(engine.execute([]).kind).toBe("error");
    expect(engine.execute(["NOPE"])).toEqual(errorValue("ERR unknown command 'NOPE'"));

    engine.reset(Store.empty().set("alpha", stringEntry("1")));
    expect(engine.store.exists("alpha")).toBe(true);
    expect(isMutatingCommand("SET")).toBe(true);
    expect(isMutatingCommand("GET")).toBe(false);
  });
});
