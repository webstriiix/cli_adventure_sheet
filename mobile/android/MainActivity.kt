package dev.dioxus.main

import android.content.Intent
import android.os.Process
import androidx.core.content.FileProvider
import java.io.File

typealias BuildConfig = com.webstriix.adventuresheet.BuildConfig

class MainActivity : WryActivity() {
    /** Going back from the first screen leaves the app open in the background. */
    @Deprecated("Android 13 has another way, for apps that opt in")
    override fun onBackPressed() {
        moveTaskToBack(true)
    }

    /** Android asks whether to install this file. Called by `folder.rs`. */
    fun installUpdate(apk: String) {
        val uri = FileProvider.getUriForFile(this, "$packageName.updates", File(apk))
        startActivity(
            Intent(Intent.ACTION_VIEW)
                .setDataAndType(uri, "application/vnd.android.package-archive")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        )
    }

    /**
     * Dioxus 0.7 cannot start its screens a second time in one process: it exits
     * when they are destroyed, and crashes on the way. Ending here instead lets
     * Android start the app again in a new process (see the manifest).
     */
    override fun onDestroy() {
        super.onDestroy()
        Process.killProcess(Process.myPid())
    }
}
