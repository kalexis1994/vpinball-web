//! The bridge between a table's script and the machine's ROM.
//!
//! On a ROM table, the table's VBScript is not the game. The game is a program
//! burned into a chip in 1987, and the script is a switchboard: it reports
//! every switch the ball closes to the board, and copies back whatever the
//! board does with its lamps and its solenoids. F-14's script is eleven hundred
//! lines and almost none of it is rules — the rules are in `f14_u26.l1`.
//!
//! `vpw-s11` already emulates that board: three CPUs, six PIAs, the switch and
//! lamp matrices, the solenoids and the displays. What was missing was this —
//! the object the script calls `Controller`.
//!
//! # What the script expects
//!
//! ```vbscript
//! Set Controller = CreateObject("VPinMAME.Controller")
//! Controller.GameName = "f14_l1"
//! Controller.Run
//! ...
//! Controller.Switch(16) = 1          ' the ball crossed a rollover
//! For Each x In Controller.ChangedLamps  ' and what came back
//! ```
//!
//! `ChangedLamps` and `ChangedSolenoids` are the interesting half: they return
//! a two-dimensional array of `(number, state)` for everything that changed
//! **since the last time they were read**, and reading them clears the record.
//! A table polls them from a timer, twenty or sixty times a second. Getting the
//! "since last read" part wrong is how a port ends up with lamps that latch on
//! and never go off.
//!
//! # Where it departs from the original
//!
//! VPinMAME runs the emulated CPU on its own thread and the table polls
//! whatever state it has reached. Here it is stepped from the game loop, one
//! millisecond of board time per millisecond of table time, so the whole thing
//! stays deterministic: same inputs, same game, every time. That is worth more
//! than the parallelism on a machine that has to run the physics anyway, and it
//! is the only way the ROM can take part in a reproducible test.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use vpw_s11::System11;
use vpw_vbscript::error::{Error as VbError, Result as VbResult};
use vpw_vbscript::object::Object;
use vpw_vbscript::value::{Array, Value};

/// Where the ROM images come from.
///
/// A `.vpx` does not contain them — they are the machine's copyrighted
/// firmware and are shipped separately, as a zip named after the set. The host
/// is asked for the zip's bytes by name, which is the same shape as
/// [`crate::ScriptLibrary`] and for the same reason: in a browser there is no
/// directory to look in.
pub trait RomSource {
    /// The bytes of `<set>.zip`, or `None` if it is not available.
    fn read(&self, set: &str) -> Option<Vec<u8>>;

    /// Optional random access for large sets. The machine owns the reader
    /// until shutdown, so a host can serve pages without copying the ZIP.
    fn open_archive(&self, _set: &str) -> Option<Box<dyn RomArchive>> {
        None
    }

    /// The machine's saved settings, audits and high scores, if there are any.
    ///
    /// This lives next to the ROM because it belongs to the same thing — the
    /// machine, not the table — and because a host that can find one can find
    /// the other. Answering `None` gives the player a factory machine.
    fn cmos(&self, _set: &str) -> Option<Vec<u8>> {
        None
    }
}

pub trait RomArchive: std::io::Read + std::io::Seek {}
impl<T: std::io::Read + std::io::Seek> RomArchive for T {}

/// The 1.4H Coin Play clone stops at U22 with standard boot diagnostics.
/// Prefer the compatible arcade parent when supplied. Keep the actual set
/// name for firmware validation, saved settings and host diagnostics.
fn resolve_table_rom<'a>(roms: &dyn RomSource, requested: &'a str) -> Option<(&'a str, Vec<u8>)> {
    if requested.eq_ignore_ascii_case("tom_14hb") {
        if let Some(zip) = roms.read("tom_13") {
            log::info!("Using Theatre of Magic arcade firmware tom_13 for {requested}");
            return Some(("tom_13", zip));
        }
        log::warn!("Theatre of Magic 1.4H may stop at U22. Supply tom_13.zip for arcade play.");
    }
    roms.read(requested).map(|zip| (requested, zip))
}

/// A ROM source that has nothing. A table using it plays without its rules.
pub struct NoRoms;

impl RomSource for NoRoms {
    fn read(&self, _set: &str) -> Option<Vec<u8>> {
        None
    }
}

/// A ROM source backed by a directory on disk. Not available on wasm.
#[cfg(not(target_arch = "wasm32"))]
pub struct RomDir(pub std::path::PathBuf);

#[cfg(not(target_arch = "wasm32"))]
impl RomSource for RomDir {
    fn read(&self, set: &str) -> Option<Vec<u8>> {
        std::fs::read(self.0.join(format!("{set}.zip"))).ok()
    }

    /// `<set>.nv`, the same name VPinMAME saves it under.
    fn cmos(&self, set: &str) -> Option<Vec<u8>> {
        std::fs::read(self.0.join(format!("{set}.nv"))).ok()
    }
}

/// How many lamps a System 11 has: an eight by eight matrix.
/// The most lamps any board here drives.
///
/// A System 11 has sixty-four; a Whitestar has a hundred and twenty-eight, in
/// sixteen columns rather than eight.
const LAMPS: usize = 128;
const MAX_LAMPS: usize = 165; // Ghostbusters LE, including the RGB channels.

/// How many display digits a table can ask about.
///
/// Sixty-four is the width of the low mask a script passes to `ChangedLEDs`.
/// A System 11 fills at most thirty-two of them — two rows of sixteen — and the
/// rest never change, which is the same answer the original gives.
const SEGMENTS: usize = 64;

/// Every solenoid number a script is told about, in order.
///
/// Keep the optional System 11 overlay separate from other board mappings.
fn solenoid_numbers(system_11: bool) -> impl Iterator<Item = u8> {
    (1..=SOLENOIDS as u8)
        .chain(AUX_SOLENOIDS)
        .chain(vpw_s11::SOUND_OVERLAY_OUTPUTS.filter(move |_| system_11))
        .chain(FLIPPER_SOLENOIDS)
}

/// Whitestar expander outputs and the four upper Fliptronics coils.
const AUX_SOLENOIDS: std::ops::RangeInclusive<u8> = 33..=36;
const TRACKED_SOLENOIDS: usize = SOLENOIDS + 4 + 5 + 4 + 22;

/// The flipper solenoids, which come after the driver outputs.
const FLIPPER_SOLENOIDS: std::ops::RangeInclusive<u8> = 45..=48;

/// How many solenoid outputs it has.
///
/// Thirty-two, and the last eight are not extra hardware: 1-8 come from the
/// `$2200` latch, 9-16 from PIA 0's port B, 17-22 are the special ones driven
/// off the PIAs' control lines or straight from a switch, 23 says a game is in
/// progress, and 25-32 are those same first eight drivers seen through the
/// A/C mux relay. See [`vpw_s11::io::Solenoids`].
const SOLENOIDS: usize = vpw_s11::io::SOLENOID_COUNT;

/// The number the script knows the `i`th lamp by.
///
/// **Straight through from 1**, not by column and row. Which of the two it is
/// depends on the machine, and PinMAME settles it per driver: the number comes
/// out of `coreData->m2lamp` (`vpintf.c:96`). WPC installs its own
/// (`wpc_m2sw`, `wpc.c:187`) and gets `col*10 + row + 1`, the familiar 11 to 88
/// with gaps. A System 11 installs nothing, so it keeps the default the core
/// machine driver puts there (`core.c:3997`), which is `core_m2swSeq`:
///
/// ```text
/// int core_m2swSeq(int col, int row) { return col*8+row-7; }   // core.c:2109
/// ```
///
/// with a one-based column — that is, `i + 1`. F-14's own script agrees: it
/// fades `l1` through `l64` by those numbers and knows nothing of 11-88.
///
/// Using the WPC formula here cost the table both ends at once. The board's own
/// lookup only answers for 1 to 64 ([`vpw_s11::matrix_position`]), so the last
/// two columns —numbers 71 to 88— asked about a lamp that does not exist, came
/// back dark every time, and therefore never *changed*: sixteen bulbs the
/// script was never told about. The other forty-eight were reported under a
/// number belonging to a different bulb, and nothing under 11 was ever reported
/// at all.
fn lamp_number(i: usize) -> u8 {
    i as u8 + 1
}

/// The emulated machine, and what the script has seen of it.
/// The machine's board, whichever kind of machine it is.
///
/// Two families so far, and they have less in common than the shape of this
/// enum suggests. A System 11 talks to the world through PIAs and drives a
/// segment display; a Whitestar has no PIAs at all, twice the lamps, and a dot
/// matrix on a board of its own. What they share is what a table's script asks
/// for — lamps, switches, coils — so that is what this offers and the rest
/// answers for the family that has it.
/// The one button behind a System 80's coin door, `swTest` (`sys80.vbs:23`).
///
/// A number in the ordinary switch matrix, because that is where its whole
/// coin door lives: unlike a System 11, nothing on this board is wired
/// straight to the CPU. There is no second button — a System 80 is set up by
/// holding this one and watching the display, so the player's *advance* key
/// has nothing to press.
const GTS80_SELF_TEST: i32 = 7;

enum Hardware {
    Spike1(Box<spike1::Board>),
    Sam(Box<vpw_at91::sam::Sam>),
    #[cfg(all(windows, target_arch = "x86_64"))]
    Pinmame(Box<pinmame::Board>),
    Wpc(Box<vpw_wpc::Wpc>),
    S11(Box<System11>),
    Whitestar(Box<vpw_ws::Whitestar>),
    /// Gottlieb's System 80: a 6502 and three RIOTs. See [`vpw_gts80`].
    Gts80(Box<vpw_gts80::Board>),
}

impl Hardware {
    fn spike1_lamps(&self) -> Option<usize> {
        if let Self::Spike1(b) = self {
            return Some(b.game.lamps);
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        if let Self::Pinmame(b) = self {
            return b.spike1.map(|game| game.lamps);
        }
        None
    }

    fn run_seconds(&mut self, seconds: f64) {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(b) => b.advance(seconds),
            Self::Spike1(b) => b.advance(seconds),
            Self::Sam(b) => b.run_seconds(seconds),
            Self::Wpc(b) => {
                b.run_seconds(seconds);
            }
            Self::S11(b) => {
                b.run_seconds(seconds);
            }
            Self::Whitestar(b) => {
                b.run_seconds(seconds);
            }
            Self::Gts80(b) => b.run_seconds(seconds),
        }
    }

    fn drain_audio(&mut self) -> Vec<f32> {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(_) => Vec::new(),
            Self::Spike1(b) => b
                .stereo(vpw_s11::DEFAULT_AUDIO_RATE)
                .into_iter()
                .map(|[l, r]| (l + r) * 0.5)
                .collect(),
            Self::Sam(board) => board
                .take_stereo()
                .into_iter()
                .map(|[left, right]| (left + right) * 0.5)
                .collect(),
            Self::Wpc(b) => {
                if let Some(board) = &mut b.bus.asic.wpcs {
                    return board.take_audio();
                }
                b.bus.asic.dcs.as_mut().map_or_else(Vec::new, |board| {
                    board.take_audio_at(vpw_s11::DEFAULT_AUDIO_RATE)
                })
            }
            Self::S11(b) => b.drain_audio(),
            // The Whitestar's sound board is a processor of its own, running
            // its own firmware out of the game's ROMs, and its output comes
            // out at its rate rather than ours. See [`vpw_ws::sound`].
            Self::Whitestar(b) => b.take_audio_at(vpw_s11::DEFAULT_AUDIO_RATE),
            Self::Gts80(b) => b.take_audio_at(vpw_s11::DEFAULT_AUDIO_RATE),
        }
    }

    fn sound_stats(&self) -> (bool, u64) {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(_) => (false, 0),
            Self::Spike1(b) => (true, b.samples),
            Self::Sam(board) => (true, board.audio_stats().written),
            Self::Wpc(b) if let Some(board) = &b.bus.asic.wpcs => (true, board.produced),
            Self::Wpc(b) => b
                .bus
                .asic
                .dcs
                .as_ref()
                .map_or((false, 0), |board| (true, board.audio_stats().samples)),
            Self::S11(b) if b.sound.is_some() || b.sound_cs.is_some() || b.de2s.is_some() => {
                (true, b.audio_frames)
            }
            Self::S11(_) => (false, 0),
            Self::Whitestar(b) => b.sound_stats(),
            Self::Gts80(b) => b.sound_stats(),
        }
    }

    fn cmos(&self) -> Vec<u8> {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(_) => Vec::new(),
            Self::Spike1(_) => Vec::new(),
            Self::Sam(b) => b.nvram().to_vec(),
            Self::Wpc(b) => b.bus.nvram().to_vec(),
            Self::S11(b) => b.cmos().to_vec(),
            Self::Whitestar(b) => b.board.ram().to_vec(),
            Self::Gts80(b) => b.cmos().to_vec(),
        }
    }

    fn lamp_lit(&self, number: u8) -> bool {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(b) => b.lamp(number),
            Self::Spike1(b) => b.lamp(number) != 0,
            Self::Sam(b) => b.outputs().lamp(number),
            Self::Wpc(b) => b.lamp_lit(number),
            Self::S11(b) => b.lamp_lit(number),
            Self::Whitestar(b) => b.board.lamps.is_lit(number),
            Self::Gts80(b) => b.mem.io.lamp_lit(usize::from(number)),
        }
    }

    fn lamp_level(&self, number: u8) -> f32 {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(b) => b.lamp_level(number),
            Self::Spike1(b) => f32::from(b.lamp(number)) / 255.,
            Self::Sam(b) => u8::from(b.outputs().lamp(number)) as f32,
            Self::Wpc(b) => u8::from(b.lamp_lit(number)) as f32,
            Self::S11(b) => b.board.lamps.level(number),
            // No filament model here yet. System 11's is worth bringing over —
            // the original oversamples a Whitestar's lamps twice a frame
            // *because of* Lord of the Rings, whose modes flicker their lamps
            // as part of the artwork.
            Self::Whitestar(b) => f32::from(u8::from(b.board.lamps.is_lit(number))),
            // A System 80's lamps are latched rather than strobed, so there is
            // nothing to smooth: what the latch holds is what is on.
            Self::Gts80(b) => f32::from(u8::from(b.mem.io.lamp_lit(usize::from(number)))),
        }
    }

    /// Whether a switch is closed, by the number the script uses.
    ///
    /// The number is signed because the two families disagree about what a
    /// negative one means, and each answers for itself. See [`Hardware::door`].
    fn switch_closed(&self, number: i32) -> bool {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(b) => b.switch(number),
            Self::Spike1(b) => b.switch(number),
            Self::Sam(b) => b.switches().closed(number),
            Self::Wpc(b) => u8::try_from(number).is_ok_and(|n| b.bus.asic.switch_closed(n)),
            Self::S11(b) => u8::try_from(number).is_ok_and(|n| b.switch_closed(n)),
            Self::Whitestar(b) => b.board.switches.is_closed(number),
            Self::Gts80(b) => b.mem.io.switch_closed(number),
        }
    }

    fn set_switch(&mut self, number: i32, closed: bool) -> bool {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(b) => b.set(number, closed),
            Self::Spike1(b) => b.set(number, closed),
            Self::Sam(b) => b.set_switch(number, closed),
            Self::Wpc(b) => u8::try_from(number).is_ok_and(|n| b.set_switch(n, closed)),
            Self::S11(b) => u8::try_from(number).is_ok_and(|n| b.set_switch(n, closed)),
            Self::Whitestar(b) => b.board.switches.set(number, closed),
            Self::Gts80(b) => {
                b.mem.io.set_switch(number, closed);
                true
            }
        }
    }

    /// Whether this family reads a negative switch number as a coin-door
    /// button of its own rather than as part of its matrix.
    ///
    /// A System 11 does: VPinMAME gives its four door buttons the numbers -7
    /// to -4 because they are wired straight to the CPU board and have no
    /// place in the matrix at all. See [`Door`].
    ///
    /// A Whitestar does **not**, and treating it as if it did is how its coin
    /// door came to do nothing. Its numbering is `core_swSeq2m(n) = n + 7`
    /// (`core.c:2108`), which is a plain offset: switches 0, -1, -2 and -3 are
    /// the black, green and red buttons and the memory protect switch
    /// (`se.h:70`), and they land in matrix column 0 like any other switch.
    /// There is nothing special to route them to, and -7 to -4 are not buttons
    /// on this board.
    fn door(&self, number: i32) -> Option<Door> {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(_) => None,
            Self::Spike1(_) => None,
            Self::Sam(_) => None,
            Self::Wpc(_) => None,
            Self::S11(_) => Door::of(number),
            Self::Whitestar(_) => None,
            // A System 80 numbers its switches by position — 34 is column 3,
            // row 4 — and its coin door is column 0 of that same matrix. There
            // is nothing off to the side to route to.
            Self::Gts80(_) => None,
        }
    }

    fn solenoids_active(&self) -> u32 {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(b) => (1..=32).fold(0, |s, n| s | ((b.coil(n) as u32) << (n - 1))),
            Self::Spike1(b) => {
                (1..=32).fold(0, |bits, n| bits | (u32::from(b.level(n) != 0) << (n - 1)))
            }
            Self::Sam(b) => b.outputs().coils,
            Self::Wpc(b) => b.bus.solenoids(),
            Self::S11(b) => b.solenoids_active(),
            Self::Whitestar(b) => b.board.solenoids.live(),
            Self::Gts80(b) => u32::from(b.mem.io.live),
        }
    }

    fn solenoid_fired(&self, number: u8) -> bool {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(b) => b.coil(number),
            Self::Spike1(b) => b.level(number) != 0,
            Self::Sam(b) => b.coil(number),
            Self::Wpc(b) => b.bus.solenoid_fired(number),
            Self::S11(b) => b.solenoid_fired(number),
            Self::Whitestar(b) => b.board.solenoids.is_on(number),
            Self::Gts80(b) => b.mem.io.solenoid_on(number),
        }
    }

    /// The two buttons behind the coin door, which every family has and each
    /// wires its own way.
    fn diagnostic_up(&self) -> bool {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(b) => b.switch(b.diagnostic_switches().0),
            Self::Spike1(b) => b.switch(110),
            Self::Sam(b) => b.switches().closed(-1),
            Self::Wpc(b) => b.bus.asic.switch_closed(7),
            Self::S11(b) => b.board.diagnostic_up,
            // A Whitestar's are switches with numbers, not board inputs of
            // their own. See [`Hardware::set_diagnostic_up`].
            Self::Whitestar(b) => b.board.switches.is_closed(vpw_ws::io::SW_RED),
            // And a System 80's is a number in its ordinary matrix.
            Self::Gts80(b) => b.mem.io.switch_closed(GTS80_SELF_TEST),
        }
    }

    fn diagnostic_advance(&self) -> bool {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(b) => b.switch(b.diagnostic_switches().1),
            Self::Spike1(b) => b.switch(111),
            Self::Sam(b) => b.switches().closed(0),
            Self::Wpc(b) => b.bus.asic.switch_closed(8),
            Self::S11(b) => b.board.diagnostic_advance,
            Self::Whitestar(b) => b.board.switches.is_closed(vpw_ws::io::SW_BLACK),
            // Nothing to press: see [`GTS80_SELF_TEST`].
            Self::Gts80(_) => false,
        }
    }

    /// The button a player uses to change a setting, which on each family is
    /// the one next to the display.
    ///
    /// On a Whitestar that is the **red Volume button**, which its scripts call
    /// switch -2 (`sega.vbs:27`) and which lands in matrix column 0 at bit 5,
    /// where `dedswitch_r` reads it (`se.c:639`):
    ///
    /// ```text
    /// D0 left flipper   D1 left EOS    D2 right flipper  D3 right EOS
    /// D4 unused         D5 Volume      D6 Service Credit D7 Begin Test
    /// ```
    fn set_diagnostic_up(&mut self, closed: bool) {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(b) => {
                b.set(b.diagnostic_switches().0, closed);
            }
            Self::Spike1(b) => {
                b.set(110, closed);
            }
            Self::Sam(b) => {
                b.set_switch(-1, closed);
            }
            Self::Wpc(b) => {
                b.set_switch(7, closed);
            }
            Self::S11(b) => b.set_diagnostic_up(closed),
            Self::Whitestar(b) => {
                b.board.switches.set(vpw_ws::io::SW_RED, closed);
            }
            Self::Gts80(b) => b.mem.io.set_switch(GTS80_SELF_TEST, closed),
        }
    }

    /// The button that walks a service menu on. On a Whitestar that is the
    /// **black Begin Test button**, switch 0. See
    /// [`Hardware::set_diagnostic_up`] for the layout.
    fn set_diagnostic_advance(&mut self, closed: bool) {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(b) => {
                b.set(b.diagnostic_switches().1, closed);
            }
            Self::Spike1(b) => {
                b.set(111, closed);
            }
            Self::Sam(b) => {
                b.set_switch(0, closed);
            }
            Self::Wpc(b) => {
                b.set_switch(8, closed);
            }
            Self::S11(b) => b.set_diagnostic_advance(closed),
            Self::Whitestar(b) => {
                b.board.switches.set(vpw_ws::io::SW_BLACK, closed);
            }
            Self::Gts80(_) => {}
        }
    }

    /// The general illumination, as a level from zero to one per string.
    ///
    /// One string on a Whitestar (`se.c:314` sets `nGI = 1`), driven by bit 0
    /// of the strobe latch at `$200b` — the GI relay. A System 11 runs its
    /// general illumination off the same lamp hardware and has nothing separate
    /// to report.
    fn gi(&self) -> Vec<f32> {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(b) => b.gi(),
            Self::Spike1(_) => Vec::new(),
            Self::Sam(b) => vec![u8::from(b.outputs().gi) as f32],
            Self::Wpc(b) => (0..5)
                .map(|i| ((b.bus.asic.register(vpw_wpc::registers::GILAMPS) >> i) & 1) as f32)
                .collect(),
            Self::S11(_) => Vec::new(),
            Self::Whitestar(b) => vec![f32::from(u8::from(b.board.gi_relay))],
            // A System 80's general illumination is not switched: it is on
            // whenever the machine is.
            Self::Gts80(_) => Vec::new(),
        }
    }

    /// The dot matrix, one byte per dot from 0 to 255, if there is one.
    fn dmd(&self) -> Option<Vec<u8>> {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(b) => Some(b.dmd()),
            Self::Spike1(b) => Some(b.process.dmd().iter().map(|level| level * 17).collect()),
            Self::Sam(b) => Some(b.dmd()),
            Self::Wpc(b) => Some(b.bus.dmd.luminance()),
            Self::S11(_) => None,
            // The filtered picture, not the raw pair of bits: a viewer wants
            // what the eye sees. See `vpw_ws::dmd::Pwm`.
            Self::Whitestar(b) => b.dmd_luminance().map(<[u8]>::to_vec),
            Self::Gts80(_) => None,
        }
    }

    fn segments(&self) -> Vec<u16> {
        match self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            Self::Pinmame(_) => Vec::new(),
            Self::Spike1(_) => Vec::new(),
            Self::Sam(_) => Vec::new(),
            Self::Wpc(_) => Vec::new(),
            Self::S11(b) => b.segments(),
            Self::Gts80(b) => b.segments(),
            // A Whitestar's score is a dot matrix driven by a second processor,
            // which is not here. An empty answer is the honest one: the script
            // asks what changed and nothing has.
            Self::Whitestar(_) => Vec::new(),
        }
    }
}

pub struct Machine {
    mechanisms: RefCell<mech::Mechanisms>,
    board: RefCell<Hardware>,
    /// The set that is loaded, once one is.
    /// The set that is loaded. Only its name is ever wanted, and the two
    /// families describe a game with different types, so the name is what is
    /// kept.
    game: RefCell<Option<String>>,
    running: Cell<bool>,
    /// What the lamps and solenoids looked like when the script last asked.
    /// The difference against the board is what `ChangedLamps` reports.
    seen_lamps: RefCell<[u8; MAX_LAMPS]>,
    /// The segments each display digit had the last time the script asked. See
    /// [`Machine::changed_leds`].
    seen_segments: RefCell<[u16; SEGMENTS]>,
    seen_solenoids: RefCell<[u8; TRACKED_SOLENOIDS]>,
    /// What the general illumination looked like when the script last asked.
    seen_gi: RefCell<Vec<u8>>,
    /// Board time owed, in seconds. The board runs at 1 MHz and the game loop
    /// hands it a millisecond at a time.
    owed: Cell<f64>,
}

mod mech;
#[cfg(all(windows, target_arch = "x86_64"))]
mod pinmame;
mod spike1;

impl Machine {
    pub fn new() -> Self {
        Self {
            board: RefCell::new(Hardware::S11(Box::new(System11::new()))),
            game: RefCell::new(None),
            running: Cell::new(false),
            seen_lamps: RefCell::new([0; MAX_LAMPS]),
            seen_segments: RefCell::new([0; SEGMENTS]),
            seen_solenoids: RefCell::new([0; TRACKED_SOLENOIDS]),
            seen_gi: RefCell::new(Vec::new()),
            mechanisms: RefCell::default(),
            owed: Cell::new(0.0),
        }
    }

    /// Whether a ROM is loaded and running.
    pub fn is_running(&self) -> bool {
        if let Hardware::Spike1(board) = &*self.board.borrow() {
            return board.stopped.is_none();
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        if let Hardware::Pinmame(board) = &*self.board.borrow() {
            return !board.stalled;
        }
        self.running.get()
    }

    pub fn uses_spike1(&self) -> bool {
        matches!(*self.board.borrow(), Hardware::Spike1(_))
    }

    /// PinMAME spike1.c exposes the four score drums and credit drum as
    /// mechs 0..4. Sample their actual travel between script digit changes.
    pub(crate) fn score_reel_steps(&self) -> Option<[u16; 5]> {
        let board = self.board.borrow();
        let Hardware::Spike1(board) = &*board else {
            return None;
        };
        matches!(board.game.folder, "WN" | "primus" | "can_crusher")
            .then(|| std::array::from_fn(|index| board.process.motor_position(index) as u16))
    }

    /// Snapshot for corpus reports. Only the Rust SPIKE backend exposes raw bus traffic.
    pub fn spike1_bus_stats(&self) -> Option<vpw_spike1::BusStats> {
        match &*self.board.borrow() {
            Hardware::Spike1(board) => Some(board.process.bus_stats().clone()),
            _ => None,
        }
    }

    // Break retention of large firmware archives through script reference cycles.
    pub(crate) fn release_board(&self) {
        let release = self.uses_spike1();
        #[cfg(all(windows, target_arch = "x86_64"))]
        let release = release || matches!(*self.board.borrow(), Hardware::Pinmame(_));
        if release {
            self.running.set(false);
            *self.board.borrow_mut() = Hardware::S11(Box::new(System11::new()));
        }
    }

    /// The set that is loaded.
    pub fn game_name(&self) -> Option<String> {
        self.game.borrow().clone()
    }

    /// Builds the machine for a named set from a zip.
    ///
    /// The layout — where each image goes in the 64 KB map — comes from the
    /// manifest, because it differs by family and getting it wrong runs the CPU
    /// on garbage rather than failing.
    pub fn load(&self, set: &str, zip: &[u8], cmos: Option<&[u8]>) -> Result<(), String> {
        self.load_archive(set, std::borrow::Cow::Borrowed(zip), cmos)
    }

    fn load_archive(
        &self,
        set: &str,
        archive: std::borrow::Cow<'_, [u8]>,
        cmos: Option<&[u8]>,
    ) -> Result<(), String> {
        let zip = archive.as_ref();
        // The registries answer first: a row is an override that knows
        // something no zip can say. A set in neither registry is no longer an
        // error — most Whitestar zips are self-describing, and
        // `vpw_ws::games::detect` reads them by their own shape.
        enum Which {
            Sam,
            Native(&'static str),
            Wpc(vpw_wpc::games::Game),
            S11(vpw_s11::games::Game),
            Whitestar(vpw_ws::games::Game),
            Detect,
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        let reference = std::env::var_os("VPW_PINMAME_DLL").is_some();
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        let reference = false;
        let which = if let Some(game) = vpw_spike1::find(set) {
            if !reference {
                return self.load_spike1(game, std::io::Cursor::new(archive.into_owned()));
            }
            vpw_spike1::Firmware::open(game, std::io::Cursor::new(zip))?;
            Which::Native(game.set)
        } else if vpw_spike1::is_spike_set(set) {
            return Err(format!("Unsupported SPIKE 1 revision '{set}'"));
        } else if let Some(game) = vpw_s11::games::find(set) {
            Which::S11(game)
        } else if let Some(game) = vpw_ws::games::find(set) {
            Which::Whitestar(game)
        } else if let Some(game) = vpw_wpc::games::find(set) {
            if reference
                && matches!(
                    game.board,
                    vpw_wpc::games::Board::Wpc95 | vpw_wpc::games::Board::Security
                )
            {
                Which::Native(game.set)
            } else {
                Which::Wpc(game)
            }
        } else if set.eq_ignore_ascii_case("twenty4_150") {
            if reference {
                Which::Native("twenty4_150")
            } else {
                Which::Sam
            }
        } else if include_str!("../../vpw-wpc/tests/data/rom_sets.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .any(|(name, _)| name.eq_ignore_ascii_case(set))
        {
            return Err(format!(
                "'{set}' requires a WPC configuration the player does not support yet"
            ));
        } else {
            Which::Detect
        };

        // On the detection path the set name still leads the error: for an
        // unknown set with an unreadable file, "not a set this emulator
        // knows" is the answer the player can act on, and it is also true.
        // PinMAME consumes the original ZIP. Never expand a second copy of
        // the multi-gigabyte SPIKE asset image in the legacy detector.
        let decoded = if matches!(which, Which::Native(_)) && vpw_spike1::find(set).is_some() {
            Ok(Vec::new())
        } else {
            read_zip(zip)
        };
        let images = match (&which, decoded) {
            (_, Ok(images)) => images,
            (Which::Detect, Err(_)) => {
                return Err(format!("'{set}' is not a set this emulator knows"));
            }
            (_, Err(e)) => return Err(e),
        };
        match which {
            Which::Sam => {
                // Move the 29 MiB flash into the board, including in WASM.
                let (_, flash) = images
                    .into_iter()
                    .find(|(name, _)| name == "24_150a.bin")
                    .ok_or("24_150a.bin missing from ZIP")?;
                *self.board.borrow_mut() =
                    Hardware::Sam(Box::new(vpw_at91::sam::Sam::new(flash, cmos)?));
            }
            Which::Native(name) => {
                #[cfg(all(windows, target_arch = "x86_64"))]
                {
                    if cmos.is_some() {
                        return Err("native probe requires a fresh boot".into());
                    }
                    *self.board.borrow_mut() =
                        Hardware::Pinmame(Box::new(pinmame::Board::open(name, zip)?));
                }
                #[cfg(not(all(windows, target_arch = "x86_64")))]
                return Err(format!("{name} needs the Windows PinMAME backend"));
            }
            Which::Wpc(game) => {
                let mut images = images;
                let index = images
                    .iter()
                    .position(|(name, _)| name == game.image)
                    .ok_or_else(|| format!("{} missing from ZIP", game.image))?;
                let (_, image) = images.swap_remove(index);
                *self.board.borrow_mut() = Hardware::Wpc(game.boot_with_images(
                    &image,
                    cmos,
                    images,
                    vpw_s11::DEFAULT_AUDIO_RATE,
                )?);
            }
            Which::S11(game) => {
                self.load_s11(game, set, &images, cmos)?;
            }
            Which::Whitestar(game) => {
                let det = detected_from_row(game, &images)?;
                self.load_whitestar(set, det, cmos)?;
            }
            Which::Detect => {
                // A System 80 first, because its shape is unmistakable and the
                // Whitestar guess below is not: three ROMs, one of 2 KB named
                // for the game and two of 4 KB named U2 and U3. Ice Fever came
                // through the Whitestar path before this and was booted as one,
                // which cost it its display and its sound and told nobody why.
                if let Some(roms) = vpw_gts80::games::detect(set, &images) {
                    log::trace!("'{set}': read as a System 80 from its own shape");
                    self.load_gts80(&roms, cmos);
                } else {
                    let det = vpw_ws::games::detect(set, &images).ok_or_else(|| {
                        format!(
                            "'{set}' is not a set this emulator knows, and its zip                              is not shaped like a Whitestar set"
                        )
                    })?;
                    log::trace!("'{set}': read from the zip's own shape");
                    self.load_whitestar(set, det, cmos)?;
                }
            }
        }

        self.finish_loading(set)
    }

    fn load_spike1(
        &self,
        game: vpw_spike1::Game,
        archive: impl RomArchive + 'static,
    ) -> Result<(), String> {
        let board = spike1::Board::open(game, archive)?;
        *self.board.borrow_mut() = Hardware::Spike1(Box::new(board));
        self.finish_loading(game.set)
    }

    fn finish_loading(&self, set: &str) -> Result<(), String> {
        *self.game.borrow_mut() = Some(set.to_string());
        self.mechanisms.replace(mech::Mechanisms::default());
        self.running.set(true);
        self.owed.set(0.0);
        *self.seen_lamps.borrow_mut() = [0; MAX_LAMPS];
        *self.seen_solenoids.borrow_mut() = [0; TRACKED_SOLENOIDS];
        *self.seen_segments.borrow_mut() = [0; SEGMENTS];
        self.seen_gi.borrow_mut().clear();
        Ok(())
    }

    /// Gottlieb's System 80. See [`vpw_gts80`].
    ///
    /// The simplest of the three to build: there is no wiring table to consult
    /// and no display board to hand images to, because the display is on the
    /// game board. What the set's own shape decides is which generation it is
    /// and which of three sound cards it carries.
    fn load_gts80(&self, roms: &vpw_gts80::games::Roms<'_>, cmos: Option<&[u8]>) {
        // The sound card is a second processor on a card of its own, and some
        // System 80 sets carry a kind this port does not know. A set without
        // one plays silently rather than not at all, which is what a machine
        // with the card unplugged does.
        if roms.sound.is_none() {
            log::warn!("no sound card this port knows in the set; the machine will be quiet");
        }
        let mut board = vpw_gts80::Board::from_roms(roms, vpw_s11::DEFAULT_AUDIO_RATE);
        if let Some(saved) = cmos {
            board.restore_cmos(saved);
        }
        *self.board.borrow_mut() = Hardware::Gts80(Box::new(board));
    }

    /// Sega and Stern's Whitestar. See [`vpw_ws`].
    ///
    /// The CPU, display and sound boards run their own firmware.
    fn load_whitestar(
        &self,
        set: &str,
        det: vpw_ws::games::Detected<'_>,
        cmos: Option<&[u8]>,
    ) -> Result<(), String> {
        let mut machine = vpw_ws::Whitestar::new();
        machine.board.boards = det.boards;
        // Where this game keeps its "the flippers are live" flag. Without it
        // solenoid 15 never comes on, and `vpmFlips` reads solenoid 15 —
        // `GameOnSolenoid` (`sega.vbs:23`) — to decide whether a flipper key
        // does anything at all. A table with this missing looks completely
        // healthy and cannot be played.
        machine.board.fast_flip_addr = det.fast_flips;
        machine.load_rom(det.cpu)?;
        // The display is a board of its own with its own processor and its own
        // half-megabyte ROM. A set without it still plays; it just has nothing
        // to say for itself.
        if let Some(display) = det.display {
            machine.load_display_rom(display)?;
        } else {
            // Not an error — the game plays without its matrix — but a dark
            // display with a running game looks exactly like a renderer bug,
            // and this line is the difference.
            log::warn!("no display image in the zip; the machine will play with a dark matrix");
        }
        // The sound board is a third processor with images of its own. A set
        // without them plays silently rather than not at all, which is what a
        // machine with the sound board unplugged does.
        match det.sound {
            Some(vpw_ws::games::DetectedSound::At91 { bios, u7, samples }) => {
                machine.load_sound(bios, u7, samples);
                if let (Some(vpw_ws::AnySound::At91(board)), Some(gain)) =
                    (&mut machine.sound, vpw_ws::games::at91_playback_gain(set))
                {
                    board.set_playback_gain(gain);
                }
            }
            Some(vpw_ws::games::DetectedSound::Bsmt { u7, samples }) => {
                machine.load_sound_bsmt(u7, samples);
                if let Some(vpw_ws::AnySound::Bsmt(board)) = &mut machine.sound {
                    board.set_playback_gain(vpw_ws::games::bsmt_playback_gain(set));
                }
            }
            None => log::warn!("the sound board's images are not all here"),
        }
        if let Some(saved) = cmos {
            let ram = machine.board.ram_mut();
            if saved.len() != ram.len() {
                return Err(format!(
                    "the saved settings are {} bytes and the machine's memory is {}",
                    saved.len(),
                    ram.len()
                ));
            }
            ram.copy_from_slice(saved);
        }
        *self.board.borrow_mut() = Hardware::Whitestar(Box::new(machine));
        Ok(())
    }

    fn load_s11(
        &self,
        game: vpw_s11::games::Game,
        set: &str,
        images: &[(String, Vec<u8>)],
        cmos: Option<&[u8]>,
    ) -> Result<&'static str, String> {
        *self.board.borrow_mut() = Hardware::S11(Box::new(System11::new()));

        let first = pick(images, game.image1)
            .ok_or_else(|| format!("'{}' is not in the zip", game.image1))?;
        let second = match game.image2 {
            Some(name) => {
                Some(pick(images, name).ok_or_else(|| format!("'{name}' is not in the zip"))?)
            }
            None => None,
        };
        let placed = game
            .layout
            .place(first, second)
            .ok_or_else(|| format!("'{set}' needs two images and the zip has one"))?;

        let mut hardware = self.board.borrow_mut();
        let Hardware::S11(board) = &mut *hardware else {
            unreachable!("just built a System 11")
        };
        board
            .load_cpu_region(&placed)
            .map_err(|e| format!("the images do not fit the map: {e}"))?;

        // The DE2S samples in U21 share a socket name with the Williams XS program.
        if game.family == "DE" {
            board.de2s = vpw_s11::data_east::load_sound(game.set, images)?;
        } else if let (Some(u21), Some(u22)) = (pick_like(images, "u21"), pick_like(images, "u22"))
        {
            board.load_sound_roms(u21, u22);
        }
        if let (Some(u4), Some(u19)) = (pick_like(images, "u4"), pick_like(images, "u19")) {
            let loaded = match pick_like(images, "u20") {
                Some(u20) => board.load_cs_sound_roms(&[u4, u19, u20]),
                None => board.load_cs_sound_roms(&[u4, u19]),
            };
            if !loaded {
                log::warn!("'{set}': invalid System 11 CS sound ROM sizes");
            }
        }

        board.set_display_config(game.display);
        board.configure_cabinet_playback(&game);
        // How this game's board is wired beyond what every System 11 shares:
        // the mux relay and the switches that fire special solenoids directly.
        let wiring = vpw_s11::games::wiring(set);
        board.board.configure_wiring(wiring, game.family == "DE");

        // Which of the solenoid outputs are bulbs rather than coils.
        for &(number, drive) in vpw_s11::games::bulb_outputs(set) {
            board.set_solenoid_bulb(number, drive);
        }
        board.reset();
        if let Some(saved) = cmos {
            if !board.load_cmos(saved) {
                return Err(format!(
                    "the saved settings are {} bytes and the machine's memory is {}",
                    saved.len(),
                    board.cmos().len()
                ));
            }
        } else {
            prime(board);
        }
        drop(hardware);
        Ok(game.set)
    }

    /// The sound board's output since the last time this was asked: mono, at
    /// [`vpw_s11::DEFAULT_AUDIO_RATE`].
    ///
    /// It has to be drained, not sampled. The board writes one sample per tick
    /// of its own clock as it runs, so what is here is exactly the audio
    /// belonging to the table time that has passed — reading it late is fine,
    /// but not reading it lets the buffer grow for as long as the table runs.
    pub fn take_audio(&self) -> Vec<f32> {
        if !self.running.get() {
            return Vec::new();
        }
        self.board.borrow_mut().drain_audio()
    }

    /// Route stereo hardware directly. Keep the mono API for legacy probes.
    pub(crate) fn mix_board_audio(&self, mixer: &mut vpw_audio::mixer::Mixer) {
        if !self.running.get() {
            return;
        }
        match &mut *self.board.borrow_mut() {
            Hardware::Spike1(b) => mixer.push_stereo_board(&b.stereo(mixer.rate())),
            Hardware::Sam(board) => mixer.push_stereo_board(&board.take_stereo()),
            board => mixer.push_board(&board.drain_audio()),
        }
    }

    pub fn sam_audio_stats(&self) -> Option<vpw_at91::sam::AudioStats> {
        match &*self.board.borrow() {
            Hardware::Sam(board) => Some(board.audio_stats()),
            _ => None,
        }
    }

    /// Whether this machine has a sound board and how much it has produced.
    /// See [`vpw_ws::Whitestar::sound_stats`].
    pub fn sound_stats(&self) -> (bool, u64) {
        self.board.borrow().sound_stats()
    }

    pub fn dcs_audio_stats(&self) -> Option<vpw_wpc::dcs::AudioStats> {
        match &*self.board.borrow() {
            Hardware::Wpc(board) => board.bus.asic.dcs.as_ref().map(|dcs| dcs.audio_stats()),
            _ => None,
        }
    }

    /// The machine's battery-backed memory: settings, audits, high scores.
    ///
    /// A host should save this when the player leaves and hand it back to
    /// [`Machine::load`] next time. Without it every session starts on a
    /// factory machine with no high scores — playable, but not a pinball
    /// machine anybody would recognise as theirs.
    pub fn cmos(&self) -> Vec<u8> {
        self.board.borrow().cmos().to_vec()
    }

    /// Inspect live game state by CPU address without polling switches, firing
    /// bus side effects or allocating a copy of the entire saved memory.
    pub fn ram_byte(&self, address: usize) -> Option<u8> {
        match &*self.board.borrow() {
            Hardware::Wpc(board) => board.bus.nvram().get(address).copied(),
            Hardware::S11(board) => board.cmos().get(address).copied(),
            Hardware::Whitestar(board) => board.board.ram().get(address).copied(),
            Hardware::Gts80(board) => board
                .mem
                .riot
                .get(address / 128)?
                .ram
                .get(address % 128)
                .copied(),
            Hardware::Spike1(board) => board.process.ram_byte(u32::try_from(address).ok()?),
            Hardware::Sam(board) => board.ram_byte(address),
            #[cfg(all(windows, target_arch = "x86_64"))]
            Hardware::Pinmame(_) => None,
        }
    }

    /// Runs the board for a slice of table time.
    ///
    /// The board's clock and the table's are the same clock: one millisecond of
    /// table is one millisecond of board. The remainder is carried rather than
    /// dropped, or the ROM would drift slower than the table and a timed mode
    /// would last longer than it should.
    pub fn advance(&self, seconds: f64) {
        if !self.running.get() {
            return;
        }
        let owed = self.owed.get() + seconds;
        // Running less than a microsecond at a time costs more in bookkeeping
        // than it advances.
        if owed < 1e-6 {
            self.owed.set(owed);
            return;
        }
        self.owed.set(0.0);
        self.mechanisms
            .borrow_mut()
            .advance(&mut self.board.borrow_mut(), owed);
    }

    /// PIA 1's port A direction register, and the raw output register.
    pub fn lamp_ddr(&self) -> (u8, u8) {
        match &*self.board.borrow() {
            Hardware::S11(b) => {
                let p = &b.board.pias[vpw_s11::pia::LAMPS];
                (p.port_a_direction(), p.port_a_output())
            }
            // A Whitestar has no PIAs at all. Nothing to report and nothing
            // that reads this cares which board it is talking to.
            #[cfg(all(windows, target_arch = "x86_64"))]
            Hardware::Pinmame(_) => (0, 0),
            Hardware::Spike1(_) => (0, 0),
            Hardware::Sam(_) => (0, 0),
            Hardware::Wpc(_) | Hardware::Whitestar(_) | Hardware::Gts80(_) => (0, 0),
        }
    }

    /// How brightly a lamp is showing, 0 to 1. See [`vpw_s11::io::LampMatrix`]:
    /// the ROM dims a lamp by driving it on some sweeps and not others, so this
    /// is a level and not a switch.
    pub fn lamp_level(&self, number: u8) -> f32 {
        self.board.borrow().lamp_level(number)
    }

    /// The lamp matrix as it stands, by column.
    pub fn lamp_columns(&self) -> [u8; 8] {
        match &*self.board.borrow() {
            Hardware::S11(b) => b.board.lamps.columns(),
            // Only the low eight of its sixteen. What reads this is the
            // diagnostic view, which was drawn for a System 11.
            Hardware::Whitestar(b) => {
                let m = b.board.lamps.matrix();
                [m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7]]
            }
            // Twelve latches of four rather than eight columns of eight, so
            // the first eight go across and the rest are not shown. What reads
            // this is the diagnostic view, which was drawn for a System 11.
            #[cfg(all(windows, target_arch = "x86_64"))]
            Hardware::Pinmame(b) => std::array::from_fn(|c| {
                (0..8).fold(0, |bits, r| {
                    bits | (u8::from(b.lamp(if b.sequential_lamps() {
                        c as u8 * 8 + r + 1
                    } else {
                        c as u8 * 10 + r + 11
                    })) << r)
                })
            }),
            Hardware::Spike1(b) => std::array::from_fn(|col| {
                (0..8).fold(0, |bits, r| {
                    bits | (u8::from(b.lamp(col as u8 * 8 + r + 1) != 0) << r)
                })
            }),
            Hardware::Sam(b) => std::array::from_fn(|col| b.outputs().lamps[col]),
            Hardware::Wpc(b) => b.bus.asic.lamp_columns(),
            Hardware::Gts80(b) => {
                let l = &b.mem.io.lamps;
                [l[0], l[1], l[2], l[3], l[4], l[5], l[6], l[7]]
            }
        }
    }

    /// What PIA 1 is driving: `(rows, columns)`.
    pub fn lamp_drive(&self) -> (u8, u8) {
        match &*self.board.borrow() {
            Hardware::S11(b) => b.board.lamp_drive(),
            Hardware::Whitestar(b) => ((b.board.lamps.column() & 0xff) as u8, b.board.lamps.rows()),
            #[cfg(all(windows, target_arch = "x86_64"))]
            Hardware::Pinmame(_) => (0, 0),
            Hardware::Spike1(_) => (0, 0),
            Hardware::Sam(b) => (b.outputs().lamp_strobe as u8, b.outputs().lamp_rows),
            Hardware::Wpc(b) => (
                b.bus.asic.register(vpw_wpc::registers::LAMPCOLUMN),
                b.bus.asic.register(vpw_wpc::registers::LAMPROW),
            ),
            Hardware::Gts80(b) => (0, b.mem.riot[2].port_b_output()),
        }
    }

    /// Whether a lamp is lit right now, without consuming the change record.
    pub fn lamp_lit(&self, number: u8) -> bool {
        self.board.borrow().lamp_lit(number)
    }

    /// Whether a playfield switch is closed. For a host or a test that wants
    /// to see what the script told the board.
    /// Opens or closes a switch, the way the playfield does.
    ///
    /// A table's script goes through `Controller.Switch(n)` and never touches
    /// this; it is here for a host driving the board on its own — a test, or a
    /// machine with nothing on it yet, which still has to be told there are
    /// balls in the trough or it will spend its life searching for them.
    pub fn set_switch(&self, number: u8, closed: bool) {
        self.board
            .borrow_mut()
            .set_switch(i32::from(number), closed);
    }

    pub fn switch_closed(&self, number: u8) -> bool {
        self.board.borrow().switch_closed(i32::from(number))
    }

    /// The whole switch matrix at once, switch *n* in bit *n-1*.
    ///
    /// One borrow for sixty-four switches rather than sixty-four borrows: the
    /// telemetry asks for this every millisecond, and the point of a rolling
    /// record is that carrying it costs almost nothing.
    pub fn switch_matrix(&self) -> u64 {
        let board = self.board.borrow();
        let mut bits = 0u64;
        for number in 1..=64i32 {
            if board.switch_closed(number) {
                bits |= 1 << (number - 1);
            }
        }
        bits
    }

    /// Whether a solenoid fired during the board's last sweep.
    ///
    /// Unlike [`Machine::changed_solenoids`] this does not consume anything, so
    /// a host or a test can watch the coils without stealing them from the
    /// script that is supposed to be reading them.
    pub fn solenoid_fired(&self, number: u8) -> bool {
        self.board.borrow().solenoid_fired(number)
    }

    /// What the solenoid drivers are being told this instant, unsmoothed.
    pub fn solenoids_active(&self) -> u32 {
        self.board.borrow().solenoids_active()
    }

    /// Whether the special solenoids are enabled, for diagnostics.
    pub fn special_enabled(&self) -> bool {
        match &*self.board.borrow() {
            Hardware::S11(b) => b.board.solenoids.special_enabled(),
            // A Whitestar drives all thirty-two of its coils directly; there is
            // no special bank and nothing to enable. Nor does a System 80,
            // whose nine coils are two enabled banks and a spare pin.
            #[cfg(all(windows, target_arch = "x86_64"))]
            Hardware::Pinmame(_) => false,
            Hardware::Spike1(_) => false,
            Hardware::Sam(_) => false,
            Hardware::Wpc(_) | Hardware::Whitestar(_) | Hardware::Gts80(_) => false,
        }
    }

    /// Whether the machine is giving the flippers power right now.
    ///
    /// The same wire the flipper *sound* hangs off, which is what makes the
    /// two agree. On a System 11 the flippers share the switched-solenoid
    /// relay: between balls, in the operator's menu and on a tilt they go
    /// dead together with the slingshots (`core_updateSw(locals.ssEn)`,
    /// `s11.c:358`). On a Whitestar it is the fast-flips flag the ROM keeps
    /// in its own RAM, which is exactly what `vpmFlips` polls to decide
    /// whether a flipper key does anything at all (`core.vbs:2132`); a
    /// firmware from before that flag keeps its flippers live, because this
    /// port cannot read a relay the ROM never reports. A machine that is not
    /// running keeps them powered too: a table without its ROM still flips.
    pub fn flippers_enabled(&self) -> bool {
        if !self.is_running() {
            return true;
        }
        match &*self.board.borrow() {
            Hardware::S11(b) => b.board.solenoids.special_enabled(),
            Hardware::Whitestar(b) => b.board.fast_flip_addr.is_none() || b.board.fast_flips(),
            // And a System 80 has the plainest wire of the three: the game-on
            // relay, latch zero of the lamp board, which drops between balls
            // and on a tilt and takes the flippers with it.
            #[cfg(all(windows, target_arch = "x86_64"))]
            Hardware::Pinmame(b) => b.coil(if b.sequential_lamps() { 33 } else { 31 }),
            Hardware::Spike1(b) => b.level(33) != 0,
            Hardware::Sam(b) => b.coil(33),
            Hardware::Wpc(b) => b.bus.solenoid_fired(31),
            Hardware::Gts80(b) => b.mem.io.game_on(),
        }
    }

    /// Every display digit whose segments changed since the last time this was
    /// asked, as `(digit, which segments changed, what they are now)`.
    ///
    /// This is how a score gets onto the glass. A table does not draw the
    /// display itself: it carries a light for every segment of every digit —
    /// F-14 has four hundred and forty of them — and a handler that turns them
    /// on and off from what this returns. So the score appears wherever the
    /// table's author put it, drawn in the table's own artwork, and nothing in
    /// the player needs to know what a seven-segment display looks like.
    ///
    /// The digits are numbered the way the original numbers them for a table,
    /// which is not the way the hardware does. The board multiplexes sixteen
    /// slots and a System 11A only fills fourteen of them, in two groups of
    /// seven with a gap; what a table sees is those packed, top row then bottom
    /// row, nought upwards. See [`vpw_s11::display::visible_slots`].
    ///
    /// `mask` selects digits 0 to 63 and `mask2` the next sixty-four, which no
    /// System 11 reaches.
    pub fn changed_leds(&self, mask: u64, mask2: u64) -> Vec<(u8, u16, u16)> {
        let _ = mask2;
        let now = self.board.borrow().segments();
        let mut seen = self.seen_segments.borrow_mut();
        let mut rows = Vec::new();
        for digit in 0..SEGMENTS.min(now.len()) {
            if mask & (1 << digit) == 0 {
                continue;
            }
            let changed = now[digit] ^ seen[digit];
            if changed != 0 {
                seen[digit] = now[digit];
                rows.push((digit as u8, changed, now[digit]));
            }
        }
        rows
    }

    /// Every visible digit's segments, both rows, one after the other.
    ///
    /// The raw bits rather than the text: a host that is *drawing* the display
    /// wants the strokes, and turning them into characters and back would lose
    /// exactly the ones that are not characters — a digit with two strokes lit
    /// mid-change spells nothing, and on the glass it is what you see.
    pub fn segments(&self) -> Vec<u16> {
        self.board.borrow().segments()
    }

    /// Sample the ROM without consuming ChangedLEDs, ChangedLamps or ChangedSolenoids.
    pub(crate) fn read_backglass(
        &self,
        layout: &vpw_table::backglass::BackglassLayout,
        signals: &mut vpw_table::backglass::Signals,
    ) {
        let board = self.board.borrow();
        if layout.windows.iter().any(|w| w.segments != 0) {
            signals.segments = board.segments();
            // PinMAME s11_dispS11 appends two credit and two ball digits in
            // the gaps between player banks. S11A has no such displays.
            if let Hardware::S11(cpu) = &*board
                && signals.segments.len() == 28
                && layout.windows.iter().any(|w| w.first >= 29)
            {
                let displays = &cpu.board.displays;
                for row in [displays.upper_segments(), displays.lower_segments()] {
                    signals.segments.extend([row[0] & 127, row[8] & 127]);
                }
            }
        }
        let mut gi = None;
        for &(kind, id) in &layout.outputs {
            let on = match kind {
                1 => board.lamp_lit(id),
                2 => board.solenoid_fired(id),
                3 if id > 0 => gi
                    .get_or_insert_with(|| board.gi())
                    .get(id as usize - 1)
                    .is_some_and(|v| *v >= 0.5),
                _ => continue,
            };
            signals.outputs.insert((kind, id), on);
        }
    }

    /// The two score displays, for a host that wants to draw them.
    pub fn displays(&self) -> (String, String) {
        let b = self.board.borrow();
        match &*b {
            Hardware::S11(b) => (b.upper_display(), b.lower_display()),
            // The dot matrix is a board of its own and is not here yet.
            #[cfg(all(windows, target_arch = "x86_64"))]
            Hardware::Pinmame(_) => (String::new(), String::new()),
            Hardware::Spike1(_) => (String::new(), String::new()),
            Hardware::Sam(_) => (String::new(), String::new()),
            Hardware::Wpc(_) | Hardware::Whitestar(_) => (String::new(), String::new()),
            // On a System 80 or 80A, two banks of sixteen: players one and two
            // on top, three and four below, with the ball-and-credit strip a
            // third bank there is no row for here. On an 80B, the two rows of
            // twenty characters, which is what those rows are for.
            Hardware::Gts80(b) => b.text(),
        }
    }

    /// One player's digits: where they are in [`Self::segments`] and what
    /// shapes they are made of. See [`Self::score_groups`].
    pub fn score_groups(&self) -> Vec<ScoreGroup> {
        match &*self.board.borrow() {
            Hardware::S11(_) => s11_score_groups(),
            Hardware::Gts80(b) if b.mem.generation == vpw_gts80::Generation::Bcd => {
                gts80_score_groups()
            }
            // A dot matrix, or two rows of words: one panel, no windows.
            _ => Vec::new(),
        }
    }

    /// Every lamp that changed since the last time this was asked.
    ///
    /// Reading **clears** the record, which is the contract the script is
    /// written against: a table polls this from a timer and expects each change
    /// once. Reporting a change twice makes the playfield flicker; never
    /// clearing it makes every lamp latch on and stay on.
    ///
    /// For the numbering, which is not the WPC one, see [`lamp_number`].
    /// The machine's dot matrix, one byte per dot from 0 (dark) to 255 (full),
    /// and how wide it is. Empty on a machine whose score is segments.
    pub fn dmd(&self) -> (Vec<u8>, usize, usize) {
        match self.board.borrow().dmd() {
            Some(f) => (f, vpw_ws::dmd::WIDTH, vpw_ws::dmd::HEIGHT),
            None => (Vec::new(), 0, 0),
        }
    }

    /// The last sound command the board sent its sound board.
    ///
    /// The sound board is not emulated for every family, but *that a command
    /// was sent* is the cheapest evidence there is that the game's rules are
    /// running: a machine sends one for every bumper, every target and every
    /// mode, and a machine that is merely powered sends none.
    pub fn sound_latch(&self) -> u8 {
        match &*self.board.borrow() {
            Hardware::S11(b) => b.board.sound_latch(),
            Hardware::Whitestar(b) => b.board.sound_latch,
            #[cfg(all(windows, target_arch = "x86_64"))]
            Hardware::Pinmame(_) => 0,
            Hardware::Spike1(_) => 0,
            Hardware::Sam(_) => 0,
            Hardware::Wpc(b) => b.bus.asic.register(vpw_wpc::registers::SND_DATA),
            Hardware::Gts80(b) => b.mem.io.sound_command,
        }
    }

    /// The general illumination strings that have changed since last asked.
    ///
    /// A table polls this every time it polls the lamps, and what it does with
    /// the answer is `UBound` — so the answer has to be an array. Returning
    /// anything else is not a quiet degradation: `core.vbs:2488` raises a type
    /// mismatch, that aborts the whole of `PinMameTimer`, and everything the
    /// rest of that handler would have done — including dispatching the
    /// solenoid callbacks that serve a ball — silently does not happen. The
    /// machine lights up, knocks a few times and never gives you a ball.
    pub fn changed_gis(&self) -> Vec<(u8, bool)> {
        self.poll_gis(false)
            .into_iter()
            .map(|(n, state)| (n, state != 0))
            .collect()
    }

    fn poll_gis(&self, scaled: bool) -> Vec<(u8, u8)> {
        let now = self.board.borrow().gi();
        let mut seen = self.seen_gi.borrow_mut();
        seen.resize(now.len(), 0);
        let mut rows = Vec::new();
        for (i, level) in now.iter().enumerate() {
            let on = if scaled {
                output_byte(*level)
            } else {
                u8::from(*level >= 0.5)
            };
            if on != seen[i] {
                seen[i] = on;
                rows.push((i as u8, on));
            }
        }
        rows
    }

    pub fn changed_lamps(&self) -> Vec<(u8, bool)> {
        self.poll_lamps(false)
            .into_iter()
            .map(|(n, state)| (n, state != 0))
            .collect()
    }

    fn poll_lamps(&self, scaled: bool) -> Vec<(u8, u8)> {
        let board = self.board.borrow();
        let mut seen = self.seen_lamps.borrow_mut();
        let mut rows = Vec::new();
        // vp_getChangedLamps calls m2lamp with a one-based column. Gottlieb
        // subtracts one column, so its first output is lamp 0 (Game On).
        let gottlieb = matches!(&*board, Hardware::Gts80(_));
        let wpc = matches!(&*board, Hardware::Wpc(_));
        #[cfg(all(windows, target_arch = "x86_64"))]
        let wpc = wpc || matches!(&*board, Hardware::Pinmame(b) if !b.sequential_lamps());
        for i in 0..board.spike1_lamps().unwrap_or(LAMPS) {
            let number = if gottlieb {
                i as u8
            } else if wpc {
                if i >= 64 {
                    break;
                }
                (i / 8 * 10 + 11 + i % 8) as u8
            } else {
                lamp_number(i)
            };
            let now = if scaled {
                output_byte(board.lamp_level(number))
            } else {
                u8::from(board.lamp_lit(number))
            };
            if now != seen[i] {
                seen[i] = now;
                rows.push((number, now));
            }
        }
        rows
    }

    /// Every solenoid that fired or released since the last time this was
    /// asked. Same contract as [`Machine::changed_lamps`].
    ///
    /// These are numbered straight through from 1, not by column and row: the
    /// solenoids are not a matrix.
    ///
    /// The four at the end are the flipper ones, 45 to 48, which no ROM drives
    /// and which a table's script cannot do without — see
    /// [`vpw_s11::io::FIRST_FLIPPER`]. They are reported here rather than
    /// somewhere of their own because to a script they are solenoids like any
    /// other: `SolCallback(sLLFlipper) = "SolLFlipper"`.
    pub fn changed_solenoids(&self) -> Vec<(u8, bool)> {
        self.poll_solenoids(false)
            .into_iter()
            .map(|(n, state)| (n, state != 0))
            .collect()
    }

    fn poll_solenoids(&self, scaled: bool) -> Vec<(u8, u8)> {
        let board = self.board.borrow();
        let mut seen = self.seen_solenoids.borrow_mut();
        let mut rows = Vec::new();
        let extra = (51..=72).take(if board.spike1_lamps().is_some() {
            22
        } else {
            0
        });
        for (i, number) in solenoid_numbers(matches!(&*board, Hardware::S11(_)))
            .chain(extra)
            .enumerate()
        {
            // Digital coils still need full-scale endpoints in both PWM modes.
            let now = if scaled {
                let level = match &*board {
                    Hardware::Spike1(b) => Some(f32::from(b.level(number)) / 255.),
                    Hardware::S11(b) => b.board.solenoids.level(number),
                    #[cfg(all(windows, target_arch = "x86_64"))]
                    Hardware::Pinmame(b) if b.spike1.is_some() => Some(b.coil_level(number)),
                    _ => None,
                };
                level.map_or_else(|| u8::from(board.solenoid_fired(number)) * 255, output_byte)
            } else {
                u8::from(board.solenoid_fired(number))
            };
            if now != seen[i] {
                seen[i] = now;
                rows.push((number, now));
            }
        }
        rows
    }
}

/// Gets a machine with no saved settings past its "FACTORY SETTING" screen.
///
/// A System 11 whose battery-backed memory does not checksum refuses to play:
/// it shows `FACTORY SETTING` and waits for the operator. Its own boot code
/// writes a valid set of defaults on the way there, so the *second* power-up
/// finds them and goes straight to attract mode. That is exactly what a
/// VPinMAME player is told to do by hand on a table's first run — press F3 —
/// and there is no reason to make anybody do it.
///
/// So: run long enough for the ROM to write its defaults, then power-cycle.
/// Nothing about the machine is faked; it is switched off and on again.
fn prime(board: &mut System11) {
    // Measured on F-14: the message is up by the second second. The loop stops
    // as soon as it sees it rather than always paying for the worst case, and
    // gives up after eight in case a set does not use the message at all.
    for _ in 0..8 {
        board.run_seconds(1.0);
        if board.upper_display().contains("ETTING") {
            break;
        }
    }
    board.reset();
}

impl Default for Machine {
    fn default() -> Self {
        Self::new()
    }
}

// PinMAME vpintf.c::saturatedByte truncates after clamping.
fn output_byte(level: f32) -> u8 {
    (level.clamp(0.0, 1.0) * 255.0) as u8
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeviceMode {
    Binary = 0,
    ModulatedSolenoids = 1,
    Physical = 2,
}

/// `Controller`: VPinMAME, as the script sees it.
pub struct Controller {
    pub machine: Rc<Machine>,
    pub roms: Rc<dyn RomSource>,
    /// What the script set `GameName` to, before it said `Run`.
    pending: RefCell<String>,
    // VPX Controller::SetSolMask uses indices 0/1 for filtering and 2 for units.
    sol_mask: Cell<u64>,
    mode: Cell<DeviceMode>,
    /// Why the ROM could not be started, if it could not.
    pub failure: RefCell<Option<String>>,
}

impl Controller {
    pub fn new(machine: Rc<Machine>, roms: Rc<dyn RomSource>) -> Self {
        Self {
            machine,
            roms,
            pending: RefCell::new(String::new()),
            sol_mask: Cell::new(u64::MAX),
            mode: Cell::new(DeviceMode::Binary),
            failure: RefCell::new(None),
        }
    }

    /// `Controller.Run`: find the ROM and start the board.
    fn run(&self) -> VbResult<Value> {
        let set = self.pending.borrow().clone();
        if set.is_empty() {
            return Err(VbError::new(5, "the game name was never set"));
        }
        let fallback = vpw_spike1::find(&set).and_then(vpw_spike1::Game::compatible_parent);
        let mut resolved = None;
        for candidate in std::iter::once(set.as_str()).chain(fallback) {
            if let Some(game) = vpw_spike1::find(candidate)
                && let Some(archive) = self.roms.open_archive(game.set)
            {
                return self.report_start(game.set, self.machine.load_spike1(game, archive));
            }
            resolved = resolve_table_rom(&*self.roms, candidate);
            if resolved.is_some() {
                break;
            }
        }
        let Some((set, zip)) = resolved else {
            let why = format!("no ROM available for '{set}'");
            log::warn!("{why}");
            *self.failure.borrow_mut() = Some(why.clone());
            // The script checks `Err` right after `Run` and reports it to the
            // player, which is the right thing to happen: the table says it
            // cannot start, and that is the truth.
            return Err(VbError::new(5, why));
        };
        let result = self.machine.load_archive(
            set,
            std::borrow::Cow::Owned(zip),
            self.roms.cmos(set).as_deref(),
        );
        self.report_start(set, result)
    }

    fn report_start(&self, set: &str, result: Result<(), String>) -> VbResult<Value> {
        match result {
            Ok(()) => {
                log::trace!("ROM '{set}' running");
                *self.failure.borrow_mut() = None;
                Ok(Value::Empty)
            }
            Err(why) => {
                log::warn!("ROM '{set}': {why}");
                *self.failure.borrow_mut() = Some(why.clone());
                Err(VbError::new(5, why))
            }
        }
    }

    fn number(args: &[Value]) -> VbResult<i32> {
        args.first().ok_or_else(VbError::invalid_call)?.to_int()
    }

    /// Reads a switch by the number a script uses.
    ///
    /// On the families that have them, negative numbers are the coin door —
    /// see [`Door`] and [`Hardware::door`].
    fn switch(&self, number: i32) -> bool {
        let board = self.machine.board.borrow();
        match board.door(number) {
            Some(Door::Up) => board.diagnostic_up(),
            Some(Door::Advance) => board.diagnostic_advance(),
            Some(_) => false,
            None => board.switch_closed(number),
        }
    }
}

impl Object for Controller {
    fn type_name(&self) -> &'static str {
        "Controller"
    }

    fn get(&self, name: &str, args: &[Value]) -> VbResult<Value> {
        match &*name.to_ascii_lowercase() {
            "gamename" => Ok(Value::str(self.pending.borrow().as_str())),
            "getmech" => {
                let index = Self::number(args)?;
                if let Hardware::Spike1(b) = &*self.machine.board.borrow() {
                    return Ok(Value::Long(i32::from(
                        b.process.motor_position(index as usize),
                    )));
                }
                #[cfg(all(windows, target_arch = "x86_64"))]
                if let Hardware::Pinmame(b) = &*self.machine.board.borrow()
                    && b.spike1.is_some()
                {
                    return Ok(Value::Long(b.mechanism(index)));
                }
                Ok(Value::Long(self.machine.mechanisms.borrow().read(index)))
            }
            "run" => self.run(),
            "stop" => Ok(Value::Empty),
            "pause" => Ok(Value::Bool(false)),
            "running" => Ok(Value::Bool(self.machine.is_running())),
            "version" => Ok(Value::str("03060000")),

            // The switch matrix, read and written by number.
            "switch" => Ok(Value::Bool(self.switch(Self::number(args)?))),
            "lamp" => {
                let n = u8::try_from(Self::number(args)?).unwrap_or(0);
                Ok(Value::Bool(self.machine.board.borrow().lamp_lit(n)))
            }
            "solenoid" => {
                let n = u8::try_from(Self::number(args)?).unwrap_or(0);
                Ok(Value::Bool(self.machine.board.borrow().solenoid_fired(n)))
            }

            // What the board has done since the script last looked.
            "solmask" => Ok(Value::Long(match Self::number(args)? {
                0 => self.sol_mask.get() as i32,
                1 => (self.sol_mask.get() >> 32) as i32,
                2 => self.mode.get() as i32,
                _ => -1,
            })),
            // VPinMAME Controller::get_NewSoundCommands returns VT_EMPTY
            // between polls, otherwise a 2-D SAFEARRAY of (command, 0).
            "newsoundcommands" => {
                let mut board = self.machine.board.borrow_mut();
                let Hardware::Whitestar(ws) = &mut *board else {
                    return Ok(Value::Empty);
                };
                let rows: Vec<_> = ws.board.drain_sound_commands().map(|n| (n, 0)).collect();
                Ok(if rows.is_empty() {
                    Value::Empty
                } else {
                    two_column_array(&rows)
                })
            }
            "changedlamps" => Ok(two_column_array(
                &self
                    .machine
                    .poll_lamps(self.mode.get() == DeviceMode::Physical),
            )),
            "changedsolenoids" => {
                // Consume masked edges too. Unmasking a live coil must not
                // replay a startup pulse into the trough.
                let mut rows = self
                    .machine
                    .poll_solenoids(self.mode.get() != DeviceMode::Binary);
                let mask = self.sol_mask.get();
                rows.retain(|&(n, _)| !(1..=64).contains(&n) || mask & (1u64 << (n - 1)) != 0);
                Ok(two_column_array(&rows))
            }
            // Both spellings. `core.vbs:2436` asks for `ChangedGIStrings`;
            // older tables ask for `ChangedGIs`. Answering only one of them
            // leaves the other falling through to the chainable stand-in,
            // which is an object rather than an array and blows up on
            // `UBound` — see [`Machine::changed_gis`] for what that costs.
            "changedgis" | "changedgistrings" => Ok(two_column_array(
                &self
                    .machine
                    .poll_gis(self.mode.get() == DeviceMode::Physical),
            )),
            "changedleds" => {
                // `ChangedLEDs(nHigh, nLow, [nnHigh], [nnLow])`, two 32-bit
                // halves per mask and the second mask defaulting to zero
                // (`VPinMAME.idl:214`). A table passes `&Hffffffff, &Hffffffff`
                // and means "all of them".
                let word = |hi: usize, lo: usize| -> u64 {
                    let part = |i: usize| {
                        args.get(i)
                            .and_then(|v| v.to_int().ok())
                            .map_or(0u64, |n| u64::from(n as u32))
                    };
                    (part(hi) << 32) | part(lo)
                };
                Ok(three_column_array(
                    &self.machine.changed_leds(word(0, 1), word(2, 3)),
                ))
            }
            // General illumination is not modelled; an empty array means
            // "nothing changed", which is true.
            "changedgi" | "changedlamps2" => Ok(empty_array()),

            // The two score displays, as text, which is neither what VPinMAME
            // returns nor what a table reads — it is here for tests and for a
            // host that wants the score without drawing segments.
            "upperdisplay" => Ok(Value::str(self.machine.displays().0)),
            "lowerdisplay" => Ok(Value::str(self.machine.displays().1)),

            // Everything else is the parts of VPinMAME that are configuration
            // rather than emulation: `Games(...)`, `Settings`, `SplashInfoLine`,
            // the window handling. A table walks into them several levels deep,
            // so they answer with something that can be chained.
            _ => Ok(Value::Object(Rc::new(Chainable))),
        }
    }

    fn set(&self, name: &str, args: &[Value], value: Value, _by_ref: bool) -> VbResult<()> {
        match &*name.to_ascii_lowercase() {
            "solmask" => {
                let index = Self::number(args)?;
                let word = value.to_int()?;
                match index {
                    0 | 1 => {
                        let shift = index * 32;
                        let other = self.sol_mask.get() & !(u64::from(u32::MAX) << shift);
                        self.sol_mask.set(other | (u64::from(word as u32) << shift));
                    }
                    2 => match word {
                        0 => self.mode.set(DeviceMode::Binary),
                        1 => self.mode.set(DeviceMode::ModulatedSolenoids),
                        2 => self.mode.set(DeviceMode::Physical),
                        _ => (),
                    },
                    _ => (),
                }
                Ok(())
            }
            "mech" => {
                let index = Self::number(args)?;
                let n = value.to_int()?;
                self.machine.mechanisms.borrow_mut().write(index, n);
                Ok(())
            }
            "gamename" => {
                *self.pending.borrow_mut() = value.to_str()?.to_string();
                Ok(())
            }
            // `Controller.Switch(16) = 1` — the one write that matters, and the
            // one a table does thousands of times a game.
            "switch" => {
                let n = Self::number(args)?;
                let closed = value.to_bool()?;
                let mut board = self.machine.board.borrow_mut();
                match board.door(n) {
                    // On a System 11 the coin door's buttons are not in the
                    // matrix; they hang off the CPU board's own inputs. On a
                    // Whitestar they are switches like any other and this arm
                    // is never taken — see [`Hardware::door`].
                    Some(Door::Up) => board.set_diagnostic_up(closed),
                    Some(Door::Advance) => board.set_diagnostic_advance(closed),
                    // The two diagnostic buttons on the sound and CPU boards
                    // reset them. Nothing here has a reset line to pull, so
                    // they are accepted and do nothing rather than raising —
                    // a player pressing one should not stop the table.
                    Some(_) => {}
                    None => {
                        board.set_switch(n, closed);
                    }
                }
                Ok(())
            }
            // Accepted and ignored: display size, window position, dip
            // switches. None of them changes what the ROM does.
            _ => Ok(()),
        }
    }
}

/// The coin door's buttons on the families that give them numbers of their own.
///
/// On a System 11 they are not switches in the playfield matrix — they are
/// wired straight to the CPU board, inside the coin door, where an operator can
/// reach them and a player cannot. VPinMAME gives them negative numbers to keep
/// them out of the matrix's numbering (`s11.vbs:24`).
///
/// Not every family works that way, so which numbers are doors is asked of the
/// board and not of this enum — see [`Hardware::door`]. A Whitestar's coin door
/// is part of its matrix and none of these apply to it.
///
/// Without them a table's script raises on `Controller.Switch(swAdvance) = True`
/// and takes its whole key handler with it — which is how the diagnostic keys
/// came to be the last four that did not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Door {
    Advance,
    Up,
    CpuDiag,
    SoundDiag,
}

impl Door {
    fn of(number: i32) -> Option<Self> {
        Some(match number {
            -7 => Door::Advance,
            -6 => Door::Up,
            -5 => Door::CpuDiag,
            -4 => Door::SoundDiag,
            _ => return None,
        })
    }
}

/// The corners of VPinMAME that are configuration rather than emulation.
pub(crate) struct Chainable;

impl Object for Chainable {
    fn type_name(&self) -> &'static str {
        "Object"
    }
    fn get(&self, _name: &str, _args: &[Value]) -> VbResult<Value> {
        Ok(Value::Object(Rc::new(Chainable)))
    }
    fn set(&self, _n: &str, _a: &[Value], _v: Value, _r: bool) -> VbResult<()> {
        Ok(())
    }
    fn default_value(&self) -> VbResult<Value> {
        Ok(Value::Long(0))
    }
    fn enumerate(&self) -> Option<Vec<Value>> {
        Some(Vec::new())
    }
}

fn empty_array() -> Value {
    Value::Array(Rc::new(RefCell::new(Array::from_values(Vec::new()))))
}

/// The shape `ChangedLamps` returns: a **two-dimensional** array of number and
/// state, with the numbers down the first dimension.
///
/// Two dimensions and not an array of arrays. VBScript tells them apart and
/// every table's lamp loop is written for the first:
///
/// ```vbscript
/// For ii = 0 To UBound(chgLamp)
///     LampState(chgLamp(ii, 0)) = chgLamp(ii, 1)
/// ```
///
/// `chgLamp(ii, 0)` on an array of arrays is a two-subscript read of a
/// one-dimensional array, which raises "subscript out of range" — every time,
/// on every poll, swallowed by the `On Error Resume Next` around it. The table
/// keeps running and not one lamp ever lights.
fn two_column_array(rows: &[(u8, u8)]) -> Value {
    // An empty change list still has to be an array a table can take `UBound`
    // of: the loop is guarded by `If Not IsEmpty(...)`, not by the count.
    let mut array = Array::new(vec![rows.len() as i32 - 1, 1]).unwrap_or_else(|_| {
        // Only reachable with no rows at all, where the first bound is -1.
        Array::from_values(Vec::new())
    });
    for (i, (number, on)) in rows.iter().enumerate() {
        let i = i as i32;
        let _ = array.set(&[i, 0], Value::Long(i32::from(*number)));
        let _ = array.set(&[i, 1], Value::Long(i32::from(*on)));
    }
    Value::Array(Rc::new(RefCell::new(array)))
}

/// The same, for the three columns `ChangedLEDs` hands back.
fn three_column_array(rows: &[(u8, u16, u16)]) -> Value {
    let mut array = Array::new(vec![rows.len() as i32 - 1, 2])
        .unwrap_or_else(|_| Array::from_values(Vec::new()));
    for (i, (digit, changed, now)) in rows.iter().enumerate() {
        let i = i as i32;
        let _ = array.set(&[i, 0], Value::Long(i32::from(*digit)));
        let _ = array.set(&[i, 1], Value::Long(i32::from(*changed)));
        let _ = array.set(&[i, 2], Value::Long(i32::from(*now)));
    }
    Value::Array(Rc::new(RefCell::new(array)))
}

/// Reads a PinMAME ROM zip into its entries.
///
/// Written by hand rather than pulled in as a dependency: a ROM zip is a
/// handful of small files stored or deflated, and the alternative is a crate
/// that has to build for wasm as well.
pub fn read_zip(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out = Vec::new();
    // The central directory is at the end, after the end-of-central-directory
    // record. Finding that record means scanning back for its signature, since
    // it has a variable-length comment after it.
    let eocd = (0..bytes.len().saturating_sub(21))
        .rev()
        .find(|&i| bytes[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or("not a zip: no end-of-central-directory record")?;

    let count = u16::from_le_bytes([bytes[eocd + 10], bytes[eocd + 11]]) as usize;
    let mut at = u32::from_le_bytes([
        bytes[eocd + 16],
        bytes[eocd + 17],
        bytes[eocd + 18],
        bytes[eocd + 19],
    ]) as usize;

    for _ in 0..count {
        if at + 46 > bytes.len() || bytes[at..at + 4] != [0x50, 0x4b, 0x01, 0x02] {
            return Err("the zip's central directory is malformed".into());
        }
        let method = u16::from_le_bytes([bytes[at + 10], bytes[at + 11]]);
        let compressed = u32::from_le_bytes([
            bytes[at + 20],
            bytes[at + 21],
            bytes[at + 22],
            bytes[at + 23],
        ]) as usize;
        let name_len = u16::from_le_bytes([bytes[at + 28], bytes[at + 29]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[at + 30], bytes[at + 31]]) as usize;
        let comment_len = u16::from_le_bytes([bytes[at + 32], bytes[at + 33]]) as usize;
        let offset = u32::from_le_bytes([
            bytes[at + 42],
            bytes[at + 43],
            bytes[at + 44],
            bytes[at + 45],
        ]) as usize;
        let name = String::from_utf8_lossy(&bytes[at + 46..at + 46 + name_len]).into_owned();
        at += 46 + name_len + extra_len + comment_len;

        // The local header repeats the name and extra fields, and its own extra
        // length is the one that counts.
        if offset + 30 > bytes.len() {
            return Err(format!("'{name}' points outside the file"));
        }
        let l_name = u16::from_le_bytes([bytes[offset + 26], bytes[offset + 27]]) as usize;
        let l_extra = u16::from_le_bytes([bytes[offset + 28], bytes[offset + 29]]) as usize;
        let start = offset + 30 + l_name + l_extra;
        let end = start + compressed;
        if end > bytes.len() {
            return Err(format!("'{name}' runs past the end of the file"));
        }

        let data = match method {
            0 => bytes[start..end].to_vec(),
            8 => inflate(&bytes[start..end])
                .ok_or_else(|| format!("'{name}' is deflated in a way we cannot read"))?,
            other => return Err(format!("'{name}' uses compression method {other}")),
        };
        out.push((name.to_ascii_lowercase(), data));
    }
    Ok(out)
}

/// Raw DEFLATE.
///
/// Every entry in a PinMAME ROM zip is deflated, so this is not an edge case.
/// It comes from a library on purpose: a wrong bit here does not fail, it
/// produces a ROM image that is almost right, and the machine then runs
/// something that is not the game.
fn inflate(input: &[u8]) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec(input).ok()
}

fn pick<'a>(images: &'a [(String, Vec<u8>)], name: &str) -> Option<&'a [u8]> {
    let wanted = name.to_ascii_lowercase();
    images
        .iter()
        .find(|(n, _)| *n == wanted)
        .map(|(_, d)| d.as_slice())
}

/// Finds an image whose name contains a marker, for the sound boards.
///
/// Sound images are named after the chip position — `u21`, `u22`, `u4` — but
/// with a game-specific prefix and suffix that the manifest does not record.
/// An override row, resolved against the zip into the shape [`Whitestar`]'s
/// loader takes — the same shape detection produces, so there is one loader
/// and two ways of arriving at it.
fn detected_from_row<'a>(
    game: vpw_ws::games::Game,
    images: &'a [(String, Vec<u8>)],
) -> Result<vpw_ws::games::Detected<'a>, String> {
    let cpu =
        pick_like(images, game.cpu).ok_or_else(|| format!("'{}' is not in the zip", game.cpu))?;
    let images_for = |name: &str| pick_like(images, name);
    let sound = match game.sound {
        vpw_ws::games::Sound::At91 { bios, u7, samples } => {
            match (images_for(bios), images_for(u7), samples.map(images_for)) {
                (Some(bios), Some(u7), [Some(a), Some(b), Some(c), Some(d)]) => {
                    Some(vpw_ws::games::DetectedSound::At91 {
                        bios,
                        u7,
                        samples: [a, b, c, d],
                    })
                }
                _ => None,
            }
        }
        vpw_ws::games::Sound::Bsmt { u7, samples } => {
            match (images_for(u7), samples.map(images_for)) {
                (Some(u7), [Some(a), Some(b), Some(c), Some(d)]) => {
                    Some(vpw_ws::games::DetectedSound::Bsmt {
                        u7,
                        samples: [a, b, c, d],
                    })
                }
                _ => None,
            }
        }
    };
    Ok(vpw_ws::games::Detected {
        cpu,
        display: pick_like(images, game.display),
        sound,
        boards: game.boards,
        fast_flips: game.fast_flips,
    })
}

fn pick_like<'a>(images: &'a [(String, Vec<u8>)], marker: &str) -> Option<&'a [u8]> {
    images
        .iter()
        .find(|(n, _)| n.contains(marker))
        .map(|(_, d)| d.as_slice())
}

/// One player's score on a backglass with a window per player: which of
/// [`Machine::segments`] it is, and whether they are the fourteen-stroke
/// alphanumeric kind or the seven-stroke numeric kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreGroup {
    pub digits: std::ops::Range<usize>,
    pub alphanumeric: bool,
}

/// A System 80 or 80A's four players, in PinMAME's own layout
/// (`gts80games.c:26`): each bank of sixteen holds two players, at positions
/// two and nine, seven digits apiece — a System 80 lights six of the seven,
/// and the seventh cell stays dark. [`Machine::segments`] hands over bank
/// zero then bank one, so players three and four are sixteen further on.
pub fn gts80_score_groups() -> Vec<ScoreGroup> {
    [2..9, 9..16, 18..25, 25..32]
        .into_iter()
        .map(|digits| ScoreGroup {
            digits,
            alphanumeric: false,
        })
        .collect()
}

/// A System 11's four players: seven digits each, two to a row, the top row
/// alphanumeric and the bottom numeric. [`Machine::segments`] packs each row
/// to its fourteen shown slots (`vpw_s11::display::visible_slots`), so the
/// second row starts at fourteen.
pub fn s11_score_groups() -> Vec<ScoreGroup> {
    [
        (0..7, true),
        (7..14, true),
        (14..21, false),
        (21..28, false),
    ]
    .into_iter()
    .map(|(digits, alphanumeric)| ScoreGroup {
        digits,
        alphanumeric,
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pulse(controller: &Controller, bits: u8) {
        let mut board = controller.machine.board.borrow_mut();
        let Hardware::S11(b) = &mut *board else {
            unreachable!()
        };
        b.board.solenoids.set_low(0.0, bits);
        for _ in 0..8 {
            b.board.solenoids.refresh();
        }
    }

    fn changes(controller: &Controller) -> Vec<(i32, i32)> {
        let array = controller
            .get("ChangedSolenoids", &[])
            .unwrap()
            .to_array()
            .unwrap();
        let a = array.borrow();
        (0..=a.bounds[0])
            .map(|i| {
                let field = |j| a.get(&[i, j]).unwrap().to_int().unwrap();
                (field(0), field(1))
            })
            .collect()
    }

    #[test]
    fn gottlieb_lamp_reads_and_changes_share_zero_based_numbers() {
        let machine = Rc::new(Machine::new());
        let controller = Controller::new(machine.clone(), Rc::new(NoRoms));
        let mut board = vpw_gts80::Board::new(vec![0xea; 2048], vec![0; 4096], vec![0; 4096]);
        board.mem.io.lamps[0] = 1;
        board.mem.io.lamps[3] = 1;
        board.mem.io.lamps[11] = 8;
        *machine.board.borrow_mut() = Hardware::Gts80(Box::new(board));
        let lamp = |n| {
            controller
                .get("Lamp", &[Value::Long(n)])
                .unwrap()
                .to_int()
                .unwrap()
                != 0
        };
        assert!(lamp(0) && lamp(12) && lamp(47));
        assert!(!lamp(4) && !lamp(20));
        assert_eq!(machine.changed_lamps(), [(0, true), (12, true), (47, true)]);
        assert!(machine.changed_lamps().is_empty());
        if let Hardware::Gts80(b) = &mut *machine.board.borrow_mut() {
            b.mem.io.lamps[3] = 0;
        }
        assert!(!lamp(12));
        assert_eq!(machine.changed_lamps(), [(12, false)]);
    }

    #[test]
    fn solmask_modes_present_full_coil_pulses_and_releases() {
        let controller = Controller::new(Rc::new(Machine::new()), Rc::new(NoRoms));
        for (mode, full) in [(0, 1), (1, 255), (2, 255)] {
            controller
                .set("SolMask", &[Value::Long(2)], Value::Long(mode), false)
                .unwrap();
            pulse(&controller, 8);
            assert_eq!(changes(&controller), [(4, full)]);
            assert!(changes(&controller).is_empty());
            pulse(&controller, 0);
            assert_eq!(changes(&controller), [(4, 0)]);
        }
        assert_eq!(
            [output_byte(-0.1), output_byte(0.5), output_byte(1.5)],
            [0, 127, 255]
        );
    }

    #[test]
    fn solmask_preserves_signed_halves_and_consumes_hidden_edges() {
        let controller = Controller::new(Rc::new(Machine::new()), Rc::new(NoRoms));
        let set = |index, value| {
            controller
                .set("SolMask", &[Value::Long(index)], Value::Long(value), false)
                .unwrap()
        };
        let get = |index| {
            controller
                .get("SolMask", &[Value::Long(index)])
                .unwrap()
                .to_int()
                .unwrap()
        };
        assert_eq!((get(0), get(1), get(2)), (-1, -1, 0));
        set(1, 0x1234);
        set(0, -2);
        set(2, 2);
        set(2, 3);
        assert_eq!((get(0), get(1), get(2)), (-2, 0x1234, 2));
        pulse(&controller, 3);
        assert_eq!(changes(&controller), [(2, 255)]);
        set(0, -1);
        assert!(changes(&controller).is_empty());
        pulse(&controller, 0);
        assert_eq!(changes(&controller), [(1, 0), (2, 0)]);
    }

    #[test]
    fn four_players_fit_two_banks_of_sixteen() {
        let g = gts80_score_groups();
        assert_eq!(g.len(), 4);
        assert!(g.iter().all(|s| s.digits.len() == 7 && s.digits.end <= 32));
        assert_eq!(g[2].digits.start, 16 + g[0].digits.start);
    }

    #[test]
    fn a_system_11_row_holds_two_players() {
        let g = s11_score_groups();
        assert_eq!(g[1].digits.end, 14, "the top row is fourteen slots");
        assert!(g[0].alphanumeric && !g[3].alphanumeric);
    }

    #[test]
    fn spike_archives_cannot_fall_back_to_expanding_every_member() {
        let machine = Machine::new();
        for set in [
            "GBUST_117H",
            "primus_103",
            "primus_104",
            "gbust_113h",
            "pabst_101",
            "pabst_102",
            "wnbjm_155",
        ] {
            let reason = machine.load(set, b"not a ZIP", None).unwrap_err();
            assert!(reason.contains("SPIKE 1"), "{reason}");
            assert!(!machine.is_running());
        }
    }

    #[test]
    fn every_lamp_has_a_number_the_board_answers_for() {
        // The number goes back to the board on the very next line
        // (`board.lamp_lit(number)`), so the two have to agree on what a number
        // means. They did not: the numbering here was WPC's `col*10 + row + 1`
        // and the board's is a System 11's straight 1 to 64, so the last two
        // columns asked about lamps that do not exist, always came back dark,
        // and were therefore never reported as having changed — sixteen bulbs
        // the table was never told about.
        //
        // Checking the round trip and not the formula: restating `i + 1` in a
        // test proves nothing, whereas this fails the moment either side moves.
        //
        // Sixty-four of them, because this is about a System 11's matrix. A
        // Whitestar has twice as many and numbers them on its own board.
        for i in 0..64usize {
            let number = lamp_number(i);
            let position = vpw_s11::matrix_position(number);
            assert_eq!(
                position,
                Some((i / 8, 1 << (i % 8))),
                "lamp {i} was reported as number {number}, which the board reads as {position:?}"
            );
        }
    }

    #[test]
    fn known_wpc_set_never_falls_through_to_whitestar_detection() {
        let machine = Machine::new();
        assert!(
            machine
                .load("TZ_92", &[], None)
                .unwrap_err()
                .contains("WPC")
        );
        assert!(!machine.is_running());
    }

    #[test]
    fn changed_reports_each_change_once() {
        // A table polls this from a timer and expects each change once.
        // Reporting a lamp every poll is how a port ends up with lamps that
        // never go off.
        let m = Machine::new();
        // With no ROM the board reports nothing, so the record stays empty
        // and the second read is empty too.
        assert!(m.changed_lamps().is_empty());
        assert!(m.changed_lamps().is_empty());
    }

    #[test]
    fn a_row_is_a_pair_the_script_can_index() {
        // The shape a table's lamp loop reads: `chgLamp(ii, 0)` is the number
        // and `chgLamp(ii, 1)` the state, on **one** two-dimensional array.
        let v = two_column_array(&[(16, 1), (17, 0)]);
        let array = v.to_array().unwrap();
        let array = array.borrow();
        assert_eq!(array.dimensions(), 2, "it has to be two-dimensional");
        assert_eq!(array.bounds, vec![1, 1], "two rows, two columns");

        assert_eq!(array.get(&[0, 0]).unwrap().to_number().unwrap(), 16.0);
        assert_eq!(array.get(&[0, 1]).unwrap().to_number().unwrap(), 1.0);
        assert_eq!(array.get(&[1, 0]).unwrap().to_number().unwrap(), 17.0);
        assert_eq!(array.get(&[1, 1]).unwrap().to_number().unwrap(), 0.0);
    }

    #[test]
    fn nothing_changed_is_still_an_array() {
        // `If Not IsEmpty(chgLamp) Then For ii = 0 To UBound(chgLamp)` — the
        // guard is on emptiness, so an empty result still has to answer
        // `UBound` with -1 rather than raising.
        let v = two_column_array(&[]);
        let array = v.to_array().unwrap();
        assert_eq!(array.borrow().bounds[0], -1);
    }

    #[test]
    fn an_unknown_set_is_refused_by_name() {
        let m = Machine::new();
        let e = m.load("no_such_game", &[], None).unwrap_err();
        assert!(e.contains("no_such_game"), "{e}");
    }

    #[test]
    fn a_machine_with_no_rom_does_not_pretend_to_run() {
        let m = Machine::new();
        assert!(!m.is_running());
        assert!(m.game_name().is_none());
        // And advancing it does nothing rather than panicking.
        m.advance(1.0);
    }
}
