//! The [`Memory`] trait (address space of the target process) and typed helpers on top of it.

/// Address space of the target process. Implemented by [`crate::ProcessMemory`] and by test fakes
/// such as [`crate::fake::FakeMemory`].
pub trait Memory {
    /// Fills `buffer` from `address`. False (buffer contents unspecified) when any byte is unreadable.
    fn try_read(&self, address: u64, buffer: &mut [u8]) -> bool;

    /// Writes to data pages. Use [`crate::PatchManager`] for code.
    fn try_write(&self, address: u64, data: &[u8]) -> bool;

    /// Writes regardless of page protection (code pages) and flushes the instruction cache.
    fn try_write_protected(&self, address: u64, data: &[u8]) -> bool;
}

/// True when the value could be a user-mode pointer on x64 Windows.
#[inline]
pub fn is_user_ptr(p: u64) -> bool {
    (0x10000..0x7FFF_FFFF_FFFF).contains(&p)
}

/// Numeric kind of a [`Pod`] type, used by `UnrealEngine::checked_offset` to match property types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PodKind {
    /// `f32`.
    Float,
    /// `f64`.
    Double,
    /// `i32` / `u32`.
    Int32,
    /// Any other integer, bool, array or user struct.
    Other,
}

/// Plain value that can be read from / written to game memory as little-endian bytes
/// (the C# `unmanaged` constraint). Implemented for the primitive numbers, `bool` and arrays of `Pod`.
/// Implement it for your own `#[derive(Clone, Copy, Default)]` structs (e.g. a 3 x f64 vector) with `kind() = Other`.
pub trait Pod: Copy + Default + 'static {
    /// Size in bytes.
    const SIZE: usize;
    /// Numeric kind, for property type checks.
    fn kind() -> PodKind {
        PodKind::Other
    }
    /// Decodes from exactly `SIZE` bytes.
    fn from_bytes(bytes: &[u8]) -> Self;
    /// Encodes into exactly `SIZE` bytes.
    fn to_bytes(&self, out: &mut [u8]);
}

macro_rules! pod_num {
    ($($t:ty => $k:expr),* $(,)?) => {$(
        impl Pod for $t {
            const SIZE: usize = std::mem::size_of::<$t>();
            fn kind() -> PodKind { $k }
            fn from_bytes(bytes: &[u8]) -> Self {
                let mut a = [0u8; std::mem::size_of::<$t>()];
                a.copy_from_slice(&bytes[..Self::SIZE]);
                <$t>::from_le_bytes(a)
            }
            fn to_bytes(&self, out: &mut [u8]) {
                out[..Self::SIZE].copy_from_slice(&self.to_le_bytes());
            }
        }
    )*};
}

pod_num! {
    u8 => PodKind::Other, i8 => PodKind::Other,
    u16 => PodKind::Other, i16 => PodKind::Other,
    u32 => PodKind::Int32, i32 => PodKind::Int32,
    u64 => PodKind::Other, i64 => PodKind::Other,
    f32 => PodKind::Float, f64 => PodKind::Double,
}

impl Pod for bool {
    const SIZE: usize = 1;
    fn from_bytes(bytes: &[u8]) -> Self {
        bytes[0] != 0
    }
    fn to_bytes(&self, out: &mut [u8]) {
        out[0] = *self as u8;
    }
}

impl<T: Pod, const N: usize> Pod for [T; N]
where
    [T; N]: Default,
{
    const SIZE: usize = T::SIZE * N;
    fn from_bytes(bytes: &[u8]) -> Self {
        let mut v = <[T; N]>::default();
        for (i, item) in v.iter_mut().enumerate() {
            *item = T::from_bytes(&bytes[i * T::SIZE..(i + 1) * T::SIZE]);
        }
        v
    }
    fn to_bytes(&self, out: &mut [u8]) {
        for (i, item) in self.iter().enumerate() {
            item.to_bytes(&mut out[i * T::SIZE..(i + 1) * T::SIZE]);
        }
    }
}

/// Typed helpers available on every [`Memory`] (including `dyn Memory` and `Arc<ProcessMemory>` via deref).
/// Reads of unreadable or non-user addresses return zero / default, as the C# trainer did.
pub trait MemoryExt: Memory {
    /// Reads a value; `None` when the address is not a user pointer or is unreadable.
    fn try_read_value<T: Pod>(&self, address: u64) -> Option<T> {
        if !is_user_ptr(address) {
            return None;
        }
        let mut small = [0u8; 64];
        let mut big;
        let buf: &mut [u8] = if T::SIZE <= small.len() {
            &mut small[..T::SIZE]
        } else {
            big = vec![0u8; T::SIZE];
            &mut big
        };
        if !self.try_read(address, buf) {
            return None;
        }
        Some(T::from_bytes(buf))
    }

    /// Reads a value, returning `T::default()` when the address is unreadable.
    fn read<T: Pod>(&self, address: u64) -> T {
        self.try_read_value(address).unwrap_or_default()
    }

    /// Writes a value; false when the address is not a user pointer or the write failed.
    fn write<T: Pod>(&self, address: u64, value: T) -> bool {
        if !is_user_ptr(address) {
            return false;
        }
        let mut small = [0u8; 64];
        let mut big;
        let buf: &mut [u8] = if T::SIZE <= small.len() {
            &mut small[..T::SIZE]
        } else {
            big = vec![0u8; T::SIZE];
            &mut big
        };
        value.to_bytes(buf);
        self.try_write(address, buf)
    }

    /// Reads `count` bytes, or `None` when unreadable.
    fn read_bytes(&self, address: u64, count: usize) -> Option<Vec<u8>> {
        if !is_user_ptr(address) {
            return None;
        }
        let mut buf = vec![0u8; count];
        self.try_read(address, &mut buf).then_some(buf)
    }

    fn read_ptr(&self, address: u64) -> u64 {
        self.read::<u64>(address)
    }
    fn read_u8(&self, address: u64) -> u8 {
        self.read(address)
    }
    fn read_i32(&self, address: u64) -> i32 {
        self.read(address)
    }
    fn read_u32(&self, address: u64) -> u32 {
        self.read(address)
    }
    fn read_u64(&self, address: u64) -> u64 {
        self.read(address)
    }
    fn read_f32(&self, address: u64) -> f32 {
        self.read(address)
    }
    fn read_f64(&self, address: u64) -> f64 {
        self.read(address)
    }
    fn write_u8(&self, address: u64, v: u8) -> bool {
        self.write(address, v)
    }
    fn write_i32(&self, address: u64, v: i32) -> bool {
        self.write(address, v)
    }
    fn write_u32(&self, address: u64, v: u32) -> bool {
        self.write(address, v)
    }
    fn write_u64(&self, address: u64, v: u64) -> bool {
        self.write(address, v)
    }
    fn write_ptr(&self, address: u64, v: u64) -> bool {
        self.write(address, v)
    }
    fn write_f32(&self, address: u64, v: f32) -> bool {
        self.write(address, v)
    }
    fn write_f64(&self, address: u64, v: f64) -> bool {
        self.write(address, v)
    }
}

impl<M: Memory + ?Sized> MemoryExt for M {}

impl<M: Memory + ?Sized> Memory for std::sync::Arc<M> {
    fn try_read(&self, address: u64, buffer: &mut [u8]) -> bool {
        (**self).try_read(address, buffer)
    }
    fn try_write(&self, address: u64, data: &[u8]) -> bool {
        (**self).try_write(address, data)
    }
    fn try_write_protected(&self, address: u64, data: &[u8]) -> bool {
        (**self).try_write_protected(address, data)
    }
}

impl<M: Memory + ?Sized> Memory for &M {
    fn try_read(&self, address: u64, buffer: &mut [u8]) -> bool {
        (**self).try_read(address, buffer)
    }
    fn try_write(&self, address: u64, data: &[u8]) -> bool {
        (**self).try_write(address, data)
    }
    fn try_write_protected(&self, address: u64, data: &[u8]) -> bool {
        (**self).try_write_protected(address, data)
    }
}

/// Little-endian field readers over a byte slice (BitConverter equivalents). Out-of-range reads return 0.
pub mod le {
    pub fn u16_at(d: &[u8], at: usize) -> u16 {
        at.checked_add(2).and_then(|e| d.get(at..e)).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
    }
    pub fn i32_at(d: &[u8], at: usize) -> i32 {
        at.checked_add(4).and_then(|e| d.get(at..e)).map_or(0, |b| i32::from_le_bytes(b.try_into().unwrap()))
    }
    pub fn u32_at(d: &[u8], at: usize) -> u32 {
        at.checked_add(4).and_then(|e| d.get(at..e)).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()))
    }
    pub fn u64_at(d: &[u8], at: usize) -> u64 {
        at.checked_add(8).and_then(|e| d.get(at..e)).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap()))
    }
    pub fn i64_at(d: &[u8], at: usize) -> i64 {
        at.checked_add(8).and_then(|e| d.get(at..e)).map_or(0, |b| i64::from_le_bytes(b.try_into().unwrap()))
    }
}
