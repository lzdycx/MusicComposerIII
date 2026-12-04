//! 用户导入音色：扫描文件夹 / 文件 → 复制采样到资料库 `timbres/user/` → 写 `catalog-user.json` → 热加载。
//!
//! 分析（时长 / 峰值 / 根音、文件名音名）在 `mc_render::import` 里完成；这里只负责落盘与登记，
//! 之后界面与 Agent 立刻就能在 `music_timbres` / 素材库里看到新音色，不需要重启。

use std::path::{Path, PathBuf};

use mc_core::timbres::Bank;
use serde_json::{json, Value};

/// 把 `path`（文件夹或单个 MP3 / WAV）导入为用户音色。
/// 返回 `{"imported": [{id, name, is_drum, samples, root, note}], "user_root": …, "count": n}`
pub fn import_timbres(bank: &'static Bank, path: &Path, is_drum: Option<bool>, root: Option<i64>, name: Option<&str>) -> Result<Value, String> {
    let cat = bank.catalog();
    // 基础音色库里的 id 不能撞；用户自己导入过的同 id 音色按「重新导入」覆盖
    let items = mc_render::import::scan(
        path,
        &mc_render::import::ImportOptions { is_drum, root, name: name.map(str::to_string) },
        |id| cat.get(id).is_some() && !cat.is_user(id),
    )?;
    drop(cat);
    let user_root: PathBuf = bank.user_root().ok_or("用户音色目录不可用（资料库不可写）")?;
    let mut timbres = Vec::new();
    let mut report = Vec::new();
    for item in items {
        for (src, rel) in &item.sources {
            // rel 形如 user/<id>.wav 或 user/<id>/<文件名>：原样落在用户音色目录下
            let dst = user_root.join(rel);
            if let Some(dir) = dst.parent() {
                std::fs::create_dir_all(dir).map_err(|e| format!("创建用户音色目录失败：{e}"))?;
            }
            std::fs::copy(src, &dst).map_err(|e| format!("复制采样 {} 失败：{e}", src.display()))?;
        }
        let pm = item.timbre.pitch_map();
        report.push(json!({
            "id": item.timbre.id,
            "name": item.timbre.name,
            "is_drum": item.timbre.is_drum,
            "samples": item.timbre.samples.len(),
            "root": item.timbre.samples.first().map(|s| s.pitch),
            "pitch_map": mc_core::timbres::pitch_json(&pm),
        }));
        timbres.push(item.timbre);
    }
    bank.add_user_timbres(timbres)?;
    let n = report.len();
    Ok(json!({"imported": report, "user_root": user_root.to_string_lossy(), "count": n}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 生成一个 440 Hz 的 16 位 WAV 文件（供导入测试）
    fn write_sine_wav(path: &Path, hz: f64, seconds: f64) {
        write_wav(path, seconds, |i, rate| (2.0 * std::f64::consts::PI * hz * i as f64 / rate as f64).sin() * 8000.0);
    }

    /// 白噪声文件（打击乐 / 无音高）
    fn write_noise_wav(path: &Path, seconds: f64) {
        let mut seed = 77u64;
        write_wav(path, seconds, |_, _| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as f64 / 2f64.powi(31) - 1.0) * 8000.0
        });
    }

    fn write_wav(path: &Path, seconds: f64, mut sample: impl FnMut(usize, u32) -> f64) {
        let rate = 32_000u32;
        let n = (rate as f64 * seconds) as usize;
        let mut data = Vec::new();
        for i in 0..n {
            let v = sample(i, rate);
            data.extend_from_slice(&(v as i16).to_le_bytes());
        }
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&((36 + data.len()) as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        std::fs::write(path, &wav).unwrap();
    }

    #[test]
    fn imports_single_file_and_named_folder() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/timbres");
        if !root.join("catalog.json").is_file() {
            return;
        }
        let bank: &'static Bank = Box::leak(Box::new(Bank::open(&root).unwrap()));
        let base = std::env::temp_dir().join(format!("mc3-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let user = base.join("library").join("timbres");
        bank.set_user_root(&user).unwrap();
        // 单文件：A4 → 有音高
        let single = base.join("src");
        std::fs::create_dir_all(&single).unwrap();
        write_sine_wav(&single.join("A4.wav"), 440.0, 0.3);
        write_noise_wav(&single.join("kick hit.wav"), 0.15);
        let v = import_timbres(bank, &single.join("A4.wav"), None, None, Some("我的 A4")).expect("导入单文件");
        assert_eq!(v["count"], 1);
        let t = v["imported"][0].clone();
        assert_eq!(t["name"], "我的 A4");
        assert_eq!(t["is_drum"], false);
        assert_eq!(t["root"], 69, "根音应检测为 A4");
        assert!(user.join("user").join(format!("{}.wav", t["id"].as_str().unwrap())).is_file(), "采样复制到用户目录 user/ 子目录");
        let got = bank.get(t["id"].as_str().unwrap()).expect("热加载后可查");
        assert!(!got.is_drum);
        assert_eq!(got.samples[0].pitch, 69);
        assert_eq!(got.envelope, "decay");
        // 文件夹里没有音名的噪声文件 → 自动按打击乐；A4.wav 因为文件名带音名、且能检测到音高 → 有音高
        let v2 = import_timbres(bank, &single, None, None, None).expect("导入文件夹");
        let kick = v2["imported"].as_array().unwrap().iter().find(|x| x["name"].as_str().unwrap().contains("kick")).expect("kick 条目").clone();
        assert!(kick["is_drum"].as_bool().unwrap(), "噪声应被当作无音高打击乐");
        assert_eq!(kick["root"], 60);
        assert_eq!(kick["pitch_map"]["kind"], "one_shot");
        // 带音名的多个文件 → 多采样
        let notes = base.join("notes");
        std::fs::create_dir_all(&notes).unwrap();
        for (nm, hz) in [("C4", 261.63), ("F4", 349.23), ("A4", 440.0)] {
            write_sine_wav(&notes.join(format!("{nm}.wav")), hz, 0.3);
        }
        let v3 = import_timbres(bank, &notes, None, None, None).expect("导入多采样");
        assert_eq!(v3["count"], 1);
        let m = v3["imported"][0].clone();
        assert_eq!(m["samples"], 3);
        assert!(user.join("user").join(m["id"].as_str().unwrap()).join("C4.wav").is_file(), "多采样按目录存放在 user/ 下");
        let got = bank.get(m["id"].as_str().unwrap()).unwrap();
        assert_eq!(got.recommended_range, vec![60, 69]);
        assert!(got.pitch_map().kind == "sparse" || got.pitch_map().kind == "full");
        assert!(bank.catalog().is_user(&got.id));
        // 基础音色库的 id 不可撞
        let bad = mc_render::import::scan(&single.join("A4.wav"), &mc_render::import::ImportOptions { name: Some("gm_acoustic_grand_piano".into()), ..Default::default() }, |id| id == "user_gm_acoustic_grand_piano");
        assert_eq!(bad.unwrap()[0].timbre.id, "user_gm_acoustic_grand_piano_2");
        let _ = std::fs::remove_dir_all(&base);
    }
}
