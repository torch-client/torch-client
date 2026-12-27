use super::*;

pub enum InvAction {
    Click(azalea_inventory::operations::ClickOperation),
    CreativeSet {
        slot: u16,
        stack: Box<SlotStack>,
    },
    CreativeDrop {
        stack: Box<SlotStack>,
    },
    CreativeBundleClick {
        slot: u16,
        right: bool,
        cursor: Box<SlotStack>,
    },
    BundleSelect {
        slot: u16,
        wire_slot: i32,
        step: i8,
    },
    ButtonClick(u8),
    SelectTrade(u32),
    SetBeacon {
        primary: Option<u32>,
        secondary: Option<u32>,
    },
    RenameItem(String),
    SlotStateChanged {
        slot: u8,
        enabled: bool,
    },
    Close,
    CloseWindow(i32),
    ForgetWindow(i32),
    RunCommand(String),
    SaveHotbar(u8),
    LoadHotbar(u8),
    ShowSavedHotbars,
    #[cfg(feature = "click_gui")]
    ItemEdit(Box<crate::play::item_components::ItemEdit>),
}

#[derive(Clone, Copy)]
pub enum DropRequest {
    HeldItem,
    HeldStack,
}

#[derive(Clone)]
pub enum CommandBlockOpen {
    Block {
        pos: azalea_core::position::BlockPos,
        mode: CommandBlockMode,
        conditional: bool,
    },
    Minecart {
        id: i32,
        data: CommandBlockData,
    },
}

pub use azalea_protocol::packets::game::s_set_command_block::Mode as CommandBlockMode;

#[derive(Clone, Default)]
pub struct CommandBlockData {
    pub command: String,
    pub track_output: bool,
    pub last_output: String,
    pub automatic: bool,
}

pub enum CommandBlockUpdate {
    Block {
        pos: azalea_core::position::BlockPos,
        command: String,
        mode: CommandBlockMode,
        track_output: bool,
        conditional: bool,
        automatic: bool,
    },
    Minecart {
        id: i32,
        command: String,
        track_output: bool,
    },
}

#[derive(Clone, Debug)]
pub enum GameMasterOpen {
    Structure(
        azalea_core::position::BlockPos,
        crate::blockentities::game_master::StructureEdit,
    ),
    Jigsaw(
        azalea_core::position::BlockPos,
        crate::blockentities::game_master::JigsawEdit,
    ),
    Test(
        azalea_core::position::BlockPos,
        crate::blockentities::game_master::TestBlockEdit,
    ),
    TestInstance(
        azalea_core::position::BlockPos,
        crate::blockentities::game_master::TestInstanceEdit,
    ),
}

pub enum GameMasterPacket {
    Structure(azalea_protocol::packets::game::s_set_structure_block::ServerboundSetStructureBlock),
    Jigsaw(azalea_protocol::packets::game::s_set_jigsaw_block::ServerboundSetJigsawBlock),
    JigsawGenerate(azalea_protocol::packets::game::s_jigsaw_generate::ServerboundJigsawGenerate),
    Test(azalea_protocol::packets::game::s_set_test_block::ServerboundSetTestBlock),
    TestInstance(
        azalea_protocol::packets::game::s_test_instance_block_action::ServerboundTestInstanceBlockAction,
    ),
}

#[derive(Clone, Debug)]
pub struct TestInstanceStatus {
    pub status: Vec<crate::text::Span>,
    pub size: Option<[i32; 3]>,
    pub error: Option<Vec<crate::text::Span>>,
}

#[derive(Clone)]
pub struct SignEditRequest {
    pub pos: azalea_core::position::BlockPos,
    pub front: bool,
    pub kind: SignEditKind,
    pub wood: &'static str,
    pub face: crate::blockentities::feed::SignFace,
    pub blank: bool,
    #[cfg(lua_mods)]
    pub offered: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SignEditKind {
    Standing { wall: bool },
    Hanging,
}

impl SignEditKind {
    pub fn from_block(block: &str) -> Option<(SignEditKind, &'static str)> {
        use crate::blockentities::render::sign;
        use crate::blockentities::text::SignKind;
        let kind = match SignKind::of(crate::blockentities::feed::kind_for_block(block)?)? {
            SignKind::Standing => SignEditKind::Standing {
                wall: sign::is_wall(block),
            },
            SignKind::Hanging => SignEditKind::Hanging,
        };
        Some((kind, sign::known_wood(block).unwrap_or("oak")))
    }

    pub fn sign_kind(self) -> crate::blockentities::text::SignKind {
        match self {
            SignEditKind::Standing { .. } => crate::blockentities::text::SignKind::Standing,
            SignEditKind::Hanging => crate::blockentities::text::SignKind::Hanging,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ServerLink {
    pub label: Vec<crate::text::Span>,
    pub url: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InteractionHand {
    Main,
    Off,
}

impl InteractionHand {
    pub const BOTH: [Self; 2] = [Self::Main, Self::Off];

    pub fn packet(self) -> azalea_protocol::packets::game::s_interact::InteractionHand {
        use azalea_protocol::packets::game::s_interact::InteractionHand as Az;
        match self {
            Self::Main => Az::MainHand,
            Self::Off => Az::OffHand,
        }
    }

    pub fn equipment(self) -> azalea_inventory::components::EquipmentSlot {
        use azalea_inventory::components::EquipmentSlot;
        match self {
            Self::Main => EquipmentSlot::Mainhand,
            Self::Off => EquipmentSlot::Offhand,
        }
    }

    pub fn menu_slot(self, selected: u8) -> usize {
        match self {
            Self::Main => 36 + selected as usize,
            Self::Off => 45,
        }
    }

    pub fn edit_book_slot(self, selected: u8) -> u32 {
        match self {
            InteractionHand::Main => selected as u32,
            InteractionHand::Off => 40,
        }
    }

    pub fn hotbar_index(self, selected: u8) -> usize {
        match self {
            InteractionHand::Main => selected as usize,
            InteractionHand::Off => 9,
        }
    }
}

#[derive(Clone)]
pub struct BookEditRequest {
    pub hand: InteractionHand,
    pub author: String,
}

#[cfg(feature = "mobile_ui")]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TapRay {
    pub eye: [f64; 3],
    pub dir: [f64; 3],
}

#[cfg(feature = "mobile_ui")]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TapHold {
    pub ray: TapRay,
    pub nth: u32,
}

#[derive(Clone)]
pub struct EditBookRequest {
    pub slot: u32,
    pub pages: Vec<String>,
    pub title: Option<String>,
}

#[derive(Clone)]
pub struct SignUpdateRequest {
    pub pos: azalea_core::position::BlockPos,
    pub front: bool,
    pub lines: [String; 4],
    pub was_blank: bool,
}
