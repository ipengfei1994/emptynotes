use clap::Parser;
use emptynotes::cli::parser::CliArgs;
use emptynotes::error::AppError;

fn main() -> Result<(), AppError> {
    let args = CliArgs::parse();
    emptynotes::cli::commands::run(args)?;
    Ok(())
}
