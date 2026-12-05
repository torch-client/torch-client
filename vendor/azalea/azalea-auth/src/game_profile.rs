use std::{
    io::{self, Write},
    sync::Arc,
};

use azalea_buf::{AzBuf, AzBufLimited, AzBufVar, BufReadError, BufReadErrorRepr};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize, Serializer};
use uuid::Uuid;

#[derive(AzBuf, Clone, Debug, Default, Eq, PartialEq)]
pub struct GameProfile {
    pub uuid: Uuid,
    pub name: String,
    pub properties: Arc<GameProfileProperties>,
}

impl GameProfile {
    pub fn new(uuid: Uuid, name: String) -> Self {
        GameProfile {
            uuid,
            name,
            properties: Arc::new(GameProfileProperties::default()),
        }
    }
}

impl From<SerializableGameProfile> for GameProfile {
    fn from(value: SerializableGameProfile) -> Self {
        Self {
            uuid: value.id.unwrap_or_default(),
            name: value.name.unwrap_or_default(),
            properties: Arc::new(value.properties.into()),
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GameProfileProperties {
    pub map: IndexMap<String, ProfilePropertyValue>,
}
const MAX_PROPERTIES: u32 = 16;
const MAX_PROPERTY_NAME: u32 = 64;
const MAX_PROPERTY_VALUE: u32 = 32767;
const MAX_PROPERTY_SIGNATURE: u32 = 1024;

fn write_limited_string(buf: &mut impl Write, string: &str, max: u32) -> io::Result<()> {
    let length = string.encode_utf16().count();
    if length > max as usize {
        return Err(io::Error::other(format!(
            "String too big (was {length} characters, max {max})"
        )));
    }
    (string.len() as u32).azalea_write_var(buf)?;
    buf.write_all(string.as_bytes())
}

impl AzBuf for GameProfileProperties {
    fn azalea_read(buf: &mut io::Cursor<&[u8]>) -> Result<Self, BufReadError> {
        let mut properties = IndexMap::new();
        let properties_len = u32::azalea_read_var(buf)?;
        if properties_len > MAX_PROPERTIES {
            return Err(BufReadErrorRepr::VecLengthTooLong {
                length: properties_len,
                max_length: MAX_PROPERTIES,
            }
            .into());
        }
        for _ in 0..properties_len {
            let key = String::azalea_read_limited(buf, MAX_PROPERTY_NAME)?;
            let value = ProfilePropertyValue::azalea_read(buf)?;
            properties.insert(key, value);
        }
        Ok(GameProfileProperties { map: properties })
    }
    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        if self.map.len() > MAX_PROPERTIES as usize {
            return Err(io::Error::other(format!(
                "{} elements exceeded max size of: {MAX_PROPERTIES}",
                self.map.len()
            )));
        }
        (self.map.len() as u32).azalea_write_var(buf)?;
        for (key, value) in &self.map {
            write_limited_string(buf, key, MAX_PROPERTY_NAME)?;
            value.azalea_write(buf)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProfilePropertyValue {
    pub value: String,
    pub signature: Option<String>,
}
impl AzBuf for ProfilePropertyValue {
    fn azalea_read(buf: &mut io::Cursor<&[u8]>) -> Result<Self, BufReadError> {
        let value = String::azalea_read_limited(buf, MAX_PROPERTY_VALUE)?;
        let signature = Option::<String>::azalea_read_limited(buf, MAX_PROPERTY_SIGNATURE)?;
        Ok(ProfilePropertyValue { value, signature })
    }
    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        write_limited_string(buf, &self.value, MAX_PROPERTY_VALUE)?;
        match &self.signature {
            Some(signature) => {
                true.azalea_write(buf)?;
                write_limited_string(buf, signature, MAX_PROPERTY_SIGNATURE)?;
            }
            None => false.azalea_write(buf)?,
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SerializableGameProfile {
    #[serde(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Uuid>,
    #[serde(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    #[serde(skip_serializing_if = "SerializableProfileProperties::is_empty")]
    pub properties: SerializableProfileProperties,
}

impl From<GameProfile> for SerializableGameProfile {
    fn from(value: GameProfile) -> Self {
        Self {
            id: Some(value.uuid),
            name: Some(value.name),
            properties: (*value.properties).clone().into(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(transparent)]
pub struct SerializableProfileProperties {
    pub list: Vec<SerializableProfilePropertyValue>,
}
impl SerializableProfileProperties {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SerializableProfilePropertyValue {
    pub name: String,
    pub value: String,
    #[serde(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

impl From<GameProfileProperties> for SerializableProfileProperties {
    fn from(value: GameProfileProperties) -> Self {
        let mut list = Vec::new();
        for (name, entry) in value.map {
            list.push(SerializableProfilePropertyValue {
                name,
                value: entry.value,
                signature: entry.signature,
            });
        }
        Self { list }
    }
}
impl From<SerializableProfileProperties> for GameProfileProperties {
    fn from(value: SerializableProfileProperties) -> Self {
        let mut map = IndexMap::new();
        for entry in value.list {
            map.insert(
                entry.name,
                ProfilePropertyValue {
                    value: entry.value,
                    signature: entry.signature,
                },
            );
        }
        Self { map }
    }
}
impl Serialize for GameProfile {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let serializable = SerializableGameProfile::from(self.clone());
        serializable.serialize(serializer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deserialize_game_profile() {
        let json = r#"{
            "id": "f1a2b3c4-d5e6-f7a8-b9c0-d1e2f3a4b5c6",
            "name": "Notch",
            "properties": [
                {
                    "name": "qwer",
                    "value": "asdf",
                    "signature": "zxcv"
                }
            ]
        }"#;
        let profile =
            GameProfile::from(serde_json::from_str::<SerializableGameProfile>(json).unwrap());
        assert_eq!(
            profile,
            GameProfile {
                uuid: Uuid::parse_str("f1a2b3c4-d5e6-f7a8-b9c0-d1e2f3a4b5c6").unwrap(),
                name: "Notch".to_owned(),
                properties: {
                    let mut map = IndexMap::new();
                    map.insert(
                        "qwer".to_owned(),
                        ProfilePropertyValue {
                            value: "asdf".to_owned(),
                            signature: Some("zxcv".to_owned()),
                        },
                    );
                    GameProfileProperties { map }.into()
                },
            }
        );
    }
}
