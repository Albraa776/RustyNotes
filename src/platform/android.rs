//! Android platform bridge (JNI → Kotlin `MainActivity`).

use std::path::PathBuf;
use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::{JNIEnv, JavaVM};

use super::{FileEvent, IntentAction};

struct Bridge {
    vm: JavaVM,
    activity: GlobalRef,
    files_dir: String,
    #[allow(dead_code)]
    sdk: i32,
}

static BRIDGE: OnceLock<Bridge> = OnceLock::new();
static MEDIA_URL: OnceLock<String> = OnceLock::new();
static AT_ROOT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn set_at_root(at_root: bool) {
    AT_ROOT.store(at_root, std::sync::atomic::Ordering::SeqCst);
}

fn bridge() -> Option<&'static Bridge> {
    BRIDGE.get()
}

fn call_activity_string(method: &str, sig: &str, args: &[JValue<'_, '_>]) -> Option<String> {
    let b = bridge()?;
    let mut env = b.vm.attach_current_thread().ok()?;
    let res = env.call_method(&b.activity, method, sig, args).ok()?;
    let obj = res.l().ok()?;
    let jstr = JString::from(obj);
    let s: String = env.get_string(&jstr).ok()?.into();
    Some(s)
}

fn call_activity_string_in(method: &str, sig: &str, json: &str) {
    let Some(b) = bridge() else { return };
    let Ok(mut env) = b.vm.attach_current_thread() else {
        return;
    };
    let Ok(j) = env.new_string(json) else { return };
    let _ = env.call_method(
        &b.activity,
        method,
        sig,
        &[JValue::Object(&JObject::from(j))],
    );
}

fn call_activity_string_in2(method: &str, sig: &str, a: &str, bb: &str) {
    let Some(b) = bridge() else { return };
    let Ok(mut env) = b.vm.attach_current_thread() else {
        return;
    };
    let Ok(ja) = env.new_string(a) else { return };
    let Ok(jb) = env.new_string(bb) else { return };
    let _ = env.call_method(
        &b.activity,
        method,
        sig,
        &[
            JValue::Object(&JObject::from(ja)),
            JValue::Object(&JObject::from(jb)),
        ],
    );
}

// ----------------------------------------------------------------------
// Public API used by the app
// ----------------------------------------------------------------------

pub fn data_dir() -> PathBuf {
    if let Some(b) = bridge() {
        return PathBuf::from(&b.files_dir);
    }
    // Very early calls (before Kotlin init): fall back to a temp dir that will
    // be replaced once the bridge is ready.
    std::env::temp_dir().join("rustynotes-pending")
}

pub fn media_base_url() -> Option<String> {
    MEDIA_URL.get().cloned()
}

/// Publish the local media server URL so the WebView can load media.
pub fn set_media_base_url(url: String) {
    let _ = MEDIA_URL.set(url);
}

pub fn schedule_backup_alarm(next_ms: Option<i64>) {
    let Some(b) = bridge() else { return };
    let Ok(mut env) = b.vm.attach_current_thread() else {
        return;
    };
    let _ = env.call_method(
        &b.activity,
        "rnScheduleBackupAlarm",
        "(J)V",
        &[JValue::Long(next_ms.unwrap_or(0))],
    );
}

pub fn set_note_alarms(alarms_json: &str) {
    call_activity_string_in("rnScheduleNoteAlarms", "(Ljava/lang/String;)V", alarms_json);
}

pub fn pick_document(request_id: i64, mime: &str, multiple: bool) {
    let Some(b) = bridge() else { return };
    let Ok(mut env) = b.vm.attach_current_thread() else {
        return;
    };
    let Ok(jm) = env.new_string(mime) else { return };
    let _ = env.call_method(
        &b.activity,
        "rnPickDocument",
        "(JLjava/lang/String;Z)V",
        &[
            JValue::Long(request_id),
            JValue::Object(&JObject::from(jm)),
            JValue::Bool(if multiple {
                JNI_TRUE as u8
            } else {
                JNI_FALSE as u8
            }),
        ],
    );
}

pub fn save_document(request_id: i64, display_name: &str, mime: &str, tmp_path: &str) {
    let Some(b) = bridge() else { return };
    let Ok(mut env) = b.vm.attach_current_thread() else {
        return;
    };
    let Ok(jn) = env.new_string(display_name) else {
        return;
    };
    let Ok(jm) = env.new_string(mime) else { return };
    let Ok(jp) = env.new_string(tmp_path) else {
        return;
    };
    let _ = env.call_method(
        &b.activity,
        "rnSaveDocument",
        "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
        &[
            JValue::Long(request_id),
            JValue::Object(&JObject::from(jn)),
            JValue::Object(&JObject::from(jm)),
            JValue::Object(&JObject::from(jp)),
        ],
    );
}

pub fn share_text(text: &str, title: &str) {
    call_activity_string_in2(
        "rnShareText",
        "(Ljava/lang/String;Ljava/lang/String;)V",
        text,
        title,
    );
}

pub fn open_url(url: &str) {
    call_activity_string_in("rnOpenUrl", "(Ljava/lang/String;)V", url);
}

pub fn toast(msg: &str) {
    call_activity_string_in("rnToast", "(Ljava/lang/String;)V", msg);
}

pub fn request_biometric(request_id: i64, title: &str) {
    let Some(b) = bridge() else { return };
    let Ok(mut env) = b.vm.attach_current_thread() else {
        return;
    };
    let Ok(jt) = env.new_string(title) else {
        return;
    };
    let _ = env.call_method(
        &b.activity,
        "rnRequestBiometric",
        "(JLjava/lang/String;)V",
        &[JValue::Long(request_id), JValue::Object(&JObject::from(jt))],
    );
}

pub fn keystore_wrap(b64: &str) -> Option<String> {
    let b = bridge()?;
    let mut env = b.vm.attach_current_thread().ok()?;
    let j = env.new_string(b64).ok()?;
    let res = env.call_method(
        &b.activity,
        "rnKeystoreWrap",
        "(Ljava/lang/String;)Ljava/lang/String;",
        &[JValue::Object(&JObject::from(j))],
    );
    match res {
        Ok(v) => {
            let obj = v.l().ok()?;
            if obj.is_null() {
                return None;
            }
            let s = JString::from(obj);
            env.get_string(&s).ok().map(|x| x.into())
        }
        Err(_) => None,
    }
}

pub fn keystore_unwrap(b64: &str) -> Option<String> {
    let b = bridge()?;
    let mut env = b.vm.attach_current_thread().ok()?;
    let j = env.new_string(b64).ok()?;
    let res = env.call_method(
        &b.activity,
        "rnKeystoreUnwrap",
        "(Ljava/lang/String;)Ljava/lang/String;",
        &[JValue::Object(&JObject::from(j))],
    );
    match res {
        Ok(v) => {
            let obj = v.l().ok()?;
            if obj.is_null() {
                return None;
            }
            let s = JString::from(obj);
            env.get_string(&s).ok().map(|x| x.into())
        }
        Err(_) => None,
    }
}

pub fn video_thumbnail(src_path: &str, out_path: &str) -> bool {
    let Some(b) = bridge() else { return false };
    let Ok(mut env) = b.vm.attach_current_thread() else {
        return false;
    };
    let Ok(a) = env.new_string(src_path) else {
        return false;
    };
    let Ok(c) = env.new_string(out_path) else {
        return false;
    };
    match env.call_method(
        &b.activity,
        "rnVideoThumbnail",
        "(Ljava/lang/String;Ljava/lang/String;)Z",
        &[
            JValue::Object(&JObject::from(a)),
            JValue::Object(&JObject::from(c)),
        ],
    ) {
        Ok(v) => v.z().unwrap_or(false),
        Err(_) => false,
    }
}

pub fn request_notification_permission() {
    let Some(b) = bridge() else { return };
    let Ok(mut env) = b.vm.attach_current_thread() else {
        return;
    };
    let _ = env.call_method(&b.activity, "rnRequestNotificationPermission", "()V", &[]);
}

pub fn notifications_enabled() -> bool {
    let Some(b) = bridge() else { return false };
    let Ok(mut env) = b.vm.attach_current_thread() else {
        return false;
    };
    match env.call_method(&b.activity, "rnNotificationsEnabled", "()Z", &[]) {
        Ok(v) => v.z().unwrap_or(false),
        Err(_) => false,
    }
}

// ----------------------------------------------------------------------
// JNI callbacks (Kotlin → Rust)
// ----------------------------------------------------------------------

/// Called once from `MainActivity.onCreate` before the webview starts.
#[no_mangle]
pub extern "system" fn Java_dev_dioxus_main_MainActivity_nativeInit(
    mut env: JNIEnv,
    _class: JClass,
    activity: JObject,
    files_dir: JString,
    sdk: jint,
) {
    let dir: String = env
        .get_string(&files_dir)
        .map(|s| s.into())
        .unwrap_or_default();
    let Ok(vm) = env.get_java_vm() else { return };
    let Ok(activity_ref) = env.new_global_ref(&activity) else {
        return;
    };
    let _ = BRIDGE.set(Bridge {
        vm,
        activity: activity_ref,
        files_dir: dir,
        sdk,
    });
}

fn jstring_to_string(env: &mut JNIEnv, s: &JString) -> String {
    if s.is_null() {
        return String::new();
    }
    env.get_string(s).map(|x| x.into()).unwrap_or_default()
}

/// Result of a document pick / save operation.
#[no_mangle]
pub extern "system" fn Java_dev_dioxus_main_MainActivity_nativeOnFileResult(
    mut env: JNIEnv,
    _class: JClass,
    request_id: jlong,
    ok: jboolean,
    kind: JString,
    files_json: JString,
    error: JString,
) {
    let kind_s = jstring_to_string(&mut env, &kind);
    let json_s = jstring_to_string(&mut env, &files_json);
    let err_s = jstring_to_string(&mut env, &error);
    let ok_b = ok != 0;
    if kind_s == "save" {
        let path = if json_s.is_empty() {
            None
        } else {
            Some(json_s)
        };
        super::push_file_event(FileEvent::Saved {
            request_id,
            ok: ok_b,
            path,
        });
        return;
    }
    let mut paths = Vec::new();
    let mut names = Vec::new();
    if !json_s.is_empty() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&json_s) {
            if let Some(arr) = v.as_array() {
                for item in arr {
                    if let Some(p) = item.get("path").and_then(|x| x.as_str()) {
                        paths.push(p.to_string());
                    }
                    if let Some(n) = item.get("name").and_then(|x| x.as_str()) {
                        names.push(n.to_string());
                    }
                }
            }
        }
    }
    if !ok_b && !err_s.is_empty() {
        toasts_push(&err_s);
    }
    super::push_file_event(FileEvent::Picked {
        request_id,
        ok: ok_b,
        paths,
        names,
    });
}

fn toasts_push(msg: &str) {
    super::push_intent_action(IntentAction::OpenScreen(format!("toast:{msg}")));
}

/// Biometric prompt result.
#[no_mangle]
pub extern "system" fn Java_dev_dioxus_main_MainActivity_nativeOnBiometric(
    _env: JNIEnv,
    _class: JClass,
    request_id: jlong,
    ok: jboolean,
) {
    super::push_biometric_result(request_id, ok != 0);
}

/// Intent / share / notification actions forwarded from Kotlin.
/// `kind` is one of: `open_note`, `share_text`, `incoming_files`, `open_screen`, `open_document`.
#[no_mangle]
pub extern "system" fn Java_dev_dioxus_main_MainActivity_nativeOnIntent(
    mut env: JNIEnv,
    _class: JClass,
    kind: JString,
    arg1: JString,
    arg2: JString,
) {
    let kind_s = jstring_to_string(&mut env, &kind);
    let a1 = jstring_to_string(&mut env, &arg1);
    let _a2 = jstring_to_string(&mut env, &arg2);
    match kind_s.as_str() {
        "open_note" => super::push_intent_action(IntentAction::OpenNote(a1)),
        "share_text" => super::push_intent_action(IntentAction::NewNoteFromShare { text: a1 }),
        "open_screen" => super::push_intent_action(IntentAction::OpenScreen(a1)),
        "incoming_files" => {
            let mut paths = Vec::new();
            let mut names = Vec::new();
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&a1) {
                if let Some(arr) = v.as_array() {
                    for item in arr {
                        if let Some(p) = item.get("path").and_then(|x| x.as_str()) {
                            paths.push(p.to_string());
                        }
                        if let Some(n) = item.get("name").and_then(|x| x.as_str()) {
                            names.push(n.to_string());
                        }
                    }
                }
            }
            super::push_intent_action(IntentAction::IncomingFiles { paths, names });
        }
        _ => {}
    }
}

/// Runtime permission result (currently only notifications).
#[no_mangle]
pub extern "system" fn Java_dev_dioxus_main_MainActivity_nativeOnPermission(
    _env: JNIEnv,
    _class: JClass,
    _request_id: jlong,
    granted: jboolean,
) {
    super::push_permission_event(super::PermissionEvent::Notifications {
        granted: granted != 0,
    });
}

/// Called by the alarm receiver after an alarm fires: returns the next
/// trigger time (epoch ms) strictly after `after_ms`, or 0 when the alarm is
/// one-shot / disabled / removed.
#[no_mangle]
pub extern "system" fn Java_dev_dioxus_main_MainActivity_nativeAlarmNext(
    mut env: JNIEnv,
    _class: JClass,
    alarm_id: JString,
    after_ms: jlong,
) -> jlong {
    let id = jstring_to_string(&mut env, &alarm_id);
    crate::storage::alarm_next_trigger(&id, after_ms).unwrap_or(0)
}

/// Called by the silent backup receiver. Creates the due backup (if any) and
/// returns the next scheduled trigger time in ms, or 0 when backups are off.
#[no_mangle]
pub extern "system" fn Java_dev_dioxus_main_MainActivity_nativeRunBackup(
    _env: JNIEnv,
    _class: JClass,
) -> jlong {
    crate::storage::run_due_backup_from_background().unwrap_or(0)
}

/// Called by the alarm "snooze" action: returns the snoozed trigger time.
#[no_mangle]
pub extern "system" fn Java_dev_dioxus_main_MainActivity_nativeSnoozeAlarm(
    mut env: JNIEnv,
    _class: JClass,
    alarm_id: JString,
    minutes: jint,
) -> jlong {
    let id = jstring_to_string(&mut env, &alarm_id);
    crate::storage::snooze_alarm(&id, minutes.max(1) as i64).unwrap_or(0)
}

/// Called by `MainActivity.onBackPressed()`. Returns true when the UI handled
/// the back press (an overlay/screen was closed); false tells Kotlin to let
/// the system finish the activity (we are at the Home root).
#[no_mangle]
pub extern "system" fn Java_dev_dioxus_main_MainActivity_nativeOnBackPressed(
    _env: JNIEnv,
    _class: JClass,
) -> jboolean {
    if AT_ROOT.load(std::sync::atomic::Ordering::SeqCst) {
        JNI_FALSE
    } else {
        super::push_intent_action(IntentAction::BackPressed);
        JNI_TRUE
    }
}

/// Called by the alarm "done/dismiss" action.
#[no_mangle]
pub extern "system" fn Java_dev_dioxus_main_MainActivity_nativeDismissAlarm(
    mut env: JNIEnv,
    _class: JClass,
    alarm_id: JString,
) {
    let id = jstring_to_string(&mut env, &alarm_id);
    crate::storage::dismiss_alarm_fired(&id);
}
