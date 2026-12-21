# Measurement methodology — planned

Stage 1 only validates inputs. It does not perform measurements.

- Planned job count = unique domains × unique resolvers × unique query types × attempts.
- Defaults: 3 example domains × 2 resolvers × A × 5 attempts = 30.
- Limits: 10 unique domains, 4 resolver endpoints, A and AAAA, 1–10 attempts, 1–8 concurrent attempts, 100–5000 ms per attempt, 200 planned jobs, 90 s proposed overall budget.
- UI permits two public presets and one custom resolver; API allows up to four endpoints for the future.
- Per-attempt deadlines, UDP/TCP fallback and partial-scan accounting will be implemented later.
- Future valid DNS replies (including negative replies) count as replies; an answer is not necessarily a successful resolution.
- Future latency measurements use a monotonic clock, valid complete replies only; timeout counts stay separately.
- Future answer comparisons ignore record ordering and TTL, and differences are observations, not proof of interference.

References:
- RFC 1035: https://www.rfc-editor.org/rfc/rfc1035
- RFC 7766: https://www.rfc-editor.org/rfc/rfc7766
