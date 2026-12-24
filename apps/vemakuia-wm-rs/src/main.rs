fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(vemakuia_wm_rs::run(&args));
}
