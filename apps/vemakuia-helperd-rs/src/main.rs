fn main() {
    std::process::exit(vemakuia_helperd_rs::cli::run(std::env::args().skip(1).collect()));
}
