//! Windows Job Objects: every process a shell starts, however indirectly, joins the shell's job,
//! so terminating the job kills them all. `taskkill /T` can't do this for Git Bash: the MSYS
//! runtime emulates fork/exec in a way that breaks the parent-child chain it follows.

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::Threading::{
    OpenProcess, OpenThread, PROCESS_SET_QUOTA, PROCESS_TERMINATE, ResumeThread,
    THREAD_SUSPEND_RESUME,
};

pub struct Job(HANDLE);

// The handle is only used through thread-safe Win32 calls.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    /// A job that also kills its processes when the last handle to it closes (our process exits).
    pub fn new() -> windows::core::Result<Self> {
        unsafe {
            let handle = CreateJobObjectW(None, None)?;
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let job = Self(handle);
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )?;
            Ok(job)
        }
    }

    pub fn assign(&self, pid: u32) -> windows::core::Result<()> {
        unsafe {
            let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, false, pid)?;
            let result = AssignProcessToJobObject(self.0, process);
            let _ = CloseHandle(process);
            result
        }
    }

    /// Puts a process we hold a handle to into the job (the sandbox's spawn assigns it while it
    /// is still suspended, so nothing it starts runs outside the job).
    pub fn assign_handle(&self, process: HANDLE) -> windows::core::Result<()> {
        // SAFETY: both handles are open: the job is ours until `Drop`, `process` the caller's.
        unsafe { AssignProcessToJobObject(self.0, process) }
    }

    pub fn terminate(&self) {
        unsafe {
            let _ = TerminateJobObject(self.0, 1);
        }
    }

    /// The processes alive in the job (tests).
    #[cfg(test)]
    pub fn active(&self) -> u32 {
        use windows::Win32::System::JobObjects::{
            JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JobObjectBasicAccountingInformation,
            QueryInformationJobObject,
        };
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: the handle is ours until `Drop`, and `info` is the size said.
        unsafe {
            QueryInformationJobObject(
                Some(self.0),
                JobObjectBasicAccountingInformation,
                &mut info as *mut _ as *mut _,
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                None,
            )
            .expect("query the job");
        }
        info.ActiveProcesses
    }
}

/// Lets a process that was started suspended run. `std` closes the handle of the first thread it
/// is given, so the thread is found by its process again.
pub fn resume(pid: u32) -> std::io::Result<()> {
    let mut resumed = false;
    // SAFETY: the snapshot and each thread's handle are open until they are closed here, once;
    // `entry` says its own size, as the calls want it.
    unsafe {
        let threads = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)?;
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut more = Thread32First(threads, &mut entry);
        while more.is_ok() {
            if entry.th32OwnerProcessID == pid
                && let Ok(thread) = OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID)
            {
                resumed |= ResumeThread(thread) != u32::MAX;
                let _ = CloseHandle(thread);
            }
            more = Thread32Next(threads, &mut entry);
        }
        let _ = CloseHandle(threads);
    }
    if resumed {
        Ok(())
    } else {
        Err(std::io::Error::other("its first thread was not found"))
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            let _ = TerminateJobObject(self.0, 1);
            let _ = CloseHandle(self.0);
        }
    }
}
