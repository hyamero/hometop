fn main() -> std::io::Result<()> {
    if std::env::args().any(|arg| arg == "--version") {
        println!("{}", hometop::VERSION);
        return Ok(());
    }
    hometop::app::run()
}
