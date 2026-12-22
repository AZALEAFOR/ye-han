//! Starting sign-in processes. The one that shows a channel's web pages must not have
//! the courier's administrator rights, so it gets a token without them.

use std::fs::File;
use std::io::Write;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::Stdio;
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    GetLastError, SetHandleInformation, GENERIC_ALL, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::*;
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::*;

/// Mandatory label of ordinary programs (`S-1-16-8192`).
const MEDIUM: u32 = 0x2000;
const LABEL_AUTHORITY: SID_IDENTIFIER_AUTHORITY = SID_IDENTIFIER_AUTHORITY {
    Value: [0, 0, 0, 0, 0, 16],
};

/// Another copy of 夜函 with its standard input; dropping it closes the input, which
/// tells the process to end.
pub struct Helper {
    process: OwnedHandle,
    input: File,
    pub id: u32,
}

type Started = (Helper, File);

fn os_error() -> i32 {
    // SAFETY: plain call.
    unsafe { GetLastError() as i32 }
}

fn check(ok: i32) -> Result<(), i32> {
    if ok != 0 {
        Ok(())
    } else {
        Err(os_error())
    }
}

impl Helper {
    /// Returns the process and its standard output. `lowered`: without administrator
    /// rights, if this process has any.
    pub fn start(args: [&str; 2], lowered: bool) -> Result<Started, i32> {
        if lowered {
            if let Ok(started) = start_lowered(args) {
                return Ok(started);
            }
            // Better with too many rights than not at all.
        }
        start_plain(args)
    }

    pub fn send(&mut self, line: &[u8]) -> bool {
        let sent = self.input.write_all(line);
        sent.and_then(|()| self.input.flush()).is_ok()
    }

    /// Ask the process to end and make sure it does. Blocking.
    pub fn finish(self, patience: Duration) {
        drop(self.input);
        let process = self.process.as_raw_handle() as HANDLE;
        // SAFETY: a process handle of our own with full access.
        unsafe {
            if WaitForSingleObject(process, patience.as_millis() as u32) != WAIT_OBJECT_0 {
                TerminateProcess(process, 1);
            }
        }
    }
}

fn start_plain(args: [&str; 2]) -> Result<Started, i32> {
    let code = |e: std::io::Error| e.raw_os_error().unwrap_or(-1);
    let mut child = std::process::Command::new(std::env::current_exe().map_err(code)?)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(code)?;
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        return Err(-1);
    };
    let id = child.id();
    let helper = Helper {
        process: child.into(),
        input: OwnedHandle::from(input).into(),
        id,
    };
    Ok((helper, OwnedHandle::from(output).into()))
}

/// A pipe as (our end, the child's end).
fn pipe(child_reads: bool) -> Result<(OwnedHandle, OwnedHandle), i32> {
    let (mut read, mut write) = (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: out parameters; both handles are owned from here on.
    unsafe {
        check(CreatePipe(&mut read, &mut write, std::ptr::null(), 0))?;
        let (read, write) = (
            OwnedHandle::from_raw_handle(read),
            OwnedHandle::from_raw_handle(write),
        );
        let (ours, theirs) = if child_reads {
            (write, read)
        } else {
            (read, write)
        };
        let inherit = HANDLE_FLAG_INHERIT;
        check(SetHandleInformation(
            theirs.as_raw_handle() as HANDLE,
            inherit,
            inherit,
        ))?;
        Ok((ours, theirs))
    }
}

/// Quoted so that the C runtime's rules give back exactly `arg`.
fn quoted(arg: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', slashes));
    out.push('"');
    out
}

fn start_lowered(args: [&str; 2]) -> Result<Started, i32> {
    use std::os::windows::ffi::OsStrExt;
    let token = lowered_token()?;
    let (input, their_input) = pipe(true)?;
    let (output, their_output) = pipe(false)?;
    let exe = std::env::current_exe().map_err(|_| -1)?;
    let path: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    let line = format!(
        "{} {} {}",
        quoted(&exe.to_string_lossy()),
        quoted(args[0]),
        quoted(args[1])
    );
    let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
    // SAFETY: all buffers outlive the call; the returned handles are owned at once.
    unsafe {
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: their_input.as_raw_handle() as HANDLE,
            hStdOutput: their_output.as_raw_handle() as HANDLE,
            ..std::mem::zeroed()
        };
        let mut info: PROCESS_INFORMATION = std::mem::zeroed();
        check(CreateProcessAsUserW(
            token.as_raw_handle() as HANDLE,
            path.as_ptr(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            CREATE_NO_WINDOW,
            std::ptr::null(),
            std::ptr::null(),
            &startup,
            &mut info,
        ))?;
        drop(OwnedHandle::from_raw_handle(info.hThread));
        let helper = Helper {
            process: OwnedHandle::from_raw_handle(info.hProcess),
            input: input.into(),
            id: info.dwProcessId,
        };
        Ok((helper, output.into()))
    }
}

/// This process's token as an ordinary program of the same user would have it. Windows
/// lets anyone start programs with such a reduced copy of their own token.
fn lowered_token() -> Result<OwnedHandle, i32> {
    // SAFETY: every pointer refers to a local that outlives its call.
    unsafe {
        let mut own = std::ptr::null_mut();
        let access = TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT;
        check(OpenProcessToken(GetCurrentProcess(), access, &mut own))?;
        let own = OwnedHandle::from_raw_handle(own);
        let mut low = std::ptr::null_mut();
        check(CreateRestrictedToken(
            own.as_raw_handle() as HANDLE,
            LUA_TOKEN,
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            &mut low,
        ))?;
        let low = OwnedHandle::from_raw_handle(low);
        let token = low.as_raw_handle() as HANDLE;
        let set = |class, value: *const std::ffi::c_void, size: usize| {
            check(SetTokenInformation(token, class, value, size as u32))
        };

        let mut sid = [0u32; 17]; // SECURITY_MAX_SID_SIZE
        let sid: PSID = sid.as_mut_ptr().cast();
        check(InitializeSid(sid, &LABEL_AUTHORITY, 1))?;
        *GetSidSubAuthority(sid, 0) = MEDIUM;
        let label = TOKEN_MANDATORY_LABEL {
            Label: SID_AND_ATTRIBUTES {
                Sid: sid,
                Attributes: 0x20, // SE_GROUP_INTEGRITY
            },
        };
        let size = size_of_val(&label) + GetLengthSid(sid) as usize;
        set(TokenIntegrityLevel, (&raw const label).cast(), size)?;

        // Things the process creates belong to the user, not to the administrators whose
        // rights it has just lost.
        let mut user = [0u64; 32];
        let mut length = 0;
        check(GetTokenInformation(
            token,
            TokenUser,
            user.as_mut_ptr().cast(),
            size_of_val(&user) as u32,
            &mut length,
        ))?;
        let user = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let owner = TOKEN_OWNER { Owner: user };
        set(TokenOwner, (&raw const owner).cast(), size_of_val(&owner))?;

        let mut system = [0u32; 17];
        let system: PSID = system.as_mut_ptr().cast();
        let mut length = 68;
        check(CreateWellKnownSid(
            WinLocalSystemSid,
            std::ptr::null_mut(),
            system,
            &mut length,
        ))?;
        let mut acl = [0u32; 64];
        let size = size_of_val(&acl) as u32;
        let acl: *mut ACL = acl.as_mut_ptr().cast();
        check(InitializeAcl(acl, size, ACL_REVISION))?;
        check(AddAccessAllowedAce(acl, ACL_REVISION, GENERIC_ALL, user))?;
        check(AddAccessAllowedAce(acl, ACL_REVISION, GENERIC_ALL, system))?;
        let dacl = TOKEN_DEFAULT_DACL { DefaultDacl: acl };
        let size = size_of_val(&dacl) + size as usize;
        set(TokenDefaultDacl, (&raw const dacl).cast(), size)?;
        Ok(low)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_survive_quoting() {
        assert_eq!(quoted(r#"{"a":"b"}"#), r#""{\"a\":\"b\"}""#);
        assert_eq!(quoted(r"C:\x y\"), r#""C:\x y\\""#);
        assert_eq!(quoted(r#"a\"b"#), r#""a\\\"b""#);
    }

    #[test]
    fn the_reduced_token_has_no_administrator_rights() {
        let token = lowered_token().unwrap();
        // SAFETY: local out parameters of the right size.
        unsafe {
            let token = token.as_raw_handle() as HANDLE;
            let mut length = 0;
            let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 9 };
            check(GetTokenInformation(
                token,
                TokenElevation,
                (&raw mut elevation).cast(),
                4,
                &mut length,
            ))
            .unwrap();
            assert_eq!(elevation.TokenIsElevated, 0);
            let mut label = [0u64; 16];
            check(GetTokenInformation(
                token,
                TokenIntegrityLevel,
                label.as_mut_ptr().cast(),
                128,
                &mut length,
            ))
            .unwrap();
            let sid = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
            assert_eq!(*GetSidSubAuthority(sid, 0), MEDIUM);
        }
    }
}
