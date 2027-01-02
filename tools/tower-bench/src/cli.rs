//! The command line.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use bowties_core::layout::types::{AdapterType, ConnectionConfig};
use clap::{CommandFactory, Parser, Subcommand};
use lcc_rs::NodeID;

use crate::scenario::all_scenarios;
use crate::trains::Train;

/// Where backups and reports go unless told otherwise: the repository's ignored
/// `temp` folder, from whichever folder the bench is run.
fn default_out() -> PathBuf {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2);
    repository.expect("the crate is in tools/").join("temp").join("tower-bench")
}

/// Bench-tests a generated APB program on a real Tower LCC+Q.
#[derive(Debug, Parser)]
#[command(name = "tower-bench", about)]
pub struct Cli {
    /// The saved layout folder. Only read.
    #[arg(long, global = true)]
    pub layout: Option<PathBuf>,
    /// Which of the layout's connections, if it has more than one.
    #[arg(long, global = true)]
    pub connection: Option<String>,
    /// Use this serial port in place of the layout's.
    #[arg(long, global = true)]
    pub port: Option<String>,
    /// The Tower's node ID, if the layout has more than one Tower.
    #[arg(long, global = true, value_parser = NodeID::from_hex_string)]
    pub tower: Option<NodeID>,
    /// Blocks in the section, from Logic input I0.0 or Port I/O line 1.
    #[arg(long, global = true, default_value_t = 4, value_parser = blocks)]
    pub blocks: usize,
    /// Where backups and reports go.
    #[arg(long, global = true, default_value_os_t = default_out())]
    pub out: PathBuf,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, PartialEq, Eq, Subcommand)]
pub enum Command {
    /// Say whether the Tower holds the program, and what differs. Only reads.
    Check,
    /// Load the faked-event program if needed and run the scripted scenarios.
    Run {
        /// Only these scenarios, such as 1,6,10.
        #[arg(long, value_delimiter = ',', value_parser = scenario)]
        only: Vec<u8>,
    },
    /// Load the detector events and run the tests with real trains.
    Trains {
        /// Only these tests, such as T1,8a.
        #[arg(long, value_delimiter = ',')]
        only: Vec<Train>,
    },
    /// Put the Tower's original settings back.
    Restore,
}

fn blocks(text: &str) -> Result<usize, String> {
    let blocks = text.parse().ok().filter(|blocks| (2..=8).contains(blocks));
    blocks.ok_or_else(|| "a section here has 2 to 8 blocks".to_string())
}

fn scenario(text: &str) -> Result<u8, String> {
    let known = all_scenarios();
    let number = text.parse().ok().filter(|number| known.contains(number));
    number.ok_or_else(|| {
        let known: Vec<String> = known.iter().map(u8::to_string).collect();
        format!("the scenarios are {}", known.join(", "))
    })
}

pub fn parse<I, T>(args: I) -> Result<Cli, clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let cli = Cli::try_parse_from(args)?;
    // Clap cannot require an option that may follow the command.
    if cli.layout.is_none() {
        let missing = clap::error::ErrorKind::MissingRequiredArgument;
        return Err(Cli::command().error(missing, "--layout <LAYOUT> is required"));
    }
    Ok(cli)
}

/// `connection` with its serial port replaced by `port`, if one is given.
pub fn with_port(
    mut connection: ConnectionConfig,
    port: Option<&str>,
) -> Result<ConnectionConfig, String> {
    if let Some(port) = port {
        if connection.adapter_type == AdapterType::Tcp {
            return Err(format!(
                "connection '{}' is not serial, so --port does not apply to it",
                connection.name
            ));
        }
        connection.serial_port = Some(port.to_string());
    }
    Ok(connection)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bowties_core::layout::types::FlowControl;

    fn args(rest: &str) -> Result<Cli, String> {
        let line = format!("tower-bench --layout some/layout {rest}");
        parse(line.split_whitespace()).map_err(|error| error.to_string())
    }

    #[test]
    fn defaults_are_four_blocks_and_the_ignored_temp_folder() {
        let cli = args("check").unwrap();
        assert_eq!(cli.command, Command::Check);
        assert_eq!(cli.blocks, 4);
        assert!(cli.out.ends_with("temp/tower-bench"), "{:?}", cli.out);
        assert!(cli.out.is_absolute(), "the same from every folder: {:?}", cli.out);
        assert_eq!((cli.connection, cli.port, cli.tower), (None, None, None));
    }

    #[test]
    fn global_options_are_read() {
        let cli = args("restore --connection main --port COM9 --tower 02.01.57.00.00.01 --blocks 5 --out x")
            .unwrap();
        assert_eq!(cli.command, Command::Restore);
        assert_eq!(cli.connection.as_deref(), Some("main"));
        assert_eq!(cli.port.as_deref(), Some("COM9"));
        assert_eq!(cli.tower, Some(NodeID([0x02, 0x01, 0x57, 0, 0, 0x01])));
        assert_eq!(cli.blocks, 5);
        assert_eq!(cli.out, PathBuf::from("x"));
    }

    #[test]
    fn only_takes_the_scenarios_that_exist() {
        assert_eq!(args("run").unwrap().command, Command::Run { only: vec![] });
        let chosen = args("run --only 1,6,10").unwrap().command;
        assert_eq!(chosen, Command::Run { only: vec![1, 6, 10] });
        for wrong in ["8", "12", "0", "one"] {
            let error = args(&format!("run --only {wrong}")).unwrap_err();
            assert!(error.contains(wrong), "{error}");
        }
        let chosen = args("trains --only t1,8A").unwrap().command;
        assert_eq!(chosen, Command::Trains { only: vec![Train::Eastbound, Train::CutLeftInPlace] });
        assert!(args("trains --only T3").unwrap_err().contains("T3"));
    }

    #[test]
    fn the_layout_is_required_and_may_follow_the_command() {
        let error = parse(["tower-bench", "check"]).unwrap_err().to_string();
        assert!(error.contains("--layout"), "{error}");
        let cli = parse(["tower-bench", "check", "--layout", "some/layout"]).unwrap();
        assert_eq!(cli.layout, Some(PathBuf::from("some/layout")));
    }

    #[test]
    fn a_section_has_two_to_eight_blocks() {
        assert!(args("check --blocks 1").is_err());
        assert!(args("check --blocks 9").is_err());
        assert!(args("check --blocks 8").is_ok());
    }

    fn connection(adapter_type: AdapterType) -> ConnectionConfig {
        ConnectionConfig {
            id: "id".into(),
            name: "main".into(),
            adapter_type,
            host: None,
            port: None,
            serial_port: Some("COM1".into()),
            baud_rate: None,
            flow_control: FlowControl::None,
        }
    }

    #[test]
    fn port_overrides_the_serial_port_only() {
        let serial = connection(AdapterType::GridConnectSerial);
        let moved = with_port(serial.clone(), Some("COM9")).unwrap();
        assert_eq!(moved.serial_port.as_deref(), Some("COM9"));
        assert_eq!(with_port(serial, None).unwrap().serial_port.as_deref(), Some("COM1"));
        let error = with_port(connection(AdapterType::Tcp), Some("COM9")).unwrap_err();
        assert!(error.contains("main"), "{error}");
    }
}
