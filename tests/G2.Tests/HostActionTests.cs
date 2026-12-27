using G2.Cheats;

namespace G2.Tests;

/// <summary>Multi-tick actions in <see cref="CheatHost"/>, through the per-entry steps the worker and Trigger use.</summary>
public class HostActionTests
{
    private sealed class BusyAction : Cheat
    {
        public int Applies, Ticks, Disables, Resets, Remaining;
        public bool ThrowOnTick;
        public List<string>? Log;
        public override string Id => "test_busy";
        public override bool Busy => Remaining > 0;

        public override void Apply()
        {
            Applies++;
            Remaining = 3;
            Report("Started.");
        }

        public override void Tick()
        {
            Ticks++;
            if (ThrowOnTick) throw new InvalidOperationException("Boom.");
            Remaining--;
            Report(Remaining > 0 ? $"Step {Ticks}." : "Finished.");
        }

        public override void Disable() { Disables++; Remaining = 0; Log?.Add("disable action"); }
        public override void Reset() { Resets++; Log?.Add("reset action"); }
    }

    private sealed class PlainAction : Cheat
    {
        public int Applies, Ticks;
        public override string Id => "test_plain";
        public override void Apply() => Applies++;
        public override void Tick() => Ticks++;
    }

    private sealed class Toggle : Cheat
    {
        public int Disables;
        public List<string>? Log;
        public override string Id => "test_toggle";
        public override void Disable() { Disables++; Log?.Add("disable toggle"); }
        public override void Reset() => Log?.Add("reset toggle");
    }

    private static CheatEntry Entry(Cheat cheat, CheatKind kind) =>
        new(new CheatDefinition(cheat.Id, cheat.Id, "Num 1", 0, kind)) { Implementation = cheat, Status = CheatStatus.Off };

    [Fact]
    public void BusyActionKeepsGettingTicksUntilDone()
    {
        var a = new BusyAction();
        var e = Entry(a, CheatKind.Action);

        CheatHost.TriggerEntry(e);
        Assert.Equal(CheatStatus.On, e.Status);
        Assert.Equal("Started.", e.Message);

        Assert.True(CheatHost.TickEntry(e));
        Assert.Equal(CheatStatus.On, e.Status);
        Assert.Equal("Step 1.", e.Message);
        CheatHost.TickEntry(e);
        CheatHost.TickEntry(e);

        Assert.Equal(3, a.Ticks);
        Assert.Equal(CheatStatus.Off, e.Status);
        Assert.Equal("Finished.", e.Message);
        Assert.Equal(0, a.Disables);
    }

    [Fact]
    public void SecondTriggerWhileBusyIsIgnored()
    {
        var a = new BusyAction();
        var e = Entry(a, CheatKind.Action);
        CheatHost.TriggerEntry(e);
        CheatHost.TickEntry(e);

        CheatHost.TriggerEntry(e);

        Assert.Equal(1, a.Applies);
        Assert.Equal(CheatStatus.On, e.Status);
        Assert.StartsWith("Already in progress", e.Message);
        CheatHost.TickEntry(e);
        Assert.Equal("Step 2.", e.Message); // progress shows again on the next tick
    }

    [Fact]
    public void ExceptionFromTickEndsTheActionAsAnError()
    {
        var a = new BusyAction();
        var e = Entry(a, CheatKind.Action);
        CheatHost.TriggerEntry(e);
        a.ThrowOnTick = true;

        Assert.True(CheatHost.TickEntry(e));

        Assert.Equal(CheatStatus.Error, e.Status);
        Assert.Equal("Boom.", e.Message);
        Assert.Equal(1, a.Disables);
        CheatHost.TriggerEntry(e); // can be started again after an error
        Assert.Equal(2, a.Applies);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)] // game exited: the busy action is still cancelled, toggles are not touched
    public void BusyActionIsDisabledOnStopThenReset(bool restore)
    {
        var log = new List<string>();
        var a = new BusyAction { Log = log };
        var t = new Toggle { Log = log };
        var e = Entry(a, CheatKind.Action);
        var te = Entry(t, CheatKind.Toggle);
        te.Status = CheatStatus.On;
        CheatHost.TriggerEntry(e);

        // The toggle is listed first so a per-entry "Disable, Reset" order would reset it before the action is disabled.
        CheatHost.ShutDownEntries([te, e], restore);

        Assert.Equal(1, a.Disables);
        Assert.Equal(1, a.Resets);
        Assert.Equal(restore ? 1 : 0, t.Disables);
        int lastDisable = log.FindLastIndex(s => s.StartsWith("disable"));
        int firstReset = log.FindIndex(s => s.StartsWith("reset"));
        Assert.True(lastDisable >= 0 && firstReset > lastDisable, string.Join(", ", log));
        Assert.Equal(restore ? 4 : 3, log.Count);
        Assert.Equal(CheatStatus.Waiting, e.Status);
        Assert.Null(e.Message);
    }

    [Fact]
    public void IdleActionIsNotDisabledOnStop()
    {
        var a = new BusyAction();
        var e = Entry(a, CheatKind.Action);
        CheatHost.ShutDownEntries([e], restore: true);
        Assert.Equal(0, a.Disables);
    }

    [Fact]
    public void TeleportToWaypointHotkeyIsCtrlNumMultiply()
    {
        var def = CheatCatalog.All.Single(d => d.Id == "teleport_waypoint");
        var hotkey = Hotkey.Parse(def.Hotkey);
        Assert.Equal(HotkeyModifier.Ctrl, hotkey.Modifier);
        Assert.Equal(Hotkey.VkMultiply, hotkey.VirtualKey);
        Assert.Equal(1, def.Column);
        Assert.Equal(CheatKind.Action, def.Kind);
        var ids = CheatCatalog.All.Select(d => d.Id).ToList();
        Assert.Equal(ids.IndexOf("undo_teleport") + 1, ids.IndexOf("teleport_waypoint"));
    }

    [Fact]
    public void PlainActionsBehaveAsBefore()
    {
        var p = new PlainAction();
        var e = Entry(p, CheatKind.Action);
        e.Message = "old";

        CheatHost.TriggerEntry(e);

        Assert.Equal(1, p.Applies);
        Assert.Equal(CheatStatus.Off, e.Status);
        Assert.Null(e.Message);
        Assert.Equal(0, p.Ticks);
    }
}
