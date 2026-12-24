//! `vemakuia-snapshot`: system snapshots around package changes and starts (VemakuiaOS).

fn main() {
    std::process::exit(vemakuia_helperd_rs::snapshot_modes::cli(std::env::args().skip(1).collect()));
}
