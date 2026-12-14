// SPDX-License-Identifier: GPL-3.0-or-later
fn main() {
    let path = std::env::args().nth(1);
    if let Err(e) = main::run(path.as_deref()) {
        eprintln!("lmplayer: {e}");
        std::process::exit(1);
    }
}
