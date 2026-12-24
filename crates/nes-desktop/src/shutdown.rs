//! The system ends the player: the computer shuts down, the user logs off or
//! the terminal closes. SDL does not report these. The main loop asks
//! [`requested`], leaves as if the window had been closed, and calls [`saved`]
//! once the progress is on the disk. Windows is kept waiting until then.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

static REQUESTED: AtomicBool = AtomicBool::new(false);
static SAVED: AtomicBool = AtomicBool::new(false);

pub fn requested() -> bool {
    REQUESTED.load(SeqCst)
}

pub fn saved() {
    SAVED.store(true, SeqCst);
}

pub use platform::listen;

#[cfg(windows)]
mod platform {
    use super::{REQUESTED, SAVED};
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use std::sync::atomic::Ordering::SeqCst;
    use std::time::Duration;

    type Handle = *mut c_void;
    type WindowProcedure = extern "system" fn(Handle, u32, usize, isize) -> isize;

    #[repr(C)]
    struct WindowClass {
        style: u32,
        procedure: WindowProcedure,
        class_extra: i32,
        window_extra: i32,
        instance: Handle,
        icon: Handle,
        cursor: Handle,
        background: Handle,
        menu: *const u16,
        name: *const u16,
    }

    #[repr(C)]
    struct WindowMessage {
        window: Handle,
        message: u32,
        w: usize,
        l: isize,
        time: u32,
        point: [i32; 2],
        private: u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(class: *const WindowClass) -> u16;
        #[allow(clippy::too_many_arguments)]
        fn CreateWindowExW(
            extended_style: u32,
            class: *const u16,
            title: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: Handle,
            menu: Handle,
            instance: Handle,
            parameter: Handle,
        ) -> Handle;
        fn GetMessageW(message: *mut WindowMessage, window: Handle, first: u32, last: u32) -> i32;
        fn DispatchMessageW(message: *const WindowMessage) -> isize;
        fn DefWindowProcW(window: Handle, message: u32, w: usize, l: isize) -> isize;
    }

    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> Handle;
        fn SetConsoleCtrlHandler(handler: extern "system" fn(u32) -> i32, add: i32) -> i32;
    }

    pub const WM_ENDSESSION: u32 = 0x16;
    const CTRL_C_EVENT: u32 = 0;

    /// The process ends when this returns, so wait for the main loop. Windows
    /// itself waits for about five seconds.
    fn leave() {
        REQUESTED.store(true, SeqCst);
        for _ in 0..450 {
            if SAVED.load(SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    extern "system" fn window_procedure(window: Handle, message: u32, w: usize, l: isize) -> isize {
        // `w` is 0 if another program stopped the shutdown.
        if message == WM_ENDSESSION && w != 0 {
            leave();
            return 0;
        }
        // SAFETY: passes on what Windows passed in.
        unsafe { DefWindowProcW(window, message, w, l) }
    }

    extern "system" fn console_event(event: u32) -> i32 {
        // SDL handles this one and reports Quit.
        if event == CTRL_C_EVENT {
            return 0;
        }
        leave();
        1
    }

    /// Windows tells windows, not programs, and SDL's window passes over the
    /// message. An invisible one on its own thread can wait for the main loop.
    pub fn listen() {
        std::thread::spawn(|| run_window(|_| {}));
        // SAFETY: the handler is a function that lives as long as the program.
        unsafe { SetConsoleCtrlHandler(console_event, 1) };
    }

    pub fn run_window(created: impl FnOnce(usize)) {
        let name: Vec<u16> = "claude-nes-shutdown\0".encode_utf16().collect();
        // SAFETY: the structures match the Windows declarations, and `name`
        // outlives the window, which lives as long as this loop.
        unsafe {
            let class = WindowClass {
                style: 0,
                procedure: window_procedure,
                class_extra: 0,
                window_extra: 0,
                instance: GetModuleHandleW(null_mut()),
                icon: null_mut(),
                cursor: null_mut(),
                background: null_mut(),
                menu: null_mut(),
                name: name.as_ptr(),
            };
            RegisterClassW(&class);
            let none = null_mut();
            let window =
                CreateWindowExW(0, name.as_ptr(), name.as_ptr(), 0, 0, 0, 0, 0, none, none, class.instance, none);
            created(window as usize);
            if window.is_null() {
                return;
            }
            let mut message = std::mem::zeroed();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
    }
}

#[cfg(unix)]
mod platform {
    use super::REQUESTED;
    use std::sync::atomic::Ordering::SeqCst;

    extern "C" {
        fn signal(number: i32, handler: usize) -> usize;
    }
    /// The terminal closed. SDL handles SIGINT and SIGTERM.
    const SIGHUP: i32 = 1;
    const SIG_IGN: usize = 1;

    extern "C" fn hang_up(_: i32) {
        REQUESTED.store(true, SeqCst);
    }

    pub fn listen() {
        // SAFETY: the handler only stores to an atomic.
        unsafe {
            // Started with nohup: stay.
            if signal(SIGHUP, hang_up as *const () as usize) == SIG_IGN {
                signal(SIGHUP, SIG_IGN);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait_for_request() {
        let start = Instant::now();
        while !requested() {
            assert!(start.elapsed() < Duration::from_secs(60), "the main loop was not told");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_waits_for_the_save_when_the_session_ends() {
        #[link(name = "user32")]
        extern "system" {
            fn SendMessageW(window: *mut std::ffi::c_void, message: u32, w: usize, l: isize) -> isize;
        }
        const WM_QUERYENDSESSION: u32 = 0x11;
        let (sender, window) = std::sync::mpsc::channel();
        std::thread::spawn(move || platform::run_window(|window| sender.send(window).unwrap()));
        let window = window.recv().unwrap();
        assert_ne!(window, 0);
        // SAFETY: a window of this process, whose messages have no pointers.
        let send = move |message, w| unsafe { SendMessageW(window as *mut _, message, w, 0) };
        assert_eq!(send(WM_QUERYENDSESSION, 0), 1, "the player must not stop a shutdown");
        send(platform::WM_ENDSESSION, 0);
        assert!(!requested(), "the shutdown was cancelled");
        let ending = std::thread::spawn(move || send(platform::WM_ENDSESSION, 1));
        wait_for_request();
        assert!(!ending.is_finished(), "Windows went on before the save");
        saved();
        ending.join().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_closed_terminal_asks_the_main_loop_to_leave() {
        extern "C" {
            fn raise(number: i32) -> i32;
            fn signal(number: i32, handler: usize) -> usize;
        }
        // Started with nohup, as some build servers do, `listen` leaves it alone.
        // SAFETY: 0 is the default handler.
        unsafe { signal(1, 0) };
        listen();
        assert!(!requested());
        // SAFETY: the handler is in place, so this does not end the process.
        unsafe { raise(1) };
        wait_for_request();
        saved();
    }
}
