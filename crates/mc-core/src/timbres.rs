//! 音色库：本机安装的采样目录（catalog.json + MP3 采样）+ 用户自行导入的音色。
//!
//! 结构与 Music Composer Ⅱ 的 `resources/timbres` 完全一致（内置 7 个可再分发的音色库 + 用户导入）：
//! 每个音色带多条按音高的采样（32 kHz 立体声 MP3）。模型与界面只使用目录里的 ID，
//! 不接受外部路径；采样路径解析带越界防护。
//!
//! 用户导入的音色放在资料库的 `timbres/` 目录（`catalog-user.json` + `user/…` 采样），
//! 由 [`Bank::set_user_root`] / [`Bank::reload_user`] 在进程内热加载，不需要重启。

use std::collections::{HashMap, HashSet};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::pitchmap::{self, PitchMap};

/// 用户音色库的 id（界面分组名「我的音色」）
pub const USER_BANK: &str = "user";
/// 用户音色库目录里的目录文件名
pub const USER_CATALOG: &str = "catalog-user.json";
/// 用户采样在 catalog 里的路径前缀（`user/<子路径>`）
pub const USER_FILE_PREFIX: &str = "user/";

/// 一条采样：音高 + 文件（相对音色库根）+ 时长 / 峰值等元数据
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TimbreSample {
    pub pitch: i64,
    pub file: String,
    #[serde(default)]
    pub duration_seconds: f64,
    #[serde(default = "one")]
    pub peak: f64,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub sha256: String,
}

fn one() -> f64 {
    1.0
}

/// 一个音色（乐器或鼓件）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Timbre {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub source_name: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub caution: String,
    #[serde(default)]
    pub genres: Vec<String>,
    pub is_drum: bool,
    /// 鼓件类别：kick / snare / hat / cymbal / tom / unknown_percussion
    #[serde(default)]
    pub drum: Option<String>,
    #[serde(default)]
    pub vocal: bool,
    /// sustain / decay / one_shot
    #[serde(default = "default_envelope")]
    pub envelope: String,
    #[serde(default)]
    pub recommended_range: Vec<i64>,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub license_url: String,
    #[serde(default)]
    pub attribution: String,
    #[serde(default)]
    pub source_url: String,
    #[serde(default)]
    pub modifications: String,
    #[serde(default)]
    pub source_kind: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub samples: Vec<TimbreSample>,
}

fn default_envelope() -> String {
    "decay".into()
}

impl Timbre {
    /// 音色库名（id 前缀，如 gm / natural / flc）
    pub fn bank(&self) -> &str {
        self.id.split('_').next().unwrap_or("")
    }

    pub fn range(&self) -> (i64, i64) {
        match (self.recommended_range.first(), self.recommended_range.get(1)) {
            (Some(a), Some(b)) => (*a.min(b), *a.max(b)),
            (Some(a), None) => (*a, *a),
            _ => (0, 127),
        }
    }

    /// 是否可作为「有音高乐器」演奏（有非静音采样）
    pub fn playable(&self) -> bool {
        self.samples.iter().any(|s| s.peak > 0.0001)
    }

    /// 选择采样：鼓固定按 pitch 60 就近；等距时取较低音高（与 Ⅱ 的 sampler.py 一致）
    pub fn select_sample(&self, pitch: f64) -> Option<&TimbreSample> {
        let target = if self.is_drum { 60.0 } else { pitch };
        self.samples
            .iter()
            .filter(|s| s.peak > 0.0001)
            .min_by(|a, b| {
                let da = (a.pitch as f64 - target).abs();
                let db = (b.pitch as f64 - target).abs();
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal).then(a.pitch.cmp(&b.pitch))
            })
    }

    /// 音高覆盖图谱（单采样 / 稀疏采样 / 打击单件 …）
    pub fn pitch_map(&self) -> PitchMap {
        pitchmap::for_timbre(self)
    }
}

/// 整个音色库（catalog.json 的形状；用户目录文件 catalog-user.json 形状相同）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Catalog {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description_basis: String,
    #[serde(default)]
    pub sample_format: String,
    #[serde(default)]
    pub banks: HashMap<String, String>,
    #[serde(default)]
    pub instruments: Vec<Timbre>,
}

impl Catalog {
    pub fn get(&self, id: &str) -> Option<&Timbre> {
        self.instruments.iter().find(|t| t.id == id)
    }

    pub fn len(&self) -> usize {
        self.instruments.len()
    }

    pub fn is_empty(&self) -> bool {
        self.instruments.is_empty()
    }

    /// 按 id 前缀（音色库）统计
    pub fn bank_counts(&self) -> Vec<(String, String, usize)> {
        let mut map: HashMap<&str, usize> = HashMap::new();
        for t in &self.instruments {
            *map.entry(t.bank()).or_default() += 1;
        }
        let mut out: Vec<(String, String, usize)> = map
            .into_iter()
            .map(|(k, n)| (k.to_string(), self.banks.get(k).cloned().unwrap_or_default(), n))
            .collect();
        out.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
        out
    }

    /// 搜索：id / 名称 / 类别 / 标签 / 风格，全部不区分大小写
    pub fn search(&self, query: &str) -> Vec<&Timbre> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.instruments.iter().collect();
        }
        let terms: Vec<&str> = q.split_whitespace().collect();
        self.instruments
            .iter()
            .filter(|t| {
                let hay = format!(
                    "{} {} {} {} {} {}",
                    t.id,
                    t.name.to_lowercase(),
                    t.category.to_lowercase(),
                    t.tags.join(" ").to_lowercase(),
                    t.genres.join(" ").to_lowercase(),
                    t.role.to_lowercase()
                )
                .to_lowercase();
                terms.iter().all(|term| hay.contains(term))
            })
            .collect()
    }
}

/// 解析一次目录后的快照：目录 + id 索引 + 用户导入的 id 集合（热加载时整体替换）
#[derive(Debug)]
pub struct Loaded {
    catalog: Catalog,
    index: HashMap<String, Arc<Timbre>>,
    user_ids: HashSet<String>,
}

impl Deref for Loaded {
    type Target = Catalog;

    fn deref(&self) -> &Catalog {
        &self.catalog
    }
}

impl Loaded {
    pub fn get(&self, id: &str) -> Option<Arc<Timbre>> {
        self.index.get(id).cloned()
    }

    /// 是否是用户导入的音色
    pub fn is_user(&self, id: &str) -> bool {
        self.user_ids.contains(id)
    }

    pub fn user_count(&self) -> usize {
        self.user_ids.len()
    }
}

/// 音色库目录（可以是仓库里的 resources/timbres，也可以是安装目录的 timbres/）。
/// 用户音色目录可以事后挂上并热加载，所以目录快照放在 `RwLock` 里。
#[derive(Debug)]
pub struct Bank {
    root: PathBuf,
    user_root: RwLock<Option<PathBuf>>,
    inner: RwLock<Arc<Loaded>>,
}

/// 全局缓存：同一进程只解析一次（按根目录区分）
static CACHE: OnceLock<Mutex<HashMap<PathBuf, &'static Bank>>> = OnceLock::new();

fn lock<T>(l: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(|e| e.into_inner())
}

impl Bank {
    /// 打开音色库（解析 catalog.json；不挂用户目录）
    pub fn open(root: impl AsRef<Path>) -> Result<Bank, String> {
        let root = root.as_ref().to_path_buf();
        let loaded = Arc::new(Loaded::load(&root, None)?);
        Ok(Bank { root, user_root: RwLock::new(None), inner: RwLock::new(loaded) })
    }

    /// 带缓存的打开（进程内共享一份目录；用户目录随后用 [`Bank::set_user_root`] 挂上）
    pub fn shared(root: impl AsRef<Path>) -> Result<&'static Bank, String> {
        let root = root.as_ref().to_path_buf();
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        {
            let map = cache.lock().map_err(|_| "音色缓存锁失败".to_string())?;
            if let Some(b) = map.get(&root) {
                return Ok(b);
            }
        }
        let bank: &'static Bank = Box::leak(Box::new(Bank::open(&root)?));
        let mut map = cache.lock().map_err(|_| "音色缓存锁失败".to_string())?;
        Ok(map.entry(root).or_insert(bank))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 用户音色目录（资料库 `timbres/`）；未挂上为 None
    pub fn user_root(&self) -> Option<PathBuf> {
        lock(&self.user_root).clone()
    }

    /// 挂上用户音色目录并立即重新加载（不存在也没关系：导入时会创建）
    pub fn set_user_root(&self, path: impl AsRef<Path>) -> Result<usize, String> {
        *self.user_root.write().unwrap_or_else(|e| e.into_inner()) = Some(path.as_ref().to_path_buf());
        self.reload_user()
    }

    /// 重新读取基础目录 + 用户目录（导入 / 删除音色后调用）
    pub fn reload_user(&self) -> Result<usize, String> {
        let user = self.user_root();
        let loaded = Arc::new(Loaded::load(&self.root, user.as_deref())?);
        let n = loaded.user_count();
        *self.inner.write().unwrap_or_else(|e| e.into_inner()) = loaded;
        Ok(n)
    }

    /// 当前目录快照（热加载前取得的快照保持不变）
    pub fn catalog(&self) -> Arc<Loaded> {
        lock(&self.inner).clone()
    }

    pub fn get(&self, id: &str) -> Option<Arc<Timbre>> {
        lock(&self.inner).get(id)
    }

    /// 采样文件所属的根目录：`user/…` 落在用户目录下的 `user/` 子目录（与 URL 路径一致），其余在基础目录
    fn base_for(&self, file: &str) -> Result<(PathBuf, PathBuf), String> {
        let normalized = file.replace('\\', "/");
        if let Some(rest) = normalized.strip_prefix(USER_FILE_PREFIX) {
            let user = lock(&self.user_root).clone().ok_or_else(|| "用户音色目录未设置".to_string())?;
            return Ok((user.join(USER_FILE_PREFIX.trim_end_matches('/')), PathBuf::from(rest)));
        }
        Ok((self.root.clone(), PathBuf::from(&normalized)))
    }

    /// 解析采样文件的绝对路径（拒绝越界与缺失）
    pub fn sample_path(&self, sample: &TimbreSample) -> Result<PathBuf, String> {
        let (base, rel) = self.base_for(&sample.file)?;
        let root = base.canonicalize().map_err(|e| format!("音色库路径无效：{e}"))?;
        let path = root.join(rel).canonicalize().map_err(|_| format!("采样文件缺失：{}", sample.file))?;
        if !path.starts_with(&root) {
            return Err("采样路径越界".into());
        }
        if !path.is_file() {
            return Err(format!("采样文件缺失：{}", sample.file));
        }
        Ok(path)
    }

    /// 把 HTTP 路径（`/timbres/` 之后的部分）解析成绝对路径：拒绝 `..`、空段、盘符；
    /// 不要求文件存在（由调用方判断）
    pub fn absolute(&self, clean: &str) -> Result<PathBuf, String> {
        if clean.split('/').any(|seg| seg == ".." || seg.is_empty() || seg.contains(':')) {
            return Err("路径无效".into());
        }
        let (base, rel) = self.base_for(clean)?;
        Ok(base.join(rel))
    }

    /// 公开目录（不含采样明细，用于界面列表与工具分页）
    pub fn public_instruments(&self) -> Vec<serde_json::Value> {
        let cat = self.catalog();
        cat.instruments
            .iter()
            .map(|t| {
                let (lo, hi) = t.range();
                let pm = t.pitch_map();
                serde_json::json!({
                    "id": t.id,
                    "name": t.name,
                    "category": t.category,
                    "bank": t.bank(),
                    "user": cat.is_user(&t.id),
                    "is_drum": t.is_drum,
                    "drum": t.drum,
                    "envelope": t.envelope,
                    "range": [lo, hi],
                    "genres": t.genres,
                    "tags": t.tags,
                    "role": t.role,
                    "zones": t.samples.len(),
                    "description": t.description,
                    "caution": t.caution,
                    "pitch_map": pitch_json(&pm),
                })
            })
            .collect()
    }

    /// 完整音色（含采样与可播放 URL），供界面加载采样与署名使用
    pub fn detail(&self, id: &str) -> Option<serde_json::Value> {
        let cat = self.catalog();
        let t = cat.get(id)?;
        let (lo, hi) = t.range();
        let pm = t.pitch_map();
        Some(serde_json::json!({
            "id": t.id,
            "name": t.name,
            "category": t.category,
            "bank": t.bank(),
            "user": cat.is_user(&t.id),
            "is_drum": t.is_drum,
            "drum": t.drum,
            "envelope": t.envelope,
            "range": [lo, hi],
            "genres": t.genres,
            "tags": t.tags,
            "role": t.role,
            "description": t.description,
            "caution": t.caution,
            "license": t.license,
            "license_url": t.license_url,
            "attribution": t.attribution,
            "source_url": t.source_url,
            "modifications": t.modifications,
            "source_kind": t.source_kind,
            "pitch_map": pitch_json(&pm),
            "samples": t.samples.iter().map(|s| serde_json::json!({
                "pitch": s.pitch,
                "file": s.file,
                "url": format!("/timbres/{}", s.file.replace('\\', "/")),
                "seconds": s.duration_seconds,
                "peak": s.peak,
            })).collect::<Vec<_>>(),
        }))
    }

    /// 任意音色 ID 的音高图谱（采样音色 / 内置合成音色）
    pub fn pitch_map(&self, id: &str) -> Option<PitchMap> {
        pitchmap::for_inst(id)
    }

    /// 交付时按用到的音色生成署名清单
    pub fn credits(&self, ids: &[String]) -> Vec<serde_json::Value> {
        let cat = self.catalog();
        let mut seen = std::collections::BTreeSet::new();
        ids.iter()
            .filter(|id| seen.insert((*id).clone()))
            .filter_map(|id| cat.get(id))
            .map(|t| {
                serde_json::json!({
                    "id": t.id, "name": t.name,
                    "attribution": t.attribution, "license": t.license,
                    "license_url": t.license_url, "source_url": t.source_url,
                    "modifications": t.modifications,
                })
            })
            .collect()
    }

    // ------- 用户导入音色 -------

    fn user_catalog_path(&self) -> Result<PathBuf, String> {
        lock(&self.user_root).as_ref().map(|u| u.join(USER_CATALOG)).ok_or_else(|| "用户音色目录未设置（资料库不可用）".to_string())
    }

    /// 当前用户目录文件里的内容（没有文件 = 空目录）
    pub fn user_catalog(&self) -> Result<Catalog, String> {
        let path = self.user_catalog_path()?;
        if !path.is_file() {
            return Ok(Catalog { version: "user".into(), banks: HashMap::from([(USER_BANK.to_string(), "我的音色（导入）".to_string())]), ..Default::default() });
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("读不到用户音色目录 {}：{e}", path.display()))?;
        let mut c: Catalog = serde_json::from_str(&text).map_err(|e| format!("用户音色目录 JSON 无效：{e}"))?;
        c.banks.entry(USER_BANK.to_string()).or_insert_with(|| "我的音色（导入）".to_string());
        Ok(c)
    }

    fn write_user_catalog(&self, c: &Catalog) -> Result<(), String> {
        let path = self.user_catalog_path()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("创建用户音色目录失败：{e}"))?;
        }
        let text = serde_json::to_string_pretty(c).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("写入用户音色目录失败：{e}"))
    }

    /// 追加（或按 id 覆盖）一条用户音色并热加载
    pub fn add_user_timbre(&self, t: Timbre) -> Result<(), String> {
        self.add_user_timbres(vec![t])
    }

    /// 批量追加（或按 id 覆盖）用户音色，只热加载一次
    pub fn add_user_timbres(&self, list: Vec<Timbre>) -> Result<(), String> {
        if list.iter().any(|t| t.id.is_empty()) {
            return Err("音色缺少 id".into());
        }
        let mut c = self.user_catalog()?;
        for t in list {
            c.instruments.retain(|x| x.id != t.id);
            c.instruments.push(t);
        }
        self.write_user_catalog(&c)?;
        self.reload_user()?;
        Ok(())
    }

    /// 删除一条用户音色（同时删除它的采样文件）
    pub fn remove_user_timbre(&self, id: &str) -> Result<Vec<PathBuf>, String> {
        let mut c = self.user_catalog()?;
        let Some(pos) = c.instruments.iter().position(|x| x.id == id) else {
            return Err(format!("不是用户导入的音色：{id}"));
        };
        let t = c.instruments.remove(pos);
        self.write_user_catalog(&c)?;
        let mut removed = Vec::new();
        for s in &t.samples {
            if let Ok(p) = self.absolute(&s.file.replace('\\', "/")) {
                if p.is_file() && std::fs::remove_file(&p).is_ok() {
                    removed.push(p);
                }
            }
        }
        // 顺手清掉空掉的子目录
        if let Some(user) = self.user_root() {
            if let Some(dir) = t.samples.first().and_then(|s| Path::new(&s.file).parent()).map(|d| user.join(d)) {
                let _ = std::fs::remove_dir(dir);
            }
        }
        self.reload_user()?;
        Ok(removed)
    }
}

/// 图谱 → JSON（界面 / 工具共用）
pub fn pitch_json(pm: &PitchMap) -> serde_json::Value {
    serde_json::json!({
        "kind": pm.kind,
        "label": pm.label,
        "note": pm.note,
        "warn": pm.warn,
        "sample_pitches": pm.sample_pitches,
        "coverage": pm.coverage,
        "suggested": pm.suggested,
        "root": pm.root,
        "max_stretch": pm.max_stretch,
        "max_stretch_all": pm.max_stretch_all,
        "keys": pm.keys,
    })
}

impl Loaded {
    fn load(root: &Path, user_root: Option<&Path>) -> Result<Loaded, String> {
        let path = root.join("catalog.json");
        let text = std::fs::read_to_string(&path).map_err(|e| format!("读不到音色目录 {}：{e}", path.display()))?;
        let mut catalog: Catalog = serde_json::from_str(&text).map_err(|e| format!("音色目录 JSON 无效：{e}"))?;
        if catalog.instruments.is_empty() {
            return Err("音色目录为空".into());
        }
        let mut user_ids = HashSet::new();
        if let Some(u) = user_root {
            let up = u.join(USER_CATALOG);
            if up.is_file() {
                let ut = std::fs::read_to_string(&up).map_err(|e| format!("读不到用户音色目录 {}：{e}", up.display()))?;
                let user: Catalog = serde_json::from_str(&ut).map_err(|e| format!("用户音色目录 JSON 无效（{}）：{e}", up.display()))?;
                for (k, v) in user.banks {
                    catalog.banks.entry(k).or_insert(v);
                }
                let base: HashSet<String> = catalog.instruments.iter().map(|t| t.id.clone()).collect();
                for t in user.instruments {
                    if base.contains(&t.id) {
                        continue;
                    }
                    user_ids.insert(t.id.clone());
                    catalog.instruments.push(t);
                }
            }
        }
        let index = catalog.instruments.iter().map(|t| (t.id.clone(), Arc::new(t.clone()))).collect();
        Ok(Loaded { catalog, index, user_ids })
    }
}

/// 进程级安装的音色库：校验器与转换层据此识别采样音色 ID
static INSTALLED: OnceLock<&'static Bank> = OnceLock::new();

/// 注册已安装的音色库（主机启动时调用一次；重复调用忽略，返回 false）
pub fn install(bank: &'static Bank) -> bool {
    INSTALLED.set(bank).is_ok()
}

/// 已安装的音色库（未安装为 None）
pub fn installed() -> Option<&'static Bank> {
    INSTALLED.get().copied()
}

/// 是否是可用的音色 ID：优先查已安装音色库，其次查 15 个内置合成音色
pub fn known_inst(id: &str) -> bool {
    if id.is_empty() {
        return false;
    }
    if let Some(b) = installed() {
        if b.get(id).is_some() {
            return true;
        }
    }
    mc_crate_theory_instrument(id).is_some()
}

/// 是否是鼓音色（未知 ID 返回 None）
pub fn inst_is_drum(id: &str) -> Option<bool> {
    if let Some(b) = installed() {
        if let Some(t) = b.get(id) {
            return Some(t.is_drum);
        }
    }
    mc_crate_theory_instrument(id).map(|i| i.drums)
}

/// 音色的鼓件类别（kick / snare / hat / cymbal / tom / unknown_percussion）；有音高音色为 None
pub fn inst_drum_class(id: &str) -> Option<String> {
    let b = installed()?;
    let t = b.get(id)?;
    if t.is_drum {
        t.drum.clone()
    } else {
        None
    }
}

/// 内置合成音色的默认混响发送（采样音色由界面按类别给值）
pub fn inst_reverb(id: &str) -> Option<f64> {
    mc_crate_theory_instrument(id).map(|i| i.reverb)
}

fn mc_crate_theory_instrument(id: &str) -> Option<&'static crate::theory::Instrument> {
    crate::theory::instrument(id)
}

/// 解析音色库根目录：显式参数 > 环境变量 MC3_TIMBRES > exe 旁 timbres/ > 仓库 resources/timbres
pub fn resolve_bank_root(explicit: Option<PathBuf>) -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = explicit {
        candidates.push(p);
    }
    if let Ok(v) = std::env::var("MC3_TIMBRES") {
        if !v.trim().is_empty() {
            candidates.push(PathBuf::from(v));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("timbres"));
            candidates.push(dir.join("resources").join("timbres"));
        }
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/timbres"));
    for c in candidates {
        if c.join("catalog.json").is_file() {
            return Ok(c);
        }
    }
    Err("找不到音色库（catalog.json）。安装包应把 timbres/ 放在程序旁边，或用 --timbres 指定".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bank() -> Option<&'static Bank> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/timbres");
        if root.join("catalog.json").is_file() {
            Bank::shared(&root).ok()
        } else {
            None
        }
    }

    #[test]
    fn catalog_loads_and_finds_instruments() {
        let Some(b) = bank() else { return };
        let c = b.catalog();
        assert!(c.len() >= 100, "音色数量偏少：{}", c.len());
        assert!(!c.version.is_empty());
        let piano = c.instruments.iter().find(|t| !t.is_drum && t.playable()).expect("至少一个可演奏音色");
        assert!(!piano.name.is_empty());
        assert!(b.get(&piano.id).is_some());
        assert!(b.get("不存在的音色").is_none());
        // 每个非鼓音色都能选到采样
        for t in c.instruments.iter().filter(|t| !t.is_drum && t.playable()).take(50) {
            let s = t.select_sample(60.0).expect("应能选择采样");
            assert!(s.pitch >= 0);
        }
    }

    #[test]
    fn nearest_sample_prefers_lower_pitch_on_tie() {
        let t = Timbre {
            id: "x".into(),
            samples: vec![
                TimbreSample { pitch: 48, file: "a.mp3".into(), peak: 1.0, ..Default::default() },
                TimbreSample { pitch: 72, file: "b.mp3".into(), peak: 1.0, ..Default::default() },
                TimbreSample { pitch: 60, file: "c.mp3".into(), peak: 0.0, ..Default::default() },
            ],
            ..Default::default()
        };
        // 60 与两侧等距 → 取较低音高 48；静音采样被跳过
        assert_eq!(t.select_sample(60.0).unwrap().pitch, 48);
        assert_eq!(t.select_sample(58.0).unwrap().pitch, 48);
        assert_eq!(t.select_sample(70.0).unwrap().pitch, 72);
        let drum = Timbre { is_drum: true, samples: vec![TimbreSample { pitch: 38, file: "s.mp3".into(), peak: 1.0, ..Default::default() }], ..Default::default() };
        assert_eq!(drum.select_sample(90.0).unwrap().pitch, 38);
    }

    #[test]
    fn sample_paths_stay_inside_bank() {
        let Some(b) = bank() else { return };
        let t = b.catalog().instruments.iter().find(|t| t.playable()).expect("音色").clone();
        let s = t.select_sample(60.0).unwrap();
        let p = b.sample_path(s).expect("解析采样路径");
        assert!(p.is_file() && p.starts_with(b.root().canonicalize().unwrap()));
        let bad = TimbreSample { pitch: 60, file: "../../etc/passwd".into(), ..Default::default() };
        assert!(b.sample_path(&bad).is_err());
        assert!(b.absolute("../x.mp3").is_err());
        assert!(b.absolute("C:/x.mp3").is_err());
        assert!(b.absolute("user/x.mp3").is_err(), "没挂用户目录时 user/ 路径不能落到基础目录");
    }

    #[test]
    fn install_registers_global_bank() {
        let Some(b) = bank() else { return };
        let _ = install(b);
        assert!(installed().is_some());
        assert!(known_inst(&b.catalog().instruments[0].id));
        assert!(known_inst("piano"), "内置合成音色仍然有效");
        assert!(!known_inst("不存在的音色"));
        let drum = b.catalog().instruments.iter().find(|t| t.is_drum).unwrap().clone();
        assert_eq!(inst_is_drum(&drum.id), Some(true));
        assert_eq!(inst_is_drum("drums"), Some(true));
        assert!(pitchmap::for_inst("drums").map(|m| m.kind == "kit").unwrap_or(false));
    }

    #[test]
    fn search_and_banks() {
        let Some(b) = bank() else { return };
        let c = b.catalog();
        let hits = c.search("piano");
        assert!(!hits.is_empty(), "搜索 piano 应有结果");
        assert!(c.search("  ").len() == c.len());
        let banks = c.bank_counts();
        assert!(banks.iter().any(|(id, _, n)| id == "gm" && *n >= 100), "gm 音色库应完整：{banks:?}");
        let detail = b.detail(&hits[0].id).unwrap();
        assert!(detail["samples"].as_array().map(|a| !a.is_empty()).unwrap_or(false));
        assert!(detail["samples"][0]["url"].as_str().unwrap().starts_with("/timbres/"));
        assert!(detail["pitch_map"]["kind"].is_string(), "目录条目要带音高图谱");
        let credits = b.credits(&[hits[0].id.clone(), hits[0].id.clone()]);
        assert_eq!(credits.len(), 1, "署名去重");
    }

    #[test]
    fn user_timbres_hot_reload_and_remove() {
        let Some(shared) = bank() else { return };
        // 用独立实例测试，不污染进程级共享目录
        let b = Bank::open(shared.root()).expect("打开音色库");
        let dir = std::env::temp_dir().join(format!("mc3-user-timbres-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let before = b.catalog().len();
        b.set_user_root(&dir).expect("挂用户目录");
        assert_eq!(b.catalog().len(), before, "空目录不增加音色");
        let sample_file = dir.join("user").join("test_kick.wav");
        std::fs::create_dir_all(sample_file.parent().unwrap()).unwrap();
        std::fs::write(&sample_file, b"RIFF").unwrap();
        let t = Timbre {
            id: format!("{USER_BANK}_test_kick"),
            name: "测试底鼓".into(),
            is_drum: true,
            envelope: "one_shot".into(),
            source_kind: "user".into(),
            samples: vec![TimbreSample { pitch: 36, file: "user/test_kick.wav".into(), peak: 1.0, ..Default::default() }],
            ..Default::default()
        };
        b.add_user_timbre(t).expect("写入用户音色");
        assert_eq!(b.catalog().len(), before + 1);
        assert!(b.get(&format!("{USER_BANK}_test_kick")).is_some(), "热加载后立即可查");
        assert!(b.catalog().is_user(&format!("{USER_BANK}_test_kick")));
        assert!(!b.catalog().is_user("gm_acoustic_grand_piano"));
        assert_eq!(b.absolute("user/test_kick.wav").unwrap(), sample_file, "user/ 前缀落在用户目录");
        assert!(b.sample_path(&TimbreSample { file: "user/test_kick.wav".into(), ..Default::default() }).is_ok());
        assert!(b.catalog().banks.get(USER_BANK).is_some(), "用户音色库出现在分组里");
        let removed = b.remove_user_timbre(&format!("{USER_BANK}_test_kick")).expect("删除用户音色");
        assert_eq!(removed.len(), 1);
        assert!(!sample_file.exists(), "采样文件一起删除");
        assert_eq!(b.catalog().len(), before);
        assert!(dir.join(USER_CATALOG).is_file(), "目录文件保留（空列表）");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = b.set_user_root(dir.join("gone"));
        assert_eq!(b.catalog().len(), before);
    }
}
