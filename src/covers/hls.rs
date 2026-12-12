#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    pub uri: String,
    pub width: u32,
    pub height: u32,
    pub bandwidth: u64,
    pub hevc: bool,
    pub fps: f32,
}

fn attr<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = line;
    while let Some(at) = rest.find(name) {
        let before = rest[..at].chars().last();
        let tail = &rest[at + name.len()..];
        if matches!(before, None | Some(',') | Some(':')) && tail.starts_with('=') {
            let value = &tail[1..];
            return Some(if let Some(quoted) = value.strip_prefix('"') {
                &quoted[..quoted.find('"').unwrap_or(quoted.len())]
            } else {
                &value[..value.find(',').unwrap_or(value.len())]
            });
        }
        rest = tail;
    }
    None
}

fn resolve(base: &str, uri: &str) -> String {
    if uri.contains("://") {
        return uri.to_string();
    }
    if uri.starts_with('/') {
        let origin_end = base.find("://").map(|i| i + 3).and_then(|i| base[i..].find('/').map(|j| i + j)).unwrap_or(base.len());
        return format!("{}{uri}", &base[..origin_end]);
    }
    let dir = &base[..base.rfind('/').map(|i| i + 1).unwrap_or(0)];
    format!("{dir}{uri}")
}

pub fn variants(master: &str, base: &str) -> Vec<Variant> {
    let mut out = Vec::new();
    let mut lines = master.lines().map(str::trim);
    while let Some(line) = lines.next() {
        let Some(info) = line.strip_prefix("#EXT-X-STREAM-INF:") else { continue };
        let Some(uri) = lines.by_ref().find(|l| !l.is_empty() && !l.starts_with('#')) else { break };
        let Some((w, h)) = attr(info, "RESOLUTION").and_then(|r| r.split_once('x')) else { continue };
        let (Ok(width), Ok(height)) = (w.parse(), h.parse()) else { continue };
        let codecs = attr(info, "CODECS").unwrap_or_default();
        out.push(Variant {
            uri: resolve(base, uri),
            width,
            height,
            bandwidth: attr(info, "AVERAGE-BANDWIDTH").or_else(|| attr(info, "BANDWIDTH")).and_then(|b| b.parse().ok()).unwrap_or(0),
            hevc: codecs.contains("hvc1") || codecs.contains("hev1"),
            fps: attr(info, "FRAME-RATE").and_then(|f| f.parse().ok()).filter(|f: &f32| *f > 1.0).unwrap_or(30.0),
        });
    }
    out
}

pub fn duration(playlist: &str) -> Option<f64> {
    let mut total = 0.0;
    let mut ended = false;
    for line in playlist.lines().map(str::trim) {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            total += info.split(',').next()?.trim().parse::<f64>().ok()?;
        } else if line == "#EXT-X-ENDLIST" {
            ended = true;
        }
    }
    (ended && total > 0.0).then_some(total)
}

pub fn choose(variants: &[Variant], want_height: u32) -> Option<&Variant> {
    let fits = variants.iter().filter(|v| v.height <= want_height).map(|v| v.height).max();
    let height = fits.or_else(|| variants.iter().map(|v| v.height).min())?;
    let at: Vec<&Variant> = variants.iter().filter(|v| v.height == height).collect();
    let avc = at.iter().any(|v| !v.hevc);
    at.into_iter().filter(|v| !avc || !v.hevc).max_by_key(|v| v.bandwidth)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASTER: &str = r#"#EXTM3U
#EXT-X-VERSION:7
#EXT-X-I-FRAME-STREAM-INF:BANDWIDTH=1,CODECS="avc1.64001f",RESOLUTION=486x486,URI="iframes.m3u8"
#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=3827130,_AVG-BANDWIDTH=3827130,BANDWIDTH=5095616,VIDEO-RANGE=SDR,CODECS="avc1.640020",FRAME-RATE=30.000,RESOLUTION=1080x1080
v_1080_low.m3u8
#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=9980657,BANDWIDTH=11987575,CODECS="avc1.640020",FRAME-RATE=30.000,RESOLUTION=1080x1080
https://cdn.example/v_1080_high.m3u8
#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=12000000,BANDWIDTH=13000000,CODECS="hvc1.2.20000000.L123.B0",FRAME-RATE=30.000,RESOLUTION=1080x1080
v_1080_hevc.m3u8
#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=2799106,BANDWIDTH=3812622,CODECS="avc1.64001f",FRAME-RATE=24.000,RESOLUTION=960x960
/abs/v_960.m3u8
#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=20000000,BANDWIDTH=25000000,CODECS="hvc1.2.20000000.H150.B0",FRAME-RATE=30.000,RESOLUTION=2160x2160
v_2160.m3u8
"#;

    #[test]
    fn parses_stream_variants_only() {
        let v = variants(MASTER, "https://host.example/a/b/master.m3u8");
        assert_eq!(v.len(), 5);
        assert_eq!(v[0].uri, "https://host.example/a/b/v_1080_low.m3u8");
        assert_eq!(v[1].uri, "https://cdn.example/v_1080_high.m3u8");
        assert_eq!(v[3].uri, "https://host.example/abs/v_960.m3u8");
        assert_eq!((v[0].width, v[0].height, v[0].bandwidth), (1080, 1080, 3827130));
        assert!(v[2].hevc && !v[0].hevc);
        assert_eq!(v[3].fps, 24.0);
    }

    #[test]
    fn prefers_h264_at_the_wanted_size() {
        let v = variants(MASTER, "https://host.example/master.m3u8");
        assert!(choose(&v, 1080).unwrap().uri.ends_with("v_1080_high.m3u8"));
        assert!(choose(&v, 2160).unwrap().uri.ends_with("v_2160.m3u8"));
        assert!(choose(&v, 1000).unwrap().uri.ends_with("v_960.m3u8"));
        assert!(choose(&v, 300).unwrap().uri.ends_with("v_960.m3u8"));
        assert!(choose(&[], 1080).is_none());
    }

    #[test]
    fn sums_segment_durations_of_finished_playlists() {
        let media = "#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-MAP:URI=\"v.mp4\",BYTERANGE=\"966@0\"\n#EXTINF:3.66667,\t\n#EXT-X-BYTERANGE:3032741@966\nv.mp4\n#EXTINF:3.66667,\t\n#EXT-X-BYTERANGE:4311955@3033707\nv.mp4\n#EXTINF:7.33333,\nv.mp4\n#EXT-X-ENDLIST\n";
        assert!((duration(media).unwrap() - 14.66667).abs() < 1e-4);
        assert_eq!(duration(&media.replace("#EXT-X-ENDLIST\n", "")), None);
        assert_eq!(duration("#EXTM3U\n#EXT-X-ENDLIST\n"), None);
    }
}
