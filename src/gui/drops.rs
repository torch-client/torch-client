use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use bevy::prelude::{MessageReader, ResMut};
use bevy::window::FileDragAndDrop;

use crate::gui::GuiState;
#[cfg(any(resource_packs, feature = "shader_support"))]
use crate::gui::Screen;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owner {
    #[cfg(lua_mods)]
    ModsTab,
    #[cfg(lua_mods)]
    LuaFile,
    #[cfg(all(eagler_skins, not(target_arch = "wasm32")))]
    SkinForm,
    #[cfg(any(resource_packs, feature = "shader_support"))]
    Packs,
}

static QUEUE: Mutex<Vec<(Owner, PathBuf)>> = Mutex::new(Vec::new());

#[cfg_attr(
    not(any(
        lua_mods,
        all(eagler_skins, not(target_arch = "wasm32")),
        resource_packs,
        feature = "shader_support"
    )),
    allow(unused_variables)
)]
fn owner(state: &GuiState) -> Option<Owner> {
    #[cfg(lua_mods)]
    {
        if crate::gui::clickgui::mods::tab_is_up(state) {
            return Some(Owner::ModsTab);
        }
        if crate::gui::lua_list::file_card_is_up(state) {
            return Some(Owner::LuaFile);
        }
    }
    #[cfg(all(eagler_skins, not(target_arch = "wasm32")))]
    if state.screen == crate::gui::Screen::EditProfile {
        return Some(Owner::SkinForm);
    }
    #[cfg(any(resource_packs, feature = "shader_support"))]
    match state.screen {
        #[cfg(resource_packs)]
        Screen::ResourcePacks => return Some(Owner::Packs),
        #[cfg(feature = "shader_support")]
        Screen::ShaderPacks => return Some(Owner::Packs),
        _ => {}
    }
    None
}

#[cfg_attr(
    not(any(
        lua_mods,
        all(eagler_skins, not(target_arch = "wasm32")),
        resource_packs,
        feature = "shader_support"
    )),
    allow(dead_code)
)]
pub(crate) fn take(owner: Owner) -> Vec<PathBuf> {
    let mut queue = QUEUE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut mine = Vec::new();
    queue.retain_mut(|(who, path)| {
        if *who == owner {
            mine.push(std::mem::take(path));
            false
        } else {
            true
        }
    });
    mine
}

#[cfg_attr(
    not(any(resource_packs, feature = "shader_support")),
    allow(unused_mut, unused_variables)
)]
pub(crate) fn collect_drops(
    mut drops: MessageReader<FileDragAndDrop>,
    mut state: ResMut<GuiState>,
) {
    let owner = owner(&state);
    {
        let mut queue = QUEUE.lock().unwrap_or_else(PoisonError::into_inner);
        for drop in drops.read() {
            if let FileDragAndDrop::DroppedFile { path_buf, .. } = drop
                && let Some(owner) = owner
            {
                queue.push((owner, path_buf.clone()));
            }
        }
    }
    #[cfg(all(target_arch = "wasm32", lua_mods))]
    {
        use crate::platform::upload::{Taker, accept};
        accept(Taker::Mods, owner == Some(Owner::ModsTab));
        accept(Taker::ModFile, owner == Some(Owner::LuaFile));
    }
    #[cfg(all(
        any(target_arch = "wasm32", all(target_os = "android", resource_packs)),
        any(resource_packs, feature = "shader_support")
    ))]
    crate::platform::upload::accept(
        crate::platform::upload::Taker::Packs,
        owner == Some(Owner::Packs),
    );
    #[cfg(all(target_arch = "wasm32", lua_mods))]
    {
        use crate::platform::upload::{self, Taker};
        let mut queue = QUEUE.lock().unwrap_or_else(PoisonError::into_inner);
        queue.extend(
            upload::take(Taker::Mods)
                .into_iter()
                .map(|p| (Owner::ModsTab, p)),
        );
        queue.extend(
            upload::take(Taker::ModFile)
                .into_iter()
                .map(|p| (Owner::LuaFile, p)),
        );
    }
    #[cfg(all(
        any(target_arch = "wasm32", all(target_os = "android", resource_packs)),
        any(resource_packs, feature = "shader_support")
    ))]
    {
        use crate::platform::upload::{self, Taker};
        let mut queue = QUEUE.lock().unwrap_or_else(PoisonError::into_inner);
        queue.extend(
            upload::take(Taker::Packs)
                .into_iter()
                .map(|p| (Owner::Packs, p)),
        );
    }
    #[cfg(any(resource_packs, feature = "shader_support"))]
    {
        let paths = take(Owner::Packs);
        let screen = state.screen;
        let sink = match screen {
            #[cfg(resource_packs)]
            Screen::ResourcePacks => Some(&mut state.resourcepacks.drops),
            #[cfg(feature = "shader_support")]
            Screen::ShaderPacks => Some(&mut state.shaderpacks.drops),
            _ => None,
        };
        if let Some(sink) = sink {
            sink.queue(paths);
        }
    }
}
