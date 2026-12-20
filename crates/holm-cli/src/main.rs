use std::io::{self, Write};
use std::process::ExitCode;

use holm_cli::{execute_cli, parse_args};

fn install_redacted_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let location = info
            .location()
            .map(|loc| format!("{}:{}", loc.file(), loc.line()))
            .unwrap_or_else(|| "unknown".to_string());
        let _ = writeln!(
            io::stderr(),
            "[holm] fatal panic at {location} (payload redacted)"
        );
    }));
}

fn main() -> ExitCode {
    install_redacted_panic_hook();

    let args = std::env::args().skip(1);
    let parsed = match parse_args(args) {
        Ok(p) => p,
        Err(err) => {
            let encoded = serde_json::to_string(&err.to_json()).unwrap_or_else(|_| err.to_string());
            let _ = writeln!(io::stderr(), "{encoded}");
            return ExitCode::FAILURE;
        }
    };

    if let Err(err) = execute_cli(parsed) {
        let encoded = serde_json::to_string(&err.to_json()).unwrap_or_else(|_| err.to_string());
        let _ = writeln!(io::stderr(), "{encoded}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
