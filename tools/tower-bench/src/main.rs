use std::process::ExitCode;

use tower_bench::bus::TowerBus;
use tower_bench::cli::{self, Cli, Command};
use tower_bench::commands::{self, Setup};
use tower_bench::layout::BenchLayout;
use tower_bench::runner::Output;

struct Console;

impl Output for Console {
    fn say(&mut self, text: &str) {
        println!("{text}");
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = cli::parse(std::env::args_os()).unwrap_or_else(|error| error.exit());
    match bench(cli).await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn bench(cli: Cli) -> Result<bool, Box<dyn std::error::Error>> {
    let dir = cli.layout.expect("parsing requires it");
    let layout = BenchLayout::load(&dir, cli.tower, cli.connection.as_deref())?;
    let connection = cli::with_port(layout.connection.clone(), cli.port.as_deref())?;
    // Refused events stop the bench before it connects.
    let events = match cli.command {
        Command::Check | Command::Run { .. } => layout.faked_events(cli.blocks)?,
        Command::Trains { .. } => layout.detector_events(cli.blocks)?,
        Command::Restore => Vec::new(),
    };
    let setup = Setup { fields: &layout.fields, events, out_dir: &cli.out };
    let folder = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let out = &mut Console;

    let bus = TowerBus::connect(&connection, layout.tower).await?;
    let passed = match &cli.command {
        Command::Check => commands::check(&bus, &setup, out).await,
        Command::Run { only } => commands::run(&bus, &setup, only, &folder, out).await,
        Command::Trains { only } => commands::trains(&bus, &setup, only, &folder, out).await,
        Command::Restore => commands::restore(&bus, &cli.out, out).await,
    };
    bus.close().await;
    Ok(passed?)
}
