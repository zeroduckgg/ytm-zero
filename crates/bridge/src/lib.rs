//! Jembatan ke `Bridge.kt`: semua argumen dan hasil berupa String.
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};
use std::ffi::c_void;
use std::sync::OnceLock;

static BRIDGE: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

/// # Safety
/// `vm` dan `activity` harus pointer JavaVM dan Activity yang masih hidup.
pub unsafe fn init(vm: *mut c_void, activity: *mut c_void) -> jni::errors::Result<()> {
    let vm = unsafe { JavaVM::from_raw(vm.cast())? };
    let class = {
        let mut env = vm.attach_current_thread_permanently()?;
        let activity = unsafe { JObject::from_raw(activity.cast()) };
        let loader = env.call_method(&activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
        let name = env.new_string("id.pribadi.ytm.Bridge")?;
        let class = env
            .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[(&name).into()])?
            .l()?;
        let class = JClass::from(class);
        env.call_static_method(&class, "init", "(Landroid/content/Context;)V", &[(&activity).into()])?;
        env.new_global_ref(class)?
    };
    let _ = BRIDGE.set((vm, class));
    Ok(())
}

fn invoke(env: &mut JNIEnv, class: &JClass, method: &str, args: &[&str]) -> jni::errors::Result<String> {
    let strings = args.iter().map(|a| env.new_string(a)).collect::<jni::errors::Result<Vec<_>>>()?;
    let values: Vec<JValue> = strings.iter().map(Into::into).collect();
    let signature = format!("({})Ljava/lang/String;", "Ljava/lang/String;".repeat(args.len()));
    let out = env.call_static_method(class, method, signature, &values)?.l()?;
    Ok(env.get_string(&JString::from(out))?.into())
}

pub fn call(method: &str, args: &[&str]) -> Result<String, String> {
    let (vm, class) = BRIDGE.get().ok_or("jembatan Android belum siap")?;
    let mut env = vm.attach_current_thread_permanently().map_err(|e| e.to_string())?;
    let out = env.with_local_frame(16, |env| invoke(env, class.as_obj().into(), method, args));
    match out {
        Ok(text) => text.strip_prefix("ERR:").map_or(Ok(text.clone()), |e| Err(e.to_string())),
        Err(e) => {
            // Exception Java harus dibersihkan sebelum panggilan berikutnya.
            let _ = env.exception_clear();
            Err(e.to_string())
        }
    }
}
