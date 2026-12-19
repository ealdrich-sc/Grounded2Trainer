//! External view of the game's Unreal reflection data.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{anyhow, bail, Result};
use g2_memory::{is_user_ptr, le, MemoryExt, ModuleImage, Pod, PodKind, SharedMemory};

use crate::names::NamePool;
use crate::objects::{ObjectArray, ObjectHeader};
use crate::reflection::{FunctionInfo, PropertyInfo, StructInfo, UnrealLayout};

/// `base + offset` with C#'s `(ulong)int` wrap-around semantics.
#[inline]
fn at(base: u64, offset: i32) -> u64 {
    base.wrapping_add(offset as i64 as u64)
}

type PropertyCache = HashMap<String, HashMap<String, Option<Arc<PropertyInfo>>>>;

fn short_type_name<T>() -> &'static str {
    let full = std::any::type_name::<T>();
    full.rsplit("::").next().unwrap_or(full)
}

/// External view of the game's Unreal reflection data. Everything is resolved by name at attach time,
/// so cheats written as "Class.Property" keep working across game updates.
///
/// All methods take `&self`; caches use interior mutability, so the type is `Send` but not `Sync`
/// (use it from one thread at a time, e.g. the cheat host's worker).
pub struct UnrealEngine {
    memory: SharedMemory,
    image: Arc<ModuleImage>,
    names: NamePool,
    objects: ObjectArray,
    layout: UnrealLayout,

    snapshot: RefCell<Arc<Vec<ObjectHeader>>>,
    by_address: RefCell<Arc<HashMap<u64, ObjectHeader>>>,
    structs: RefCell<HashMap<u64, Arc<StructInfo>>>,
    struct_by_name: RefCell<HashMap<String, u64>>,
    /// class -> property -> result (None = known absent).
    property_cache: RefCell<PropertyCache>,
    game_engine: Cell<u64>,
}

impl UnrealEngine {
    /// Finds the name pool and object table, snapshots the objects and calibrates the reflection layout.
    /// Errs with a readable message saying which required structure was not found.
    pub fn attach(memory: SharedMemory, image: Arc<ModuleImage>) -> Result<UnrealEngine> {
        let names = NamePool::find(memory.clone(), &image).ok_or_else(|| anyhow!("FNamePool not found in the game module."))?;
        let objects =
            ObjectArray::find(memory.clone(), &image).ok_or_else(|| anyhow!("GUObjectArray not found in the game module."))?;
        let mut engine = UnrealEngine {
            memory,
            image,
            names,
            objects,
            layout: UnrealLayout::default(),
            snapshot: RefCell::default(),
            by_address: RefCell::default(),
            structs: RefCell::default(),
            struct_by_name: RefCell::default(),
            property_cache: RefCell::default(),
            game_engine: Cell::new(0),
        };
        engine.refresh();
        engine.calibrate()?;
        Ok(engine)
    }

    pub fn memory(&self) -> &SharedMemory {
        &self.memory
    }
    pub fn image(&self) -> &Arc<ModuleImage> {
        &self.image
    }
    pub fn names(&self) -> &NamePool {
        &self.names
    }
    pub fn objects(&self) -> &ObjectArray {
        &self.objects
    }
    pub fn layout(&self) -> &UnrealLayout {
        &self.layout
    }

    // ---------------------------------------------------------------- objects

    /// Re-reads the object table. Call after a level load, or when a lookup of a newly spawned object fails.
    pub fn refresh(&self) {
        let snap = self.objects.snapshot();
        let mut map = HashMap::with_capacity(snap.len());
        for h in &snap {
            map.insert(h.address, *h);
        }
        *self.snapshot.borrow_mut() = Arc::new(snap);
        *self.by_address.borrow_mut() = Arc::new(map);
    }

    /// Object headers from the last [`Self::refresh`] (cheap: shares the vector).
    pub fn snapshot(&self) -> Arc<Vec<ObjectHeader>> {
        self.snapshot.borrow().clone()
    }

    fn cached_header(&self, address: u64) -> Option<ObjectHeader> {
        self.by_address.borrow().get(&address).copied()
    }

    fn header(&self, address: u64) -> Option<ObjectHeader> {
        self.cached_header(address).or_else(|| self.objects.read_header(address))
    }

    /// Name of the object a header describes, e.g. "Foo_3".
    pub fn name_of_header(&self, h: &ObjectHeader) -> String {
        self.names.get_numbered(h.name_index, h.name_number)
    }

    /// Object name ("" if unreadable). Uses the snapshot header when present, else a live read.
    pub fn name_of(&self, obj: u64) -> String {
        self.header(obj).map(|h| self.name_of_header(&h)).unwrap_or_default()
    }

    /// Name of the object's class, read live.
    pub fn class_name_of(&self, obj: u64) -> String {
        self.objects.read_header(obj).map(|h| self.name_of(h.class)).unwrap_or_default()
    }

    /// Outer chain joined with dots, e.g. "/Script/Engine.Actor".
    pub fn path_of(&self, mut obj: u64) -> String {
        let mut parts = Vec::new();
        for _ in 0..32 {
            let Some(h) = self.header(obj) else { break };
            parts.push(self.name_of_header(&h));
            if h.outer == 0 {
                break;
            }
            obj = h.outer;
        }
        parts.reverse();
        parts.join(".")
    }

    /// True when the object's class is, or derives from, the named class.
    /// Live read: a cached header would vouch for a destroyed object.
    pub fn is_a(&self, obj: u64, class_name: &str) -> bool {
        self.objects
            .read_header(obj)
            .is_some_and(|h| self.class_derives_from(h.class, class_name))
    }

    pub fn class_derives_from(&self, mut class_address: u64, class_name: &str) -> bool {
        for _ in 0..64 {
            if !is_user_ptr(class_address) {
                break;
            }
            if self.name_of(class_address) == class_name {
                return true;
            }
            class_address = self.memory.read_ptr(at(class_address, self.layout.super_struct));
        }
        false
    }

    /// Live instances (from the last [`Self::refresh`]) of the class or its subclasses, without class default
    /// objects and the component templates they own.
    pub fn find_instances(&self, class_name: &str) -> Vec<u64> {
        let snap = self.snapshot();
        let mut verdict: HashMap<u64, bool> = HashMap::new();
        let mut result = Vec::new();
        for h in snap.iter() {
            let m = *verdict
                .entry(h.class)
                .or_insert_with(|| self.class_derives_from(h.class, class_name));
            if m && !self.is_template(*h) {
                result.push(h.address);
            }
        }
        result
    }

    /// True for class default objects and the component templates they own.
    fn is_template(&self, mut h: ObjectHeader) -> bool {
        for _ in 0..8 {
            if self.name_of_header(&h).starts_with("Default__") {
                return true;
            }
            if h.outer == 0 {
                return false;
            }
            match self.cached_header(h.outer) {
                Some(o) => h = o,
                None => return false,
            }
        }
        false
    }

    /// First snapshot object with this exact name whose class has this exact name, or 0.
    pub fn find_object(&self, class_name: &str, name: &str) -> u64 {
        let snap = self.snapshot();
        snap.iter()
            .find(|h| self.name_of_header(h) == name && self.name_of(h.class) == class_name)
            .map_or(0, |h| h.address)
    }

    // ---------------------------------------------------------------- reflection

    fn is_struct_kind(kind: &str) -> bool {
        kind.ends_with("Class") || kind.ends_with("Struct")
    }

    /// Address of the class or struct with this short name (e.g. "Actor", "Vector"), or 0.
    pub fn find_struct(&self, name: &str) -> u64 {
        if self.struct_by_name.borrow().is_empty() {
            let snap = self.snapshot();
            let mut map = HashMap::new();
            for h in snap.iter() {
                if Self::is_struct_kind(&self.name_of(h.class)) {
                    map.entry(self.name_of_header(h)).or_insert(h.address);
                }
            }
            *self.struct_by_name.borrow_mut() = map;
        }
        self.struct_by_name.borrow().get(name).copied().unwrap_or(0)
    }

    /// Class or struct at this address with its own properties (cached), or `None`.
    pub fn get_struct(&self, address: u64) -> Option<Arc<StructInfo>> {
        if !is_user_ptr(address) {
            return None;
        }
        if let Some(cached) = self.structs.borrow().get(&address) {
            return Some(cached.clone());
        }
        let h = self.header(address)?;
        let info = Arc::new(StructInfo {
            address,
            name: self.name_of_header(&h),
            kind: self.name_of(h.class),
            super_struct: self.memory.read_ptr(at(address, self.layout.super_struct)),
            size: self.memory.read_i32(at(address, self.layout.properties_size)),
            properties: self.read_properties(address),
        });
        self.structs.borrow_mut().insert(address, info.clone());
        Some(info)
    }

    /// [`Self::get_struct`] by short name.
    pub fn get_struct_by_name(&self, name: &str) -> Option<Arc<StructInfo>> {
        self.get_struct(self.find_struct(name))
    }

    /// Finds a property on the class or any of its parents; `None` when absent.
    pub fn find_property(&self, class_name: &str, property_name: &str) -> Option<Arc<PropertyInfo>> {
        if let Some(cached) = self.property_cache.borrow().get(class_name).and_then(|m| m.get(property_name)) {
            return cached.clone();
        }
        let mut found = None;
        let mut s = self.get_struct_by_name(class_name);
        while let Some(st) = s {
            if let Some(p) = st.properties.iter().find(|p| p.name == property_name) {
                found = Some(p.clone());
                break;
            }
            s = self.get_struct(st.super_struct);
        }
        if found.is_some() || self.find_struct(class_name) != 0 {
            self.property_cache
                .borrow_mut()
                .entry(class_name.to_string())
                .or_default()
                .insert(property_name.to_string(), found.clone());
        }
        found
    }

    fn require_property(&self, class_name: &str, property_name: &str) -> Result<Arc<PropertyInfo>> {
        self.find_property(class_name, property_name)
            .ok_or_else(|| anyhow!("{class_name}.{property_name} not found in this game version."))
    }

    /// Offset of Class.Property, searching parent classes. Errs when the class or property does not exist
    /// in this game version.
    pub fn offset(&self, class_name: &str, property_name: &str) -> Result<u64> {
        Ok(self.require_property(class_name, property_name)?.offset as i64 as u64)
    }

    /// Functions declared directly on a class.
    pub fn get_functions(&self, struct_address: u64) -> Vec<FunctionInfo> {
        let mut list = Vec::new();
        let mut f = self.memory.read_ptr(at(struct_address, self.layout.children));
        for _ in 0..4096 {
            if !is_user_ptr(f) {
                break;
            }
            let Some(h) = self.header(f) else { break };
            let native = if self.layout.func_native >= 0 {
                self.memory.read_ptr(at(f, self.layout.func_native))
            } else {
                0
            };
            list.push(FunctionInfo { name: self.name_of_header(&h), address: f, native, params: self.read_properties(f) });
            f = self.memory.read_ptr(at(f, self.layout.field_next));
        }
        list
    }

    /// Enum entries as (name, value); empty when the enum layout was not found.
    pub fn get_enum_names(&self, enum_address: u64) -> Vec<(String, i64)> {
        let mut list = Vec::new();
        let l = &self.layout;
        if l.enum_names < 0 {
            return list;
        }
        let m = &self.memory;
        if l.enum_split_arrays {
            // Newer engines: separate name and value arrays (pointers carry a tag in bit 0), then the count.
            let names_ptr = m.read_ptr(at(enum_address, l.enum_names)) & !1;
            let values_ptr = m.read_ptr(at(enum_address, l.enum_names) + 8) & !1;
            let count = m.read_i32(at(enum_address, l.enum_names) + 0x10);
            if !(1..=4096).contains(&count) {
                return list;
            }
            let count = count as usize;
            let (Some(n), Some(v)) = (m.read_bytes(names_ptr, count * 8), m.read_bytes(values_ptr, count * 8)) else {
                return list;
            };
            for i in 0..count {
                list.push((self.names.get_numbered(le::i32_at(&n, i * 8), le::i32_at(&n, i * 8 + 4)), le::i64_at(&v, i * 8)));
            }
            return list;
        }
        let data = m.read_ptr(at(enum_address, l.enum_names));
        let num = m.read_i32(at(enum_address, l.enum_names) + 8);
        if !(1..=4096).contains(&num) {
            return list;
        }
        let num = num as usize;
        let Some(raw) = m.read_bytes(data, num * 0x10) else { return list };
        for i in 0..num {
            list.push((
                self.names.get_numbered(le::i32_at(&raw, i * 0x10), le::i32_at(&raw, i * 0x10 + 4)),
                le::i64_at(&raw, i * 0x10 + 8),
            ));
        }
        list
    }

    fn read_properties(&self, struct_address: u64) -> Vec<Arc<PropertyInfo>> {
        let mut list = Vec::new();
        let mut p = self.memory.read_ptr(at(struct_address, self.layout.child_properties));
        for _ in 0..8192 {
            if !is_user_ptr(p) {
                break;
            }
            let Some(info) = self.read_property(p, 0) else { break };
            list.push(Arc::new(info));
            p = self.memory.read_ptr(at(p, self.layout.ffield_next));
        }
        list
    }

    fn field_type(&self, field: u64) -> String {
        self.names.get(self.memory.read_i32(self.memory.read_ptr(at(field, self.layout.ffield_class))))
    }

    fn read_property(&self, p: u64, depth: u32) -> Option<PropertyInfo> {
        let l = &self.layout;
        let extra = l.prop_extra.max(0) as usize;
        let raw = self.memory.read_bytes(p, extra + 0x18)?;
        let type_name = self.field_type(p);
        if !type_name.ends_with("Property") {
            return None;
        }
        let fname = l.ffield_name as usize;
        let name = self.names.get_numbered(le::i32_at(&raw, fname), le::i32_at(&raw, fname + 4));
        let mut offset = le::i32_at(&raw, l.prop_offset as usize);
        let element_size = le::i32_at(&raw, l.prop_element_size as usize);
        let array_dim = le::i32_at(&raw, l.prop_array_dim as usize);
        let extra0 = le::u64_at(&raw, extra);
        let extra1 = le::u64_at(&raw, extra + 8);
        let mut detail = None;
        let mut mask = 0u8;

        match type_name.as_str() {
            "BoolProperty" => {
                // FieldSize, ByteOffset, ByteMask, FieldMask
                offset += raw[extra + 1] as i32;
                mask = raw[extra + 2];
            }
            "EnumProperty" => detail = self.name_or_none(extra1),
            "ArrayProperty" | "SetProperty" | "OptionalProperty" => {
                detail = self.inner(extra0, depth).or_else(|| self.inner(extra1, depth));
            }
            "MapProperty" => {
                detail = Some(format!(
                    "{}, {}",
                    self.inner(extra0, depth).unwrap_or_else(|| "?".into()),
                    self.inner(extra1, depth).unwrap_or_else(|| "?".into())
                ));
            }
            t => {
                // Object-like, struct and byte(enum) properties keep one UObject pointer here.
                if t == "StructProperty"
                    || t == "ByteProperty"
                    || t.contains("Object")
                    || t.contains("Class")
                    || t == "InterfaceProperty"
                {
                    detail = self.name_or_none(extra0);
                }
            }
        }
        let flags = le::u64_at(&raw, (l.prop_element_size + 4) as usize);
        Some(PropertyInfo { name, type_name, offset, element_size, array_dim, detail, bool_mask: mask, flags })
    }

    fn name_or_none(&self, obj: u64) -> Option<String> {
        let n = if is_user_ptr(obj) { self.name_of(obj) } else { String::new() };
        (!n.is_empty()).then_some(n)
    }

    fn inner(&self, field: u64, depth: u32) -> Option<String> {
        if depth > 3 || !is_user_ptr(field) {
            return None;
        }
        self.read_property(field, depth + 1).map(|p| p.type_text())
    }

    // ---------------------------------------------------------------- typed access

    /// Reads Class.Property of `obj` as `T` (type-checked, see [`Self::checked_offset`]).
    /// Unreadable memory reads as `T::default()`; a missing property or wrong `T` is an error.
    pub fn read<T: Pod>(&self, obj: u64, class_name: &str, property: &str) -> Result<T> {
        Ok(self.memory.read::<T>(obj.wrapping_add(self.checked_offset::<T>(class_name, property)?)))
    }

    /// Writes Class.Property of `obj`. `Ok(false)` when `obj` is not a user pointer (no lookup is made then)
    /// or the write failed.
    pub fn write<T: Pod>(&self, obj: u64, class_name: &str, property: &str, value: T) -> Result<bool> {
        if !is_user_ptr(obj) {
            return Ok(false);
        }
        Ok(self.memory.write(obj.wrapping_add(self.checked_offset::<T>(class_name, property)?), value))
    }

    /// Offset of Class.Property after checking that `T` has the property's size and numeric kind
    /// (e.g. errs when `f32` is used for an IntProperty).
    pub fn checked_offset<T: Pod>(&self, class_name: &str, property_name: &str) -> Result<u64> {
        let p = self.require_property(class_name, property_name)?;
        let kind = T::kind();
        let ok = p.element_size as i64 == T::SIZE as i64
            && match p.type_name.as_str() {
                "FloatProperty" => kind == PodKind::Float,
                "DoubleProperty" => kind == PodKind::Double,
                "IntProperty" => kind == PodKind::Int32,
                t => (kind != PodKind::Float && kind != PodKind::Double) || t == "StructProperty",
            };
        if !ok {
            bail!(
                "{class_name}.{property_name} is {} ({} bytes), not {}.",
                p.type_text(),
                p.element_size,
                short_type_name::<T>()
            );
        }
        Ok(p.offset as i64 as u64)
    }

    /// Object pointer stored in Class.Property of `obj`; `Ok(0)` when `obj` is not a user pointer
    /// (no lookup is made then).
    pub fn read_object(&self, obj: u64, class_name: &str, property: &str) -> Result<u64> {
        if !is_user_ptr(obj) {
            return Ok(0);
        }
        Ok(self.memory.read_ptr(obj.wrapping_add(self.offset(class_name, property)?)))
    }

    /// Reads a (bitfield-aware) BoolProperty.
    pub fn read_bool(&self, obj: u64, class_name: &str, property: &str) -> Result<bool> {
        let p = self
            .find_property(class_name, property)
            .ok_or_else(|| anyhow!("{class_name}.{property} not found."))?;
        Ok(self.memory.read_u8(at(obj, p.offset)) & p.bool_mask != 0)
    }

    /// Writes a (bitfield-aware) BoolProperty, preserving the other bits of the byte.
    pub fn write_bool(&self, obj: u64, class_name: &str, property: &str, value: bool) -> Result<bool> {
        let p = self
            .find_property(class_name, property)
            .ok_or_else(|| anyhow!("{class_name}.{property} not found."))?;
        let addr = at(obj, p.offset);
        let Some(b) = self.memory.try_read_value::<u8>(addr) else { return Ok(false) };
        let b = if value { b | p.bool_mask } else { b & !p.bool_mask };
        Ok(self.memory.write(addr, b))
    }

    /// Elements of a TArray of object pointers at `array_address` (empty when count is 0 or above `max_count`;
    /// C# default 4096).
    pub fn read_object_array(&self, array_address: u64, max_count: usize) -> Vec<u64> {
        let data = self.memory.read_ptr(array_address);
        let num = self.memory.read_i32(array_address + 8);
        if num <= 0 || num as usize > max_count {
            return Vec::new();
        }
        let num = num as usize;
        match self.memory.read_bytes(data, num * 8) {
            Some(raw) => (0..num).map(|i| le::u64_at(&raw, i * 8)).collect(),
            None => Vec::new(),
        }
    }

    // ---------------------------------------------------------------- local player chain

    /// The UGameEngine instance (stable for the life of the process), or 0.
    pub fn game_engine(&self) -> u64 {
        if self.game_engine.get() == 0 {
            self.game_engine.set(self.find_instances("GameEngine").first().copied().unwrap_or(0));
        }
        self.game_engine.get()
    }

    pub fn game_instance(&self) -> Result<u64> {
        self.read_object(self.game_engine(), "GameEngine", "GameInstance")
    }

    /// GameEngine.GameViewport.World (0 when absent).
    pub fn world(&self) -> Result<u64> {
        let viewport = self.read_object(self.game_engine(), "Engine", "GameViewport")?;
        self.read_object(viewport, "GameViewportClient", "World")
    }

    pub fn local_player(&self) -> Result<u64> {
        let gi = self.game_instance()?;
        if gi == 0 {
            return Ok(0);
        }
        let players = gi.wrapping_add(self.offset("GameInstance", "LocalPlayers")?);
        Ok(self.read_object_array(players, 8).first().copied().unwrap_or(0))
    }

    pub fn player_controller(&self) -> Result<u64> {
        self.read_object(self.local_player()?, "Player", "PlayerController")
    }

    /// The pawn the local player currently controls (0 in menus and loading screens).
    pub fn local_pawn(&self) -> Result<u64> {
        self.read_object(self.player_controller()?, "Controller", "Pawn")
    }

    // ---------------------------------------------------------------- calibration

    fn calibrate(&mut self) -> Result<()> {
        let m = self.memory.clone();
        let vector = self.find_object("ScriptStruct", "Vector");
        let actor = self.find_object("Class", "Actor");
        let obj = self.find_object("Class", "Object");
        let transform = self.find_object("ScriptStruct", "Transform");
        if vector == 0 || actor == 0 || obj == 0 || transform == 0 {
            bail!("Core Unreal types (Object/Actor/Vector/Transform) not found in the object table.");
        }

        self.layout.super_struct = self.scan_ptr(actor, 0x28, 0x80, |v| v == obj, "UStruct.SuperStruct")?;

        // ChildProperties: the pointer in Vector that leads to a field named "X"; this also yields FField.Name.
        let (child_properties, field_name) = self.find_first_field(vector, "X")?;
        self.layout.child_properties = child_properties;
        self.layout.ffield_name = field_name;
        let x = m.read_ptr(at(vector, child_properties));
        self.layout.ffield_next = self.scan_ptr(x, 0x10, 0x30, |v| self.field_name(v) == "Y", "FField.Next")?;
        let y = m.read_ptr(at(x, self.layout.ffield_next));
        let z = m.read_ptr(at(y, self.layout.ffield_next));
        let xt = self.field_type(x);
        if !xt.ends_with("Property") {
            bail!("FField.Class layout unexpected (Vector.X type reads as '{xt}').");
        }

        // Offset_Internal: X/Y/Z sit at 0, E, 2E where E is the element size (8 for double, 4 for float).
        let mut elem = 0;
        self.layout.prop_offset = -1;
        let mut off = 0x28;
        while off < 0x70 && self.layout.prop_offset < 0 {
            let ox = m.read_i32(at(x, off));
            let oy = m.read_i32(at(y, off));
            let oz = m.read_i32(at(z, off));
            if ox == 0 && (oy == 4 || oy == 8) && oz == oy * 2 {
                self.layout.prop_offset = off;
                elem = oy;
            }
            off += 4;
        }
        if self.layout.prop_offset < 0 {
            bail!("FProperty.Offset_Internal not found.");
        }

        // ArrayDim (1) immediately followed by ElementSize.
        self.layout.prop_element_size = -1;
        let mut off = 0x28;
        while off < self.layout.prop_offset {
            if m.read_i32(at(x, off)) == 1
                && m.read_i32(at(x, off + 4)) == elem
                && m.read_i32(at(z, off)) == 1
                && m.read_i32(at(z, off + 4)) == elem
            {
                self.layout.prop_array_dim = off;
                self.layout.prop_element_size = off + 4;
                break;
            }
            off += 4;
        }
        if self.layout.prop_element_size < 0 {
            bail!("FProperty.ElementSize not found.");
        }

        self.layout.properties_size = -1;
        let mut off = child_properties + 8;
        while off < child_properties + 0x30 {
            if m.read_i32(at(vector, off)) == elem * 3 {
                self.layout.properties_size = off;
                break;
            }
            off += 4;
        }
        if self.layout.properties_size < 0 {
            bail!("UStruct.PropertiesSize not found.");
        }

        // Where typed properties keep their type argument: Transform.Translation points at the Vector struct.
        self.layout.prop_extra = -1;
        let mut f = m.read_ptr(at(transform, child_properties));
        let mut i = 0;
        while i < 8 && is_user_ptr(f) && self.layout.prop_extra < 0 {
            if self.field_name(f) == "Translation" {
                let mut off = self.layout.prop_offset + 4;
                while off < 0xB0 {
                    if m.read_ptr(at(f, off)) == vector {
                        self.layout.prop_extra = off;
                        break;
                    }
                    off += 4;
                }
            }
            i += 1;
            f = m.read_ptr(at(f, self.layout.ffield_next));
        }
        if self.layout.prop_extra < 0 {
            bail!("FStructProperty.Struct not found.");
        }

        self.layout.children = self.scan_ptr(
            actor,
            0x30,
            0xA0,
            |v| is_user_ptr(v) && self.class_name_of(v) == "Function",
            "UStruct.Children",
        )?;

        // Optional pieces: failures leave -1 and only reduce what the dump shows.
        let functions: Vec<u64> = self.get_functions(actor).iter().take(64).map(|f| f.address).collect();
        let mut best = 0usize;
        let mut off = self.layout.properties_size + 8;
        while off < 0x140 {
            let hits = functions.iter().filter(|&&f| self.image.is_code(m.read_ptr(at(f, off)))).count();
            if hits > 0 && hits >= best {
                best = hits;
                self.layout.func_native = off;
            }
            off += 8;
        }
        if best < functions.len() / 2 {
            self.layout.func_native = -1;
        }

        let mut off = 0x80;
        while off < 0x280 {
            if self.name_of(m.read_ptr(at(actor, off))) == "Default__Actor" {
                self.layout.class_default_object = off;
                break;
            }
            off += 8;
        }

        let net_role = self.find_object("Enum", "ENetRole");
        let mut off = 0x30;
        while net_role != 0 && off < 0x90 {
            let num = m.read_i32(at(net_role, off) + 8);
            if (3..=16).contains(&num) && self.names.get(m.read_i32(m.read_ptr(at(net_role, off)))).contains("ROLE_") {
                self.layout.enum_names = off;
                break;
            }
            off += 8;
        }
        let mut off = 0x30;
        while net_role != 0 && self.layout.enum_names < 0 && off < 0x90 {
            let num = m.read_i32(at(net_role, off) + 0x10);
            if (3..=16).contains(&num)
                && self.names.get(m.read_i32(m.read_ptr(at(net_role, off)) & !1)).contains("ROLE_")
            {
                self.layout.enum_names = off;
                self.layout.enum_split_arrays = true;
                break;
            }
            off += 8;
        }
        Ok(())
    }

    fn field_name(&self, field: u64) -> String {
        if is_user_ptr(field) {
            self.names.get(self.memory.read_i32(at(field, self.layout.ffield_name)))
        } else {
            String::new()
        }
    }

    fn scan_ptr(&self, base: u64, from: i32, to: i32, accept: impl Fn(u64) -> bool, what: &str) -> Result<i32> {
        let mut off = from;
        while off < to {
            if accept(self.memory.read_ptr(at(base, off))) {
                return Ok(off);
            }
            off += 8;
        }
        bail!("{what} not found.")
    }

    fn find_first_field(&self, struct_address: u64, expected_name: &str) -> Result<(i32, i32)> {
        let mut off = 0x30;
        while off < 0xA0 {
            let p = self.memory.read_ptr(at(struct_address, off));
            if is_user_ptr(p) && !self.image.contains(p) {
                for name_off in [0x20, 0x28, 0x18, 0x30] {
                    if self.names.get(self.memory.read_i32(at(p, name_off))) == expected_name {
                        return Ok((off, name_off));
                    }
                }
            }
            off += 8;
        }
        bail!("UStruct.ChildProperties not found.")
    }
}

#[allow(dead_code)]
fn assert_send() {
    fn is_send<T: Send>() {}
    is_send::<UnrealEngine>();
}
