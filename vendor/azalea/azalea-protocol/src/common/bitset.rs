use azalea_buf::AzBuf;
use azalea_core::bitset::JavaBitSet;

#[derive(AzBuf, Clone, Debug, Default, PartialEq)]
pub struct BitSet {
    pub data: Box<[u8]>,
}

impl From<BitSet> for JavaBitSet {
    fn from(bitset: BitSet) -> Self {
        let num_bits = bitset.data.len() * 8;
        let mut result = JavaBitSet::new(num_bits);
        for index in 0..num_bits {
            if bitset.get(index).unwrap_or_default() {
                result.set(index);
            }
        }
        result
    }
}
impl From<JavaBitSet> for BitSet {
    fn from(bitset: JavaBitSet) -> Self {
        let num_bits = bitset.len();
        let mut result = BitSet {
            data: vec![0; num_bits / 8].into(),
        };
        for index in 0..num_bits {
            if bitset.get(index).unwrap_or_default() {
                result.set(index);
            }
        }
        result
    }
}

impl BitSet {
    fn get(&self, index: usize) -> Option<bool> {
        self.data
            .get(index / 8)
            .map(|word| (word & (1u8 << (index % 8))) != 0)
    }
    pub fn set(&mut self, bit_index: usize) {
        self.data[bit_index / 8] |= 1u8 << (bit_index % 8);
    }
}
