//! The GLDF app on the desktop.
//!
//!   gldf-app                                   the app (the GLDF editor)
//!   gldf-app product.gldf                      the app with a product
//!   gldf-app luminaire.ldt                     … with a luminaire to make a product from
//!   gldf-app --screen lisp-console
//!   gldf-app product.gldf --screen gldf --link "page=variants" --shot out.png \
//!       [--size 1000x1400] [--dark] [--lang de] [--whole]
//!
//! `--shot` draws the screen off screen and writes a PNG (no window);
//! `--wire` sends every event and patch through JSON; `--save-dir DIR`
//! writes saved files there without asking; `--seconds N` closes the window
//! after N seconds and says how many frames it drew. For a picture:
//! `--press NODE` presses a button, `--open FILE` gives the screen a file as
//! its file dialog would, `--send JSON` sends an event as the protocol
//! writes it; each waits for what the screen makes of it (`--wait S`: at
//! most that long, 5 s when not given).

fn main() {
    gldf_rs_desktop::run::main();
}
