//! Profile type definitions
//!
//! Defines all Rust structs that are deserialised from a `.profile.yaml` file
//! and the `RelevanceAnnotation` that is attached to `GroupNode`s after annotation.

use serde::{Deserialize, Serialize};

pub type DaughterboardId = String;

// ─────────────────────────────────────────────────────────────────────────────
// StructureProfile — root deserialization target
// ─────────────────────────────────────────────────────────────────────────────

/// Root of a `.profile.yaml` file.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StructureProfile {
    /// Schema version string. Currently must be "1.0".
    pub schema_version: String,

    /// Node type identification (manufacturer + model).
    pub node_type: ProfileNodeType,

    /// Optional firmware version range. Advisory only — does not gate profile application.
    #[serde(default)]
    pub firmware_version_range: Option<FirmwareVersionRange>,

    /// Event role declarations for CDI groups containing eventid leaves.
    #[serde(default)]
    pub event_roles: Vec<EventRoleDecl>,

    /// Conditional relevance rules.
    #[serde(default)]
    pub relevance_rules: Vec<RelevanceRule>,

    /// Explicit presentation metadata for individual CDI leaves.
    #[serde(default)]
    pub field_presentation: Vec<FieldPresentationDecl>,

    /// Explicit access metadata for individual CDI leaves.
    #[serde(default)]
    pub field_access: Vec<FieldAccessDecl>,

    /// First-class Configuration Modes (v2 schema, FR-001). Each mode owns a
    /// selector + named variants whose overlays are composed in declaration
    /// order, last-write-wins per target (FR-006).
    #[serde(default)]
    pub configuration_modes: Vec<ConfigurationMode>,

    /// Spec 018 / S5: node-specific channel styles. Mirrors the shared library's
    /// top-level `styles:` catalog — the convention is "node-specific styles in
    /// node profiles, shared styles in shared libraries." Empty for profiles
    /// that don't declare any styles.
    #[serde(default)]
    pub styles: Vec<Style>,
}

// ─────────────────────────────────────────────────────────────────────────────
// Configuration Modes (v2)
// ─────────────────────────────────────────────────────────────────────────────

/// A first-class Configuration Mode: a named selector that switches between
/// declared variants, each contributing an overlay of event roles, relevance
/// rules, and structural constraints.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigurationMode {
    /// Unique mode id within the profile (e.g. `"turnoutboss-side"`).
    pub id: String,
    /// User-facing label shown in the variant picker.
    pub label: String,
    /// How the active variant is determined.
    pub selector: Selector,
    /// Declared variants. At least one entry is required by the schema.
    pub variants: Vec<Variant>,
}

/// How a Configuration Mode picks its active variant.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Selector {
    /// Variant chosen by the value of a CDI enum/int field at `field_path`.
    EnumField {
        /// CDI path of the controlling field in `'/' + '#N'` notation.
        field_path: String,
    },
    /// Variant chosen by which board occupies a structural slot.
    StructuralSlot {
        /// Slot identifier (e.g. `"connector-a"`).
        slot_id: String,
        /// User-facing slot label (e.g. `"Connector A"`).
        ///
        /// Optional for backward compatibility with TurnoutBoss-style slots
        /// whose label is the owning `ConfigurationMode.label`.
        #[serde(default)]
        slot_label: Option<String>,
        /// Stable ordering hint for slot picker UI. Defaults to 0; the
        /// owning `ConfigurationMode`'s declaration order is the
        /// authoritative fallback when omitted.
        #[serde(default)]
        slot_order: u32,
        /// CDI paths whose shape this slot drives.
        affected_paths: Vec<String>,
        /// When true, the reserved variant id `"__none__"` is a valid selection
        /// representing an empty slot.
        #[serde(default)]
        allow_none_installed: bool,
        /// Optional fallback behaviour for affected paths when no board is
        /// installed (FR-022 in the connector-slots spec).
        #[serde(default)]
        base_behavior_when_empty: Option<EmptyConnectorBehavior>,
    },
    /// Variant auto-detected from the live CDI's shape (firmware-revision
    /// sensing). Each entry in `variants_signature` maps a `variant_id` to a
    /// `ConnectorCdiSignature` the live CDI must satisfy for that variant to
    /// be considered active. Exactly one signature must match; zero or
    /// multiple matches surface as a typed `AnnotationReport` warning.
    CdiSignature {
        variants_signature: Vec<CdiSignatureVariantMatch>,
    },
}

/// One entry in a `Selector::CdiSignature` match list — pairs a variant id
/// with the CDI signature that selects it.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CdiSignatureVariantMatch {
    pub variant_id: String,
    pub signature: ConnectorCdiSignature,
}

/// One declared variant within a Configuration Mode.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Variant {
    /// Variant id. For `EnumField`: the integer enum value stringified (or the
    /// `<property>` value). For `StructuralSlot`: the daughterboard id. The
    /// literal `"__none__"` is reserved for `allowNoneInstalled` slots.
    pub id: String,
    /// User-facing label (e.g. `"Left"`, `"BOD4-CP"`).
    pub label: String,
    /// Payload applied when this variant is active.
    pub overlay: Overlay,
}

/// Per-variant overlay payload: event-role, relevance, and structural-constraint
/// contributions that apply only when the owning variant is active.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overlay {
    #[serde(default)]
    pub event_roles: Vec<EventRoleDecl>,
    #[serde(default)]
    pub relevance_rules: Vec<RelevanceRule>,
    /// Structural constraint rules (same shape as v1 `ConnectorConstraintRule`).
    /// Replaces v1 `connectorConstraintVariants` + `carrierOverrides`.
    #[serde(default)]
    pub structural_constraints: Vec<ConnectorConstraintRule>,
}

/// Manufacturer + model identification block within a profile.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileNodeType {
    pub manufacturer: String,
    pub model: String,
}

/// Optional firmware version range (advisory only).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FirmwareVersionRange {
    pub min: Option<String>,
    pub max: Option<String>,
}

/// Presentation metadata for an exact CDI leaf or eligible non-replicated group.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldPresentationDecl {
    pub field_path: String,
    pub control: FieldControl,
}

/// How Bowties treats a field: whether it can be edited, and whether its value
/// is part of the layout.
///
/// `field_path` names a leaf, or a segment or group, in which case the
/// declaration applies to every leaf below it.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", try_from = "UncheckedFieldAccessDecl")]
pub struct FieldAccessDecl {
    pub field_path: String,
    pub read_only: bool,
    /// The board only reports the value, so it is not saved in the layout.
    /// Requires `read_only`.
    pub excluded_from_layout: bool,
}

/// `FieldAccessDecl` as written in the YAML, before validation.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UncheckedFieldAccessDecl {
    field_path: String,
    read_only: bool,
    #[serde(default)]
    excluded_from_layout: bool,
}

impl TryFrom<UncheckedFieldAccessDecl> for FieldAccessDecl {
    type Error = String;

    fn try_from(decl: UncheckedFieldAccessDecl) -> Result<Self, Self::Error> {
        if decl.excluded_from_layout && !decl.read_only {
            return Err(format!(
                "fieldAccess '{}': excludedFromLayout requires readOnly: true",
                decl.field_path
            ));
        }
        Ok(Self {
            field_path: decl.field_path,
            read_only: decl.read_only,
            excluded_from_layout: decl.excluded_from_layout,
        })
    }
}

/// Supported profile-selected controls for CDI leaves.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum FieldControl {
    Slider {
        tick_spacing: u32,
        immediate: bool,
        show_value: bool,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorCdiSignature {
    #[serde(default)]
    pub required_paths: Vec<String>,
    #[serde(default)]
    pub enum_entry_counts: Vec<ConnectorCdiEnumCount>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorCdiEnumCount {
    pub path: String,
    pub count: usize,
}

// ─────────────────────────────────────────────────────────────────────────────
// Event role declarations
// ─────────────────────────────────────────────────────────────────────────────

/// Declares the event role for all eventid leaves within a named CDI group.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventRoleDecl {
    /// Name-based CDI path using '/' separators and '#N' ordinal suffix for
    /// same-named siblings (1-based).  E.g., `"Port I/O/Line/Event#1"`.
    pub group_path: String,

    /// Declared role for all eventid leaves in this group.
    pub role: ProfileEventRole,

    /// Optional display-name override for the matched group(s).
    ///
    /// When set, every `GroupNode` whose path resolves to this declaration gets
    /// its `display_name` set to this string instead of the CDI `<name>` text.
    /// Useful when the firmware's group name is ambiguous (e.g. two groups both
    /// named "Event" where one is Consumer and one is Producer).
    #[serde(default)]
    pub label: Option<String>,
}

/// Profile-declared event role (serialised as "Producer" / "Consumer").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum ProfileEventRole {
    Producer,
    Consumer,
}

impl From<ProfileEventRole> for lcc_rs::cdi::EventRole {
    fn from(r: ProfileEventRole) -> Self {
        match r {
            ProfileEventRole::Producer => lcc_rs::cdi::EventRole::Producer,
            ProfileEventRole::Consumer => lcc_rs::cdi::EventRole::Consumer,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Relevance rules
// ─────────────────────────────────────────────────────────────────────────────

/// Conditional relevance rule.
///
/// When the `all_of` conditions are satisfied (V1: only single-condition rules
/// are evaluated; multi-condition rules are skipped with a log warning), the
/// `affected_target` section is considered irrelevant.
///
/// V2: the field was renamed from `affectedGroupPath` to `affectedTarget` and
/// may now resolve to a group, a single replication instance, or a leaf.
/// `#[serde(alias = "affectedGroupPath")]` accepts the legacy v1 spelling
/// through the transition slices; the alias is dropped in S5.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelevanceRule {
    /// Unique identifier within this profile (e.g., `"R001"`).
    pub id: String,

    /// CDI path of the target rendered irrelevant when the condition fires.
    /// May be a group, a single replication instance, or a leaf.
    #[serde(alias = "affectedGroupPath")]
    pub affected_target: String,

    /// Conditions that must ALL be true (V1: only single-entry lists are evaluated).
    pub all_of: Vec<RelevanceCondition>,

    /// User-facing explanation text shown verbatim in the UI banner.
    pub explanation: String,
}

/// One condition within a relevance rule's `allOf` list.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelevanceCondition {
    /// CDI path of the controlling field (v2 schema: cross-segment allowed).
    /// Uses the same `/`-separated name syntax with optional `#N` ordinal
    /// suffix as [`RelevanceRule::affected_target`] and event-role
    /// `groupPath`. E.g., `"Port I/O-1/Line/Output Function"`.
    ///
    /// The v1 "sibling within the same replicated group instance" restriction
    /// was relaxed in v2 — see
    /// `specs/014-config-modes-placeholders/contracts/profile-yaml-schema-v2.json`
    /// §relevanceRules. Resolved by
    /// [`crate::profile::resolver::resolve_profile_paths`].
    pub field: String,

    /// Integer enum values of the controlling field that render the section irrelevant.
    pub irrelevant_when: Vec<i64>,
}

// ─────────────────────────────────────────────────────────────────────────────
// RelevanceAnnotation — tree extension (attached to GroupNode)
// ─────────────────────────────────────────────────────────────────────────────

/// Relevance rule annotation attached to a `GroupNode`.
///
/// Present only when a profile declares a relevance rule for this group.
/// Carries all information the frontend needs to evaluate and display relevance
/// state reactively without additional tree traversal.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelevanceAnnotation {
    /// Unique rule identifier from the profile (e.g., `"R001"`).
    pub rule_id: String,

    /// Index-based path of the controlling leaf within the same tree.
    pub controlling_field_path: Vec<String>,

    /// Memory address of the controlling field leaf.
    /// Combined with `controlling_field_space`, forms the `pendingEditsStore` key.
    pub controlling_field_address: u32,

    /// Memory space of the controlling field.
    pub controlling_field_space: u8,

    /// Integer enum values of the controlling field that make this section irrelevant.
    pub irrelevant_when: Vec<i64>,

    /// User-facing explanation rendered verbatim in the UI banner.
    pub explanation: String,
}

// ─────────────────────────────────────────────────────────────────────────────
// Connector daughterboard metadata
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmptyConnectorBehavior {
    pub effect: EmptyConnectorEffect,
    #[serde(default)]
    pub allowed_values: Vec<ProfileScalarValue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EmptyConnectorEffect {
    HideDependent,
    DisableDependent,
    AllowSubset,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorConstraintRule {
    pub target_path: String,
    pub constraint_type: ConnectorConstraintType,
    #[serde(default)]
    pub line_ordinals: Vec<u32>,
    /// 1-based replication indices within the matched group. When empty,
    /// the rule applies to all replications. When populated, only the
    /// listed replications are constrained (e.g., `[1, 2]` targets the
    /// first two replications of a replicated CDI group).
    #[serde(default)]
    pub replication_ordinals: Vec<u32>,
    #[serde(default)]
    pub allowed_values: Vec<ProfileScalarValue>,
    #[serde(default)]
    pub allowed_value_labels: Vec<String>,
    #[serde(default)]
    pub denied_values: Vec<ProfileScalarValue>,
    #[serde(default)]
    pub explanation: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectorConstraintType {
    AllowValues,
    DenyValues,
    ShowSection,
    HideSection,
    ReadOnly,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum ProfileScalarValue {
    String(String),
    Integer(i64),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedDaughterboardLibrary {
    pub schema_version: String,
    pub manufacturer: String,
    #[serde(default)]
    pub daughterboards: Vec<DaughterboardDefinition>,
    /// Spec 018 / S3 (ADR-0013): catalog of channel styles owned by this
    /// library. A daughterboard's `channel_inputs[].style` references an
    /// entry here; the entry owns the **Style Constraint Contract** (the
    /// rules that used to live inline on each BOD-* daughterboard's
    /// `validity_rules`). Single source per channel; no double-source.
    #[serde(default)]
    pub styles: Vec<Style>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DaughterboardDefinition {
    pub daughterboard_id: DaughterboardId,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default)]
    pub validity_rules: Vec<ConnectorConstraintRule>,
    #[serde(default)]
    pub constraint_variants: Vec<DaughterboardConstraintVariant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<DaughterboardMetadata>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DaughterboardConstraintVariant {
    pub variant_id: String,
    #[serde(default)]
    pub replace_base_validity_rules: bool,
    #[serde(default)]
    pub validity_rules: Vec<ConnectorConstraintRule>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DaughterboardMetadata {
    #[serde(default)]
    pub manual_citations: Vec<String>,
    #[serde(default)]
    pub manufacturer_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channel_inputs: Vec<ChannelInputMapping>,
}

/// Declares which channel types a daughterboard supports on which input pins.
///
/// This is a capability mapping, not a creation instruction. Auto-create
/// consumes it to bulk-create channels; future single-pin assignment uses
/// it to present available templates per pin.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelInputMapping {
    /// The channel type slug (e.g. `"block-occupancy"`).
    pub channel_type: String,
    /// The style id (e.g. `"bod-block-detector-input"`) used to populate
    /// the channel's `style` field at auto-create time. Optional during the
    /// Spec 018 / S2 transition; required for any subsystem whose channels
    /// are auto-created via this mapping. ADR-0013.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// 1-based input ordinals that support this channel type.
    pub inputs: Vec<u32>,
    /// Maps channel-type states to CDI producer event leaf indices.
    /// Key = state name (e.g. "occupied", "clear"); value = leaf mapping.
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub event_mapping: std::collections::HashMap<String, EventMappingEntry>,
}

/// A single entry in the event mapping: declares which producer event leaf
/// index within a channel's CDI scope corresponds to a named state.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EventMappingEntry {
    /// 0-based index of the producer event leaf within the channel's event group.
    pub producer_leaf_index: u32,
}

/// Spec 018 / S3 (ADR-0013): a channel style declared in the shared library's
/// top-level `styles:` catalog. Owns the **Style Constraint Contract** for
/// every channel of this style.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    /// Style identifier (e.g. `"bod-block-detector-input"`).
    pub style_id: String,
    /// The `ChannelBinding.kind` discriminator that channels of this style use
    /// (e.g. `"connectorInput"`, `"lampRow"`). Frontends enforce match at
    /// channel creation; backend currently treats this as documentation.
    pub binding_kind: String,
    /// Optional semantic indication-to-driver map for a supported signal
    /// display. Kept on the profile style so core/backend consumers do not
    /// duplicate RG appearance metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal_appearances: Option<SignalAppearanceMap>,
    /// Base constraint rules contributed to the slot projection whenever a
    /// daughterboard's `channel_inputs[].style` resolves to this entry.
    #[serde(default)]
    pub constraints: Vec<ConnectorConstraintRule>,
    /// Optional per-CDI-variant overrides, mirroring `DaughterboardConstraintVariant`.
    #[serde(default)]
    pub constraint_variants: Vec<StyleConstraintVariant>,
}

/// Semantic appearances for the narrow two-driver signal style. Values are
/// physical driver names declared by the profile (currently `red`/`green`).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignalAppearanceMap {
    pub stop: Vec<String>,
    pub approach: Vec<String>,
    pub clear: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleConstraintVariant {
    pub variant_id: String,
    /// When `true`, the variant's `constraints` replace the style's base
    /// `constraints` for this variant; when `false` they are additive.
    #[serde(default)]
    pub replace_base_constraints: bool,
    #[serde(default)]
    pub constraints: Vec<ConnectorConstraintRule>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_configuration_modes_roundtrip() {
        let profile = StructureProfile {
            schema_version: "2.0".to_string(),
            node_type: ProfileNodeType {
                manufacturer: "RR-CirKits".to_string(),
                model: "Tower-LCC".to_string(),
            },
            firmware_version_range: Some(FirmwareVersionRange {
                min: Some("1.0.0".to_string()),
                max: None,
            }),
            event_roles: vec![],
            relevance_rules: vec![],
            field_presentation: vec![],
            field_access: vec![],
            configuration_modes: vec![
                ConfigurationMode {
                    id: "firmware-revision".to_string(),
                    label: "Firmware revision".to_string(),
                    selector: Selector::CdiSignature {
                        variants_signature: vec![CdiSignatureVariantMatch {
                            variant_id: "tower-lcc-legacy".to_string(),
                            signature: ConnectorCdiSignature {
                                required_paths: vec!["Port I/O/Line/Output Function".to_string()],
                                enum_entry_counts: vec![ConnectorCdiEnumCount {
                                    path: "Port I/O/Line/Output Function".to_string(),
                                    count: 17,
                                }],
                            },
                        }],
                    },
                    variants: vec![Variant {
                        id: "tower-lcc-legacy".to_string(),
                        label: "Legacy firmware".to_string(),
                        overlay: Overlay::default(),
                    }],
                },
                ConfigurationMode {
                    id: "serial-a".to_string(),
                    label: "Serial A".to_string(),
                    selector: Selector::StructuralSlot {
                        slot_id: "serial-a".to_string(),
                        slot_label: Some("Serial A".to_string()),
                        slot_order: 0,
                        affected_paths: vec!["Port I/O/Line/Event#1".to_string()],
                        allow_none_installed: true,
                        base_behavior_when_empty: Some(EmptyConnectorBehavior {
                            effect: EmptyConnectorEffect::HideDependent,
                            allowed_values: vec![],
                        }),
                    },
                    variants: vec![Variant {
                        id: "db-8in".to_string(),
                        label: "8-Input Board".to_string(),
                        overlay: Overlay::default(),
                    }],
                },
            ],
            styles: vec![],
        };

        let yaml = serde_yaml_ng::to_string(&profile).expect("profile should serialize");
        let parsed: StructureProfile =
            serde_yaml_ng::from_str(&yaml).expect("profile should deserialize");

        assert_eq!(parsed.configuration_modes.len(), 2);

        match &parsed.configuration_modes[0].selector {
            Selector::CdiSignature { variants_signature } => {
                assert_eq!(variants_signature.len(), 1);
                assert_eq!(
                    variants_signature[0].signature.enum_entry_counts[0].count,
                    17
                );
            }
            other => panic!("expected CdiSignature selector, got {:?}", other),
        }

        match &parsed.configuration_modes[1].selector {
            Selector::StructuralSlot {
                slot_id,
                slot_order,
                affected_paths,
                allow_none_installed,
                base_behavior_when_empty,
                ..
            } => {
                assert_eq!(slot_id, "serial-a");
                assert_eq!(*slot_order, 0);
                assert_eq!(affected_paths.len(), 1);
                assert!(*allow_none_installed);
                assert_eq!(
                    base_behavior_when_empty.as_ref().map(|behavior| behavior.effect),
                    Some(EmptyConnectorEffect::HideDependent)
                );
            }
            other => panic!("expected StructuralSlot selector, got {:?}", other),
        }

        assert_eq!(parsed.configuration_modes[1].variants[0].id, "db-8in");
    }

    #[test]
    fn channel_input_mapping_with_event_mapping_deserializes() {
        let yaml = r#"
channelType: "block-occupancy"
inputs: [1, 2, 3, 4]
eventMapping:
  occupied:
    producerLeafIndex: 0
  clear:
    producerLeafIndex: 1
"#;
        let mapping: ChannelInputMapping = serde_yaml_ng::from_str(yaml).unwrap();
        assert_eq!(
            mapping.event_mapping.get("occupied"),
            Some(&EventMappingEntry { producer_leaf_index: 0 })
        );
        assert_eq!(
            mapping.event_mapping.get("clear"),
            Some(&EventMappingEntry { producer_leaf_index: 1 })
        );
    }

    #[test]
    fn channel_input_mapping_without_event_mapping_deserializes() {
        let yaml = r#"
channelType: "block-occupancy"
inputs: [1, 2, 3, 4]
"#;
        let mapping: ChannelInputMapping = serde_yaml_ng::from_str(yaml).unwrap();
        assert!(mapping.event_mapping.is_empty());
    }

    #[test]
    fn channel_input_mapping_with_style_roundtrips() {
        // Spec 018 / S2 (ADR-0013): the optional `style` field is preserved
        // through a serialize/deserialize cycle so the orchestrator can
        // populate the channel's `style` field from the profile YAML.
        let yaml = r#"
channelType: "block-occupancy"
style: "bod-block-detector-input"
inputs: [1, 2, 3, 4]
"#;
        let mapping: ChannelInputMapping = serde_yaml_ng::from_str(yaml).unwrap();
        assert_eq!(mapping.style.as_deref(), Some("bod-block-detector-input"));

        let serialized = serde_yaml_ng::to_string(&mapping).unwrap();
        assert!(serialized.contains("style: bod-block-detector-input"));
        let reparsed: ChannelInputMapping = serde_yaml_ng::from_str(&serialized).unwrap();
        assert_eq!(reparsed.style.as_deref(), Some("bod-block-detector-input"));
    }

    #[test]
    fn channel_input_mapping_without_style_deserializes_as_none() {
        let yaml = r#"
channelType: "block-occupancy"
inputs: [1, 2, 3, 4]
"#;
        let mapping: ChannelInputMapping = serde_yaml_ng::from_str(yaml).unwrap();
        assert!(mapping.style.is_none());
    }

    #[test]
    fn structure_profile_styles_roundtrip() {
        let yaml = r#"
schemaVersion: "2.0"
nodeType:
  manufacturer: "RR-CirKits"
  model: "Signal-LCC"
styles:
  - styleId: "single-led-direct-lamp"
    bindingKind: "lampRow"
    constraints: []
"#;
        let profile: StructureProfile = serde_yaml_ng::from_str(yaml).unwrap();
        assert_eq!(profile.styles.len(), 1);
        assert_eq!(profile.styles[0].style_id, "single-led-direct-lamp");
        assert_eq!(profile.styles[0].binding_kind, "lampRow");
        assert!(profile.styles[0].constraints.is_empty());
        assert!(profile.styles[0].constraint_variants.is_empty());
    }

    #[test]
    fn structure_profile_styles_default_to_empty() {
        let yaml = r#"
schemaVersion: "2.0"
nodeType:
  manufacturer: "RR-CirKits"
  model: "Tower-LCC"
"#;
        let profile: StructureProfile = serde_yaml_ng::from_str(yaml).unwrap();
        assert!(profile.styles.is_empty());
    }
}
