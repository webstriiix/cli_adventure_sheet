package dev.dioxus.main

import android.os.Process

typealias BuildConfig = com.webstriix.adventuresheet.BuildConfig

class MainActivity : WryActivity() {
    /** Going back from the first screen leaves the app open in the background. */
    @Deprecated("Android 13 has another way, for apps that opt in")
    override fun onBackPressed() {
        moveTaskToBack(true)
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
