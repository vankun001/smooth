//! Personal daily attendance (5 statuses) & <=7-day report tracker backed by
//! `%APPDATA%\lich-cham-cong\data.json` (shared with the Lịch Chấm Công companion app).
use serde_json::{json, Value};
use smooth_core::date::Date;
use std::fs;
use std::path::PathBuf;

pub const STATUSES: [(&str, &str); 5] = [
    ("unit", "Làm việc tại đơn vị"),
    ("business_trip", "Công tác"),
    ("training", "Tập huấn"),
    ("short_leave", "Nghỉ tranh thủ"),
    ("annual_leave", "Nghỉ phép"),
];

#[derive(Clone, Debug)]
pub struct UrgentReport {
    pub id: String,
    pub title: String,
    pub due_solar: String,
    pub days_left: i64,
}

#[derive(Clone, Debug, Default)]
pub struct AttendanceState {
    pub day_offset: i64,
    pub today_status: Option<String>,
    pub selected_status: Option<String>,
    pub selected_note: String,
    pub urgent_reports: Vec<UrgentReport>,
    pub month_counts: [u32; 5],
}

pub fn data_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata).join("lich-cham-cong").join("data.json");
    }
    PathBuf::from("data.json")
}

pub fn status_label(code: &str) -> &'static str {
    STATUSES
        .iter()
        .find(|(k, _)| *k == code)
        .map_or("Đã chấm", |(_, label)| *label)
}

pub fn find_companion_app() -> Option<String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("Lich-Cham-Cong-Tauri-2.0.2-Portable.exe"));
            candidates.push(dir.join("Lich-Cham-Cong-Tauri-Portable.exe"));
            candidates.push(dir.join("Lịch Chấm Công 1.0.5.exe"));
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let base = PathBuf::from(profile)
            .join(".gemini")
            .join("antigravity")
            .join("scratch")
            .join("lich-cham-cong")
            .join("release");
        candidates.push(base.join("Lich-Cham-Cong-Tauri-2.0.2-Portable.exe"));
        candidates.push(base.join("Lich-Cham-Cong-Tauri-Portable.exe"));
        candidates.push(base.join("Lịch Chấm Công 1.0.5.exe"));
    }
    for path in candidates {
        if path.exists() {
            return Some(path.to_string_lossy().to_string());
        }
    }
    None
}

fn read_json() -> Value {
    let path = data_path();
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(val) = serde_json::from_str::<Value>(&text) {
            if val.is_object() {
                return val;
            }
        }
    }
    json!({
        "version": 1,
        "attendance": {},
        "reports": [],
        "settings": {},
        "notificationLog": {}
    })
}

fn write_json_atomic(val: &Value) {
    let path = data_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    if let Ok(text) = serde_json::to_string_pretty(val) {
        if fs::write(&tmp, text).is_ok() {
            if fs::rename(&tmp, &path).is_err() {
                let _ = fs::copy(&tmp, &path);
                let _ = fs::remove_file(&tmp);
            }
        }
    }
}

pub fn load(today: Date, day_offset: i64) -> AttendanceState {
    let data = read_json();
    let today_key = today.key();
    let target = today.add(day_offset);
    let target_key = target.key();
    let month_prefix = format!("{:04}-{:02}-", today.y, today.m);

    let mut today_status = None;
    let mut selected_status = None;
    let mut selected_note = String::new();
    let mut month_counts = [0u32; 5];

    if let Some(att) = data["attendance"].as_object() {
        if let Some(rec) = att.get(&today_key) {
            today_status = rec["status"].as_str().map(String::from);
        }
        if let Some(rec) = att.get(&target_key) {
            selected_status = rec["status"].as_str().map(String::from);
            selected_note = rec["note"].as_str().unwrap_or("").to_string();
        }
        for (k, rec) in att {
            if k.starts_with(&month_prefix) {
                if let Some(st) = rec["status"].as_str() {
                    if let Some(idx) = STATUSES.iter().position(|(code, _)| *code == st) {
                        month_counts[idx] += 1;
                    }
                }
            }
        }
    }

    let mut urgent_reports = Vec::new();
    if let Some(arr) = data["reports"].as_array() {
        for r in arr {
            if r["status"].as_str() == Some("completed") {
                continue;
            }
            let Some(due_str) = r["dueDateSolar"].as_str() else {
                continue;
            };
            let Some(due_date) = Date::parse(due_str) else {
                continue;
            };
            let days_left = due_date.days() - today.days();
            if days_left <= 7 {
                urgent_reports.push(UrgentReport {
                    id: r["id"].as_str().unwrap_or("").to_string(),
                    title: r["title"].as_str().unwrap_or("Báo cáo").to_string(),
                    due_solar: due_str.to_string(),
                    days_left,
                });
            }
        }
    }
    urgent_reports.sort_by_key(|r| r.days_left);
    urgent_reports.truncate(5);

    AttendanceState {
        day_offset,
        today_status,
        selected_status,
        selected_note,
        urgent_reports,
        month_counts,
    }
}

pub fn mark_day(date: Date, status: &str) {
    let mut data = read_json();
    let key = date.key();
    let existing_note = data["attendance"][&key]["note"]
        .as_str()
        .unwrap_or("")
        .to_string();
    if !data["attendance"].is_object() {
        data["attendance"] = json!({});
    }
    if let Some(att) = data["attendance"].as_object_mut() {
        att.insert(
            key.clone(),
            json!({
                "status": status,
                "note": existing_note,
                "updatedAt": format!("{key}T00:00:00+07:00"),
            }),
        );
    }
    write_json_atomic(&data);
}

pub fn complete_report(report_id: &str) {
    let mut data = read_json();
    if let Some(arr) = data["reports"].as_array_mut() {
        for r in arr.iter_mut() {
            let matches_id = !report_id.is_empty() && r["id"].as_str() == Some(report_id);
            let matches_title = r["title"].as_str() == Some(report_id);
            if matches_id || matches_title {
                r["status"] = json!("completed");
                break;
            }
        }
    }
    write_json_atomic(&data);
}

impl AttendanceState {
    pub fn apply_mark_in_memory(&mut self, status: &str) {
        let prev = self.selected_status.clone();
        self.selected_status = Some(status.to_string());
        if self.day_offset == 0 {
            self.today_status = Some(status.to_string());
        }
        if let Some(old) = prev.as_deref() {
            if let Some(idx) = STATUSES.iter().position(|(c, _)| *c == old) {
                self.month_counts[idx] = self.month_counts[idx].saturating_sub(1);
            }
        }
        if let Some(idx) = STATUSES.iter().position(|(c, _)| *c == status) {
            self.month_counts[idx] += 1;
        }
    }

    pub fn apply_done_in_memory(&mut self, report_id: &str) {
        self.urgent_reports
            .retain(|r| r.id != report_id && r.title != report_id);
    }
}
