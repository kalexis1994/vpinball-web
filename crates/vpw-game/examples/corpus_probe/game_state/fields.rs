//! Pinball Memory Maps uses CPU addresses. The extracted fields in
//! tools/game_state_maps.json list bytes in most significant first order.
use serde_json::Value;
use vpw_game::controller::Machine;

const MAPS: &str = include_str!("../../../../../tools/game_state_maps.json");

#[derive(Debug, PartialEq, Clone, Copy)]
pub(super) struct Sample {
    pub ball: Option<u8>,
    pub total: Option<u8>,
    pub players: Option<u8>,
    pub extra: Option<u8>,
    pub over: bool,
    pub score: Option<u64>,
}

struct Field {
    bytes: Vec<usize>,
    mask: u8,
    encoding: Encoding,
    multiplier: u64,
    offset: u64,
}

enum Encoding {
    Integer,
    Bcd { leading_blanks: bool },
    Flag { invert: bool, pending_mask: u8 },
}

impl Field {
    fn parse(data: &Value) -> Option<Self> {
        let bytes: Vec<_> = data["bytes"]
            .as_array()?
            .iter()
            .map(|v| usize::try_from(v.as_u64()?).ok())
            .collect::<Option<_>>()?;
        if bytes.is_empty() || bytes.len() > 8 {
            return None;
        }
        Some(Self {
            bytes,
            mask: u8::try_from(data["mask"].as_u64().unwrap_or(255)).ok()?,
            encoding: match data["encoding"].as_str()? {
                "int" => Encoding::Integer,
                "bcd" => Encoding::Bcd {
                    leading_blanks: false,
                },
                "display_bcd" => Encoding::Bcd {
                    leading_blanks: true,
                },
                "bool" => Encoding::Flag {
                    invert: data["invert"].as_bool().unwrap_or(false),
                    pending_mask: u8::try_from(data["pending_mask"].as_u64().unwrap_or(0)).ok()?,
                },
                _ => return None,
            },
            multiplier: data["scale"].as_u64().unwrap_or(1),
            offset: data["offset"].as_u64().unwrap_or(0),
        })
    }

    fn read(&self, read: impl Fn(usize) -> Option<u8>) -> Option<u64> {
        let mut value = 0u64;
        let mut has_digit = false;
        for &address in &self.bytes {
            let raw = read(address)?;
            let byte = raw & self.mask;
            match self.encoding {
                Encoding::Bcd { leading_blanks } => {
                    for digit in [byte >> 4, byte & 15] {
                        // System 80 blanks leading digits while driving the display.
                        if leading_blanks && !has_digit && digit == 15 {
                            continue;
                        }
                        if digit > 9 {
                            return None;
                        }
                        has_digit = true;
                        value = value * 10 + u64::from(digit);
                    }
                }
                Encoding::Integer => value = value * 256 + u64::from(byte),
                Encoding::Flag {
                    invert,
                    pending_mask,
                } => {
                    if raw & pending_mask != 0 {
                        return None;
                    }
                    return Some(u64::from((byte != 0) ^ invert));
                }
            }
        }
        if matches!(self.encoding, Encoding::Bcd { .. }) && !has_digit {
            return None;
        }
        value.checked_mul(self.multiplier)?.checked_add(self.offset)
    }
}

pub(super) struct GameMap {
    pub platform: String,
    ball: Field,
    total: Field,
    players: Field,
    extra: Option<Field>,
    over: Field,
    score: Field,
}

impl GameMap {
    pub fn for_set(set: &str) -> Option<Self> {
        if set.eq_ignore_ascii_case("gbust_117h") {
            // From the LE 1.17.0 ELF, separate from the external memory maps.
            // sys_gs_flags bit 4 is Game Over. Bit 3 stays set during endgame
            // processing, including bonus and match. Wait for it to clear.
            return Self::parse(&serde_json::json!({
                "platform":"SPIKE 1",
                "current_ball":{"bytes":[0x310ce9],"encoding":"int"},
                "ball_count":{"bytes":[0x524770],"encoding":"int"},
                "player_count":{"bytes":[0x537db4],"encoding":"int"},
                "extra_balls":{"bytes":[0x537968],"encoding":"int"},
                "game_over":{"bytes":[0x52e888],"encoding":"bool","mask":0x10,"pending_mask":0x08},
                "score":{"bytes":[0x53841f,0x53841e,0x53841d,0x53841c,0x53841b,0x53841a,0x538419,0x538418],"encoding":"int"}
            }));
        }
        let maps: Value = serde_json::from_str(MAPS).expect("embedded game state maps");
        Self::parse(maps["sets"].get(set.to_ascii_lowercase())?)
    }

    fn parse(map: &Value) -> Option<Self> {
        Some(Self {
            platform: map["platform"].as_str()?.to_owned(),
            ball: Field::parse(&map["current_ball"])?,
            total: Field::parse(&map["ball_count"])?,
            players: Field::parse(&map["player_count"])?,
            extra: Field::parse(&map["extra_balls"]),
            over: Field::parse(&map["game_over"])?,
            score: Field::parse(&map["score"])?,
        })
    }

    pub fn sample(&self, machine: &Machine) -> Option<Sample> {
        self.decode(|address| machine.ram_byte(address))
    }

    pub(super) fn decode(&self, read: impl Fn(usize) -> Option<u8>) -> Option<Sample> {
        let number = |field: &Field| u8::try_from(field.read(&read)?).ok();
        Some(Sample {
            ball: number(&self.ball),
            total: number(&self.total),
            players: number(&self.players),
            extra: self.extra.as_ref().and_then(number),
            over: self.over.read(&read)? != 0,
            score: self.score.read(&read),
        })
    }
}
