//! IORegistry entries, released when dropped.

use std::ffi::{CStr, c_char};

use objc2_core_foundation::{CFDictionary, CFMutableDictionary, CFRetained, CFString, CFType};
use objc2_io_kit::{
    IOBSDNameMatching, IOObjectConformsTo, IOObjectRelease, IORegistryEntryCreateCFProperty,
    IORegistryEntryGetParentEntry, IORegistryEntryGetRegistryEntryID, IOServiceGetMatchingService,
    IOServiceMatching, IOServiceNameMatching, io_object_t, kIOMainPortDefault,
};

/// IOKit's `io_name_t`: a fixed, NUL-padded C string.
type IoName = [c_char; 128];

const SERVICE_PLANE: &CStr = c"IOService";

/// An IORegistry entry this process holds a reference to.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry(io_object_t);

impl Drop for Entry {
    fn drop(&mut self) {
        IOObjectRelease(self.0);
    }
}

fn io_name(name: &CStr) -> IoName {
    let mut out: IoName = [0; 128];
    for (slot, &byte) in out.iter_mut().zip(name.to_bytes()).take(127) {
        *slot = byte as c_char;
    }
    out
}

impl Entry {
    fn first_matching(matching: Option<CFRetained<CFMutableDictionary>>) -> Option<Entry> {
        // SAFETY: a mutable dictionary is a dictionary.
        let matching = matching
            .map(|matching| unsafe { CFRetained::cast_unchecked::<CFDictionary>(matching) });
        // SAFETY: the matching dictionary is consumed, as the call requires.
        let service = unsafe { IOServiceGetMatchingService(kIOMainPortDefault, matching) };
        (service != 0).then_some(Entry(service))
    }

    /// The first service of `class`, or a subclass of it.
    pub fn of_class(class: &CStr) -> Option<Entry> {
        // SAFETY: `class` is NUL-terminated.
        Self::first_matching(unsafe { IOServiceMatching(class.as_ptr()) })
    }

    /// The first service called `name`.
    pub fn named(name: &CStr) -> Option<Entry> {
        // SAFETY: `name` is NUL-terminated.
        Self::first_matching(unsafe { IOServiceNameMatching(name.as_ptr()) })
    }

    /// The media for a BSD device such as `disk3s5`.
    pub fn of_bsd_name(name: &CStr) -> Option<Entry> {
        // SAFETY: `name` is NUL-terminated.
        Self::first_matching(unsafe { IOBSDNameMatching(kIOMainPortDefault, 0, name.as_ptr()) })
    }

    pub fn property(&self, key: &str) -> Option<CFRetained<CFType>> {
        let key = CFString::from_str(key);
        // SAFETY: the entry is held, and a Create call returns +1 or null.
        unsafe { IORegistryEntryCreateCFProperty(self.0, Some(&key), None, 0) }
    }

    /// The entry above this one in the service plane.
    pub fn parent(&self) -> Option<Entry> {
        let (mut parent, mut plane) = (0, io_name(SERVICE_PLANE));
        // SAFETY: `plane` is a valid `io_name_t`, and `parent` receives a +1 handle on success.
        let result = unsafe { IORegistryEntryGetParentEntry(self.0, &mut plane, &mut parent) };
        (result == 0 && parent != 0).then_some(Entry(parent))
    }

    pub fn conforms_to(&self, class: &CStr) -> bool {
        let mut class = io_name(class);
        // SAFETY: the entry is held and `class` is a valid `io_name_t`.
        unsafe { IOObjectConformsTo(self.0, &mut class) }
    }

    /// The registry's lasting id for this entry; handles to one entry differ, ids do not.
    pub fn id(&self) -> Option<u64> {
        let mut id = 0;
        // SAFETY: `id` receives one u64.
        let result = unsafe { IORegistryEntryGetRegistryEntryID(self.0, &mut id) };
        (result == 0).then_some(id)
    }

    pub fn raw(&self) -> io_object_t {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_becomes_a_nul_padded_io_name() {
        let name = io_name(c"IOService");
        assert_eq!(&name[..10], &b"IOService\0".map(|byte| byte as c_char));
        assert!(name[10..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn the_root_service_has_an_id_and_no_parent() {
        let root = Entry::of_class(c"IOPlatformExpertDevice").expect("platform device");
        assert!(root.id().is_some());
        assert!(root.conforms_to(c"IOService"));
        assert!(
            root.parent()
                .is_some_and(|parent| parent.parent().is_none())
        );
    }
}
