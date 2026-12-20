"""Production CV01 codec for isolated Docker workers.

Speaks the CV01 frame protocol over stdin/stdout:
  - reads a length-bounded CV01 frame from stdin
  - decodes it with the same bounds as composer_core
    (MAX_DEPTH=8, MAX_FIELDS=32, MAX_NODES=16384, 1 MiB payload,
    2 MiB frame)
  - supports "echo" (re-encode decoded value) and "transform"
    (decode, transform bounded shape, re-encode) modes
  - writes a CV01 frame to stdout
  - on any protocol violation writes "CV01 rejected\n" to stderr
    and exits 2

No network, file system beyond stdin/stdout, or subprocess access.
No test-only fixture mode.
"""
import math
import struct
import sys

FRAME = 2 * 1024 * 1024
PAYLOAD = 1024 * 1024
NODES = 16384
FIELDS = 32
DEPTH = 8


class Reader:
    def __init__(self, frame):
        if len(frame) > FRAME or not frame.startswith(b"CV01"):
            raise ValueError("frame")
        self.data = frame
        self.pos = 4
        self.nodes = 0
        self.payload = 0

    def take(self, n):
        if n > len(self.data) - self.pos:
            raise ValueError("truncation")
        start = self.pos
        self.pos += n
        return self.data[start:self.pos]

    def count(self):
        return int.from_bytes(self.take(4), "big")

    def account(self, n):
        self.payload += n
        if self.payload > PAYLOAD:
            raise ValueError("payload")

    def blob(self, maximum=PAYLOAD):
        n = self.count()
        if n > maximum:
            raise ValueError("length")
        self.account(n)
        return self.take(n)

    def value(self, depth=0):
        self.nodes += 1
        if depth > DEPTH or self.nodes > NODES:
            raise ValueError("depth or nodes")
        tag = self.take(1)[0]
        if tag == 0:
            return None
        if tag in (1, 2):
            self.account(1)
            return tag == 2
        if tag == 3:
            self.account(8)
            return int.from_bytes(self.take(8), "big", signed=True)
        if tag == 4:
            self.account(8)
            n = struct.unpack(">d", self.take(8))[0]
            if not math.isfinite(n):
                raise ValueError("float")
            return n
        if tag == 5:
            return self.blob().decode("utf-8", errors="strict")
        if tag == 6:
            return self.blob()
        if tag in (7, 8):
            n = self.count()
            if n > NODES - self.nodes or (tag == 8 and n > FIELDS):
                raise ValueError("count")
            if n > len(self.data) - self.pos:
                raise ValueError("truncation")
            if tag == 7:
                return [self.value(depth + 1) for _ in range(n)]
            result = {}
            prev = None
            for _ in range(n):
                raw = self.blob(48)
                key = raw.decode("utf-8", errors="strict")
                if prev is not None and raw <= prev:
                    raise ValueError("key order")
                prev = raw
                result[key] = self.value(depth + 1)
            return result
        raise ValueError("tag")


def decode(frame):
    r = Reader(frame)
    value = r.value()
    if r.pos != len(frame):
        raise ValueError("trailing")
    return value


def count(n):
    return n.to_bytes(4, "big")


def blob(b):
    return count(len(b)) + b


def encode_value(v):
    if v is None:
        return b"\x00"
    if type(v) is bool:
        return b"\x02" if v else b"\x01"
    if type(v) is int:
        return b"\x03" + v.to_bytes(8, "big", signed=True)
    if type(v) is float and math.isfinite(v):
        return b"\x04" + struct.pack(">d", v)
    if type(v) is str:
        return b"\x05" + blob(v.encode("utf-8", errors="strict"))
    if type(v) is bytes:
        return b"\x06" + blob(v)
    if type(v) is list:
        return b"\x07" + count(len(v)) + b"".join(map(encode_value, v))
    if type(v) is dict:
        return b"\x08" + count(len(v)) + b"".join(
            blob(k.encode("utf-8", errors="strict")) + encode_value(v[k])
            for k in sorted(v, key=lambda k: k.encode("utf-8", errors="strict"))
        )
    raise ValueError("type")


def transform(value):
    """Bounded deterministic transform on a decoded CV01 value."""
    if type(value) is not dict:
        raise ValueError("shape")
    if set(value) != {"binary", "integer", "text"}:
        raise ValueError("shape")
    if (
        type(value["binary"]) is not bytes
        or type(value["integer"]) is not int
        or type(value["text"]) is not str
    ):
        raise ValueError("type")
    return {
        "binary": value["binary"][::-1],
        "integer": value["integer"] + 1,
        "text": value["text"] + ":py",
    }


def main():
    try:
        mode = sys.argv[1]
        if mode not in ("echo", "transform"):
            raise ValueError("mode")
        frame = sys.stdin.buffer.read(FRAME + 1)
        if len(frame) > FRAME:
            raise ValueError("frame")
        value = decode(frame)
        if mode == "transform":
            value = transform(value)
        output = b"CV01" + encode_value(value)
        decode(output)  # self-validate before emitting
        sys.stdout.buffer.write(output)
        return 0
    except (ValueError, OverflowError, TypeError, IndexError, struct.error):
        sys.stderr.write("CV01 rejected\n")
        return 2


if __name__ == "__main__":
    sys.exit(main())
