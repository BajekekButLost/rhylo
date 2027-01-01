use std::io::Write;
use std::path::{Path, PathBuf};

use crate::covers::own::Shelf;
use crate::covers::store::Found;

const FPS: u32 = 15;
const FRAMES: u32 = 60;
const SQUARE: (u32, u32) = (240, 240);
const TALL: (u32, u32) = (240, 320);

fn draw(out: &mut impl Write, (w, h): (u32, u32)) -> std::io::Result<()> {
    writeln!(out, "YUV4MPEG2 W{w} H{h} F{FPS}:1 Ip A1:1 C420jpeg")?;
    let turn = std::f32::consts::TAU;
    for frame in 0..FRAMES {
        let t = frame as f32 / FRAMES as f32 * turn;
        let wave = |x: u32, y: u32, scale: f32, shift: f32| {
            let (x, y) = (x as f32 * scale / w as f32, y as f32 * scale / h as f32);
            ((x * turn + t).sin() + (y * turn - t + shift).cos()) * 0.25 + 0.5
        };
        writeln!(out, "FRAME")?;
        let luma = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| (70.0 + 110.0 * wave(x, y, 1.0, 0.0)) as u8);
        let chroma = |scale: f32, shift: f32| (0..h / 2).flat_map(|y| (0..w / 2).map(move |x| (x, y))).map(move |(x, y)| (70.0 + 120.0 * wave(x, y, scale, shift)) as u8);
        let bytes: Vec<u8> = luma.chain(chroma(1.0, 1.5)).chain(chroma(1.0, 3.5)).collect();
        out.write_all(&bytes)?;
    }
    Ok(())
}

fn write(path: &Path, size: (u32, u32)) -> std::io::Result<()> {
    let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
    draw(&mut file, size)?;
    file.flush()
}

pub async fn make(home: PathBuf, client: reqwest::Client) -> Result<(String, Found), String> {
    let paths = [("square.y4m", SQUARE), ("tall.y4m", TALL)].map(|(name, size)| (home.join(name), size));
    let files = paths.clone();
    tokio::task::spawn_blocking(move || files.iter().try_for_each(|(path, size)| write(path, *size)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("could not draw the test video: {e}"))?;
    let shelf = Shelf::default();
    let square = shelf.take(&client, &paths[0].0.to_string_lossy(), SQUARE.0).await?;
    let tall = shelf.take(&client, &paths[1].0.to_string_lossy(), TALL.0).await?;
    let art = shelf.add("Test Album", "Test Artist", Some(square), Some(tall)).await?;
    let found = shelf.found(&art.id).ok_or("the test video was not saved")?;
    Ok((art.id, found))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_have_the_size_their_header_promises() {
        let mut out = Vec::new();
        draw(&mut out, TALL).unwrap();
        let header = out.iter().position(|b| *b == b'\n').unwrap() + 1;
        let frame = "FRAME\n".len() + (TALL.0 * TALL.1 * 3 / 2) as usize;
        assert_eq!(out.len(), header + frame * FRAMES as usize);
    }
}
