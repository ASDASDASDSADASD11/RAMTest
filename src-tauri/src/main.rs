// No console window in a release build; the log goes to the debugger and to
// %APPDATA%\RAMTest when RAMTEST_LOG is set.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    ramtest_lib::run();
}
