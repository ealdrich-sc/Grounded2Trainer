# Grounded2Trainer

A trainer for Grounded 2 with 38 options and numpad hotkeys. It runs as a separate program that reads and writes the game's memory; nothing is installed into the game.

![The trainer window attached to the game, showing all 38 options](docs/screenshot.png)

Built and tested against the Xbox / Game Pass build (`Grounded2-WinGDK-Shipping.exe`, version 0.323.5807.0). It also looks for the Steam executables, but that build is untested.

Use it in your own single-player or hosted games. Most options depend on the host's game state, so they do nothing when you join someone else's game.

## Requirements

- Windows 10 or 11, 64-bit
- [.NET 10 Desktop Runtime](https://dotnet.microsoft.com/download/dotnet/10.0) to run it
- .NET 10 SDK to build it

## Build

```powershell
dotnet publish src/G2.Trainer -c Release -r win-x64 --self-contained false -p:PublishSingleFile=true -p:DebugType=none -o dist
```

This produces `dist\G2.Trainer.exe`.

## Use

1. Back up your save. Some options change values that are saved with the game (see [What persists](#what-persists)).
2. Start Grounded 2 and load into a save.
3. Run `G2.Trainer.exe`. Either order works: the trainer waits for the game and attaches by itself.
4. When the left panel shows **Attached**, switch options with the hotkeys or by clicking the round toggle. Options with an **APPLY** button are one-shot actions.
5. Close the trainer before you quit the game. Closing it switches every option off and puts changed settings back.

The left panel shows the game process, the attach status and how many options are available. A dimmed row is unavailable; hover it for the reason. A red name means the option failed and was switched off; the tooltip says why. The footer logs each action.

Number boxes take effect immediately on a running option. Press Enter to commit a typed value, or use the `<` `>` buttons.

**Ctrl+Shift+Home** turns all hotkeys off and on. Hotkeys use the numpad and work while the game has focus, with NumLock on or off.

### The HUD can lag

The trainer changes values from outside the game, so the game does not know to redraw. Bars and counters catch up the next time the game itself updates that value. If the game is paused, nothing appears to change until you unpause.

## Options

### Player

| Hotkey | Option | Notes |
|---|---|---|
| Num 1 | God Mode/Ignore Hits | Acts on whatever you control, including a mount |
| Num 2 | Infinite Health | Health is refilled constantly; one hit larger than max health can still kill |
| Num 3 | Infinite Stamina | Game-wide rule |
| Num 4 | Perfect Block | Manual blocks only |
| Num 5 | Infinite Food | |
| Num 6 | Infinite Water | |
| Num 7 | Infinite Oxygen | |
| Num 8 | Stable Body Temperature | |
| Num 9 | Stealth Mode | Game-wide rule; creatures already chasing you may keep their target |
| Num 0 | Super Damage/One Hit Kills | Game-wide rule; grass and resources may also break in one hit |
| Num . | Damage Multiplier | Default 2.0 |
| Num + | Defense Multiplier | Default 2.0. Reduces all damage not caused by a player, including creature-on-creature and damage to buildings and pets |

### Inventory and progress

| Hotkey | Option | Notes |
|---|---|---|
| Ctrl+Num 1 | Edit Raw Science | Default 500000; held at the value while on |
| Ctrl+Num 2 | Edit Milk Molar | Default 999; the value is what the upgrade screen shows as available |
| Ctrl+Num 3 | Edit Mega Milk Molar | Default 999 |
| Ctrl+Num 4 | Edit Item Amount (APPLY) | Sets the stack in the first inventory slot. Capped at the item's stack limit; non-stackable items are refused |
| Ctrl+Num 5 | Edit Max Carry Capacity | Raises the maximum stack size (default 99). Stacks built above the normal limit stay that way after it is off |
| Ctrl+Num 6 | Instant Item Cooldown | The shared item and consumable cooldown |
| Ctrl+Num 7 | Infinite Equipment Durability | Equipped items; holds durability at its current level, does not repair |
| Ctrl+Num 8 | Infinite Torch Duration | Equipped light sources |
| Ctrl+Num 9 | Infinite Analyzer Charges | |
| Ctrl+Num 0 | No Crafting & Upgrade Requirements | Game-wide rule. Workbench upgrades use a small code patch and are the least tested part |
| Ctrl+Num . | No Building Requirements | Game-wide rule; blueprints complete without materials |

### World and movement

| Hotkey | Option | Notes |
|---|---|---|
| Alt+Num 1 | Fast Brain Power Level Up | 10x research points, only for resources you have not analyzed before |
| Alt+Num 2 | Edit Max Health | Default 200; sets the base value, so armour and mutation bonuses add on top |
| Alt+Num 3 | Edit Max Stamina | Default 200; bonuses add on top |
| Alt+Num 4 | Set Movement Speed | Default 2.0; walking, sprinting, swimming |
| Alt+Num 5 | Set Player Speed | Default 2.0; speeds up everything the player does |
| Alt+Num 6 | Set AI Speed | Default 0.5; new creatures are picked up within a few seconds |
| Alt+Num 7 | Set Game Speed | Default 2.5 |
| Alt+Num 8 | Infinite Jumps | |
| Alt+Num 9 | No Fall Damage | |
| Alt+Num 0 | Set Gravity | Default 0.5 |
| Alt+Num . | Freeze Daytime | May stop sleeping from passing time |
| Alt+Num + | Time Pass Speed | Default 0.5 |
| Alt+Num / | Save Location (APPLY) | The number is the slot, 1 to 9. Slots are forgotten when the trainer closes |
| Alt+Num * | Teleport (APPLY) | Goes to the slot in the number box. Refused while mounted or seated |
| Alt+Num - | Undo Teleport (APPLY) | Returns to where the last teleport started |

## What persists

- **Saved with the game by design:** raw science, milk molars, mega milk molars, item amounts, and any oversized stacks made with Edit Max Carry Capacity.
- **Restored when switched off or when the trainer closes:** everything else, including the game-wide rules (stamina, stealth, damage, defense, crafting, building) and the one code patch.
- **Not restored if the game closes first** or the trainer is killed: whatever was on at that moment. It is not known whether the game-wide rules are written to the save, so switch those off before the game autosaves if you care about keeping the save's rules untouched.

## Status

Every option has been run against the live game with the self-test below: each one makes its intended change in memory and puts it back. Infinite Food, Infinite Water, Edit Max Stamina, Edit Max Carry Capacity and Teleport were also seen taking effect in the running game. Options that only matter when something happens (taking a hit, killing, crafting, building, falling, jumping in mid-air) have not all been confirmed in play.

Game updates can change the layout the trainer relies on. Properties are looked up by name at attach time, so most options should survive an update; an option that cannot find what it needs shows as unavailable instead of writing blindly.

## Project layout

| Path | Purpose |
|---|---|
| `src/G2.Memory` | Process attach, pattern scanning, memory image capture, code patches that restore original bytes |
| `src/G2.Unreal` | Finds Unreal's name pool and object table and resolves classes and properties by name |
| `src/G2.Cheats` | The option catalog, the host that runs options, and one class per option |
| `src/G2.Trainer` | The WPF window and global hotkeys |
| `tools/G2.Dump` | Read-only research tool |
| `tools/G2.SelfTest` | Runs every option against the live game and reports what changed |
| `tests/G2.Tests` | Unit tests (`dotnet test`) |

### Research tool

`G2.Dump` opens the game without write access. With the game running in a save:

```powershell
dotnet run --project tools/G2.Dump -c Release -- dump
```

writes every class, property, function and enum to `dump\`, plus a memory image of the game module (the Xbox build's executable cannot be read from disk). Other commands: `player`, `instances <Class>`, `obj <address> [filter]`, `struct <address> <Struct>`, `hex <address> <length>`, `disasm <rva> [count]`, `xref <rva>`, `scan "<pattern>"`, `init-check`.

### Self-test

Close the trainer window first, and make sure the game is running unpaused in a save.

```powershell
dotnet run --project tools/G2.SelfTest -c Release
```

It switches each option on and off and reports which values changed and whether they were restored, in `dist\selftest.txt`. Currencies and item counts are written back to their original values afterwards. Pass option ids to test only those, `--allow-paused` to check writes and restores on a paused game, or `--teleport-trace --up` to follow the player through a teleport.

The pass/fail line per option can be wrong on a live game, because values the game changes by itself are sometimes counted as "not restored". Read the per-value lines for the option's own target.
