//! `thanksos-snapshot`: system snapshots around package changes and starts (ThanksOS).

fn main() {
    std::process::exit(thanksos_helperd_rs::snapshot_modes::cli(std::env::args().skip(1).collect()));
}
