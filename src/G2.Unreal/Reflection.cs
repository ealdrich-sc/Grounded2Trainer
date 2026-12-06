namespace G2.Unreal;

/// <summary>Field offsets inside Unreal's reflection structures, measured from the running game by <see cref="UnrealEngine"/>.</summary>
public sealed class UnrealLayout
{
    // UStruct
    public int SuperStruct, Children, ChildProperties, PropertiesSize;
    public int FieldNext = 0x28;               // UField::Next
    // FField
    public int FFieldClass = 0x08, FFieldNext, FFieldName;
    // FProperty
    public int PropArrayDim, PropElementSize, PropOffset, PropExtra;
    // Optional (-1 when not found)
    public int FuncNative = -1, EnumNames = -1, ClassDefaultObject = -1;
    /// <summary>UEnum keeps names and values in two arrays (newer engines) instead of one array of pairs.</summary>
    public bool EnumSplitArrays;

    public override string ToString() =>
        $"UStruct: Super=0x{SuperStruct:X} Children=0x{Children:X} ChildProperties=0x{ChildProperties:X} Size=0x{PropertiesSize:X} | " +
        $"FField: Next=0x{FFieldNext:X} Name=0x{FFieldName:X} | FProperty: Dim=0x{PropArrayDim:X} ElemSize=0x{PropElementSize:X} Offset=0x{PropOffset:X} Extra=0x{PropExtra:X} | " +
        $"UFunction.Func=0x{FuncNative:X} UEnum.Names=0x{EnumNames:X} UClass.CDO=0x{ClassDefaultObject:X}";
}

/// <param name="Offset">Byte offset inside the owning object (for bools: the byte holding the bit).</param>
/// <param name="Detail">Type argument: class/struct/enum name, or inner property type for containers.</param>
/// <param name="BoolMask">For BoolProperty, the bit mask within the byte at Offset (0xFF for a native bool).</param>
public sealed record PropertyInfo(string Name, string Type, int Offset, int ElementSize, int ArrayDim, string? Detail, byte BoolMask)
{
    /// <summary>EPropertyFlags (the field directly after ElementSize).</summary>
    public ulong Flags { get; init; }

    /// <summary>CPF_SaveGame: the property is written to save files.</summary>
    public bool IsSaveGame => (Flags & 0x0100_0000) != 0;

    public string TypeText => Detail == null ? Type : $"{Type}<{Detail}>";
}

public sealed record FunctionInfo(string Name, ulong Address, ulong Native, IReadOnlyList<PropertyInfo> Params);

public sealed record StructInfo(ulong Address, string Name, string Kind, ulong Super, int Size, IReadOnlyList<PropertyInfo> Properties);
