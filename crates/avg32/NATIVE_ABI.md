# AVG32 scenario dispatch and saved script state

## Scope

Windows x86, Kanon, AVG3216M.EXE, mapped to revision 1613 by the existing
REGNAME detector. The local audit image has SHA-256
`825c9d2260cee9a91fdcfacd663e90e753d443281a993da389d8665bb42dac6f`.
This identifies the evidence only. The runtime never checks that digest.

The switch at VA 426CEE indexes a byte table at 429EFC and then a handler
table at 429E1C. Of 255 nonzero bytes, 166 reach the default 429C20 and
89 reach 55 distinct non-default destinations. Zero ends a script block
before that switch. Each of the 89 bytes has a branch in
[Scenario::decode](src/scenario.rs). Several bytes share a handler and
individual handlers have their own subcommands. This count establishes
dispatch coverage only. There is no additional syscall count here.

| Bytes (hex) | Rust path or operation | Evidence in this pass |
| --- | --- | --- |
| 01–06 | Message controls, font size | 06 consumes one compact value at 427476 and discards it |
| 08 | input_snapshot | 427480, 42F0F0, 404490. 01 calls an empty function. 10 samples up to 256 entries after a 10 ms pump. 11 clears the high-bit source before copying. Tested yield, bank end and key changes |
| 0B–0C, 0E, 10, 13 | Graphics load, animation, sound, value text, fade | Top-level dispatch |
| 15–19, 1B–1E, 20 | Conditions, transfers, shake, text colour, wait, returns | 429CCA writes scene, menu flag, group, row and block-relative PC. 427CCC pushes just the local return PC. 427BF6 releases a temporary scene on return. Tested local and nested returns |
| 1A | toggle_sub_text | 4279E4, 4267B0, 433400. Tested sub-window coordinates, one line and independent message buffer |
| 22–29 | Resume decode | All eight point directly to 426BA5, with no operands |
| 2C–31 | menu_command | See below |
| 37, 39, 3B–43, 49–51, 56–57 | variable | Shared entry 42806E |
| 58–59, 5B–61 | Choices, strings, bulk assignments, flags, system and names | Top-level dispatch |
| 63 | PDT capture and restore | 429154, 414A20, 414950. 01 replaces a capture, 02 consumes it, 10 discards it. 20 reads one destination and copies the visible client RGB at 4292D6. Pixel and next-instruction checks |
| 64–6A | Graphics, grid and text | 65 reaches 42C620, 414C60 and 4128B0. One selector and 18 values. Tested value/bit modes, tile pitch, RGB and mask preservation. Remaining graphics paths checked at dispatch level |
| 6C–70, 72–73 | Area, mouse, CG, window and system | 6F reads four scratch values at 42938E. Other paths checked at dispatch level |
| 74–76 | System menu, sound options, novel mode | 42998F and 418BF0. Tested disabling and re-enabling SYSCOM and raw item values. No evidence for 76:02/04/05 in this build |
| 7F, FE–FF | Diagnostic and text | 7F reads one diagnostic value at 429BD2. No native debug dialog emulation |

## Scenario menu

42ADE0 reads the scene header and selects a record. 42A2E0 runs the
scenario and 42AC84 applies the selected block's action list. Fresh entry
runs init then common. Return and restore run common without init. A normal
block end runs common again. The 42AD53 test runs the exit script for a
transfer below 1000 except 999 (end). Return uses 2000 and bypasses exit.
The synthetic test checks a wait in init, a change of main repetition,
a nested scene call, return to the interrupted PC and final common pass.
Script indices
are one-based. Each action contains an advance byte and a little-endian
destination with five bits each for group, row and repetition.

| Entry | Operation |
| --- | --- |
| 427D1E, 2C:01 | Set the main repetition for the scene |
| 427D54, 2D:01–04 | Hide or enable a group or row in the loaded header |
| 427DF4, 2E:01–02 | Set the top page or a group's page |
| 427E5C, 2F:01 | Set a row's current block |
| 427EAE, 30:01 | Write whether an action points at the next repetition of its own row |
| 427FCE, 31:01–02 | Clear a raw-zero-terminated list of scene IDs or the entire table |

4210C0 and 421330 write and read 64 records of 0x428 bytes starting at
slot +0x38. Each contains a scene number, occupied/retained bytes, main
and top page, 32 group pages and a 32 by 32 block matrix. The current
menu flag is at +0x34, group/row at +0x1437A/+0x1437E, PC at +0x14382,
and gosub stack at +0x1447A. The 1613 reader checks the selected block and
PC before applying live flags. A synthetic two-process test saves in a
submenu and again inside a nested scene, checks the actual slot bytes,
reloads both, and exercises a block-relative jump and an invalid saved block.

## 1613 command audit

The reference is the i386 Kanon AVG3216M.EXE with SHA-256
`825c9d2260cee9a91fdcfacd663e90e753d443281a993da389d8665bb42dac6f`.
1613 is the selected REGNAME profile. Addresses below are hexadecimal VAs.
The 426CEE dispatch uses 429EFC and 429E1C. Its 89 non-default opcode
bytes share 55 destinations. There is no separate syscall count here.

The subcommand sample covers 04 (5), 0C (14), 0E (42), 19 (10), 59 (8),
60 (15), 61 (12), 6C (9), 6D (5), 6E (5), 70 (8), 72 (10) and 73 (35).
All 178 now have explicit branches, up from 156. The 22 absent cases and
eight ineffective cases are listed below. The focused harnesses exercise
29 of them with observable state, pixels, host requests or the documented
instruction boundary. Only the unavailable-volume case was run for 60:10.
There is no successful Windows player differential in these counts.

| Cases in the original gap list | Native evidence and tested effect |
| --- | --- |
| 0C:11,13,17,19,1A | 402740, 4018A0, 401A90, 402220–402420. A maximum of 16 workers process one-shot, repeating and successor scenes. Lists end at a raw zero. 17/18/1A use scene, x, y triples. Tests cover moved pixels, malformed counts, successor frames and normal stop waiting through the current stream versus immediate stop. |
| 0E:13,14,3A | 41C340/41C360 transport CD or MCI music, excluding type 2. 41D8D0 calls 4044D0 which returns zero. 39 reads one value and 3A reads none. Neither stops a WAV. 36 stops channel zero, 37 the supplied channel and 38 all. |
| 0E:56,57,60–62 | 4191D0, 419000, 419080, 4190C0. AVI uses x, y, width, height, a second sound name and an extra value in 56/57. Tests cover virtual time pause, resume, close, pixel restoration, interruption and failure alignment. |
| 0E:70–73,78 | 41B260, 41B420, 41AFB0, 41ADE0. MPEG filename and four values. Red MPEG-1 program stream with MP2 audio exercises async, loop, blocking, cancellable and stop modes. |
| 19:10–13 | 4279A8–4279DF and 414F00. FF_MODE_MENU and script fast-forward are independent. Mouse release cancels skip. |
| 60:01 | 428D27 and 420EA0. Flush the global header without replacing either nested slot. Test reads variable 1000 from persisted bytes. |
| 60:10,11,14,15 | 425EF0, 417D3C, 41A090, 41A170 and 428FC1. Drive configuration, single-disc track count including data tracks, MMSSFF conversion, invalid track and truncated image. A missing serial leaves the destination intact with a diagnostic. |
| 61:30,31 | 420B50 and 420B90 request IME open and close separately from owning text input. |
| 6C:01 | 404188 reads and discards one compact value. A following assignment detects a lost operand boundary. |

The other 13 explicitly mapped cases are 0C:10,12,16,18,20,21,24,25,30,
0E:22,39,51 and 73:30. This gives 42 cases with scoped assertions.
The remaining 136 include the unavailable serial and cases outside this
assertion list. No complete behavioral count follows from source dispatch.
The 402EA0 voice index and 402F30 slot selector were checked with two
synthetic mouth tracks, least significant bit first at 92 ms per bit.
429944 keeps only 1 or 2 for the mode query.

The separate picture group 0B is outside the 178. At 42C620 the ordinary
1613 load path reads a name even for 13. Only 10 takes a destination PDT.
01/02 do not record a redraw, 03/04 append, and 05/06 clear before
recording. The load yields for 10 ms. 42C0E0 also joins animations and
clears history for 22. The stop mode comes from ANMMULTI_STOP_KILL.
422360, 422490 and 422380 implement clear, pop, padding (999) and count
for 30–33 with a 32-entry limit. 42C3A0 uses an independent snapshot
and history depth for 50/52/54, with AA/AC records read back by 421330.
Tests cover timing, selector boundaries, negative and large counts,
overlay pixels and restore. No original save containing AA/AC was compared.

## Reproduction and limits

The release desktop-player and game_launcher check passed. The 72 passing
tests include 36 library, one NLS, 34 synthetic-suite and one game test.
Two child processes inside the restart test count once. Two opt-in
synthetic-suite tests inspect the executable tables and 82 installed
scenario headers. All 82 have one main script, empty preambles and no
two-level menu. The menu scenarios are hand-assembled TPC32. The library
CD decoder test uses generated raw PCM sectors, independent of Kanon.

From the workspace root, point GAME at the read-only installation.

```sh
tmp=$(mktemp -d)
export AVG32_MPG_TEST="$tmp/test.mpg"
ffmpeg -loglevel error -f lavfi -i "color=c=red:size=64x64:rate=25" \
  -f lavfi -i "sine=frequency=440:sample_rate=44100" -t 0.4 \
  -c:v mpeg1video -c:a mp2 -f mpeg "$AVG32_MPG_TEST"
mkdir -p "$tmp/disc/game" "$tmp/saves" "$tmp/shots"
python3 - "$tmp/disc/game" <<'PY'
import sys
from pathlib import Path
p = Path(sys.argv[1])
(p/'t.ccd').write_text('[Entry 0]\nPoint=0x01\nControl=0x04\nPLBA=0\n[Entry 1]\nPoint=0x02\nControl=0x00\nPLBA=1\n[Entry 2]\nPoint=0xA2\nControl=0x00\nPLBA=3\n')
(p/'t.img').write_bytes(bytes(2352) + b'\x01\x00' * 2352)
PY
cargo check --release --locked -p avg32 --features desktop-player --all-targets -p game_launcher
AVG32_DATA_ROOT="$GAME" AVG32_GAME_ROOT="$tmp/disc/game" \
  cargo test --release --locked -p avg32 --lib --test synthetic --test nls -- --include-ignored --nocapture
TMPDIR="$tmp" AVG32_GAME_ROOT="$GAME" AVG32_TEST_SEEN=50 AVG32_NO_AUDIO=1 \
  cargo test --release --locked -p avg32 --test game -- --nocapture
AVG32_NO_AUDIO=1 AVG32_SAVE_DIR="$tmp/saves" cargo run --release --locked -p avg32 --bin avg32_probe -- \
  "$GAME" --frames 1800 --click-every 24 --every 300 --shots "$tmp/shots"
```

The normal probe reached the Kanon prologue at SEEN050 +0x525 after
1,800 virtual frames. The separate save/load test jumps to scene 50,
saves and loads in the same engine and checks the backlog and nonblack
output. The nested-menu harness restarts in separate processes.

The Windows volume query uses GetVolumeInformationW for a local BGM
directory under the game root. The Windows directory fallback and successful
serial query were not run on macOS. CCD/IMG is a file-backed TOC, with no
physical drive tested. The Kira mock backend checked the playback cursor.
The desktop IME path was compiled. Real audio output, live IME, physical
key repeat, arbitrary movie codecs and original player save exchange
remain unverified. Scene transfers inside header scripts stop with a
diagnostic. Saves there have not been validated. Other profiles including
1604, 1704, 1713 and 1714 need separate evidence. The AIR update is a
delta with no matching base installation here.
