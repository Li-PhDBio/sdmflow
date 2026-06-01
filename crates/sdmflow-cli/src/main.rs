use std::env;
use std::process::ExitCode;

const HELP: &str = "\
sdmflow

Usage:
  sdmflow <COMMAND>
  sdmflow --help

Commands:
  doctor    Check the local sdmflow environment
  import    Import source data
  status    Show workflow status
  pause     Pause a workflow
  resume    Resume a paused workflow
  diagnose  Collect diagnostic information
";

fn main() -> ExitCode {
    let mut args = env::args().skip(1);

    match args.next().as_deref() {
        None | Some("--help") | Some("-h") => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        Some(command @ ("doctor" | "import" | "status" | "pause" | "resume" | "diagnose")) => {
            println!("sdmflow {command}: command scaffold is ready");
            ExitCode::SUCCESS
        }
        Some(command) => {
            eprintln!("error[SDMFLOW_UNKNOWN_COMMAND]: unknown command {command:?}");
            eprintln!("Run `sdmflow --help` to list available commands.");
            ExitCode::from(2)
        }
    }
}
