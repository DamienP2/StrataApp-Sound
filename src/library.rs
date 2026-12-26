//! La bibliothèque : les fichiers son importés, transcodés par ffmpeg en WAV stéréo 48 kHz
//! (float 32 bits), dans le dossier que donne le Core (`STRATA_STORAGE_SOUNDS`). Leur liste et
//! leurs crêtes (la forme d'onde) sont dans `sounds.json`.
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};

use crate::mixer::{Loudness, Pcm, CH, RATE};

/// Le nombre de crêtes gardées par son.
pub const PEAKS: usize = 240;
/// L'en-tête des WAV écrits ici : RIFF, fmt (18 octets), fact, data.
const HEADER: u64 = 58;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Sound {
    pub id: String,
    pub name: String,
    pub file: String,
    pub dur_ms: u64,
    pub frames: u64,
    pub size: u64,
    pub created: u64,
    /// Les crêtes (0 à 255), `PEAKS` en tout.
    pub peaks: Vec<u8>,
    /// La sonie du son entier (LUFS) ; None : pas encore mesurée (importé avant la 0.3).
    pub lufs: Option<f32>,
}

/// L'en-tête d'un WAV stéréo 48 kHz en float 32 bits de `frames` images.
pub fn wav_header(frames: u64) -> Vec<u8> {
    let data = (frames * CH as u64 * 4) as u32;
    let mut h = Vec::with_capacity(HEADER as usize);
    h.extend(b"RIFF");
    h.extend((HEADER as u32 - 8 + data).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(18u32.to_le_bytes());
    h.extend(3u16.to_le_bytes());
    h.extend((CH as u16).to_le_bytes());
    h.extend((RATE as u32).to_le_bytes());
    h.extend((RATE as u32 * CH as u32 * 4).to_le_bytes());
    h.extend((CH as u16 * 4).to_le_bytes());
    h.extend(32u16.to_le_bytes());
    h.extend(0u16.to_le_bytes());
    h.extend(b"fact");
    h.extend(4u32.to_le_bytes());
    h.extend((frames as u32).to_le_bytes());
    h.extend(b"data");
    h.extend(data.to_le_bytes());
    h
}

/// Les crêtes d'un son ramenées à `PEAKS` valeurs.
pub fn reduce(coarse: &[f32]) -> Vec<u8> {
    if coarse.is_empty() {
        return vec![0; PEAKS];
    }
    let n = coarse.len();
    (0..PEAKS)
        .map(|i| {
            let a = i * n / PEAKS;
            let b = ((i + 1) * n / PEAKS).max(a + 1).min(n);
            let p = coarse[a..b].iter().fold(0f32, |m, x| m.max(*x));
            (p.clamp(0.0, 1.0) * 255.0).round() as u8
        })
        .collect()
}

/// Un son lu sur le disque, là où il faut (sans curseur partagé).
pub struct FilePcm {
    file: std::fs::File,
    frames: u64,
}

impl FilePcm {
    pub fn open(path: &Path) -> Result<FilePcm, String> {
        let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        // Lu au plus tôt (le début d'une cartouche part tout de suite).
        // SAFETY: un appel sur un descripteur ouvert, sans mémoire passée.
        unsafe {
            libc::posix_fadvise(
                std::os::fd::AsRawFd::as_raw_fd(&file),
                0,
                0,
                libc::POSIX_FADV_WILLNEED,
            );
        }
        Ok(FilePcm {
            file,
            frames: len.saturating_sub(HEADER) / (CH as u64 * 4),
        })
    }
}

impl Pcm for FilePcm {
    fn read(&self, at: u64, out: &mut [f32]) -> usize {
        let want = (out.len() / CH).min(self.frames.saturating_sub(at) as usize);
        let mut buf = vec![0u8; want * CH * 4];
        let mut got = 0;
        while got < buf.len() {
            match self
                .file
                .read_at(&mut buf[got..], HEADER + at * CH as u64 * 4 + got as u64)
            {
                Ok(0) | Err(_) => break,
                Ok(n) => got += n,
            }
        }
        for (o, b) in out.iter_mut().zip(buf[..got].as_chunks::<4>().0) {
            *o = f32::from_le_bytes(*b);
        }
        got / (CH * 4)
    }

    fn frames(&self) -> u64 {
        self.frames
    }
}

/// La taille d'un son gardé, de `frames` images.
pub fn size(frames: u64) -> u64 {
    HEADER + frames * CH as u64 * 4
}

/// Ce qu'on lit d'un fichier déjà au format de la bibliothèque.
pub struct Scan {
    pub frames: u64,
    coarse: Vec<f32>,
    lufs: f32,
}

/// Lit un tel fichier en entier ; None : ce n'en est pas un.
pub fn scan(path: &Path) -> Option<Scan> {
    let p = FilePcm::open(path).ok()?;
    let frames = p.frames();
    let mut head = vec![0u8; HEADER as usize];
    p.file.read_exact_at(&mut head, 0).ok()?;
    if frames == 0 || head != wav_header(frames) || p.file.metadata().ok()?.len() != size(frames) {
        return None;
    }
    let mut loud = Loudness::default();
    let mut coarse = Vec::new();
    let mut buf = vec![0f32; RATE as usize / 10 * CH];
    let mut at = 0;
    while at < frames {
        let n = p.read(at, &mut buf);
        let got = &buf[..n * CH];
        if n == 0 || got.iter().any(|v| !v.is_finite()) {
            return None;
        }
        loud.push(got);
        coarse.push(got.iter().fold(0f32, |m, x| m.max(x.abs())));
        at += n as u64;
    }
    Some(Scan {
        frames,
        coarse,
        lufs: loud.lufs(),
    })
}

/// Les crêtes rendues pour une partie d'un son (la loupe).
const DETAIL: u64 = 480;
/// Au-delà, une crête vient de morceaux pris dans sa part, pas de tout.
const WHOLE: u64 = 8192;

pub struct Library {
    pub dir: PathBuf,
    meta: PathBuf,
    list: Mutex<Vec<Sound>>,
}

fn ffmpeg() -> PathBuf {
    std::env::var_os("STRATA_FFMPEG")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| "ffmpeg".into())
}

/// Le fichier a-t-il une image (une vidéo) ? Une pochette (« attached pic ») n'en est pas une.
fn has_picture(src: &Path) -> bool {
    let Ok(out) = Command::new(ffmpeg())
        .env("STRATA_TASK", "Sound · import")
        .args(["-hide_banner", "-nostdin", "-i"])
        .arg(src)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
    else {
        return false;
    };
    pictures(&String::from_utf8_lossy(&out.stderr))
}

/// Ce que ffmpeg dit d'un fichier : une piste vidéo qui n'est pas une pochette.
fn pictures(info: &str) -> bool {
    info.lines().any(|l| {
        l.trim_start().starts_with("Stream #")
            && l.contains(": Video:")
            && !l.contains("(attached pic)")
    })
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl Library {
    pub fn open(dir: PathBuf, data: &Path) -> Library {
        if let Err(e) = std::fs::create_dir_all(&dir) {
            tracing::error!("ERROR cannot create {}: {e}", dir.display());
        }
        // Des imports coupés par un arrêt.
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let n = f.file_name().to_string_lossy().into_owned();
            if n.starts_with("import-") && n.ends_with(".tmp") {
                let _ = std::fs::remove_file(f.path());
            }
        }
        let meta = data.join("sounds.json");
        let list: Vec<Sound> = std::fs::read_to_string(&meta)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Library {
            dir,
            meta,
            list: Mutex::new(list),
        }
    }

    pub fn list(&self) -> Vec<Sound> {
        self.list.lock().unwrap().clone()
    }

    pub fn get(&self, id: &str) -> Option<Sound> {
        self.list
            .lock()
            .unwrap()
            .iter()
            .find(|s| s.id == id)
            .cloned()
    }

    fn save(&self, l: &[Sound]) -> Result<(), String> {
        let tmp = self.meta.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(l).unwrap_or_default())
            .and_then(|_| std::fs::rename(&tmp, &self.meta))
            .map_err(|e| e.to_string())
    }

    pub fn path(&self, s: &Sound) -> PathBuf {
        self.dir.join(&s.file)
    }

    /// Un fichier provisoire, à côté des sons.
    pub fn temp(&self, id: &str) -> PathBuf {
        self.dir.join(format!("import-{id}.tmp"))
    }

    /// Prend dans la bibliothèque un fichier déjà à son format.
    pub fn adopt(&self, src: &Path, id: &str, name: &str, scan: Scan) -> Result<Sound, String> {
        let file = format!("{id}.wav");
        std::fs::rename(src, self.dir.join(&file)).map_err(|e| e.to_string())?;
        let s = Sound {
            id: id.into(),
            name: name.trim().chars().take(80).collect(),
            file,
            dur_ms: scan.frames * 1000 / RATE,
            frames: scan.frames,
            size: size(scan.frames),
            created: now_ms(),
            peaks: reduce(&scan.coarse),
            lufs: Some(scan.lufs),
        };
        let mut l = self.list.lock().unwrap();
        l.push(s.clone());
        self.save(&l)?;
        Ok(s)
    }

    /// Les crêtes (0 à 255) d'une partie d'un son, de `from` à `to` (ms).
    pub fn detail(&self, id: &str, from: u64, to: u64) -> Result<Vec<u8>, String> {
        let p = self.pcm(id)?;
        let frame = |ms: u64| ms.saturating_mul(RATE / 1000).min(p.frames());
        let (a, b) = (frame(from), frame(to));
        if b <= a {
            return Err("nothing to show".into());
        }
        let n = DETAIL.min(b - a);
        let mut buf = vec![0f32; WHOLE as usize * CH];
        Ok((0..n)
            .map(|i| {
                let (x, y) = (a + (b - a) * i / n, a + (b - a) * (i + 1) / n);
                let (parts, len) = if y - x <= WHOLE {
                    (1, y - x)
                } else {
                    (8, WHOLE / 8)
                };
                let mut m = 0f32;
                for k in 0..parts {
                    let at = x + (y - x) * k / parts;
                    let got = p.read(at, &mut buf[..len as usize * CH]);
                    m = buf[..got * CH].iter().fold(m, |m, v| m.max(v.abs()));
                }
                (m.clamp(0.0, 1.0) * 255.0).round() as u8
            })
            .collect())
    }

    /// Le son d'un fichier, prêt à jouer.
    pub fn pcm(&self, id: &str) -> Result<Arc<FilePcm>, String> {
        let s = self.get(id).ok_or("no such sound")?;
        FilePcm::open(&self.path(&s)).map(Arc::new)
    }

    /// Mesure la sonie d'un son qui n'en a pas encore ; faux : il n'en reste plus. Un fichier
    /// illisible compte pour muet (pas repris sans fin).
    pub fn measure_one(&self) -> bool {
        let Some(s) = self.list().into_iter().find(|s| s.lufs.is_none()) else {
            return false;
        };
        let mut loud = Loudness::default();
        if let Ok(p) = FilePcm::open(&self.path(&s)) {
            let mut buf = vec![0f32; RATE as usize * CH];
            let mut at = 0;
            loop {
                let n = p.read(at, &mut buf);
                if n == 0 {
                    break;
                }
                loud.push(&buf[..n * CH]);
                at += n as u64;
            }
        }
        let mut l = self.list.lock().unwrap();
        if let Some(x) = l.iter_mut().find(|x| x.id == s.id) {
            x.lufs = Some(loud.lufs());
        }
        if let Err(e) = self.save(&l) {
            tracing::warn!("sounds.json: {e}");
        }
        true
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<Sound, String> {
        let mut l = self.list.lock().unwrap();
        let s = l.iter_mut().find(|s| s.id == id).ok_or("no such sound")?;
        let name = name.trim();
        if !name.is_empty() {
            s.name = name.chars().take(80).collect();
        }
        let out = s.clone();
        self.save(&l)?;
        Ok(out)
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        let mut l = self.list.lock().unwrap();
        let k = l.iter().position(|s| s.id == id).ok_or("no such sound")?;
        let s = l.remove(k);
        self.save(&l)?;
        let _ = std::fs::remove_file(self.dir.join(&s.file));
        Ok(())
    }

    /// Un son fait de ses échantillons (stéréo entrelacé), sans ffmpeg (les essais).
    #[cfg(test)]
    pub fn add_pcm(&self, id: &str, name: &str, pcm: &[f32]) -> Result<Sound, String> {
        let frames = (pcm.len() / CH) as u64;
        let file = format!("{id}.wav");
        let mut data = wav_header(frames);
        for v in pcm {
            data.extend(v.to_le_bytes());
        }
        std::fs::write(self.dir.join(&file), &data).map_err(|e| e.to_string())?;
        let s = Sound {
            id: id.into(),
            name: name.into(),
            file,
            dur_ms: frames * 1000 / RATE,
            frames,
            size: data.len() as u64,
            created: now_ms(),
            peaks: vec![128; PEAKS],
            lufs: None,
        };
        let mut l = self.list.lock().unwrap();
        l.push(s.clone());
        self.save(&l)?;
        Ok(s)
    }

    /// Importe un fichier (n'importe quel son que lit ffmpeg) : transcodé en WAV stéréo 48 kHz,
    /// ses crêtes mesurées au passage.
    pub fn import(&self, src: &Path, id: &str, name: &str) -> Result<Sound, String> {
        if has_picture(src) {
            return Err("only sound files".into());
        }
        let file = format!("{id}.wav");
        let path = self.dir.join(&file);
        let mut child = Command::new(ffmpeg())
            .env("STRATA_TASK", "Sound · import")
            .args(["-hide_banner", "-nostdin", "-nostats"])
            .args(["-loglevel", "error", "-i"])
            .arg(src)
            .args(["-vn", "-map", "0:a:0", "-ac", "2", "-ar", "48000"])
            .args(["-f", "f32le", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start ffmpeg: {e}"))?;
        let mut err = child.stderr.take();
        let errors = std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(e) = err.as_mut() {
                let _ = e.read_to_string(&mut s);
            }
            s
        });
        let res = (|| -> Result<(u64, Vec<f32>, f32), String> {
            let out = std::fs::File::create(&path).map_err(|e| e.to_string())?;
            let mut w = std::io::BufWriter::new(out);
            w.write_all(&wav_header(0)).map_err(|e| e.to_string())?;
            let mut stdout = child.stdout.take().ok_or("no ffmpeg output")?;
            let mut buf = vec![0u8; 1 << 16];
            let mut rest: Vec<u8> = Vec::new();
            let (mut frames, mut peak, mut n) = (0u64, 0f32, 0u64);
            let mut coarse = Vec::new();
            let mut loud = Loudness::default();
            let bucket = RATE / 10;
            loop {
                let k = stdout.read(&mut buf).map_err(|e| e.to_string())?;
                if k == 0 {
                    break;
                }
                rest.extend_from_slice(&buf[..k]);
                let whole = rest.len() / (CH * 4) * (CH * 4);
                w.write_all(&rest[..whole]).map_err(|e| e.to_string())?;
                for f in rest[..whole].as_chunks::<{ CH * 4 }>().0 {
                    let mut pair = [0f32; CH];
                    for (x, c) in pair.iter_mut().zip(f.as_chunks::<4>().0) {
                        *x = f32::from_le_bytes(*c);
                        peak = peak.max(x.abs());
                    }
                    loud.push(&pair);
                    n += 1;
                    if n == bucket {
                        coarse.push(peak);
                        (peak, n) = (0.0, 0);
                    }
                }
                frames += (whole / (CH * 4)) as u64;
                rest.drain(..whole);
            }
            if n > 0 {
                coarse.push(peak);
            }
            let mut out = w.into_inner().map_err(|e| e.to_string())?;
            out.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
            out.write_all(&wav_header(frames))
                .map_err(|e| e.to_string())?;
            Ok((frames, coarse, loud.lufs()))
        })();
        let ok = child.wait().map(|s| s.success()).unwrap_or(false);
        let detail = errors.join().unwrap_or_default();
        let fail = |m: String| {
            let _ = std::fs::remove_file(&path);
            Err(m)
        };
        let (frames, coarse, loud) = match res {
            Ok(v) => v,
            Err(e) => return fail(e),
        };
        if !ok || frames == 0 {
            let d = detail.lines().last().unwrap_or("").trim().to_string();
            return fail(format!("this is not a sound file {d}").trim().to_string());
        }
        let s = Sound {
            id: id.to_string(),
            name: name.trim().chars().take(80).collect(),
            file,
            dur_ms: frames * 1000 / RATE,
            frames,
            size: size(frames),
            created: now_ms(),
            peaks: reduce(&coarse),
            lufs: Some(loud),
        };
        let mut l = self.list.lock().unwrap();
        l.push(s.clone());
        self.save(&l)?;
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_is_not_a_sound() {
        let mp3 = "  Stream #0:0: Audio: mp3, 44100 Hz, stereo, fltp, 320 kb/s\n  Stream #0:1: Video: mjpeg (Baseline), yuvj420p, 500x500, 90k tbr (attached pic)\n";
        assert!(!pictures(mp3));
        let mp4 = "  Stream #0:0[0x1](und): Video: h264 (High), yuv420p, 1920x1080, 25 fps\n  Stream #0:1[0x2](und): Audio: aac (LC), 48000 Hz, stereo\n";
        assert!(pictures(mp4));
    }

    #[test]
    fn an_older_sound_is_measured_once() {
        let dir = std::env::temp_dir().join(format!("strata-sound-lufs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lib = Library::open(dir.join("sounds"), &dir);
        lib.add_pcm("a", "A", &[0.1; 2 * 48_000]).unwrap();
        lib.add_pcm("b", "B", &[0.0; 2 * 48_000]).unwrap();
        std::fs::remove_file(lib.path(&lib.get("b").unwrap())).unwrap();
        assert!(lib.measure_one() && lib.measure_one() && !lib.measure_one());
        assert!(Library::open(dir.join("sounds"), &dir)
            .list()
            .iter()
            .all(|s| s.lufs.is_some()));
        assert_eq!(lib.get("b").unwrap().lufs, Some(crate::mixer::SILENT));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wav_and_peaks() {
        let dir = std::env::temp_dir().join(format!("strata-sound-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.wav");
        let mut data = wav_header(3);
        assert_eq!(data.len() as u64, HEADER);
        for v in [0.5f32, -0.5, 0.25, -0.25, 1.0, -1.0] {
            data.extend(v.to_le_bytes());
        }
        std::fs::write(&path, &data).unwrap();
        let p = FilePcm::open(&path).unwrap();
        assert_eq!(p.frames(), 3);
        let mut out = vec![0.0; 8];
        assert_eq!(p.read(1, &mut out), 2);
        assert_eq!(&out[..4], &[0.25, -0.25, 1.0, -1.0]);
        assert_eq!(out[4], 0.0);
        let _ = std::fs::remove_dir_all(&dir);
        let r = reduce(&[0.0, 1.0, 0.5]);
        assert_eq!(r.len(), PEAKS);
        assert_eq!((r[0], r[PEAKS / 2], r[PEAKS - 1]), (0, 255, 128));
        assert_eq!(reduce(&[]), vec![0; PEAKS]);
    }
}
