//! File windows of the desktop build. On Linux they need a running tokio runtime, and waiting
//! for the player on the game's own thread would freeze the window.

use std::sync::mpsc::{Receiver, channel};

pub fn with_runtime<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(target_os = "linux")]
    {
        // The desktop bus connection outlives one dialog, so its runtime must too.
        static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
        let runtime = RUNTIME.get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .expect("tokio runtime for file dialogs")
        });
        let _inside = runtime.enter();
        f()
    }
    #[cfg(not(target_os = "linux"))]
    f()
}

/// Opens a dialog beside the running game. macOS only allows dialogs on the main thread.
pub fn open<T: Send + 'static>(dialog: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (answer, answered) = channel();
    let run = move || {
        let _ = answer.send(with_runtime(dialog));
    };
    if cfg!(target_os = "macos") {
        run();
    } else {
        std::thread::spawn(run);
    }
    answered
}
