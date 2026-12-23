// KDE's session shortcut service works across Wayland windows without input-device access.
use gtk::{gio, glib, prelude::*};
const SERVICE: &str = "org.kde.kglobalaccel";
const COMPONENT: &str = "whaleconcert";
const ACTIONS: [(&str, &str, i32); 2] = [
    ("levelDown", "Lower mic level", 0x04000000 | 45),
    ("levelUp", "Raise mic level", 0x04000000 | 61),
];

fn call(
    bus: &gio::DBusConnection,
    method: &str,
    args: glib::Variant,
) -> Result<glib::Variant, glib::Error> {
    bus.call_sync(
        Some(SERVICE),
        "/kglobalaccel",
        "org.kde.KGlobalAccel",
        method,
        Some(&args),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        1500,
        gio::Cancellable::NONE,
    )
}
pub fn register(
    app: &gtk::Application,
    level: &gtk::Adjustment,
    shortcut: std::rc::Rc<std::cell::Cell<bool>>,
) -> Result<(), glib::Error> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
    let slider = level.downgrade();
    let subscription = bus.subscribe_to_signal(
        Some(SERVICE),
        Some("org.kde.kglobalaccel.Component"),
        Some("globalShortcutPressed"),
        None,
        Some(COMPONENT),
        gio::DBusSignalFlags::NONE,
        move |signal| {
            let Some(level) = slider.upgrade() else {
                return;
            };
            let delta = match signal.parameters.child_get::<String>(1).as_str() {
                "levelUp" => 5.0,
                "levelDown" => -5.0,
                _ => return,
            };
            shortcut.set(true);
            level.set_value((level.value() + delta).clamp(0., 100.));
            shortcut.set(false);
        },
    );
    let shutdown_bus = bus.clone();
    app.connect_shutdown(move |_| {
        let _keep_alive = &subscription;
        for (name, title, _) in ACTIONS {
            let action = vec![COMPONENT, name, "Whale Concert", title];
            let _ = call(&shutdown_bus, "setInactive", (action,).to_variant());
        }
    });
    for (name, title, key) in ACTIONS {
        let action = vec![COMPONENT, name, "Whale Concert", title];
        call(&bus, "doRegister", (&action,).to_variant())?;
        // SetPresent loads any user customizations from KDE. IsDefault supplies Reset.
        for flags in [2u32, 8] {
            let result = call(
                &bus,
                "setShortcutKeys",
                (&action, vec![(vec![key],)], flags).to_variant(),
            )?;
            if flags == 2 && result.child_value(0).n_children() == 0 {
                eprintln!("Whale Concert: {name} unbound. Check KDE shortcut settings.");
            }
        }
    }
    Ok(())
}
