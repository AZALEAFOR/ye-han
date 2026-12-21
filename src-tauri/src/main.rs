// Windows GUI subsystem in every build that is not a debug build. A release EXE
// never has a console. (Debug builds keep stderr for developers only.)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    yehan_lib::run();
}
