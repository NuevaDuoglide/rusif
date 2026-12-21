#!/usr/bin/env python3
"""Independently exercise Python loopback mock, not Rust transport."""
import socket
import struct

import sys

sys.dont_write_bytecode = True

from mock_dns_server import mock_resolver, read_exact

QUERY = bytes.fromhex("12 34 01 00 00 01 00 00 00 00 00 00 07 65 78 61 6d 70 6c 65 03 63 6f 6d 00 00 01 00 01")


def main():
    with mock_resolver("truncate") as port:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp:
            udp.settimeout(2)
            udp.sendto(QUERY, ("127.0.0.1", port))
            reply, sender = udp.recvfrom(512)
            assert sender == ("127.0.0.1", port)
            assert reply[:2] == QUERY[:2]
            assert struct.unpack_from("!H", reply, 2)[0] & 0x0200
            assert len(reply) == len(QUERY)
        print("PASS: UDP fixture echoes ID/question with TC=1")
        with socket.create_connection(("127.0.0.1", port), timeout=2) as tcp:
            tcp.sendall(len(QUERY).to_bytes(2, "big") + QUERY)
            prefix = read_exact(tcp, 2)
            assert prefix is not None
            body = read_exact(tcp, int.from_bytes(prefix, "big"))
            assert body is not None
            assert body[:2] == QUERY[:2]
            assert not struct.unpack_from("!H", body, 2)[0] & 0x0200
            assert body[-4:] == b"\xc0\x00\x02\x0a"
        print("PASS: TCP fixture length framing and documentation address")
    print("MOCK FIXTURE CHECK: PASS (Python mock only, no Rust execution)")


if __name__ == "__main__":
    main()
