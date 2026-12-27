#![no_std]

#[derive(Clone, Copy)]
pub struct BidiClassMask(u32);

impl BidiClassMask {
    pub fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

pub const RTL_MASK: BidiClassMask = BidiClassMask(0);
pub const FIRST_BC_MASK: BidiClassMask = BidiClassMask(1);
pub const LAST_LTR_MASK: BidiClassMask = BidiClassMask(1);
pub const LAST_RTL_MASK: BidiClassMask = BidiClassMask(0);
pub const MIDDLE_LTR_MASK: BidiClassMask = BidiClassMask(1);
pub const MIDDLE_RTL_MASK: BidiClassMask = BidiClassMask(0);

#[derive(Clone, Copy)]
pub struct BidiClass(());

impl BidiClass {
    pub fn to_mask(self) -> BidiClassMask {
        BidiClassMask(1)
    }

    pub fn is_ltr(self) -> bool {
        true
    }

    pub fn is_nonspacing_mark(self) -> bool {
        false
    }

    pub fn is_european_number(self) -> bool {
        false
    }

    pub fn is_arabic_number(self) -> bool {
        false
    }
}

#[derive(Clone, Copy)]
pub struct JoiningTypeMask(());

impl JoiningTypeMask {
    pub fn intersects(self, _: Self) -> bool {
        true
    }
}

pub const LEFT_OR_DUAL_JOINING_MASK: JoiningTypeMask = JoiningTypeMask(());
pub const RIGHT_OR_DUAL_JOINING_MASK: JoiningTypeMask = JoiningTypeMask(());

#[derive(Clone, Copy)]
pub struct JoiningType(());

impl JoiningType {
    pub fn to_mask(self) -> JoiningTypeMask {
        JoiningTypeMask(())
    }

    pub fn is_transparent(self) -> bool {
        false
    }
}

#[derive(Default)]
pub struct Adapter(());

impl Adapter {
    pub const fn new() -> Self {
        Self(())
    }

    pub fn is_virama(&self, _: char) -> bool {
        true
    }

    pub fn is_mark(&self, _: char) -> bool {
        false
    }

    pub fn bidi_class(&self, _: char) -> BidiClass {
        BidiClass(())
    }

    pub fn joining_type(&self, _: char) -> JoiningType {
        JoiningType(())
    }

    pub fn map_normalize<'a, I: Iterator<Item = char> + 'a>(
        &'a self,
        iter: I,
    ) -> impl Iterator<Item = char> + 'a {
        iter.flat_map(|c| match c {
            '\u{3002}' | '\u{FF0E}' | '\u{FF61}' => '.',
            c => c,
        }
        .to_lowercase())
    }

    pub fn normalize_validate<'a, I: Iterator<Item = char> + 'a>(
        &'a self,
        iter: I,
    ) -> impl Iterator<Item = char> + 'a {
        iter
    }
}
