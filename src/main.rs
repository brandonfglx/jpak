use std::process::ExitCode;

fn main() -> ExitCode  {
    match jpak::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("jpak: error: {error:#}");
            ExitCode::FAILURE
        }
    }
}
