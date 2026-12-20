# reallive

A reimplementation of VisualArt's **RealLive** engine (Kanon SE, CLANNAD,
Tomoyo After, Little Busters!, planetarian and many 2002–2009 titles).

| Area | Module | Notes |
| --- | --- | --- |
| Archives | `archive`, `scenario`, `compression` | `SEEN.TXT` plus loose `SEENnnnn.TXT` overrides; LZ + XOR decompression; second-level keys chosen by `#REGNAME` or derived statistically when unknown; RLdev encoding metadata |
| Bytecode | `bytecode`, `expr` | every element type; special flow commands (goto/gosub families, `_with`, `select`); expressions, specials and complex parameters; line markers anywhere in parameter lists |
| Machine | `machine`, `memory`, `modules/*` | banks A–F, G, Z, L, S, M, K with bit-width views; call stack with farcall/gosub arguments; cooperative long operations that can sit under a `#CANCELCALL` menu; interrupts (`SetInterrupt`/`yield`); savepoints |
| Text | `text`, `textout`, `window_buttons`, `modules/msg` | `#WINDOW` layout and frames (type 4 nine-slice, `BACK` colour masks, subtractive or blended backing), window buttons (`#WAKU…_BOX`: clear, skip, auto, backlog, `#WBCALL` extra buttons), name boxes, faces, ruby, kinsoku with punctuation squeezing, indentation after names and opening quotes, `＊Ａ`/`％Ａ` names, key cursor, message speed, auto mode, skip of read text, backlog, open/close animations |
| Choices | `select`, `modules/sel` | window choices, `#SELBTN` buttons and button objects; all five option effects (colour, title, hide, blank, cursor); keyboard, number keys and mouse; return to previous selection |
| Graphics | `graphics`, `surface`, `image`, `modules/grp` | 16 DCs, g00 (types 0/1/2) and PDT, the `grp*`/`rec*` family with masks and compositing (masked effects too), graphics stack, draw modes, screen zoom, tone curves (`.tcc`) |
| Backgrounds | `hik`, `serial_pdt`, `modules/scr`, `modules/snm` | `bgrLoadHaikei` pictures and HIK animations, scrolling (`HAIKEI_SCROLL_*`); serial animations (`snmPlay`, `snmStretch`, `snmScroll`, background slots) |
| Objects | `object`, `modules/obj` | fg/bg layers of 256 objects with children; files, GAN, text, digits, drift, filter rectangles; every property and its `objEve*` animation (with check/wait/waitC/end); `objEveDisplay` presets (fade, slide, spin, stretch, wave); range and child forms; button objects |
| Transitions | `effects` | the `#SEL` styles (fades, wipes, blinds, shapes, dithers, scrolls, squashes, slides, zooms, ripples, pixelation, masks…) |
| Shakes | `shake`, `modules/shk` | `#SHAKE` patterns, procedural and layered shakes with envelopes |
| Audio | `sound`, `modules/sound` | BGM with `#DSTRACK` loop points, 16 PCM channels, `#SE` sounds, voices from KOEPAC, NWK, OVK archives or loose files; per-character `#KOEONOFF`; fades and volume ramps; music ducking under voices |
| Movies | `movie`, `modules/mov` | MPEG-1/2 with sound, streamed from a worker thread |
| DLLs | `dll`, `pt00`, `dt00` | `EF00` (Little Busters! effects) emulated; `PT00` (Little Busters! baseball) and `DT00` (Tomoyo After's RPG) ported |
| System | `system`, `settings`, `save`, `ui`, `backlog` | settings and their defaults, system commands, save/load slots (with comments, values and thumbnails) and global data, built-in system menu, save/load lists, name entry, text input, CG table queries, RealLiveMax databases (`#DATABASE`, `.dbs`) |

Compared with rlvm and xclannad this implementation also: derives unknown
XOR keys instead of refusing to run; keeps whole scenarios NLS-aware
(Shift-JIS, GBK, Big5, UTF-8, …); stops unquoted strings before a following
special parameter (`BG001N1a\x00…`); implements every select effect,
`objEveDisplay` rotation/scale/wave and `GetCursorPos` click states;
computes whether sounds are still playing from the engine clock, so waits
behave the same with or without an audio device; plays movies; and keeps
save files pixel-exact.

## Running

```sh
cargo run -p reallive --release --features desktop-player --bin reallive_player -- <game-root>
```

Left click / Enter advances, right click / Esc opens the system menu (or the
game's own menu), wheel-up / PageUp opens the backlog, Space hides the
window, Ctrl skips, F11 or Alt+Enter toggles full screen. In the desktop
player, tapping Alt alone opens or closes the system menu when enabled.
Use Left/Right in the settings dialogs to preview changes. Select 決定
to keep them or press Esc to cancel. Tab and Shift+Tab cycle edit controls.

Options: `--nls sjis|gbk|big5|utf8|…` (default: the encoding RLdev recorded,
else Shift-JIS; names of files that are not found are retried as
Shift-JIS), `--scene N`, `--scale N`, `--no-audio`, `--save-dir DIR`.

Environment: `REALLIVE_FONT` (TrueType/OpenType font), `REALLIVE_SAVE_DIR`,
`REALLIVE_NO_AUDIO`.

## Tools

* `rl_run <game> [frames] [--shots DIR] [--every N] [--scene N] [--click F:X:Y]`
  runs a game headlessly on a simulated clock, clicking through text, and
  lists unimplemented opcodes and errors.
* `rl_disasm <SEEN.TXT> [scene] [--quiet]` decodes scenarios.
* `rl_code <SEEN.TXT> <scene> <regname> [from] [length]` dumps bytecode.
* `rl_g00`, `rl_movie`, `rl_transitions` check images, movies and effects.

## Tests

`cargo test -p reallive` runs the unit tests. `RLVM_TEST_DATA` pointing at
rlvm's `test` directory adds its compiled scenario fixtures (not bundled:
they are GPL). `REALLIVE_TEST_GAME` pointing at an installed game adds an
end-to-end save/load test.

## DLLs

Little Busters! loads two DLLs. `EF00` (sprite effects) is emulated in
`dll.rs`; `PT00` (the baseball mini-game) is a native port of the DLL in
`src/pt00`, translated function by function from its decompilation. The
port reads the DLL's data tables from the game's own `PT00.dll` at run
time, so the file must be present in the game directory.

Tomoyo After's `DT00` ("Dungeons & Takafumi") is machine-translated from
its decompilation into `src/dt00/code` by `tools/dt00` and checked against
the original DLL run in an emulator (recorded game traces and fuzzed calls
must leave identical memory). It too reads its data from the game's
`dt00.dll`.

## RealLive 2005 behavior and validation

The Windows i386 reference used for the following call sites has SHA-256
`ea5d1f63d097135f8b62de63e78e5ac439e88dc409c1ff6eea9421e2401848df`.
The hash identifies the reference executable for this analysis only.

* `443A60`, `4B0480`, `4B09B0` and `4B0C20` distinguish selection forms
  0–3 and 10–13. The latter allow a cancel result of -1. The window
  selection path handles mouse placement, input delay and highlight flashing.
* `447590`, `443CD0` and `4AFCC0` separate the return timeout from its
  enable flag. The R and P cursors have independent numbers. `44EBA0`
  counts Japanese character positions in `strpos` and `strlpos`.
* `4C24F0` and `4C2640` resolve a loose ARD file or its member in
  `ARD.PAK`, decompress the map and sample it at half resolution.
  `44C730` limits the text returned by GetInput to 32 encoded bytes.
* `49C900` and `49CA50` keep and reissue one animation command. The
  optional graphics tail in RLRSSAV1 preserves these commands and paused
  state alongside object filtering, quake and child-save policy.
* The player can query a v10002 Windows `saveNNN.sav` in the configured
  save directory. It checks the caption and block layout before reading
  the header, first comment, thumbnail, local integers, names and strS.
  Windows files are protected from overwrite, copy, swap and deletion.
  Use a separate save directory for player-created RLRSSAV1 slots.

Run from the workspace root with the [rlvm test directory](https://github.com/eglaysher/rlvm/tree/e38cda7783dc67539ce27901596ed93a2bb5c826/test)
available locally.

```sh
REALLIVE_SDK_MCUR00=/path/to/_mcur00.g00 RLVM_TEST_DATA=/path/to/rlvm/test cargo test --release --locked -p reallive --lib --test scene_state --test rlvm_fixtures -- --include-ignored
cargo check --release --locked -p reallive --features desktop-player --bin reallive_player
cargo check --release --locked -p game_launcher
cargo run --release --locked -p reallive --example rl_disasm -- /path/to/Seen.txt --quiet
```

The earlier 2005 validation run passed 67 library tests, 32 scene-state tests and five
rlvm suites. The local 2005 scenario archive decoded all 47 scenes
(81,941 elements). This was a static decode. The save and ARD/PAK tests
use generated records, and the audio tests use a virtual clock.

## RealLiveMax 20111129_006 (Windows i386)

Source: [archived SDK](https://github.com/2439905184/Galgame-Engine-Collect/releases/tag/1.0),
`RealLive.chm` (文字列の検索, 確保型フラグ, エディットボックス, 選択肢の動作制御,
スクリプト制御のオートモード) and static analysis of `RealLiveMax.exe`
SHA-256 `2442e52c0a8647236cb4f6e9e0a7aeb6e847df29347c7dfd0daaeb225af56443`.
The digest identifies the reference only. Its sample and earlier players
share compiler version 10002. `Engine::open` looks for `RealLiveMax.exe`
case-insensitively and defaults to Classic if absent. For a renamed or
missing player use `Engine::open_with_profile(options, Profile::Max)` or
pass `--reallive-max` to `reallive_player`. The executable is never launched.

| Module and command | Contract in this build | Native evidence |
|---|---|---|
| 0:2 0–3, 10–13 | The cancelable forms add decimal 10. Neither examined player registers 0x10. Unknown commands follow the normal diagnostic policy and do not open a selection. | Classic 443A60, Max 4CDF90 and 50BC90 |
| 0:2 4/14, 20–23, 30–36, 122 | A Max decision remains latched until group reset. The default queries read the left button. Pending is -2 and cancel is -1. Ending polling detaches the group. | 50BC90, 404DD0, 404E00, SDK SELBTNOBJ |
| 0:3 2000 | FLAGINDEX evaluates the index of an integer or string reference. | 510D60 |
| 0:4 100/101 | CALL_PUSH saves graphics, counters and the stack in one buffer. The temporary DC 0 and 1 start with the windowless scene. CALL_POP restores through SEL with optional window fades. A standalone pair also suspends local flags. Inside a callback the flags return on the far return. Global data, settings and the mixer stay live. | 511700, SDK 特殊コール中の状態の「記憶と復帰」 |
| 1:4 380/381, 1260 and object 1073 | The script, object, user and #MMX_ENABLE switches jointly gate filtered scaling and rotation. The script query only reports the script switch. The settings dialog edits the user switch. | 516370, 4183B0, 51B9C4 |
| 1:4 2000/2050 | Choose the mono or colour cursor from the same 32×32 strip and hotspot. | Classic 44C910, Max 448EC0, 449110, 448A50 |
| 1:4 2002/2052 | WAIT yields 5 ms in the ordinary Classic loop and 1 ms in Max. The virtual clock never sleeps. | Classic 44C910, 408080, 408580, Max 51E890, 4C8F10 |
| 1:4 2004/2054 | Keep the running output active across silence. With SOUND off the player can stop it after 1 s idle. | Classic 410F00, 411260, Max 51E890, 4A7160, 4A7840 |
| 1:4 2008/2058 | Both numbers take the unknown-command error branch before operand evaluation or any store write. | Classic 44C92E / 44CA5B → 44DDD7, Max 51E8C2 → 52021B → 4CCBB0 (10003) |
| 1:4 2009/2059, 2666 | Stereo mixer modes 0–7 pair 11025, 22050, 44100 and 48000 Hz with 8 and 16 bits. Ignore invalid setter arguments. SOUND_DEFAULT supplies the startup mode. | Classic 44C910, Max 435380, 51E890, 4A6B50, 4A7610 |
| 1:4 2005/2055, 2007/2057 | Max wheel-down advances a text wait only when enabled. Advancing to the next message fades the voice over 100 ms unless continuation is enabled. Fast-forward overrides continuation. | 46D400, 46D650, 488570 |
| 1:4 2006/2056, 2402–2403, 2502–2503 | A left press and release can finish a wipe when the user opts in and script gates allow it. The no-animation setting has a separate gate. | 46E310, 46E110, 494890 |
| 1:4 2010/2060 | READJUMP_SYSTEM_USE modes 0, 1 and 2 respectively allow all text, require a read marker or consult the user setting. The marker still records actual read history. | 4D1170, 46E110 |
| 1:4 2011/2061, 2404/2504 | SYSBTN_HIDE_USE and the script gate control auto-hide. The portable bar uses the selected pattern's HIDE_PARAM for time, offset and opacity. Hover in the original band reveals the bar. Hit testing follows the drawn position. | 48BF30, SDK システムボタンの登録 |
| 1:4 2700 | Check window scaling against the launch monitor. Hosts without monitor data use the game's physical frame size as their available area. | 5201C1, 48ACF0, 4B91A0 |
| 1:5 114/120 | Synthetic media presence and computer ID, both 1. No optical drive or identity lookup. | [ADR 0003](../../docs/adr/0003-reallive-synthetic-system-probes.md) |
| 1:30 40 and 1:33 10/11, 78/88 | Arm a window capture for the next wipe. GRPKEEP retains DC 0 and a stack cursor. GRPKEEPBACK restores via DC 1. BGCHRKEEP composites over the retained bank before applying the wipe rectangle. Stack clear releases the bank. | 4DDD60, 4D2830, 4DA890, 4D87A0, SDK GRPKEEP |
| 1:40 1000–1002 | HIK advances by logical step. WAIT and CHECK follow one-shots across chains, ignore loops and work without a screen draw. | 41D880, 41DE20, 41DF60, 41F060, 4E0830 |
| 1:61/62 and 2:61/62 | Filename queries are 15/16. The dispatch tables do not define 115/116. Strict execution rejects them. | 4E1170, 4F7210 |
| 1:255 | Retail debug prompts return the affirmative code 0 where a result is defined. Input destinations remain untouched. 40/41 measure elapsed milliseconds with 32 wrapping timer slots. | 5248E0, SDK DEBUG_MESSAGEBOX and DEBUG_TIMER |
| 1:10 32/33 | Search two same-bank string references inclusively from the lower index. Return the first absolute index or -1. Only 32 folds ASCII. Neither operand is an output. | 522A11, 522AFD, 4B5570, 4896A0 |
| 1:10 40/41 | Copy or trim using the entire byte budget, preserving character boundaries. | 521E00 |
| 1:4 3600/3610/3620, +1 | Replace H/I/J with zeroed words or free. The manual says one million, but unsigned `count - 1 <= 0xF423E` accepts 1–999999. Invalid allocation frees the old bank first. No new savepoint while allocated. | 401240, 4012D0, 401360, 4CC921 |
| Integer references | Base bytes 7/8/9, plus 26 times the width code (word, 1, 2, 4, 8 bits). | 4CA8F0, 4CB1D0 |
| 1:4 1700–1703, 1710–1715, 130 | Text RGB precedes background RGB. Read up to 256 encoded bytes (62 for K). Enter, Escape, focus in/out retain independent slot IDs until cleared. Empty is -1. | 51D800, 40CB00, 431AB0 |
| 1:4 240–253 | Five boolean setter/getter pairs alias the ON/OFF controls for flash, delay, mouse placement, close and clear. The two mouse pairs share the cursor visibility and key-movement controls. | 515DD0 |
| 1:4 180–185, 190–192, 195–197 | Script timing uses a separate character interval and minimum. The executable counts at least seven characters for nonempty text and deducts elapsed display time from the character term. | 5143B0, 514750, 525A10, 525A80 |

| 1:4 101/104/106, 131/132, 181/182/184/185 | The first five clear pending input. The four auto-key forms retain it in this executable, including the two whose SDK names suggest clearing. | 515B3D, 515B8E |
| 1:4 330–334, 350–359, 2280/2380 | The read-skip selection, the effective jump state and automatic resumption on previously read text are independent. 357 suspends read-skip only. 359 also blocks Ctrl. Neither clears the selection. | 516370, 46C920, 46E110, 51E890 |
| 0:4 200, 300–302, 1000/1010, 1100–1102 | Cancel and extra-button special calls suspend the caller. Message erase, backlog and requested skip changes take effect after return. 1102 reads the original skip flag. | 475290, 511700, 4770E0, 477080 |
| 0:4 2000–2005 | Copy the live range into the suspended caller. The base forms also update the savepoint and previous selection. NOW only updates the caller. SAVEPOINT updates both caller and savepoint. Flag overloads 0/1/2/3 mean integer/string/integer range/string range. Name overloads 0/1 mean single/range. | 512C04, 512CD9, 432E20, 44C2A0, 432DC0 |
| 1:4 746/751/756 | Query availability of read skip, erase or backlog, including the captured state during menu calls. Hidden and disabled are distinct for 746/751. | 518B30, 46E880, 475290 |
| 1:4 2239/2339/2639 | Gain is indexed by control number 0–63, with range 0–255 and default 255. Out-of-range writes are ignored. A control can belong to several mute groups. | 51E890, 4881E0 |
| 1:4 2281–2284, 2381–2384, 2640–2643 | Three independent speed switches for ordinary, auto and replay. Speed is 100–300 percent, initially 200 with all switches off. Compress sufficiently long mono PCM in waveform-aligned blocks before starting its playback clock. | 51E890, 487640, 4B3190, 4B2EF0 |
| 1:23 0/1/7–10, 15–20 | 1/7/9/10 wait. 15–20 change the replay target without changing command history or adding text markers. Forced voices bypass mute groups but keep control gain. | 50DB80, 4881E0 |
| 1:23 100/101 | Modes 0, 1 and 2 use 3+4, 3+5 and 4+5 digit voice names respectively. The zero-argument form restores `#KOEFILE_MOD`. 101 clears replay without stopping the mixer. | 425C7E, 50DB80, 487640 |
| 1:4 780/781, 795–797 | Six command records separate ordinary, forced and either type, with or without special calls. Replay uses its own ID, control and original file mode. 796 checks availability, even after playback finishes. | 518B30, 46E5E0, 46E610, 488370 |

### Max evidence and limits

The SDK sample enables click-to-skip at `SEEN0001+0x119` (2056).
`SEEN9999+0x6FE` queries auto-hide (2011) and `+0x73A` and `+0x75F`
set it to 1 and 0 (2061). The sample uses decimal selection opcodes
10, 12 and 14 at two, four and seven sites respectively. Neither scanned
archive uses opcode 16 in module 0:2. These are static call counts.
The scene tests check click edges, button motion, opacity, hit testing,
read history, voice timing, special-call gates and old settings records.

The SDK sample calls 1712–1715 at `SEEN5019+0x43D/456/46F/488`
and 1711 at `+0x4D8/6D7`. `SEEN8000+0x203` and `+0x224` use
2000 overloads 2 and 0 on D[0] through D[1999] and A[1999].
The scene tests exercise those operand shapes, including the return to
a previous selection. Other tests use hand-assembled commands and generated
PCM. The SDK sample does not exercise every row of this table.

The release run passed 72 library tests, 77 scene-state tests and five
rlvm suites with both environment variables set. The optional cursor test
uses the SDK's original `_mcur00.g00` with a two-frame test configuration.
It compares colour and monochrome pixels, pattern changes and wraparound.
An in-memory sink tests all eight primary formats, including changing
format during playback. The desktop backend converts these mixed frames
to the physical device rate. Its stream can remain active on devices that
cannot pause. No physical audio device was used in these tests.

Both the desktop player and
`game_launcher` passed release compilation checks. The added tests
exercise synthetic probes, command and bytecode dispatch, rendered pixels,
timer wrap, button state, menu return, display fit and a player slot
round trip with a retained graphics bank. No installed game was launched
for this validation.

The static disassembler decoded all 43 SDK scenes (20,450 elements).
Previously, 22 failed on selection syntax. The parser now consumes extra
line markers and joins quoted fragments, unquoted text and embedded
`###PRINT` expressions when the menu is shown. The 2005 archive also
decoded all 47 scenes (81,941 elements). Reproduce with the commands above
using each archive separately.

## Known gaps

* Loading a complete Windows scene or writing a Windows slot still
  requires the original call stack, presentation and subsystem layouts.
  A native save cannot be resumed by the player yet.
* The Max reference is a static comparison against one build. Special-call
  isolation covers local flags, names, replay, presentation and deferred
  actions. The SDK specifies one buffer. A second PUSH before POP fails and
  nested cancel and window-button callbacks are suppressed. Exact availability
  for every native overlay has not been verified.
  The player reports invalid dynamic-bank accesses as errors. Native warning
  dialogs and their continuation behavior may differ.
* The PCM tests cover samples, clip durations, mute groups, file-mode switching
  and replay history. Native mixer output has not been compared sample by
  sample. Voice-only text presentation remains unverified.
* The portable dialogs, hint text and system buttons use the engine UI.
  Host font selection is limited to loaded faces. Manual requests are
  forwarded to the host. Window appearance, OS input, hardware audio,
  drift timing and the ARD cursor artwork have not been matched on Windows.
* The portable MMX path uses bilinear sampling. Native integer rounding,
  randomized HIK sequences, per-window fade timing and physical monitor
  changes have not been compared with a running Windows player. Only
  non-debug script behavior is targeted. No native debugger or debug file
  dumps are provided. The audit does not certify all Max extensions.
* `InvokeDLL` (calls into an arbitrary native DLL) is not supported; the
  DLLs games are known to load are.
