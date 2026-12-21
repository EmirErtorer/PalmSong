//! Writes lyrics on the graphics card for PalmSong, which starts it when it needs it
//! (`engine::song::card`). It's a program of its own because a bad graphics driver can crash the
//! program that uses it, and the music should go on.
// No console window on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    engine::song::card::serve();
}
