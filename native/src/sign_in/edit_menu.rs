// the edit menu a mac needs before copy and paste work inside a web page, so a password can be pasted

use objc2::{sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem};
use objc2_foundation::NSString;

pub(super) fn add() {
    let Some(main) = MainThreadMarker::new() else { return };
    let edit = NSMenu::initWithTitle(NSMenu::alloc(main), &NSString::from_str("Edit"));
    let items = [("Undo", sel!(undo:), "z"), ("Redo", sel!(redo:), "Z"), ("Cut", sel!(cut:), "x"), ("Copy", sel!(copy:), "c"), ("Paste", sel!(paste:), "v"), ("Select All", sel!(selectAll:), "a"), ("Close", sel!(performClose:), "w")];
    for (name, action, key) in items {
        let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(main), &NSString::from_str(name), Some(action), &NSString::from_str(key)) };
        item.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
        edit.addItem(&item);
    }
    let bar = NSMenu::new(main);
    // the first menu of a mac app is always the one with its name
    bar.addItem(&NSMenuItem::new(main));
    let place = NSMenuItem::new(main);
    place.setSubmenu(Some(&edit));
    bar.addItem(&place);
    NSApplication::sharedApplication(main).setMainMenu(Some(&bar));
}
