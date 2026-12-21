//! Offline packet-codec demonstration. Does not perform a DNS lookup.
use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{bail, Context, Result};
use clap::{Parser, ValueEnum};
use rusif::{
    dns::packet::{build_query, build_query_with_id, qtype_name, validate_response},
    models::QueryType,
};
use serde_json::json;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliQtype {
    A,
    Aaaa,
}

impl From<CliQtype> for QueryType {
    fn from(value: CliQtype) -> Self {
        match value {
            CliQtype::A => Self::A,
            CliQtype::Aaaa => Self::Aaaa,
        }
    }
}

#[derive(Debug, Parser)]
#[command(about = "Rusif Stage 2 offline DNS packet inspection")]
struct Args {
    #[arg(long, default_value = "example.com")]
    domain: String,
    #[arg(long, value_enum, default_value = "a", ignore_case = true)]
    qtype: CliQtype,
    /// Decimal fixed ID for deterministic fixtures; omit to randomize.
    #[arg(long)]
    id: Option<u16>,
    /// Optional text file of whitespace-separated hexadecimal octets.
    #[arg(long)]
    response_hex: Option<PathBuf>,
}

fn read_hex(path: &Path) -> Result<Vec<u8>> {
    let text = fs::read_to_string(path)
        .with_context(|| format!("cannot read hex fixture: {}", path.display()))?;
    let mut bytes = Vec::new();
    for octet in text.split_whitespace() {
        if octet.len() != 2 || !octet.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("invalid hex octet: {octet}");
        }
        bytes.push(u8::from_str_radix(octet, 16)?);
        if bytes.len() > 65_535 {
            bail!("hex fixture exceeds DNS message size");
        }
    }
    Ok(bytes)
}

fn main() -> Result<()> {
    let args = Args::parse();
    let qtype = QueryType::from(args.qtype);
    let query = match args.id {
        Some(id) => build_query_with_id(&args.domain, qtype, id)?,
        None => build_query(&args.domain, qtype)?,
    };
    let wire_hex = query
        .wire()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut result = json!({
        "stage": 2,
        "mode": "offline_packet_inspection",
        "network_io": false,
        "query": {
            "id": query.id(),
            "domain": query.domain(),
            "qtype": qtype_name(query.qtype()),
            "wire_bytes": query.wire().len(),
            "wire_hex": wire_hex,
        }
    });

    if let Some(path) = args.response_hex {
        let bytes = read_hex(&path)?;
        let response = validate_response(&bytes, &query)?;
        result["fixture_response"] = serde_json::to_value(response)?;
        result["fixture_response_bytes"] = json!(bytes.len());
    }
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
