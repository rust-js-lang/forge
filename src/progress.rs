//! Advisory output cannot own task progress or the checkout lock.
use std::{
    fs::{File, OpenOptions},
    io::{Write, stderr},
    os::fd::AsFd,
    sync::{
        OnceLock,
        mpsc::{SyncSender, sync_channel},
    },
    time::Duration,
};

enum Event {
    Progress(String),
    Summary(String, String),
    Drain(SyncSender<()>),
}
static QUEUE: OnceLock<Option<SyncSender<Event>>> = OnceLock::new();

fn enqueue(event: Event) {
    let tx = QUEUE.get_or_init(|| {
        let mut out = stderr().as_fd().try_clone_to_owned().ok().map(File::from);
        let (tx, rx) = sync_channel(32);
        std::thread::Builder::new()
            .name("project-output".into())
            .spawn(move || {
                for event in rx {
                    match event {
                        Event::Progress(line) => {
                            if let Some(fd) = &mut out {
                                let _ = writeln!(fd, "{line}");
                            }
                        }
                        Event::Summary(mode, text) => {
                            if let Some(fd) = &mut out {
                                let _ = fd.write_all(text.as_bytes());
                            }
                            if let Some(path) = std::env::var_os("GITHUB_STEP_SUMMARY")
                                && let Ok(mut file) = OpenOptions::new().append(true).open(path)
                            {
                                let _ = writeln!(
                                    file,
                                    "### Forge {mode}\n\n    {}",
                                    text.trim().replace('\n', "\n    ")
                                );
                            }
                        }
                        Event::Drain(tx) => {
                            let _ = tx.send(());
                            break;
                        }
                    }
                }
            })
            .ok()?;
        Some(tx)
    });
    if let Some(tx) = tx {
        let _ = tx.try_send(event);
    }
}

pub fn progress(text: String) {
    enqueue(Event::Progress(text))
}
pub fn summary(mode: &str, text: String) {
    enqueue(Event::Summary(mode.to_owned(), text))
}
pub fn finish() {
    if QUEUE.get().is_some() {
        let (tx, rx) = sync_channel(1);
        enqueue(Event::Drain(tx));
        let _ = rx.recv_timeout(Duration::from_millis(250));
    }
}
