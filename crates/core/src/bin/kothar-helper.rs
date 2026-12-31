//! The helpers of `kothar_core::helper` as a program of their own, for the App
//! Store edition. See `kothar_core::edition`.

fn main() {
    kothar_core::helper::run_if_helper();
    eprintln!("This program is a part of Kothar and does nothing by itself.");
    std::process::exit(2);
}
