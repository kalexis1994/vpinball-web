//! Indices shared by the Rust atlas baker and the UI painter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Icon {
    Back,
    Previous,
    Next,
    Settings,
    Search,
    Library,
    Folder,
    Add,
    Export,
    Remove,
    Keyboard,
    Gamepad,
    Camera,
    Speaker,
    Display,
    Fullscreen,
    ExitFullscreen,
    Monitor,
    Play,
    Pause,
    Quit,
    Info,
    Reset,
    Filter,
    External,
    Lock,
    Check,
    Close,
}

pub const TILE: usize = 32;
pub const STRIP_WIDTH: usize = 1024;
