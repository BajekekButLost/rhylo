use serde::{Deserialize, Serialize};

pub const PORTS: std::ops::RangeInclusive<u16> = 47815..=47824;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase")]
pub enum Inbound {
    Init {
        key: String,
        #[serde(rename = "dataDir")]
        data_dir: String,
    },
    Call {
        id: u64,
        method: Method,
        arg: serde_json::Value,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Method {
    #[serde(rename = "getLyrics")]
    GetLyrics,
    #[serde(rename = "search")]
    Search,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase")]
pub enum Outbound {
    Ready,
    Fatal {
        message: String,
    },
    Challenge {
        active: bool,
        #[serde(default)]
        dismissed: bool,
    },
    Ok {
        id: u64,
        body: serde_json::Value,
    },
    Err {
        id: u64,
        code: String,
        #[serde(default)]
        message: String,
        #[serde(default)]
        status: u16,
        #[serde(default)]
        retryable: bool,
    },
}

pub fn run() -> i32 {
    let line = serde_json::to_string(&Outbound::Fatal {
        message: "the Spicy Lyrics bridge isn't built yet".into(),
    })
    .unwrap_or_default();
    println!("{line}");
    1
}
