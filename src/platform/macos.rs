use anyhow::{Context, Result, ensure};
use objc2_app_kit::NSWorkspace;
use std::{ffi::c_void, process::Command, ptr, thread, time::Duration};

const NO_SELECTION: &str = "No readable selection. Select text and try again, or copy it and choose Read clipboard from the Vox menu bar icon.";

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
    fn AXUIElementCreateApplication(pid: i32) -> Ref;
    fn AXUIElementGetTypeID() -> usize;
    fn AXUIElementCopyAttributeValue(element: Ref, key: Ref, value: *mut Ref) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: Ref);
    fn CFEqual(first: Ref, second: Ref) -> u8;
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
    fn still_focused(&self, name: &str, original: &Self) -> bool {
        self.attribute(name)
            .is_ok_and(|now| unsafe { CFEqual(now.0, original.0) != 0 })
    }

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

fn focused_element(system: &Owned) -> Option<Owned> {
    if let Ok(element) = system.attribute("AXFocusedUIElement") {
        return Some(element);
    }

    // Comet and Chrome can report kAXErrorNoValue until an accessibility
    // client queries the application role. The page tree arrives asynchronously.
    // AXFocusedApplication can itself be missing while the browser starts AX.
    let workspace = NSWorkspace::sharedWorkspace();
    let front = workspace.frontmostApplication()?;
    let pid = front.processIdentifier();
    if pid <= 0 || pid as u32 == std::process::id() {
        return None;
    }
    let app = unsafe { AXUIElementCreateApplication(pid) };
    if app.is_null() {
        return None;
    }
    let app = Owned(app);
    let window = app.attribute("AXFocusedWindow").ok();
    let _ = app.attribute("AXRole");
    for delay in [0, 35, 65, 120, 240, 400] {
        thread::sleep(Duration::from_millis(delay));
        if workspace.frontmostApplication()? != front
            || window
                .as_ref()
                .is_some_and(|w| !app.still_focused("AXFocusedWindow", w))
        {
            return None;
        }
        if let Ok(element) = app.attribute("AXFocusedUIElement") {
            return Some(element);
        }
    }
    None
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
        let focused = focused_element(&Owned(system)).context(NO_SELECTION)?;
        let text = focused
            .attribute("AXSelectedText")
            .ok()
            .context(NO_SELECTION)?;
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
        let selected = String::from_utf16_lossy(&chars);
        ensure!(!selected.trim().is_empty(), NO_SELECTION);
        Ok(selected)
    }
}

pub(super) fn clipboard() -> Result<String> {
    let output = Command::new("/usr/bin/pbpaste")
        .env("LC_ALL", "en_US.UTF-8")
        .output()
        .context("Cannot launch pbpaste")?;
    super::decode(output, "pbpaste")
}
