# Stern SPIKE 1 startup

The Rust path covers firmware validation and early ARM Linux startup. A successful
import or ELF load does not mean the machine is running. The player reports that
distinction until the scheduler, devices, displays and audio are connected.

The reference is [PinMAME a979b50](https://github.com/vpinball/pinmame/tree/a979b50/src/spike1)
and its [driver](https://github.com/vpinball/pinmame/blob/a979b50/src/wpc/spike1.c).
The cabinet script comes from [Visual Pinball 8e216d8c](https://github.com/vpinball/vpinball/blob/8e216d8c/src/scripts/spike1.vbs).
The ARM interpreter is isolated from the existing ARM7 sound board.

## Local firmware

Use a complete standalone set. The current manifests cover Ghostbusters LE
1.17.0 (`gbust_117h`) and Primus 1.03.0 (`primus_103`). Ghostbusters Pro uses
a different program. Keep the VPX table, optional Nixie layout and firmware
distinct. The firmware importer accepts plain, uncompressed SPKS entries and
does not execute the system installer.

Run from the workspace root with your own files. The output ZIP must not exist.

```powershell
cargo run -p vpw-spike1 --example spike1_import -- Ghostbusters_le-1_17_0.spk gbust_117h.zip
cargo run -p vpw-spike1 --example spike1_probe -- gbust_117h.zip --verify
```

The probe checks file names, sizes and directory CRCs before loading the
program. Use `--verify` to stream every file through its CRC check. A probe
stops after ten million instructions or on a guest exit, fault or unimplemented
call. A nonzero exit is expected at an unfinished part of the emulation.
The loader does not unpack the asset image into a second buffer. The web
player still needs room for the original ZIP.

## Regression checks

```powershell
cargo test -p vpw-spike1
$env:VPW_GBUST_117H = (Resolve-Path gbust_117h.zip).Path
cargo test -p vpw-spike1 --test ghostbusters -- --ignored
cargo check -p vpw-player --target wasm32-unknown-unknown
```

For a separate comparison on Windows x64, use a SPIKE-enabled build of
libpinmame matching the ABI in `vpw-game/src/controller/pinmame.rs`. Set
`VPW_PINMAME_DLL` only in the process running the native probe.

```powershell
$env:VPW_PINMAME_DLL = (Resolve-Path pinmame64.dll).Path
cargo run -p vpw-game --example corpus_probe -- table.vpx web/src/scripts 28 . --physics-profile 10.9 --autoplay 1
```

Check the loaded set, first trough pulse, ball motion, upper playfield
crossing and script errors independently. The native backend uses PinMAME
for the board and the Rust engine for the table. A launched ball does not
validate a complete game, audio, or the secondary LCD.
