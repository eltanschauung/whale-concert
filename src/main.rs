mod audio;
mod broadcast;
mod cover;
mod fade;
use fade::Fade;
use std::time::Instant;
mod history;
mod links;
mod palette;
mod rtv;
mod shortcuts;
mod tracks;
use audio::Route;
use gtk::{
    Application, ApplicationWindow, Label,
    Orientation::{Horizontal, Vertical},
    glib,
    prelude::*,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::{sync::mpsc, thread, time::Duration};

enum Request {
    Quit,
    Start(bool, Arc<AtomicBool>),
    Stop,
    FadeTo(i32),
    FinishFade,
    Settings(bool, i32, bool, i32),
}
enum Status {
    Progress(i32, f64),
    Off,
    Live(&'static str, &'static str),
    Error(String),
}

fn worker(rx: mpsc::Receiver<Request>, tx: mpsc::Sender<Status>) {
    let mut voice = 85;
    let mut last_live = None;
    let mut active: Option<Route> = None;
    let (mut monitor, mut volume, mut mic) = (false, 85.0, false);
    let mut fade: Option<Fade> = None;
    let mut target = 85;
    let mut next_scan = Instant::now();
    loop {
        let req = if active.is_some() || fade.is_some() {
            rx.recv_timeout(if fade.is_some() {
                Duration::from_millis(40)
            } else {
                Duration::from_millis(400)
            })
        } else {
            rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
        };
        match req {
            Ok(Request::Quit) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Request::Stop) => {
                fade = None;
                volume = target.into();
                last_live = None;
                let result = active.take().map(Route::stop).transpose();
                let _ = tx.send(match result {
                    Err(e) => Status::Error(e),
                    Ok(_) => Status::Off,
                });
                continue;
            }
            Ok(Request::Start(remote, cancelled)) if active.is_none() => {
                match Route::start(remote, cancelled) {
                    Ok(route) => active = Some(route),
                    Err(e) => {
                        let _ = tx.send(Status::Error(e));
                        continue;
                    }
                }
            }
            Ok(Request::FinishFade) => {
                fade = None;
                volume = target.into();
            }
            Ok(Request::FadeTo(v)) => {
                target = v;
                fade = Some(Fade::step(fade, volume, target, Instant::now()));
            }
            Ok(Request::Settings(m, v, enabled, input)) => {
                voice = input;
                monitor = m;
                mic = enabled;
                if target != v {
                    fade = None;
                    target = v;
                    volume = v.into();
                }
                // Avoid running a full graph scan for every pixel of slider travel.
                if let Some(route) = active.as_mut()
                    && let Err(e) = route.settings(m, volume, enabled, input)
                {
                    fade = None;
                    volume = target.into();
                    last_live = None;
                    if let Some(r) = active.take() {
                        let _ = r.stop();
                    }
                    let _ = tx.send(Status::Error(e));
                }
                continue;
            }
            _ => {}
        }
        let now = Instant::now();
        let adjusting = fade.is_some();
        if let Some(f) = fade {
            volume = f.value(now);
            if f.done(now) {
                fade = None;
            }
        }
        if adjusting {
            let _ = tx.send(Status::Progress(target, volume));
        }
        if let Some(route) = active.as_mut() {
            let update = if adjusting && now < next_scan {
                match route.music_level(volume) {
                    Ok(()) => continue,
                    Err(e) => Err(e),
                }
            } else {
                next_scan = now + Duration::from_millis(400);
                route
                    .settings(monitor, volume, mic, voice)
                    .and_then(|_| route.update())
            };
            match update {
                Ok((a, b)) => {
                    if last_live != Some((a, b)) {
                        last_live = Some((a, b));
                        let _ = tx.send(Status::Live(a, b));
                    }
                }
                Err(e) => {
                    fade = None;
                    volume = target.into();
                    last_live = None;
                    if let Some(r) = active.take() {
                        let _ = r.stop();
                    }
                    let _ = tx.send(Status::Error(e));
                }
            }
        }
    }
    if let Some(r) = active {
        let _ = r.stop();
    }
}
fn label(text: &str, style: &str) -> Label {
    let l = Label::new(Some(text));
    l.add_css_class(style);
    l.set_xalign(0.);
    l
}
fn ui(
    app: &Application,
    tx: mpsc::Sender<Request>,
    rx: mpsc::Receiver<Status>,
    log: mpsc::Sender<Option<history::Event>>,
) {
    let window = ApplicationWindow::builder()
        .application(app)
        .title("Whale Concert")
        .default_width(436)
        .resizable(false)
        .build();
    let css = gtk::CssProvider::new();
    css.load_from_data(include_str!("style.css"));
    gtk::style_context_add_provider_for_display(
        &gtk::prelude::WidgetExt::display(&window),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let root = gtk::Box::new(Vertical, 18);
    root.add_css_class("body");
    let top = gtk::Box::new(Horizontal, 12);
    let texture = gtk::gdk::Texture::from_bytes(&glib::Bytes::from_static(include_bytes!(
        "../assets/whale-concert.svg"
    )))
    .unwrap();
    let img = gtk::Image::from_paintable(Some(&texture));
    img.set_pixel_size(54);
    top.append(&img);
    let title = gtk::Box::new(Vertical, 2);
    title.set_valign(gtk::Align::Center);
    title.set_hexpand(true);
    title.append(&label("Whale Concert", "title"));
    title.append(&label("VLC  →  TF2 voice", "muted"));
    top.append(&title);
    let badge = label("OFF", "badge");
    badge.set_valign(gtk::Align::Center);
    top.append(&badge);
    root.append(&top);
    let panel = gtk::Box::new(Vertical, 14);
    panel.add_css_class("panel");
    let row = |name: &str| {
        let b = gtk::Box::new(Horizontal, 12);
        let left = label(name, "key");
        left.set_hexpand(true);
        b.append(&left);
        let state = label("Idle", "muted");
        b.append(&state);
        panel.append(&b);
        (left, state)
    };
    let (_, vlc) = row("VLC player");
    panel.append(&gtk::Separator::new(Horizontal));
    let (target_label, tf) = row("Game mic");
    root.append(&panel);
    let mix = gtk::Box::new(Vertical, 6);
    let level = gtk::Scale::with_range(Horizontal, 0., 100., 1.);
    let config = glib::user_config_dir().join("whale-concert");
    let read = |key: &str| {
        std::fs::read_to_string(config.join(key))
            .ok()
            .and_then(|s| s.trim().parse::<i32>().ok())
            .filter(|v| (0..=100).contains(v))
            .unwrap_or(85)
    };
    let saved = read("level");
    let voice_saved = read("microphone");
    // Keep the requested value separate from the displayed audio position.
    let target = gtk::Adjustment::new(saved.into(), 0., 100., 1., 10., 0.);
    level.set_value(saved as f64);
    level.set_round_digits(-1);
    let _ = tx.send(Request::Settings(false, saved, false, voice_saved));
    level.set_hexpand(true);
    let val = label(&format!("{saved}%"), "level");
    let head = gtk::Box::new(Horizontal, 8);
    let gain = label("Mic Level", "key");
    gain.set_hexpand(true);
    head.append(&gain);
    head.append(&val);
    mix.append(&head);
    mix.append(&level);
    let voice = gtk::Scale::with_range(Horizontal, 0., 100., 1.);
    voice.set_value(voice_saved as f64);
    let voice_head = gtk::Box::new(Horizontal, 8);
    let title = label("Mic Level (Microphone)", "key");
    title.set_hexpand(true);
    let voice_val = label(&format!("{voice_saved}%"), "level");
    voice_head.append(&title);
    voice_head.append(&voice_val);
    mix.append(&voice_head);
    mix.append(&voice);
    voice_head.set_visible(false);
    voice.set_visible(false);
    let monitor = gtk::Switch::new();
    monitor.set_valign(gtk::Align::Center);
    let line = gtk::Box::new(Horizontal, 8);
    let hear = label("Hear VLC on this PC", "key");
    hear.set_hexpand(true);
    line.append(&hear);
    line.append(&monitor);
    mix.append(&line);
    let mic = gtk::Switch::new();
    mic.set_valign(gtk::Align::Center);
    mic.set_tooltip_text(Some("Mix the system default input with VLC for TF2."));
    let input_row = gtk::Box::new(Horizontal, 8);
    let name = label("Enable Mic", "key");
    name.set_hexpand(true);
    input_row.append(&name);
    input_row.append(&mic);
    mix.append(&input_row);
    let remote = gtk::CheckButton::with_label("Broadcast VLC via Kogasa SourceTV");
    remote.set_margin_top(6);
    mix.append(&remote);
    root.append(&mix);
    let info = label(
        "Play music in VLC and hold your TF2 voice key.\nEnable Mic adds your default input.",
        "muted",
    );
    info.set_wrap(true);
    info.set_max_width_chars(44);
    root.append(&info);
    let go = gtk::ToggleButton::with_label("Start routing");
    root.append(&go);
    let settings = {
        let widgets = (
            monitor.downgrade(),
            target.downgrade(),
            mic.downgrade(),
            voice.downgrade(),
        );
        let sender = tx.clone();
        move || {
            if let (Some(m), Some(l), Some(i), Some(v)) = (
                widgets.0.upgrade(),
                widgets.1.upgrade(),
                widgets.2.upgrade(),
                widgets.3.upgrade(),
            ) {
                let _ = sender.send(Request::Settings(
                    m.is_active(),
                    l.value() as i32,
                    i.is_active(),
                    v.value() as i32,
                ));
            }
        }
    };
    let shortcut = std::rc::Rc::new(std::cell::Cell::new(false));
    let rendering = std::rc::Rc::new(std::cell::Cell::new(false));
    let manual_target = target.clone();
    let finish = tx.clone();
    let updating = rendering.clone();
    level.connect_value_changed(move |slider| {
        let rounded = slider.value().round();
        val.set_label(&format!("{rounded:.0}%"));
        if !updating.get() {
            if manual_target.value() == rounded {
                let _ = finish.send(Request::FinishFade);
            } else {
                manual_target.set_value(rounded);
            }
        }
    });
    voice.connect_value_changed(move |slider| {
        voice_val.set_label(&format!("{}%", slider.value() as i32));
    });
    for (scale, key, channel) in [
        (target.clone(), "level", "music"),
        (voice.adjustment(), "microphone", "microphone"),
    ] {
        let refresh = settings.clone();
        let config = config.clone();
        let log = log.clone();
        let from_shortcut = shortcut.clone();
        let commands = tx.clone();
        scale.connect_value_changed(move |scale| {
            let v = scale.value() as i32;
            if log
                .send(Some(history::Event {
                    at: std::time::SystemTime::now(),
                    channel,
                    level: v,
                }))
                .is_err()
            {
                eprintln!("Volume history unavailable");
            }
            let tmp = config.join(format!("{key}.tmp"));
            if let Err(e) = std::fs::create_dir_all(&config)
                .and_then(|_| std::fs::write(&tmp, format!("{v}\n")))
                .and_then(|_| std::fs::rename(&tmp, config.join(key)))
            {
                eprintln!("Cannot save level: {e}");
            }

            if from_shortcut.get() {
                let _ = commands.send(Request::FadeTo(v));
            } else {
                refresh();
            }
        });
    }
    let initial_level = level.clone();
    if let Err(e) = shortcuts::register(app, &target, shortcut) {
        eprintln!("KDE shortcuts unavailable: {e}");
    } else {
        head.insert_child_after(&label("Ctrl+−   Ctrl+=", "muted"), Some(&gain));
    }
    let refresh = settings.clone();
    mic.connect_active_notify(move |m| {
        let on = m.is_active();
        gain.set_label(if on { "Mic Level (Music)" } else { "Mic Level" });
        voice_head.set_visible(on);
        voice.set_visible(on);
        refresh();
    });
    monitor.connect_active_notify(move |_| settings());
    let sender = tx.clone();
    let msg = info.clone();
    const HELP: &str =
        "Play music in VLC and hold your TF2 voice key.\nEnable Mic adds your default input.";
    const RADIO: &str = "VLC broadcasts to Kogasa without push-to-talk. Your TF2 mic stays separate. Type !mute to toggle.";
    let switch = remote.clone();
    let feedback = info.clone();
    let mic_switch = mic.clone();
    let title_gain = head.first_child().unwrap().downcast::<Label>().unwrap();
    let action_button = go.clone();
    remote.connect_toggled(move |r| {
        let on = r.is_active();
        if on {
            mic_switch.set_active(false);
        }
        input_row.set_visible(!on);
        target_label.set_text(if on { "Destination" } else { "Game mic" });
        action_button.set_label(if on {
            "Start broadcast"
        } else {
            "Start routing"
        });
        title_gain.set_label(if on { "Music Level" } else { "Mic Level" });
        feedback.set_text(if on { RADIO } else { HELP });
    });
    if std::env::var_os("WHALE_CONCERT_SOURCETV").is_some() {
        remote.set_active(true);
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let shutdown_cancel = cancel.clone();
    app.connect_shutdown(move |_| shutdown_cancel.store(true, Ordering::Release));
    let hook = go.connect_toggled(move |b| {
        b.set_sensitive(false);
        switch.set_sensitive(false);
        msg.set_text(if b.is_active() {
            "Connecting audio…"
        } else {
            "Restoring audio…"
        });
        let _ = sender.send(if b.is_active() {
            cancel.store(false, Ordering::Release);
            Request::Start(switch.is_active(), cancel.clone())
        } else {
            cancel.store(true, Ordering::Release);
            Request::Stop
        });
    });
    let start = go.clone();
    let timer = glib::timeout_add_local(Duration::from_millis(20), move || {
        while let Ok(state) = rx.try_recv() {
            if let Status::Progress(goal, value) = state {
                if target.value() as i32 == goal {
                    rendering.set(true);
                    level.set_value(value);
                    rendering.set(false);
                }
                continue;
            }
            let live = matches!(state, Status::Live(..));
            if !live {
                rendering.set(true);
                level.set_value(target.value());
                rendering.set(false);
            }
            go.block_signal(&hook);
            go.set_active(live);
            go.unblock_signal(&hook);
            go.set_sensitive(true);
            remote.set_sensitive(!live);
            let waiting = matches!(state, Status::Live(_, rtv::WAITING));
            go.set_label(if waiting {
                "Cancel auto-resume"
            } else {
                match (remote.is_active(), live) {
                    (true, true) => "Stop broadcast",
                    (true, false) => "Start broadcast",
                    (false, true) => "Stop routing",
                    (false, false) => "Start routing",
                }
            });
            if live && !waiting {
                badge.add_css_class("on")
            } else {
                badge.remove_css_class("on")
            }
            badge.set_text(if waiting {
                "PAUSED"
            } else if live {
                "ON"
            } else {
                "OFF"
            });
            vlc.set_text("Idle");
            tf.set_text("Idle");
            match state {
                Status::Progress(..) => unreachable!(),
                Status::Off => info.set_text(if remote.is_active() { RADIO } else { HELP }),
                Status::Live(a, b) => {
                    vlc.set_text(if waiting { "Paused" } else { a });
                    tf.set_text(b);
                    info.set_text(if waiting {
                        "RTV passed. Join RED or BLU within two minutes to resume this song."
                    } else if remote.is_active() {
                        RADIO
                    } else {
                        "Wait for Game mic to connect, then hold your TF2 voice key to transmit."
                    });
                }
                Status::Error(e) => info.set_text(&e),
            }
        }
        glib::ControlFlow::Continue
    });
    let timer = std::cell::RefCell::new(Some(timer));
    window.connect_close_request(move |_| {
        if let Some(t) = timer.take() {
            t.remove();
        }
        glib::Propagation::Proceed
    });
    window.set_child(Some(&root));
    window.present();
    if std::env::var_os("WHALE_CONCERT_START").is_some()
        && std::env::var_os("WHALE_CONCERT_SOURCETV").is_none()
    {
        if let Ok(v) = std::env::var("WHALE_CONCERT_LEVEL")
            && let Ok(n) = v.parse::<u8>()
        {
            initial_level.set_value(n.min(100) as f64);
        }
        start.set_active(true);
    }
}
fn main() {
    let app = Application::builder()
        .application_id("io.github.eltanschauung.WhaleConcert")
        .build();
    let (tx, requests) = mpsc::channel();
    let (status, rx) = mpsc::channel();
    let worker = thread::spawn(move || worker(requests, status));
    let quit = tx.clone();
    let (logger, events) = mpsc::channel();
    let log = logger.clone();
    let dir = glib::user_config_dir().join("whale-concert");
    let writer = thread::spawn(move || {
        if let Err(e) = history::run(dir, events) {
            eprintln!("Volume history unavailable: {e}");
        }
    });
    let init = std::cell::RefCell::new(Some((tx, rx)));
    app.connect_activate(move |app| {
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        if let Some((tx, rx)) = init.borrow_mut().take() {
            ui(app, tx, rx, log.clone());
        }
    });
    for signal in [2, 15] {
        let weak = app.downgrade();
        glib::unix_signal_add_local_once(signal, move || {
            if let Some(app) = weak.upgrade() {
                app.quit();
            }
        });
    }
    app.run();
    let _ = quit.send(Request::Quit);
    let _ = logger.send(None);
    let _ = writer.join();
    drop(app);
    let _ = worker.join();
}
