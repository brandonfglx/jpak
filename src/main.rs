use std::process::ExitCode;

fn main() -> ExitCode {
	match jpak::run() {
		Ok(()) => ExitCode::SUCCESS,
		Err(error) => {
			eprintln!("jpak: error: {error:#}");
			failure_code(&error)
		}
	}
}

fn failure_code(error: &anyhow::Error) -> ExitCode {
	for cause in error.chain() {
		if let Some(exit) = cause.downcast_ref::<jpak::lang::command::ExitStatusError>()
			&& let Some(code) = exit.code()
			&& (1..=255).contains(&code)
		{
			return ExitCode::from(code as u8);
		}
	}

	ExitCode::FAILURE
}
