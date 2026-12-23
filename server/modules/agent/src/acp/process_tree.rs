//! Windows process lifetime for the HTTP host and its local agents.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::System::{
    JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    },
    Threading::GetCurrentProcess,
};

pub fn bind_server_children() -> std::io::Result<()> {
    // A child can launch Node, an ACP adapter and finally another codial.exe.
    // Keep the only job handle in the server until Windows tears down the process.
    static JOB: std::sync::OnceLock<OwnedHandle> = std::sync::OnceLock::new();
    if JOB.get().is_some() {
        return Ok(());
    }
    // SAFETY: null attributes create a non-inheritable handle. The unnamed job
    // is owned exactly once. The limits struct contains only zero-valid fields.
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(raw);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        ) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        // Install before assignment: dropping the last handle after assignment
        // would also terminate the server itself.
        let job = JOB.get_or_init(|| job);
        if AssignProcessToJobObject(job.as_raw_handle(), GetCurrentProcess()) == 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}
