use super::{Outbound, emit};

pub fn run(_key: String, _data_dir: String, _embed: bool) -> i32 {
    emit(&Outbound::Fatal {
        message: "The Spicy Lyrics check isn't available on Windows yet".into(),
    });
    1
}
