use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_rusif");

#[test]
fn help_and_version() {
    for flag in ["--help", "--version"] {
        assert!(Command::new(BIN)
            .arg(flag)
            .output()
            .unwrap()
            .status
            .success());
    }
}

#[test]
fn plan_cli_produces_json_without_network() {
    let output = Command::new(BIN)
        .args(["plan", "--config", "examples/scan.json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["planned_attempts"].as_u64(), Some(30));
    assert_eq!(report["dry_run"].as_bool(), Some(true));
}

#[test]
fn missing_config_and_invalid_port_fail() {
    for args in [
        ["plan", "--config", "missing.json"],
        ["serve", "--port", "0"],
    ] {
        assert!(!Command::new(BIN)
            .args(args)
            .output()
            .unwrap()
            .status
            .success());
    }
}
