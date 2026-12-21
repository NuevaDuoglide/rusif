#!/usr/bin/env python3
"""Independent, offline checks of the handcrafted DNS test vectors.

This checks the intended bytes, not the Rust/Hickory implementation.
"""
from ipaddress import ip_address
from pathlib import Path
from struct import unpack_from

BASE = Path(__file__).resolve().parents[1] / "tests" / "fixtures"


def read(name):
    return bytes.fromhex((BASE / name).read_text())


def question_offset(data, qtype):
    assert data[12:25] == b"\x07example\x03com\x00"
    assert unpack_from("!HH", data, 25) == (qtype, 1)
    return 29


def main():
    for filename, qtype, code, ttl, addr in [
        ("a_response.hex", 1, 0, 300, "192.0.2.10"),
        ("aaaa_response.hex", 28, 0, 120, "2001:db8::10"),
    ]:
        data = read(filename)
        assert unpack_from("!HHHHHH", data) == (0x1234, 0x8180 | code, 1, 1, 0, 0)
        offset = question_offset(data, qtype)
        owner, rrtype, rrclass, lifetime, size = unpack_from("!HHHIH", data, offset)
        assert (owner, rrtype, rrclass, lifetime) == (0xC00C, qtype, 1, ttl)
        record = data[offset + 12:]
        assert size == len(record)
        assert str(ip_address(record)) == addr
        print(f"PASS: {filename} ({len(data)} bytes, TTL {ttl}, {addr})")

    data = read("nxdomain_response.hex")
    assert unpack_from("!HHHHHH", data) == (0x1234, 0x8183, 1, 0, 0, 0)
    assert question_offset(data, 1) == len(data)
    print("PASS: nxdomain_response.hex (RCODE=3, zero answers)")

    data = read("truncated_response.hex")
    assert unpack_from("!HHHHHH", data) == (0x1234, 0x8380, 1, 1, 0, 0)
    assert data[question_offset(data, 1):] == b"\xc0\x0c\x00"
    print("PASS: truncated_response.hex (TC=1, deliberately incomplete RR)")
    print("FIXTURE CHECK: PASS (wire bytes only; no sockets or Rust execution)")


if __name__ == "__main__":
    main()
