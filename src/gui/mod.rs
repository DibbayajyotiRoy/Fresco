pub mod add_link;
mod daemon_ctl;
mod gallery;
mod hover_preview;
mod import_queue;
mod lazy_grid;
pub(crate) mod library;
pub(crate) mod linked;
mod lockscreen;
pub mod pick;
mod preview;
mod preview_proxy;
mod seamless;
mod status;
pub mod switch;
mod theme;
mod transition_preview;
mod updates;
pub(crate) mod window;
mod window_state;

pub use window::FrescoApplication;

/// Run `work` on a worker thread and hand its result to `done` on the GTK main
/// loop. `done` is skipped if the worker panics (the channel closes unsent),
/// so only use this where that is harmless.
pub(crate) fn run_off_main<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(T) + 'static,
) {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = tx.send_blocking(work());
    });
    gtk4::glib::spawn_future_local(async move {
        if let Ok(result) = rx.recv().await {
            done(result);
        }
    });
}
