use hickory_proto::{
    op::{Message, MessageType, OpCode},
    rr::{DNSClass, RecordType},
};
use rusif::{
    dns::packet::{
        build_query, build_query_with_id, rcode_name, validate_response, CompleteResponse,
        PacketError, QueryPacket, ValidatedResponse, MAX_DNS_MESSAGE_BYTES,
    },
    models::QueryType,
};

const ID: u16 = 0x1234;
const QUESTION_END: usize = 29;

fn hex(input: &str) -> Vec<u8> {
    input
        .split_whitespace()
        .map(|octet| u8::from_str_radix(octet, 16).expect("fixture octet"))
        .collect()
}

fn a_query() -> QueryPacket {
    build_query_with_id("example.com", QueryType::A, ID).unwrap()
}

fn fixture_a() -> Vec<u8> {
    hex(include_str!("fixtures/a_response.hex"))
}

fn fixture_aaaa() -> Vec<u8> {
    hex(include_str!("fixtures/aaaa_response.hex"))
}

fn fixture_nxdomain() -> Vec<u8> {
    hex(include_str!("fixtures/nxdomain_response.hex"))
}

fn fixture_tc() -> Vec<u8> {
    hex(include_str!("fixtures/truncated_response.hex"))
}

fn complete(bytes: &[u8], query: &QueryPacket) -> CompleteResponse {
    match validate_response(bytes, query).expect("matching complete response") {
        ValidatedResponse::Complete(response) => response,
        ValidatedResponse::Truncated(_) => panic!("expected a complete response"),
    }
}

#[test]
fn exact_a_query_wire_format() {
    let query = a_query();
    let expected = hex("12 34 01 00 00 01 00 00 00 00 00 00
         07 65 78 61 6d 70 6c 65 03 63 6f 6d 00 00 01 00 01");
    assert_eq!(query.wire(), expected.as_slice());
    assert_eq!(query.domain(), "example.com.");
}

#[test]
fn aaaa_query_contains_correct_type_and_flags() {
    let query = build_query_with_id("EXAMPLE.com.", QueryType::Aaaa, ID).unwrap();
    let message = Message::from_vec(query.wire()).unwrap();
    let question = message.query().unwrap();
    assert_eq!(message.id(), ID);
    assert_eq!(message.message_type(), MessageType::Query);
    assert_eq!(message.op_code(), OpCode::Query);
    assert!(message.recursion_desired());
    assert_eq!(message.queries().len(), 1);
    assert_eq!(question.query_type(), RecordType::AAAA);
    assert_eq!(question.query_class(), DNSClass::IN);
    assert_eq!(query.domain(), "example.com.");
}

#[test]
fn random_transaction_id_is_encoded_consistently() {
    let query = build_query("example.com", QueryType::A).unwrap();
    let encoded_id = u16::from_be_bytes([query.wire()[0], query.wire()[1]]);
    assert_eq!(encoded_id, query.id());
    // A random ID can legitimately repeat: no probabilistic uniqueness test.
}

#[test]
fn rejects_invalid_domain_before_encoding() {
    for domain in ["https://example.com", "", "bad..example", "-bad.com"] {
        assert!(matches!(
            build_query_with_id(domain, QueryType::A, ID),
            Err(PacketError::InvalidDomain(_))
        ));
    }
}

#[test]
fn parses_compressed_a_response_and_ttl() {
    let response = complete(&fixture_a(), &a_query());
    assert_eq!(response.rcode, 0);
    assert_eq!(response.rcode_name, "NOERROR");
    assert!(response.recursion_available);
    assert!(!response.authoritative);
    assert_eq!(response.observed_addresses, vec!["192.0.2.10"]);
    assert_eq!(response.answers.len(), 1);
    assert_eq!(response.answers[0].ttl_secs, 300);
    assert_eq!(response.answers[0].owner, "example.com.");
    assert_eq!(response.answers[0].record_type, "A");
}

#[test]
fn parses_aaaa_response_and_ttl() {
    let query = build_query_with_id("example.com", QueryType::Aaaa, ID).unwrap();
    let response = complete(&fixture_aaaa(), &query);
    assert_eq!(response.observed_addresses, vec!["2001:db8::10"]);
    assert_eq!(response.answers[0].ttl_secs, 120);
    assert_eq!(response.answers[0].record_type, "AAAA");
}

#[test]
fn negative_rcodes_are_valid_replies() {
    for (low_code, name) in [(2, "SERVFAIL"), (3, "NXDOMAIN"), (5, "REFUSED")] {
        let mut bytes = fixture_nxdomain();
        bytes[3] = 0x80 | low_code;
        let response = complete(&bytes, &a_query());
        assert_eq!(response.rcode, u16::from(low_code));
        assert_eq!(response.rcode_name, name);
        assert!(response.observed_addresses.is_empty());
    }
}

#[test]
fn noerror_without_addresses_is_not_fabricated() {
    let mut bytes = fixture_nxdomain();
    bytes[3] = 0x80;
    let response = complete(&bytes, &a_query());
    assert_eq!(response.rcode_name, "NOERROR");
    assert!(response.answers.is_empty());
    assert!(response.observed_addresses.is_empty());
}

#[test]
fn accepts_case_insensitive_echoed_question() {
    let mut bytes = fixture_a();
    // Change the spelling of the first label in the echoed QNAME.
    bytes[13] = b'E';
    let response = complete(&bytes, &a_query());
    assert_eq!(response.observed_addresses, vec!["192.0.2.10"]);
}

#[test]
fn rejects_transaction_id_mismatch() {
    let mut bytes = fixture_a();
    bytes[0] = 0xff;
    assert!(matches!(
        validate_response(&bytes, &a_query()),
        Err(PacketError::TransactionIdMismatch { .. })
    ));
}

#[test]
fn rejects_query_instead_of_response() {
    let query = a_query();
    assert!(matches!(
        validate_response(query.wire(), &query),
        Err(PacketError::NotResponse)
    ));
}

#[test]
fn rejects_unexpected_opcode() {
    let mut bytes = fixture_a();
    bytes[2] |= 0x10; // STATUS (opcode 2), not QUERY.
    assert!(matches!(
        validate_response(&bytes, &a_query()),
        Err(PacketError::UnexpectedOpcode)
    ));
}

#[test]
fn rejects_wrong_question_count() {
    let mut bytes = fixture_a();
    bytes[5] = 0;
    assert!(matches!(
        validate_response(&bytes, &a_query()),
        Err(PacketError::QuestionCount { actual: 0 })
    ));
    bytes[5] = 2;
    assert!(matches!(
        validate_response(&bytes, &a_query()),
        Err(PacketError::QuestionCount { actual: 2 })
    ));
}

#[test]
fn rejects_qname_mismatch() {
    let mut bytes = fixture_a();
    bytes[13] = b'x';
    assert!(matches!(
        validate_response(&bytes, &a_query()),
        Err(PacketError::QuestionNameMismatch { .. })
    ));
}

#[test]
fn rejects_qtype_mismatch() {
    assert!(matches!(
        validate_response(&fixture_aaaa(), &a_query()),
        Err(PacketError::QuestionTypeMismatch { .. })
    ));
}

#[test]
fn rejects_qclass_mismatch() {
    let mut bytes = fixture_a();
    bytes[28] = 3; // CH, not IN.
    assert!(matches!(
        validate_response(&bytes, &a_query()),
        Err(PacketError::QuestionClassMismatch)
    ));
}

#[test]
fn truncated_matching_question_is_distinct_from_complete_reply() {
    let response = validate_response(&fixture_tc(), &a_query()).unwrap();
    match response {
        ValidatedResponse::Truncated(response) => {
            assert_eq!(response.id, ID);
            assert_eq!(response.header_rcode, 0);
        }
        ValidatedResponse::Complete(_) => panic!("TC=1 must never be a complete reply"),
    }
}

#[test]
fn truncated_bad_identity_is_rejected() {
    let mut bytes = fixture_tc();
    bytes[0] = 0x99;
    assert!(matches!(
        validate_response(&bytes, &a_query()),
        Err(PacketError::TransactionIdMismatch { .. })
    ));
    let mut bytes = fixture_tc();
    bytes[13] = b'x';
    assert!(matches!(
        validate_response(&bytes, &a_query()),
        Err(PacketError::QuestionNameMismatch { .. })
    ));
}

#[test]
fn truncated_missing_question_is_rejected() {
    let bytes = fixture_tc();
    assert!(matches!(
        validate_response(&bytes[..12], &a_query()),
        Err(PacketError::Decode(_))
    ));
}

#[test]
fn complete_response_with_short_answer_is_rejected() {
    let mut bytes = fixture_tc();
    bytes[2] &= !0x02; // clear TC while leaving an incomplete answer.
    assert!(matches!(
        validate_response(&bytes, &a_query()),
        Err(PacketError::Decode(_))
    ));
}

#[test]
fn rejects_short_and_oversized_messages() {
    for size in [0, 1, 11] {
        assert!(matches!(
            validate_response(&vec![0; size], &a_query()),
            Err(PacketError::TooShort { .. })
        ));
    }
    assert!(matches!(
        validate_response(&vec![0; MAX_DNS_MESSAGE_BYTES + 1], &a_query()),
        Err(PacketError::TooLarge { .. })
    ));
}

#[test]
fn rejects_trailing_bytes_for_nontruncated_response() {
    let mut bytes = fixture_a();
    bytes.push(0);
    assert!(matches!(
        validate_response(&bytes, &a_query()),
        Err(PacketError::TrailingBytes)
    ));
}

#[test]
fn duplicate_address_records_are_retained_but_normalized_set_is_unique() {
    let mut bytes = fixture_a();
    bytes[7] = 2;
    let duplicate = bytes[QUESTION_END..].to_vec();
    bytes.extend_from_slice(&duplicate);
    let response = complete(&bytes, &a_query());
    assert_eq!(response.answers.len(), 2);
    assert_eq!(response.observed_addresses, vec!["192.0.2.10"]);
}

#[test]
fn additional_glue_is_not_counted_as_an_answer() {
    let mut bytes = fixture_a();
    bytes[7] = 0; // answer count
    bytes[11] = 1; // additional count; the same RR now lives in additional.
    let response = complete(&bytes, &a_query());
    assert_eq!(response.additional_count, 1);
    assert!(response.answers.is_empty());
    assert!(response.observed_addresses.is_empty());
}

#[test]
fn common_and_unknown_rcode_labels_are_stable() {
    assert_eq!(rcode_name(0), "NOERROR");
    assert_eq!(rcode_name(3), "NXDOMAIN");
    assert_eq!(rcode_name(16), "RCODE_16");
    assert_eq!(rcode_name(4095), "RCODE_4095");
}
