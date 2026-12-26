"""Independent reference for PBKDF2 (RFC 8018) over AES-CMAC-PRF-128 (RFC 4615).

The CMAC is OpenSSL's (EVP_MAC "CMAC", reached with ctypes); the PBKDF2 loop and
the RFC 4615 key step are written here, apart from the Rust crate. It shares no
code with the crate under test. Needs a libcrypto of OpenSSL 3 or later.

    python3 -I pbkdf2_openssl.py /path/to/libcrypto
"""
import ctypes as C
import sys

lib = C.CDLL(sys.argv[1])


class Param(C.Structure):
    _fields_ = [("key", C.c_char_p), ("type", C.c_uint), ("data", C.c_void_p),
                ("size", C.c_size_t), ("ret", C.c_size_t)]


lib.EVP_MAC_fetch.restype = C.c_void_p
lib.EVP_MAC_CTX_new.restype = C.c_void_p
lib.EVP_MAC_CTX_new.argtypes = [C.c_void_p]
lib.EVP_MAC_init.argtypes = [C.c_void_p, C.c_char_p, C.c_size_t, C.c_void_p]
lib.EVP_MAC_update.argtypes = [C.c_void_p, C.c_char_p, C.c_size_t]
lib.EVP_MAC_final.argtypes = [C.c_void_p, C.c_char_p, C.c_void_p, C.c_size_t]

ctx = lib.EVP_MAC_CTX_new(lib.EVP_MAC_fetch(None, b"CMAC", None))
cipher = C.create_string_buffer(b"AES-128-CBC")
params = (Param * 2)(Param(b"cipher", 4, C.cast(cipher, C.c_void_p), 11, 0), Param())


def cmac(key, message):
    out, size = C.create_string_buffer(16), C.c_size_t()
    assert lib.EVP_MAC_init(ctx, key, len(key), params) == 1
    assert lib.EVP_MAC_update(ctx, message, len(message)) == 1
    assert lib.EVP_MAC_final(ctx, out, C.byref(size), 16) == 1 and size.value == 16
    return out.raw


def pbkdf2(password, salt, iterations, length):
    key = password if len(password) == 16 else cmac(bytes(16), password)
    out, index = b"", 1
    while len(out) < length:
        u = cmac(key, salt + index.to_bytes(4, "big"))
        t = int.from_bytes(u, "big")
        for _ in range(iterations - 1):
            u = cmac(key, u)
            t ^= int.from_bytes(u, "big")
        out += t.to_bytes(16, "big")
        index += 1
    return out[:length]


def thread_salt(extended_pan_id, network_name):
    return b"Thread" + extended_pan_id + network_name


if __name__ == "__main__":
    # The three published PSKc values of the OpenThread unit test.
    ascending = bytes(range(1, 9))
    for password, xpan, name in [
        (b"123456", ascending, b"OpenThread"),
        ((b"12345678" * 32)[:255], ascending, b"OpenThread"),
        (b"12SECRETPASSWORD34", bytes(range(8)), b"Test Network"),
    ]:
        print("pskc", pbkdf2(password, thread_salt(xpan, name), 16384, 16).hex())
    # Cross-check values the crate pins: password bytes are 0,1,2,..; salt bytes
    # are 0x80,0x81,..
    for p, s, c, n in [(16, 8, 1000, 16), (1, 8, 1000, 1), (15, 16, 1001, 17),
                       (17, 33, 1000, 32), (64, 100, 2000, 48), (1024, 1024, 1000, 64)]:
        password = bytes(i % 256 for i in range(p))
        salt = bytes((0x80 + i) % 256 for i in range(s))
        print((p, s, c, n), pbkdf2(password, salt, c, n).hex())
