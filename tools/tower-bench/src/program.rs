//! Puts a program into the Tower, and puts the old settings back.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bowties_core::automaton::tower::generator::TowerProgram;
use lcc_rs::{EventID, NodeID};
use serde::{Deserialize, Serialize};

use crate::bus::{BusError, TowerBus};
use crate::layout::{BlockEvents, Field, TowerFields};

#[derive(Debug, thiserror::Error)]
pub enum ProgramError {
    #[error(transparent)]
    Bus(#[from] BusError),
    #[error("{0}")]
    Backup(String),
    #[error(
        "the Tower's own events are not the ones in the layout ({}); the layout needs to be \
         captured again",
        .0.join(", ")
    )]
    Stale(Vec<String>),
    #[error("{0} did not read back as written")]
    ReadBack(String),
    #[error("the Tower reports syntax errors: {}", .0.join("; "))]
    Syntax(Vec<String>),
    #[error("{cause}\nThe original settings are in {}; `restore` puts them back.", .backup.display())]
    Load { cause: Box<ProgramError>, backup: PathBuf },
}

#[derive(Debug)]
pub struct LoadReport {
    /// The fields that were written.
    pub written: Vec<String>,
    pub backup: PathBuf,
}

#[derive(Debug)]
pub struct RestoreReport {
    pub written: Vec<String>,
    /// What the Tower says of the restored program, if it has errors.
    pub syntax_errors: Option<Vec<String>>,
    /// Where the used backup now is.
    pub renamed: PathBuf,
}

/// Where the settings `tower` had before the bench are kept.
pub fn backup_path(dir: &Path, tower: NodeID) -> PathBuf {
    dir.join(format!("tower-{}.backup.yaml", tower.to_canonical()))
}

/// How long the Tower has to report whether its program compiled.
const SYNTAX_WAIT: Duration = Duration::from_secs(5);

/// What one field should hold.
struct Item {
    name: String,
    field: Field,
    want: Want,
}

enum Want {
    /// Text up to a NUL; what follows it does not matter.
    Text(String),
    Bytes(Vec<u8>),
}

impl Want {
    fn held_by(&self, current: &[u8]) -> bool {
        match self {
            Want::Text(text) => current.split(|b| *b == 0).next() == Some(text.as_bytes()),
            Want::Bytes(bytes) => current == bytes,
        }
    }

    fn to_write(&self) -> Vec<u8> {
        match self {
            Want::Text(text) => text.bytes().chain([0]).collect(),
            Want::Bytes(bytes) => bytes.clone(),
        }
    }
}

/// Every field a load sets. Panics if `blocks` does not fit the program.
fn items(fields: &TowerFields, program: &TowerProgram, blocks: &[BlockEvents]) -> Vec<Item> {
    assert_eq!(program.inputs.len(), blocks.len(), "events for each block");
    assert!(program.groups.len() <= fields.logic_groups.len(), "a generated program fits");
    let groups = fields.logic_groups.iter().enumerate().map(|(index, field)| Item {
        name: format!("Logic group {}", index + 1),
        field: *field,
        want: Want::Text(program.groups.get(index).cloned().unwrap_or_default()),
    });
    let events = program.inputs.iter().zip(blocks).flat_map(|((_, address), block)| {
        let pair = fields.inputs[address];
        [("True", pair.on_true, block.clear), ("False", pair.on_false, block.occupied)].map(
            |(name, held, event)| Item {
                name: format!("{address} {name} event"),
                field: held.field,
                want: Want::Bytes(event.0.to_vec()),
            },
        )
    });
    groups.chain(events).collect()
}

/// The original settings of one Tower, as saved in a file.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Backup {
    tower: String,
    build_successful: String,
    syntax_error: String,
    syntax_messages: Vec<Place>,
    fields: Vec<Saved>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Place {
    space: u8,
    offset: u32,
    size: u32,
}

#[derive(Debug, Serialize, Deserialize)]
struct Saved {
    name: String,
    #[serde(flatten)]
    place: Place,
    /// Hex.
    bytes: String,
}

impl From<Field> for Place {
    fn from(field: Field) -> Self {
        Place { space: field.space, offset: field.offset, size: field.size }
    }
}

impl From<Place> for Field {
    fn from(place: Place) -> Self {
        Field { space: place.space, offset: place.offset, size: place.size }
    }
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

impl Backup {
    fn read(path: &Path, tower: NodeID) -> Result<Self, ProgramError> {
        let failed = |why: String| ProgramError::Backup(format!("{}: {why}", path.display()));
        let text = std::fs::read_to_string(path).map_err(|e| failed(e.to_string()))?;
        let backup: Backup =
            serde_yaml_ng::from_str(&text).map_err(|e| failed(e.to_string()))?;
        if backup.tower != tower.to_canonical() {
            return Err(failed(format!(
                "this is the backup of Tower {}, not of {}",
                backup.tower,
                tower.to_canonical()
            )));
        }
        Ok(backup)
    }

    /// Replaces the file whole, and returns once it is on disk. Makes its folder.
    fn save(&self, path: &Path) -> Result<(), ProgramError> {
        let failed = |why: String| ProgramError::Backup(format!("{}: {why}", path.display()));
        let text = serde_yaml_ng::to_string(self).map_err(|e| failed(e.to_string()))?;
        let part = path.with_extension("part");
        let write = || {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            let mut file = std::fs::File::create(&part)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&part, path)
        };
        write().map_err(|e: std::io::Error| failed(e.to_string()))
    }

    fn event(&self, hex: &str) -> Result<EventID, ProgramError> {
        EventID::from_hex_string(hex).map_err(|e| ProgramError::Backup(e.to_string()))
    }
}

/// The events and messages that say whether the program compiled.
struct Syntax {
    success: EventID,
    error: EventID,
    messages: Vec<Field>,
}

/// Reboots the Tower, and gives its syntax errors if its program has any.
async fn reboot(bus: &TowerBus, syntax: &Syntax) -> Result<Option<Vec<String>>, ProgramError> {
    let mut after = bus.reboot().await?;
    let events = [syntax.success, syntax.error];
    let reported = after.wait_for_event(&events, SYNTAX_WAIT).await?;
    if reported == Some(syntax.success) {
        return Ok(None);
    }
    let mut messages = Vec::new();
    for field in &syntax.messages {
        let bytes = bus.read(*field).await?;
        let text = bytes.split(|b| *b == 0).next().unwrap_or_default();
        if !text.is_empty() {
            messages.push(String::from_utf8_lossy(text).into_owned());
        }
    }
    Ok((reported.is_some() || !messages.is_empty()).then_some(messages))
}

/// Writes each of `writes`, then reads each back.
async fn write_and_verify(
    bus: &TowerBus,
    writes: &[(String, Field, Vec<u8>)],
) -> Result<Vec<String>, ProgramError> {
    for (_, field, bytes) in writes {
        bus.write(*field, bytes).await?;
    }
    for (name, field, bytes) in writes {
        if !bus.read(*field).await?.starts_with(bytes) {
            return Err(ProgramError::ReadBack(name.clone()));
        }
    }
    if !writes.is_empty() {
        bus.update_complete().await?;
    }
    Ok(writes.iter().map(|(name, ..)| name.clone()).collect())
}

/// Fails unless the events the Tower itself sends are still the layout's: the
/// ones its outputs and its syntax check report with.
async fn check_own_events(
    bus: &TowerBus,
    fields: &TowerFields,
    program: &TowerProgram,
) -> Result<(), ProgramError> {
    let mut held = Vec::new();
    for (_, address) in &program.outputs {
        let pair = fields.outputs[address];
        held.push((format!("{address} True event"), pair.on_true));
        held.push((format!("{address} False event"), pair.on_false));
    }
    held.push(("Build Successful event".to_string(), fields.build_successful));
    held.push(("Syntax Error event".to_string(), fields.syntax_error));
    let mut differs = Vec::new();
    for (name, field) in held {
        if bus.read(field.field).await? != field.event.0 {
            differs.push(name);
        }
    }
    match differs.is_empty() {
        true => Ok(()),
        false => Err(ProgramError::Stale(differs)),
    }
}

/// Saves what will be replaced, writes the program and the block events,
/// reboots and checks that the program compiled.
///
/// `blocks` are the events for the program's inputs, in order. A backup already
/// there keeps what it holds, and only gains fields it lacks.
pub async fn load(
    bus: &TowerBus,
    fields: &TowerFields,
    program: &TowerProgram,
    blocks: &[BlockEvents],
    backup_dir: &Path,
) -> Result<LoadReport, ProgramError> {
    check_own_events(bus, fields, program).await?;
    let path = backup_path(backup_dir, bus.tower());
    let existing = path
        .try_exists()
        .map_err(|e| ProgramError::Backup(format!("{}: {e}", path.display())))?;
    let mut backup = match existing {
        true => Backup::read(&path, bus.tower())?,
        false => Backup {
            tower: bus.tower().to_canonical(),
            build_successful: fields.build_successful.event.to_canonical(),
            syntax_error: fields.syntax_error.event.to_canonical(),
            syntax_messages: fields.syntax_messages.iter().map(|f| (*f).into()).collect(),
            fields: Vec::new(),
        },
    };

    let mut writes = Vec::new();
    let mut added = !existing;
    for item in items(fields, program, blocks) {
        let current = bus.read(item.field).await?;
        if !backup.fields.iter().any(|saved| saved.place.offset == item.field.offset) {
            backup.fields.push(Saved {
                name: item.name.clone(),
                place: item.field.into(),
                bytes: to_hex(&current),
            });
            added = true;
        }
        if !item.want.held_by(&current) {
            writes.push((item.name, item.field, item.want.to_write()));
        }
    }
    if added {
        backup.save(&path)?;
    }

    let syntax = Syntax {
        success: fields.build_successful.event,
        error: fields.syntax_error.event,
        messages: fields.syntax_messages.clone(),
    };
    let changed = async {
        let written = write_and_verify(bus, &writes).await?;
        match reboot(bus, &syntax).await? {
            Some(errors) => Err(ProgramError::Syntax(errors)),
            None => Ok(written),
        }
    };
    match changed.await {
        Ok(written) => Ok(LoadReport { written, backup: path }),
        Err(cause) => Err(ProgramError::Load { cause: Box::new(cause), backup: path }),
    }
}

/// What differs between the Tower and this program and these events. Only reads.
pub async fn check(
    bus: &TowerBus,
    fields: &TowerFields,
    program: &TowerProgram,
    blocks: &[BlockEvents],
) -> Result<Vec<String>, ProgramError> {
    check_own_events(bus, fields, program).await?;
    let mut differs = Vec::new();
    for item in items(fields, program, blocks) {
        if !item.want.held_by(&bus.read(item.field).await?) {
            differs.push(item.name);
        }
    }
    Ok(differs)
}

/// Puts the settings in `backup` back, and retires the file.
pub async fn restore(bus: &TowerBus, backup: &Path) -> Result<RestoreReport, ProgramError> {
    let saved = Backup::read(backup, bus.tower())?;
    let syntax = Syntax {
        success: saved.event(&saved.build_successful)?,
        error: saved.event(&saved.syntax_error)?,
        messages: saved.syntax_messages.iter().map(|place| (*place).into()).collect(),
    };
    // Every entry is decoded before anything is written.
    let mut originals = Vec::new();
    for entry in &saved.fields {
        let bytes = from_hex(&entry.bytes)
            .filter(|bytes| bytes.len() == entry.place.size as usize)
            .ok_or_else(|| {
                ProgramError::Backup(format!("{}: {} is damaged", backup.display(), entry.name))
            })?;
        originals.push((entry.name.clone(), Field::from(entry.place), bytes));
    }
    let mut writes = Vec::new();
    for (name, field, bytes) in originals {
        if bus.read(field).await? != bytes {
            writes.push((name, field, bytes));
        }
    }
    let written = write_and_verify(bus, &writes).await?;
    let syntax_errors = reboot(bus, &syntax).await?;
    let renamed = retire(backup)?;
    Ok(RestoreReport { written, syntax_errors, renamed })
}

/// Renames a used backup, so that the next load saves afresh.
fn retire(backup: &Path) -> Result<PathBuf, ProgramError> {
    let stem = backup.file_stem().unwrap_or_default().to_string_lossy();
    let stem = stem.strip_suffix(".backup").unwrap_or(&stem);
    let renamed = (1..)
        .map(|n| backup.with_file_name(format!("{stem}.restored-{n}.yaml")))
        .find(|path| !path.exists())
        .expect("a number not yet used");
    std::fs::rename(backup, &renamed)
        .map_err(|e| ProgramError::Backup(format!("{}: {e}", backup.display())))?;
    Ok(renamed)
}
