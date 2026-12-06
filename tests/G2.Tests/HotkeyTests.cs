using G2.Cheats;

namespace G2.Tests;

public class HotkeyTests
{
    [Theory]
    [InlineData("Num 1", HotkeyModifier.None, 0x61)]
    [InlineData("Num 0", HotkeyModifier.None, 0x60)]
    [InlineData("Num .", HotkeyModifier.None, 0x6E)]
    [InlineData("Num +", HotkeyModifier.None, 0x6B)]
    [InlineData("Ctrl+Num 9", HotkeyModifier.Ctrl, 0x69)]
    [InlineData("Ctrl+Num .", HotkeyModifier.Ctrl, 0x6E)]
    [InlineData("Alt+Num /", HotkeyModifier.Alt, 0x6F)]
    [InlineData("Alt+Num *", HotkeyModifier.Alt, 0x6A)]
    [InlineData("Alt+Num -", HotkeyModifier.Alt, 0x6D)]
    [InlineData("Alt+Num +", HotkeyModifier.Alt, 0x6B)]
    public void ParsesCatalogStyleStrings(string text, HotkeyModifier modifier, int vk)
    {
        var hotkey = Hotkey.Parse(text);
        Assert.Equal(modifier, hotkey.Modifier);
        Assert.Equal(vk, hotkey.VirtualKey);
        Assert.Equal(text, hotkey.ToString());
    }

    [Theory]
    [InlineData("")]
    [InlineData("1")]
    [InlineData("Num")]
    [InlineData("Num 12")]
    [InlineData("Num A")]
    [InlineData("Shift+Num 1")]
    [InlineData("Ctrl+Alt+Num 1")]
    [InlineData("F1")]
    public void RejectsUnsupportedStrings(string text)
    {
        Assert.False(Hotkey.TryParse(text, out _));
        Assert.Throws<FormatException>(() => Hotkey.Parse(text));
    }

    [Fact]
    public void EveryCatalogHotkeyParses()
    {
        foreach (var def in CheatCatalog.All)
            Assert.True(Hotkey.TryParse(def.Hotkey, out _), $"{def.Id}: '{def.Hotkey}' does not parse");
    }

    [Fact]
    public void NoTwoCatalogEntriesShareAHotkey()
    {
        var duplicates = CheatCatalog.All
            .GroupBy(d => Hotkey.Parse(d.Hotkey))
            .Where(g => g.Count() > 1)
            .Select(g => $"{g.Key}: {string.Join(", ", g.Select(d => d.Id))}")
            .ToList();
        Assert.Empty(duplicates);
    }

    [Theory]
    [InlineData(0x23, false, 0x61)] // End -> Num 1
    [InlineData(0x2D, false, 0x60)] // Insert -> Num 0
    [InlineData(0x2E, false, 0x6E)] // Delete -> Num .
    [InlineData(0x23, true, 0x23)]  // real End key stays End
    [InlineData(0x61, false, 0x61)]
    public void NormalizesNumLockOffKeys(int vk, bool extended, int expected) =>
        Assert.Equal(expected, Hotkey.NormalizeNumpad(vk, extended));
}
