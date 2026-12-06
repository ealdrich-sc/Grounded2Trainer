namespace G2.Cheats;

public enum HotkeyModifier
{
    None,
    Ctrl,
    Alt,
}

/// <summary>
/// A numpad hotkey from the catalog ("Num 1", "Ctrl+Num .", "Alt+Num /" ...) as a modifier plus a Win32 virtual-key code.
/// Pure data: no WPF or Win32 types, so it can be unit tested.
/// </summary>
public readonly record struct Hotkey(HotkeyModifier Modifier, int VirtualKey)
{
    public const int VkNumpad0 = 0x60;
    public const int VkNumpad9 = 0x69;
    public const int VkMultiply = 0x6A;
    public const int VkAdd = 0x6B;
    public const int VkSubtract = 0x6D;
    public const int VkDecimal = 0x6E;
    public const int VkDivide = 0x6F;

    /// <summary>Parses a catalog hotkey string. Throws <see cref="FormatException"/> when it is not a supported numpad hotkey.</summary>
    public static Hotkey Parse(string text) =>
        TryParse(text, out var hotkey) ? hotkey : throw new FormatException($"Unsupported hotkey '{text}'.");

    public static bool TryParse(string? text, out Hotkey hotkey)
    {
        hotkey = default;
        if (string.IsNullOrWhiteSpace(text)) return false;
        string rest = text.Trim();

        var modifier = HotkeyModifier.None;
        if (rest.StartsWith("Ctrl+", StringComparison.OrdinalIgnoreCase)) { modifier = HotkeyModifier.Ctrl; rest = rest[5..]; }
        else if (rest.StartsWith("Alt+", StringComparison.OrdinalIgnoreCase)) { modifier = HotkeyModifier.Alt; rest = rest[4..]; }

        if (!rest.StartsWith("Num ", StringComparison.OrdinalIgnoreCase)) return false;
        string key = rest[4..].Trim();
        if (key.Length != 1) return false;

        int vk = key[0] switch
        {
            >= '0' and <= '9' => VkNumpad0 + (key[0] - '0'),
            '.' => VkDecimal,
            '+' => VkAdd,
            '-' => VkSubtract,
            '*' => VkMultiply,
            '/' => VkDivide,
            _ => 0,
        };
        if (vk == 0) return false;
        hotkey = new Hotkey(modifier, vk);
        return true;
    }

    /// <summary>
    /// With NumLock off the numpad digit keys report navigation virtual keys (End, Down, ...) without the extended-key flag.
    /// Maps those back to the numpad codes; everything else is returned unchanged.
    /// </summary>
    public static int NormalizeNumpad(int virtualKey, bool isExtended)
    {
        if (isExtended) return virtualKey;
        return virtualKey switch
        {
            0x2D => VkNumpad0,     // Insert
            0x23 => VkNumpad0 + 1, // End
            0x28 => VkNumpad0 + 2, // Down
            0x22 => VkNumpad0 + 3, // Page Down
            0x25 => VkNumpad0 + 4, // Left
            0x0C => VkNumpad0 + 5, // Clear
            0x27 => VkNumpad0 + 6, // Right
            0x24 => VkNumpad0 + 7, // Home
            0x26 => VkNumpad0 + 8, // Up
            0x21 => VkNumpad0 + 9, // Page Up
            0x2E => VkDecimal,     // Delete
            _ => virtualKey,
        };
    }

    public override string ToString()
    {
        string key = VirtualKey switch
        {
            >= VkNumpad0 and <= VkNumpad9 => ((char)('0' + VirtualKey - VkNumpad0)).ToString(),
            VkDecimal => ".",
            VkAdd => "+",
            VkSubtract => "-",
            VkMultiply => "*",
            VkDivide => "/",
            _ => $"0x{VirtualKey:X2}",
        };
        string prefix = Modifier switch { HotkeyModifier.Ctrl => "Ctrl+", HotkeyModifier.Alt => "Alt+", _ => "" };
        return $"{prefix}Num {key}";
    }
}
