using G2.Memory;

namespace G2.Tests;

public class PatternTests
{
    [Fact]
    public void FindsExactAndWildcardMatches()
    {
        byte[] data = { 0x00, 0x48, 0x8B, 0x05, 0x11, 0x22, 0x48, 0x8B, 0x0D, 0x33 };
        Assert.Equal(1, Pattern.Parse("48 8B 05").Find(data));
        Assert.Equal(new[] { 1, 6 }, Pattern.Parse("48 8B ??").FindAll(data));
        Assert.Equal(5, Pattern.Parse("?? 48 8B 0D").Find(data));
        Assert.Equal(-1, Pattern.Parse("48 8B 0D 33 44").Find(data));
    }

    [Fact]
    public void MatchesAtBufferEnd()
    {
        byte[] data = { 0x01, 0x02, 0x03 };
        Assert.Equal(1, Pattern.Parse("02 03").Find(data));
        Assert.Equal(0, Pattern.Parse("? 02 03").Find(data));
    }

    [Theory]
    [InlineData("")]
    [InlineData("?? ??")]
    [InlineData("4G")]
    [InlineData("123")]
    public void RejectsBadPatterns(string text) => Assert.Throws<FormatException>(() => Pattern.Parse(text));
}

public class PatchManagerTests
{
    private const ulong Code = 0x1_4000_0000;

    [Fact]
    public void ApplyAndRestoreRoundTrips()
    {
        var mem = new FakeMemory();
        var code = mem.Map(Code, 0x100);
        code[0x10] = 0x74; code[0x11] = 0x05;

        using (var patches = new PatchManager(mem))
        {
            Assert.True(patches.Apply(Code + 0x10, new byte[] { 0xEB, 0x05 }, expected: new byte[] { 0x74 }));
            Assert.Equal(0xEB, code[0x10]);
            Assert.True(patches.IsApplied(Code + 0x10));
        }
        Assert.Equal(0x74, code[0x10]); // Dispose restored it
    }

    [Fact]
    public void RefusesWhenExpectedBytesDiffer()
    {
        var mem = new FakeMemory();
        var code = mem.Map(Code, 0x100);
        code[0] = 0x90;
        var patches = new PatchManager(mem);
        Assert.False(patches.Apply(Code, new byte[] { 0xC3 }, expected: new byte[] { 0x74 }));
        Assert.Equal(0x90, code[0]);
    }

    [Fact]
    public void DetourJumpsToCaveAndBack()
    {
        var mem = new FakeMemory();
        var code = mem.Map(Code, 0x100);
        const ulong CaveAddress = Code + 0x10_0000;
        var cave = mem.Map(CaveAddress, 0x1000);
        for (int i = 0; i < 7; i++) code[0x20 + i] = (byte)(0xA0 + i);

        var patches = new PatchManager(mem, (_, _) => CaveAddress, _ => { });
        ulong got = patches.Detour(Code + 0x20, 7, _ => new byte[] { 0x90, 0x90 });

        Assert.Equal(CaveAddress, got);
        Assert.Equal(0xE9, code[0x20]);
        Assert.Equal((int)(CaveAddress - (Code + 0x25)), BitConverter.ToInt32(code, 0x21));
        Assert.Equal(new byte[] { 0x90, 0x90 }, code[0x25..0x27]); // padding
        Assert.Equal(0xE9, cave[2]);                                // jmp back after the 2-byte body
        Assert.Equal((int)((long)(Code + 0x27) - (long)(CaveAddress + 7)), BitConverter.ToInt32(cave, 3));

        patches.RestoreAll();
        Assert.Equal(0xA0, code[0x20]);
        Assert.Equal(0xA6, code[0x26]);
    }
}
