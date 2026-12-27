use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[derive(Clone, Copy, Debug)]
pub enum Shape {
    Box {
        min: [f64; 3],
        max: [f64; 3],
    },
    Line {
        from: [f64; 3],
        to: [f64; 3],
        width: f64,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub shape: Shape,
    pub argb: u32,
    pub outline: bool,
    pub through: bool,
}

impl Node {
    pub fn boxed(min: [f64; 3], max: [f64; 3], argb: u32, through: bool) -> Node {
        Node {
            shape: Shape::Box { min, max },
            argb,
            outline: true,
            through,
        }
    }

    pub fn line(from: [f64; 3], to: [f64; 3], width: f64, argb: u32, through: bool) -> Node {
        Node {
            shape: Shape::Line { from, to, width },
            argb,
            outline: false,
            through,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Label {
    pub pos: [f64; 3],
    pub text: Arc<str>,
    pub sub: Arc<str>,
    pub focus: Arc<str>,
    pub distance: bool,
    pub argb: u32,
    pub scale: f32,
    pub range: f32,
    pub lift: f32,
}

#[cfg(lua_mods)]
#[derive(Clone, Debug)]
pub struct Image {
    pub id: u64,
    pub picture: Arc<super::world_images::Picture>,
    pub pos: [f64; 3],
    pub size: [f32; 2],
    pub rotation: [f32; 3],
    pub full_bright: bool,
    pub alpha: f32,
    pub range: f32,
}

struct Layer<T> {
    owners: BTreeMap<&'static str, Arc<Vec<T>>>,
    merged: Option<Arc<Vec<T>>>,
}

impl<T: Clone> Layer<T> {
    const fn new() -> Self {
        Layer {
            owners: BTreeMap::new(),
            merged: None,
        }
    }

    fn set(&mut self, owner: &'static str, items: Vec<T>) {
        if items.is_empty() {
            if self.owners.remove(owner).is_none() {
                return;
            }
        } else {
            self.owners.insert(owner, Arc::new(items));
        }
        self.merged = match self.owners.len() {
            0 => None,
            1 => self.owners.values().next().cloned(),
            _ => Some(Arc::new(
                self.owners
                    .values()
                    .flat_map(|n| n.iter().cloned())
                    .collect(),
            )),
        };
    }
}

static SCENE: Mutex<Layer<Node>> = Mutex::new(Layer::new());
static LABELS: Mutex<Layer<Label>> = Mutex::new(Layer::new());
#[cfg(lua_mods)]
static IMAGES: Mutex<Layer<Image>> = Mutex::new(Layer::new());

fn lock<T>(m: &'static Mutex<Layer<T>>) -> MutexGuard<'static, Layer<T>> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn set(owner: &'static str, nodes: Vec<Node>) {
    lock(&SCENE).set(owner, nodes);
}

pub fn clear(owner: &'static str) {
    set(owner, Vec::new());
    set_labels(owner, Vec::new());
    #[cfg(lua_mods)]
    set_images(owner, Vec::new());
}

#[cfg(lua_mods)]
pub fn set_images(owner: &'static str, images: Vec<Image>) {
    lock(&IMAGES).set(owner, images);
}

#[cfg(lua_mods)]
pub fn images() -> Option<Arc<Vec<Image>>> {
    lock(&IMAGES).merged.clone()
}

pub fn scene() -> Option<Arc<Vec<Node>>> {
    lock(&SCENE).merged.clone()
}

pub fn set_labels(owner: &'static str, labels: Vec<Label>) {
    lock(&LABELS).set(owner, labels);
}

pub fn labels() -> Option<Arc<Vec<Label>>> {
    lock(&LABELS).merged.clone()
}
