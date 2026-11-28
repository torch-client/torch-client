use std::path::Path;

use crate::util::pack::Source;

pub(crate) const NAME: &str = "Torch Vibrant";

macro_rules! files {
    ($($path:literal),* $(,)?) => {
        &[$(
            (concat!("/", $path), include_bytes!(concat!("builtin/torch_vibrant/", $path)) as &[u8]),
        )*]
    };
}

const FILES: &[(&str, &[u8])] = files![
    "pack.toml",
    "lang/en_us.toml",
    "bloom.wgsl",
    "opaque.wgsl",
    "present.wgsl",
    "translucent.wgsl",
    "lib/common.wgsl",
    "lib/daylight.wgsl",
    "lib/grade.wgsl",
    "lib/options.wgsl",
    "lib/shading.wgsl",
    "lib/shadow.wgsl",
    "lib/sky.wgsl",
    "lib/world.wgsl",
];

pub(crate) fn source(path: &Path) -> Option<Source> {
    is(path).then_some(Source::Embedded { files: FILES })
}

pub(crate) fn is(path: &Path) -> bool {
    path == crate::shaderpack::discover::dir().join(NAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_in_the_folder_is_embedded() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/shaderpack/native/builtin/torch_vibrant");
        let mut on_disk = Vec::new();
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    let rel = path
                        .strip_prefix(&root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    on_disk.push(format!("/{rel}"));
                }
            }
        }
        on_disk.sort();
        let mut embedded: Vec<String> = FILES.iter().map(|(path, _)| (*path).to_owned()).collect();
        embedded.sort();
        assert_eq!(on_disk, embedded);
    }

    #[test]
    fn the_built_in_pack_is_clean() {
        let report = super::super::check::check(&crate::shaderpack::discover::dir().join(NAME));
        assert!(
            report.problems.is_empty() && report.skipped.is_empty(),
            "{report}"
        );
    }
}
