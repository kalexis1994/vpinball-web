//! Touch down and up can arrive between two emulated switch scans. Keep
//! short taps closed in machine time, even when the display misses a frame.
use vpw_game::Game;

#[derive(Default)]
struct Contact {
    held: bool,
    remaining_ms: u8,
}

impl Contact {
    fn press(&mut self) -> bool {
        let fresh = !self.held && self.remaining_ms == 0;
        self.held = true;
        self.remaining_ms = 60;
        fresh
    }

    fn release(&mut self) -> bool {
        std::mem::take(&mut self.held) && self.remaining_ms == 0
    }

    fn tick(&mut self) -> bool {
        if self.remaining_ms == 0 {
            return false;
        }
        self.remaining_ms -= 1;
        self.remaining_ms == 0 && !self.held
    }
}

#[derive(Default)]
pub(super) struct TouchSwitches {
    coin: Contact,
    start: Contact,
    plunger: Contact,
}

impl TouchSwitches {
    pub fn coin(&mut self, game: &mut Game) {
        if self.coin.press() {
            game.key("Digit5", true);
        }
        self.coin.release();
    }

    pub fn start(&mut self, game: &mut Game, pressed: bool) {
        let changed = if pressed {
            self.start.press()
        } else {
            self.start.release()
        };
        if changed {
            game.key("Digit1", pressed);
        }
    }

    pub fn pull(&mut self, game: &mut Game, amount: f32) {
        if !self.plunger.held {
            self.plunger.press();
        }
        game.hold_plunger(amount);
    }

    pub fn release(&mut self, game: &mut Game) {
        if self.plunger.release() {
            game.let_go_of_plunger();
        }
    }

    pub fn tick(&mut self, game: &mut Game) {
        if self.coin.tick() {
            game.key("Digit5", false);
        }
        if self.start.tick() {
            game.key("Digit1", false);
        }
        if self.plunger.tick() {
            game.let_go_of_plunger();
        }
    }

    pub fn cancel(&mut self, game: &mut Game) {
        if self.coin.remaining_ms > 0 {
            game.key("Digit5", false);
        }
        if self.start.held || self.start.remaining_ms > 0 {
            game.key("Digit1", false);
        }
        game.let_go_of_plunger();
        *self = Self::default();
    }
}
