use holm_ir::IslandIr;
use holm_validator::validate_candidate;

fn main() {
    let path = std::env::args().nth(1).expect("json path");
    let raw = std::fs::read_to_string(&path).expect("read");
    let ir: IslandIr = serde_json::from_str(&raw).expect("parse IslandIr");
    let report = validate_candidate(None, &ir, None, 1_766_000_000_000, 0);
    println!("error count: {}", report.errors.len());
    for e in &report.errors {
        println!(
            "G{} [{}] {} :: expected={} actual={} hint={}",
            e.gate, e.code, e.path, e.expected, e.actual, e.hint
        );
    }
}
