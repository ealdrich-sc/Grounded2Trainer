//! Chain walks and container readers shared by the inventory & progress cheats (port of `InventoryShared.cs`). Read-only.

use anyhow::{anyhow, bail, Result};
use g2_memory::{is_user_ptr, Memory, MemoryExt};
use g2_unreal::UnrealEngine;

/// Element stride of a TMap<GameplayTag, int32>: pair {GameplayTag 8, int 4} + hash 8.
pub const TAG_INT_STRIDE: u64 = 0x14;

/// The player's equipment slots read by [`equipped_items`].
pub const EQUIPMENT_SLOTS: [&str; 7] = ["MainHand", "OffHand", "Head", "Chest", "Arms", "Legs", "Glider"];

/// `base + offset` for offsets stored as `u64` (sign-extended from C#'s int), wrapping like C#'s `(ulong)` casts.
#[inline]
pub fn at(base: u64, offset: u64) -> u64 {
    base.wrapping_add(offset)
}

/// Sign-extends a reflected `i32` offset to the `u64` form used for address arithmetic.
#[inline]
pub fn off(v: i32) -> u64 {
    v as i64 as u64
}

/// The live game state's PartyComponent (science, molars, research), or 0 in menus.
pub fn party_component(ue: &UnrealEngine) -> Result<u64> {
    let game_state = ue.read_object(ue.world()?, "World", "GameState")?;
    if game_state == 0 || !ue.is_a(game_state, "InGameGameState") {
        return Ok(0);
    }
    let party = ue.read_object(game_state, "InGameGameState", "PartyComponent")?;
    Ok(if party != 0 && ue.is_a(party, "PartyComponent") { party } else { 0 })
}

/// Elements of a TMap/TSet: the address of each allocated element's payload (the key/value pair).
/// `element_size` is sizeof(TSetElement) = pair size rounded up + 8 (HashNextId, HashIndex).
pub fn map_elements<M: Memory + ?Sized>(m: &M, map_address: u64, element_size: u64, max_count: i32) -> Vec<u64> {
    let mut result = Vec::new();
    let data = m.read_ptr(map_address);
    let num = m.read_i32(map_address.wrapping_add(0x08));
    if num <= 0 || num > max_count || !is_user_ptr(data) {
        return result;
    }
    // TBitArray AllocationFlags at +0x10: 4 inline dwords, SecondaryData ptr at +0x20, NumBits +0x28, MaxBits +0x2C.
    let max_bits = m.read_i32(map_address.wrapping_add(0x2C));
    let bits_at = if max_bits > 128 { m.read_ptr(map_address.wrapping_add(0x20)) } else { map_address.wrapping_add(0x10) };
    let Some(bits) = m.read_bytes(bits_at, (num as usize).div_ceil(8)) else { return result };
    for i in 0..num as usize {
        if bits[i >> 3] & (1 << (i & 7)) != 0 {
            result.push(data.wrapping_add(i as u64 * element_size));
        }
    }
    result
}

/// Offset of a TMap<GameplayTag, int32> property (element layout {tag 8, int 4} + hash 8 = 0x14); errs when the type differs.
pub fn tag_int_map_offset(ue: &UnrealEngine, class_name: &str, property: &str) -> Result<u64> {
    let p = ue
        .find_property(class_name, property)
        .ok_or_else(|| anyhow!("{class_name}.{property} not found in this game version."))?;
    check_tag_int_map(class_name, property, &p.type_name, p.detail.as_deref(), &p.type_text())?;
    Ok(off(p.offset))
}

/// The type test of [`tag_int_map_offset`], separated so it can be unit tested.
fn check_tag_int_map(class_name: &str, property: &str, type_name: &str, detail: Option<&str>, type_text: &str) -> Result<()> {
    if type_name != "MapProperty" || detail != Some("StructProperty<GameplayTag>, IntProperty") {
        bail!("{class_name}.{property} is {type_text}, not a map of GameplayTag to int.");
    }
    Ok(())
}

/// Row memory of a UDataTable row by FName (packed index/number), or 0. RowMap is TMap<FName, uint8*> right after RowStruct.
pub fn find_row(ue: &UnrealEngine, data_table: u64, row_name: u64) -> Result<u64> {
    if !is_user_ptr(data_table) {
        return Ok(0);
    }
    let row_map = data_table.wrapping_add(ue.offset("DataTable", "RowStruct")?).wrapping_add(8);
    Ok(find_row_in_map(&**ue.memory(), row_map, row_name))
}

/// Looks `row_name` up in a DataTable RowMap (TMap<FName, uint8*>, element stride 0x18); 0 when absent.
fn find_row_in_map<M: Memory + ?Sized>(m: &M, row_map: u64, row_name: u64) -> u64 {
    for e in map_elements(m, row_map, 0x18, 65536) {
        if m.read_u64(e) == row_name {
            return m.read_ptr(e + 8);
        }
    }
    0
}

/// Array stride of a reflected struct: UStruct.PropertiesSize rounded up to UStruct.MinAlignment (errs when missing).
/// MinAlignment follows PropertiesSize; in this build it is a 16-bit field (the next 16 bits hold other data),
/// so only the low half is used and it must be a power of two up to 16.
pub fn struct_size(ue: &UnrealEngine, name: &str) -> Result<u64> {
    let s = ue
        .get_struct_by_name(name)
        .ok_or_else(|| anyhow!("Struct {name} not found in this game version."))?;
    let align = ue
        .memory()
        .read::<i16>(s.address.wrapping_add(off(ue.layout().properties_size)).wrapping_add(4));
    aligned_stride(name, s.size, align)
}

/// `size` rounded up to `align` after the sanity checks of [`struct_size`].
fn aligned_stride(name: &str, size: i32, align: i16) -> Result<u64> {
    let align = align as i32;
    if !(1..=16).contains(&align) || (align & (align - 1)) != 0 {
        bail!("Struct {name} alignment reads as {align}; layout not recognised.");
    }
    if size <= 0 {
        bail!("Struct {name} size reads as {size}.");
    }
    Ok(off((size + align - 1) & !(align - 1)))
}

/// Offset of a field inside a reflected struct (errs when missing).
pub fn field_offset(ue: &UnrealEngine, struct_name: &str, field: &str) -> Result<u64> {
    ue.get_struct_by_name(struct_name)
        .and_then(|s| s.properties.iter().find(|p| p.name == field).map(|p| off(p.offset)))
        .ok_or_else(|| anyhow!("{struct_name}.{field} not found in this game version."))
}

/// The player's equipped items (main/off hand, armor, glider); empty without a pawn.
pub fn equipped_items(ue: &UnrealEngine) -> Result<Vec<u64>> {
    let mut list = Vec::new();
    let pawn = ue.local_pawn()?;
    let equipment = ue.read_object(pawn, "SurvivalCharacter", "EquipmentComponent")?;
    if equipment == 0 || !ue.is_a(equipment, "EquipmentComponent") {
        return Ok(list);
    }
    for slot in EQUIPMENT_SLOTS {
        let item = ue.read_object(equipment, "EquipmentComponent", slot)?;
        if item != 0 && ue.is_a(item, "Item") {
            list.push(item);
        }
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use g2_memory::fake::FakeMemory;

    const MAP: u64 = 0x10_0000;
    const DATA: u64 = 0x20_0000;
    const BITS: u64 = 0x30_0000;

    /// Writes a TMap header at MAP: data pointer, count, inline (or secondary) allocation bits.
    fn map(m: &FakeMemory, num: i32, max_bits: i32, bits: &[u8]) {
        m.map(MAP, 0x30);
        m.map(DATA, 0x10000);
        m.poke(MAP, &DATA.to_le_bytes());
        m.poke(MAP + 8, &num.to_le_bytes());
        m.poke(MAP + 0x2C, &max_bits.to_le_bytes());
        if max_bits > 128 {
            m.map(BITS, 0x100);
            m.poke(MAP + 0x20, &BITS.to_le_bytes());
            m.poke(BITS, bits);
        } else {
            m.poke(MAP + 0x10, bits);
        }
    }

    #[test]
    fn map_elements_follows_inline_allocation_bits() {
        let m = FakeMemory::new();
        map(&m, 10, 128, &[0b1010_0101, 0b10]);
        let got = map_elements(&m, MAP, TAG_INT_STRIDE, 256);
        let want: Vec<u64> = [0u64, 2, 5, 7, 9].iter().map(|i| DATA + i * TAG_INT_STRIDE).collect();
        assert_eq!(want, got);
    }

    #[test]
    fn map_elements_uses_secondary_bits_above_128() {
        let m = FakeMemory::new();
        map(&m, 3, 256, &[0b110]);
        assert_eq!(vec![DATA + 0x18, DATA + 0x30], map_elements(&m, MAP, 0x18, 256));
    }

    #[test]
    fn map_elements_rejects_bad_headers() {
        let m = FakeMemory::new();
        map(&m, 0, 128, &[0xFF]);
        assert!(map_elements(&m, MAP, TAG_INT_STRIDE, 256).is_empty());
        map(&m, 257, 128, &[0xFF]);
        assert!(map_elements(&m, MAP, TAG_INT_STRIDE, 256).is_empty());
        map(&m, -1, 128, &[0xFF]);
        assert!(map_elements(&m, MAP, TAG_INT_STRIDE, 256).is_empty());
        // Data pointer not a user pointer.
        map(&m, 2, 128, &[0xFF]);
        m.poke(MAP, &0x100u64.to_le_bytes());
        assert!(map_elements(&m, MAP, TAG_INT_STRIDE, 256).is_empty());
        // Secondary bit array unreadable.
        map(&m, 2, 256, &[0xFF]);
        m.poke(MAP + 0x20, &0x7000_0000u64.to_le_bytes());
        assert!(map_elements(&m, MAP, TAG_INT_STRIDE, 256).is_empty());
        // Unmapped map.
        assert!(map_elements(&m, 0x9000_0000, TAG_INT_STRIDE, 256).is_empty());
    }

    #[test]
    fn find_row_in_map_matches_name() {
        let m = FakeMemory::new();
        map(&m, 3, 128, &[0b101]);
        for (i, name, row) in [(0u64, 11u64, 0xAAAA_0000u64), (1, 22, 0xBBBB_0000), (2, 33, 0xCCCC_0000)] {
            m.poke(DATA + i * 0x18, &name.to_le_bytes());
            m.poke(DATA + i * 0x18 + 8, &row.to_le_bytes());
        }
        assert_eq!(0xAAAA_0000, find_row_in_map(&m, MAP, 11));
        assert_eq!(0, find_row_in_map(&m, MAP, 22)); // slot 1 is not allocated
        assert_eq!(0xCCCC_0000, find_row_in_map(&m, MAP, 33));
        assert_eq!(0, find_row_in_map(&m, MAP, 44));
    }

    #[test]
    fn aligned_stride_rounds_and_checks() {
        assert_eq!(0x10, aligned_stride("S", 0xC, 8).unwrap());
        assert_eq!(0xC, aligned_stride("S", 0xC, 4).unwrap());
        assert_eq!(0x10, aligned_stride("S", 0x10, 16).unwrap());
        assert_eq!(5, aligned_stride("S", 5, 1).unwrap());
        assert_eq!("Struct S alignment reads as 0; layout not recognised.", aligned_stride("S", 8, 0).unwrap_err().to_string());
        assert_eq!("Struct S alignment reads as 3; layout not recognised.", aligned_stride("S", 8, 3).unwrap_err().to_string());
        assert_eq!("Struct S alignment reads as 32; layout not recognised.", aligned_stride("S", 8, 32).unwrap_err().to_string());
        assert_eq!("Struct S alignment reads as -8; layout not recognised.", aligned_stride("S", 8, -8).unwrap_err().to_string());
        assert_eq!("Struct S size reads as 0.", aligned_stride("S", 0, 8).unwrap_err().to_string());
    }

    #[test]
    fn tag_int_map_type_check() {
        let ok = "StructProperty<GameplayTag>, IntProperty";
        assert!(check_tag_int_map("G", "M", "MapProperty", Some(ok), "").is_ok());
        let err = check_tag_int_map("G", "M", "MapProperty", Some("NameProperty, IntProperty"), "MapProperty<NameProperty, IntProperty>");
        assert_eq!(
            "G.M is MapProperty<NameProperty, IntProperty>, not a map of GameplayTag to int.",
            err.unwrap_err().to_string()
        );
        assert!(check_tag_int_map("G", "M", "SetProperty", Some(ok), "").is_err());
        assert!(check_tag_int_map("G", "M", "MapProperty", None, "").is_err());
    }
}
