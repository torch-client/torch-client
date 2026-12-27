use azalea_registry::builtin::ItemKind;

pub(crate) const DEFAULT_NAMESPACE: &str = "minecraft";

pub(crate) fn valid_namespace(namespace: &str) -> bool {
    namespace != ".."
        && namespace
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.'))
}

pub(crate) fn valid_path(path: &str) -> bool {
    path.bytes()
        .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.' | b'/'))
}

pub(crate) fn plain_parts(path: &str) -> bool {
    !path.split('/').any(|part| matches!(part, "" | "." | ".."))
}

pub(crate) fn split(text: &str) -> (&str, &str) {
    match text.split_once(':') {
        Some(("", path)) => (DEFAULT_NAMESPACE, path),
        Some(pair) => pair,
        None => (DEFAULT_NAMESPACE, text),
    }
}

pub(crate) fn parse(text: &str) -> Option<String> {
    let (namespace, path) = split(text);
    (valid_namespace(namespace) && valid_path(path)).then(|| format!("{namespace}:{path}"))
}

#[inline]
pub(crate) fn item_path(kind: ItemKind) -> &'static str {
    kind.to_str().trim_start_matches("minecraft:")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_parse_like_vanilla() {
        assert_eq!(parse("stone").as_deref(), Some("minecraft:stone"));
        assert_eq!(parse(":stone").as_deref(), Some("minecraft:stone"));
        assert_eq!(parse("mod:a/b.c").as_deref(), Some("mod:a/b.c"));
        assert_eq!(parse("").as_deref(), Some("minecraft:"));
        assert_eq!(parse("Stone"), None);
        assert_eq!(parse("a:b:c"), None);
        assert_eq!(parse("a/b:c"), None);
        assert_eq!(parse("..:c"), None);
    }

    #[test]
    fn a_part_that_is_no_name_is_found() {
        assert!(plain_parts("font/ascii.png"));
        assert!(plain_parts("a..b/.c"));
        for path in ["", "/dev/zero", "a//b", "a/", "./a", "a/../b", ".."] {
            assert!(!plain_parts(path), "{path}");
        }
    }
}
