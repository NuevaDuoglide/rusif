//! Offline DNS wire codec and response validation.
//!
//! Transport deliberately lives in udp.rs/tcp.rs (Stage 3). This module does
//! not create sockets, resolve domains, measure time, or validate DNSSEC.

use hickory_proto::{
    op::{Header, Message, MessageType, OpCode, Query},
    rr::{DNSClass, Name, RData, RecordType},
    serialize::binary::{BinDecodable, BinDecoder},
};
use serde::Serialize;
use thiserror::Error;

use crate::{config::normalize_domain, models::QueryType};

pub const DNS_HEADER_BYTES: usize = 12;
pub const MAX_DNS_MESSAGE_BYTES: usize = u16::MAX as usize;

#[derive(Debug, Error)]
pub enum PacketError {
    #[error("invalid DNS domain: {0}")]
    InvalidDomain(String),
    #[error("DNS encoding failed: {0}")]
    Encode(String),
    #[error("DNS message too short ({actual} bytes, need at least 12)")]
    TooShort { actual: usize },
    #[error("DNS message too large ({actual} bytes, maximum 65535)")]
    TooLarge { actual: usize },
    #[error("DNS decoding failed: {0}")]
    Decode(String),
    #[error("transaction ID mismatch: expected {expected}, received {actual}")]
    TransactionIdMismatch { expected: u16, actual: u16 },
    #[error("message is not a DNS response (QR=0)")]
    NotResponse,
    #[error("response opcode is not a standard QUERY")]
    UnexpectedOpcode,
    #[error("expected exactly one echoed question, received {actual}")]
    QuestionCount { actual: u16 },
    #[error("response QNAME mismatch: expected {expected}, received {actual}")]
    QuestionNameMismatch { expected: String, actual: String },
    #[error("response QTYPE mismatch: expected {expected}, received {actual}")]
    QuestionTypeMismatch { expected: String, actual: String },
    #[error("response QCLASS is not IN")]
    QuestionClassMismatch,
    #[error("unexpected bytes after a complete DNS message")]
    TrailingBytes,
}

/// A query and its immutable matching context, passed into the transport later.
#[derive(Debug, Clone)]
pub struct QueryPacket {
    id: u16,
    domain: String,
    qtype: QueryType,
    wire: Vec<u8>,
}

impl QueryPacket {
    pub fn id(&self) -> u16 {
        self.id
    }

    pub fn domain(&self) -> &str {
        &self.domain
    }

    pub fn qtype(&self) -> QueryType {
        self.qtype
    }

    /// DNS message bytes without a TCP length prefix.
    pub fn wire(&self) -> &[u8] {
        &self.wire
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnswerRecord {
    pub owner: String,
    pub record_type: String,
    pub dns_class: String,
    pub ttl_secs: u32,
    pub data: String,
}

/// A syntactically complete, matched response. RCODE may indicate failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CompleteResponse {
    pub id: u16,
    pub domain: String,
    pub qtype: QueryType,
    pub rcode: u16,
    pub rcode_name: String,
    pub authoritative: bool,
    pub recursion_available: bool,
    /// The responder's AD flag, not independent DNSSEC verification.
    pub authentic_data_flag: bool,
    pub answers: Vec<AnswerRecord>,
    /// Sorted, unique IN-class address records of the requested type seen in
    /// the answer section. Not glue, not a verified terminal CNAME chain.
    pub observed_addresses: Vec<String>,
    pub authority_count: u16,
    pub additional_count: u16,
}

/// A matching header/question with the TC bit set. The answer body is not
/// consumed: it may be incomplete. Stage 3 may retry over TCP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TruncatedResponse {
    pub id: u16,
    pub domain: String,
    pub qtype: QueryType,
    /// Header-only RCODE (low four bits); EDNS extension is not decoded.
    pub header_rcode: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ValidatedResponse {
    Complete(CompleteResponse),
    Truncated(TruncatedResponse),
}

/// Human-readable DNS record type, avoiding the internal Aaaa variant spelling.
pub fn qtype_name(qtype: QueryType) -> &'static str {
    match qtype {
        QueryType::A => "A",
        QueryType::Aaaa => "AAAA",
    }
}

fn record_type(qtype: QueryType) -> RecordType {
    match qtype {
        QueryType::A => RecordType::A,
        QueryType::Aaaa => RecordType::AAAA,
    }
}

/// Stable names for common DNS response codes. Unknown or extended codes
/// remain numerically identifiable instead of being mislabeled NOERROR.
pub fn rcode_name(code: u16) -> String {
    match code {
        0 => "NOERROR".into(),
        1 => "FORMERR".into(),
        2 => "SERVFAIL".into(),
        3 => "NXDOMAIN".into(),
        4 => "NOTIMP".into(),
        5 => "REFUSED".into(),
        6 => "YXDOMAIN".into(),
        7 => "YXRRSET".into(),
        8 => "NXRRSET".into(),
        9 => "NOTAUTH".into(),
        10 => "NOTZONE".into(),
        _ => format!("RCODE_{code}"),
    }
}

/// Build one standard, recursive A/AAAA query with a newly randomized ID.
pub fn build_query(domain: &str, qtype: QueryType) -> Result<QueryPacket, PacketError> {
    build_query_with_id(domain, qtype, rand::random::<u16>())
}

/// Deterministic constructor for packet fixtures and debugging. Normal
/// measurement jobs should call build_query rather than choosing a fixed ID.
pub fn build_query_with_id(
    domain: &str,
    qtype: QueryType,
    id: u16,
) -> Result<QueryPacket, PacketError> {
    let domain = normalize_domain(domain).map_err(|err| PacketError::InvalidDomain(err.message))?;
    let name =
        Name::from_ascii(&domain).map_err(|err| PacketError::InvalidDomain(err.to_string()))?;
    let mut question = Query::query(name, record_type(qtype));
    question.set_query_class(DNSClass::IN);

    let mut message = Message::new();
    message
        .set_id(id)
        .set_message_type(MessageType::Query)
        .set_op_code(OpCode::Query)
        .set_recursion_desired(true)
        .add_query(question);
    let wire = message
        .to_vec()
        .map_err(|err| PacketError::Encode(err.to_string()))?;

    Ok(QueryPacket {
        id,
        domain,
        qtype,
        wire,
    })
}

fn check_message_length(bytes: &[u8]) -> Result<(), PacketError> {
    if bytes.len() < DNS_HEADER_BYTES {
        return Err(PacketError::TooShort {
            actual: bytes.len(),
        });
    }
    if bytes.len() > MAX_DNS_MESSAGE_BYTES {
        return Err(PacketError::TooLarge {
            actual: bytes.len(),
        });
    }
    Ok(())
}

fn validate_question(question: &Query, expected: &QueryPacket) -> Result<(), PacketError> {
    let actual_name = question.name().to_ascii();
    if !actual_name.eq_ignore_ascii_case(expected.domain()) {
        return Err(PacketError::QuestionNameMismatch {
            expected: expected.domain().to_owned(),
            actual: actual_name,
        });
    }
    if question.query_type() != record_type(expected.qtype()) {
        return Err(PacketError::QuestionTypeMismatch {
            expected: qtype_name(expected.qtype()).to_owned(),
            actual: question.query_type().to_string(),
        });
    }
    if question.query_class() != DNSClass::IN {
        return Err(PacketError::QuestionClassMismatch);
    }
    Ok(())
}

/// Validate a raw DNS response against its original query. This function
/// deliberately does not establish source-address authenticity, which must
/// be checked by Stage 3's transport. A matched negative RCODE is a reply.
///
/// Truncated messages require a complete valid header and echoed question
/// but intentionally do not require a complete answer section. For TC=0,
/// all declared sections must decode and no trailing bytes may remain.
pub fn validate_response(
    bytes: &[u8],
    expected: &QueryPacket,
) -> Result<ValidatedResponse, PacketError> {
    check_message_length(bytes)?;

    let mut header_decoder = BinDecoder::new(bytes);
    let header =
        Header::read(&mut header_decoder).map_err(|err| PacketError::Decode(err.to_string()))?;
    if header.id() != expected.id() {
        return Err(PacketError::TransactionIdMismatch {
            expected: expected.id(),
            actual: header.id(),
        });
    }
    if header.message_type() != MessageType::Response {
        return Err(PacketError::NotResponse);
    }
    if header.op_code() != OpCode::Query {
        return Err(PacketError::UnexpectedOpcode);
    }
    if header.query_count() != 1 {
        return Err(PacketError::QuestionCount {
            actual: header.query_count(),
        });
    }

    let question =
        Query::read(&mut header_decoder).map_err(|err| PacketError::Decode(err.to_string()))?;
    validate_question(&question, expected)?;

    if header.truncated() {
        return Ok(ValidatedResponse::Truncated(TruncatedResponse {
            id: expected.id(),
            domain: expected.domain().to_owned(),
            qtype: expected.qtype(),
            header_rcode: u16::from(header.response_code()),
        }));
    }

    let mut decoder = BinDecoder::new(bytes);
    let message =
        Message::read(&mut decoder).map_err(|err| PacketError::Decode(err.to_string()))?;
    if !decoder.is_empty() {
        return Err(PacketError::TrailingBytes);
    }

    let mut answers = Vec::with_capacity(message.answers().len());
    let mut observed_addresses = Vec::new();
    for record in message.answers() {
        let data = record.data();
        answers.push(AnswerRecord {
            owner: record.name().to_ascii(),
            record_type: record.record_type().to_string(),
            dns_class: record.dns_class().to_string(),
            ttl_secs: record.ttl(),
            data: data.to_string(),
        });
        if record.dns_class() == DNSClass::IN {
            match (expected.qtype(), data) {
                (QueryType::A, RData::A(address)) => {
                    observed_addresses.push(address.to_string());
                }
                (QueryType::Aaaa, RData::AAAA(address)) => {
                    observed_addresses.push(address.to_string());
                }
                _ => {}
            }
        }
    }
    observed_addresses.sort_unstable();
    observed_addresses.dedup();

    let code = u16::from(message.response_code());
    Ok(ValidatedResponse::Complete(CompleteResponse {
        id: message.id(),
        domain: expected.domain().to_owned(),
        qtype: expected.qtype(),
        rcode: code,
        rcode_name: rcode_name(code),
        authoritative: message.authoritative(),
        recursion_available: message.recursion_available(),
        authentic_data_flag: message.authentic_data(),
        answers,
        observed_addresses,
        authority_count: header.name_server_count(),
        additional_count: header.additional_count(),
    }))
}
