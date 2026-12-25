//! What only Android itself can say or do: where the app keeps its files, and
//! installing an update.

use std::path::{Path, PathBuf};

/// Keep the files in the app's private folder. Not the usual one: Android copies
/// that to the owner's Google account, and the saved login belongs only here.
#[cfg(target_os = "android")]
pub fn choose() -> Result<(), String> {
    let folder = android::folder("getNoBackupFilesDir")
        .map_err(|e| format!("No folder for the app's files: {e}"))?;
    adventure_sheet_core::utils::folders::use_folder(folder);
    Ok(())
}

/// Other systems have a home folder, which the library finds itself.
#[cfg(not(target_os = "android"))]
pub fn choose() -> Result<(), String> {
    Ok(())
}

/// For downloaded updates. `android/res/xml/updates.xml` lets the installer read
/// this folder, and nothing else.
#[cfg(target_os = "android")]
pub fn updates() -> Result<PathBuf, String> {
    let cache = android::folder("getCacheDir").map_err(|e| e.to_string())?;
    Ok(Path::new(&cache).join("updates"))
}

#[cfg(not(target_os = "android"))]
pub fn updates() -> Result<PathBuf, String> {
    let name = format!("adventure-sheet-updates-{}", std::process::id());
    Ok(std::env::temp_dir().join(name))
}

/// Opens Android's question whether to install this APK.
#[cfg(target_os = "android")]
pub fn install(apk: &Path) -> Result<(), String> {
    android::install(&apk.to_string_lossy()).map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
pub fn install(_apk: &Path) -> Result<(), String> {
    Err("only Android can install it".into())
}

#[cfg(target_os = "android")]
mod android {
    use jni::JNIEnv;
    use jni::errors::Result;
    use jni::objects::{JObject, JString};

    fn with_activity<T>(work: impl FnOnce(&mut JNIEnv, &JObject) -> Result<T>) -> Result<T> {
        let context = ndk_context::android_context();
        // SAFETY: set by the activity that starts this app, before it calls `main`.
        let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) }?;
        let mut env = vm.attach_current_thread()?;
        // SAFETY: as above. The activity owns the reference, and this only borrows it.
        let activity = unsafe { JObject::from_raw(context.context().cast()) };
        let result = work(&mut env, &activity);
        if env.exception_check()? {
            // Writes it to the log. The next call would crash if it stayed.
            env.exception_describe()?;
            env.exception_clear()?;
        }
        result
    }

    /// The path of the folder that this method of the activity gives.
    pub fn folder(method: &str) -> Result<String> {
        with_activity(|env, activity| {
            let folder = env
                .call_method(activity, method, "()Ljava/io/File;", &[])?
                .l()?;
            let path: JString = env
                .call_method(folder, "getAbsolutePath", "()Ljava/lang/String;", &[])?
                .l()?
                .into();
            Ok(env.get_string(&path)?.into())
        })
    }

    pub fn install(apk: &str) -> Result<()> {
        with_activity(|env, activity| {
            let apk = env.new_string(apk)?;
            env.call_method(
                activity,
                "installUpdate",
                "(Ljava/lang/String;)V",
                &[(&apk).into()],
            )?;
            Ok(())
        })
    }
}
