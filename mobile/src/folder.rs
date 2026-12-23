//! Where the app keeps its files on Android.

/// Keep the files in the app's private folder. Not the usual one: Android copies
/// that to the owner's Google account, and the saved login belongs only here.
#[cfg(target_os = "android")]
pub fn choose() -> Result<(), String> {
    let folder = no_backup_folder().map_err(|e| format!("No folder for the app's files: {e}"))?;
    adventure_sheet_core::utils::folders::use_folder(folder);
    Ok(())
}

/// Other systems have a home folder, which the library finds itself.
#[cfg(not(target_os = "android"))]
pub fn choose() -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "android")]
fn no_backup_folder() -> jni::errors::Result<String> {
    use jni::objects::{JObject, JString};

    let context = ndk_context::android_context();
    // SAFETY: set by the activity that starts this app, before it calls `main`.
    let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) }?;
    let mut env = vm.attach_current_thread()?;
    // SAFETY: as above. The activity owns the reference, and this only borrows it.
    let activity = unsafe { JObject::from_raw(context.context().cast()) };
    let folder = env
        .call_method(activity, "getNoBackupFilesDir", "()Ljava/io/File;", &[])?
        .l()?;
    let path: JString = env
        .call_method(folder, "getAbsolutePath", "()Ljava/lang/String;", &[])?
        .l()?
        .into();
    Ok(env.get_string(&path)?.into())
}
