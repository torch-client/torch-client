use serde::Serialize;
#[cfg(feature = "simdnbt")]
use simdnbt::{
    DeserializeError,
    owned::{NbtCompound, NbtTag},
};

#[cfg(feature = "simdnbt")]
use crate::get_in_compound;

macro_rules! define_click_event_struct {
    (@read $compound:ident, $field:ident) => {
        get_in_compound(&$compound, stringify!($field))?
    };
    (@read $compound:ident, $field:ident, $default:expr) => {
        if $compound.contains(stringify!($field)) {
            get_in_compound(&$compound, stringify!($field))?
        } else {
            $default
        }
    };
    (@write $compound:ident, $field:ident) => {
        $compound.insert(stringify!($field), $field);
    };
    (@write $compound:ident, $field:ident, $default:expr) => {
        if let Some(value) = $field {
            $compound.insert(stringify!($field), value);
        }
    };
    (
        $(
            $action_name:ident : $action_variant:ident {
                $(
                    $(#[$meta:meta])* $field:ident : $type:ty $(= $default:expr)?
                ),*
                $(,)?
            }
        ),*
        $(,)?
    ) => {
        #[derive(Clone, Debug, PartialEq, Serialize)]
        #[serde(rename_all = "snake_case", tag = "action")]
        pub enum ClickEvent {
            $(
                $action_variant {
                    $(
                        $(#[$meta])*
                        $field: $type
                    ),*
                }
            ),*
        }

        #[cfg(feature = "simdnbt")]
        impl simdnbt::Serialize for ClickEvent {
            fn to_compound(self) -> NbtCompound {
                let mut compound = NbtCompound::new();
                match self {
                    $(
                        Self::$action_variant { $($field),* } => {
                            compound.insert("action", stringify!($action_name));
                            $(
                                define_click_event_struct!(@write compound, $field $(, $default)?);
                            )*
                        }
                    )*
                };
                compound
            }
        }

        #[cfg(feature = "simdnbt")]
        impl simdnbt::Deserialize for ClickEvent {
            fn from_compound(
                compound: simdnbt::borrow::NbtCompound,
            ) -> Result<Self, simdnbt::DeserializeError> {
                let action = get_in_compound::<String>(&compound, "action")?;
                Ok(match action.as_str() {
                    $(
                        stringify!($action_name) => Self::$action_variant {
                            $(
                                $field: define_click_event_struct!(
                                    @read compound, $field $(, $default)?
                                )
                            ),*
                        },
                    )*
                    _ => return Err(DeserializeError::MismatchedFieldType(action.to_owned())),
                })
            }
        }

    }
}

define_click_event_struct! {
    open_url: OpenUrl {
        url: String,
    },
    open_file: OpenFile {
        path: String,
    },
    run_command: RunCommand {
        command: String,
    },
    suggest_command: SuggestCommand {
        command: String,
    },
    show_dialog: ShowDialog {
        #[cfg(feature = "simdnbt")]
        dialog: NbtTag,
    },
    change_page: ChangePage {
        page: i32,
    },
    copy_to_clipboard: CopyToClipboard {
        value: String,
    },
    custom: Custom {
        id: String,
        #[cfg(feature = "simdnbt")]
        #[serde(skip_serializing_if = "Option::is_none")]
        payload: Option<NbtTag> = None,
    },
}
