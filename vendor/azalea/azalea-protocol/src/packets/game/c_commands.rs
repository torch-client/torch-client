use std::io::{self, Cursor, Write};

use azalea_buf::{AzBuf, AzBufVar, BufReadError};
use azalea_chat::FormattedText;
use azalea_core::bitset::FixedBitSet;
use azalea_protocol_macros::ClientboundGamePacket;
use azalea_registry::builtin::{CommandSuggestionKind, ContextKeySet};
use azalea_registry::identifier::Identifier;
use tracing::warn;

#[derive(AzBuf, ClientboundGamePacket, Clone, Debug, PartialEq)]
pub struct ClientboundCommands {
    pub entries: Vec<BrigadierNodeStub>,
    #[var]
    pub root_index: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrigadierNodeStub {
    pub is_executable: bool,
    pub children: Vec<u32>,
    pub redirect_node: Option<u32>,
    pub node_type: NodeType,
    pub is_restricted: bool,
}

/// Vanilla `MinMaxBounds.Bounds` stream codec
/// (`MinMaxBounds.Bounds.createStreamCodec`): one flags byte (bit 0 = min
/// present, bit 1 = max present), then the min and/or max in that order.
/// Used by the float/double/integer/long and (since 26.4) time arguments.
#[derive(Clone, Debug, Eq)]
pub struct BrigadierNumber<T> {
    pub min: Option<T>,
    pub max: Option<T>,
}
impl<T> BrigadierNumber<T> {
    pub fn new(min: Option<T>, max: Option<T>) -> BrigadierNumber<T> {
        BrigadierNumber { min, max }
    }
}
impl<T: PartialEq> PartialEq for BrigadierNumber<T> {
    fn eq(&self, other: &Self) -> bool {
        match (&self.min, &self.max, &other.min, &other.max) {
            (Some(f_min), None, Some(s_min), None) => f_min == s_min,
            (None, Some(f_max), None, Some(s_max)) => f_max == s_max,
            (Some(f_min), Some(f_max), Some(s_min), Some(s_max)) => {
                f_min == s_min && f_max == s_max
            }
            (None, None, None, None) => true,
            _ => false,
        }
    }
}

impl<T: AzBuf> AzBuf for BrigadierNumber<T> {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        let flags = FixedBitSet::<2>::azalea_read(buf)?;
        let min = if flags.index(0) {
            Some(T::azalea_read(buf)?)
        } else {
            None
        };
        let max = if flags.index(1) {
            Some(T::azalea_read(buf)?)
        } else {
            None
        };
        Ok(BrigadierNumber { min, max })
    }
    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        let mut flags = FixedBitSet::<2>::new();
        if self.min.is_some() {
            flags.set(0);
        }
        if self.max.is_some() {
            flags.set(1);
        }
        flags.azalea_write(buf)?;
        if let Some(min) = &self.min {
            min.azalea_write(buf)?;
        }
        if let Some(max) = &self.max {
            max.azalea_write(buf)?;
        }
        Ok(())
    }
}

/// Vanilla `SerializableCustomSuggestion`, dispatched by the
/// `command_suggestion_type` registry (`ByteBufCodecs.registry(...).dispatch(...)`):
/// a plain VarInt kind id (no holder `+1`, no direct payload), then the
/// kind payload. Only `literal` carries one: a list of strings.
/// Ids: ask_server=0, available_sounds=1, summonable_entities=2,
/// post_effects=3, literal=4 — the declaration order below.
#[derive(AzBuf, Clone, Debug, PartialEq)]
pub enum CustomSuggestion {
    AskServer,
    AvailableSounds,
    SummonableEntities,
    PostEffects,
    Literal { values: Vec<String> },
}

impl CustomSuggestion {
    #[must_use]
    pub fn kind(&self) -> CommandSuggestionKind {
        match self {
            CustomSuggestion::AskServer => CommandSuggestionKind::AskServer,
            CustomSuggestion::AvailableSounds => CommandSuggestionKind::AvailableSounds,
            CustomSuggestion::SummonableEntities => CommandSuggestionKind::SummonableEntities,
            CustomSuggestion::PostEffects => CommandSuggestionKind::PostEffects,
            CustomSuggestion::Literal { .. } => CommandSuggestionKind::Literal,
        }
    }
}

/// One argument type, dispatched by the `command_argument_type` registry
/// (`SerializableArgumentTypes.STREAM_CODEC` =
/// `ByteBufCodecs.registry(COMMAND_ARGUMENT_TYPE).dispatch(...)`): a plain
/// VarInt kind id in bootstrap order (angle=0 … word=62, matching
/// `azalea_registry::builtin::CommandArgumentKind`), then the kind payload.
///
/// Payloads, per kind, from the vanilla stream codecs:
/// - unit (no payload): most kinds, incl. word/quoted_string/greedy_string
///   (26.4 splits the old single `string` kind into these three);
/// - `BrigadierNumber` bounds (see [`BrigadierNumber`]): float, double,
///   integer, long, time;
/// - one bool byte: score_holder (`multiple`), vec2/vec3 (`center_correct`);
/// - one flags byte: entity (bit 0 = single_result, bit 1 = players_only);
/// - `pattern` string + optional component (`error_message`): pattern;
/// - registry identifier string (`ResourceKey.REGISTRY_STREAM_CODEC`):
///   resource, resource_or_tag, resource_selector;
/// - one VarInt context-key-set id (`LootContextParamSets.STREAM_CODEC`, a
///   plain registry VarInt, *not* holder `+1`): the six validatable kinds
///   context_float_provider, context_int_provider, loot_modifier,
///   loot_predicate, loot_table, slot_source.
#[derive(AzBuf, Clone, Debug, PartialEq)]
pub enum BrigadierParser {
    Angle,
    BlockPos,
    BlockPredicate,
    BlockState,
    Bool,
    ColumnPos,
    Component,
    ContextFloatProvider { context_key_set: ContextKeySet },
    ContextIntProvider { context_key_set: ContextKeySet },
    Dialog,
    Dimension,
    Double(BrigadierNumber<f64>),
    Entity(EntityParser),
    EntityAnchor,
    Feature,
    Float(BrigadierNumber<f32>),
    FloatRange,
    Function,
    GameProfile,
    GameMode,
    GreedyString,
    Heightmap,
    HexColor,
    IntRange,
    Integer(BrigadierNumber<i32>),
    ItemPredicate,
    ItemSlot,
    ItemSlots,
    ItemStack,
    Long(BrigadierNumber<i64>),
    LootModifier { context_key_set: ContextKeySet },
    LootPredicate { context_key_set: ContextKeySet },
    LootTable { context_key_set: ContextKeySet },
    Message,
    NbtCompoundTag,
    NbtPath,
    NbtTag,
    Objective,
    ObjectiveCriteria,
    Operation,
    Particle,
    Pattern {
        pattern: String,
        error_message: Option<FormattedText>,
    },
    QuotedString,
    Resource { registry_key: Identifier },
    ResourceLocation,
    ResourceOrTag { registry_key: Identifier },
    ResourceSelector { registry_key: Identifier },
    Rotation,
    ScoreHolder { allows_multiple: bool },
    ScoreboardSlot,
    SlotSource { context_key_set: ContextKeySet },
    Style,
    SwingAnimation,
    Swizzle,
    Team,
    TeamColor,
    TemplateMirror,
    TemplateRotation,
    Time(BrigadierNumber<i32>),
    Uuid,
    Vec2 { center_correct: bool },
    Vec3 { center_correct: bool },
    Word,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EntityParser {
    pub single: bool,
    pub players_only: bool,
}
impl AzBuf for EntityParser {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        let flags = FixedBitSet::<2>::azalea_read(buf)?;
        Ok(EntityParser {
            single: flags.index(0),
            players_only: flags.index(1),
        })
    }
    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        let mut flags = FixedBitSet::<2>::new();
        if self.single {
            flags.set(0);
        }
        if self.players_only {
            flags.set(1);
        }
        flags.azalea_write(buf)?;
        Ok(())
    }
}

impl AzBuf for BrigadierNodeStub {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        // Vanilla `Entry.write`/`readNode`: one flags byte, then the
        // VarInt children array, then the VarInt redirect if flagged,
        // then the stub. Bits: 0-1 type, 4 executable, 8 redirect,
        // 16 custom suggestions, 32 restricted.
        let flags = u8::azalea_read(buf)?;
        if flags & 0xC0 != 0 {
            warn!(
                "The flags from a Brigadier node are over 63. This is a bug, BrigadierParser probably needs updating.",
            );
        }

        let node_type = flags & 0x03;
        let is_executable = flags & 4 != 0;
        let has_redirect = flags & 8 != 0;
        let has_suggestions_type = flags & 16 != 0;
        let is_restricted = flags & 32 != 0;

        let children = Vec::<u32>::azalea_read_var(buf)?;
        let redirect_node = if has_redirect {
            Some(u32::azalea_read_var(buf)?)
        } else {
            None
        };

        if node_type == 2 {
            let name = String::azalea_read(buf)?;
            let parser = BrigadierParser::azalea_read(buf)?;
            let suggestions_type = if has_suggestions_type {
                Some(CustomSuggestion::azalea_read(buf)?)
            } else {
                None
            };
            Ok(BrigadierNodeStub {
                is_executable,
                children,
                redirect_node,
                node_type: NodeType::Argument {
                    name,
                    parser,
                    suggestions_type,
                },
                is_restricted,
            })
        }
        else if node_type == 1 {
            let name = String::azalea_read(buf)?;
            Ok(BrigadierNodeStub {
                is_executable,
                children,
                redirect_node,
                node_type: NodeType::Literal { name },
                is_restricted,
            })
        } else {
            Ok(BrigadierNodeStub {
                is_executable,
                children,
                redirect_node,
                node_type: NodeType::Root,
                is_restricted,
            })
        }
    }
    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        let mut flags: u8 = 0;
        match &self.node_type {
            NodeType::Root => {}
            NodeType::Literal { .. } => flags |= 1,
            NodeType::Argument {
                suggestions_type, ..
            } => {
                flags |= 2;
                if suggestions_type.is_some() {
                    flags |= 16;
                }
            }
        }
        if self.is_executable {
            flags |= 4;
        }
        if self.redirect_node.is_some() {
            flags |= 8;
        }
        if self.is_restricted {
            flags |= 32;
        }
        flags.azalea_write(buf)?;

        self.children.azalea_write_var(buf)?;

        if let Some(redirect) = self.redirect_node {
            redirect.azalea_write_var(buf)?;
        }

        match &self.node_type {
            NodeType::Root => {}
            NodeType::Literal { name } => {
                name.azalea_write(buf)?;
            }
            NodeType::Argument {
                name,
                parser,
                suggestions_type,
            } => {
                name.azalea_write(buf)?;
                parser.azalea_write(buf)?;

                if let Some(suggestion) = suggestions_type {
                    suggestion.azalea_write(buf)?;
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum NodeType {
    Root,
    Literal {
        name: String,
    },
    Argument {
        name: String,
        parser: BrigadierParser,
        suggestions_type: Option<CustomSuggestion>,
    },
}

impl BrigadierNodeStub {
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match &self.node_type {
            NodeType::Root => None,
            NodeType::Literal { name } | NodeType::Argument { name, .. } => Some(name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(data: BrigadierNodeStub, expected: &[u8]) {
        let mut buf = Vec::new();
        data.azalea_write(&mut buf).unwrap();
        assert_eq!(buf, expected);
        let read = BrigadierNodeStub::azalea_read(&mut Cursor::new(expected)).unwrap();
        assert_eq!(read, data);
    }

    #[test]
    fn test_brigadier_node_stub_root() {
        round_trip(
            BrigadierNodeStub {
                is_executable: false,
                children: vec![1, 2],
                redirect_node: None,
                node_type: NodeType::Root,
                is_restricted: false,
            },
            &[0, 2, 1, 2],
        );
    }

    #[test]
    fn test_brigadier_node_stub_literal() {
        // flags: literal(1) | executable(4) | restricted(32)
        round_trip(
            BrigadierNodeStub {
                is_executable: true,
                children: vec![1, 2],
                redirect_node: None,
                node_type: NodeType::Literal {
                    name: "test".to_owned(),
                },
                is_restricted: true,
            },
            &[37, 2, 1, 2, 4, 116, 101, 115, 116],
        );
    }

    #[test]
    fn test_brigadier_node_stub_argument_with_literal_suggestion() {
        // flags: argument(2) | redirect(8) | custom suggestions(16);
        // word=62, literal suggestion=4 followed by a string list.
        round_trip(
            BrigadierNodeStub {
                is_executable: false,
                children: vec![6, 9],
                redirect_node: Some(5),
                node_type: NodeType::Argument {
                    name: "word".to_owned(),
                    parser: BrigadierParser::Word,
                    suggestions_type: Some(CustomSuggestion::Literal {
                        values: vec!["red".to_owned(), "blue".to_owned()],
                    }),
                },
                is_restricted: false,
            },
            &[
                26, 2, 6, 9, 5, 4, 119, 111, 114, 100, 62, 4, 2, 3, 114, 101, 100, 4, 98, 108,
                117, 101,
            ],
        );
    }

    #[test]
    fn test_brigadier_node_stub_argument_vec3() {
        // flags: argument(2) | executable(4); vec3=61 + centerCorrect bool.
        round_trip(
            BrigadierNodeStub {
                is_executable: true,
                children: vec![],
                redirect_node: None,
                node_type: NodeType::Argument {
                    name: "pos".to_owned(),
                    parser: BrigadierParser::Vec3 {
                        center_correct: true,
                    },
                    suggestions_type: None,
                },
                is_restricted: false,
            },
            &[6, 0, 3, 112, 111, 115, 61, 1],
        );
    }

    #[test]
    fn test_parser_wire_bytes() {
        // (parser, hand-built bytes from the vanilla stream codecs)
        let cases: Vec<(BrigadierParser, Vec<u8>)> = vec![
            (BrigadierParser::Angle, vec![0]),
            (BrigadierParser::ResourceLocation, vec![44]),
            (BrigadierParser::Word, vec![62]),
            (BrigadierParser::QuotedString, vec![42]),
            (BrigadierParser::GreedyString, vec![20]),
            (
                BrigadierParser::Entity(EntityParser {
                    single: true,
                    players_only: false,
                }),
                vec![12, 1],
            ),
            (
                BrigadierParser::ScoreHolder {
                    allows_multiple: true,
                },
                vec![48, 1],
            ),
            (
                BrigadierParser::Vec2 {
                    center_correct: false,
                },
                vec![60, 0],
            ),
            (
                BrigadierParser::Integer(BrigadierNumber::new(Some(0), Some(10))),
                vec![24, 3, 0, 0, 0, 0, 0, 0, 0, 10],
            ),
            // time is a full Bounds<Int> in 26.4, not just a min
            (
                BrigadierParser::Time(BrigadierNumber::new(Some(0), None)),
                vec![58, 1, 0, 0, 0, 0],
            ),
            (
                BrigadierParser::Time(BrigadierNumber::new(Some(20), Some(100))),
                vec![58, 3, 0, 0, 0, 20, 0, 0, 0, 100],
            ),
            // validatable kinds carry one context-key-set VarInt
            // (command_predicate is context key set id 3)
            (
                BrigadierParser::LootTable {
                    context_key_set: ContextKeySet::CommandPredicate,
                },
                vec![32, 3],
            ),
            (
                BrigadierParser::SlotSource {
                    context_key_set: ContextKeySet::Empty,
                },
                vec![50, 0],
            ),
            (
                BrigadierParser::ResourceOrTag {
                    registry_key: Identifier::new("minecraft:item"),
                },
                vec![
                    45, 14, 109, 105, 110, 101, 99, 114, 97, 102, 116, 58, 105, 116, 101, 109,
                ],
            ),
            (
                BrigadierParser::Pattern {
                    pattern: "^a+$".to_owned(),
                    error_message: None,
                },
                vec![41, 4, 94, 97, 43, 36, 0],
            ),
        ];
        for (parser, expected) in cases {
            let mut out = Vec::new();
            parser.azalea_write(&mut out).unwrap();
            assert_eq!(out, expected, "{parser:?}");
            let read = BrigadierParser::azalea_read(&mut Cursor::new(&expected)).unwrap();
            assert_eq!(read, parser);
        }
    }

    #[test]
    fn test_custom_suggestion_wire_bytes() {
        let cases: Vec<(CustomSuggestion, Vec<u8>)> = vec![
            (CustomSuggestion::AskServer, vec![0]),
            (CustomSuggestion::AvailableSounds, vec![1]),
            (CustomSuggestion::PostEffects, vec![3]),
            (
                CustomSuggestion::Literal {
                    values: vec!["red".to_owned()],
                },
                vec![4, 1, 3, 114, 101, 100],
            ),
        ];
        for (suggestion, expected) in cases {
            let mut out = Vec::new();
            suggestion.azalea_write(&mut out).unwrap();
            assert_eq!(out, expected, "{suggestion:?}");
            let read = CustomSuggestion::azalea_read(&mut Cursor::new(&expected)).unwrap();
            assert_eq!(read, suggestion);
        }
        assert_eq!(
            CustomSuggestion::Literal { values: vec![] }.kind(),
            CommandSuggestionKind::Literal
        );
    }

    #[test]
    fn test_read_write_26_4_parser_ids() {
        // The last bootstrap ids: time=58, uuid=59, vec2=60, vec3=61, word=62.
        // (time carries its bounds byte; vec2/vec3 their centerCorrect byte.)
        let contents = [58u8, 0, 59, 60, 0, 61, 0, 62];
        let expected = [
            BrigadierParser::Time(BrigadierNumber::new(None, None)),
            BrigadierParser::Uuid,
            BrigadierParser::Vec2 {
                center_correct: false,
            },
            BrigadierParser::Vec3 {
                center_correct: false,
            },
            BrigadierParser::Word,
        ];
        let mut buf = Cursor::new(contents.as_slice());
        let mut out = Vec::new();
        for parser in expected {
            let read = BrigadierParser::azalea_read(&mut buf).unwrap();
            assert_eq!(read, parser);
            read.azalea_write(&mut out).unwrap();
        }
        assert_eq!(buf.position(), contents.len() as u64);
        // vec2/vec3 each gain a centerCorrect byte the old format lacked.
        assert_eq!(out, [58, 0, 59, 60, 0, 61, 0, 62]);
    }
}
