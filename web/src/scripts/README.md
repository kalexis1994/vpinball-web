# Visual Pinball's script library

This is the script library shipped by the player. The upstream
[Visual Pinball](https://github.com/vpinball/vpinball) checkout now stores it
under `src/scripts`. The bundled `core.vbs` follows VPX revision `8e216d8c`
(driver 3.62). The local `wpc.vbs` handles empty switch defaults for T2
and other WPC games. Keep those defaults when refreshing machine scripts.

Run `cargo test -p vpw-vbscript --test core_callbacks --test byref` for
the timer, switch pulses, coil and GI callbacks, and argument binding.
The callback tests use the bundled script directly and need no ROMs.

They are here because a table's script is **not self-contained**: it opens by
pulling in `core.vbs` and the library for its machine — `s11.vbs` for a Williams
System 11, `sam.vbs` for a Stern SAM — by name, at run time, through Visual
Pinball's `GetTextFile`. In Visual Pinball those are files in a Scripts folder
next to the tables. There is no folder in a browser, so they are bundled and
handed to the player before any table is loaded (see `web/src/lib/player.ts`).

Without them a table loads and a ball rolls around, and nothing scores.

Compare both directories before refreshing. Run the same VPX corpus with
`tools/table_corpus.py` and `--scripts ../vpinball/src/scripts`, then with
`--scripts web/src/scripts`. Check the ROM state during start and play,
especially the switch defaults in `wpc.vbs`, before replacing any files.
