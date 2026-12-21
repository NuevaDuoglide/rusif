# Deterministic DNS wire fixtures

These hexadecimal DNS messages were constructed offline, not captured from
a live resolver. Transaction ID = 0x1234 (4660), question = example.com.
The example addresses 192.0.2.10 and 2001:db8::10 are documentation values.

- a_response.hex: matching A response with a compressed owner name, TTL 300.
- aaaa_response.hex: matching AAAA response with TTL 120.
- nxdomain_response.hex: matching negative response, RCODE 3.
- truncated_response.hex: matching TC=1 response with a deliberately short answer body.

The fixtures exclude UDP, IP and TCP framing.
