/// Writes one line to the log, with the UTC time.
pub fn write(message: std::fmt::Arguments) {
    let time = notes::now();
    let clock = time.rem_euclid(86_400);
    let day = notes::day(time);
    eprintln!("{day} {:02}:{:02}:{:02} {message}", clock / 3600, clock / 60 % 60, clock % 60);
}

#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => { $crate::log::write(format_args!($($arg)*)) };
}
