mod audio;
mod links;
mod shortcuts;
use audio::Route;
use gtk::{
    Application, ApplicationWindow, Label,
    Orientation::{Horizontal, Vertical},
    glib,
    prelude::*,
};
use std::{sync::mpsc, thread, time::Duration};

enum Request {
    Quit,
    Start,
    Stop,
    Settings(bool, i32, bool),
}
enum Status {
    Off,
    Live(&'static str, &'static str),
    Error(String),
}

fn worker(rx: mpsc::Receiver<Request>, tx: mpsc::Sender<Status>) {
    let mut last_live = None;
    let mut active: Option<Route> = None;
    let (mut monitor, mut volume, mut mic) = (false, 85, false);
    loop {
        let req = if active.is_some() {
            rx.recv_timeout(Duration::from_millis(400))
        } else {
            rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
        };
        match req {
            Ok(Request::Quit) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Request::Stop) => {
                last_live = None;
                let result = active.take().map(Route::stop).transpose();
                let _ = tx.send(match result {
                    Err(e) => Status::Error(e),
                    Ok(_) => Status::Off,
                });
                continue;
            }
            Ok(Request::Start) if active.is_none() => match Route::start() {
                Ok(route) => active = Some(route),
                Err(e) => {
                    let _ = tx.send(Status::Error(e));
                    continue;
                }
            },
            Ok(Request::Settings(m, v, enabled)) => {
                monitor = m;
                mic = enabled;
                volume = v;
                // Avoid running a full graph scan for every pixel of slider travel.
                if let Some(route) = active.as_mut()
                    && let Err(e) = route.settings(m, v, enabled)
                {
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
        if let Some(route) = active.as_mut() {
            match route
                .settings(monitor, volume, mic)
                .and_then(|_| route.update())
            {
                Ok((a, b)) => {
                    if last_live != Some((a, b)) {
                        last_live = Some((a, b));
                        let _ = tx.send(Status::Live(a, b));
                    }
                }
                Err(e) => {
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
fn ui(app: &Application, tx: mpsc::Sender<Request>, rx: mpsc::Receiver<Status>) {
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
        state
    };
    let vlc = row("VLC player");
    panel.append(&gtk::Separator::new(Horizontal));
    let tf = row("Game mic");
    root.append(&panel);
    let mix = gtk::Box::new(Vertical, 6);
    let level = gtk::Scale::with_range(Horizontal, 0., 100., 1.);
    let config = glib::user_config_dir().join("whale-concert");
    let saved = std::fs::read_to_string(config.join("level"))
        .ok()
        .and_then(|s| s.trim().parse::<u8>().ok())
        .filter(|v| *v <= 100)
        .unwrap_or(85);
    level.set_value(f64::from(saved));
    let _ = tx.send(Request::Settings(false, i32::from(saved), false));
    level.set_hexpand(true);
    let val = label(&format!("{saved}%"), "level");
    let head = gtk::Box::new(Horizontal, 8);
    let gain = label("Mic level", "key");
    gain.set_hexpand(true);
    head.append(&gain);
    head.append(&val);
    mix.append(&head);
    mix.append(&level);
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
    let sender = tx.clone();
    let sw = monitor.clone();
    let input = mic.clone();
    level.connect_value_changed(move |scale| {
        let v = scale.value() as i32;
        if let Err(e) = std::fs::create_dir_all(&config)
            .and_then(|_| std::fs::write(config.join("level.tmp"), format!("{v}\n")))
            .and_then(|_| std::fs::rename(config.join("level.tmp"), config.join("level")))
        {
            eprintln!("Cannot save mic level: {e}");
        }
        val.set_label(&format!("{v}%"));
        let _ = sender.send(Request::Settings(sw.is_active(), v, input.is_active()));
    });
    let sender = tx.clone();
    let initial_level = level.clone();
    if let Err(e) = shortcuts::register(app, &level) {
        eprintln!("KDE shortcuts unavailable: {e}");
    } else {
        head.insert_child_after(&label("Ctrl+−   Ctrl+=", "muted"), Some(&gain));
    }
    let mic_sender = tx.clone();
    let slider = level.downgrade();
    let hear_switch = monitor.downgrade();
    mic.connect_active_notify(move |m| {
        if let (Some(hear), Some(slider)) = (hear_switch.upgrade(), slider.upgrade()) {
            let _ = mic_sender.send(Request::Settings(
                hear.is_active(),
                slider.value() as i32,
                m.is_active(),
            ));
        }
    });
    monitor.connect_active_notify(move |m| {
        let _ = sender.send(Request::Settings(
            m.is_active(),
            level.value() as i32,
            mic.is_active(),
        ));
    });
    let sender = tx.clone();
    let msg = info.clone();
    let hook = go.connect_toggled(move |b| {
        b.set_sensitive(false);
        msg.set_text(if b.is_active() {
            "Connecting audio…"
        } else {
            "Restoring audio…"
        });
        let _ = sender.send(if b.is_active() {
            Request::Start
        } else {
            Request::Stop
        });
    });
    let start = go.clone();
    let timer = glib::timeout_add_local(Duration::from_millis(90), move || {
        while let Ok(state) = rx.try_recv() {
            let live = matches!(state, Status::Live(..));
            go.block_signal(&hook);
            go.set_active(live);
            go.unblock_signal(&hook);
            go.set_sensitive(true);
            go.set_label(if live {
                "Stop routing"
            } else {
                "Start routing"
            });
            if live {
                badge.add_css_class("on")
            } else {
                badge.remove_css_class("on")
            }
            badge.set_text(if live { "ON" } else { "OFF" });
            vlc.set_text("Idle");
            tf.set_text("Idle");
            match state{
                Status::Off=>info.set_text("Play music in VLC and hold your TF2 voice key.\nEnable Mic adds your default input."),
                Status::Live(a,b)=>{vlc.set_text(a);tf.set_text(b);info.set_text("Wait for Game mic to connect, then hold your TF2 voice key to transmit.");}
                Status::Error(e)=>info.set_text(&e)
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
    if std::env::var_os("WHALE_CONCERT_START").is_some() {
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
    let init = std::cell::RefCell::new(Some((tx, rx)));
    app.connect_activate(move |app| {
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        if let Some((tx, rx)) = init.borrow_mut().take() {
            ui(app, tx, rx);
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
    drop(app);
    let _ = worker.join();
}
