using G2.Cheats;

namespace G2.Tests;

public class CatalogTests
{
    private static List<Cheat> Implementations() => typeof(Cheat).Assembly.GetTypes()
        .Where(t => !t.IsAbstract && typeof(Cheat).IsAssignableFrom(t))
        .Select(t => (Cheat)Activator.CreateInstance(t)!)
        .ToList();

    [Fact]
    public void EveryCatalogEntryHasExactlyOneImplementation()
    {
        var ids = Implementations().Select(c => c.Id).ToList();
        Assert.Equal(ids.Count, ids.Distinct().Count());
        Assert.Empty(CheatCatalog.All.Select(d => d.Id).Except(ids));
        Assert.Empty(ids.Except(CheatCatalog.All.Select(d => d.Id)));
    }

    [Fact]
    public void CatalogHasThirtyEightUniqueIds()
    {
        Assert.Equal(38, CheatCatalog.All.Count);
        Assert.Equal(38, CheatCatalog.All.Select(d => d.Id).Distinct().Count());
    }
}
