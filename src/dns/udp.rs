//! DNS over UDP: connected ephemeral socket, bounded receive and validation.

use std::net::SocketAddr;

use tokio::{net::UdpSocket, time::Instant};

use crate::dns::{
    packet::{validate_response, QueryPacket, ValidatedResponse, MAX_DNS_MESSAGE_BYTES},
    transport::{check_deadline, deadline_io, AttemptFailure, FailureKind},
};

/// Limit invalid datagrams from the configured peer within one attempt.
pub const MAX_REJECTED_DATAGRAMS: usize = 16;

pub(crate) async fn exchange(
    query: &QueryPacket,
    resolver: SocketAddr,
    deadline: Instant,
    rejected: &mut usize,
) -> Result<ValidatedResponse, AttemptFailure> {
    let local = if resolver.is_ipv4() {
        SocketAddr::from(([0, 0, 0, 0], 0))
    } else {
        SocketAddr::from(([0; 16], 0))
    };
    let socket = deadline_io(deadline, "udp_bind", UdpSocket::bind(local)).await?;
    // Connected UDP receives only from the designated peer.
    deadline_io(deadline, "udp_connect", socket.connect(resolver)).await?;
    let sent = deadline_io(deadline, "udp_send", socket.send(query.wire())).await?;
    if sent != query.wire().len() {
        return Err(AttemptFailure::network("udp_send", "partial datagram send"));
    }

    // Larger than a maximum-length DNS message, to avoid silently accepting
    // a prefix of an oversized datagram.
    let mut buffer = vec![0_u8; MAX_DNS_MESSAGE_BYTES + 1];
    let mut last_invalid = None::<String>;

    loop {
        let length = match deadline_io(deadline, "udp_receive", socket.recv(&mut buffer)).await {
            Ok(length) => length,
            Err(error) if error.kind == FailureKind::Timeout && *rejected > 0 => {
                return Err(AttemptFailure::invalid(
                    "udp_receive",
                    format!(
                        "no matching valid reply before deadline; rejected {} datagram(s): {}",
                        *rejected,
                        last_invalid.as_deref().unwrap_or("invalid DNS response"),
                    ),
                ));
            }
            Err(error) => return Err(error),
        };
        let decoded = validate_response(&buffer[..length], query);
        check_deadline(deadline, "udp_decode")?;
        match decoded {
            Ok(response) => return Ok(response),
            Err(error) => {
                *rejected += 1;
                last_invalid = Some(error.to_string());
                if *rejected >= MAX_REJECTED_DATAGRAMS {
                    return Err(AttemptFailure::invalid(
                        "udp_validate",
                        format!(
                            "rejected datagram limit reached ({}): {error}",
                            MAX_REJECTED_DATAGRAMS,
                        ),
                    ));
                }
                // Keep waiting for a matching reply within the same deadline.
            }
        }
    }
}
