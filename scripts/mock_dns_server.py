#!/usr/bin/env python3
"""Loopback-only DNS fixture server for Stage 3 testing; NOT a real resolver."""
import argparse
import ipaddress
import socketserver
import struct
import threading
import time
from contextlib import contextmanager


def response(query, mode, is_tcp):
    """Accept one uncompressed A/AAAA IN question from the Rusif probe."""
    if len(query) < 12:
        return None
    txid, flags, qd, an, ns, ar = struct.unpack_from("!HHHHHH", query)
    if (flags & 0xF800) or qd != 1 or an != 0 or ns != 0 or ar != 0:
        return None
    pos = 12
    while pos < len(query):
        size = query[pos]
        pos += 1
        if size == 0:
            break
        if size > 63 or pos + size > len(query):
            return None
        pos += size
    else:
        return None
    if pos + 4 != len(query):
        return None
    qtype, qclass = struct.unpack_from("!HH", query, pos)
    if qclass != 1 or qtype not in (1, 28):
        return None
    question = query[12:]
    answer_flags = 0x8080 | (flags & 0x0100)  # QR + RA, echo RD
    if mode == "silent":
        return None
    if mode == "nxdomain":
        return struct.pack("!HHHHHH", txid, answer_flags | 3, 1, 0, 0, 0) + question
    if mode == "truncate" and not is_tcp:
        return struct.pack("!HHHHHH", txid, answer_flags | 0x0200, 1, 1, 0, 0) + question
    address = ipaddress.ip_address("192.0.2.10" if qtype == 1 else "2001:db8::10").packed
    answer = struct.pack("!HHHIH", 0xC00C, qtype, 1, 300, len(address)) + address
    return struct.pack("!HHHHHH", txid, answer_flags, 1, 1, 0, 0) + question + answer


class UdpHandler(socketserver.BaseRequestHandler):
    def handle(self):
        query, socket = self.request
        reply = response(query, self.server.mode, False)
        if reply is not None:
            socket.sendto(reply, self.client_address)


def read_exact(socket, length):
    data = bytearray()
    while len(data) < length:
        chunk = socket.recv(length - len(data))
        if not chunk:
            return None
        data.extend(chunk)
    return bytes(data)


class TcpHandler(socketserver.BaseRequestHandler):
    def handle(self):
        self.request.settimeout(5)
        try:
            prefix = read_exact(self.request, 2)
            if prefix is None:
                return
            length = int.from_bytes(prefix, "big")
            if not 12 <= length <= 512:
                return
            query = read_exact(self.request, length)
            if query is None:
                return
            reply = response(query, self.server.mode, True)
            if reply is not None:
                self.request.sendall(len(reply).to_bytes(2, "big") + reply)
            elif self.server.mode == "silent":
                time.sleep(5)
        except (OSError, TimeoutError):
            return


class TcpFixture(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True


class UdpFixture(socketserver.ThreadingUDPServer):
    daemon_threads = True


@contextmanager
def mock_resolver(mode="full", port=0):
    # Always loopback. An ephemeral port is used by automated tests.
    tcp = udp = None
    for _ in range(8 if port == 0 else 1):
        tcp = TcpFixture(("127.0.0.1", port), TcpHandler)
        try:
            udp = UdpFixture(("127.0.0.1", tcp.server_address[1]), UdpHandler)
            break
        except OSError:
            tcp.server_close()
            tcp = None
            if port != 0:
                raise
    if tcp is None or udp is None:
        raise OSError("could not bind a shared loopback UDP/TCP port")
    threads = []
    try:
        for server in (tcp, udp):
            server.mode = mode
            thread = threading.Thread(target=server.serve_forever, kwargs={"poll_interval": 0.1}, daemon=True)
            thread.start()
            threads.append((server, thread))
        yield tcp.server_address[1]
    finally:
        for server, thread in threads:
            server.shutdown()
            thread.join(timeout=2)
        if udp is not None:
            udp.server_close()
        tcp.server_close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=53535)
    parser.add_argument("--mode", choices=["full", "truncate", "nxdomain", "silent"], default="truncate")
    args = parser.parse_args()
    if not 1024 <= args.port <= 65535:
        parser.error("port must be 1024–65535")
    try:
        with mock_resolver(args.mode, args.port) as port:
            print(f"MOCK DNS fixture: 127.0.0.1:{port} (UDP/TCP, {args.mode})", flush=True)
            print("Documentation addresses only. Ctrl+C to stop.", flush=True)
            while True:
                time.sleep(1)
    except KeyboardInterrupt:
        print("Mock resolver stopped.")


if __name__ == "__main__":
    main()
