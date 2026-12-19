//! Reflection layout and the records read from it.

use std::fmt;
use std::sync::Arc;

/// Field offsets inside Unreal's reflection structures, measured from the running game by `UnrealEngine`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnrealLayout {
    // UStruct
    pub super_struct: i32,
    pub children: i32,
    pub child_properties: i32,
    pub properties_size: i32,
    /// UField::Next
    pub field_next: i32,
    // FField
    pub ffield_class: i32,
    pub ffield_next: i32,
    pub ffield_name: i32,
    // FProperty
    pub prop_array_dim: i32,
    pub prop_element_size: i32,
    pub prop_offset: i32,
    pub prop_extra: i32,
    // Optional (-1 when not found)
    pub func_native: i32,
    pub enum_names: i32,
    pub class_default_object: i32,
    /// UEnum keeps names and values in two arrays (newer engines) instead of one array of pairs.
    pub enum_split_arrays: bool,
}

impl Default for UnrealLayout {
    fn default() -> Self {
        UnrealLayout {
            super_struct: 0,
            children: 0,
            child_properties: 0,
            properties_size: 0,
            field_next: 0x28,
            ffield_class: 0x08,
            ffield_next: 0,
            ffield_name: 0,
            prop_array_dim: 0,
            prop_element_size: 0,
            prop_offset: 0,
            prop_extra: 0,
            func_native: -1,
            enum_names: -1,
            class_default_object: -1,
            enum_split_arrays: false,
        }
    }
}

/// Hex like C#'s `{x:X}`: negative values print as two's complement.
fn hx(v: i32) -> String {
    format!("{:X}", v as u32)
}

impl fmt::Display for UnrealLayout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "UStruct: Super=0x{} Children=0x{} ChildProperties=0x{} Size=0x{} | \
             FField: Next=0x{} Name=0x{} | FProperty: Dim=0x{} ElemSize=0x{} Offset=0x{} Extra=0x{} | \
             UFunction.Func=0x{} UEnum.Names=0x{} UClass.CDO=0x{}",
            hx(self.super_struct),
            hx(self.children),
            hx(self.child_properties),
            hx(self.properties_size),
            hx(self.ffield_next),
            hx(self.ffield_name),
            hx(self.prop_array_dim),
            hx(self.prop_element_size),
            hx(self.prop_offset),
            hx(self.prop_extra),
            hx(self.func_native),
            hx(self.enum_names),
            hx(self.class_default_object)
        )
    }
}

/// One reflected property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyInfo {
    pub name: String,
    /// Property class name, e.g. "FloatProperty".
    pub type_name: String,
    /// Byte offset inside the owning object (for bools: the byte holding the bit).
    pub offset: i32,
    pub element_size: i32,
    pub array_dim: i32,
    /// Type argument: class/struct/enum name, or inner property type for containers.
    pub detail: Option<String>,
    /// For BoolProperty, the bit mask within the byte at `offset` (0xFF for a native bool).
    pub bool_mask: u8,
    /// EPropertyFlags (the field directly after ElementSize).
    pub flags: u64,
}

impl PropertyInfo {
    /// CPF_SaveGame: the property is written to save files.
    pub fn is_save_game(&self) -> bool {
        self.flags & 0x0100_0000 != 0
    }

    /// "Type" or "Type<Detail>".
    pub fn type_text(&self) -> String {
        match &self.detail {
            None => self.type_name.clone(),
            Some(d) => format!("{}<{}>", self.type_name, d),
        }
    }
}

/// One UFunction with its parameters.
#[derive(Debug, Clone)]
pub struct FunctionInfo {
    pub name: String,
    pub address: u64,
    /// Native code pointer (0 when unknown).
    pub native: u64,
    pub params: Vec<Arc<PropertyInfo>>,
}

/// A class or struct with its own (not inherited) properties.
#[derive(Debug, Clone)]
pub struct StructInfo {
    pub address: u64,
    pub name: String,
    /// Class of the struct object, e.g. "Class", "ScriptStruct", "BlueprintGeneratedClass".
    pub kind: String,
    pub super_struct: u64,
    pub size: i32,
    pub properties: Vec<Arc<PropertyInfo>>,
}
