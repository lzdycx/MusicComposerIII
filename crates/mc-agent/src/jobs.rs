//! 异步任务：Agent 运行、渲染等都在独立线程执行，状态可查询、可取消。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn is_terminal(self) -> bool {
        matches!(self, JobStatus::Succeeded | JobStatus::Failed | JobStatus::Cancelled)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub time: String,
    pub level: &'static str,
    pub message: String,
    /// 模型步骤时的工具调用
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<Value>,
}

pub struct Job {
    pub id: String,
    pub kind: String,
    pub created_at: DateTime<Utc>,
    pub meta: Value,
    status: Mutex<JobStatus>,
    progress: Mutex<Vec<LogEntry>>,
    result: Mutex<Option<Value>>,
    error: Mutex<Option<String>>,
    finished_at: Mutex<Option<DateTime<Utc>>>,
    cancel: AtomicBool,
}

impl Job {
    pub fn new(kind: &str, meta: Value) -> Arc<Job> {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let id = format!("job_{}{:04}", chrono::Local::now().format("%H%M%S"), n % 10000);
        Arc::new(Job {
            id,
            kind: kind.to_string(),
            created_at: Utc::now(),
            meta,
            status: Mutex::new(JobStatus::Queued),
            progress: Mutex::new(Vec::new()),
            result: Mutex::new(None),
            error: Mutex::new(None),
            finished_at: Mutex::new(None),
            cancel: AtomicBool::new(false),
        })
    }

    pub fn status(&self) -> JobStatus {
        *self.status.lock().unwrap()
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn cancel(&self) -> bool {
        if self.status().is_terminal() {
            return false;
        }
        self.cancel.store(true, Ordering::Relaxed);
        true
    }

    pub fn log(&self, level: &'static str, message: impl Into<String>) {
        self.log_step(level, message, None);
    }

    pub fn log_step(&self, level: &'static str, message: impl Into<String>, step: Option<Value>) {
        let mut p = self.progress.lock().unwrap();
        p.push(LogEntry { time: Utc::now().to_rfc3339(), level, message: message.into(), step });
    }

    /// 进度条目总数（SSE 增量拉取用）
    pub fn progress_len(&self) -> usize {
        self.progress.lock().unwrap().len()
    }

    /// 取第 n 条之后的进度（不含 n）
    pub fn progress_since(&self, n: usize) -> Vec<Value> {
        let p = self.progress.lock().unwrap();
        p.iter().skip(n).map(|e| serde_json::to_value(e).unwrap_or(Value::Null)).collect()
    }

    pub fn is_finished(&self) -> bool {
        self.finished_at.lock().unwrap().is_some()
    }
    pub fn set_running(&self) {
        *self.status.lock().unwrap() = JobStatus::Running;
    }

    pub fn finish_ok(&self, result: Value) {
        *self.result.lock().unwrap() = Some(result);
        *self.status.lock().unwrap() = if self.is_cancelled() { JobStatus::Cancelled } else { JobStatus::Succeeded };
        *self.finished_at.lock().unwrap() = Some(Utc::now());
    }

    pub fn finish_err(&self, error: impl Into<String>) {
        let msg = error.into();
        self.log("error", msg.clone());
        *self.error.lock().unwrap() = Some(msg);
        *self.status.lock().unwrap() = if self.is_cancelled() { JobStatus::Cancelled } else { JobStatus::Failed };
        *self.finished_at.lock().unwrap() = Some(Utc::now());
    }

    pub fn finish_cancelled(&self) {
        *self.status.lock().unwrap() = JobStatus::Cancelled;
        *self.finished_at.lock().unwrap() = Some(Utc::now());
    }

    /// 序列化为 API 响应（不含线程内部状态）
    ///
    /// `progress` 只回最近 200 条（模型思考增量可以把数组撑到几千条），
    /// 同时给出 `progress_total` / `progress_offset`，客户端据此判断窗口有没有滚动，
    /// 否则把数组长度当游标会永远停在第 200 条（界面「思考到 N 字就不动了」就是这个）。
    pub fn to_json(&self, include_result: bool) -> Value {
        let progress = self.progress.lock().unwrap().clone();
        let result = self.result.lock().unwrap().clone();
        let error = self.error.lock().unwrap().clone();
        let finished = *self.finished_at.lock().unwrap();
        let total = progress.len();
        let offset = total.saturating_sub(200);
        let window: Vec<Value> = progress[offset..].iter().map(|e| serde_json::to_value(e).unwrap_or(Value::Null)).collect();
        let mut v = serde_json::json!({
            "job_id": self.id,
            "kind": self.kind,
            "status": self.status(),
            "created_at": self.created_at.to_rfc3339(),
            "finished_at": finished.map(|t| t.to_rfc3339()),
            "meta": self.meta,
            "progress": window,
            "progress_total": total,
            "progress_offset": offset,
            "error": error,
        });
        if include_result {
            v["result"] = result.unwrap_or(Value::Null);
        } else if let Some(r) = result {
            v["result_summary"] = r.get("summary").cloned().unwrap_or(Value::Null);
        }
        v
    }
}

static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[derive(Default)]
pub struct JobRegistry {
    jobs: Mutex<Vec<Arc<Job>>>,
}

thread_local! {
    /// 当前线程正在跑的任务：内核调用工具前设置，嵌套任务（如 music_edit_track 的大模型编辑）据此盯住父任务的取消
    static CURRENT_JOB: std::cell::RefCell<Option<Arc<Job>>> = const { std::cell::RefCell::new(None) };
}

/// 设置 / 清除当前线程的任务（内核在 dispatch 前后调用）
pub fn set_current_job(job: Option<Arc<Job>>) {
    CURRENT_JOB.with(|c| *c.borrow_mut() = job);
}

/// 当前线程的任务（工具内部起嵌套任务时把父任务带上，用户点「停止」才能一起停）
pub fn current_job() -> Option<Arc<Job>> {
    CURRENT_JOB.with(|c| c.borrow().clone())
}

impl JobRegistry {
    pub fn new() -> JobRegistry {
        JobRegistry::default()
    }

    /// 登记任务；已完成的任务只保留最近 60 个（每个任务都存着完整进度日志，不裁剪会越积越多）
    fn register(&self, job: Arc<Job>) {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        jobs.push(job);
        let finished = jobs.iter().filter(|j| j.is_finished()).count();
        if jobs.len() > 80 && finished > 60 {
            let mut drop = finished - 60;
            jobs.retain(|j| {
                if drop > 0 && j.is_finished() {
                    drop -= 1;
                    false
                } else {
                    true
                }
            });
        }
    }

    /// 登记任务并在独立线程运行 `work`；返回任务句柄
    pub fn spawn<F>(&self, kind: &str, meta: Value, work: F) -> Arc<Job>
    where
        F: FnOnce(Arc<Job>) -> Result<Value, String> + Send + 'static,
    {
        let job = Job::new(kind, meta);
        let j = job.clone();
        self.register(job.clone());
        std::thread::Builder::new()
            .name(format!("mc3-{kind}"))
            .spawn(move || {
                j.set_running();
                if j.is_cancelled() {
                    j.finish_cancelled();
                    return;
                }
                match work(j.clone()) {
                    Ok(r) => j.finish_ok(r),
                    Err(e) => j.finish_err(e),
                }
            })
            .map_err(|e| e.to_string())
            .expect("spawn job thread");
        job
    }

    /// 同步执行（工具内部的嵌套任务 / 测试）：不开线程，但同样登记、同样可取消
    pub fn run_sync<F>(&self, kind: &str, meta: Value, work: F) -> Result<Value, String>
    where
        F: FnOnce(Arc<Job>) -> Result<Value, String>,
    {
        let job = Job::new(kind, meta);
        self.register(job.clone());
        job.set_running();
        let r = work(job.clone());
        match &r {
            Ok(v) => job.finish_ok(v.clone()),
            Err(e) => job.finish_err(e.clone()),
        }
        r
    }

    pub fn get(&self, id: &str) -> Option<Arc<Job>> {
        self.jobs.lock().unwrap().iter().rev().find(|j| j.id == id).cloned()
    }

    pub fn list(&self, limit: usize) -> Vec<Arc<Job>> {
        let jobs = self.jobs.lock().unwrap();
        let n = jobs.len();
        let skip = n.saturating_sub(limit);
        jobs.iter().skip(skip).rev().cloned().collect()
    }

    /// 最近任务（供工具查询），按创建时间升序
    pub fn recent_map(&self, limit: usize) -> HashMap<String, Arc<Job>> {
        self.list(limit).iter().map(|j| (j.id.clone(), j.clone())).collect()
    }

    pub fn cancel(&self, id: &str) -> Option<Arc<Job>> {
        let j = self.get(id)?;
        j.cancel();
        Some(j)
    }

    /// 重置会话上下文：取消所有未完成任务并清空任务登记表（界面上的「重置上下文」）。
    /// 返回被清掉的任务数，供接口回显。
    pub fn reset(&self) -> usize {
        let mut jobs = self.jobs.lock().unwrap();
        for j in jobs.iter() {
            if !j.is_finished() {
                j.cancel();
            }
        }
        let n = jobs.len();
        jobs.clear();
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_lifecycle() {
        let reg = JobRegistry::new();
        let j = reg.spawn("test", serde_json::json!({"a": 1}), |job| {
            job.log("info", "step 1");
            job.log_step("tool", "调用工具", Some(serde_json::json!({"tool": "x"})));
            assert!(!job.is_cancelled());
            Ok(serde_json::json!({"summary": "done"}))
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !j.status().is_terminal() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(j.status(), JobStatus::Succeeded);
        let v = j.to_json(true);
        assert_eq!(v["result"]["summary"], "done");
        assert_eq!(v["progress"].as_array().unwrap().len(), 2);
        assert_eq!(v["progress"][1]["step"]["tool"], "x");
        assert!(reg.get(&j.id).is_some());
        assert_eq!(reg.list(10).len(), 1);
        let e = reg.spawn("fail", Value::Null, |_| Err("boom".to_string()));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !e.status().is_terminal() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(e.status(), JobStatus::Failed);
        assert_eq!(e.to_json(true)["error"], "boom");
        let r = reg.run_sync("sync", Value::Null, |_| Ok(serde_json::json!(1))).unwrap();
        assert_eq!(r, 1);
        assert!(!reg.cancel("nope").is_some());
    }

    #[test]
    fn progress_window_reports_offset() {
        let job = Job::new("test", serde_json::json!({}));
        for i in 0..250 {
            job.log("info", format!("e{i}"));
        }
        let v = job.to_json(false);
        assert_eq!(v["progress_total"], 250);
        assert_eq!(v["progress_offset"], 50, "只回最近 200 条");
        let arr = v["progress"].as_array().unwrap();
        assert_eq!(arr.len(), 200);
        assert_eq!(arr[0]["message"], "e50");
        assert_eq!(arr[199]["message"], "e249");
    }

    #[test]
    fn reset_clears_registry() {
        let reg = JobRegistry::new();
        let a = reg.spawn("a", Value::Null, |_| Ok(serde_json::json!(1)));
        let b = reg.spawn("b", Value::Null, |_| Ok(serde_json::json!(2)));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !(a.is_finished() && b.is_finished()) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(reg.list(10).len(), 2);
        assert_eq!(reg.reset(), 2);
        assert_eq!(reg.list(10).len(), 0);
        assert!(reg.get(&a.id).is_none());
    }
}
