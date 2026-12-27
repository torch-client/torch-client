use bevy::mesh::{MeshVertexAttribute, VertexFormat};

pub const ATTRIBUTE_COLOR: MeshVertexAttribute =
    MeshVertexAttribute::new("Esp_Color", 900, VertexFormat::Unorm8x4);

pub const ATTRIBUTE_PACKED: MeshVertexAttribute =
    MeshVertexAttribute::new("Esp_Packed", 901, VertexFormat::Uint32);
