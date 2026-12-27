# Grounded2Trainer

A trainer for Grounded 2 with 39 options and numpad hotkeys. It runs as a separate program that reads and writes the game's memory; nothing is installed into the game.

![The trainer window attached to the game, showing its options](docs/screenshot.png)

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

### Teleport and Undo Teleport

Both hold you at the destination until the area has loaded, let go, and finish once you are standing on its floor. That takes about two seconds nearby and can take several over a long distance. If you fall more than 5 m below the spot, the ground had not loaded yet: you are put back and held again. If there is still no floor after about 18 seconds, you are taken back to where you started and the reason is shown. Fall damage is off meanwhile. Save a location while standing on the ground (or swimming), not in mid-air. Only one teleport runs at a time; the others and Save Location are refused until it has finished.

### Teleport to a map waypoint

1. Open the map, put the crosshair on the spot and choose **Set Waypoint**. A waypoint placed with the spyglass works too.
2. Close the map and press **Ctrl+Num \*** (or APPLY on Teleport to Waypoint).

The game's height map, which the trainer uses to know where to put you, records the top surface seen from above: tree canopies, the house and fences, not the ground below them. The arrival therefore has two stages:

1. **Land on top.** The area around a far waypoint is not loaded until you get there, so you are first held in the air above the top surface while it loads, then let go. If the top turns out to have no collision (foliage), you fall through it to whatever is solid below. If you fall below all ground because it has not loaded yet, you are held again and dropped once more.
2. **Look for ground underneath.** If you landed more than 15 m above the lowest mapped height nearby, the trainer works its way down: it puts you just below what you are standing on, lets you fall onto the next thing, and repeats that until you are near ground level. It always works from the top, because there can be walkable floors hidden under the real ground. If it finds no way further down, it puts you back on the last thing you stood on, so you may stop on something above the ground, such as a branch or a roof.

The result is one of these:

| Message | Meaning |
|---|---|
| Arrived at waypoint (floor ... the lowest mapped height nearby) | You are near ground level: within 15 m of the lowest mapped height nearby. "... layers below the top" is how many things were passed on the way down |
| ... (nothing solid found underneath) | There is only empty space below, so this is most likely the ground itself, on high terrain |
| ... (on top of something; no way down through it found) | You were put back on the last thing you stood on |
| ... (on something above ground level; budget/depth limit reached) | The search stopped after about 35 seconds or 6 layers |
| ..., 4 m from the spot (slid off something) | Added when you ended up more than 2 m away, usually by sliding off a branch or a steep surface during the fall |
| Arrived at waypoint (in water) or (in water under cover) | You landed in water |

If no safe landing is found (stuck inside geometry, a floor too steep to stand on, or nothing to land on within about 75 seconds), you are taken back to where you started and the reason is shown; the way back is held and landed the same way, in case the start area has unloaded meanwhile. If the game is paused or the map is still open, nothing moves and the option gives up after a few seconds: close the map, unpause and try again. Fall damage is off during the arrival and the way back and comes back afterwards (it stays off if No Fall Damage is on). **Undo Teleport** returns you to the start after a successful landing. Teleport, Undo Teleport and Save Location are refused while the arrival is in progress.

Limits:

- The spot must be inside the mapped yard. A waypoint outside it is refused before you are moved.
- Under giant objects there is no single "ground", only layers: roots, stones, terrain under the roots. The trainer stops at the first surface you can stand on within 15 m of the lowest mapped height nearby. That can still be on top of an object, or below one.
- You may end up some metres from the spot (up to 50 m is accepted), and a search under tall cover takes a while: 17.6 seconds and five layers in the case measured.
- On terrain more than 15 m above the lowest mapped height nearby, the trainer also looks below you, although you already stand on the ground.
- Under cover you may end up in an enclosed space, such as inside a building or a hollow object, or in a cave below high ground. **Undo Teleport** gets you out.
- You cannot choose a level: caves and labs cannot be targeted on purpose.
- Single-player or as the host.
- Refused while mounted or seated.
- Progress and the result are shown in the trainer footer. Pressing the hotkey again while it is running only reports that it is already in progress.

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
| Alt+Num * | Teleport (APPLY) | Goes to the slot in the number box. Refused while mounted or seated. See [Teleport and Undo Teleport](#teleport-and-undo-teleport) |
| Alt+Num - | Undo Teleport (APPLY) | Returns to where the last teleport started. May take a few seconds over a long distance |
| Ctrl+Num * | Teleport to Waypoint (APPLY) | Goes to the waypoint set on the game's map. See [Teleport to a map waypoint](#teleport-to-a-map-waypoint) |

## What persists

- **Saved with the game by design:** raw science, milk molars, mega milk molars, item amounts, and any oversized stacks made with Edit Max Carry Capacity.
- **Restored when switched off or when the trainer closes:** everything else, including the game-wide rules (stamina, stealth, damage, defense, crafting, building) and the one code patch.
- **Not restored if the game closes first** or the trainer is killed: whatever was on at that moment. It is not known whether the game-wide rules are written to the save, so switch those off before the game autosaves if you care about keeping the save's rules untouched.

## Status

Every option except the teleports has been run against the live game with the self-test below: each one makes its intended change in memory and puts it back. Teleport to Waypoint is confirmed live on open ground (a 474 m hop, landed in 4.3 seconds) and under one tall tree (down through five layers onto the roots, 17.6 seconds, 4 m from the spot); it was also used from the trainer window with the Ctrl+Num * hotkey. Not tried: other kinds of cover such as buildings, landing in water, a far hop that is also under cover, open hillsides (where it may search below good ground), and dying mid-teleport. Teleport and Undo Teleport, which wait for the ground to load, are confirmed live too (one and two runs); Undo returned exactly to the start. Infinite Food, Infinite Water, Edit Max Stamina, Edit Max Carry Capacity and Teleport were also seen taking effect in the running game. Options that only matter when something happens (taking a hit, killing, crafting, building, falling, jumping in mid-air) have not all been confirmed in play.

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

For Teleport to Waypoint, `waypoint` lists the map markers the game holds, who owns each one as far as the trainer can tell, the waypoint the option would use, and the top surface and ground reference (the lowest mapped height nearby) there. `elevation [x y]` describes the level's height grid, including how many nodes have no data, and gives the same two heights at `x y`, or at the player together with the player's capsule and floor, including which object that floor belongs to.

### Self-test

Close the trainer window first, and make sure the game is running unpaused in a save.

```powershell
dotnet run --project tools/G2.SelfTest -c Release
```

It switches each option on and off and reports which values changed and whether they were restored, in `dist\selftest.txt`. Currencies and item counts are written back to their original values afterwards. Pass option ids to test only those, `--allow-paused` to check writes and restores on a paused game, or `--teleport-trace --up` to follow the player through a teleport.

To put the player at an exact position, for example after ending up under the terrain, pass the capsule centre (what `G2.Dump elevation` prints for the player). It uses Teleport, stays there, and writes the same kind of trace as below to `dist\goto-trace.txt`:

```powershell
dotnet run --project tools/G2.SelfTest -c Release -- --goto -31878.0 36623.1 -374.6
```

Teleport to Waypoint is skipped in that run, even when named, because it really moves the player and takes seconds. Test it on its own with a waypoint set on the map:

```powershell
dotnet run --project tools/G2.SelfTest -c Release -- --waypoint-trace
```

This prints the waypoint, the top surface and the ground reference the option will use, triggers it, and records the player's position, movement mode, floor and fall-damage flag every 50 ms until it has finished, with each progress message. A summary gives the final distance from the waypoint, the height above the ground reference, the stage reached, the number of fall-throughs, how many layers down it went under cover, the time taken and the result. After a successful landing it uses Undo Teleport to go back to the start, waits for it to finish and prints the floor it landed on; pass `--stay` to stay at the waypoint. Add `--at x y` (for example `--waypoint-trace --at -31500 36900`) to go to that position instead of the map waypoint; no waypoint is needed then. The output is also written to `dist\waypoint-trace.txt`.

The pass/fail line per option can be wrong on a live game, because values the game changes by itself are sometimes counted as "not restored". Read the per-value lines for the option's own target.
