//! What the bench needs from a saved layout folder: how to connect, where the
//! Tower's fields are and which events stand for the blocks.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use bowties_core::automaton::tower::{BITS_PER_AREA, GROUP_BYTES, LOGIC_GROUPS};
use bowties_core::layout::io::{read_yaml_file, NODES_DIR};
use bowties_core::layout::node_snapshot::{NodeSnapshot, SnapshotLeafValue};
use bowties_core::layout::read_manifest;
use bowties_core::layout::types::ConnectionConfig;
use lcc_rs::{EventID, NodeID};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct LayoutError(String);

/// Where a value sits in the Tower's configuration memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub space: u8,
    pub offset: u32,
    pub size: u32,
}

/// An event ID field and the value captured from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventField {
    pub field: Field,
    pub event: EventID,
}

/// The True and False events of a Logic input or output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventPair {
    pub on_true: EventField,
    pub on_false: EventField,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TowerFields {
    /// By address, such as `I0.3`.
    pub inputs: BTreeMap<String, EventPair>,
    /// By address, such as `Q0.0`.
    pub outputs: BTreeMap<String, EventPair>,
    /// Each Logic group's program text.
    pub logic_groups: Vec<Field>,
    pub build_successful: EventField,
    pub syntax_error: EventField,
    pub syntax_messages: Vec<Field>,
}

/// The events that report a block's occupancy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockEvents {
    pub clear: EventID,
    pub occupied: EventID,
}

/// A saved layout, as the bench uses it.
#[derive(Debug, Clone)]
pub struct BenchLayout {
    pub connection: ConnectionConfig,
    pub tower: NodeID,
    pub fields: TowerFields,
    config: Config,
    /// Every place in the layout's nodes that holds each event ID.
    uses: HashMap<EventID, Vec<Place>>,
}

/// One node's saved values, by path.
type Config = HashMap<Vec<String>, SnapshotLeafValue>;

#[derive(Debug, Clone)]
struct Place {
    node: String,
    path: Vec<String>,
}

const TOWER_MODEL: &str = "Tower-LCC+Q";
const EVENT_BYTES: u32 = 8;
const MESSAGE_BYTES: u32 = 64;
/// `Upon this action` values of a Port I/O producer.
const INPUT_ON: &str = "5";
const INPUT_OFF: &str = "6";

impl BenchLayout {
    /// Reads the layout folder `dir`, without changing it.
    ///
    /// `tower` may be left out when the layout has one Tower-LCC+Q, and
    /// `connection` when it has one connection.
    pub fn load(
        dir: &Path,
        tower: Option<NodeID>,
        connection: Option<&str>,
    ) -> Result<Self, LayoutError> {
        let connections = read_manifest(dir).map_err(LayoutError)?.connections;
        let nodes = read_nodes(dir)?;

        let mut uses: HashMap<EventID, Vec<Place>> = HashMap::new();
        for node in &nodes {
            for entry in node.flattened_config_entries() {
                if let Ok(event) = EventID::from_hex_string(&entry.leaf.value) {
                    let place = Place { node: node.node_key.clone(), path: entry.path };
                    uses.entry(event).or_default().push(place);
                }
            }
        }

        let node = choose_tower(&nodes, tower)?;
        let tower = node
            .node_id
            .ok_or_else(|| LayoutError(format!("node {} has no node ID", node.node_key)))?;
        let config: Config = node
            .flattened_config_entries()
            .into_iter()
            .map(|entry| (entry.path, entry.leaf))
            .collect();
        let fields = tower_fields(&config)?;
        let connection = choose_connection(connections, connection)?;
        Ok(Self { connection, tower, fields, config, uses })
    }

    /// The events to fake for each of the first `blocks` blocks: the ones
    /// captured from Logic inputs `I0.0` on.
    ///
    /// Refuses any that would disturb the layout when sent.
    pub fn faked_events(&self, blocks: usize) -> Result<Vec<BlockEvents>, LayoutError> {
        (0..blocks)
            .map(|index| {
                let address = format!("I{}.{}", index / 8, index % 8);
                let pair = self
                    .fields
                    .inputs
                    .get(&address)
                    .ok_or_else(|| LayoutError(format!("the Tower has no input {address}")))?;
                for (name, event) in [("True", pair.on_true), ("False", pair.on_false)] {
                    self.check_unused(&format!("{address} {name}"), index, name, event.event)?;
                }
                Ok(BlockEvents { clear: pair.on_true.event, occupied: pair.on_false.event })
            })
            .collect()
    }

    fn check_unused(
        &self,
        what: &str,
        index: usize,
        name: &str,
        event: EventID,
    ) -> Result<(), LayoutError> {
        if event.0 == [0; 8] {
            return Err(LayoutError(format!("the event for {what} is all zeros")));
        }
        let own_node = self.tower.to_canonical();
        let own_path = logic_path("Inputs", 'I', index, name);
        let elsewhere = self.uses.get(&event).into_iter().flatten().find(|place| {
            !(place.node == own_node && place.path == own_path)
        });
        match elsewhere {
            None => Ok(()),
            Some(place) => Err(LayoutError(format!(
                "the event for {what}, {event}, is also used by node {} at {}",
                place.node,
                place.path.join(" > ")
            ))),
        }
    }

    /// The real detectors' events for the first `blocks` blocks, which are
    /// wired to Port I/O lines 1 on.
    pub fn detector_events(&self, blocks: usize) -> Result<Vec<BlockEvents>, LayoutError> {
        (0..blocks)
            .map(|index| {
                let line = format!("Line({index})");
                let produced = |action: &str, meaning: &str| {
                    self.produced_on(&line, action)?.ok_or_else(|| {
                        LayoutError(format!(
                            "Port I/O line {} has no producer for {meaning}",
                            index + 1
                        ))
                    })
                };
                Ok(BlockEvents {
                    occupied: produced(INPUT_ON, "Input On")?,
                    clear: produced(INPUT_OFF, "Input Off")?,
                })
            })
            .collect()
    }

    /// The event the Port I/O `line` produces upon `action`, if any.
    fn produced_on(&self, line: &str, action: &str) -> Result<Option<EventID>, LayoutError> {
        for producer in 0.. {
            let name = format!("Actions/Producers({producer})");
            let path = |leaf: &str| key(&["Port I/O", line, &name, leaf]);
            let Some(upon) = self.config.get(&path("Upon this action")) else {
                break;
            };
            if upon.value == action {
                return event_field(&self.config, &path("Indicator")).map(|f| Some(f.event));
            }
        }
        Ok(None)
    }
}

fn choose_connection(
    connections: Vec<ConnectionConfig>,
    name: Option<&str>,
) -> Result<ConnectionConfig, LayoutError> {
    let names: Vec<&str> = connections.iter().map(|c| c.name.as_str()).collect();
    let names = names.join(", ");
    let found = match name {
        Some(name) => connections.iter().find(|c| c.name == name).ok_or_else(|| {
            format!("the layout has no connection named '{name}', only: {names}")
        }),
        None => match connections.as_slice() {
            [only] => Ok(only),
            [] => Err("the layout has no saved connection".to_string()),
            _ => Err(format!("choose one of the layout's connections: {names}")),
        },
    };
    found.cloned().map_err(LayoutError)
}

fn read_nodes(dir: &Path) -> Result<Vec<NodeSnapshot>, LayoutError> {
    let nodes = dir.join(NODES_DIR);
    let failed = |e: std::io::Error| LayoutError(format!("cannot read {}: {e}", nodes.display()));
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&nodes).map_err(failed)? {
        let path = entry.map_err(failed)?.path();
        if path.extension().is_some_and(|extension| extension == "yaml") {
            files.push(path);
        }
    }
    files.sort();
    files.iter().map(|path| read_yaml_file(path).map_err(LayoutError)).collect()
}

fn choose_tower(
    nodes: &[NodeSnapshot],
    wanted: Option<NodeID>,
) -> Result<&NodeSnapshot, LayoutError> {
    if let Some(wanted) = wanted {
        return nodes
            .iter()
            .find(|node| node.node_id == Some(wanted))
            .ok_or_else(|| LayoutError(format!("the layout has no node {wanted}")));
    }
    let towers: Vec<&NodeSnapshot> =
        nodes.iter().filter(|node| node.snip.model_name == TOWER_MODEL).collect();
    match towers.as_slice() {
        [only] => Ok(only),
        [] => Err(LayoutError(format!("the layout has no {TOWER_MODEL}"))),
        _ => {
            let ids: Vec<&str> = towers.iter().map(|node| node.node_key.as_str()).collect();
            Err(LayoutError(format!("choose one of the layout's Towers: {}", ids.join(", "))))
        }
    }
}

fn key(path: &[&str]) -> Vec<String> {
    path.iter().map(|part| part.to_string()).collect()
}

/// The path of the True or False field of a Logic input or output.
fn logic_path(section: &str, letter: char, index: usize, name: &str) -> Vec<String> {
    let group = format!("Group {letter}{}({})", index / 8, index % 8);
    key(&[&format!("Logic {section}"), &group, name])
}

/// The leaf at `path` and where it sits in memory.
fn leaf<'a>(
    config: &'a Config,
    path: &[String],
    size: u32,
) -> Result<(&'a SnapshotLeafValue, Field), LayoutError> {
    let missing = || LayoutError(format!("the Tower's snapshot lacks {}", path.join(" > ")));
    let leaf = config.get(path).ok_or_else(missing)?;
    let offset = leaf
        .offset
        .as_deref()
        .and_then(|text| u32::from_str_radix(text.strip_prefix("0x")?, 16).ok());
    let (space, offset) = leaf.space.zip(offset).ok_or_else(missing)?;
    Ok((leaf, Field { space, offset, size }))
}

fn event_field(config: &Config, path: &[String]) -> Result<EventField, LayoutError> {
    let (leaf, field) = leaf(config, path, EVENT_BYTES)?;
    let event = EventID::from_hex_string(&leaf.value)
        .map_err(|e| LayoutError(format!("{}: {e}", path.join(" > "))))?;
    Ok(EventField { field, event })
}

fn event_pairs(
    config: &Config,
    section: &str,
    letter: char,
) -> Result<BTreeMap<String, EventPair>, LayoutError> {
    (0..BITS_PER_AREA)
        .map(|index| {
            let field = |name| event_field(config, &logic_path(section, letter, index, name));
            let pair = EventPair { on_true: field("True")?, on_false: field("False")? };
            Ok((format!("{letter}{}.{}", index / 8, index % 8), pair))
        })
        .collect()
}

fn tower_fields(config: &Config) -> Result<TowerFields, LayoutError> {
    let syntax = "Syntax Messages";
    let logic_groups = (0..LOGIC_GROUPS)
        .map(|group| {
            let path = key(&["Conditionals", &format!("Logic({group})"), "MultiLine"]);
            // The field holds the text and its terminator.
            leaf(config, &path, GROUP_BYTES as u32 + 1).map(|(_, field)| field)
        })
        .collect::<Result<_, _>>()?;
    let syntax_event =
        |name| event_field(config, &key(&[syntax, "Syntax Events", name]));
    let syntax_messages = (1..=3)
        .map(|n| {
            let path = key(&[syntax, syntax, &format!("Message {n}")]);
            leaf(config, &path, MESSAGE_BYTES).map(|(_, field)| field)
        })
        .collect::<Result<_, _>>()?;
    Ok(TowerFields {
        inputs: event_pairs(config, "Inputs", 'I')?,
        outputs: event_pairs(config, "Outputs", 'Q')?,
        logic_groups,
        build_successful: syntax_event("Build Successful")?,
        syntax_error: syntax_event("Syntax Error(s)")?,
        syntax_messages,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bowties_core::layout::io::{serialize_yaml, MANIFEST_FILE};
    use bowties_core::layout::manifest::LayoutManifest;
    use bowties_core::layout::node_snapshot::{CaptureStatus, CdiReference, SnipSnapshot};
    use bowties_core::layout::types::{AdapterType, FlowControl};
    use tempfile::TempDir;

    const TOWER: &str = "020000000001";
    const OTHER: &str = "020000000002";

    fn node_id(text: &str) -> NodeID {
        NodeID::from_hex_string(text).unwrap()
    }

    fn event(text: &str) -> EventID {
        EventID::from_hex_string(text).unwrap()
    }

    fn snapshot(id: &str, model: &str) -> NodeSnapshot {
        NodeSnapshot {
            node_key: id.to_string(),
            node_id: Some(node_id(id)),
            profile_stem: None,
            lifecycle: Default::default(),
            captured_at: "2026-01-01T00:00:00Z".into(),
            capture_status: CaptureStatus::Complete,
            missing: Vec::new(),
            snip: SnipSnapshot {
                user_name: String::new(),
                user_description: String::new(),
                manufacturer_name: "Example".into(),
                model_name: model.into(),
            },
            cdi_ref: CdiReference {
                cache_key: "example".into(),
                version: "1".into(),
                fingerprint: "len:1".into(),
            },
            config: BTreeMap::new(),
            producer_identified_events: Vec::new(),
        }
    }

    fn set(node: &mut NodeSnapshot, path: &[&str], value: &str, offset: u32) {
        let path: Vec<String> = path.iter().map(|key| key.to_string()).collect();
        let leaf = SnapshotLeafValue {
            value: value.to_string(),
            space: Some(253),
            offset: Some(format!("0x{offset:08X}")),
        };
        node.add_config_leaf(&path, leaf);
    }

    /// A Tower with made-up events: `E1` inputs, `E2` outputs, `E3` syntax and
    /// `E4` detectors on lines 1 and 2.
    fn tower(id: &str) -> NodeSnapshot {
        let mut node = snapshot(id, "Tower-LCC+Q");
        for (section, letter, kind, base) in [
            ("Logic Inputs", 'I', 0xE1, 0x1000u32),
            ("Logic Outputs", 'Q', 0xE2, 0x3000),
        ] {
            for bit in 0..128u32 {
                let group = format!("Group {letter}{}({})", bit / 8, bit % 8);
                for (name, odd) in [("True", 0), ("False", 1)] {
                    let value = format!("{kind:02X}0000000000{:04X}", bit * 2 + odd);
                    set(&mut node, &[section, &group, name], &value, base + bit * 16 + odd * 8);
                }
            }
        }
        for group in 0..16u32 {
            let name = format!("Logic({group})");
            set(&mut node, &["Conditionals", &name, "MultiLine"], "", 0x5000 + group * 256);
        }
        let syntax = "Syntax Messages";
        set(&mut node, &[syntax, "Syntax Events", "Build Successful"], "E300000000000000", 0x6000);
        set(&mut node, &[syntax, "Syntax Events", "Syntax Error(s)"], "E300000000000001", 0x6008);
        for message in 1..=3u32 {
            let name = format!("Message {message}");
            set(&mut node, &[syntax, syntax, &name], "", 0x6000 + message * 64);
        }
        for line in 0..16u32 {
            let line_name = format!("Line({line})");
            for producer in 0..3u32 {
                let name = format!("Actions/Producers({producer})");
                // Lines 1 and 2 report Input On and Input Off; the rest do not.
                let action = match (line, producer) {
                    (0 | 1, 0) => "5",
                    (0 | 1, 1) => "6",
                    _ => "0",
                };
                let value = format!("E4000000000000{line:X}{producer:X}");
                let path = ["Port I/O", &line_name, &name];
                set(&mut node, &[path[0], path[1], path[2], "Indicator"], &value, 0x100);
                set(&mut node, &[path[0], path[1], path[2], "Upon this action"], action, 0x99);
            }
        }
        node
    }

    fn connection(name: &str) -> ConnectionConfig {
        ConnectionConfig {
            id: name.into(),
            name: name.into(),
            adapter_type: AdapterType::GridConnectSerial,
            host: None,
            port: None,
            serial_port: Some("COM1".into()),
            baud_rate: Some(57600),
            flow_control: FlowControl::None,
        }
    }

    fn layout(connections: &[&str], nodes: &[NodeSnapshot]) -> TempDir {
        let dir = TempDir::new().unwrap();
        let mut manifest = LayoutManifest::new("test".into(), "now".into(), "now".into());
        manifest.connections = connections.iter().map(|name| connection(name)).collect();
        let write = |path: &Path, bytes: Vec<u8>| std::fs::write(path, bytes).unwrap();
        write(&dir.path().join(MANIFEST_FILE), serialize_yaml(&manifest).unwrap());
        std::fs::create_dir(dir.path().join(NODES_DIR)).unwrap();
        for node in nodes {
            let file = dir.path().join(NODES_DIR).join(format!("{}.yaml", node.node_key));
            write(&file, serialize_yaml(node).unwrap());
        }
        dir
    }

    fn load(dir: &TempDir) -> Result<BenchLayout, LayoutError> {
        BenchLayout::load(dir.path(), None, None)
    }

    fn error<T: std::fmt::Debug>(result: Result<T, LayoutError>) -> String {
        result.unwrap_err().to_string()
    }

    #[test]
    fn the_towers_fields_and_events_come_from_the_layout() {
        let dir = layout(&["Bench"], &[tower(TOWER), snapshot(OTHER, "Signal")]);
        let layout = load(&dir).unwrap();
        assert_eq!(layout.tower, node_id(TOWER));
        assert_eq!(layout.connection, connection("Bench"));

        let at = |offset, size| Field { space: 253, offset, size };
        let field = |offset, id| EventField { field: at(offset, 8), event: event(id) };
        let fields = &layout.fields;
        assert_eq!(
            fields.inputs["I1.2"],
            EventPair {
                on_true: field(0x10A0, "E100000000000014"),
                on_false: field(0x10A8, "E100000000000015"),
            }
        );
        assert_eq!(fields.outputs["Q0.1"].on_false, field(0x3018, "E200000000000003"));
        assert_eq!((fields.inputs.len(), fields.outputs.len()), (128, 128));
        assert_eq!(fields.logic_groups.len(), 16);
        assert_eq!(fields.logic_groups[2], at(0x5200, 256));
        assert_eq!(fields.build_successful, field(0x6000, "E300000000000000"));
        assert_eq!(fields.syntax_error, field(0x6008, "E300000000000001"));
        assert_eq!(fields.syntax_messages, [at(0x6040, 64), at(0x6080, 64), at(0x60C0, 64)]);

        let events = |clear, occupied| BlockEvents { clear: event(clear), occupied: event(occupied) };
        assert_eq!(
            layout.faked_events(2).unwrap(),
            [
                events("E100000000000000", "E100000000000001"),
                events("E100000000000002", "E100000000000003"),
            ]
        );
        assert_eq!(
            layout.detector_events(2).unwrap(),
            [
                events("E400000000000001", "E400000000000000"),
                events("E400000000000011", "E400000000000010"),
            ]
        );
        let missing = error(layout.detector_events(3));
        assert!(missing.contains("line 3"), "{missing}");
    }

    #[test]
    fn the_tower_and_the_connection_are_chosen_when_there_are_several() {
        let dir = layout(&["Bench", "Hub"], &[tower(TOWER), tower(OTHER)]);
        let both = error(load(&dir));
        assert!(both.contains(TOWER) && both.contains(OTHER), "{both}");

        let chosen = Some(node_id(OTHER));
        let names = error(BenchLayout::load(dir.path(), chosen, None));
        assert!(names.contains("Bench") && names.contains("Hub"), "{names}");
        let names = error(BenchLayout::load(dir.path(), chosen, Some("Yard")));
        assert!(names.contains("Yard") && names.contains("Hub"), "{names}");
        let layout = BenchLayout::load(dir.path(), chosen, Some("Hub")).unwrap();
        assert_eq!((layout.tower, layout.connection.name.as_str()), (node_id(OTHER), "Hub"));

        let absent = error(BenchLayout::load(dir.path(), Some(node_id("020000000009")), None));
        assert!(absent.contains("02.00.00.00.00.09"), "{absent}");
    }

    #[test]
    fn a_faked_event_that_would_disturb_the_layout_is_refused() {
        let refused = |change: &dyn Fn(&mut NodeSnapshot)| {
            let mut node = tower(TOWER);
            change(&mut node);
            let mut other = snapshot(OTHER, "Signal");
            set(&mut other, &["Mast", "Event"], "E100000000000003", 0);
            let dir = layout(&["Bench"], &[node, other]);
            let layout = load(&dir).unwrap();
            assert!(layout.faked_events(1).is_ok(), "only the blocks asked for are checked");
            error(layout.faked_events(2))
        };

        // Used by another node.
        let used = refused(&|_| {});
        assert!(used.contains("E1.00.00.00.00.00.00.03"), "{used}");
        assert!(used.contains(OTHER) && used.contains("Mast > Event"), "{used}");

        let input = ["Logic Inputs", "Group I0(1)", "True"];
        let zero = refused(&|node| set(node, &input, "0000000000000000", 0));
        assert!(zero.contains("I0.1") && zero.contains("zeros"), "{zero}");

        // The same as another input's.
        let twice = refused(&|node| set(node, &input, "E10000000000000A", 0));
        assert!(twice.contains("E1.00.00.00.00.00.00.0A"), "{twice}");
        assert!(twice.contains("Group I0(5)"), "{twice}");
    }
}
