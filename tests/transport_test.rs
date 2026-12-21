use std::{net::SocketAddr, time::Duration};

use rusif::{
    dns::{
        packet::{build_query, QueryPacket},
        transport::{execute, FailureKind, TransportConfigError},
        udp::MAX_REJECTED_DATAGRAMS,
    },
    models::{QueryOutcome, QueryType, Transport, TransportUsed},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, UdpSocket},
    task::JoinHandle,
    time::sleep,
};

const NORMAL: Duration = Duration::from_secs(2);
const SHORT: Duration = Duration::from_millis(160);

#[derive(Clone, Copy)]
enum Reply {
    A,
    Aaaa,
    NxDomain,
    Truncated,
    WrongId,
    WrongQuestion,
}

fn fixture(kind: Reply, query: &[u8]) -> Vec<u8> {
    let text = match kind {
        Reply::A | Reply::WrongId | Reply::WrongQuestion => include_str!("fixtures/a_response.hex"),
        Reply::Aaaa => include_str!("fixtures/aaaa_response.hex"),
        Reply::NxDomain => include_str!("fixtures/nxdomain_response.hex"),
        Reply::Truncated => include_str!("fixtures/truncated_response.hex"),
    };
    let mut bytes: Vec<u8> = text
        .split_whitespace()
        .map(|octet| u8::from_str_radix(octet, 16).unwrap())
        .collect();
    bytes[..2].copy_from_slice(&query[..2]);
    match kind {
        Reply::WrongId => bytes[0] ^= 0xff,
        Reply::WrongQuestion => bytes[13] = b'x',
        _ => {}
    }
    bytes
}

fn query(kind: QueryType) -> QueryPacket {
    build_query("example.com", kind).unwrap()
}

async fn udp_listener() -> UdpSocket {
    UdpSocket::bind("127.0.0.1:0").await.unwrap()
}

fn udp_task(socket: UdpSocket, replies: Vec<(Duration, Reply)>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut buffer = [0_u8; 512];
        let (n, peer) = socket.recv_from(&mut buffer).await.unwrap();
        if replies.is_empty() {
            // Keep the bound port alive: silence, not ICMP port unreachable.
            sleep(Duration::from_secs(5)).await;
        }
        for (delay, kind) in replies {
            sleep(delay).await;
            let bytes = fixture(kind, &buffer[..n]);
            socket.send_to(&bytes, peer).await.unwrap();
        }
    })
}

enum TcpReply {
    Message(Reply, Duration),
    Split(Reply),
    ShortPrefix,
    IncompleteBody,
    Silence,
}

fn tcp_task(listener: TcpListener, action: TcpReply) -> JoinHandle<()> {
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut prefix = [0_u8; 2];
        stream.read_exact(&mut prefix).await.unwrap();
        let length = usize::from(u16::from_be_bytes(prefix));
        assert!((12..=512).contains(&length));
        let mut query = vec![0_u8; length];
        stream.read_exact(&mut query).await.unwrap();

        match action {
            TcpReply::Message(kind, delay) => {
                sleep(delay).await;
                let answer = fixture(kind, &query);
                let mut frame = (answer.len() as u16).to_be_bytes().to_vec();
                frame.extend_from_slice(&answer);
                let _ = stream.write_all(&frame).await;
            }
            TcpReply::Split(kind) => {
                let answer = fixture(kind, &query);
                let prefix = (answer.len() as u16).to_be_bytes();
                stream.write_all(&prefix[..1]).await.unwrap();
                sleep(Duration::from_millis(10)).await;
                stream.write_all(&prefix[1..]).await.unwrap();
                stream.write_all(&answer[..5]).await.unwrap();
                sleep(Duration::from_millis(10)).await;
                stream.write_all(&answer[5..]).await.unwrap();
            }
            TcpReply::ShortPrefix => {
                stream.write_all(&[0, 5]).await.unwrap();
            }
            TcpReply::IncompleteBody => {
                stream.write_all(&[0, 45, 1, 2, 3]).await.unwrap();
                // EOF at task exit, well before the declared 45-byte body.
            }
            TcpReply::Silence => {
                sleep(Duration::from_secs(5)).await;
            }
        }
    })
}

async fn udp_probe(
    kind: QueryType,
    mode: Transport,
    replies: Vec<(Duration, Reply)>,
    timeout: Duration,
) -> rusif::dns::transport::TransportAttempt {
    let socket = udp_listener().await;
    let endpoint = socket.local_addr().unwrap();
    let server = udp_task(socket, replies);
    let result = execute(&query(kind), endpoint, mode, timeout)
        .await
        .unwrap();
    server.abort();
    result
}

async fn tcp_probe(action: TcpReply, timeout: Duration) -> rusif::dns::transport::TransportAttempt {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = listener.local_addr().unwrap();
    let server = tcp_task(listener, action);
    let result = execute(&query(QueryType::A), endpoint, Transport::Tcp, timeout)
        .await
        .unwrap();
    server.abort();
    result
}

async fn dual_probe(
    udp_delay: Duration,
    tcp_action: TcpReply,
    timeout: Duration,
) -> rusif::dns::transport::TransportAttempt {
    let mut pair = None;
    // TCP and UDP port namespaces are separate; retry if ephemeral TCP port
    // happens to be in use by an unrelated UDP socket.
    for _ in 0..8 {
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = tcp.local_addr().unwrap();
        if let Ok(udp) = UdpSocket::bind(endpoint).await {
            pair = Some((tcp, udp, endpoint));
            break;
        }
    }
    let (tcp, udp, endpoint) = pair.expect("bind same port on TCP and UDP");
    let udp_server = udp_task(udp, vec![(udp_delay, Reply::Truncated)]);
    let tcp_server = tcp_task(tcp, tcp_action);
    let result = execute(&query(QueryType::A), endpoint, Transport::Auto, timeout)
        .await
        .unwrap();
    udp_server.abort();
    tcp_server.abort();
    result
}

#[tokio::test]
async fn udp_a_success() {
    let result = udp_probe(
        QueryType::A,
        Transport::Udp,
        vec![(Duration::ZERO, Reply::A)],
        NORMAL,
    )
    .await;
    assert_eq!(result.outcome, QueryOutcome::Response);
    assert_eq!(result.final_transport, TransportUsed::Udp);
    assert_eq!(
        result.response.unwrap().observed_addresses,
        vec!["192.0.2.10"]
    );
    assert!(!result.tcp_fallback);
    assert!(result.elapsed_ms.is_finite());
}

#[tokio::test]
async fn udp_aaaa_success() {
    let result = udp_probe(
        QueryType::Aaaa,
        Transport::Udp,
        vec![(Duration::ZERO, Reply::Aaaa)],
        NORMAL,
    )
    .await;
    assert_eq!(
        result.response.unwrap().observed_addresses,
        vec!["2001:db8::10"]
    );
}

#[tokio::test]
async fn auto_negative_reply_is_complete_without_fallback() {
    let result = udp_probe(
        QueryType::A,
        Transport::Auto,
        vec![(Duration::ZERO, Reply::NxDomain)],
        NORMAL,
    )
    .await;
    assert_eq!(result.outcome, QueryOutcome::Response);
    assert!(!result.tcp_fallback);
    let response = result.response.unwrap();
    assert_eq!(response.rcode_name, "NXDOMAIN");
    assert!(response.observed_addresses.is_empty());
}

#[tokio::test]
async fn udp_wrong_id_then_valid_is_accepted() {
    let result = udp_probe(
        QueryType::A,
        Transport::Udp,
        vec![
            (Duration::ZERO, Reply::WrongId),
            (Duration::from_millis(20), Reply::A),
        ],
        NORMAL,
    )
    .await;
    assert_eq!(result.outcome, QueryOutcome::Response);
    assert_eq!(result.rejected_udp_datagrams, 1);
}

#[tokio::test]
async fn udp_wrong_question_then_valid_is_accepted() {
    let result = udp_probe(
        QueryType::A,
        Transport::Udp,
        vec![
            (Duration::ZERO, Reply::WrongQuestion),
            (Duration::from_millis(20), Reply::A),
        ],
        NORMAL,
    )
    .await;
    assert_eq!(result.outcome, QueryOutcome::Response);
    assert_eq!(result.rejected_udp_datagrams, 1);
}

#[tokio::test]
async fn invalid_only_udp_reply_does_not_trigger_fallback() {
    let socket = udp_listener().await;
    let endpoint = socket.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let mut buffer = [0_u8; 512];
        let (n, peer) = socket.recv_from(&mut buffer).await.unwrap();
        socket
            .send_to(&fixture(Reply::WrongId, &buffer[..n]), peer)
            .await
            .unwrap();
        sleep(Duration::from_secs(5)).await;
    });
    let result = execute(&query(QueryType::A), endpoint, Transport::Auto, SHORT)
        .await
        .unwrap();
    server.abort();
    assert_eq!(result.outcome, QueryOutcome::InvalidResponse);
    assert_eq!(result.rejected_udp_datagrams, 1);
    assert!(!result.tcp_fallback);
}

#[tokio::test]
async fn udp_silence_times_out_without_fallback() {
    let result = udp_probe(QueryType::A, Transport::Auto, vec![], SHORT).await;
    assert_eq!(result.outcome, QueryOutcome::Timeout);
    assert_eq!(result.failure.unwrap().kind, FailureKind::Timeout);
    assert!(!result.tcp_fallback);
}

#[tokio::test]
async fn udp_rejected_datagrams_are_bounded() {
    let result = udp_probe(
        QueryType::A,
        Transport::Udp,
        vec![(Duration::ZERO, Reply::WrongId); MAX_REJECTED_DATAGRAMS],
        NORMAL,
    )
    .await;
    assert_eq!(result.outcome, QueryOutcome::InvalidResponse);
    assert_eq!(result.rejected_udp_datagrams, MAX_REJECTED_DATAGRAMS);
}

#[tokio::test]
async fn udp_connected_socket_filters_other_source_ports() {
    let designated = udp_listener().await;
    let other = udp_listener().await;
    let endpoint = designated.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let mut buffer = [0_u8; 512];
        let (n, peer) = designated.recv_from(&mut buffer).await.unwrap();
        // Matching ID/question, but from a different socket.
        other
            .send_to(&fixture(Reply::A, &buffer[..n]), peer)
            .await
            .unwrap();
        sleep(Duration::from_millis(30)).await;
        designated
            .send_to(&fixture(Reply::NxDomain, &buffer[..n]), peer)
            .await
            .unwrap();
    });
    let result = execute(&query(QueryType::A), endpoint, Transport::Udp, NORMAL)
        .await
        .unwrap();
    server.abort();
    assert_eq!(result.outcome, QueryOutcome::Response);
    assert_eq!(result.response.unwrap().rcode_name, "NXDOMAIN");
}

#[tokio::test]
async fn udp_only_reports_truncation_not_a_complete_reply() {
    let result = udp_probe(
        QueryType::A,
        Transport::Udp,
        vec![(Duration::ZERO, Reply::Truncated)],
        NORMAL,
    )
    .await;
    assert_eq!(result.outcome, QueryOutcome::Truncated);
    assert!(!result.tcp_fallback);
    assert!(result.truncated_response.is_some());
    assert!(result.response.is_none());
}

#[tokio::test]
async fn tcp_explicit_success() {
    let result = tcp_probe(TcpReply::Message(Reply::A, Duration::ZERO), NORMAL).await;
    assert_eq!(result.outcome, QueryOutcome::Response);
    assert_eq!(result.initial_transport, TransportUsed::Tcp);
    assert_eq!(result.final_transport, TransportUsed::Tcp);
    assert_eq!(
        result.response.unwrap().observed_addresses,
        vec!["192.0.2.10"]
    );
    assert!(!result.tcp_fallback);
}

#[tokio::test]
async fn tcp_reassembles_split_prefix_and_body() {
    let result = tcp_probe(TcpReply::Split(Reply::A), NORMAL).await;
    assert_eq!(result.outcome, QueryOutcome::Response);
}

#[tokio::test]
async fn tcp_rejects_length_below_dns_header() {
    let result = tcp_probe(TcpReply::ShortPrefix, NORMAL).await;
    assert_eq!(result.outcome, QueryOutcome::InvalidResponse);
    assert_eq!(result.failure.unwrap().phase, "tcp_read_prefix");
}

#[tokio::test]
async fn tcp_rejects_early_eof_in_body() {
    let result = tcp_probe(TcpReply::IncompleteBody, NORMAL).await;
    assert_eq!(result.outcome, QueryOutcome::InvalidResponse);
    assert_eq!(result.failure.unwrap().phase, "tcp_read_body");
}

#[tokio::test]
async fn tcp_rejects_wrong_transaction_id() {
    let result = tcp_probe(TcpReply::Message(Reply::WrongId, Duration::ZERO), NORMAL).await;
    assert_eq!(result.outcome, QueryOutcome::InvalidResponse);
    assert_eq!(result.failure.unwrap().phase, "tcp_validate");
}

#[tokio::test]
async fn tcp_silence_times_out() {
    let result = tcp_probe(TcpReply::Silence, SHORT).await;
    assert_eq!(result.outcome, QueryOutcome::Timeout);
}

#[tokio::test]
async fn tcp_truncation_remains_distinct() {
    let result = tcp_probe(TcpReply::Message(Reply::Truncated, Duration::ZERO), NORMAL).await;
    assert_eq!(result.outcome, QueryOutcome::Truncated);
    assert!(result.response.is_none());
    assert!(!result.tcp_fallback);
}

#[tokio::test]
async fn auto_fallback_success_uses_tcp_after_tc() {
    let result = dual_probe(
        Duration::ZERO,
        TcpReply::Message(Reply::A, Duration::ZERO),
        NORMAL,
    )
    .await;
    assert_eq!(result.outcome, QueryOutcome::Response);
    assert_eq!(result.initial_transport, TransportUsed::Udp);
    assert_eq!(result.final_transport, TransportUsed::Tcp);
    assert!(result.tcp_fallback);
    assert!(result.truncated_response.is_some());
    assert_eq!(
        result.response.unwrap().observed_addresses,
        vec!["192.0.2.10"]
    );
}

#[tokio::test]
async fn auto_fallback_invalid_tcp_reply_retains_cause() {
    let result = dual_probe(Duration::ZERO, TcpReply::ShortPrefix, NORMAL).await;
    assert_eq!(result.outcome, QueryOutcome::TcpFallbackFailed);
    assert_eq!(result.failure.unwrap().kind, FailureKind::InvalidResponse);
    assert!(result.truncated_response.is_some());
    assert!(result.response.is_none());
}

#[tokio::test]
async fn auto_fallback_tcp_also_truncated_is_failure() {
    let result = dual_probe(
        Duration::ZERO,
        TcpReply::Message(Reply::Truncated, Duration::ZERO),
        NORMAL,
    )
    .await;
    assert_eq!(result.outcome, QueryOutcome::TcpFallbackFailed);
    assert_eq!(result.failure.unwrap().kind, FailureKind::Truncated);
}

#[tokio::test]
async fn udp_and_tcp_fallback_share_one_deadline() {
    // Each leg individually fits 600 ms, but their combined delays do not.
    let result = dual_probe(
        Duration::from_millis(220),
        TcpReply::Message(Reply::A, Duration::from_millis(500)),
        Duration::from_millis(600),
    )
    .await;
    assert!(result.tcp_fallback);
    assert_eq!(result.outcome, QueryOutcome::TcpFallbackFailed);
    assert_eq!(result.failure.unwrap().kind, FailureKind::Timeout);
    assert!(result.response.is_none());
}

#[tokio::test]
async fn invalid_destination_is_rejected_before_socket_creation() {
    for text in ["127.0.0.1:0", "0.0.0.0:53", "224.0.0.1:53", "[::]:53"] {
        let endpoint: SocketAddr = text.parse().unwrap();
        assert!(matches!(
            execute(&query(QueryType::A), endpoint, Transport::Auto, NORMAL).await,
            Err(TransportConfigError::InvalidEndpoint)
        ));
    }
}

#[tokio::test]
async fn invalid_timeout_is_rejected_before_socket_creation() {
    let endpoint = "127.0.0.1:5353".parse().unwrap();
    for timeout in [Duration::ZERO, Duration::from_secs(6)] {
        assert!(matches!(
            execute(&query(QueryType::A), endpoint, Transport::Auto, timeout).await,
            Err(TransportConfigError::InvalidTimeout)
        ));
    }
}
