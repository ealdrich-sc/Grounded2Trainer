using G2.Memory;
using static G2.Memory.Mem;

namespace G2.Unreal;

/// <summary>
/// External view of the game's Unreal reflection data. Everything is resolved by name at attach time,
/// so cheats written as "Class.Property" keep working across game updates.
/// </summary>
public sealed class UnrealEngine
{
    public IMemory Memory { get; }
    public ModuleImage Image { get; }
    public NamePool Names { get; }
    public ObjectArray Objects { get; }
    public UnrealLayout Layout { get; } = new();

    private List<ObjectHeader> _snapshot = new();
    private Dictionary<ulong, ObjectHeader> _byAddress = new();
    private readonly Dictionary<ulong, StructInfo> _structs = new();
    private readonly Dictionary<string, ulong> _structByName = new();
    private readonly Dictionary<(string, string), PropertyInfo?> _propertyCache = new();
    private ulong _gameEngine;

    private UnrealEngine(IMemory memory, ModuleImage image, NamePool names, ObjectArray objects)
    {
        Memory = memory;
        Image = image;
        Names = names;
        Objects = objects;
    }

    /// <exception cref="InvalidOperationException">A required structure was not found; the message says which.</exception>
    public static UnrealEngine Attach(IMemory memory, ModuleImage image)
    {
        var names = NamePool.Find(memory, image) ?? throw new InvalidOperationException("FNamePool not found in the game module.");
        var objects = ObjectArray.Find(memory, image) ?? throw new InvalidOperationException("GUObjectArray not found in the game module.");
        var engine = new UnrealEngine(memory, image, names, objects);
        engine.Refresh();
        engine.Calibrate();
        return engine;
    }

    // ---------------------------------------------------------------- objects

    /// <summary>Re-reads the object table. Call after a level load, or when a lookup of a newly spawned object fails.</summary>
    public void Refresh()
    {
        _snapshot = Objects.Snapshot();
        _byAddress = new Dictionary<ulong, ObjectHeader>(_snapshot.Count);
        foreach (var h in _snapshot) _byAddress[h.Address] = h;
    }

    public IReadOnlyList<ObjectHeader> Snapshot => _snapshot;

    private ObjectHeader? Header(ulong address)
        => _byAddress.TryGetValue(address, out var h) ? h : Objects.ReadHeader(address);

    public string NameOf(in ObjectHeader h) => Names.Get(h.NameIndex, h.NameNumber);

    /// <summary>Object name read live from the process ("" if unreadable).</summary>
    public string NameOf(ulong obj) => Header(obj) is { } h ? NameOf(h) : "";

    /// <summary>Name of the object's class, read live.</summary>
    public string ClassNameOf(ulong obj) => Objects.ReadHeader(obj) is { } h ? NameOf(h.Class) : "";

    /// <summary>Outer chain joined with dots, e.g. "/Script/Engine.Actor".</summary>
    public string PathOf(ulong obj)
    {
        var parts = new List<string>();
        for (int depth = 0; depth < 32 && Header(obj) is { } h; depth++, obj = h.Outer)
        {
            parts.Add(NameOf(h));
            if (h.Outer == 0) break;
        }
        parts.Reverse();
        return string.Join('.', parts);
    }

    /// <summary>True when the object's class is, or derives from, the named class.</summary>
    public bool IsA(ulong obj, string className)
        => Objects.ReadHeader(obj) is { } h && ClassDerivesFrom(h.Class, className); // live read: a cached header would vouch for a destroyed object

    public bool ClassDerivesFrom(ulong classAddress, string className)
    {
        for (int depth = 0; depth < 64 && IsUserPtr(classAddress); depth++)
        {
            if (NameOf(classAddress) == className) return true;
            classAddress = Memory.ReadPtr(classAddress + (ulong)Layout.SuperStruct);
        }
        return false;
    }

    /// <summary>Live instances (from the last <see cref="Refresh"/>) of the class or its subclasses, without class default objects.</summary>
    public List<ulong> FindInstances(string className)
    {
        var verdict = new Dictionary<ulong, bool>();
        var result = new List<ulong>();
        foreach (var h in _snapshot)
        {
            if (!verdict.TryGetValue(h.Class, out bool match))
                verdict[h.Class] = match = ClassDerivesFrom(h.Class, className);
            if (match && !IsTemplate(h)) result.Add(h.Address);
        }
        return result;
    }

    /// <summary>True for class default objects and the component templates they own.</summary>
    private bool IsTemplate(ObjectHeader h)
    {
        for (int depth = 0; depth < 8; depth++)
        {
            if (NameOf(h).StartsWith("Default__", StringComparison.Ordinal)) return true;
            if (h.Outer == 0 || !_byAddress.TryGetValue(h.Outer, out h)) return false;
        }
        return false;
    }

    private ulong FindObject(string className, string name)
    {
        foreach (var h in _snapshot)
            if (NameOf(h) == name && NameOf(h.Class) == className) return h.Address;
        return 0;
    }

    // ---------------------------------------------------------------- reflection

    private static bool IsStructKind(string kind) => kind.EndsWith("Class", StringComparison.Ordinal) || kind.EndsWith("Struct", StringComparison.Ordinal);

    /// <summary>Address of the class or struct with this short name (e.g. "Actor", "Vector"), or 0.</summary>
    public ulong FindStruct(string name)
    {
        if (_structByName.Count == 0)
            foreach (var h in _snapshot)
                if (IsStructKind(NameOf(h.Class))) _structByName.TryAdd(NameOf(h), h.Address);
        if (_structByName.TryGetValue(name, out var address)) return address;
        return 0;
    }

    public StructInfo? GetStruct(ulong address)
    {
        if (!IsUserPtr(address)) return null;
        if (_structs.TryGetValue(address, out var cached)) return cached;
        if (Header(address) is not { } h) return null;
        var info = new StructInfo(address, NameOf(h), NameOf(h.Class),
            Memory.ReadPtr(address + (ulong)Layout.SuperStruct),
            Memory.Read<int>(address + (ulong)Layout.PropertiesSize),
            ReadProperties(address));
        _structs[address] = info;
        return info;
    }

    public StructInfo? GetStruct(string name) => GetStruct(FindStruct(name));

    /// <summary>Finds a property on the class or any of its parents; null when absent.</summary>
    public PropertyInfo? FindProperty(string className, string propertyName)
    {
        var key = (className, propertyName);
        if (_propertyCache.TryGetValue(key, out var cached)) return cached;
        PropertyInfo? found = null;
        for (var s = GetStruct(className); s != null && found == null; s = GetStruct(s.Super))
            found = s.Properties.FirstOrDefault(p => p.Name == propertyName);
        if (found != null || FindStruct(className) != 0) _propertyCache[key] = found;
        return found;
    }

    /// <summary>Offset of Class.Property, searching parent classes.</summary>
    /// <exception cref="KeyNotFoundException">The class or property does not exist in this game version.</exception>
    public int Offset(string className, string propertyName)
        => FindProperty(className, propertyName)?.Offset
           ?? throw new KeyNotFoundException($"{className}.{propertyName} not found in this game version.");

    public List<FunctionInfo> GetFunctions(ulong structAddress)
    {
        var list = new List<FunctionInfo>();
        ulong f = Memory.ReadPtr(structAddress + (ulong)Layout.Children);
        for (int i = 0; i < 4096 && IsUserPtr(f); i++, f = Memory.ReadPtr(f + (ulong)Layout.FieldNext))
        {
            if (Header(f) is not { } h) break;
            ulong native = Layout.FuncNative >= 0 ? Memory.ReadPtr(f + (ulong)Layout.FuncNative) : 0;
            list.Add(new FunctionInfo(NameOf(h), f, native, ReadProperties(f)));
        }
        return list;
    }

    /// <summary>Enum entries as (name, value); empty when the enum layout was not found.</summary>
    public List<(string Name, long Value)> GetEnumNames(ulong enumAddress)
    {
        var list = new List<(string, long)>();
        if (Layout.EnumNames < 0) return list;
        if (Layout.EnumSplitArrays)
        {
            // Newer engines: separate name and value arrays (pointers carry a tag in bit 0), then the count.
            ulong namesPtr = Memory.ReadPtr(enumAddress + (ulong)Layout.EnumNames) & ~1UL;
            ulong valuesPtr = Memory.ReadPtr(enumAddress + (ulong)Layout.EnumNames + 8) & ~1UL;
            int count = Memory.Read<int>(enumAddress + (ulong)Layout.EnumNames + 0x10);
            if (count is <= 0 or > 4096 || Memory.ReadBytes(namesPtr, count * 8) is not { } n || Memory.ReadBytes(valuesPtr, count * 8) is not { } v) return list;
            for (int i = 0; i < count; i++)
                list.Add((Names.Get(BitConverter.ToInt32(n, i * 8), BitConverter.ToInt32(n, i * 8 + 4)), BitConverter.ToInt64(v, i * 8)));
            return list;
        }
        ulong data = Memory.ReadPtr(enumAddress + (ulong)Layout.EnumNames);
        int num = Memory.Read<int>(enumAddress + (ulong)Layout.EnumNames + 8);
        if (num is <= 0 or > 4096 || Memory.ReadBytes(data, num * 0x10) is not { } raw) return list;
        for (int i = 0; i < num; i++)
            list.Add((Names.Get(BitConverter.ToInt32(raw, i * 0x10), BitConverter.ToInt32(raw, i * 0x10 + 4)), BitConverter.ToInt64(raw, i * 0x10 + 8)));
        return list;
    }

    private List<PropertyInfo> ReadProperties(ulong structAddress)
    {
        var list = new List<PropertyInfo>();
        ulong p = Memory.ReadPtr(structAddress + (ulong)Layout.ChildProperties);
        for (int i = 0; i < 8192 && IsUserPtr(p); i++, p = Memory.ReadPtr(p + (ulong)Layout.FFieldNext))
        {
            if (ReadProperty(p, depth: 0) is not { } info) break;
            list.Add(info);
        }
        return list;
    }

    private string FieldType(ulong field) => Names.Get(Memory.Read<int>(Memory.ReadPtr(field + (ulong)Layout.FFieldClass)));

    private PropertyInfo? ReadProperty(ulong p, int depth)
    {
        var raw = Memory.ReadBytes(p, Layout.PropExtra + 0x18);
        if (raw == null) return null;
        string type = FieldType(p);
        if (!type.EndsWith("Property", StringComparison.Ordinal)) return null;
        string name = Names.Get(BitConverter.ToInt32(raw, Layout.FFieldName), BitConverter.ToInt32(raw, Layout.FFieldName + 4));
        int offset = BitConverter.ToInt32(raw, Layout.PropOffset);
        int elementSize = BitConverter.ToInt32(raw, Layout.PropElementSize);
        int arrayDim = BitConverter.ToInt32(raw, Layout.PropArrayDim);
        ulong extra0 = BitConverter.ToUInt64(raw, Layout.PropExtra), extra1 = BitConverter.ToUInt64(raw, Layout.PropExtra + 8);
        string? detail = null;
        byte mask = 0;

        switch (type)
        {
            case "BoolProperty":
                // FieldSize, ByteOffset, ByteMask, FieldMask
                offset += raw[Layout.PropExtra + 1];
                mask = raw[Layout.PropExtra + 2];
                break;
            case "EnumProperty":
                detail = NameOrNull(extra1);
                break;
            case "ArrayProperty" or "SetProperty" or "OptionalProperty":
                detail = Inner(extra0, depth) ?? Inner(extra1, depth);
                break;
            case "MapProperty":
                detail = $"{Inner(extra0, depth) ?? "?"}, {Inner(extra1, depth) ?? "?"}";
                break;
            default:
                // Object-like, struct and byte(enum) properties keep one UObject pointer here.
                if (type is "StructProperty" or "ByteProperty" || type.Contains("Object") || type.Contains("Class") || type == "InterfaceProperty")
                    detail = NameOrNull(extra0);
                break;
        }
        return new PropertyInfo(name, type, offset, elementSize, arrayDim, detail, mask) { Flags = BitConverter.ToUInt64(raw, Layout.PropElementSize + 4) };
    }

    private string? NameOrNull(ulong obj)
    {
        string n = IsUserPtr(obj) ? NameOf(obj) : "";
        return n.Length > 0 ? n : null;
    }

    private string? Inner(ulong field, int depth)
    {
        if (depth > 3 || !IsUserPtr(field)) return null;
        return ReadProperty(field, depth + 1)?.TypeText;
    }

    // ---------------------------------------------------------------- typed access

    public T Read<T>(ulong obj, string className, string property) where T : unmanaged
        => Memory.Read<T>(obj + (ulong)CheckedOffset<T>(className, property));

    public bool Write<T>(ulong obj, string className, string property, T value) where T : unmanaged
        => IsUserPtr(obj) && Memory.Write(obj + (ulong)CheckedOffset<T>(className, property), value);

    /// <summary>Offset of Class.Property after checking that T has the property's size and numeric kind.</summary>
    /// <exception cref="InvalidOperationException">T does not match the property (e.g. float used for an int).</exception>
    public int CheckedOffset<T>(string className, string propertyName) where T : unmanaged
    {
        var p = FindProperty(className, propertyName) ?? throw new KeyNotFoundException($"{className}.{propertyName} not found in this game version.");
        bool ok = p.ElementSize == System.Runtime.CompilerServices.Unsafe.SizeOf<T>() && p.Type switch
        {
            "FloatProperty" => typeof(T) == typeof(float),
            "DoubleProperty" => typeof(T) == typeof(double),
            "IntProperty" => typeof(T) == typeof(int) || typeof(T) == typeof(uint),
            _ => typeof(T) != typeof(float) && typeof(T) != typeof(double) || p.Type == "StructProperty",
        };
        if (!ok) throw new InvalidOperationException($"{className}.{propertyName} is {p.TypeText} ({p.ElementSize} bytes), not {typeof(T).Name}.");
        return p.Offset;
    }

    public ulong ReadObject(ulong obj, string className, string property)
        => IsUserPtr(obj) ? Memory.ReadPtr(obj + (ulong)Offset(className, property)) : 0;

    public bool ReadBool(ulong obj, string className, string property)
    {
        var p = FindProperty(className, property) ?? throw new KeyNotFoundException($"{className}.{property} not found.");
        return (Memory.Read<byte>(obj + (ulong)p.Offset) & p.BoolMask) != 0;
    }

    public bool WriteBool(ulong obj, string className, string property, bool value)
    {
        var p = FindProperty(className, property) ?? throw new KeyNotFoundException($"{className}.{property} not found.");
        if (!Memory.TryRead<byte>(obj + (ulong)p.Offset, out byte b)) return false;
        b = value ? (byte)(b | p.BoolMask) : (byte)(b & ~p.BoolMask);
        return Memory.Write(obj + (ulong)p.Offset, b);
    }

    /// <summary>Elements of a TArray of object pointers.</summary>
    public List<ulong> ReadObjectArray(ulong arrayAddress, int maxCount = 4096)
    {
        var list = new List<ulong>();
        ulong data = Memory.ReadPtr(arrayAddress);
        int num = Memory.Read<int>(arrayAddress + 8);
        if (num <= 0 || num > maxCount || Memory.ReadBytes(data, num * 8) is not { } raw) return list;
        for (int i = 0; i < num; i++) list.Add(BitConverter.ToUInt64(raw, i * 8));
        return list;
    }

    /// <summary>Elements of a TArray of unmanaged values; see <see cref="ReadArray{T}(IMemory, ulong, int)"/>.</summary>
    public T[]? ReadArray<T>(ulong arrayAddress, int maxCount) where T : unmanaged => ReadArray<T>(Memory, arrayAddress, maxCount);

    /// <summary>
    /// Elements of the TArray whose header (data pointer, int Num, int Max) is at <paramref name="arrayAddress"/>.
    /// Empty array for Num == 0; null when the header is unreadable or not sane (Num &lt; 0, Num &gt; Max,
    /// Num &gt; <paramref name="maxCount"/>, bad data pointer) or the elements cannot be read.
    /// </summary>
    public static T[]? ReadArray<T>(IMemory memory, ulong arrayAddress, int maxCount) where T : unmanaged
    {
        Span<byte> header = stackalloc byte[0x10];
        if (!IsUserPtr(arrayAddress) || !memory.TryRead(arrayAddress, header)) return null;
        ulong data = BitConverter.ToUInt64(header);
        int num = BitConverter.ToInt32(header.Slice(8)), max = BitConverter.ToInt32(header.Slice(12));
        if (num < 0 || num > max || num > maxCount) return null;
        if (num == 0) return [];
        if (!IsUserPtr(data) || (long)num * System.Runtime.CompilerServices.Unsafe.SizeOf<T>() > int.MaxValue) return null;
        var result = new T[num];
        return memory.TryRead(data, System.Runtime.InteropServices.MemoryMarshal.AsBytes(result.AsSpan())) ? result : null;
    }

    /// <summary>
    /// The live object a TWeakObjectPtr {int ObjectIndex, int SerialNumber} at <paramref name="weakPointerAddress"/> refers to, or 0.
    /// A null weak pointer has SerialNumber 0. The object table slot is checked through the object's own index
    /// (<see cref="ObjectArray.Resolve"/>); the item's serial number is not compared because its place in this
    /// build's FUObjectItem has not been confirmed, so a slot reused by a newer object is not detected here.
    /// </summary>
    public ulong ResolveWeak(ulong weakPointerAddress)
    {
        if (!IsUserPtr(weakPointerAddress) || !Memory.TryRead<long>(weakPointerAddress, out long raw)) return 0;
        int index = (int)raw, serial = (int)(raw >> 32);
        return serial == 0 ? 0 : Objects.Resolve(index);
    }

    // ---------------------------------------------------------------- local player chain

    /// <summary>The UGameEngine instance (stable for the life of the process), or 0.</summary>
    public ulong GameEngine
    {
        get
        {
            if (_gameEngine == 0) _gameEngine = FindInstances("GameEngine").FirstOrDefault();
            return _gameEngine;
        }
    }

    public ulong GameInstance => ReadObject(GameEngine, "GameEngine", "GameInstance");

    public ulong World
    {
        get
        {
            ulong viewport = ReadObject(GameEngine, "Engine", "GameViewport");
            return ReadObject(viewport, "GameViewportClient", "World");
        }
    }

    public ulong LocalPlayer
    {
        get
        {
            ulong gi = GameInstance;
            return gi == 0 ? 0 : ReadObjectArray(gi + (ulong)Offset("GameInstance", "LocalPlayers"), 8).FirstOrDefault();
        }
    }

    public ulong PlayerController => ReadObject(LocalPlayer, "Player", "PlayerController");

    /// <summary>The pawn the local player currently controls (0 in menus and loading screens).</summary>
    public ulong LocalPawn => ReadObject(PlayerController, "Controller", "Pawn");

    // ---------------------------------------------------------------- calibration

    private void Calibrate()
    {
        var m = Memory;
        ulong vector = FindObject("ScriptStruct", "Vector"), actor = FindObject("Class", "Actor"), obj = FindObject("Class", "Object");
        ulong transform = FindObject("ScriptStruct", "Transform");
        if (vector == 0 || actor == 0 || obj == 0 || transform == 0)
            throw new InvalidOperationException("Core Unreal types (Object/Actor/Vector/Transform) not found in the object table.");

        Layout.SuperStruct = ScanPtr(actor, 0x28, 0x80, v => v == obj, "UStruct.SuperStruct");

        // ChildProperties: the pointer in Vector that leads to a field named "X"; this also yields FField.Name.
        (Layout.ChildProperties, Layout.FFieldName) = FindFirstField(vector, "X");
        ulong x = m.ReadPtr(vector + (ulong)Layout.ChildProperties);
        Layout.FFieldNext = ScanPtr(x, 0x10, 0x30, v => FieldName(v) == "Y", "FField.Next");
        ulong y = m.ReadPtr(x + (ulong)Layout.FFieldNext), z = m.ReadPtr(y + (ulong)Layout.FFieldNext);
        if (!FieldType(x).EndsWith("Property", StringComparison.Ordinal))
            throw new InvalidOperationException($"FField.Class layout unexpected (Vector.X type reads as '{FieldType(x)}').");

        int elem = 0;
        // Offset_Internal: X/Y/Z sit at 0, E, 2E where E is the element size (8 for double, 4 for float).
        Layout.PropOffset = -1;
        for (int off = 0x28; off < 0x70 && Layout.PropOffset < 0; off += 4)
        {
            int ox = m.Read<int>(x + (ulong)off), oy = m.Read<int>(y + (ulong)off), oz = m.Read<int>(z + (ulong)off);
            if (ox == 0 && oy is 4 or 8 && oz == oy * 2) { Layout.PropOffset = off; elem = oy; }
        }
        if (Layout.PropOffset < 0) throw new InvalidOperationException("FProperty.Offset_Internal not found.");

        // ArrayDim (1) immediately followed by ElementSize.
        Layout.PropElementSize = -1;
        for (int off = 0x28; off < Layout.PropOffset; off += 4)
            if (m.Read<int>(x + (ulong)off) == 1 && m.Read<int>(x + (ulong)off + 4) == elem &&
                m.Read<int>(z + (ulong)off) == 1 && m.Read<int>(z + (ulong)off + 4) == elem)
            { Layout.PropArrayDim = off; Layout.PropElementSize = off + 4; break; }
        if (Layout.PropElementSize < 0) throw new InvalidOperationException("FProperty.ElementSize not found.");

        Layout.PropertiesSize = -1;
        for (int off = Layout.ChildProperties + 8; off < Layout.ChildProperties + 0x30; off += 4)
            if (m.Read<int>(vector + (ulong)off) == elem * 3) { Layout.PropertiesSize = off; break; }
        if (Layout.PropertiesSize < 0) throw new InvalidOperationException("UStruct.PropertiesSize not found.");

        // Where typed properties keep their type argument: Transform.Translation points at the Vector struct.
        Layout.PropExtra = -1;
        ulong f = m.ReadPtr(transform + (ulong)Layout.ChildProperties);
        for (int i = 0; i < 8 && IsUserPtr(f) && Layout.PropExtra < 0; i++, f = m.ReadPtr(f + (ulong)Layout.FFieldNext))
        {
            if (FieldName(f) != "Translation") continue;
            for (int off = Layout.PropOffset + 4; off < 0xB0; off += 4)
                if (m.ReadPtr(f + (ulong)off) == vector) { Layout.PropExtra = off; break; }
        }
        if (Layout.PropExtra < 0) throw new InvalidOperationException("FStructProperty.Struct not found.");

        Layout.Children = ScanPtr(actor, 0x30, 0xA0, v => IsUserPtr(v) && ClassNameOf(v) == "Function", "UStruct.Children");

        // Optional pieces: failures leave -1 and only reduce what the dump shows.
        var functions = GetFunctions(actor).Take(64).Select(fn => fn.Address).ToList();
        int best = 0;
        for (int off = Layout.PropertiesSize + 8; off < 0x140; off += 8)
        {
            int hits = functions.Count(fn => IsCode(m.ReadPtr(fn + (ulong)off)));
            if (hits > 0 && hits >= best) { best = hits; Layout.FuncNative = off; }
        }
        if (best < functions.Count / 2) Layout.FuncNative = -1;

        for (int off = 0x80; off < 0x280; off += 8)
            if (NameOf(m.ReadPtr(actor + (ulong)off)) == "Default__Actor") { Layout.ClassDefaultObject = off; break; }

        ulong netRole = FindObject("Enum", "ENetRole");
        for (int off = 0x30; netRole != 0 && off < 0x90; off += 8)
        {
            int num = m.Read<int>(netRole + (ulong)off + 8);
            if (num is < 3 or > 16) continue;
            if (Names.Get(m.Read<int>(m.ReadPtr(netRole + (ulong)off))).Contains("ROLE_")) { Layout.EnumNames = off; break; }
        }
        for (int off = 0x30; netRole != 0 && Layout.EnumNames < 0 && off < 0x90; off += 8)
        {
            int num = m.Read<int>(netRole + (ulong)off + 0x10);
            if (num is < 3 or > 16) continue;
            if (Names.Get(m.Read<int>(m.ReadPtr(netRole + (ulong)off) & ~1UL)).Contains("ROLE_")) { Layout.EnumNames = off; Layout.EnumSplitArrays = true; break; }
        }
    }

    private bool IsCode(ulong address)
    {
        if (!Image.Contains(address)) return false;
        int rva = (int)(address - Image.Base);
        foreach (var s in Image.Sections)
            if (s.Executable && rva >= s.Rva && rva < s.Rva + s.Size) return true;
        return false;
    }

    private string FieldName(ulong field) => IsUserPtr(field) ? Names.Get(Memory.Read<int>(field + (ulong)Layout.FFieldName)) : "";

    private int ScanPtr(ulong baseAddress, int from, int to, Func<ulong, bool> accept, string what)
    {
        for (int off = from; off < to; off += 8)
            if (accept(Memory.ReadPtr(baseAddress + (ulong)off))) return off;
        throw new InvalidOperationException($"{what} not found.");
    }

    private (int ChildProperties, int FieldName) FindFirstField(ulong structAddress, string expectedName)
    {
        for (int off = 0x30; off < 0xA0; off += 8)
        {
            ulong p = Memory.ReadPtr(structAddress + (ulong)off);
            if (!IsUserPtr(p) || Image.Contains(p)) continue;
            foreach (int nameOff in new[] { 0x20, 0x28, 0x18, 0x30 })
                if (Names.Get(Memory.Read<int>(p + (ulong)nameOff)) == expectedName) return (off, nameOff);
        }
        throw new InvalidOperationException("UStruct.ChildProperties not found.");
    }
}
