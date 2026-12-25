fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(thanksos_wm_rs::run(&args));
}
