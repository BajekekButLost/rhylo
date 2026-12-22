use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use futures::StreamExt;
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant};

const BUS: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const NO_CHOOSER: &str = "No file chooser is available. Type the path or drop the file here instead";

type Filter = (String, Vec<(u32, String)>);

fn token() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("rhylo_{}_{nanos:x}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

pub async fn pick_video(title: &str) -> Result<Option<PathBuf>, String> {
    open(title).await.map_err(|_| NO_CHOOSER.to_string())
}

async fn open(title: &str) -> zbus::Result<Option<PathBuf>> {
    let conn = Connection::session().await?;
    let sender = conn.unique_name().map(|n| n.as_str().trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let token = token();
    let request = Proxy::new(&conn, BUS, format!("{PATH}/request/{sender}/{token}"), "org.freedesktop.portal.Request").await?;
    let mut answers = request.receive_signal("Response").await?;
    let chooser = Proxy::new(&conn, BUS, PATH, "org.freedesktop.portal.FileChooser").await?;
    let filters: Vec<Filter> = vec![
        ("Videos and GIFs".into(), vec![(1, "video/*".into()), (1, "image/gif".into()), (1, "image/webp".into()), (1, "image/apng".into()), (0, "*.[aA][pP][nN][gG]".into())]),
        ("All files".into(), vec![(0, "*".into())]),
    ];
    let options: HashMap<&str, Variant<'_>> = HashMap::from([
        ("handle_token", Variant::from(token.as_str())),
        ("accept_label", Variant::from("Choose")),
        ("filters", Variant::from(filters)),
    ]);
    let _handle: OwnedObjectPath = chooser.call("OpenFile", &("", title, options)).await?;
    let Some(answer) = answers.next().await else { return Ok(None) };
    let body = answer.body();
    let (code, results): (u32, HashMap<String, OwnedVariant>) = body.deserialize()?;
    if code != 0 {
        return Ok(None);
    }
    let uris: Vec<String> = results.get("uris").and_then(|v| v.try_clone().ok()).and_then(|v| v.try_into().ok()).unwrap_or_default();
    Ok(uris.first().and_then(|u| crate::covers::own::local_path(u).ok()))
}
