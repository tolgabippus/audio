//! Spike: which apps are using a microphone right now, from Core Audio's
//! process objects (macOS 14+). Prints a line whenever the set changes, for
//! as long as it runs (default 3 minutes). No permission is needed.
//!
//! The plain FFI here is what Handy's meeting detection would use, without
//! any crate beyond the standard library.

use std::collections::BTreeMap;
use std::ffi::{c_char, c_void, CStr};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

type AudioObjectId = u32;
type OsStatus = i32;
type CfStringRef = *const c_void;

#[repr(C)]
struct PropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

const fn code(c: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*c)
}

const SYSTEM_OBJECT: AudioObjectId = 1;
const SCOPE_GLOBAL: u32 = code(b"glob");
const ELEMENT_MAIN: u32 = 0;
const PROCESS_OBJECT_LIST: u32 = code(b"prs#");
const PROCESS_PID: u32 = code(b"ppid");
const PROCESS_BUNDLE_ID: u32 = code(b"pbid");
const PROCESS_IS_RUNNING_INPUT: u32 = code(b"piri");
const PROCESS_IS_RUNNING_OUTPUT: u32 = code(b"piro");
const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const NAME_BUFFER: usize = 512;

const POLL: Duration = Duration::from_secs(1);
const DEFAULT_RUN: Duration = Duration::from_secs(180);

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyDataSize(
        object: AudioObjectId,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
    ) -> OsStatus;
    fn AudioObjectGetPropertyData(
        object: AudioObjectId,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> OsStatus;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringGetCString(
        string: CfStringRef,
        buffer: *mut c_char,
        size: isize,
        encoding: u32,
    ) -> u8;
    fn CFRelease(object: *const c_void);
}

fn address(selector: u32) -> PropertyAddress {
    PropertyAddress {
        selector,
        scope: SCOPE_GLOBAL,
        element: ELEMENT_MAIN,
    }
}

fn process_objects() -> Result<Vec<AudioObjectId>, OsStatus> {
    let addr = address(PROCESS_OBJECT_LIST);
    let mut size = 0u32;
    let status = unsafe {
        AudioObjectGetPropertyDataSize(SYSTEM_OBJECT, &addr, 0, std::ptr::null(), &mut size)
    };
    if status != 0 {
        return Err(status);
    }
    let mut ids = vec![0 as AudioObjectId; size as usize / std::mem::size_of::<AudioObjectId>()];
    let status = unsafe {
        AudioObjectGetPropertyData(
            SYSTEM_OBJECT,
            &addr,
            0,
            std::ptr::null(),
            &mut size,
            ids.as_mut_ptr().cast(),
        )
    };
    if status != 0 {
        return Err(status);
    }
    ids.truncate(size as usize / std::mem::size_of::<AudioObjectId>());
    Ok(ids)
}

fn read_u32(object: AudioObjectId, selector: u32) -> Option<u32> {
    let addr = address(selector);
    let mut value = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            &addr,
            0,
            std::ptr::null(),
            &mut size,
            (&mut value as *mut u32).cast(),
        )
    };
    (status == 0).then_some(value)
}

fn read_string(object: AudioObjectId, selector: u32) -> Option<String> {
    let addr = address(selector);
    let mut string: CfStringRef = std::ptr::null();
    let mut size = std::mem::size_of::<CfStringRef>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            &addr,
            0,
            std::ptr::null(),
            &mut size,
            (&mut string as *mut CfStringRef).cast(),
        )
    };
    if status != 0 || string.is_null() {
        return None;
    }
    let mut buffer = [0 as c_char; NAME_BUFFER];
    let ok = unsafe {
        CFStringGetCString(
            string,
            buffer.as_mut_ptr(),
            NAME_BUFFER as isize,
            CF_STRING_ENCODING_UTF8,
        )
    };
    unsafe { CFRelease(string) };
    if ok == 0 {
        return None;
    }
    let text = unsafe { CStr::from_ptr(buffer.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    (!text.is_empty()).then_some(text)
}

/// The executable's name, for processes without a bundle id.
fn process_name(pid: u32) -> String {
    Command::new("/bin/ps")
        .args(["-p", &pid.to_string(), "-o", "comm="])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "?".into())
}

#[derive(Clone, PartialEq, Eq)]
struct User {
    bundle: String,
    output_too: bool,
}

/// pid → who is using a microphone now.
fn microphone_users() -> Result<BTreeMap<u32, User>, OsStatus> {
    let mut users = BTreeMap::new();
    for object in process_objects()? {
        if read_u32(object, PROCESS_IS_RUNNING_INPUT) != Some(1) {
            continue;
        }
        let Some(pid) = read_u32(object, PROCESS_PID) else {
            continue;
        };
        let bundle = read_string(object, PROCESS_BUNDLE_ID).unwrap_or_else(|| process_name(pid));
        let output_too = read_u32(object, PROCESS_IS_RUNNING_OUTPUT) == Some(1);
        users.insert(pid, User { bundle, output_too });
    }
    Ok(users)
}

fn main() {
    let run = std::env::args()
        .nth(1)
        .and_then(|s| s.parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_RUN);
    println!(
        "Watching microphone use for {} s. Start and end a call to see it.",
        run.as_secs()
    );
    let started = Instant::now();
    let mut last: Option<BTreeMap<u32, User>> = None;
    while started.elapsed() < run {
        match microphone_users() {
            Ok(users) => {
                if last.as_ref() != Some(&users) {
                    let at = started.elapsed().as_secs();
                    if users.is_empty() {
                        println!("[{at:>4} s] no app is using a microphone");
                    } else {
                        for (pid, user) in &users {
                            println!(
                                "[{at:>4} s] microphone in use: {} (pid {pid}){}",
                                user.bundle,
                                if user.output_too { ", also playing audio" } else { "" }
                            );
                        }
                    }
                    last = Some(users);
                }
            }
            Err(status) => {
                println!("Core Audio refused the process list (status {status})");
                return;
            }
        }
        thread::sleep(POLL);
    }
    println!("Done.");
}
