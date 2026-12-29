# Stern SPIKE 1 startup

The Rust path runs the ARM Linux program through its first node-bus write on
Ghostbusters LE. It schedules guest threads, decodes DMD frames and accepts
stereo DAC writes. The serial board protocol and its connection to playfield
switches, coils and lamps are still missing. Gameplay remains unavailable.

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
program. Use `--verify` to stream every file through its CRC check and
`--trace` to log syscalls except high-frequency scheduler yields. The probe
allows three seconds of virtual time at 400 MHz, including idle time.
An unsupported device, syscall, fault or budget stop returns a nonzero exit.
The last audio buffer can hold a second of samples. Check for nonzero PCM
and lit DMD dots separately from the transfer counts.

## Guest environment

- The ARM interpreter charges a cycle per instruction. Each runnable thread
  gets up to 200,000 cycles. TLS, signal masks, sleep, futex waits and poll
  deadlines follow the thread across calls to `Process::run`. The RTC uses a
  fixed initial epoch for repeatable runs. This is an instruction budget,
  not a cycle-accurate model of the CPU.
- The guest can see the manifest under `/games/<folder>`, virtual devices and
  in-memory files under `/data` and `/tmp`. Writable files share a 32 MiB
  limit. Files and I²C EEPROM contents reset at the next cold boot. Guest
  paths never resolve against the host filesystem.
- The read-only file window starts at `0x20000000`. The cache holds up to
  256 pages of 4 KiB. Members over 8 MiB need the ZIP stored method for
  random access, as produced by the importer. The player still needs room
  for the original ZIP. Only the full audit verifies every asset CRC.
- GPIO setup and scheduling hints follow the reference's permissive behavior.
  CPU-board input levels can be supplied with `set_cpu_inputs`. No physical
  cabinet is attached. Serial setup is available, but a payload stops with
  `UnsupportedDevice` until the corresponding device model is implemented.

## Regression checks

```powershell
cargo test -p vpw-spike1
$env:VPW_GBUST_117H = (Resolve-Path gbust_117h.zip).Path
cargo test -p vpw-spike1 --test ghostbusters -- --ignored
cargo check -p vpw-player --target wasm32-unknown-unknown
```

The player limits the startup check to 10 ms of virtual time. To exercise
the full probe through a table script on a native host, run the following
in a separate PowerShell session without `VPW_PINMAME_DLL`. Expect an init
failure with the last device and counters in the report's messages.

```powershell
$env:VPW_SPIKE1_PROBE = '1'
cargo run -p vpw-game --example corpus_probe -- table.vpx web/src/scripts 28 . --physics-profile 10.9 --autoplay 1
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
