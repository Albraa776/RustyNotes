package dev.dioxus.main

import android.Manifest
import android.app.Activity
import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.media.AudioAttributes
import android.media.MediaMetadataRetriever
import android.media.MediaPlayer
import android.media.RingtoneManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.IBinder
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.provider.OpenableColumns
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.view.WindowManager
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONArray
import org.json.JSONObject

typealias BuildConfig = io.github.albraa776.rustynotes.BuildConfig

/**
 * RustyNotes Android host activity.
 *
 * Every bit of product logic lives in Rust; this class and the small
 * receivers/services below are only the thin OS bridge: silent backup alarms,
 * per-note alarm notifications, document pickers, biometrics and keystore
 * wrapping.
 */
class MainActivity : WryActivity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        rnFilesDir = filesDir.absolutePath
        try {
            nativeInit(this, filesDir.absolutePath, Build.VERSION.SDK_INT)
        } catch (t: Throwable) {
            // Native library not ready — should not happen, but never crash the UI.
        }
        super.onCreate(savedInstanceState)
        try {
            handleIntent(intent)
        } catch (_: Throwable) {
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        try {
            handleIntent(intent)
        } catch (_: Throwable) {
        }
    }

    /**
     * Back button / back gesture: first let the RustyNotes UI close whatever
     * is open (sheet, editor, preview, non-home tab). Only when we are at the
     * Home root does back leave the app.
     */
    override fun onBackPressed() {
        try {
            if (nativeOnBackPressed()) {
                return
            }
        } catch (_: Throwable) {
        }
        super.onBackPressed()
    }

    // ------------------------------------------------------------------
    // Native declarations (implemented in Rust, exported from libmain.so)
    // ------------------------------------------------------------------
    companion object {
        init {
            System.loadLibrary("main")
        }

        @JvmStatic
        external fun nativeInit(activity: MainActivity, filesDir: String, sdk: Int)

        @JvmStatic
        external fun nativeOnFileResult(
            reqId: Long,
            ok: Boolean,
            kind: String,
            filesJson: String,
            error: String,
        )

        @JvmStatic
        external fun nativeOnBiometric(reqId: Long, ok: Boolean)

        @JvmStatic
        external fun nativeOnIntent(kind: String, arg1: String, arg2: String)

        @JvmStatic
        external fun nativeOnPermission(reqId: Long, granted: Boolean)

        @JvmStatic
        external fun nativeAlarmNext(alarmId: String, afterMs: Long): Long

        @JvmStatic
        external fun nativeRunBackup(): Long

        @JvmStatic
        external fun nativeSnoozeAlarm(alarmId: String, minutes: Int): Long

        @JvmStatic
        external fun nativeDismissAlarm(alarmId: String)

        @JvmStatic
        external fun nativeOnBackPressed(): Boolean

        const val REQ_PICK = 4101
        const val REQ_SAVE = 4102
        const val REQ_NOTIF_PERM = 4103
        const val PREFS = "rnotes_prefs"
        const val KEY_ALARMS = "alarms_json"
        const val KEY_ALARM_INDEX = "alarm_ids"
        const val NOTIF_ID_ALARM = 7301
        const val NOTIF_ID_RING = 7302
        const val ALARM_ACTION = "dev.dioxus.main.ALARM_FIRE"
        const val ACTION_ALARM_BUTTON = "dev.dioxus.main.ALARM_BUTTON"

        @Volatile
        var rnFilesDir: String = ""

        fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

        // ── Silent backup alarm ──────────────────────────────────────
        fun scheduleBackupAlarmStatic(context: Context, triggerAt: Long) {
            try {
                val am = context.getSystemService(Context.ALARM_SERVICE) as AlarmManager
                val intent = Intent(context, BackupReceiver::class.java).setAction("dev.dioxus.main.BACKUP_FIRE")
                val pi = PendingIntent.getBroadcast(
                    context,
                    1001,
                    intent,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )
                if (triggerAt <= 0L) {
                    am.cancel(pi)
                } else {
                    am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerAt, pi)
                }
            } catch (_: Throwable) {
            }
        }

        // ── Per-note alarms ──────────────────────────────────────────
        fun loadAlarms(context: Context): JSONArray {
            val raw = prefs(context).getString(KEY_ALARMS, "[]") ?: "[]"
            return try {
                JSONArray(raw)
            } catch (_: Throwable) {
                JSONArray()
            }
        }

        fun findAlarm(context: Context, alarmId: String): JSONObject? {
            val arr = loadAlarms(context)
            for (i in 0 until arr.length()) {
                val o = arr.optJSONObject(i) ?: continue
                if (o.optString("id") == alarmId) return o
            }
            return null
        }

        fun cancelNoteAlarmStatic(context: Context, alarmId: String) {
            try {
                val am = context.getSystemService(Context.ALARM_SERVICE) as AlarmManager
                val intent = Intent(context, AlarmReceiver::class.java).setAction(ALARM_ACTION)
                val pi = PendingIntent.getBroadcast(
                    context,
                    alarmId.hashCode(),
                    intent,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )
                am.cancel(pi)
            } catch (_: Throwable) {
            }
        }

        fun scheduleNoteAlarmStatic(context: Context, alarmId: String, triggerAt: Long) {
            try {
                if (triggerAt <= 0L) {
                    cancelNoteAlarmStatic(context, alarmId)
                    return
                }
                val am = context.getSystemService(Context.ALARM_SERVICE) as AlarmManager
                val intent = Intent(context, AlarmReceiver::class.java).apply {
                    setAction(ALARM_ACTION)
                    putExtra("alarm_id", alarmId)
                    putExtra("trigger_ms", triggerAt)
                }
                val pi = PendingIntent.getBroadcast(
                    context,
                    alarmId.hashCode(),
                    intent,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )
                var exact = true
                if (Build.VERSION.SDK_INT >= 31) {
                    try {
                        exact = am.canScheduleExactAlarms()
                    } catch (_: Throwable) {
                        exact = false
                    }
                }
                if (exact) {
                    am.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerAt, pi)
                } else {
                    am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerAt, pi)
                }
            } catch (_: Throwable) {
                try {
                    val am = context.getSystemService(Context.ALARM_SERVICE) as AlarmManager
                    val intent = Intent(context, AlarmReceiver::class.java).apply {
                        setAction(ALARM_ACTION)
                        putExtra("alarm_id", alarmId)
                        putExtra("trigger_ms", triggerAt)
                    }
                    val pi = PendingIntent.getBroadcast(
                        context,
                        alarmId.hashCode(),
                        intent,
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                    )
                    am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerAt, pi)
                } catch (_: Throwable) {
                }
            }
        }

        /**
         * Re-schedule everything after boot / time change / package replace:
         * catches up a due backup and rolls past note alarms forward.
         */
        fun rescheduleAllStatic(context: Context) {
            try {
                val nextBackup = nativeRunBackup()
                if (nextBackup > 0L) scheduleBackupAlarmStatic(context, nextBackup)
            } catch (_: Throwable) {
            }
            try {
                val now = System.currentTimeMillis()
                val arr = loadAlarms(context)
                for (i in 0 until arr.length()) {
                    val o = arr.optJSONObject(i) ?: continue
                    val id = o.optString("id")
                    var t = o.optLong("trigger_ms", 0L)
                    if (t <= now) {
                        t = try {
                            nativeAlarmNext(id, now)
                        } catch (_: Throwable) {
                            0L
                        }
                    }
                    scheduleNoteAlarmStatic(context, id, t)
                }
            } catch (_: Throwable) {
            }
        }
    }

    // ------------------------------------------------------------------
    // Methods called from Rust (JNI)
    // ------------------------------------------------------------------

    fun rnScheduleBackupAlarm(triggerAt: Long) {
        scheduleBackupAlarmStatic(applicationContext, triggerAt)
    }

    fun rnScheduleNoteAlarms(json: String) {
        try {
            val arr = JSONArray(json)
            val p = prefs(this)
            val old = loadAlarms(this)
            val newIds = HashMap<String, Boolean>()
            for (i in 0 until arr.length()) {
                val o = arr.optJSONObject(i) ?: continue
                val id = o.optString("id")
                if (id.isNotEmpty()) newIds[id] = true
            }
            // Cancel alarms that no longer exist.
            for (i in 0 until old.length()) {
                val o = old.optJSONObject(i) ?: continue
                val id = o.optString("id")
                if (id.isNotEmpty() && !newIds.containsKey(id)) {
                    cancelNoteAlarmStatic(applicationContext, id)
                }
            }
            p.edit().putString(KEY_ALARMS, json).apply()
            for (i in 0 until arr.length()) {
                val o = arr.optJSONObject(i) ?: continue
                val id = o.optString("id")
                val t = o.optLong("trigger_ms", 0L)
                if (id.isNotEmpty()) scheduleNoteAlarmStatic(applicationContext, id, t)
            }
        } catch (_: Throwable) {
        }
    }

    fun rnPickDocument(reqId: Long, mime: String, multiple: Boolean) {
        try {
            pendingPickReq = reqId
            val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                if (mime.contains(",")) {
                    type = "*/*"
                    putExtra(Intent.EXTRA_MIME_TYPES, mime.split(",").map { it.trim() }.toTypedArray())
                } else {
                    type = if (mime.isBlank()) "*/*" else mime
                }
                putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple)
            }
            startActivityForResult(intent, REQ_PICK)
        } catch (t: Throwable) {
            pendingPickReq = -1L
            nativeOnFileResult(reqId, false, "pick", "", "تعذّر فتح منتقي الملفات")
        }
    }

    fun rnSaveDocument(reqId: Long, displayName: String, mime: String, tmpPath: String) {
        try {
            pendingSaveReq = reqId
            pendingSaveTmp = tmpPath
            val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = if (mime.isBlank()) "application/octet-stream" else mime
                putExtra(Intent.EXTRA_TITLE, displayName)
            }
            startActivityForResult(intent, REQ_SAVE)
        } catch (t: Throwable) {
            pendingSaveReq = -1L
            nativeOnFileResult(reqId, false, "save", "", "تعذّر فتح نافذة الحفظ")
        }
    }

    fun rnShareText(text: String, title: String) {
        try {
            val send = Intent(Intent.ACTION_SEND).apply {
                type = "text/plain"
                putExtra(Intent.EXTRA_TEXT, text)
                putExtra(Intent.EXTRA_SUBJECT, title)
            }
            startActivity(Intent.createChooser(send, title))
        } catch (_: Throwable) {
        }
    }

    fun rnOpenUrl(url: String) {
        try {
            val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            startActivity(intent)
        } catch (_: Throwable) {
        }
    }

    fun rnToast(msg: String) {
        runOnUiThread {
            try {
                android.widget.Toast.makeText(applicationContext, msg, android.widget.Toast.LENGTH_SHORT).show()
            } catch (_: Throwable) {
            }
        }
    }

    fun rnRequestNotificationPermission() {
        try {
            if (Build.VERSION.SDK_INT >= 33) {
                requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), REQ_NOTIF_PERM)
            } else {
                nativeOnPermission(REQ_NOTIF_PERM.toLong(), notificationsAllowed())
            }
        } catch (_: Throwable) {
        }
    }

    fun rnNotificationsEnabled(): Boolean = notificationsAllowed()

    private fun notificationsAllowed(): Boolean {
        return try {
            NotificationManagerCompat.from(this).areNotificationsEnabled()
        } catch (_: Throwable) {
            true
        }
    }

    fun rnRequestBiometric(reqId: Long, title: String) {
        runOnUiThread {
            try {
                val bm = BiometricManager.from(this)
                val authenticators = BiometricManager.Authenticators.BIOMETRIC_WEAK or
                    BiometricManager.Authenticators.DEVICE_CREDENTIAL
                val can = bm.canAuthenticate(authenticators)
                if (can != BiometricManager.BIOMETRIC_SUCCESS) {
                    nativeOnBiometric(reqId, false)
                    return@runOnUiThread
                }
                val executor = ContextCompat.getMainExecutor(this)
                val prompt = BiometricPrompt(
                    this,
                    executor,
                    object : BiometricPrompt.AuthenticationCallback() {
                        override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                            nativeOnBiometric(reqId, true)
                        }

                        override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                            nativeOnBiometric(reqId, false)
                        }

                        override fun onAuthenticationFailed() {
                            // Keep the prompt open; the user can retry or use the PIN.
                        }
                    },
                )
                val info = BiometricPrompt.PromptInfo.Builder()
                    .setTitle(title)
                    .setSubtitle("أو أدخل رمز التطبيق المكوّن من 9 أرقام على الأقل")
                    .setAllowedAuthenticators(authenticators)
                    .build()
                prompt.authenticate(info)
            } catch (t: Throwable) {
                nativeOnBiometric(reqId, false)
            }
        }
    }

    // ── Keystore-backed wrapping of the vault key ──────────────────
    private fun keystoreKey(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore")
        ks.load(null)
        val existing = ks.getKey("rnotes_bio_key", null) as? SecretKey
        if (existing != null) return existing
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(
            KeyGenParameterSpec.Builder(
                "rnotes_bio_key",
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setRandomizedEncryptionRequired(true)
                .build(),
        )
        return gen.generateKey()
    }

    fun rnKeystoreWrap(b64: String): String? {
        return try {
            val plain = Base64.decode(b64, Base64.NO_WRAP)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, keystoreKey())
            val iv = cipher.iv
            val ct = cipher.doFinal(plain)
            val out = ByteArray(1 + iv.size + ct.size)
            out[0] = iv.size.toByte()
            System.arraycopy(iv, 0, out, 1, iv.size)
            System.arraycopy(ct, 0, out, 1 + iv.size, ct.size)
            Base64.encodeToString(out, Base64.NO_WRAP)
        } catch (t: Throwable) {
            null
        }
    }

    fun rnKeystoreUnwrap(b64: String): String? {
        return try {
            val raw = Base64.decode(b64, Base64.NO_WRAP)
            val ivLen = raw[0].toInt()
            val iv = raw.copyOfRange(1, 1 + ivLen)
            val ct = raw.copyOfRange(1 + ivLen, raw.size)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, keystoreKey(), GCMParameterSpec(128, iv))
            val plain = cipher.doFinal(ct)
            Base64.encodeToString(plain, Base64.NO_WRAP)
        } catch (t: Throwable) {
            null
        }
    }

    fun rnVideoThumbnail(srcPath: String, outPath: String): Boolean {
        var retriever: MediaMetadataRetriever? = null
        return try {
            retriever = MediaMetadataRetriever()
            retriever.setDataSource(srcPath)
            val frame: Bitmap = retriever.getFrameAtTime(1_000_000L, MediaMetadataRetriever.OPTION_CLOSEST_SYNC)
                ?: retriever.frameAtTime
                ?: return false
            val maxDim = 512f
            val scale = (maxDim / maxOf(frame.width, frame.height, 1)).coerceAtMost(1f)
            val scaled = if (scale < 1f) {
                Bitmap.createScaledBitmap(
                    frame,
                    maxOf(1, (frame.width * scale).toInt()),
                    maxOf(1, (frame.height * scale).toInt()),
                    true,
                )
            } else {
                frame
            }
            val out = File(outPath)
            out.parentFile?.mkdirs()
            out.outputStream().use { os ->
                scaled.compress(Bitmap.CompressFormat.JPEG, 80, os)
            }
            true
        } catch (t: Throwable) {
            false
        } finally {
            try {
                retriever?.release()
            } catch (_: Throwable) {
            }
        }
    }

    // ------------------------------------------------------------------
    // Activity results & permissions
    // ------------------------------------------------------------------
    private var pendingPickReq: Long = -1L
    private var pendingSaveReq: Long = -1L
    private var pendingSaveTmp: String = ""

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        when (requestCode) {
            REQ_PICK -> {
                val reqId = pendingPickReq
                pendingPickReq = -1L
                if (reqId < 0) return
                if (resultCode != Activity.RESULT_OK || data == null) {
                    nativeOnFileResult(reqId, false, "pick", "", "")
                    return
                }
                try {
                    val uris = ArrayList<Uri>()
                    val clip = data.clipData
                    if (clip != null) {
                        for (i in 0 until clip.itemCount) {
                            clip.getItemAt(i)?.uri?.let { uris.add(it) }
                        }
                    } else {
                        data.data?.let { uris.add(it) }
                    }
                    val inDir = File(filesDir, "bridge_in").apply { mkdirs() }
                    val out = JSONArray()
                    var idx = 0
                    for (uri in uris) {
                        var name = queryDisplayName(uri) ?: ("ملف_${idx + 1}")
                        name = name.replace('/', '_').replace('\\', '_')
                        val safe = name.take(80)
                        val dest = File(inDir, "${reqId}_${idx}_${safe}")
                        contentResolver.openInputStream(uri)?.use { ins ->
                            dest.outputStream().use { outs -> ins.copyTo(outs, 64 * 1024) }
                        }
                        if (dest.exists()) {
                            out.put(JSONObject().put("path", dest.absolutePath).put("name", name))
                        }
                        idx += 1
                    }
                    nativeOnFileResult(reqId, out.length() > 0, "pick", out.toString(), if (out.length() == 0) "لم يتم اختيار ملف" else "")
                } catch (t: Throwable) {
                    nativeOnFileResult(reqId, false, "pick", "", "تعذّر قراءة الملف المحدد")
                }
            }
            REQ_SAVE -> {
                val reqId = pendingSaveReq
                pendingSaveReq = -1L
                if (reqId < 0) return
                val uri = data?.data
                if (resultCode != Activity.RESULT_OK || uri == null) {
                    nativeOnFileResult(reqId, false, "save", "", "")
                    return
                }
                try {
                    contentResolver.openOutputStream(uri, "wt")?.use { outs ->
                        File(pendingSaveTmp).inputStream().use { ins -> ins.copyTo(outs, 64 * 1024) }
                    }
                    nativeOnFileResult(reqId, true, "save", uri.toString(), "")
                } catch (t: Throwable) {
                    nativeOnFileResult(reqId, false, "save", "", "تعذّر حفظ الملف")
                }
            }
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_NOTIF_PERM) {
            val granted = grantResults.isNotEmpty() && grantResults[0] == PackageManager.PERMISSION_GRANTED
            nativeOnPermission(requestCode.toLong(), granted && notificationsAllowed())
        }
    }

    private fun queryDisplayName(uri: Uri): String? {
        return try {
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0) else null
            }
        } catch (_: Throwable) {
            null
        }
    }

    // ------------------------------------------------------------------
    // Intent handling (share target, open with, notification taps)
    // ------------------------------------------------------------------
    private fun handleIntent(intent: Intent?) {
        if (intent == null) return
        val noteId = intent.getStringExtra("rn_note_id")
        if (!noteId.isNullOrEmpty()) {
            nativeOnIntent("open_note", noteId, "")
        }
        val screen = intent.getStringExtra("rn_screen")
        if (!screen.isNullOrEmpty()) {
            nativeOnIntent("open_screen", screen, "")
        }
        when (intent.action) {
            Intent.ACTION_SEND -> {
                val type = intent.type ?: ""
                if (type.startsWith("text/")) {
                    val text = intent.getStringExtra(Intent.EXTRA_TEXT) ?: ""
                    if (text.isNotEmpty()) nativeOnIntent("share_text", text, "")
                } else {
                    val uri: Uri? = if (Build.VERSION.SDK_INT >= 33) {
                        intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                    } else {
                        @Suppress("DEPRECATION")
                        intent.getParcelableExtra(Intent.EXTRA_STREAM) as? Uri
                    }
                    if (uri != null) copyIncomingAndNotify(arrayListOf(uri))
                }
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                val uris: ArrayList<Uri>? = if (Build.VERSION.SDK_INT >= 33) {
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM)
                }
                if (uris != null && uris.isNotEmpty()) copyIncomingAndNotify(uris)
            }
            Intent.ACTION_VIEW -> {
                intent.data?.let { copyIncomingAndNotify(arrayListOf(it)) }
            }
        }
    }

    private fun copyIncomingAndNotify(uris: List<Uri>) {
        try {
            val inDir = File(filesDir, "bridge_in").apply { mkdirs() }
            val out = JSONArray()
            var idx = 0
            for (uri in uris) {
                var name = queryDisplayName(uri) ?: uri.lastPathSegment ?: "ملف"
                name = name.substringAfterLast('/').replace('/', '_').replace('\\', '_')
                val dest = File(inDir, "intent_${System.currentTimeMillis()}_${idx}_${name.take(80)}")
                contentResolver.openInputStream(uri)?.use { ins ->
                    dest.outputStream().use { outs -> ins.copyTo(outs, 64 * 1024) }
                }
                if (dest.exists()) {
                    out.put(JSONObject().put("path", dest.absolutePath).put("name", name))
                }
                idx += 1
            }
            if (out.length() > 0) nativeOnIntent("incoming_files", out.toString(), "")
        } catch (_: Throwable) {
        }
    }
}

// ==========================================================================
// Receivers & service (top-level classes referenced from AndroidManifest.xml)
// ==========================================================================

/** Silent backup alarm: runs due backups in the background with zero UI. */
class BackupReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        try {
            val next = MainActivity.nativeRunBackup()
            if (next > 0L) MainActivity.scheduleBackupAlarmStatic(context.applicationContext, next)
        } catch (_: Throwable) {
        }
    }
}

/** Re-schedules alarms after boot, app update, time or timezone changes. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        try {
            MainActivity.rescheduleAllStatic(context.applicationContext)
        } catch (_: Throwable) {
        }
    }
}

/** Shows the per-note alarm notification, rings if requested and reschedules. */
class AlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val appCtx = context.applicationContext
        val alarmId = intent.getStringExtra("alarm_id") ?: return
        val triggerMs = intent.getLongExtra("trigger_ms", System.currentTimeMillis())
        val isRealert = intent.getBooleanExtra("realert", false)
        val alarm = MainActivity.findAlarm(appCtx, alarmId) ?: return
        try {
            AlarmNotifier.fire(appCtx, alarm, triggerMs, isRealert)
        } catch (_: Throwable) {
        }
        // Schedule the next occurrence (or clear).
        try {
            val after = maxOf(triggerMs, System.currentTimeMillis())
            val next = MainActivity.nativeAlarmNext(alarmId, after)
            if (next > 0L) {
                MainActivity.scheduleNoteAlarmStatic(appCtx, alarmId, next)
            }
        } catch (_: Throwable) {
        }
    }
}

/** Handles notification buttons: snooze / done. */
class AlarmActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val appCtx = context.applicationContext
        val alarmId = intent.getStringExtra("alarm_id") ?: return
        val action = intent.getStringExtra("btn") ?: ""
        when (action) {
            "snooze" -> {
                val alarm = MainActivity.findAlarm(appCtx, alarmId)
                val mins = alarm?.optJSONObject("alarm")?.optInt("snooze_minutes", 10) ?: 10
                val until = try {
                    MainActivity.nativeSnoozeAlarm(alarmId, maxOf(1, mins))
                } catch (_: Throwable) {
                    0L
                }
                if (until > 0L) {
                    val snoozeAlarm = (alarm ?: JSONObject()).let { JSONObject(it.toString()) }
                    snoozeAlarm.put("trigger_ms", until)
                    MainActivity.scheduleNoteAlarmStatic(appCtx, alarmId, until)
                    // Keep the updated trigger in prefs so boot rescheduling is consistent.
                    try {
                        val arr = MainActivity.loadAlarms(appCtx)
                        for (i in 0 until arr.length()) {
                            val o = arr.optJSONObject(i) ?: continue
                            if (o.optString("id") == alarmId) o.put("trigger_ms", until)
                        }
                        MainActivity.prefs(appCtx).edit().putString(MainActivity.KEY_ALARMS, arr.toString()).apply()
                    } catch (_: Throwable) {
                    }
                }
                RingService.stop(appCtx)
                AlarmNotifier.cancelAlarmUi(appCtx, alarmId)
            }
            "done" -> {
                try {
                    MainActivity.nativeDismissAlarm(alarmId)
                } catch (_: Throwable) {
                }
                // Cancel pending re-alerts for this alarm.
                try {
                    val am = appCtx.getSystemService(Context.ALARM_SERVICE) as AlarmManager
                    val reIntent = Intent(appCtx, AlarmReceiver::class.java).setAction(MainActivity.ALARM_ACTION)
                    val pi = PendingIntent.getBroadcast(
                        appCtx,
                        (alarmId + ":realert").hashCode(),
                        reIntent,
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                    )
                    am.cancel(pi)
                } catch (_: Throwable) {
                }
                RingService.stop(appCtx)
                AlarmNotifier.cancelAlarmUi(appCtx, alarmId)
            }
            "open" -> {
                val alarm = MainActivity.findAlarm(appCtx, alarmId)
                val vault = alarm?.optBoolean("vault", false) ?: false
                val noteId = alarm?.optString("note_id", "") ?: ""
                val launch = appCtx.packageManager.getLaunchIntentForPackage(appCtx.packageName)
                    ?: Intent(appCtx, MainActivity::class.java)
                launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                if (vault) {
                    launch.putExtra("rn_screen", "vault")
                } else if (noteId.isNotEmpty()) {
                    launch.putExtra("rn_note_id", noteId)
                }
                try {
                    appCtx.startActivity(launch)
                } catch (_: Throwable) {
                }
                RingService.stop(appCtx)
                AlarmNotifier.cancelAlarmUi(appCtx, alarmId)
            }
        }
    }
}

/** Foreground service that plays the alarm sound (ring-until-stopped or custom file). */
class RingService : Service() {
    private var player: MediaPlayer? = null
    private var vibrator: Vibrator? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val action = intent?.action ?: ACTION_START
        if (action == ACTION_STOP) {
            stopEverything()
            stopSelf()
            return START_NOT_STICKY
        }
        val alarmId = intent?.getStringExtra("alarm_id") ?: ""
        val en = intent?.getStringExtra("ui_lang") == "en"
        val title = intent?.getStringExtra("title") ?: if (en) "Note alarm" else "منبّه ملاحظة"
        try {
            startForeground(NOTIF_ID_RING, buildOngoing(alarmId, title, en))
        } catch (_: Throwable) {
        }
        val mode = intent?.getStringExtra("sound_mode") ?: "default"
        val value = intent?.getStringExtra("sound_value") ?: ""
        val loop = intent?.getBooleanExtra("loop", true) ?: true
        val vibration = intent?.getStringExtra("vibration") ?: "default"
        startSound(mode, value, loop)
        startVibration(vibration, loop)
        return START_NOT_STICKY
    }

    private fun buildOngoing(alarmId: String, title: String, en: Boolean = false): Notification {
        val open = Intent(this, AlarmActionReceiver::class.java).apply {
            putExtra("alarm_id", alarmId)
            putExtra("btn", "open")
        }
        val openPi = PendingIntent.getBroadcast(
            this,
            (alarmId + ":open").hashCode(),
            open,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val stop = Intent(this, AlarmActionReceiver::class.java).apply {
            putExtra("alarm_id", alarmId)
            putExtra("btn", "done")
        }
        val stopPi = PendingIntent.getBroadcast(
            this,
            (alarmId + ":done").hashCode(),
            stop,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(this, AlarmNotifier.ensureSilentChannel(this))
            .setSmallIcon(android.R.drawable.ic_lock_idle_alarm)
            .setContentTitle(title)
            .setContentText(if (en) "Alarm is ringing… tap to stop" else "المنبه يرن… اضغط للإيقاف")
            .setOngoing(true)
            .setCategory(NotificationCompat.CATEGORY_ALARM)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setContentIntent(openPi)
            .addAction(android.R.drawable.ic_media_pause, if (en) "Stop" else "إيقاف", stopPi)
            .build()
    }

    private fun startSound(mode: String, value: String, loop: Boolean) {
        stopPlayer()
        if (mode == "silent") return
        try {
            val mp = MediaPlayer()
            mp.setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_ALARM)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                    .build(),
            )
            when (mode) {
                "custom" -> {
                    val f = File(filesDir, "sounds/$value")
                    if (!f.exists()) return
                    mp.setDataSource(f.absolutePath)
                }
                "device" -> {
                    mp.setDataSource(this, Uri.parse(value))
                }
                else -> {
                    val uri = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM)
                        ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION)
                        ?: return
                    mp.setDataSource(this, uri)
                }
            }
            mp.isLooping = loop
            mp.prepare()
            mp.start()
            player = mp
        } catch (_: Throwable) {
        }
    }

    private fun startVibration(pattern: String, loop: Boolean) {
        if (pattern == "silent") return
        val waves: LongArray = when (pattern) {
            "light" -> longArrayOf(0, 180)
            "strong" -> longArrayOf(0, 800)
            "pulse" -> longArrayOf(0, 300, 200, 300, 200, 500)
            "heartbeat" -> longArrayOf(0, 120, 100, 120, 500)
            "knock" -> longArrayOf(0, 80, 80, 80, 80, 80, 500)
            else -> longArrayOf(0, 500, 300, 500)
        }
        try {
            val vib: Vibrator = if (Build.VERSION.SDK_INT >= 31) {
                val vm = getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as VibratorManager
                vm.defaultVibrator
            } else {
                @Suppress("DEPRECATION")
                getSystemService(Context.VIBRATOR_SERVICE) as Vibrator
            }
            vibrator = vib
            val timings = if (loop) waves.copyOf(waves.size + 1).also { it[waves.size] = 400 } else waves
            val repeat = if (loop) 0 else -1
            if (Build.VERSION.SDK_INT >= 26) {
                vib.vibrate(VibrationEffect.createWaveform(timings, repeat))
            } else {
                @Suppress("DEPRECATION")
                vib.vibrate(timings, repeat)
            }
        } catch (_: Throwable) {
        }
    }

    private fun stopPlayer() {
        try {
            player?.stop()
        } catch (_: Throwable) {
        }
        try {
            player?.release()
        } catch (_: Throwable) {
        }
        player = null
    }

    private fun stopEverything() {
        stopPlayer()
        try {
            vibrator?.cancel()
        } catch (_: Throwable) {
        }
        vibrator = null
    }

    override fun onDestroy() {
        stopEverything()
        super.onDestroy()
    }

    companion object {
        const val ACTION_START = "dev.dioxus.main.RING_START"
        const val ACTION_STOP = "dev.dioxus.main.RING_STOP"
        const val NOTIF_ID_RING = 7302

        fun start(context: Context, alarmId: String, title: String, mode: String, value: String, loop: Boolean, vibration: String, lang: String = "ar") {
            try {
                val i = Intent(context, RingService::class.java).apply {
                    setAction(ACTION_START)
                    putExtra("alarm_id", alarmId)
                    putExtra("title", title)
                    putExtra("sound_mode", mode)
                    putExtra("sound_value", value)
                    putExtra("loop", loop)
                    putExtra("vibration", vibration)
                    putExtra("ui_lang", lang)
                }
                if (Build.VERSION.SDK_INT >= 26) {
                    context.startForegroundService(i)
                } else {
                    context.startService(i)
                }
            } catch (_: Throwable) {
            }
        }

        fun stop(context: Context) {
            try {
                val i = Intent(context, RingService::class.java).setAction(ACTION_STOP)
                context.startService(i)
            } catch (_: Throwable) {
            }
        }
    }
}

/** Builds notification channels and posts per-note alarm notifications. */
object AlarmNotifier {
    fun ensureSilentChannel(context: Context): String {
        val id = "rn_ring_service"
        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        if (Build.VERSION.SDK_INT >= 26 && nm.getNotificationChannel(id) == null) {
            val ch = NotificationChannel(id, "خدمة رنين المنبه", NotificationManager.IMPORTANCE_LOW)
            ch.setSound(null, null)
            ch.enableVibration(false)
            nm.createNotificationChannel(ch)
        }
        return id
    }

    private fun vibrationPattern(name: String): LongArray = when (name) {
        "light" -> longArrayOf(0, 180)
        "strong" -> longArrayOf(0, 800)
        "pulse" -> longArrayOf(0, 300, 200, 300, 200, 500)
        "heartbeat" -> longArrayOf(0, 120, 100, 120, 500)
        "knock" -> longArrayOf(0, 80, 80, 80, 80, 80, 500)
        "silent" -> longArrayOf(0)
        else -> longArrayOf(0, 500, 300, 500)
    }

    private fun ensureChannel(context: Context, soundMode: String, soundValue: String, vibration: String, soundByService: Boolean, en: Boolean): String {
        val soundKey = when (soundMode) {
            "device" -> "dev_" + Integer.toHexString(soundValue.hashCode())
            "custom" -> "cus_" + Integer.toHexString(soundValue.hashCode())
            "silent" -> "silent"
            else -> "default"
        }
        val vibKey = if (vibration == "silent" || soundByService) "v0" else "v1_" + Integer.toHexString(vibration.hashCode())
        val alarmFlag = if (soundByService) "svc" else "chan"
        val id = "rn_alarm_${soundKey}_${vibKey}_$alarmFlag"
        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        if (Build.VERSION.SDK_INT >= 26 && nm.getNotificationChannel(id) == null) {
            val ch = NotificationChannel(id, if (en) "Note alarms ($id)" else "منبهات الملاحظات ($id)", NotificationManager.IMPORTANCE_HIGH)
            ch.description = if (en) "Note alarm notifications" else "تنبيهات منبهات الملاحظة"
            ch.lockscreenVisibility = Notification.VISIBILITY_PRIVATE
            if (!soundByService) {
                when (soundMode) {
                    "default" -> {
                        ch.setSound(RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION), android.media.AudioAttributes.Builder().setUsage(android.media.AudioAttributes.USAGE_NOTIFICATION_EVENT).build())
                    }
                    "device" -> {
                        ch.setSound(Uri.parse(soundValue), android.media.AudioAttributes.Builder().setUsage(android.media.AudioAttributes.USAGE_ALARM).build())
                    }
                    else -> ch.setSound(null, null)
                }
            } else {
                ch.setSound(null, null)
            }
            if (vibration == "silent" || soundByService) {
                ch.enableVibration(false)
            } else {
                ch.enableVibration(true)
                ch.vibrationPattern = vibrationPattern(vibration)
            }
            nm.createNotificationChannel(ch)
        }
        return id
    }

    /** Fire the alarm UI (notification + optional ring service + re-alert). */
    fun fire(context: Context, entry: JSONObject, triggerMs: Long, isRealert: Boolean) {
        val alarmId = entry.optString("id")
        val lang = entry.optString("ui_lang", "ar")
        val en = lang == "en"
        val vault = entry.optBoolean("vault", false)
        val alarm = entry.optJSONObject("alarm") ?: JSONObject()
        val title = entry.optString("title", "")
        val label = alarm.optString("label", "")
        val ring = alarm.optBoolean("ring_until_stopped", false)
        val realert = alarm.optInt("realert_every_minutes", 0)
        val sound = alarm.optJSONObject("sound") ?: JSONObject()
        val soundMode = sound.optString("type", "default")
        val soundValue = when (soundMode) {
            "device" -> sound.optString("uri", "")
            "custom" -> sound.optString("hash", "")
            else -> ""
        }
        val vibration = alarm.optString("vibration", "default")
        // Custom audio files always play through the ring service so the
        // exact file is used (private app storage isn't readable by the
        // notification daemon).
        val soundByService = ring || soundMode == "custom"
        val channelId = ensureChannel(context, soundMode, soundValue, vibration, soundByService, en)

        val safeTitle = if (vault) (if (en) "Vault note 🔒" else "ملاحظة في الخزنة 🔒") else if (title.isNotBlank()) title else (if (en) "Note alarm" else "منبّه ملاحظة")
        val body = if (vault) {
            if (en) "You have a reminder in a locked note — open the app and enter the vault PIN" else "لديك تذكير في ملاحظة مقفلة — افتح التطبيق وأدخل رمز الخزنة"
        } else if (label.isNotBlank()) label else (if (en) "You have a reminder" else "لديك تذكير")

        val open = Intent(context, AlarmActionReceiver::class.java).apply {
            putExtra("alarm_id", alarmId)
            putExtra("btn", "open")
        }
        val openPi = PendingIntent.getBroadcast(
            context,
            (alarmId + ":open").hashCode(),
            open,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val snooze = Intent(context, AlarmActionReceiver::class.java).apply {
            putExtra("alarm_id", alarmId)
            putExtra("btn", "snooze")
        }
        val snoozePi = PendingIntent.getBroadcast(
            context,
            (alarmId + ":snooze").hashCode(),
            snooze,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val done = Intent(context, AlarmActionReceiver::class.java).apply {
            putExtra("alarm_id", alarmId)
            putExtra("btn", "done")
        }
        val donePi = PendingIntent.getBroadcast(
            context,
            (alarmId + ":done").hashCode(),
            done,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val builder = NotificationCompat.Builder(context, channelId)
            .setSmallIcon(android.R.drawable.ic_lock_idle_alarm)
            .setContentTitle(safeTitle)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setCategory(NotificationCompat.CATEGORY_ALARM)
            .setPriority(NotificationCompat.PRIORITY_MAX)
            .setAutoCancel(true)
            .setOngoing(ring)
            .setContentIntent(openPi)
            .addAction(android.R.drawable.checkbox_on_background, if (en) "Done" else "تم", donePi)
            .addAction(android.R.drawable.ic_lock_idle_alarm, if (en) "Snooze" else "غفوة", snoozePi)

        if (!vault) {
            try {
                val wake = context.getSystemService(Context.POWER_SERVICE) as android.os.PowerManager
                @Suppress("DEPRECATION")
                val lock = wake.newWakeLock(
                    android.os.PowerManager.FULL_WAKE_LOCK or android.os.PowerManager.ACQUIRE_CAUSES_WAKEUP or android.os.PowerManager.SCREEN_BRIGHT_WAKE_LOCK,
                    "rnotes:alarm",
                )
                lock.acquire(5000)
            } catch (_: Throwable) {
            }
        }
        try {
            val full = PendingIntent.getActivity(
                context,
                (alarmId + ":full").hashCode(),
                Intent(context, MainActivity::class.java).apply {
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    if (vault) putExtra("rn_screen", "vault") else putExtra("rn_note_id", entry.optString("note_id", ""))
                },
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            builder.setFullScreenIntent(full, true)
        } catch (_: Throwable) {
        }

        try {
            val nm = NotificationManagerCompat.from(context)
            if (nm.areNotificationsEnabled()) {
                nm.notify(MainActivity.NOTIF_ID_ALARM + alarmId.hashCode().and(0x0FFFFFFF), builder.build())
            }
        } catch (_: Throwable) {
        }

        if (soundByService && !isRealert) {
            RingService.start(context, alarmId, safeTitle, soundMode, soundValue, ring, vibration, lang)
        }

        // Re-alert until acknowledged.
        if (realert in 1..600) {
            try {
                val am = context.getSystemService(Context.ALARM_SERVICE) as AlarmManager
                val i = Intent(context, AlarmReceiver::class.java).apply {
                    setAction(MainActivity.ALARM_ACTION)
                    putExtra("alarm_id", alarmId)
                    putExtra("realert", true)
                    putExtra("trigger_ms", System.currentTimeMillis() + realert * 60_000L)
                }
                val pi = PendingIntent.getBroadcast(
                    context,
                    (alarmId + ":realert").hashCode(),
                    i,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )
                am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, System.currentTimeMillis() + realert * 60_000L, pi)
            } catch (_: Throwable) {
            }
        }
    }

    fun cancelAlarmUi(context: Context, alarmId: String) {
        try {
            NotificationManagerCompat.from(context).cancel(MainActivity.NOTIF_ID_ALARM + alarmId.hashCode().and(0x0FFFFFFF))
        } catch (_: Throwable) {
        }
    }
}
