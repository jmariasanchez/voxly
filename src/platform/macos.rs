use anyhow::{Context, Result, ensure};
use std::{ffi::c_void, process::Command, ptr};

type Ref = *const c_void;

#[repr(C)]
struct Range {
    location: isize,
    length: isize,
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXUIElementCreateSystemWide() -> Ref;
    fn AXUIElementGetTypeID() -> usize;
    fn AXUIElementCopyAttributeValue(element: Ref, key: Ref, value: *mut Ref) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: Ref);
    fn CFGetTypeID(value: Ref) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFStringCreateWithCharacters(allocator: Ref, chars: *const u16, count: isize) -> Ref;
    fn CFStringGetLength(string: Ref) -> isize;
    fn CFStringGetCharacters(string: Ref, range: Range, buffer: *mut u16);
}

// Only non-null Create/Copy results are owned. Attribute types are app-defined.
struct Owned(Ref);

impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}

impl Owned {
    fn attribute(&self, name: &str) -> Result<Self> {
        let chars: Vec<_> = name.encode_utf16().collect();
        unsafe {
            ensure!(
                CFGetTypeID(self.0) == AXUIElementGetTypeID(),
                "Invalid AX element"
            );
            let key =
                CFStringCreateWithCharacters(ptr::null(), chars.as_ptr(), chars.len() as isize);
            ensure!(!key.is_null(), "Cannot create AX key");
            let key = Owned(key);
            let mut value = ptr::null();
            let status = AXUIElementCopyAttributeValue(self.0, key.0, &mut value);
            ensure!(
                status == 0 && !value.is_null(),
                "Cannot read {name} (AX error {status})"
            );
            Ok(Owned(value))
        }
    }
}

pub(super) fn selection() -> Result<String> {
    unsafe {
        ensure!(
            AXIsProcessTrusted() != 0,
            "Grant Accessibility access to Vox or its launching terminal in System Settings > Privacy & Security > Accessibility"
        );
        let system = AXUIElementCreateSystemWide();
        ensure!(
            !system.is_null(),
            "Cannot access system accessibility element"
        );
        let focused = Owned(system).attribute("AXFocusedUIElement")?;
        let text = focused
            .attribute("AXSelectedText")
            .context("No accessible selection. Copy the text and use `vox clipboard` instead")?;
        ensure!(
            CFGetTypeID(text.0) == CFStringGetTypeID(),
            "Selection is not text"
        );
        let length = CFStringGetLength(text.0);
        ensure!(
            (0..=crate::audio::MAX_BYTES as isize).contains(&length),
            "Selection too large. Read a shorter section"
        );
        let mut chars = vec![0; length as usize];
        if length > 0 {
            CFStringGetCharacters(
                text.0,
                Range {
                    location: 0,
                    length,
                },
                chars.as_mut_ptr(),
            );
        }
        Ok(String::from_utf16_lossy(&chars))
    }
}

pub(super) fn clipboard() -> Result<String> {
    let output = Command::new("/usr/bin/pbpaste")
        .env("LC_ALL", "en_US.UTF-8")
        .output()
        .context("Cannot launch pbpaste")?;
    super::decode(output, "pbpaste")
}
