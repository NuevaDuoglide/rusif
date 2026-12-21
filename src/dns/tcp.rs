//! DNS over TCP: one connection and one two-octet length-prefixed message.

use std::net::SocketAddr;

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::Instant,
};

use crate::dns::{
    packet::{validate_response, QueryPacket, ValidatedResponse, DNS_HEADER_BYTES},
    transport::{check_deadline, deadline_io, AttemptFailure},
};

pub(crate) async fn exchange(
    query: &QueryPacket,
    resolver: SocketAddr,
    deadline: Instant,
) -> Result<ValidatedResponse, AttemptFailure> {
    let length = u16::try_from(query.wire().len())
        .map_err(|_| AttemptFailure::invalid("tcp_encode", "query exceeds DNS frame limit"))?;
    let mut outgoing = Vec::with_capacity(query.wire().len() + 2);
    outgoing.extend_from_slice(&length.to_be_bytes());
    outgoing.extend_from_slice(query.wire());

    let mut stream = deadline_io(deadline, "tcp_connect", TcpStream::connect(resolver)).await?;
    deadline_io(deadline, "tcp_write", stream.write_all(&outgoing)).await?;

    let mut prefix = [0_u8; 2];
    deadline_io(deadline, "tcp_read_prefix", stream.read_exact(&mut prefix)).await?;
    let response_length = usize::from(u16::from_be_bytes(prefix));
    if response_length < DNS_HEADER_BYTES {
        return Err(AttemptFailure::invalid(
            "tcp_read_prefix",
            format!("invalid DNS frame length: {response_length}"),
        ));
    }

    let mut response = vec![0_u8; response_length];
    deadline_io(deadline, "tcp_read_body", stream.read_exact(&mut response)).await?;
    let decoded = validate_response(&response, query);
    check_deadline(deadline, "tcp_decode")?;
    decoded.map_err(|error| AttemptFailure::invalid("tcp_validate", error.to_string()))
}
